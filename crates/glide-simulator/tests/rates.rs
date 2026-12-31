use glide_core::Point;
use glide_engine::{Decision, Detector, Mode, Profile};
use glide_simulator::{RATES, synthetic};

#[test]
fn preserve_accelerating_diagonal_flicks_and_curved_turns() {
    for hz in RATES {
        for angle in [0.15_f64, 0.7, 1.2, 2.2, 4.0] {
            let mut detector = Detector::default();
            let config = Profile::Adaptive.config();
            for i in 0..hz {
                let t = i as f64 / hz as f64;
                // Fast back-and-forth movement with a perpendicular arc.
                let phase = 25.0 * t + 0.6 * (37.0 * t).sin();
                let along = 920.0 * phase.sin();
                let across = 220.0 * (phase * 1.7).cos();
                let point = Point {
                    x: (along * angle.cos() - across * angle.sin()).round() as i32,
                    y: (along * angle.sin() + across * angle.cos()).round() as i32,
                };
                let event = detector.process(point, i * 1_000_000 / hz, Mode::Protect, &config);
                assert!(!event.anomaly, "{hz} Hz angle {angle} at {i}: {event:?}");
            }
        }
    }
}

#[test]
fn adaptive_tracks_curves_and_rejects_injected_errors() {
    let config = Profile::Adaptive.config();
    for rate in RATES {
        let mut detector = Detector::default();
        for frame in synthetic(rate, 16) {
            let event = detector.process(frame.point, frame.us, Mode::Protect, &config);
            assert_eq!(
                event.decision == Decision::Reject,
                frame.jump,
                "{rate} Hz at {} us: {event:?}",
                frame.us
            );
        }
    }
}
