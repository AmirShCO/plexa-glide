use glide_engine::Monitor;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{LPARAM, POINT, RECT},
    Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFO,
        MonitorFromPoint,
    },
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS},
};

pub(super) fn read() -> Vec<Monitor> {
    // SAFETY: The call is synchronous and supplies a pointer to the stack-owned
    // vector for the lifetime of the enumeration.
    unsafe {
        let mut monitors: Vec<Monitor> =
            Vec::with_capacity(GetSystemMetrics(SM_CMONITORS).clamp(0, 32) as usize);
        if EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            (&mut monitors as *mut Vec<Monitor>) as LPARAM,
        ) == 0
        {
            monitors.clear();
        }
        monitors.sort_unstable_by_key(|m| (m.left, m.top, m.right, m.bottom));
        monitors
    }
}

unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `data` is the unique vector pointer supplied by read. The output
    // structure is initialized to the required size.
    unsafe {
        if GetMonitorInfoW(handle, &mut info) != 0 {
            let r = info.rcMonitor;
            if r.left < r.right
                && r.top < r.bottom
                && MonitorFromPoint(
                    POINT {
                        x: r.left,
                        y: r.top,
                    },
                    MONITOR_DEFAULTTONULL,
                ) == handle
            {
                let displays = &mut *(data as *mut Vec<Monitor>);
                if displays.len() == 32 {
                    return 1;
                }
                displays.push(Monitor {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                });
            }
        }
    }
    1
}
