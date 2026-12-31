use glide_engine::Mode;
use glide_windows::Safety;

#[test]
fn protection_requires_hook_and_emergency_registration() {
    let gate = Safety::default();
    assert_eq!(gate.mode(), Mode::Monitor);
    assert!(!gate.set_mode(Mode::Protect));
    gate.hook_ready(true);
    assert!(!gate.set_mode(Mode::Protect));
    gate.hotkey_ready(true);
    assert!(gate.set_mode(Mode::Protect));
    gate.hotkey_ready(false);
    assert_eq!(gate.mode(), Mode::Monitor);
}

#[test]
fn emergency_latches_until_explicit_enable_and_invalidates_old_decision() {
    let gate = Safety::default();
    gate.hook_ready(true);
    gate.hotkey_ready(true);
    assert!(gate.set_mode(Mode::Protect));
    let old = gate.ticket();
    assert!(gate.can_reject(old));
    gate.emergency_disable();
    assert_eq!(gate.mode(), Mode::Off);
    assert!(!gate.toggle());
    assert!(gate.set_mode(Mode::Monitor));
    assert!(!gate.toggle());
    assert!(gate.set_mode(Mode::Protect));
    assert!(!gate.can_reject(old));
    assert!(gate.can_reject(gate.ticket()));
    gate.shutdown();
    assert!(!gate.set_mode(Mode::Protect));
    assert!(!gate.can_reject(gate.ticket()));
}

#[test]
fn calibration_cannot_be_interrupted_by_toggle() {
    let gate = Safety::default();
    gate.hook_ready(true);
    gate.hotkey_ready(true);
    assert!(gate.set_mode(Mode::Calibrate));
    assert!(!gate.toggle());
    assert!(!gate.set_mode(Mode::Protect));
    assert_eq!(gate.mode(), Mode::Calibrate);
    gate.emergency_disable();
    assert_eq!(gate.mode(), Mode::Off);
}
