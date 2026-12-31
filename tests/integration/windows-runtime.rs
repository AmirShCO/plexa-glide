#![cfg(windows)]

use glide_engine::Mode;
use glide_settings::{StartupDelay, Store};
use glide_windows::{LaunchOptions, OPEN, start, start_with};
use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT,
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SendInput, UnregisterHotKey, VK_CONTROL,
    VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

struct ShortcutReservation;

impl ShortcutReservation {
    fn acquire() -> Self {
        // SAFETY: The thread owns this registration until the guard goes out of scope.
        let registered = unsafe {
            RegisterHotKey(
                null_mut(),
                17,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                u32::from(b'G'),
            )
        };
        assert_ne!(
            registered, 0,
            "the emergency shortcut must initially be free"
        );
        Self
    }
}

impl Drop for ShortcutReservation {
    fn drop(&mut self) {
        // SAFETY: Drop runs on the same test thread that acquired the registration.
        unsafe { UnregisterHotKey(null_mut(), 17) };
    }
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "Windows condition timed out");
        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop, free shortcuts, and isolated LOCALAPPDATA"]
fn starts_hook_and_tray_routes_second_launch_and_shuts_down() {
    assert_eq!(
        std::env::var("PLEXA_GLIDE_TEST_INSTANCE").as_deref(),
        Ok("1")
    );
    let (instance, _) = start()
        .unwrap()
        .expect("no other instance should be running");
    let engine = instance.engine.clone();
    wait_until(|| {
        engine.safety.hook_ok() && engine.safety.hotkey_ok() && engine.can_close_to_tray()
    });
    assert_eq!(engine.safety.mode(), Mode::Monitor);
    assert!(start().unwrap().is_none());
    wait_until(|| engine.commands() & OPEN != 0);
    assert!(engine.set_mode(Mode::Protect));
    let ticket = engine.safety.ticket();
    press_emergency_shortcut();
    wait_until(|| engine.safety.emergency());
    assert!(!engine.safety.can_reject(ticket));
    assert_eq!(engine.safety.mode(), Mode::Off);
    drop(instance);
    assert!(engine.safety.is_shutdown());
    assert!(!engine.safety.hook_ok());
    assert!(!engine.safety.hotkey_ok());
    assert!(engine.store.directory().join("statistics.json").is_file());
}

#[test]
#[ignore = "requires an interactive Windows desktop, free shortcuts, and isolated LOCALAPPDATA"]
fn protection_stays_off_during_a_shortcut_conflict_and_can_recover() {
    assert_eq!(
        std::env::var("PLEXA_GLIDE_TEST_INSTANCE").as_deref(),
        Ok("1")
    );
    let reservation = ShortcutReservation::acquire();
    let (instance, _) = start()
        .unwrap()
        .expect("no other instance should be running");
    let engine = &instance.engine;
    wait_until(|| {
        engine.safety.hook_ok()
            && engine
                .status()
                .is_some_and(|status| status.contains("Emergency shortcut"))
    });
    assert_eq!(engine.safety.mode(), Mode::Monitor);
    assert!(!engine.safety.set_mode(Mode::Protect));
    drop(reservation);
    assert!(!engine.set_mode(Mode::Protect));
    wait_until(|| engine.safety.hotkey_ok());
    assert_eq!(engine.safety.mode(), Mode::Monitor);
    assert!(engine.set_mode(Mode::Protect));
    assert!(engine.safety.can_reject(engine.safety.ticket()));
}

#[test]
#[ignore = "requires an interactive Windows desktop, free shortcuts, and isolated LOCALAPPDATA"]
fn sign_in_options_and_duplicate_emergency_disable_are_applied() {
    assert_eq!(
        std::env::var("PLEXA_GLIDE_TEST_INSTANCE").as_deref(),
        Ok("1")
    );
    let store = Store::local().unwrap();
    let mut settings = store.load().unwrap().0;
    settings.startup_protection = true;
    settings.startup_delay = StartupDelay::Three;
    store.save(&settings).unwrap();
    let options = LaunchOptions::parse(["--autostart"]);
    let (runtime, _) = start_with(options).unwrap().expect("isolated instance");
    let engine = &runtime.engine;
    wait_until(|| engine.startup_ready() && engine.can_close_to_tray());
    assert_eq!(runtime.startup.delay, Duration::from_secs(3));
    assert!(runtime.startup.minimized);
    assert_eq!(engine.safety.mode(), Mode::Monitor);
    engine.finish_launch(runtime.startup);
    assert!(engine.safety.can_reject(engine.safety.ticket()));
    assert!(
        start_with(LaunchOptions::parse(["--disable-protection"]))
            .unwrap()
            .is_none()
    );
    assert_eq!(engine.safety.mode(), Mode::Off);
    assert!(engine.safety.emergency());
    engine.finish_launch(runtime.startup);
    assert_eq!(engine.safety.mode(), Mode::Off);
}

fn press_emergency_shortcut() {
    let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, u16::from(b'G')];
    for key in keys.into_iter().chain([VK_LWIN, VK_RWIN]) {
        // SAFETY: These valid virtual-key queries read only the current state.
        assert!(
            unsafe { GetAsyncKeyState(i32::from(key)) } >= 0,
            "release shortcut keys before the test"
        );
    }
    let event = |key, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let downs = keys.map(|key| event(key, 0));
    let ups = [keys[3], keys[2], keys[1], keys[0]].map(|key| event(key, KEYEVENTF_KEYUP));
    let input = [downs, ups].concat();
    let size = size_of::<INPUT>() as i32;
    // SAFETY: Both arrays hold fully initialized INPUT records for the app's own
    // registered shortcut. Each key-down has a matching release.
    let sent = unsafe { SendInput(input.len() as u32, input.as_ptr(), size) };
    if sent != input.len() as u32 && sent != 0 {
        // SAFETY: Release any modifiers left pressed by a partial submission.
        unsafe { SendInput(ups.len() as u32, ups.as_ptr(), size) };
    }
    assert_eq!(
        sent,
        input.len() as u32,
        "the interactive input desktop must accept the test shortcut"
    );
}
