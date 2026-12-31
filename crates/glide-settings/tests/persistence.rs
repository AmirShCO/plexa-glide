use glide_engine::Profile;
use glide_settings::{Settings, StartupDelay, Store};

#[test]
fn corner_preferences_survive_profile_changes_reset_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    for enabled in [false, true] {
        let mut settings = Settings::default();
        let mut flags = settings.config().features;
        flags.corner = enabled;
        settings.detection_features = Some(flags);
        for profile in Profile::ALL {
            settings.profile = profile;
            settings.reset_calibration();
            store.save(&settings).unwrap();
            let restored = store.load().unwrap().0;
            assert_eq!(restored.config().features.corner, enabled);
            assert!(restored.config().features.teleport);
        }
    }
}

#[test]
fn resetting_measurements_preserves_the_selected_profile_and_custom_tuning() {
    for profile in Profile::ALL {
        let mut settings = Settings::default();
        settings.profile = profile;
        settings.custom.score = 0.72;
        settings.custom.features.micro_jump = false;
        let before = settings.custom;
        settings.custom.calibrated_speed = 3.0;
        settings.custom.calibrated_acceleration = 1.1;
        settings.custom.calibrated_prediction_speed = 2.0;
        settings.reset_calibration();
        assert_eq!(settings.profile, profile);
        assert_eq!(settings.custom, before);
    }
}

#[test]
fn applying_named_profile_restores_switches_and_calibration_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    let mut settings = Settings::default();
    let mut saved = settings.config();
    saved.features.micro_jump = false;
    saved.features.jitter = true;
    saved.calibrated_speed = 15.0;
    saved.calibrated_acceleration = 3.0;
    saved.calibrated_prediction_speed = 2.0;
    store.save_profile("Desk", &saved).unwrap();
    settings.detection_features = Some(Default::default());
    settings.apply_named_profile(store.load_profile("Desk").unwrap());
    assert_eq!(settings.config(), saved);
    store.save(&settings).unwrap();
    let restored = store.load().unwrap().0;
    assert_eq!(restored.startup_profile(), Profile::Custom);
    assert_eq!(restored.config(), saved);
}

#[test]
fn atomically_replaces_existing_settings() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    store.save(&Settings::default()).unwrap();
    let mut changed = Settings::default();
    changed.profile = Profile::Light;
    changed.collapsed = true;
    store.save(&changed).unwrap();
    assert_eq!(store.load().unwrap().0, changed);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn corrupted_file_is_preserved_and_defaults_recovered() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    std::fs::write(dir.path().join("settings.json"), b"{").unwrap();
    let (settings, backup) = store.load().unwrap();
    assert_eq!(settings, Settings::default());
    assert_eq!(std::fs::read(backup.unwrap()).unwrap(), b"{");
}

#[test]
fn future_versions_are_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    let path = dir.path().join("settings.json");
    std::fs::write(&path, br#"{"schema":99}"#).unwrap();
    assert!(store.load().is_err());
    assert!(store.save(&Settings::default()).is_err());
    assert!(path.exists());
}

#[test]
fn legacy_settings_get_safe_startup_defaults_and_new_preferences_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    std::fs::write(
        dir.path().join("settings.json"),
        br#"{"schema":1,"profile":"Strong"}"#,
    )
    .unwrap();
    let mut settings = store.load().unwrap().0;
    assert_eq!(settings.startup_profile(), Profile::Strong);
    assert!(settings.startup_minimized);
    assert!(!settings.startup);
    assert!(!settings.startup_protection);
    settings.startup_delay = StartupDelay::Thirty;
    settings.startup_notification = true;
    settings.startup_restore_profile = false;
    assert_eq!(settings.startup_profile(), Profile::Adaptive);
    store.save(&settings).unwrap();
    assert_eq!(store.load().unwrap().0, settings);
}

#[test]
fn startup_recovery_counts_incomplete_attempts_and_clears_after_success() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path());
    for attempt in 0..3 {
        assert_eq!(store.begin_startup().unwrap(), attempt);
    }
    store.finish_startup().unwrap();
    assert_eq!(store.begin_startup().unwrap(), 0);
}
