use glide_engine::Mode;
use glide_windows::LaunchOptions;

#[test]
fn explicit_disable_takes_priority_over_sign_in_and_monitor_mode() {
    let options = LaunchOptions::parse([
        "--autostart",
        "--monitor-only",
        "--disable-protection",
        "--minimized",
    ]);
    assert!(options.autostart);
    assert!(options.minimized);
    assert_eq!(options.requested_mode(), Some(Mode::Off));
}

#[test]
fn a_manual_launch_does_not_request_protection() {
    assert_eq!(LaunchOptions::default().requested_mode(), None);
    assert_eq!(
        LaunchOptions::parse(["--monitor-only"]).requested_mode(),
        Some(Mode::Monitor)
    );
}
