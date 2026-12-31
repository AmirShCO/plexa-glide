//! Mouse-only Raw Input on a dedicated message thread. The hook never locks this state.
use super::{Engine, hook};
use glide_core::{Point, robust_stats};
use glide_engine::Mode;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::*,
        WindowsAndMessaging::{PostThreadMessageW, WM_APP},
    },
};

pub(super) const RESTORE_HOOK: u32 = WM_APP + 30;
const MAX_MICE: usize = 16;

fn identity(device: usize) -> u64 {
    let mut name = [0u16; 1024];
    let mut n = name.len() as u32;
    // SAFETY: RIDI_DEVICENAME measures capacity in UTF-16 code units. The
    // handle belongs to Windows and no reference escapes this call.
    let len = unsafe {
        GetRawInputDeviceInfoW(
            device as _,
            RIDI_DEVICENAME,
            name.as_mut_ptr().cast(),
            &mut n,
        )
    };
    if len == 0 || len as usize > name.len() {
        return 0;
    }
    // Stable local lookup key only. Never save the full hardware path.
    name[..len as usize]
        .iter()
        .fold(14695981039346656037u64, |h, c| {
            (h ^ u64::from(*c)).wrapping_mul(1099511628211)
        })
}

pub(super) fn register(window: HWND) -> bool {
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: window,
    };
    // SAFETY: The target belongs to this thread and the array contains exactly one valid element.
    unsafe { RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

pub(super) fn unregister() {
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: RIDEV_REMOVE,
        ..Default::default()
    };
    // SAFETY: RIDEV_REMOVE requires a null target and this thread owns the registration.
    unsafe {
        RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32);
    }
}

fn driver_rate(device: usize) -> u32 {
    let mut bytes = size_of::<RID_DEVICE_INFO>() as u32;
    let mut info = RID_DEVICE_INFO {
        cbSize: bytes,
        ..Default::default()
    };
    // SAFETY: The OS validates the borrowed device handle. Read the mouse union
    // member only after a successful query and a mouse type check.
    unsafe {
        if GetRawInputDeviceInfoW(
            device as _,
            RIDI_DEVICEINFO,
            (&raw mut info).cast(),
            &mut bytes,
        ) == u32::MAX
            || info.dwType != RIM_TYPEMOUSE
        {
            0
        } else {
            info.Anonymous.mouse.dwSampleRate
        }
    }
}

pub(super) fn start(
    engine: std::sync::Arc<Engine>,
) -> std::io::Result<super::shell::MessageThread> {
    use std::ptr::null_mut;
    use windows_sys::{Win32::UI::WindowsAndMessaging::*, w};
    super::shell::MessageThread::spawn("glide-raw", move || {
        // SAFETY: System window class. Only this thread uses and destroys the HWND.
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Glide raw"),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        if window.is_null() {
            return;
        }
        if register(window) {
            engine.raw.online.store(true, Ordering::Release);
            let mut msg = MSG::default();
            let mut buffer = [RAWINPUT::default(); 64];
            // SAFETY: Initialized MSG belongs to this queue. Include WM_QUIT.
            while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                if msg.message == WM_INPUT {
                    read(&engine, msg.lParam);
                    // GetMessage already removed the current report. Bound the
                    // drain so device notifications and shutdown cannot starve.
                    for _ in 0..4 {
                        let mut bytes = size_of_val(&buffer) as u32;
                        // SAFETY: Native x64 RAWINPUT alignment, exact writable capacity.
                        let n = unsafe {
                            GetRawInputBuffer(
                                buffer.as_mut_ptr(),
                                &mut bytes,
                                size_of::<RAWINPUTHEADER>() as u32,
                            )
                        };
                        if n == 0 || n == u32::MAX {
                            break;
                        }
                        drain(&engine, &buffer, n);
                    }
                } else if msg.message == WM_INPUT_DEVICE_CHANGE
                    && msg.wParam == GIDC_REMOVAL as usize
                {
                    engine.raw.remove(msg.lParam as usize);
                    engine.refresh_data();
                }
                // SAFETY: Dispatch the retrieved WM_INPUT for standard cleanup.
                unsafe { DispatchMessageW(&msg) };
            }
            engine.raw.online.store(false, Ordering::Release);
            unregister();
        }
        // SAFETY: No further messages are read after this call.
        unsafe { DestroyWindow(window) };
    })
}

pub(super) fn drain(engine: &Engine, buffer: &[RAWINPUT], count: u32) {
    // Native x64 mouse-only registration. Stop on any unexpected stride.
    for packet in buffer.iter().take(count as usize) {
        if packet.header.dwSize as usize != size_of::<RAWINPUT>()
            || packet.header.dwType != RIM_TYPEMOUSE
        {
            break;
        }
        if engine.safety.is_shutdown() || engine.safety.mode() == Mode::Off {
            break;
        }
        ingest_packet(engine, packet, true);
    }
}

pub(super) fn read(engine: &Engine, handle: isize) {
    if engine.safety.is_shutdown() || engine.safety.mode() == Mode::Off {
        return;
    }
    let mut packet = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: WM_INPUT supplies a handle for the duration of dispatch. The aligned
    // stack buffer is sized for a mouse report and the API is given its exact size.
    let bytes = unsafe {
        GetRawInputData(
            handle as _,
            RID_INPUT,
            (&raw mut packet).cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if bytes == u32::MAX
        || bytes < (size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>()) as u32
        || packet.header.dwType != RIM_TYPEMOUSE
        || packet.header.hDevice.is_null()
    {
        return;
    }
    ingest_packet(engine, &packet, false);
}

fn ingest_packet(engine: &Engine, packet: &RAWINPUT, buffered: bool) {
    if packet.header.hDevice.is_null() {
        return;
    }
    // SAFETY: Both read paths check the byte count and mouse type.
    let mouse = unsafe { packet.data.mouse };
    let absolute = mouse.usFlags & MOUSE_MOVE_ABSOLUTE != 0;
    if !absolute && mouse.lLastX == 0 && mouse.lLastY == 0 {
        return;
    }
    engine.raw.record(
        engine,
        packet.header.hDevice as usize,
        engine.now(),
        Point {
            x: mouse.lLastX,
            y: mouse.lLastY,
        },
        absolute,
        buffered,
    );
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MouseStats {
    pub identity: u64,
    pub absolute: bool,
    pub mean_interval_us: f64,
    pub stability: f64,
    pub number: u32,
    pub driver_hz: u32,
    pub motion_hz: u32,
    pub peak_hz: u32,
    pub outliers: u64,
    pub reports: u64,
    pub buffered: u64,
    pub transverse: u64,
    pub dpi: Option<u32>,
    pub measuring: bool,
    pub invalid_sweep: bool,
}

pub struct InputHealth {
    pub online: bool,
    pub restarts: u32,
    pub pending: bool,
    pub mice: Vec<MouseStats>,
}

#[derive(Default)]
struct Sweep {
    start: u64,
    x: i64,
    y: i64,
    distance: f64,
}

#[derive(Default)]
struct Device {
    heading: u8,
    streak: u8,
    streak_at: u64,
    absolute_origin: Option<Point>,
    strain: f64,
    key: usize,
    stats: MouseStats,
    last: u64,
    window: u64,
    count: u32,
    steps: [f64; 32],
    n: usize,
    sweep: Option<Sweep>,
}

impl Device {
    fn ingest(&mut self, now: u64, x: i32, y: i32, absolute: bool) {
        if absolute != self.stats.absolute {
            self.stats = MouseStats {
                absolute,
                number: self.stats.number,
                identity: self.stats.identity,
                driver_hz: self.stats.driver_hz,
                ..Default::default()
            };
            self.absolute_origin = None;
            self.streak = 0;
            self.heading = 0;
            self.n = 0;
            self.sweep = None;
            self.strain = 0.;
        }
        if absolute {
            let Some(prev) = self.absolute_origin.replace(Point { x, y }) else {
                return;
            };
            if prev.x != x || prev.y != y {
                self.update(now, x.saturating_sub(prev.x), y.saturating_sub(prev.y));
            }
        } else {
            self.update(now, x, y);
        }
    }
    fn finish_sweep(&mut self, now: u64) {
        if let Some(s) = &self.sweep
            && now >= s.start + 5_000_000
        {
            let travel = (s.x as f64).hypot(s.y as f64);
            self.stats.invalid_sweep =
                travel < 100.0 || travel < s.distance * 0.85 || travel > 200_000.0;
            if !self.stats.invalid_sweep {
                self.stats.dpi = Some((travel / 2.0).round() as u32);
            }
            self.sweep = None;
            self.stats.measuring = false;
        }
    }

    fn update(&mut self, now: u64, dx: i32, dy: i32) {
        self.finish_sweep(now);
        let dt = now.saturating_sub(self.last);
        if self.stats.reports != 0 && dt > 0 && dt <= 250_000 {
            if self.stats.mean_interval_us == 0. {
                self.stats.mean_interval_us = dt as f64;
            }
            self.stats.mean_interval_us += 0.05 * (dt as f64 - self.stats.mean_interval_us);
        }
        self.strain *= (-(dt as f64) / 800_000.).exp();
        self.stats.stability = 100. * (1. - self.strain);
        if self.stats.reports == 0 || now.saturating_sub(self.last) > 250_000 {
            self.window = now;
            self.count = 0;
            self.streak = 0;
            self.heading = 0;
            self.n = 0;
            self.stats.motion_hz = 0;
        }
        self.last = now;
        self.stats.reports += 1;
        let elapsed = now.saturating_sub(self.window);
        if elapsed >= 250_000 {
            self.stats.motion_hz = (u64::from(self.count) * 1_000_000 / elapsed) as u32;
            self.stats.peak_hz = self.stats.peak_hz.max(self.stats.motion_hz);
            self.window = now;
            self.count = 0;
        }
        self.count = self.count.saturating_add(1);
        let step = f64::from(dx).hypot(f64::from(dy));
        if let Some(s) = self.sweep.as_mut()
            && now >= s.start
        {
            s.x += i64::from(dx);
            s.y += i64::from(dy);
            s.distance += step;
        }
        // Only transfer direction across coordinate systems. A single large
        // count never authorizes blocking a desktop report.
        let (x, y) = (i64::from(dx), i64::from(dy));
        let axis = if x.abs() > 4 * y.abs() {
            if x > 0 { 1 } else { 2 }
        } else if y.abs() > 4 * x.abs() {
            if y > 0 { 3 } else { 4 }
        } else {
            0
        };
        let transverse =
            self.streak >= 8 && dt <= 10_000 && axis != 0 && (axis <= 2) != (self.heading <= 2);
        let lateral = transverse
            && step
                >= self
                    .stats
                    .dpi
                    .map_or(12., |dpi| (f64::from(dpi) * 0.01).max(8.));
        let minimum = self
            .stats
            .dpi
            .map_or(48., |dpi| (f64::from(dpi) * 0.04).max(24.));
        if self.n >= 8 && (lateral || (self.n >= 12 && step >= minimum)) {
            let mut scratch = self.steps;
            let (median, mad) = robust_stats(&mut scratch[..self.n.min(32)]);
            let spike = lateral && step >= (median * 6.).max(median + 8. * mad.max(1.));
            if spike
                || (step >= minimum
                    && self.n >= 12
                    && step > (median * 8.).max(median + 12. * mad.max(1.)))
            {
                if spike {
                    self.stats.transverse += 1;
                }
                self.streak = 0;
                self.stats.outliers += 1;
                self.strain = (self.strain + 0.12).min(1.);
                self.stats.stability = 100. * (1. - self.strain);
                return;
            }
        }
        if axis != self.heading || axis == 0 || dt > 10_000 {
            self.streak = 0;
            self.heading = axis;
        }
        if axis != 0 {
            self.streak = self.streak.saturating_add(1);
            self.streak_at = now;
        }
        self.steps[self.n % 32] = step;
        self.n = self.n.wrapping_add(1);
    }
}

#[derive(Default)]
struct Watch {
    last_check: u64,
    last_hook: u64,
    last_position: Option<Point>,
    silent_steps: u8,
    retry_after: u64,
}

impl Watch {
    fn check(&mut self, now: u64, observed: u64, cursor: Option<Point>) -> bool {
        let gap = now.saturating_sub(self.last_check);
        self.last_check = now;
        if gap > 350_000
            || observed != self.last_hook
            || cursor.is_none()
            || self.last_position == cursor
            || now < self.retry_after
        {
            self.silent_steps = 0;
        } else {
            self.silent_steps += 1;
        }
        self.last_position = cursor;
        self.last_hook = observed;
        if self.silent_steps < 8 {
            return false;
        }
        self.silent_steps = 0;
        self.retry_after = now.saturating_add(5_000_000);
        true
    }
}

#[derive(Default)]
struct Devices {
    mice: Vec<Device>,
    next: u32,
    watch: Watch,
}

#[derive(Default)]
pub(super) struct RawMonitor {
    direction: AtomicU64,
    active: AtomicU32,
    active_at: AtomicU64,
    changed_at: AtomicU64,
    pub online: AtomicBool,
    pub owner: AtomicU32,
    pub restarts: AtomicU32,
    requested: AtomicBool,
    at_count: AtomicU64,
    devices: Mutex<Devices>,
}

impl RawMonitor {
    // One atomic snapshot prevents mixing time, cadence and direction
    // across devices. The lifetime covers one report plus delivery jitter.
    fn encode_heading(now: u64, axis: u8, interval_us: f64) -> u64 {
        let ticks = (interval_us * 1.25 / 500.).ceil().clamp(3., 20.) as u64;
        (now << 8) | (ticks << 3) | u64::from(axis)
    }
    pub(super) fn heading(&self, now: u64) -> Option<Point> {
        let word = self.direction.load(Ordering::Acquire);
        let lifetime = ((word >> 3) & 31) * 500;
        if word == 0 || now.checked_sub(word >> 8)? > lifetime {
            return None;
        }
        match word & 7 {
            1 => Some(Point { x: 1, y: 0 }),
            2 => Some(Point { x: -1, y: 0 }),
            3 => Some(Point { x: 0, y: 1 }),
            4 => Some(Point { x: 0, y: -1 }),
            _ => None,
        }
    }
    pub fn remove(&self, key: usize) {
        let mut data = self.devices.lock().unwrap_or_else(|e| e.into_inner());
        let active = self.active.load(Ordering::Acquire);
        if active == 0
            || data
                .mice
                .iter()
                .any(|m| m.key == key && m.stats.number == active)
        {
            self.direction.store(0, Ordering::Release);
            self.active.store(0, Ordering::Release);
            self.active_at.store(0, Ordering::Release);
            self.changed_at.store(0, Ordering::Release);
        }
        data.mice.retain(|m| m.key != key);
    }

    pub(super) fn eligible(&self, number: u32, time: u64) -> bool {
        number == 0
            || (self.active.load(Ordering::Acquire) == number
                && time.abs_diff(self.active_at.load(Ordering::Acquire)) < 100_000
                && time.saturating_sub(self.changed_at.load(Ordering::Acquire)) >= 50_000)
    }

    pub(super) fn record(
        &self,
        engine: &Engine,
        key: usize,
        now: u64,
        delta: Point,
        absolute: bool,
        buffered: bool,
    ) {
        let mut data = self.devices.lock().unwrap_or_else(|e| e.into_inner());
        let index = data
            .mice
            .iter()
            .position(|m| m.key == key)
            .unwrap_or_else(|| {
                if data.mice.len() == MAX_MICE {
                    let oldest = data
                        .mice
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, m)| m.last)
                        .map_or(0, |(i, _)| i);
                    data.mice.swap_remove(oldest);
                }
                data.next = data.next.wrapping_add(1);
                let identity = identity(key);
                let config = engine.config();
                let stats = MouseStats {
                    identity,
                    dpi: (identity != 0 && config.device_id == identity && config.device_dpi > 0)
                        .then_some(config.device_dpi),
                    number: data.next,
                    driver_hz: driver_rate(key),
                    ..Default::default()
                };
                data.mice.push(Device {
                    key,
                    stats,
                    ..Default::default()
                });
                data.mice.len() - 1
            });
        let mouse = &mut data.mice[index];
        mouse.ingest(now, delta.x, delta.y, absolute);
        if buffered {
            mouse.stats.buffered += 1;
        }
        if mouse.last != now {
            self.direction.store(0, Ordering::Release);
            return;
        }
        let number = mouse.stats.number;
        if self.active.load(Ordering::Relaxed) != number {
            self.changed_at.store(now, Ordering::Release);
            self.active.store(number, Ordering::Release);
        }
        let direction = if !absolute
            && !buffered
            && mouse.streak >= 8
            && mouse.streak_at == now
            && now.saturating_sub(self.changed_at.load(Ordering::Relaxed)) >= 50_000
        {
            Self::encode_heading(now, mouse.heading, mouse.stats.mean_interval_us)
        } else {
            0
        };
        self.direction.store(direction, Ordering::Release);
        self.active_at.store(now, Ordering::Release);
        if now.saturating_sub(data.watch.last_check) < 100_000 {
            return;
        }
        drop(data);
        self.check_progress(engine, now, hook::cursor_position());
    }

    pub(super) fn check_progress(&self, engine: &Engine, now: u64, cursor: Option<Point>) {
        let observed = engine.counts.observed.load(Ordering::Relaxed);
        let stalled = self
            .devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .watch
            .check(now, observed, cursor);
        if stalled {
            self.request_recovery(engine, observed);
        }
    }

    fn request_recovery(&self, engine: &Engine, observed: u64) {
        let id = self.owner.load(Ordering::Acquire);
        if id != 0 && !self.requested.load(Ordering::Acquire) {
            self.at_count.store(observed, Ordering::Release);
            self.requested.store(true, Ordering::Release);
            // SAFETY: The owner published a prepared queue and receives no pointers.
            if unsafe { PostThreadMessageW(id, RESTORE_HOOK, 0, 0) } == 0 {
                self.requested.store(false, Ordering::Release);
                engine.error("Mouse hook recovery request failed.".into());
            }
            engine.refresh_data();
        }
    }

    pub fn take_request(&self, engine: &Engine) -> bool {
        self.requested.swap(false, Ordering::AcqRel)
            && !engine.safety.is_shutdown()
            && engine.safety.mode() != Mode::Off
            && self.at_count.load(Ordering::Acquire)
                == engine.counts.observed.load(Ordering::Relaxed)
    }
}

impl Engine {
    pub fn input_health(&self) -> InputHealth {
        let now = self.now();
        let mut data = self.raw.devices.lock().unwrap_or_else(|e| e.into_inner());
        let mice = data
            .mice
            .iter_mut()
            .map(|device| {
                device.finish_sweep(now);
                let mut stats = device.stats;
                if now.saturating_sub(device.last) > 300_000 {
                    stats.motion_hz = 0;
                }
                stats
            })
            .collect();
        InputHealth {
            online: self.raw.online.load(Ordering::Acquire),
            restarts: self.raw.restarts.load(Ordering::Relaxed),
            pending: self.raw.requested.load(Ordering::Acquire),
            mice,
        }
    }

    pub fn measure_dpi(&self, number: u32) {
        let mut data = self.raw.devices.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(device) = data
            .mice
            .iter_mut()
            .find(|m| m.stats.number == number && !m.stats.absolute)
        {
            device.sweep = Some(Sweep {
                start: self.now(),
                ..Default::default()
            });
            device.stats.measuring = true;
            device.stats.invalid_sweep = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_devices_rebase_each_coordinate_system() {
        let mut mouse = Device::default();
        mouse.ingest(10, 50000, 50000, true);
        assert_eq!(mouse.stats.reports, 0);
        mouse.ingest(20, 50003, 50004, true);
        assert_eq!(mouse.steps[0], 5.);
        mouse.ingest(30, 1, 0, false);
        assert_eq!(mouse.steps[0], 1.);
        assert_eq!(mouse.stats.reports, 1);
        assert!(!mouse.stats.absolute);
    }

    #[test]
    fn selected_device_needs_a_stable_recent_activity_window() {
        let raw = RawMonitor::default();
        raw.active.store(2, Ordering::Relaxed);
        raw.active_at.store(90000, Ordering::Relaxed);
        raw.changed_at.store(1000, Ordering::Relaxed);
        assert!(!raw.eligible(1, 90000));
        assert!(!raw.eligible(2, 10000));
        assert!(raw.eligible(2, 90000));
        assert!(!raw.eligible(2, 300000));
    }

    #[test]
    fn recovery_requires_independent_motion_and_no_callback_progress() {
        let mut watch = Watch::default();
        for i in 0..40 {
            assert!(!watch.check(i * 100_000, i, Some(Point { x: i as i32, y: 0 })));
        }
        for i in 40..60 {
            assert!(!watch.check(i * 100_000, 40, Some(Point::default())));
        }
        for i in 60..68 {
            assert_eq!(
                watch.check(i * 100_000, 40, Some(Point { x: i as i32, y: 0 })),
                i == 67
            );
        }
        for i in 68..115 {
            assert!(!watch.check(i * 100_000, 40, Some(Point { x: i as i32, y: 0 })));
        }
        for i in 115..150 {
            assert!(!watch.check(i * 100_000, 40, None));
        }
    }

    #[test]
    fn raw_heading_expires_and_spikes_do_not_extend_it() {
        let raw = RawMonitor::default();
        raw.direction.store(
            RawMonitor::encode_heading(10_000, 1, 125.),
            Ordering::Release,
        );
        assert_eq!(raw.heading(10_125).unwrap().x, 1);
        assert!(raw.heading(9999).is_none());
        assert!(raw.heading(11_501).is_none());
        raw.remove(1);
        assert!(raw.heading(10_126).is_none());
        for hz in [125, 250, 500, 1000, 2000, 4000, 8000] {
            let mut mouse = Device::default();
            for i in 1..=16 {
                mouse.ingest(i * 1_000_000 / hz, 2, 0, false);
            }
            assert_eq!(mouse.stats.outliers, 0);
            mouse.ingest(17 * 1_000_000 / hz, 0, 28, false);
            assert_eq!(mouse.stats.transverse, 1);
            assert_eq!(mouse.streak, 0);
        }
    }

    #[test]
    fn raw_counts_keep_separate_rates_noise_floors_and_distance_estimates() {
        let mut gaming = Device::default();
        let mut desk = Device::default();
        for i in 0..=8000 {
            gaming.update(i * 125, 1, 0);
            if i % 64 == 0 {
                desk.update(i * 125, 60, 0);
            }
        }
        assert_eq!(gaming.stats.motion_hz, 8000);
        assert_eq!(desk.stats.motion_hz, 125);
        gaming.update(1_000_125, 60, 0);
        desk.update(1_008_000, 60, 0);
        assert_eq!(gaming.stats.outliers, 1);
        assert_eq!(desk.stats.outliers, 0);
        gaming.sweep = Some(Sweep {
            start: 2_000_000,
            ..Default::default()
        });
        for i in 0..3200 {
            gaming.update(2_000_000 + i * 125, 1, 0);
        }
        gaming.finish_sweep(7_000_000);
        assert_eq!(gaming.stats.dpi, Some(1600));
        assert_eq!(desk.stats.dpi, None);
        gaming.sweep = Some(Sweep {
            start: 8_000_000,
            ..Default::default()
        });
        gaming.update(8_100_000, 1000, 0);
        gaming.update(8_200_000, -900, 0);
        gaming.finish_sweep(13_000_000);
        assert!(gaming.stats.invalid_sweep);
        assert_eq!(gaming.stats.dpi, Some(1600));
    }
}
