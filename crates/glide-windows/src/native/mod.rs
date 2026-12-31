mod displays;
mod hook;
mod raw;
mod shell;
pub use raw::{InputHealth, MouseStats};

use arc_swap::ArcSwap;
use glide_charts::{Bucket, EventHistory, Telemetry, Timeline};
use glide_engine::{
    AnomalyKind, Calibration, Config, Decision, Mode, Monitor, Recommendation, Stage,
    SurfaceStability,
};
use glide_settings::{Settings, Store, Totals};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicIsize, AtomicU8, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{LaunchOptions, Safety};

pub use shell::{
    StartupRegistration, set_startup, show_error, startup_enabled, startup_registration,
};

pub const OPEN: u8 = 1;
pub const OPEN_SETTINGS: u8 = 2;
pub const EXIT: u8 = 4;
pub const LIGHT: u8 = 8;
pub const BALANCED: u8 = 16;
pub const STRONG: u8 = 32;

const SAMPLE_LIMIT: usize = 2_048;
const DETECTION_RESERVE: usize = 128;

#[derive(Default)]
struct Counts {
    observed: AtomicU64,
    injected: AtomicU64,
    detected: AtomicU64,
    suppressed: AtomicU64,
    dropped: AtomicU64,
    pending: AtomicU32,
}

impl Counts {
    fn publish(&self, events: &crossbeam_channel::Sender<Telemetry>, event: Telemetry) {
        // The sole producer reserves a slot before publishing so the consumer
        // cannot decrement first. Keep one FIFO for correct timestamp order.
        let depth = self.pending.fetch_add(1, Ordering::Relaxed);
        if (!event.detection.anomaly && depth >= SAMPLE_LIMIT as u32)
            || events.try_send(event).is_err()
        {
            self.pending.fetch_sub(1, Ordering::Relaxed);
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn consumed(&self) {
        self.pending.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Analytics {
    calibration_mouse: u32,
    cleared_through_us: Option<u64>,
    timeline: Timeline,
    events: EventHistory,
    latest: Option<Telemetry>,
    calibration: Calibration,
    advanced: AdvancedStats,
}

#[derive(Clone, Copy, Default)]
pub struct AdvancedStats {
    pub relocations: u64,
    pub cursor_bypasses: u64,
    pub recovery_bypasses: u64,
    pub other_bypasses: u64,
    pub micro_jumps_prevented: u64,
    pub teleports_prevented: u64,
    pub cross_monitor_anomalies: u64,
    pub largest_detected_displacement: f64,
    pub average_processing_us: f64,
    pub stability: SurfaceStability,
    pub stability_score: Option<u8>,
    samples: u64,
}

impl AdvancedStats {
    fn record(&mut self, event: Telemetry) {
        let detection = event.detection;
        self.stability = detection.stability;
        self.stability_score = detection.stability_score;
        self.samples += 1;
        self.average_processing_us +=
            (f64::from(event.processing_us) - self.average_processing_us) / self.samples as f64;
        if detection.anomaly {
            if detection.decision == Decision::FailOpen {
                if detection
                    .reasons
                    .contains(glide_engine::Reasons::CURSOR_MISMATCH)
                {
                    self.cursor_bypasses += 1;
                } else if detection.reasons.contains(glide_engine::Reasons::RECOVERY) {
                    self.recovery_bypasses += 1;
                } else {
                    self.other_bypasses += 1;
                }
            }
            self.largest_detected_displacement = self
                .largest_detected_displacement
                .max(detection.motion.distance);
            if detection.reasons.contains(glide_engine::Reasons::BOUNDARY) {
                self.cross_monitor_anomalies += 1;
            }
            if detection.decision == Decision::Reject {
                match detection.kind {
                    Some(AnomalyKind::MicroJump) => self.micro_jumps_prevented += 1,
                    Some(
                        AnomalyKind::Teleport
                        | AnomalyKind::CrossMonitorJump
                        | AnomalyKind::CornerTeleport,
                    ) => self.teleports_prevented += 1,
                    _ => {}
                }
            }
        }
    }

    pub fn processing_average(self) -> Option<f64> {
        (self.samples != 0).then_some(self.average_processing_us)
    }
}

enum Persistence {
    Save(Settings),
    Exit,
}

pub struct Snapshot {
    pub end_us: u64,
    pub points: Vec<Bucket>,
    pub latest: Option<Telemetry>,
    pub session: Totals,
    pub lifetime: Totals,
    pub advanced: AdvancedStats,
}

pub struct Engine {
    raw: raw::RawMonitor,
    pub safety: Safety,
    pub store: Store,
    started: Instant,
    config: ArcSwap<Config>,
    displays: ArcSwap<Vec<Monitor>>,
    counts: Counts,
    baseline: Totals,
    analytics: Mutex<Analytics>,
    control_window: AtomicIsize,
    hotkey_thread: AtomicU32,
    main_window: AtomicIsize,
    commands: AtomicU8,
    wake: async_channel::Sender<()>,
    settings_writer: mpsc::Sender<Persistence>,
    status: Mutex<Option<String>>,
}

impl Engine {
    fn refresh_displays(&self) {
        self.displays.store(Arc::new(displays::read()));
        self.safety.invalidate();
    }

    pub fn now(&self) -> u64 {
        self.started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
    }

    pub fn config(&self) -> Config {
        **self.config.load()
    }

    pub fn update_settings(&self, settings: Settings) {
        let config = settings.config();
        self.update_active_settings(settings, config);
    }

    pub fn update_active_settings(&self, settings: Settings, config: Config) {
        if config.is_valid() {
            if self.config() != config {
                self.config.store(Arc::new(config));
                self.safety.invalidate();
            }
            if let Err(error) = self.settings_writer.send(Persistence::Save(settings)) {
                self.error(error.to_string());
            }
        }
        self.refresh();
    }

    pub fn set_mode(&self, mode: Mode) -> bool {
        let success = self.safety.set_mode(mode);
        if !success && mode == Mode::Protect && !self.safety.hotkey_ok() {
            shell::retry_emergency_shortcut(self.hotkey_thread.load(Ordering::Acquire));
        }
        self.refresh();
        success
    }

    pub fn commands(&self) -> u8 {
        self.commands.swap(0, Ordering::AcqRel)
    }

    pub fn command(&self, flag: u8) {
        self.commands.fetch_or(flag, Ordering::AcqRel);
        self.refresh();
    }

    pub fn set_window(&self, window: isize) {
        self.main_window.store(window, Ordering::Release);
    }

    pub fn window_minimized(&self) -> bool {
        shell::is_minimized(self.main_window.load(Ordering::Acquire))
    }

    pub fn hide_window(&self) {
        shell::hide_window(self.main_window.load(Ordering::Acquire));
    }

    pub fn restore_window(&self) {
        shell::restore_window(self.main_window.load(Ordering::Acquire));
    }

    pub fn can_close_to_tray(&self) -> bool {
        self.control_window.load(Ordering::Acquire) != 0
    }

    pub fn startup_ready(&self) -> bool {
        self.safety.hook_ok() && self.safety.hotkey_ok() && !self.displays.load().is_empty()
    }

    pub fn finish_launch(&self, plan: StartupPlan) {
        if self.safety.is_shutdown() {
            return;
        }
        let ready = self.startup_ready();
        if plan.automatic_protection {
            if ready {
                self.safety.enable_at_startup();
            } else {
                self.error("Automatic protection stayed off. The mouse hook, emergency shortcut or display information was unavailable.".into());
            }
        }
        if plan.tracked
            && ready
            && let Err(error) = self.store.finish_startup()
        {
            self.error(format!(
                "Could not clear startup recovery information: {error}"
            ));
        }
        if plan.notify {
            shell::startup_notice(self.control_window.load(Ordering::Acquire));
        }
        self.refresh();
    }

    pub fn error(&self, message: String) {
        *self
            .status
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(message);
        self.refresh();
    }

    pub fn status(&self) -> Option<String> {
        if self.hotkey_thread.load(Ordering::Acquire) != 0 && !self.safety.hotkey_ok() {
            return Some("Emergency shortcut unavailable. Free Ctrl + Alt + Shift + G, then try enabling protection again.".into());
        }
        self.status
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn refresh(&self) {
        let _ = self.wake.try_send(());
        shell::refresh_tray(self.control_window.load(Ordering::Relaxed));
    }

    fn consume_batch(&self, batch: impl Iterator<Item = Telemetry>) {
        let mut analytics = self
            .analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for event in batch {
            self.counts.consumed();
            analytics.timeline.record(event);
            analytics.latest = Some(event);
            analytics.advanced.record(event);
            if analytics
                .cleared_through_us
                .is_none_or(|cutoff| event.at_us > cutoff)
            {
                analytics.events.record(event);
            }
            if self.safety.mode() == Mode::Calibrate
                && event.detection.decision == Decision::ObserveOnly
                && self.raw.eligible(analytics.calibration_mouse, event.at_us)
            {
                analytics.calibration.record(event.detection.motion);
            }
        }
    }

    fn refresh_data(&self) {
        if !self.window_minimized() {
            let _ = self.wake.try_send(());
        }
    }

    pub fn snapshot(&self, seconds: u64, columns: usize) -> Snapshot {
        let analytics = self
            .analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let end_us = self.now();
        Snapshot {
            end_us,
            points: analytics.timeline.visible(end_us, seconds, columns),
            latest: analytics
                .latest
                .filter(|event| end_us.saturating_sub(event.at_us) < 250_000),
            session: self.session(),
            lifetime: self.totals(),
            advanced: analytics.advanced,
        }
    }

    pub fn history(&self) -> Vec<Telemetry> {
        self.analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .events
            .newest_first()
            .copied()
            .collect()
    }

    pub fn recent_detections(&self) -> Vec<Telemetry> {
        self.analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .events
            .recent_detections()
            .copied()
            .collect()
    }

    pub fn clear_history(&self) {
        let mut analytics = self
            .analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        analytics.cleared_through_us = Some(self.now());
        analytics.events.clear();
    }

    pub fn calibration_start(&self) -> bool {
        self.begin_calibration(0, false)
    }
    pub fn begin_calibration(&self, mouse: u32, surface: bool) -> bool {
        if mouse != 0 && !self.input_health().mice.iter().any(|m| m.number == mouse) {
            return false;
        }
        let mut analytics = self
            .analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        analytics.calibration_mouse = mouse;
        analytics.calibration.start_session(self.now(), surface);
        if !self.set_mode(Mode::Calibrate) {
            analytics.calibration.cancel();
            return false;
        }
        true
    }

    pub fn calibration_cancel(&self) {
        self.analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .calibration
            .cancel();
        if self.safety.mode() == Mode::Calibrate {
            self.set_mode(Mode::Monitor);
        }
    }

    pub fn calibration_status(&self) -> (Option<Stage>, u64) {
        let analytics = self
            .analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = self.now();
        (
            analytics.calibration.stage(now),
            analytics.calibration.remaining_seconds(now),
        )
    }

    pub fn calibration_recommendation(&self) -> Option<Recommendation> {
        let data = self
            .analytics
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut result = data.calibration.recommend(self.now(), self.config())?;
        let number = data.calibration_mouse;
        drop(data);
        let selected = self
            .input_health()
            .mice
            .into_iter()
            .find(|m| m.number == number);
        if number != 0 && selected.is_none() {
            return None;
        }
        result.config.device_id = selected.map_or(0, |m| m.identity);
        result.config.device_motion_hz = selected.map_or(0, |m| m.peak_hz);
        result.config.device_dpi = selected.and_then(|m| m.dpi).unwrap_or(0);
        Some(result)
    }

    fn session(&self) -> Totals {
        Totals {
            observed: self.counts.observed.load(Ordering::Relaxed),
            detected: self.counts.detected.load(Ordering::Relaxed),
            suppressed: self.counts.suppressed.load(Ordering::Relaxed),
            dropped: self.counts.dropped.load(Ordering::Relaxed),
        }
    }

    fn totals(&self) -> Totals {
        let session = self.session();
        Totals {
            observed: self.baseline.observed.saturating_add(session.observed),
            detected: self.baseline.detected.saturating_add(session.detected),
            suppressed: self.baseline.suppressed.saturating_add(session.suppressed),
            dropped: self.baseline.dropped.saturating_add(session.dropped),
        }
    }
}

pub struct Runtime {
    pub engine: Arc<Engine>,
    pub updates: async_channel::Receiver<()>,
    pub startup: StartupPlan,
    pub remembered_profile: Option<glide_engine::Profile>,
    _instance: shell::Instance,
    hook: Option<shell::MessageThread>,
    hotkeys: Option<shell::MessageThread>,
    input: Option<shell::MessageThread>,
    tray: Option<shell::MessageThread>,
    worker: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy, Default)]
pub struct StartupPlan {
    pub minimized: bool,
    pub delay: Duration,
    pub autostart: bool,
    automatic_protection: bool,
    tracked: bool,
    notify: bool,
}

pub fn start() -> io::Result<Option<(Runtime, Settings)>> {
    start_with(LaunchOptions::default())
}

pub fn start_with(options: LaunchOptions) -> io::Result<Option<(Runtime, Settings)>> {
    let Some(instance) = shell::Instance::acquire(options)? else {
        return Ok(None);
    };
    let store = Store::local()?;
    let (mut settings, mut warning) = match store.load() {
        Ok((settings, backup)) => (
            settings,
            backup.map(|path| {
                format!(
                    "Defaults recovered. Previous settings saved at {}",
                    path.display()
                )
            }),
        ),
        Err(error) => (Settings::default(), Some(error.to_string())),
    };
    let mut startup = StartupPlan {
        autostart: options.autostart,
        minimized: options.minimized || (options.autostart && settings.startup_minimized),
        delay: Duration::from_secs(if options.autostart {
            settings.startup_delay.seconds()
        } else {
            0
        }),
        notify: options.autostart && settings.startup_notification,
        ..StartupPlan::default()
    };
    let remembered_profile =
        (options.autostart && !settings.startup_restore_profile).then_some(settings.profile);
    if options.autostart {
        settings.profile = settings.startup_profile();
        let calibration = settings.config();
        let fields = [
            calibration.calibrated_speed,
            calibration.calibrated_acceleration,
            calibration.calibrated_prediction_speed,
        ];
        let partial_calibration = fields.iter().any(|x| *x > 0.0) && fields.contains(&0.0);
        if partial_calibration && settings.startup_protection {
            warning =
                Some("Automatic protection stayed off because calibration is incomplete.".into());
        }
        match store.begin_startup() {
            Ok(previous) => {
                startup.tracked = true;
                if previous >= 2 {
                    warning = Some("Plexa Glide recovered from repeated incomplete startups. Automatic protection stayed off.".into());
                }
            }
            Err(error) => warning = Some(format!("Startup recovery could not be checked: {error}")),
        }
        startup.automatic_protection =
            settings.startup_protection && warning.is_none() && options.requested_mode().is_none();
    }
    let (baseline, warning) = match store.totals() {
        Ok(totals) => (totals, warning),
        Err(error) => (
            Totals::default(),
            warning.or_else(|| Some(format!("Could not read statistics: {error}"))),
        ),
    };
    let (wake, updates) = async_channel::bounded(1);
    let (settings_writer, settings_rx) = mpsc::channel();
    let (samples, event_rx) = crossbeam_channel::bounded(SAMPLE_LIMIT + DETECTION_RESERVE);
    let engine = Arc::new(Engine {
        raw: raw::RawMonitor::default(),
        safety: Safety::default(),
        started: Instant::now(),
        config: ArcSwap::from_pointee(settings.config()),
        displays: ArcSwap::from_pointee(displays::read()),
        store,
        counts: Counts::default(),
        baseline,
        analytics: Mutex::new(Analytics::default()),
        control_window: AtomicIsize::new(0),
        hotkey_thread: AtomicU32::new(0),
        main_window: AtomicIsize::new(0),
        commands: AtomicU8::new(0),
        wake,
        settings_writer,
        status: Mutex::new(warning),
    });
    if options.requested_mode() == Some(Mode::Off) {
        engine.safety.emergency_disable();
    } else if startup.automatic_protection {
        engine.safety.schedule_startup();
    }
    let mut runtime = Runtime {
        engine: engine.clone(),
        updates,
        startup,
        remembered_profile,
        _instance: instance,
        hook: None,
        hotkeys: None,
        input: None,
        tray: None,
        worker: None,
        writer: None,
    };
    {
        let engine = engine.clone();
        runtime.writer = Some(thread::Builder::new().name("glide-settings".into()).spawn(
            move || {
                while let Ok(Persistence::Save(mut latest)) = settings_rx.recv() {
                    let mut exit = false;
                    for pending in settings_rx.try_iter() {
                        match pending {
                            Persistence::Save(settings) => latest = settings,
                            Persistence::Exit => {
                                exit = true;
                                break;
                            }
                        }
                    }
                    if let Err(error) = engine.store.save(&latest) {
                        engine.error(format!("Settings could not be saved: {error}"));
                    }
                    if exit {
                        break;
                    }
                }
            },
        )?);
    }
    {
        let engine = engine.clone();
        runtime.worker = Some(
            thread::Builder::new()
                .name("glide-statistics".into())
                .spawn(move || {
                    aggregate(engine, event_rx);
                })?,
        );
    }
    runtime.input = Some(raw::start(engine.clone())?);
    runtime.tray = Some(shell::start_tray(engine.clone())?);
    runtime.hotkeys = Some(shell::start_hotkeys(engine.clone())?);
    runtime.hook = Some(hook::start(engine.clone(), samples)?);
    Ok(Some((runtime, settings)))
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.engine.safety.shutdown();
        self.hook.take();
        self.hotkeys.take();
        self.input.take();
        self.tray.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = self.engine.settings_writer.send(Persistence::Exit);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        self.engine.wake.close();
    }
}

#[derive(Default)]
struct CursorAudit {
    last: Option<(glide_core::Point, u64, u64, u64, u64)>,
}
impl CursorAudit {
    // This runs only in the statistics worker. Never reposition the cursor
    // or feed operating-system relocations back into the physical estimator.
    fn sample(&mut self, engine: &Engine, point: Option<glide_core::Point>, now: u64) -> bool {
        use glide_engine::{Detection, Reasons};
        let ticket = engine.safety.ticket();
        let Some(point) =
            point.filter(|_| matches!(Safety::ticket_mode(ticket), Mode::Monitor | Mode::Protect))
        else {
            self.last = None;
            return false;
        };
        let observed = engine.counts.observed.load(Ordering::Acquire);
        let injected = engine.counts.injected.load(Ordering::Relaxed);
        let Some((previous, time, prior_ticket, reports, synthetic)) =
            self.last.replace((point, now, ticket, observed, injected))
        else {
            return false;
        };
        if point == previous
            || prior_ticket != ticket
            || reports != observed
            || now <= time
            || now - time > 100_000
        {
            return false;
        }
        let config = engine.config();
        let motion = glide_core::Motion::between(
            previous,
            point,
            now,
            (now - time) as f64 / 1000.,
            Default::default(),
            Default::default(),
        );
        let corner = config.corner_candidate(point, motion.distance, &engine.displays.load());
        if !config.features.intelligent
            || !config.features.teleport
            || (!corner && motion.distance < config.displacement.max(256.))
        {
            return false;
        }
        let mut detection = Detection {
            anomaly: true,
            kind: Some(AnomalyKind::CursorRelocation),
            decision: Decision::ObserveOnly,
            motion,
            reasons: Reasons::NO_PHYSICAL_REPORT,
            ..Default::default()
        };
        if corner {
            detection.note(Reasons::CORNER);
        }
        if synthetic != injected {
            detection.note(Reasons::INJECTED);
        }
        let mut analytics = engine.analytics.lock().unwrap_or_else(|e| e.into_inner());
        if engine.safety.ticket() != ticket
            || engine.counts.observed.load(Ordering::Acquire) != observed
            || analytics
                .cleared_through_us
                .is_some_and(|cutoff| time <= cutoff)
        {
            return false;
        }
        analytics.events.record(Telemetry {
            at_us: now,
            detection,
            processing_us: 0.,
            input_rate_hz: 0,
        });
        analytics.advanced.relocations += 1;
        true
    }
}

fn aggregate(engine: Arc<Engine>, events: crossbeam_channel::Receiver<Telemetry>) {
    let mut last_refresh = Instant::now();
    let mut last_save = Instant::now();
    let mut dirty = false;
    let mut audit = CursorAudit::default();
    let mut last_event = Instant::now();
    loop {
        let active = matches!(engine.safety.mode(), Mode::Monitor | Mode::Protect);
        let first = match events.recv_timeout(Duration::from_millis(if active { 16 } else { 250 }))
        {
            Ok(event) => event,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                let point = if active {
                    hook::cursor_position()
                } else {
                    None
                };
                let relocation = audit.sample(&engine, point, engine.now());
                if relocation || (dirty && last_event.elapsed() >= Duration::from_millis(260)) {
                    engine.refresh_data();
                    if last_event.elapsed() >= Duration::from_millis(260) {
                        dirty = false;
                    }
                }
                continue;
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        };
        last_event = Instant::now();
        engine.consume_batch(std::iter::once(first).chain(events.try_iter().take(511)));
        dirty = true;
        if last_refresh.elapsed() >= Duration::from_millis(33) {
            engine.refresh_data();
            last_refresh = Instant::now();
        }
        if last_save.elapsed() >= Duration::from_secs(30) {
            if let Err(error) = engine.store.save_totals(&engine.totals()) {
                engine.error(format!("Statistics could not be saved: {error}"));
            }
            last_save = Instant::now();
        }
    }
    if let Err(error) = engine.store.save_totals(&engine.totals()) {
        engine.error(format!("Statistics could not be saved: {error}"));
    }
}
