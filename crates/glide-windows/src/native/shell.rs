use super::{BALANCED, EXIT, Engine, LIGHT, OPEN, OPEN_SETTINGS, STRONG};
use crate::LaunchOptions;
use glide_engine::Mode;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    io,
    os::windows::ffi::OsStrExt,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{null, null_mut},
    sync::{Arc, atomic::Ordering, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, HWND,
            LPARAM, LRESULT, POINT, WPARAM,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
                RegGetValueW, RegSetKeyValueW,
            },
            RemoteDesktop::{
                NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
                WTSUnRegisterSessionNotification,
            },
            Threading::{CreateMutexW, GetCurrentThreadId},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
            },
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    w,
};

const TRAY: u32 = WM_APP + 1;
const REFRESH: u32 = WM_APP + 2;
const RESTORE: u32 = WM_APP + 3;
const RETRY_EMERGENCY_SHORTCUT: u32 = WM_APP + 4;
const DISABLE_PROTECTION: u32 = WM_APP + 5;
const MONITOR_ONLY: u32 = WM_APP + 6;
const STARTUP_NOTICE: u32 = WM_APP + 7;
const MODE_ACK: usize = 1;
const CLASS: *const u16 = w!("Plexa.Glide.Tray.v1");
const NAME: *const u16 = w!("Plexa Glide Control");
const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVAL_KEY: *const u16 =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const STARTUP_NAME: *const u16 = w!("PlexaGlide");
const LEGACY_NAME: *const u16 = w!("Plexa Glide");

pub(super) struct Instance(HANDLE);

impl Instance {
    pub fn acquire(options: LaunchOptions) -> io::Result<Option<Self>> {
        // SAFETY: Per-monitor DPI awareness is requested before any app window is
        // created. CreateMutexW copies the static name and returns an owned handle.
        let (handle, exists) = unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let handle = CreateMutexW(null(), 0, w!("Local\\Plexa.Glide.Instance.v1"));
            (handle, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let instance = Self(handle);
        if exists {
            let message = match options.requested_mode() {
                Some(Mode::Off) => DISABLE_PROTECTION,
                Some(Mode::Monitor) => MONITOR_ONLY,
                _ if options.autostart || options.minimized => return Ok(None),
                _ => RESTORE,
            };
            for _ in 0..80 {
                // SAFETY: Both class and title are static NUL-terminated strings.
                let window = unsafe { FindWindowW(CLASS, NAME) };
                if !window.is_null() {
                    // SAFETY: These private messages carry no pointers. For a mode
                    // request, the receiver returns an acknowledgement via Windows.
                    if message == RESTORE && unsafe { PostMessageW(window, message, 0, 0) } != 0 {
                        return Ok(None);
                    }
                    if message != RESTORE {
                        let mut acknowledgment = 0;
                        let delivered = unsafe {
                            SendMessageTimeoutW(
                                window,
                                message,
                                0,
                                0,
                                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                                500,
                                &mut acknowledgment,
                            )
                        };
                        if delivered != 0 && acknowledgment == MODE_ACK {
                            return Ok(None);
                        }
                        return Err(io::Error::other(
                            "The running Plexa Glide instance did not acknowledge the requested mode. Use Ctrl + Alt + Shift + G for emergency disable.",
                        ));
                    }
                }
                thread::sleep(Duration::from_millis(25));
            }
            return Err(io::Error::other(
                "Plexa Glide is already running but did not respond",
            ));
        }
        Ok(Some(instance))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: The mutex handle came from CreateMutexW and is uniquely owned.
        unsafe { CloseHandle(self.0) };
    }
}

pub(super) struct MessageThread {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl MessageThread {
    pub fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let (ready, receiver) = mpsc::sync_channel(0);
        let thread = thread::Builder::new().name(name.into()).spawn(move || {
            let mut message = MSG::default();
            // SAFETY: PeekMessage initializes the calling thread's queue; the
            // output MSG lives on this thread's stack.
            let id = unsafe {
                PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
                GetCurrentThreadId()
            };
            let _ = ready.send(id);
            body();
        })?;
        let id = receiver.recv().map_err(io::Error::other)?;
        Ok(Self {
            id,
            thread: Some(thread),
        })
    }
}

impl Drop for MessageThread {
    fn drop(&mut self) {
        // SAFETY: The destination queue was created before its ID was published.
        // A terminated thread simply rejects the message.
        unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(super) fn pump() {
    pump_with(|_| false);
}

pub(super) fn pump_with(mut thread_message: impl FnMut(u32) -> bool) {
    let mut message = MSG::default();
    loop {
        // SAFETY: The output MSG lives on this thread and is initialized on success.
        if unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } <= 0 {
            break;
        }
        if message.hwnd.is_null() && thread_message(message.message) {
            continue;
        }
        // SAFETY: GetMessageW populated the message before dispatch.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn register_emergency_shortcut() -> bool {
    // SAFETY: Called on the hotkey thread, which owns the registration and its message queue.
    (unsafe {
        RegisterHotKey(
            null_mut(),
            1,
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            u32::from(b'G'),
        )
    }) != 0
}

pub(super) fn retry_emergency_shortcut(thread_id: u32) {
    if thread_id != 0 {
        // SAFETY: The hotkey thread initialized its queue before publishing this ID.
        // The message has no payload and a closed queue will reject it.
        unsafe { PostThreadMessageW(thread_id, RETRY_EMERGENCY_SHORTCUT, 0, 0) };
    }
}

pub(super) fn start_hotkeys(engine: Arc<Engine>) -> io::Result<MessageThread> {
    MessageThread::spawn("glide-hotkeys", move || {
        let mut emergency = register_emergency_shortcut();
        let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        // SAFETY: Null HWND targets this thread's message queue. The IDs are unique
        // within the thread and are unregistered once on teardown.
        let (thread_id, toggle, monitor) = unsafe {
            (
                GetCurrentThreadId(),
                RegisterHotKey(null_mut(), 2, modifiers, u32::from(b'G')) != 0,
                RegisterHotKey(null_mut(), 3, modifiers, u32::from(b'M')) != 0,
            )
        };
        engine.safety.hotkey_ready(emergency);
        engine.hotkey_thread.store(thread_id, Ordering::Release);
        if !toggle || !monitor {
            engine.error("One or more optional mode shortcuts are already registered by another application.".into());
        }
        engine.refresh();
        let mut message = MSG::default();
        loop {
            // SAFETY: The output MSG lives on this thread's stack.
            if unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } <= 0 {
                break;
            }
            if message.message == RETRY_EMERGENCY_SHORTCUT && !emergency {
                emergency = register_emergency_shortcut();
                engine.safety.hotkey_ready(emergency);
                engine.refresh();
            }
            if message.message == WM_HOTKEY {
                match message.wParam {
                    1 => engine.safety.emergency_disable(),
                    2 => {
                        if emergency {
                            engine.safety.toggle();
                        } else {
                            emergency = register_emergency_shortcut();
                            engine.safety.hotkey_ready(emergency);
                        }
                    }
                    3 if engine.safety.mode() != Mode::Calibrate => {
                        engine.safety.set_mode(Mode::Monitor);
                    }
                    _ => {}
                }
                engine.refresh();
            }
        }
        engine.hotkey_thread.store(0, Ordering::Release);
        engine.safety.hotkey_ready(false);
        for (id, registered) in [(1, emergency), (2, toggle), (3, monitor)] {
            if registered {
                // SAFETY: This is the same owning thread and ID used for registration.
                unsafe { UnregisterHotKey(null_mut(), id) };
            }
        }
    })
}

thread_local! {
    static TRAY_ENGINE: RefCell<Option<Arc<Engine>>> = const { RefCell::new(None) };
    static TRAY_ICON: Cell<u16> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn start_tray(engine: Arc<Engine>) -> io::Result<MessageThread> {
    MessageThread::spawn("glide-tray", move || {
        TRAY_ENGINE.with(|slot| slot.replace(Some(engine.clone())));
        // SAFETY: The class uses a static name and a callback with the required ABI.
        // The hidden top-level window is owned by the current thread.
        let (window, module, registered) = unsafe {
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                lpszClassName: CLASS,
                ..WNDCLASSW::default()
            };
            let registered = RegisterClassW(&class) != 0;
            let window = if registered {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    CLASS,
                    NAME,
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    module,
                    null(),
                )
            } else {
                null_mut()
            };
            (window, module, registered)
        };
        if window.is_null() {
            engine.error(format!(
                "Tray window could not be created: {}",
                io::Error::last_os_error()
            ));
        } else {
            // SAFETY: The tray window is live and owned by this thread.
            unsafe {
                WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
                TASKBAR_CREATED.with(|slot| slot.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
                ChangeWindowMessageFilterEx(window, RESTORE, MSGFLT_ALLOW, null_mut());
                ChangeWindowMessageFilterEx(window, DISABLE_PROTECTION, MSGFLT_ALLOW, null_mut());
                ChangeWindowMessageFilterEx(window, MONITOR_ONLY, MSGFLT_ALLOW, null_mut());
            }
            if set_icon(window, &engine, NIM_ADD) {
                engine
                    .control_window
                    .store(window as isize, Ordering::Release);
            } else {
                engine.error("Windows could not add the tray icon.".into());
            }
            pump();
            engine.control_window.store(0, Ordering::Release);
            let icon = icon_info(window);
            // SAFETY: These are the matching release operations for the tray entry,
            // session registration and window. The NOTIFYICONDATA buffer is valid.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &icon);
                WTSUnRegisterSessionNotification(window);
                DestroyWindow(window);
            }
        }
        if registered {
            // SAFETY: Its window is already destroyed, and this module owns the class.
            unsafe { UnregisterClassW(CLASS, module) };
        }
        TRAY_ENGINE.with(|slot| slot.replace(None));
    })
}

pub(super) fn refresh_tray(window: isize) {
    if window != 0 {
        // SAFETY: No pointers are passed. Windows owns validation of the HWND.
        unsafe { PostMessageW(window as HWND, REFRESH, 0, 0) };
    }
}

pub(super) fn startup_notice(window: isize) {
    if window != 0 {
        // SAFETY: The window is a borrowed tray HWND and no pointers are passed.
        unsafe { PostMessageW(window as HWND, STARTUP_NOTICE, 0, 0) };
    }
}

pub(super) fn is_minimized(window: isize) -> bool {
    // SAFETY: IsIconic queries a borrowed HWND and tolerates an invalid window.
    window != 0 && unsafe { IsIconic(window as HWND) != 0 || IsWindowVisible(window as HWND) == 0 }
}

pub(super) fn hide_window(window: isize) {
    if window != 0 {
        // SAFETY: This posts a visibility request to a borrowed HWND.
        unsafe { ShowWindowAsync(window as HWND, SW_HIDE) };
    }
}

pub(super) fn restore_window(window: isize) {
    if window == 0 {
        return;
    }
    // SAFETY: ShowWindowAsync and SetForegroundWindow accept a borrowed HWND and
    // do not dereference Rust data or wait for the window thread.
    unsafe {
        let window = window as HWND;
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE);
        }
        if IsWindowVisible(window) == 0 {
            ShowWindowAsync(window, SW_SHOW);
        }
        SetForegroundWindow(window);
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = catch_unwind(AssertUnwindSafe(|| {
        TRAY_ENGINE.with(|slot| {
            let engine = slot.borrow().clone()?;
            match message {
                TRAY if lparam as u32 == WM_LBUTTONDBLCLK || lparam as u32 == WM_LBUTTONUP => {
                    engine.command(OPEN)
                }
                TRAY if lparam as u32 == WM_RBUTTONUP => tray_menu(window, &engine),
                REFRESH => {
                    set_icon(window, &engine, NIM_MODIFY);
                }
                RESTORE => engine.command(OPEN),
                DISABLE_PROTECTION => {
                    engine.safety.emergency_disable();
                    engine.refresh();
                    return Some(MODE_ACK as LRESULT);
                }
                MONITOR_ONLY => {
                    return Some(if engine.set_mode(Mode::Monitor) {
                        MODE_ACK as LRESULT
                    } else {
                        0
                    });
                }
                STARTUP_NOTICE => {
                    let mut icon = icon_info(window);
                    icon.uFlags = NIF_INFO;
                    let text = if engine.safety.mode() == Mode::Protect {
                        "Protection is enabled."
                    } else {
                        "Started with protection off."
                    };
                    for (unit, slot) in "Plexa Glide"
                        .encode_utf16()
                        .zip(icon.szInfoTitle.iter_mut())
                    {
                        *slot = unit;
                    }
                    for (unit, slot) in text.encode_utf16().zip(icon.szInfo.iter_mut()) {
                        *slot = unit;
                    }
                    // SAFETY: The initialized notification structure is borrowed for the call.
                    unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) };
                }
                WM_DISPLAYCHANGE => engine.refresh_displays(),
                WM_WTSSESSION_CHANGE | WM_POWERBROADCAST | WM_SETTINGCHANGE => {
                    engine.refresh_displays()
                }
                other if other != 0 && TASKBAR_CREATED.with(Cell::get) == other => {
                    if set_icon(window, &engine, NIM_ADD) {
                        engine
                            .control_window
                            .store(window as isize, Ordering::Release);
                    }
                }
                _ => return None,
            }
            Some(0)
        })
    }));
    if let Ok(Some(result)) = handled {
        return result;
    }
    // SAFETY: The original Win32 arguments are valid for the default procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn icon_info(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..NOTIFYICONDATAW::default()
    }
}

fn set_icon(window: HWND, engine: &Engine, operation: u32) -> bool {
    let (id, text) = if !engine.safety.hook_ok() {
        (106, "Engine unavailable")
    } else {
        match engine.safety.mode() {
            Mode::Protect => (102, "Protection enabled"),
            Mode::Monitor => (103, "Monitor only"),
            Mode::Off => (104, "Disabled"),
            Mode::Calibrate => (105, "Calibration"),
        }
    };
    if operation == NIM_MODIFY && TRAY_ICON.with(Cell::get) == id {
        return true;
    }
    let mut data = icon_info(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY;
    let display = format!("Plexa Glide · {text}");
    for (out, unit) in data.szTip.iter_mut().zip(display.encode_utf16()) {
        *out = unit;
    }
    // SAFETY: Resource IDs are passed as Win32 integer resources. LR_SHARED
    // transfers no icon ownership. The fallback icon is also shared.
    let success = unsafe {
        data.hIcon = LoadImageW(
            GetModuleHandleW(null()),
            id as usize as *const u16,
            IMAGE_ICON,
            16,
            16,
            LR_SHARED,
        );
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        Shell_NotifyIconW(operation, &data) != 0
    };
    if success {
        TRAY_ICON.with(|slot| slot.set(id));
    }
    success
}

fn tray_menu(window: HWND, engine: &Engine) {
    let mode = engine.safety.mode();
    let protect_flag = if engine.safety.hook_ok() && mode != Mode::Calibrate {
        0
    } else {
        MF_GRAYED
    };
    let rows = [
        (1, 0, w!("Open Plexa Glide")),
        (
            2,
            protect_flag | if mode == Mode::Protect { MF_CHECKED } else { 0 },
            if engine.safety.hotkey_ok() {
                w!("Enable Protection")
            } else {
                w!("Retry emergency shortcut")
            },
        ),
        (
            3,
            if mode == Mode::Monitor { MF_CHECKED } else { 0 },
            w!("Monitor Only"),
        ),
        (
            4,
            if mode == Mode::Off { MF_CHECKED } else { 0 },
            w!("Disable Protection"),
        ),
        (0, MF_SEPARATOR, null()),
        (5, 0, w!("Light")),
        (6, 0, w!("Balanced")),
        (7, 0, w!("Strong")),
        (0, MF_SEPARATOR, null()),
        (8, 0, w!("Settings")),
        (9, 0, w!("Exit")),
    ];
    // SAFETY: The popup handle is owned by this function and destroyed after the
    // menu returns. All labels are static or null for separator items.
    let selection = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (id, flags, label) in rows {
            AppendMenuW(menu, flags, id, label);
        }
        let mut position = POINT { x: 0, y: 0 };
        GetCursorPos(&mut position);
        if IsWindowVisible(window) == 0 {
            ShowWindowAsync(window, SW_SHOW);
        }
        SetForegroundWindow(window);
        let selection = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            position.x,
            position.y,
            0,
            window,
            null(),
        );
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        selection
    };
    match selection {
        1 => engine.command(OPEN),
        2 => {
            engine.set_mode(Mode::Protect);
        }
        3 => {
            engine.set_mode(Mode::Monitor);
        }
        4 => {
            engine.set_mode(Mode::Off);
        }
        5 => engine.command(LIGHT),
        6 => engine.command(BALANCED),
        7 => engine.command(STRONG),
        8 => engine.command(OPEN_SETTINGS),
        9 => {
            engine.safety.shutdown();
            engine.command(EXIT);
        }
        _ => {}
    }
}

fn startup_command(exe: &std::path::Path) -> Vec<u16> {
    [u16::from(b'"')]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain("\" --autostart".encode_utf16())
        .chain([0])
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupRegistration {
    Missing,
    Registered,
    DisabledByWindows,
    DifferentExecutable,
    Legacy,
}

impl StartupRegistration {
    pub fn present(self) -> bool {
        self != Self::Missing
    }
}

fn registry_result(status: u32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn registered_command(key: *const u16, name: *const u16) -> io::Result<Option<Vec<u16>>> {
    let mut command = vec![0u16; 1024];
    let mut bytes = (command.len() * 2) as u32;
    // SAFETY: The buffer has the advertised size and the registry names are static.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            null_mut(),
            command.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    registry_result(status)?;
    command.truncate(bytes as usize / 2);
    Ok(Some(command))
}

fn disabled_by_windows(name: *const u16) -> bool {
    let mut state = [0u8; 32];
    let mut bytes = state.len() as u32;
    // SAFETY: Approval metadata is read only. This optional Explorer key may be absent.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVAL_KEY,
            name,
            RRF_RT_REG_BINARY,
            null_mut(),
            state.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    status == 0 && bytes == 12 && matches!(&state[..4], [3 | 7, 0, 0, 0])
}

pub fn startup_registration() -> io::Result<StartupRegistration> {
    if let Some(command) = registered_command(RUN_KEY, STARTUP_NAME)? {
        if disabled_by_windows(STARTUP_NAME) {
            return Ok(StartupRegistration::DisabledByWindows);
        }
        return Ok(if command == startup_command(&std::env::current_exe()?) {
            StartupRegistration::Registered
        } else {
            StartupRegistration::DifferentExecutable
        });
    }
    Ok(if registered_command(RUN_KEY, LEGACY_NAME)?.is_none() {
        StartupRegistration::Missing
    } else if disabled_by_windows(LEGACY_NAME) {
        StartupRegistration::DisabledByWindows
    } else {
        StartupRegistration::Legacy
    })
}

fn remove_registration(key: *const u16, name: *const u16) -> io::Result<()> {
    // SAFETY: Both registry strings are NUL-terminated for the duration of the call.
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) };
    if status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        registry_result(status)
    }
}

fn write_registration(key: *const u16, name: *const u16, command: &[u16]) -> io::Result<()> {
    // SAFETY: The command is NUL-terminated and the byte count includes the terminator.
    registry_result(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            REG_SZ,
            command.as_ptr().cast::<c_void>(),
            std::mem::size_of_val(command) as u32,
        )
    })
}

pub fn set_startup(enabled: bool) -> io::Result<()> {
    if enabled {
        if disabled_by_windows(LEGACY_NAME) && registered_command(RUN_KEY, LEGACY_NAME)?.is_some() {
            return Err(io::Error::other(
                "Enable the existing Plexa Glide entry in Windows Startup Apps before updating it.",
            ));
        }
        let command = startup_command(&std::env::current_exe()?);
        if command.len() > 260 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Windows sign-in startup requires a shorter executable path.",
            ));
        }
        let old = registered_command(RUN_KEY, STARTUP_NAME)?;
        write_registration(RUN_KEY, STARTUP_NAME, &command)?;
        if registered_command(RUN_KEY, STARTUP_NAME)? != Some(command) {
            return Err(io::Error::other(
                "Windows did not retain the startup command.",
            ));
        }
        if let Err(error) = remove_registration(RUN_KEY, LEGACY_NAME) {
            if let Some(old) = old {
                write_registration(RUN_KEY, STARTUP_NAME, &old)?;
            } else {
                remove_registration(RUN_KEY, STARTUP_NAME)?;
            }
            return Err(error);
        }
    } else {
        remove_registration(RUN_KEY, STARTUP_NAME)?;
        remove_registration(RUN_KEY, LEGACY_NAME)?;
        if startup_registration()?.present() {
            return Err(io::Error::other("The startup entry is still present."));
        }
    }
    Ok(())
}

pub fn startup_enabled() -> bool {
    startup_registration().is_ok_and(StartupRegistration::present)
}

pub fn show_error(message: &str) {
    let wide: Vec<u16> = message
        .encode_utf16()
        .filter(|unit| *unit != 0)
        .chain([0])
        .collect();
    // SAFETY: The modal API borrows these NUL-terminated strings for the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide.as_ptr(),
            w!("Plexa Glide"),
            MB_OK | MB_ICONERROR,
        )
    };
}

#[cfg(test)]
mod startup_tests {
    use super::*;
    use std::path::Path;
    use windows_sys::Win32::System::Registry::RegDeleteKeyW;

    #[test]
    fn verifies_unicode_command_updates_and_removes_only_our_value() {
        struct Key(Vec<u16>);
        impl Drop for Key {
            fn drop(&mut self) {
                // SAFETY: This uniquely named test key contains no subkeys.
                unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr()) };
            }
        }
        let key = Key(format!(
            "Software\\PlexaGlideStartupTest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )
        .encode_utf16()
        .chain([0])
        .collect());
        let key_path = key.0.as_ptr();
        let first = startup_command(Path::new("C:\\Portable Tools\\پوشه\\Plexa Glide.exe"));
        let moved = startup_command(Path::new("D:\\New Location\\Plexa Glide.exe"));
        assert_eq!(
            String::from_utf16_lossy(&first[..first.len() - 1]),
            "\"C:\\Portable Tools\\پوشه\\Plexa Glide.exe\" --autostart"
        );
        assert_eq!(registered_command(key_path, STARTUP_NAME).unwrap(), None);
        write_registration(key_path, STARTUP_NAME, &first).unwrap();
        assert_eq!(
            registered_command(key_path, STARTUP_NAME).unwrap(),
            Some(first)
        );
        write_registration(key_path, STARTUP_NAME, &moved).unwrap();
        assert_eq!(
            registered_command(key_path, STARTUP_NAME).unwrap(),
            Some(moved.clone())
        );
        write_registration(key_path, w!("Unrelated"), &moved).unwrap();
        remove_registration(key_path, STARTUP_NAME).unwrap();
        remove_registration(key_path, STARTUP_NAME).unwrap();
        assert_eq!(registered_command(key_path, STARTUP_NAME).unwrap(), None);
        assert_eq!(
            registered_command(key_path, w!("Unrelated")).unwrap(),
            Some(moved)
        );
    }
}
