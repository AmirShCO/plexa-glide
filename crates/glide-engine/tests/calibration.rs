use glide_core::Motion;
use glide_engine::{Calibration, Config, Stage};

#[test]
fn stage_boundaries_are_clock_based() {
    let mut calibration = Calibration::default();
    calibration.start(1_000);
    assert_eq!(calibration.stage(5_000_999), Some(Stage::Slow));
    assert_eq!(calibration.stage(5_001_000), Some(Stage::Normal));
    assert_eq!(calibration.stage(15_001_000), Some(Stage::Fast));
    assert_eq!(calibration.stage(20_001_000), Some(Stage::Turns));
    assert_eq!(calibration.stage(25_001_000), Some(Stage::Complete));
    assert!(
        calibration
            .recommend(25_001_000, Config::default())
            .is_none()
    );
}

#[test]
fn recommendations_require_movement_in_every_stage() {
    let mut calibration = Calibration::default();
    calibration.start(0);
    for (offset, speed) in [
        (0, 1.0),
        (5_000_000, 5.0),
        (15_000_000, 24.0),
        (20_000_000, 12.0),
    ] {
        for index in 1..=60 {
            calibration.record(Motion {
                timestamp_us: offset + index * 10_000,
                dt_ms: 4.0,
                speed,
                acceleration: 2.0,
                prediction_error: 12.0,
                ..Motion::default()
            });
        }
    }
    let recommendation = calibration
        .recommend(25_000_000, Config::default())
        .unwrap();
    assert!(recommendation.config.calibrated_speed > 24.0);
    assert!(recommendation.config.is_valid());
    assert_eq!(recommendation.samples, 240);
    calibration.cancel();
    assert!(
        calibration
            .recommend(25_100_000, Config::default())
            .is_none()
    );
}
