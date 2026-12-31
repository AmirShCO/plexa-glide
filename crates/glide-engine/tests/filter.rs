use glide_core::Point;
use glide_engine::{Config, Decision, Detector, Mode, Profile};
use proptest::prelude::*;

fn warmed(detector: &mut Detector, config: &Config) {
    for index in 0..20 {
        let point = Point {
            x: -1920 + index * 6,
            y: 40,
        };
        let event = detector.process(point, index as u64 * 1_000, Mode::Protect, config);
        assert_ne!(event.decision, Decision::Reject);
    }
}

#[test]
fn bypass_reasons_distinguish_rebasing_from_recovery() {
    let mut detector = Detector::default();
    let config = Config::default();
    let point = Point::default();
    for (time, expected) in [
        (1, "Starting baseline"),
        (1, "Invalid interval"),
        (500_000, "Inactivity"),
    ] {
        let event = detector.process(point, time, Mode::Protect, &config);
        assert_eq!(event.decision, Decision::FailOpen);
        assert!(event.reasons.labels().any(|reason| reason == expected));
    }
    let mut event = detector.process(Point { x: 990, y: 0 }, 501_000, Mode::Protect, &config);
    assert_eq!(event.decision, Decision::Reject);
    event.fail_open(glide_engine::Reasons::CURSOR_MISMATCH);
    assert_eq!(event.decision, Decision::FailOpen);
    let labels = event.reasons.labels().collect::<Vec<_>>();
    assert!(labels.contains(&"Cursor out of sync"));
    assert!(labels.contains(&"Distance"));
}

#[test]
fn isolates_vertical_horizontal_and_diagonal_jumps() {
    for (dx, dy) in [(0, 920), (920, 0), (-920, 920)] {
        for profile in [Profile::Light, Profile::Balanced, Profile::Strong] {
            let config = profile.config();
            let mut detector = Detector::default();
            warmed(&mut detector, &config);
            let previous = detector.accepted_position();
            let spike = Point {
                x: -1800 + dx,
                y: 40 + dy,
            };
            assert_eq!(
                detector
                    .process(spike, 20_000, Mode::Protect, &config)
                    .decision,
                Decision::Reject
            );
            assert_eq!(detector.accepted_position(), previous);
            let next = Point { x: -1800, y: 40 };
            assert_eq!(
                detector
                    .process(next, 21_000, Mode::Protect, &config)
                    .decision,
                Decision::Accept
            );
        }
    }
}

#[test]
fn without_burst_extension_consecutive_rejections_release_the_third_event() {
    let mut config = Config::default();
    config.features.burst = false;
    let mut detector = Detector::default();
    warmed(&mut detector, &config);
    let spike = Point { x: 750, y: 900 };
    for timestamp in [20_000, 21_000] {
        assert_eq!(
            detector
                .process(spike, timestamp, Mode::Protect, &config)
                .decision,
            Decision::Reject
        );
    }
    assert_eq!(
        detector
            .process(spike, 22_000, Mode::Protect, &config)
            .decision,
        Decision::FailOpen
    );
    assert_eq!(detector.accepted_position(), Some(spike));
}

#[test]
fn monitor_reports_a_jump_and_never_suppresses() {
    let config = Config::default();
    let mut detector = Detector::default();
    for index in 0..20 {
        detector.process(
            Point {
                x: index * 6,
                y: 40,
            },
            index as u64 * 1_000,
            Mode::Monitor,
            &config,
        );
    }
    let event = detector.process(Point { x: 120, y: 960 }, 20_000, Mode::Monitor, &config);
    assert_eq!(event.decision, Decision::ObserveOnly);
    assert!(event.anomaly);
}

#[test]
fn stale_history_cannot_suppress_after_idle_or_invalid_time() {
    for timestamp in [18_000, 19_000, 500_000] {
        let config = Config::default();
        let mut detector = Detector::default();
        warmed(&mut detector, &config);
        let point = Point {
            x: i32::MAX,
            y: i32::MIN,
        };
        assert_eq!(
            detector
                .process(point, timestamp, Mode::Protect, &config)
                .decision,
            Decision::FailOpen
        );
    }
}

#[test]
fn invalid_config_and_disabled_mode_always_pass_through() {
    let mut detector = Detector::default();
    let config = Config::default();
    warmed(&mut detector, &config);
    let jump = Point { x: 900, y: 900 };
    let invalid = Config {
        score: f64::NAN,
        ..config
    };
    assert_eq!(
        detector
            .process(jump, 20_000, Mode::Protect, &invalid)
            .decision,
        Decision::FailOpen
    );
    assert_eq!(
        detector.process(jump, 21_000, Mode::Off, &config).decision,
        Decision::FailOpen
    );
}

#[test]
fn rejection_streak_releases_after_twelve_ms() {
    let config = Config::default();
    let mut detector = Detector::default();
    warmed(&mut detector, &config);
    let jump = Point { x: 900, y: 900 };
    assert_eq!(
        detector
            .process(jump, 20_000, Mode::Protect, &config)
            .decision,
        Decision::Reject
    );
    assert_eq!(
        detector
            .process(jump, 32_000, Mode::Protect, &config)
            .decision,
        Decision::FailOpen
    );
}

#[test]
fn gradual_acceleration_and_reversal_are_preserved() {
    let config = Profile::Strong.config();
    let mut detector = Detector::default();
    let mut x = 0;
    for (index, dx) in (1..=50).chain((1..=50).rev()).chain(-50..=-1).enumerate() {
        x += dx * 3;
        let event = detector.process(
            Point { x, y: 0 },
            index as u64 * 4_000,
            Mode::Protect,
            &config,
        );
        assert_ne!(event.decision, Decision::Reject, "{index}: {event:?}");
    }
}

proptest! {
    #[test]
    fn arbitrary_sequences_cannot_disable_safe_forwarding(
        events in proptest::collection::vec((any::<i32>(), any::<i32>(), 0u16..2000, any::<bool>()), 0..384),
    ) {
        let mut now = 0;
        let mut detector = Detector::default();
        let config = Config::default();
        let mut rejected = 0;
        for (x, y, dt, protect) in events {
            now += u64::from(dt);
            let mode = if protect { Mode::Protect } else { Mode::Monitor };
            let previous = detector.accepted_position();
            let event = detector.process(Point { x, y }, now, mode, &config);
            prop_assert!((0.0..=1.0).contains(&event.score));
            if event.decision == Decision::Reject {
                prop_assert!(protect);
                prop_assert_eq!(detector.accepted_position(), previous);
                rejected += 1;
                prop_assert!(rejected <= config.rejection_limit);
                prop_assert!(event.anomaly);
            } else {
                rejected = 0;
            }
            prop_assert!(event.evidence.nis.is_finite() && event.evidence.nis>=0.);
            prop_assert!(event.evidence.mahalanobis_sq.is_finite() && event.evidence.mahalanobis_sq>=0.);
            prop_assert!(event.evidence.hampel.iter().all(|z|z.is_finite()));
            prop_assert!((0.0..=16.0).contains(&event.evidence.cusum));
        }
    }
}
