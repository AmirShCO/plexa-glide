use super::{
    Engine,
    shell::{MessageThread, pump_with},
};
use crate::Safety;
use glide_charts::{ObservedRate, Telemetry};
use glide_core::Point;
use glide_engine::{Decision, Detector, Mode, Reasons};
use std::{
    cell::RefCell,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::null_mut,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetCursorPos, HC_ACTION, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED,
        MSLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
    },
};

struct HookState {
    engine: Arc<Engine>,
    events: crossbeam_channel::Sender<Telemetry>,
    detector: Detector,
    ticket: u64,
    reset: bool,
    observed_rate: ObservedRate,
    buttons: u8,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

pub(super) fn start(
    engine: Arc<Engine>,
    events: crossbeam_channel::Sender<Telemetry>,
) -> io::Result<MessageThread> {
    MessageThread::spawn("glide-mouse", move || {
        STATE.with(|state| {
            state.replace(Some(HookState {
                engine: engine.clone(),
                events,
                detector: Detector::default(),
                ticket: 0,
                reset: true,
                observed_rate: ObservedRate::default(),
                buttons: 0,
            }))
        });
        // SAFETY: The module is the running executable, the callback has the Win32 hook
        // signature, and this thread pumps messages until the hook is unregistered.
        let install = || unsafe {
            SetWindowsHookExW(
                WH_MOUSE_LL,
                Some(mouse_proc),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        let mut hook = install();
        // SAFETY: The message loop is already initialized on the current thread.
        engine
            .raw
            .owner
            .store(unsafe { GetCurrentThreadId() }, Ordering::Release);
        engine.safety.hook_ready(!hook.is_null());
        if hook.is_null() {
            engine.error(format!(
                "Mouse hook could not be installed: {}",
                io::Error::last_os_error()
            ));
        }
        pump_with(|message| {
            #[cfg(test)]
            if message == super::raw::RESTORE_HOOK + 1 {
                // SAFETY: This opt-in integration test removes only its own
                // monitor hook on the installing thread to model silent removal.
                unsafe { UnhookWindowsHookEx(hook) };
                hook = null_mut();
                return true;
            }
            if message != super::raw::RESTORE_HOOK {
                return false;
            }
            if !engine.raw.take_request(&engine) {
                return true;
            }
            engine.safety.invalidate();
            if !hook.is_null() {
                // SAFETY: Only the owner replaces this thread's hook. A silently
                // removed handle can already be invalid.
                unsafe { UnhookWindowsHookEx(hook) };
            }
            hook = install();
            engine.safety.hook_ready(!hook.is_null());
            if hook.is_null() {
                engine.error(format!(
                    "Mouse hook recovery failed: {}",
                    io::Error::last_os_error()
                ));
            } else {
                engine.raw.restarts.fetch_add(1, Ordering::Relaxed);
            }
            engine.refresh();
            true
        });
        engine.raw.owner.store(0, Ordering::Release);
        engine.safety.hook_ready(false);
        if !hook.is_null() {
            // SAFETY: This thread owns the installed hook and releases it exactly once.
            unsafe { UnhookWindowsHookEx(hook) };
        }
        STATE.with(|state| state.replace(None));
        engine.refresh();
    })
}

unsafe extern "system" fn mouse_proc(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data != 0 {
        let result = catch_unwind(AssertUnwindSafe(|| {
            STATE.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return false;
                };
                let Some(state) = slot.as_mut() else {
                    return false;
                };
                match message as u32 {
                    WM_MOUSEMOVE => {}
                    WM_LBUTTONDOWN => {
                        state.buttons |= 1;
                        return false;
                    }
                    WM_LBUTTONUP => {
                        state.buttons &= !1;
                        return false;
                    }
                    WM_MBUTTONDOWN => {
                        state.buttons |= 2;
                        return false;
                    }
                    WM_MBUTTONUP => {
                        state.buttons &= !2;
                        return false;
                    }
                    WM_RBUTTONDOWN => {
                        state.buttons |= 4;
                        return false;
                    }
                    WM_RBUTTONUP => {
                        state.buttons &= !4;
                        return false;
                    }
                    _ => return false,
                }
                // SAFETY: Windows supplies an aligned MSLLHOOKSTRUCT for HC_ACTION;
                // copy it before returning control to the hook chain.
                let input = unsafe { *(data as *const MSLLHOOKSTRUCT) };
                state.handle(input, |engine| (Instant::now(), engine.now()))
            })
        }));
        match result {
            Ok(true) => return 1,
            Ok(false) => {}
            Err(_) => {
                // No logging or I/O in the callback. The atomic bypass latches until
                // the user restarts the hook or explicitly changes operating mode.
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    STATE.with(|slot| {
                        if let Ok(mut slot) = slot.try_borrow_mut()
                            && let Some(state) = slot.as_mut()
                        {
                            state.engine.safety.hook_ready(false);
                            state.reset = true;
                        }
                    });
                }));
            }
        }
    }
    // SAFETY: Forward the original OS-provided arguments. The hook handle is ignored.
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

impl HookState {
    fn handle(
        &mut self,
        input: MSLLHOOKSTRUCT,
        timestamp: impl FnOnce(&Engine) -> (Instant, u64),
    ) -> bool {
        self.handle_with_cursor(input, timestamp, cursor_position)
    }

    fn handle_with_cursor(
        &mut self,
        input: MSLLHOOKSTRUCT,
        timestamp: impl FnOnce(&Engine) -> (Instant, u64),
        cursor: impl FnOnce() -> Option<Point>,
    ) -> bool {
        if input.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0 {
            if matches!(self.engine.safety.mode(), Mode::Monitor | Mode::Protect) {
                self.engine.counts.injected.fetch_add(1, Ordering::Relaxed);
            }
            self.reset = true;
            return false;
        }
        let ticket = self.engine.safety.ticket();
        let mode = Safety::ticket_mode(ticket);
        if mode == Mode::Off || !self.engine.safety.hook_ok() {
            self.reset = true;
            self.observed_rate = ObservedRate::default();
            return false;
        }
        let (start, now) = timestamp(&self.engine);
        let input_rate_hz = self.observed_rate.record(now);
        let mut config = self.engine.config();
        let monitors = self.engine.displays.load();
        let point = Point {
            x: input.pt.x,
            y: input.pt.y,
        };
        let mut verified = None;
        let mut cursor = Some(cursor);
        if self.reset || self.ticket != ticket {
            // The report itself is not a safe first baseline. On startup,
            // mode changes and after injected motion, read the real origin.
            self.detector.reset();
            if matches!(mode, Mode::Protect | Mode::Monitor)
                && config.features.intelligent
                && config.features.teleport
            {
                verified = cursor.take().and_then(|read| read());
                if let Some(origin) = verified {
                    let distance = f64::from(origin.x.abs_diff(point.x))
                        .hypot(f64::from(origin.y.abs_diff(point.y)));
                    if distance >= config.spatial_floor()
                        || config.corner_candidate(point, distance, &monitors)
                    {
                        self.detector.process(origin, now, mode, &config);
                    }
                }
            }
            self.reset = false;
            self.ticket = ticket;
        }
        if self.buttons != 0 {
            config.features.micro_jump = false;
            config.features.direction = false;
            config.features.jitter = false;
        }
        let heading =
            if self.buttons == 0 && config.features.direction && config.features.intelligent {
                self.engine.raw.heading(now)
            } else {
                None
            };
        let mut detection = self
            .detector
            .process_with_raw_heading(point, now, mode, &config, &monitors, heading);
        if detection.decision == Decision::Reject
            && self.engine.safety.can_reject(ticket)
            && !verified
                .or_else(|| cursor.and_then(|read| read()))
                .is_some_and(|actual| {
                    self.detector
                        .revalidate_cursor(actual, point, &mut detection)
                })
        {
            self.detector.synchronize(point, now);
            detection.fail_open(Reasons::CURSOR_MISMATCH);
        }
        if detection.anomaly {
            self.engine.counts.detected.fetch_add(1, Ordering::Relaxed);
        }
        self.engine.counts.observed.fetch_add(1, Ordering::Relaxed);
        // The last safety read after cursor validation commits a single decision
        // for the callback, session counters and event log.
        let reject =
            detection.decision == Decision::Reject && self.engine.safety.can_reject(ticket);
        if reject {
            self.engine
                .counts
                .suppressed
                .fetch_add(1, Ordering::Relaxed);
        } else if detection.decision == Decision::Reject {
            detection.fail_open(Reasons::SAFETY);
            self.reset = true;
        }
        let event = Telemetry {
            at_us: now,
            detection,
            processing_us: start.elapsed().as_secs_f32() * 1_000_000.0,
            input_rate_hz,
        };
        self.engine.counts.publish(&self.events, event);
        reject
    }
}

pub(super) fn cursor_position() -> Option<Point> {
    let mut actual = POINT { x: 0, y: 0 };
    // SAFETY: GetCursorPos writes a POINT to a valid stack allocation.
    if unsafe { GetCursorPos(&mut actual) } == 0 {
        return None;
    }
    Some(Point {
        x: actual.x,
        y: actual.y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{Analytics, Counts};
    use arc_swap::ArcSwap;
    use glide_engine::Config;
    use glide_settings::{Store, Totals};

    fn test_hook() -> (HookState, crossbeam_channel::Receiver<Telemetry>) {
        let (tx, rx) = crossbeam_channel::bounded(8);
        let engine = Arc::new(Engine {
            raw: Default::default(),
            safety: Safety::default(),
            started: Instant::now(),
            config: ArcSwap::from_pointee(Config::default()),
            displays: ArcSwap::from_pointee(Vec::new()),
            store: Store::at(std::env::temp_dir()),
            counts: Counts::default(),
            baseline: Totals::default(),
            analytics: std::sync::Mutex::new(Analytics::default()),
            control_window: 0.into(),
            hotkey_thread: 0.into(),
            main_window: 0.into(),
            commands: 0.into(),
            wake: async_channel::bounded(1).0,
            settings_writer: std::sync::mpsc::channel().0,
            status: std::sync::Mutex::new(None),
        });
        engine.safety.hook_ready(true);
        engine.safety.hotkey_ready(true);
        assert!(engine.safety.set_mode(Mode::Protect));
        assert!(engine.safety.can_reject(engine.safety.ticket()));
        let state = HookState {
            engine,
            events: tx,
            detector: Detector::default(),
            ticket: 0,
            reset: true,
            observed_rate: ObservedRate::default(),
            buttons: 0,
        };
        (state, rx)
    }

    #[test]
    fn visible_warp_without_physical_callback_is_reported_once() {
        for injected in [false, true] {
            let (mut state, rx) = test_hook();
            let mut audit = crate::native::CursorAudit::default();
            assert!(!audit.sample(&state.engine, Some(Point::default()), 1000));
            if injected {
                assert!(!state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: 900, y: 0 },
                        flags: LLMHF_INJECTED,
                        ..Default::default()
                    },
                    |_| (Instant::now(), 1100),
                    || None
                ));
            }
            assert!(audit.sample(&state.engine, Some(Point { x: 900, y: 0 }), 18000));
            assert!(!audit.sample(&state.engine, Some(Point { x: 900, y: 0 }), 34000));
            let recent = state.engine.recent_detections();
            assert_eq!(recent.len(), 1);
            assert_eq!(recent[0].detection.decision, Decision::ObserveOnly);
            assert_eq!(recent[0].detection.motion.distance, 900.);
            assert_eq!(
                recent[0]
                    .detection
                    .reasons
                    .labels()
                    .any(|r| r == "Injected input"),
                injected
            );
            assert_eq!(state.engine.session().suppressed, 0);
            assert!(rx.try_recv().is_err());
            state.engine.clear_history();
            state.engine.set_mode(Mode::Off);
            assert!(!audit.sample(&state.engine, Some(Point::default()), 50000));
            assert!(state.engine.recent_detections().is_empty());
        }
    }

    #[test]
    fn hot_unplug_invalidates_the_selected_calibration_mouse() {
        let (state, _rx) = test_hook();
        let engine = state.engine;
        for i in 1..=15 {
            engine
                .raw
                .record(&engine, 1, 4000 * i, Point { x: 1, y: 0 }, false, false);
        }
        let number = engine.input_health().mice[0].number;
        assert!(engine.raw.eligible(number, 60_000));
        engine.raw.remove(1);
        assert!(engine.input_health().mice.is_empty());
        assert!(!engine.raw.eligible(number, 60_001));
        assert!(engine.raw.heading(60_001).is_none());
    }

    #[test]
    fn dragging_ignores_small_spikes_but_preserves_large_teleport_protection() {
        for buttons in [0, 1, 2, 4, 7] {
            for size in [4, 19, 900] {
                let (mut state, rx) = test_hook();
                state.buttons = buttons;
                for i in 0..=24 {
                    assert!(!state.handle_with_cursor(
                        MSLLHOOKSTRUCT {
                            pt: POINT { x: i, y: 0 },
                            ..Default::default()
                        },
                        |_| (Instant::now(), i as u64 * 1000),
                        || Some(Point::default())
                    ));
                    state.engine.consume_batch(rx.try_iter());
                }
                let blocked = state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: 25, y: size },
                        ..Default::default()
                    },
                    |_| (Instant::now(), 25000),
                    || Some(Point { x: 24, y: 0 }),
                );
                assert_eq!(blocked, buttons == 0 || size == 900);
                state.engine.consume_batch(rx.try_iter());
                let snapshot = state.engine.snapshot(1, 10);
                assert_eq!(snapshot.session.suppressed, u64::from(blocked));
                assert_eq!(
                    snapshot.advanced.micro_jumps_prevented,
                    u64::from(blocked && size < 900)
                );
                assert_eq!(
                    snapshot.advanced.teleports_prevented,
                    u64::from(size == 900)
                );
            }
        }
    }

    #[test]
    fn corner_first_hook_callback_and_visible_cursor_audit() {
        let (mut state, rx) = test_hook();
        state
            .engine
            .displays
            .store(Arc::new(vec![glide_engine::Monitor {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }]));
        let origin = Point { x: 120, y: 90 };
        assert!(state.handle_with_cursor(
            MSLLHOOKSTRUCT::default(),
            |_| (Instant::now(), 1000),
            || Some(origin)
        ));
        state.engine.consume_batch(rx.try_iter());
        assert_eq!(state.engine.session().suppressed, 1);
        assert_eq!(
            state.engine.recent_detections()[0].detection.kind,
            Some(glide_engine::AnomalyKind::CornerTeleport)
        );
        let mut audit = crate::native::CursorAudit::default();
        assert!(!audit.sample(&state.engine, Some(origin), 2000));
        assert!(audit.sample(&state.engine, Some(Point::default()), 18000));
        assert_eq!(
            state.engine.recent_detections()[0].detection.decision,
            Decision::ObserveOnly
        );
        assert!(
            state.engine.recent_detections()[0]
                .detection
                .reasons
                .labels()
                .any(|r| r == "Corner proximity")
        );
        assert_eq!(state.engine.session().suppressed, 1);
    }

    #[test]
    fn cold_start_and_post_injection_use_the_current_cursor() {
        for injected in [false, true] {
            for (actual, expected) in [(Some(0), true), (Some(897), false), (None, false)] {
                let (mut state, rx) = test_hook();
                if injected {
                    assert!(!state.handle_with_cursor(
                        MSLLHOOKSTRUCT {
                            flags: LLMHF_INJECTED,
                            ..Default::default()
                        },
                        |_| (Instant::now(), 800),
                        || None
                    ));
                }
                assert_eq!(
                    state.handle_with_cursor(
                        MSLLHOOKSTRUCT {
                            pt: POINT { x: 900, y: 0 },
                            ..Default::default()
                        },
                        |_| (Instant::now(), 1000),
                        || actual.map(|x| Point { x, y: 0 })
                    ),
                    expected
                );
                assert_eq!(rx.try_recv().unwrap().detection.anomaly, expected);
            }
        }
    }

    #[test]
    fn protection_activation_does_not_lose_first_teleport() {
        for (actual, expected) in [(Some(0), true), (Some(795), false), (None, false)] {
            let (mut state, _rx) = test_hook();
            state.engine.set_mode(Mode::Monitor);
            state.handle_with_cursor(
                MSLLHOOKSTRUCT::default(),
                |_| (Instant::now(), 1000),
                || None,
            );
            assert!(state.engine.set_mode(Mode::Protect));
            assert_eq!(
                state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: 800, y: 0 },
                        ..Default::default()
                    },
                    |_| (Instant::now(), 5000),
                    || actual.map(|x| Point { x, y: 0 })
                ),
                expected
            );
        }
    }

    #[test]
    fn protection_small_desktop_drift_cannot_mask_a_large_sideways_jump() {
        for (actual, expected) in [(3, true), (158, false)] {
            let (mut state, rx) = test_hook();
            for i in 0..20 {
                state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: i, y: 0 },
                        ..Default::default()
                    },
                    |_| (Instant::now(), 1000 * i as u64),
                    || None,
                );
                rx.try_recv().unwrap();
                state.engine.counts.consumed();
            }
            assert_eq!(
                state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: 20, y: 160 },
                        ..Default::default()
                    },
                    |_| (Instant::now(), 20000),
                    || Some(Point { x: 19, y: actual })
                ),
                expected
            );
        }
    }

    #[test]
    fn protection_strong_uses_fresh_raw_direction_at_125_hz() {
        for (gap, expected) in [(1000, true), (7900, true), (31000, false)] {
            let (mut state, rx) = test_hook();
            state
                .engine
                .config
                .store(Arc::new(glide_engine::Profile::Strong.config()));
            for i in 1..=12 {
                state.engine.raw.record(
                    &state.engine,
                    1,
                    i * 8000,
                    Point { x: 2, y: 0 },
                    false,
                    false,
                );
            }
            for i in 0..=4 {
                assert!(!state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: i * 2, y: 0 },
                        ..Default::default()
                    },
                    |_| (Instant::now(), 96000 + gap - (5 - i as u64) * 8000),
                    || None
                ));
            }
            let rejected = state.handle_with_cursor(
                MSLLHOOKSTRUCT {
                    pt: POINT { x: 8, y: 26 },
                    ..Default::default()
                },
                |_| (Instant::now(), 96000 + gap),
                || Some(Point { x: 8, y: 0 }),
            );
            assert_eq!(rejected, expected, "gap={gap}");
            assert_eq!(
                rx.try_iter()
                    .last()
                    .unwrap()
                    .detection
                    .reasons
                    .labels()
                    .any(|r| r == "Raw Input heading"),
                expected
            );
        }
    }

    #[test]
    fn buffered_raw_motion_runs_without_hook_callbacks() {
        use windows_sys::Win32::UI::Input::*;
        let (state, _) = test_hook();
        let mut packets = [RAWINPUT::default(); 64];
        for packet in &mut packets {
            packet.header.dwSize = size_of::<RAWINPUT>() as u32;
            packet.header.dwType = RIM_TYPEMOUSE;
            packet.header.hDevice = std::ptr::dangling_mut::<u8>().cast();
            packet.data.mouse = RAWMOUSE {
                lLastX: 2,
                ..Default::default()
            };
        }
        packets[63].data.mouse = RAWMOUSE {
            lLastY: 30,
            ..Default::default()
        };
        crate::native::raw::drain(&state.engine, &packets, 64);
        let stats = state.engine.input_health().mice[0];
        assert_eq!(
            (stats.reports, stats.buffered, stats.transverse),
            (64, 64, 1)
        );
        assert_eq!(state.engine.counts.observed.load(Ordering::Relaxed), 0);
    }

    #[test]
    #[ignore = "interactive Windows desktop, isolated monitor only"]
    fn windows_raw_registration_and_owner_thread_recovery() {
        use crate::native::raw;
        use std::time::Duration;
        use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
        let (state, _) = test_hook();
        let engine = state.engine;
        assert!(engine.safety.set_mode(Mode::Monitor));
        engine.safety.hook_ready(false);
        let (tx, rx) = crossbeam_channel::bounded(2048);
        let owner = start(engine.clone(), tx).unwrap();
        let wait = |check: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !check() && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(check());
        };
        wait(&|| engine.safety.hook_ok());
        let id = engine.raw.owner.load(Ordering::Acquire);
        // SAFETY: The test owns this queue. No pointers or system-wide messages.
        assert_ne!(
            unsafe { PostThreadMessageW(id, raw::RESTORE_HOOK + 1, 0, 0) },
            0
        );
        std::thread::sleep(Duration::from_millis(80));
        // Feed independent movement evidence through the real watchdog,
        // without repositioning the user's cursor or sending input.
        for i in 0..9 {
            engine
                .raw
                .check_progress(&engine, 100_000 * i, Some(Point { x: i as i32, y: 0 }));
        }
        wait(&|| engine.input_health().restarts == 1);
        assert!(engine.safety.hook_ok());
        assert_eq!(engine.safety.mode(), Mode::Monitor);
        let reader = raw::start(engine.clone()).unwrap();
        wait(&|| engine.input_health().online);
        let started = Instant::now();
        let mut segment = Vec::with_capacity(32);
        let gaps = [0, 8, 125, 1000, 8000, 16000, 65500, 149000, 155000];
        let mut missed = [0; 9];
        let mut segments = 0;
        let mut live_flags = 0;
        while started.elapsed() < Duration::from_secs(6) {
            engine.consume_batch(rx.try_iter().inspect(|event| {
                live_flags += usize::from(event.detection.anomaly);
                segment.push((event.at_us, event.detection.motion.delta));
                if segment.len() == 32 {
                    // Replay only the most recent relative deltas offline. The
                    // labelled fault is never sent to the desktop or persisted.
                    for (i, gap) in gaps.into_iter().enumerate() {
                        let mut replay = Detector::default();
                        let mut pos = Point::default();
                        let config = glide_engine::Profile::Strong.config();
                        for &(time, delta) in &segment {
                            pos.x = pos.x.saturating_add(delta.x as i32);
                            pos.y = pos.y.saturating_add(delta.y as i32);
                            replay.process(pos, time, Mode::Protect, &config);
                        }
                        pos.y = pos.y.saturating_add(750);
                        let fault = replay.process(pos, event.at_us + gap, Mode::Protect, &config);
                        missed[i] += usize::from(fault.decision != Decision::Reject);
                    }
                    segment.clear();
                    segments += 1;
                }
            }));
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(reader);
        assert!(!engine.input_health().online);
        drop(owner);
        println!(
            "Live flags (unlabelled) {live_flags}, offline segments {segments}, artificial +750 px misses by interval {gaps:?}: {missed:?}"
        );
        println!(
            "monitor events {} raw devices {:?}",
            engine.session().observed,
            engine.input_health().mice
        );
        assert_eq!(engine.session().suppressed, 0);
        assert!(!engine.safety.hook_ok());
    }

    #[test]
    fn final_hook_decision_agrees_with_telemetry_after_revalidation_and_emergency() {
        for dt in [0, 8, 1000, 155_000] {
            for (actual, emergency, expected) in [
                (Some(0), false, true),
                (Some(12), false, true),
                (Some(740), false, false),
                (None, false, false),
                (Some(12), true, false),
            ] {
                let (mut state, rx) = test_hook();
                let engine = state.engine.clone();
                assert!(!state.handle_with_cursor(
                    MSLLHOOKSTRUCT::default(),
                    |_| (Instant::now(), 1000),
                    || Some(Point::default())
                ));
                let result = state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x: 750, y: 0 },
                        ..Default::default()
                    },
                    |_| (Instant::now(), 1000 + dt),
                    || {
                        if emergency {
                            engine.safety.emergency_disable();
                        }
                        actual.map(|x| Point { x, y: 0 })
                    },
                );
                assert_eq!(result, expected);
                engine.consume_batch(rx.try_iter());
                let counters = engine.snapshot(1, 10).advanced;
                assert_eq!(counters.cursor_bypasses, u64::from(!expected && !emergency));
                assert_eq!(counters.other_bypasses, u64::from(emergency));
                let d = engine.recent_detections()[0].detection;
                assert_eq!(d.decision == Decision::Reject, expected);
                assert_eq!(engine.session().suppressed, u64::from(expected));
                if expected {
                    assert_eq!(
                        state.detector.accepted_position().unwrap().x,
                        actual.unwrap()
                    );
                }
                if emergency {
                    assert!(d.reasons.labels().any(|s| s == "Safety bypass"));
                }
            }
        }
    }

    #[test]
    fn recovery_counter_excludes_baselines_and_suppressed_faults() {
        let (mut state, rx) = test_hook();
        for i in 0..4 {
            state.handle_with_cursor(
                MSLLHOOKSTRUCT {
                    pt: POINT {
                        x: if i == 0 { 0 } else { 850 },
                        y: 0,
                    },
                    ..Default::default()
                },
                |_| (Instant::now(), i * 1000),
                || Some(Point::default()),
            );
        }
        state.engine.consume_batch(rx.try_iter());
        let stats = state.engine.snapshot(1, 10).advanced;
        assert_eq!(stats.teleports_prevented, 2);
        assert_eq!(stats.recovery_bypasses, 1);
        assert_eq!(stats.other_bypasses, 0);
    }

    #[test]
    fn compressed_teleport_reaches_history_when_cursor_verification_fails() {
        let (mut state, rx) = test_hook();
        for (x, now) in [(0, 1000), (1200, 1008), (1210, 1008)] {
            assert!(!state.handle_with_cursor(
                MSLLHOOKSTRUCT {
                    pt: POINT { x, y: 0 },
                    ..Default::default()
                },
                |_| (Instant::now(), now),
                || None
            ));
        }
        let mut history = glide_charts::EventHistory::default();
        for event in rx.try_iter() {
            assert_eq!(event.detection.decision, Decision::FailOpen);
            history.record(event);
        }
        let duplicate = history.newest_first().next().unwrap().detection.motion;
        assert_eq!(duplicate.distance, 10.0);
        assert_eq!(duplicate.dt_ms, 0.0);
        assert_eq!(duplicate.speed, 0.0);
        let anomaly = history.recent_detections().next().unwrap().detection;
        assert_eq!(anomaly.motion.dt_ms, 0.008);
        assert!(anomaly.reasons.labels().any(|s| s == "Invalid interval"));
        assert_eq!(state.engine.session().detected, 1);
        assert_eq!(state.engine.session().suppressed, 0);
    }

    #[test]
    fn injected_movement_bypasses_protection_and_resets_the_motion_baseline() {
        for flag in [LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED] {
            let (mut state, rx) = test_hook();
            let mut handle = |x, flags, at_us| {
                state.handle_with_cursor(
                    MSLLHOOKSTRUCT {
                        pt: POINT { x, y: -40 },
                        flags,
                        ..Default::default()
                    },
                    |_| (Instant::now(), at_us),
                    || None,
                )
            };
            assert!(!handle(-100, 0, 10_000));
            assert!(!handle(-96, 0, 14_000));
            assert_eq!(
                rx.try_recv().unwrap().detection.decision,
                Decision::FailOpen
            );
            let tracked = rx.try_recv().unwrap().detection;
            assert_eq!(tracked.decision, Decision::Accept);
            assert_eq!(tracked.motion.distance, 4.);

            assert!(!handle(800, flag, 16_000));
            assert!(rx.try_recv().is_err(), "injected motion entered telemetry");
            assert!(!handle(-94, 0, 18_000));
            assert_eq!(
                rx.try_recv().unwrap().detection.decision,
                Decision::FailOpen
            );
            assert!(!handle(-91, 0, 22_000));
            let resumed = rx.try_recv().unwrap().detection;
            assert_eq!(resumed.decision, Decision::Accept);
            assert_eq!(resumed.motion.distance, 3.);
            let counters = state.engine.session();
            assert_eq!(counters.observed, 4);
            assert_eq!(counters.suppressed, 0);
        }
    }

    #[test]
    #[ignore = "release timing probe, run with --ignored --nocapture"]
    fn measure_native_handler() {
        for rate in [125_u64, 250, 500, 1000, 2000, 4000, 8000] {
            let (mut state, rx) = test_hook();
            let mut samples = Vec::with_capacity(32_000);
            for i in 0..33_000_u64 {
                let time = i * 1_000_000 / rate;
                let phase = time as f64 / 100_000.0;
                let input = MSLLHOOKSTRUCT {
                    pt: POINT {
                        x: (300.0 * phase.sin()) as i32,
                        y: (170.0 * (phase * 1.6).cos()) as i32,
                    },
                    ..Default::default()
                };
                let start = Instant::now();
                let rejected = state.handle_with_cursor(
                    input,
                    |_| (Instant::now(), time),
                    || Some(Point::default()),
                );
                let elapsed = start.elapsed().as_nanos();
                let event = rx.try_recv().unwrap();
                state.engine.counts.consumed();
                assert!(!rejected && !event.detection.anomaly);
                if i >= 1000 {
                    samples.push(elapsed);
                }
            }
            samples.sort_unstable();
            let mean = samples.iter().sum::<u128>() / samples.len() as u128;
            println!(
                "{rate} Hz handler ns mean={mean} p50={} p95={} p99={} max={}",
                samples[15999], samples[30399], samples[31679], samples[31999]
            );
        }
    }

    #[test]
    fn chart_backlog_preserves_a_real_detector_decision_and_resumes_after_drain() {
        use crate::native::{DETECTION_RESERVE, SAMPLE_LIMIT};
        let (mut state, _) = test_hook();
        Arc::get_mut(&mut state.engine).unwrap().started -= std::time::Duration::from_secs(2);
        let (tx, rx) = crossbeam_channel::bounded(SAMPLE_LIMIT + DETECTION_RESERVE);
        state.events = tx;
        assert!(state.engine.safety.set_mode(Mode::Monitor));
        for i in 0..=8_000 {
            let input = MSLLHOOKSTRUCT {
                pt: POINT {
                    x: i,
                    y: if i == 8_000 { 26 } else { 0 },
                },
                ..Default::default()
            };
            assert!(!state.handle_with_cursor(
                input,
                |_| (Instant::now(), i as u64 * 125),
                || Some(Point::default())
            ));
        }
        let engine = &state.engine;
        assert_eq!(engine.session().observed, 8_001);
        assert_eq!(engine.session().detected, 1);
        assert_eq!(engine.session().dropped, 8_000 - SAMPLE_LIMIT as u64);
        engine.consume_batch(rx.try_iter());
        assert_eq!(engine.counts.pending.load(Ordering::Relaxed), 0);
        let recent = engine.recent_detections();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].at_us, 1_000_000);
        assert_eq!(engine.history()[0].at_us, 1_000_000);
        assert!(
            engine
                .snapshot(10, 100)
                .advanced
                .largest_detected_displacement
                >= 26.
        );
        let mut normal = recent[0];
        normal.detection = Default::default();
        normal.at_us += 125;
        engine.counts.publish(&state.events, normal);
        engine.consume_batch(rx.try_iter());
        assert_eq!(engine.history()[0].at_us, normal.at_us);
        assert_eq!(engine.recent_detections().len(), 1);
    }

    #[test]
    fn detection_reserve_is_bounded_and_does_not_reorder_or_resurrect_cleared_rows() {
        use crate::native::{DETECTION_RESERVE, SAMPLE_LIMIT};
        let (mut state, _) = test_hook();
        Arc::get_mut(&mut state.engine).unwrap().started -= std::time::Duration::from_secs(1);
        let engine = &state.engine;
        let capacity = SAMPLE_LIMIT + DETECTION_RESERVE;
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        for i in 0..=capacity {
            let mut event = Telemetry {
                at_us: i as u64,
                detection: Default::default(),
                processing_us: 0.,
                input_rate_hz: 0,
            };
            event.detection.anomaly = i >= SAMPLE_LIMIT;
            engine.counts.publish(&tx, event);
        }
        assert_eq!(engine.session().dropped, 1);
        assert_eq!(
            engine.counts.pending.load(Ordering::Relaxed) as usize,
            capacity
        );
        engine.consume_batch(rx.try_iter().take(capacity - 1));
        assert_eq!(engine.recent_detections()[0].at_us, (capacity - 2) as u64);
        engine.clear_history();
        engine.consume_batch(rx.try_iter());
        assert!(engine.recent_detections().is_empty());
        assert!(engine.history().is_empty());
        assert_eq!(engine.counts.pending.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn full_telemetry_queue_drops_the_new_sample() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let counts = Counts::default();
        for at_us in [10, 20] {
            counts.publish(
                &tx,
                Telemetry {
                    at_us,
                    detection: Default::default(),
                    processing_us: 0.0,
                    input_rate_hz: 0,
                },
            );
        }
        assert_eq!(rx.try_recv().unwrap().at_us, 10);
        assert!(rx.try_recv().is_err());
        assert_eq!(counts.dropped.load(Ordering::Relaxed), 1);
    }
}
