use glide_core::{Motion, Point};
use glide_engine::{Calibration, Config, Decision, Detector, Mode, Stage};

#[test]
fn raw_heading_requires_independent_screen_evidence() {
    for (heading, reject) in [
        (None, false),
        (Some(Point { x: -1, y: 0 }), false),
        (Some(Point { x: 1, y: 0 }), true),
    ] {
        let mut detector = Detector::default();
        let cfg = Config::default();
        for i in 0..=4 {
            let event = detector.process_with_raw_heading(
                Point { x: 2 * i, y: 0 },
                1000 * i as u64,
                Mode::Protect,
                &cfg,
                &[],
                heading,
            );
            assert!(!event.anomaly);
        }
        let event = detector.process_with_raw_heading(
            Point { x: 8, y: 26 },
            5000,
            Mode::Protect,
            &cfg,
            &[],
            heading,
        );
        assert_eq!(event.decision == Decision::Reject, reject, "{event:?}");
        assert_eq!(
            event.reasons.labels().any(|r| r == "Raw Input heading"),
            reject
        );
    }
}

#[test]
fn protection_sparse_queued_and_delayed_sideways_steps() {
    let cfg = glide_engine::Profile::Strong.config();
    let mut misses = Vec::new();
    for period in [8000, 4000, 2000, 1000, 500, 250, 125] {
        for delay in [0, 8, period, period * 2] {
            for (dx, dy) in [(0, 26), (0, 76), (75, 130), (-108, -160)] {
                let mut d = Detector::default();
                for i in 0..=18 {
                    let event = d.process(
                        Point { x: i * 2, y: 0 },
                        period * i as u64,
                        Mode::Protect,
                        &cfg,
                    );
                    assert!(!event.anomaly);
                }
                let event = d.process(
                    Point { x: 36 + dx, y: dy },
                    18 * period + delay,
                    Mode::Protect,
                    &cfg,
                );
                if event.decision != Decision::Reject {
                    misses.push((period, delay, dx, dy));
                }
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}

#[test]
fn protection_rejects_isolated_diagonal_during_slow_tracking_but_respects_flicks() {
    for profile in [
        glide_engine::Profile::Adaptive,
        glide_engine::Profile::Strong,
    ] {
        let cfg = profile.config();
        for ramp in [false, true] {
            let mut d = Detector::default();
            let mut x = 0;
            for (i, step) in [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 12, 27, 55]
                .into_iter()
                .enumerate()
            {
                x += if ramp { step } else { 2 };
                assert!(
                    !d.process(Point { x, y: x }, i as u64 * 8000, Mode::Protect, &cfg)
                        .anomaly
                );
            }
            let event = d.process(
                Point {
                    x: x + 110,
                    y: x + 110,
                },
                19 * 8000,
                Mode::Protect,
                &cfg,
            );
            assert_eq!(event.decision == Decision::Reject, !ramp, "{event:?}");
        }
    }
}

#[test]
fn protection_normal_return_after_pause_does_not_create_a_blind_window() {
    let mut d = Detector::default();
    let cfg = Config::default();
    d.process(Point::default(), 0, Mode::Protect, &cfg);
    assert_eq!(
        d.process(Point { x: 1200, y: 0 }, 1000, Mode::Protect, &cfg)
            .decision,
        Decision::Reject
    );
    let normal = d.process(Point { x: 1, y: 0 }, 17000, Mode::Protect, &cfg);
    let jump = d.process(Point { x: 1, y: 800 }, 18000, Mode::Protect, &cfg);
    assert_eq!(
        jump.decision,
        Decision::Reject,
        "normal={normal:?}, jump={jump:?}"
    );
}

#[test]
fn strong_spatial_guard_handles_short_tracks_and_pauses() {
    let mut misses = vec![];
    for steps in [0, 3, 16] {
        for gap in [0, 8, 125, 8000, 48000, 200000] {
            for mode in [Mode::Protect, Mode::Monitor, Mode::Calibrate] {
                let cfg = glide_engine::Profile::Strong.config();
                let mut d = Detector::default();
                for i in 0..=steps {
                    d.process(Point { x: i, y: 0 }, i as u64 * 8000, mode, &cfg);
                }
                let event = d.process(
                    Point {
                        x: steps - 240,
                        y: 180,
                    },
                    steps as u64 * 8000 + gap,
                    mode,
                    &cfg,
                );
                if event.anomaly != (mode != Mode::Calibrate)
                    || (event.decision == Decision::Reject) != (mode == Mode::Protect)
                {
                    misses.push((steps, gap, mode));
                }
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}

#[test]
fn causal_evidence_and_accepted_state_survive_a_rejection() {
    let mut left = Detector::default();
    let mut right = Detector::default();
    let cfg = Config::default();
    for i in 0..100 {
        for d in [&mut left, &mut right] {
            let e = d.process(
                Point { x: i * 4, y: 0 },
                i as u64 * 2000,
                Mode::Protect,
                &cfg,
            );
            assert!(!e.anomaly);
            if i > 20 {
                assert!(e.evidence.ready && e.evidence.innovation_px < 0.1);
            }
        }
    }
    let spike = left.process(Point { x: 400, y: 900 }, 200000, Mode::Protect, &cfg);
    assert_eq!(spike.decision, Decision::Reject);
    assert!(spike.evidence.joint());
    assert_eq!(spike.evidence.gate(), 3);
    assert!(spike.evidence.hampel.iter().all(|v| v.is_finite()));
    let target = Point { x: 404, y: 0 };
    let a = left.process(target, 202000, Mode::Protect, &cfg);
    let b = right.process(target, 202000, Mode::Protect, &cfg);
    assert_eq!(a.evidence.nis, b.evidence.nis);
    assert_eq!(a.evidence.mahalanobis_sq, b.evidence.mahalanobis_sq);
    assert_eq!(a.evidence.hampel, b.evidence.hampel);
}

#[test]
fn shortened_recovery_limits_and_compressed_axis_faults() {
    let config = Config {
        rejection_ms: 3,
        ..Default::default()
    };
    for gap in [0, 1, 8, 24] {
        let mut d = Detector::default();
        for i in 0..32 {
            d.process(Point { x: i, y: 0 }, i as u64 * 125, Mode::Protect, &config);
        }
        let spike = Point { x: 32, y: 19 };
        let now = 31 * 125 + gap;
        assert_eq!(
            d.process(spike, now, Mode::Protect, &config).decision,
            Decision::Reject
        );
        assert_eq!(
            d.process(Point { x: 32, y: 800 }, now + 3000, Mode::Protect, &config)
                .decision,
            Decision::FailOpen
        );
    }
}

#[test]
fn optional_surface_stage_does_not_raise_the_speed_floor() {
    let mut cal = Calibration::default();
    cal.start_session(0, true);
    for (start, speed) in [
        (0, 1.),
        (5000000, 3.),
        (15000000, 10.),
        (20000000, 6.),
        (25000000, 210.),
    ] {
        for i in 0..60 {
            cal.record(Motion {
                timestamp_us: start + i * 10000,
                dt_ms: 1.,
                distance: speed,
                speed,
                prediction_error: speed,
                ..Default::default()
            });
        }
    }
    assert_eq!(cal.stage(25000000), Some(Stage::Surface));
    assert!(cal.recommend(34999999, Config::default()).is_none());
    let r = cal.result(35000000, Config::default()).unwrap();
    assert_eq!(r.surface_samples, 60);
    assert_eq!(r.config.surface_noise, 1.);
    assert_eq!(r.config.calibrated_speed, 13.5);
    assert!(r.config.is_valid());
}

#[test]
fn monitor_only_never_suppresses_even_under_sustained_noise() {
    let mut d = Detector::default();
    let cfg = Config::default();
    let mut peak = 0.0_f64;
    for i in 0..500 {
        let e = d.process(
            Point {
                x: if i % 2 == 0 { 0 } else { 1200 },
                y: 30,
            },
            i * 1000,
            Mode::Monitor,
            &cfg,
        );
        assert_ne!(e.decision, Decision::Reject);
        peak = peak.max(e.evidence.cusum);
    }
    assert!((8.0..=16.0).contains(&peak));
}
