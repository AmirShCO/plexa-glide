use glide_engine::{Detector, Mode, Profile};
use glide_simulator::{RATES, evaluate, read_csv, synthetic};

#[test]
fn completed_high_rate_calibration_reuses_analysis_and_accepts_late_reports() {
    use glide_core::Motion;
    use glide_engine::Calibration;
    let mut session = Calibration::default();
    session.start(0);
    let report = |timestamp_us| Motion {
        timestamp_us,
        dt_ms: 0.125,
        speed: if (19_000_000..20_000_000).contains(&timestamp_us) {
            20.0
        } else {
            4.0
        },
        acceleration: 1.0,
        prediction_error: 0.25,
        ..Motion::default()
    };
    for i in 0..199_960 {
        session.record(report(i * 125));
    }
    let now = 25_000_000;
    let initial = session.recommend(now, Profile::Adaptive.config()).unwrap();
    assert_eq!(initial.samples, 4_999);
    assert_eq!(initial.config.calibrated_speed, 27.0);
    session.record(report(24_995_000));
    let updated = session.recommend(now, Profile::Adaptive.config()).unwrap();
    assert_eq!(updated.samples, 5_000);
    assert_eq!(updated.median_interval_ms, 0.125);
    let allocations = allocation_counter::measure(|| {
        for profile in Profile::ALL {
            let config = profile.config();
            let result = session.recommend(now, config).unwrap();
            assert_eq!(result.config.score, config.score);
            assert_eq!(
                result.config.automatic_thresholds,
                config.automatic_thresholds
            );
            assert_eq!(result.config.calibrated_speed, 27.0);
        }
    });
    assert_eq!(allocations.count_total, 0);
    session.start(now);
    assert!(
        session
            .recommend(now * 2, Profile::Adaptive.config())
            .is_none()
    );
}

#[test]
fn adaptive_low_rate_sweeps_preserve_clean_reports_and_isolate_spikes() {
    for hz in [125, 250] {
        let result = evaluate(synthetic(hz, 16), &Profile::Adaptive.config());
        assert_eq!(result.fp, 0, "{hz} Hz: {result:?}");
        assert!(result.recall() >= 0.95, "{hz} Hz: {result:?}");
    }
}

#[test]
fn all_nominal_rates_preserve_synthetic_legitimate_motion() {
    for rate in RATES {
        let frames = || synthetic(rate, 12);
        let light = evaluate(frames(), &Profile::Light.config());
        let balanced = evaluate(frames(), &Profile::Balanced.config());
        let strong = evaluate(frames(), &Profile::Strong.config());
        assert_eq!(balanced.fp, 0, "{rate} Hz: {balanced:?}");
        assert!(balanced.recall() >= 0.5, "{rate} Hz: {balanced:?}");
        assert!(
            light.tp <= balanced.tp && balanced.tp <= strong.tp,
            "{rate} Hz: {light:?} {balanced:?} {strong:?}"
        );
    }
}

#[test]
fn labelled_axis_fixture_replays_with_negative_coordinates() {
    let frames = read_csv(&include_bytes!("../datasets/vertical-jump.csv")[..])
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    let result = evaluate(frames, &Profile::Balanced.config());
    assert_eq!(result.tp, 1);
    assert_eq!(result.fp, 0);
    assert_eq!(result.missed, 0);
}

#[test]
fn malformed_label_is_rejected() {
    assert!(read_csv(&b"0,0,0,2\n"[..]).next().unwrap().is_err());
}

#[test]
fn only_explicit_session_boundaries_rebase_unrelated_tracks() {
    for marker in ["# session", "# pause", ""] {
        let input = format!("us,x,y,jump\n0,0,0,0\n{marker}\n252000,1200,0,0\n");
        let frames = read_csv(input.as_bytes())
            .collect::<std::io::Result<Vec<_>>>()
            .unwrap();
        let result = evaluate(frames, &Profile::Strong.config());
        assert_eq!(result.fp, usize::from(marker != "# session"));
    }
}

#[test]
fn advanced_fixture_preserves_curves_and_flicks_while_detecting_axis_errors_and_teleports() {
    let frames = read_csv(&include_bytes!("../datasets/advanced-movement.csv")[..])
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    let result = evaluate(frames, &Profile::Adaptive.config());
    assert_eq!(
        (result.tp, result.fp, result.tn, result.missed),
        (12, 0, 256, 0)
    );
}

#[test]
fn corner_detection_remains_allocation_free_at_all_rates() {
    let config = Profile::Strong.config();
    let screens = [glide_engine::Monitor {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }];
    let mut detector = Detector::default();
    let mut rejected = 0;
    let allocation = allocation_counter::measure(|| {
        for hz in RATES {
            for _ in 0..100 {
                detector.reset();
                detector.process_with_monitors(
                    glide_core::Point { x: 120, y: 90 },
                    0,
                    Mode::Protect,
                    &config,
                    &screens,
                );
                let event = detector.process_with_monitors(
                    glide_core::Point::default(),
                    1_000_000 / hz,
                    Mode::Protect,
                    &config,
                    &screens,
                );
                rejected += usize::from(event.decision == glide_engine::Decision::Reject);
            }
        }
    });
    assert_eq!(allocation.count_total, 0);
    assert_eq!(rejected, 700);
}

#[test]
fn detector_allocates_nothing_during_replay() {
    let events: Vec<_> = RATES
        .into_iter()
        .flat_map(|rate| synthetic(rate, 4))
        .collect();
    let config = Profile::Balanced.config();
    let mut detector = Detector::default();
    let allocation = allocation_counter::measure(|| {
        for event in &events {
            std::hint::black_box(detector.process(event.point, event.us, Mode::Protect, &config));
        }
    });
    assert_eq!(allocation.count_total, 0);
    assert_eq!(allocation.bytes_total, 0);
}
