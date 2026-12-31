use glide_core::Point;
use glide_engine::{
    AnomalyKind as Kind, Config, Decision, Detection, Detector, Mode, Monitor, Profile,
};

const RATES: [u64; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];

fn line(c: &Config, rate: u64, vertical: bool, mode: Mode) -> Detector {
    let mut d = Detector::default();
    for i in 0..=32 {
        let p = if vertical {
            Point { x: 0, y: i }
        } else {
            Point { x: i, y: 0 }
        };
        let e = d.process(p, i as u64 * 1_000_000 / rate, mode, c);
        assert!(!e.anomaly, "straight motion {rate} {e:?}");
    }
    d
}

fn fault(c: &Config, rate: u64, vertical: bool, across: i32, delay: u64, mode: Mode) -> Detection {
    let mut d = line(c, rate, vertical, mode);
    let p = if vertical {
        Point { x: across, y: 33 }
    } else {
        Point { x: 33, y: across }
    };
    d.process(p, 32_000_000 / rate + delay, mode, c)
}

#[test]
fn micro_range_on_both_axes_at_seven_rates() {
    let mut missed = 0;
    let mut first = vec![];
    for rate in RATES {
        for vertical in [false, true] {
            for sign in [-1, 1] {
                for size in 1..=40 {
                    for delay in [0, 8, 1_000_000 / rate] {
                        let e = fault(
                            &Config::default(),
                            rate,
                            vertical,
                            size * sign,
                            delay,
                            Mode::Protect,
                        );
                        if size < 4 {
                            assert!(!e.anomaly, "small correction {e:?}");
                            continue;
                        }
                        let axis = if vertical {
                            Kind::HorizontalSpike
                        } else {
                            Kind::VerticalSpike
                        };
                        if e.decision != Decision::Reject
                            || e.kind != Some(Kind::MicroJump)
                            || e.axis_kind != Some(axis)
                        {
                            missed += 1;
                            if first.len() < 8 {
                                first.push((rate, vertical, size, delay, e.kind, e.decision));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(missed, 0, "first failures {first:?}");
}

#[test]
fn threshold_and_axis_switches_apply_to_queued_and_normal_reports() {
    for rate in RATES {
        for delay in [0, 8, 1_000_000 / rate] {
            for vertical in [true, false] {
                for s in 0..5 {
                    let mut c = Config::default();
                    match s {
                        0 => c.features.micro_jump = false,
                        1 => c.features.intelligent = false,
                        2 if vertical => c.features.horizontal = false,
                        2 => c.features.vertical = false,
                        3 => c.micro_min = 12.,
                        _ => c.features.direction = false,
                    }
                    let size = if s == 3 { 9 } else { 19 };
                    let e = fault(&c, rate, vertical, size, delay, Mode::Protect);
                    assert_eq!(
                        e.decision == Decision::Reject,
                        s == 4,
                        "switch={s} hz={rate} delay={delay} vertical={vertical}"
                    );
                }
            }
        }
    }
}

#[test]
fn all_profiles_keep_monitor_calibration_and_off_nonblocking() {
    for p in Profile::ALL {
        for rate in RATES {
            for size in [19, 80, 950] {
                for mode in [Mode::Monitor, Mode::Off, Mode::Calibrate] {
                    let e = fault(&p.config(), rate, false, size, 1_000_000 / rate, mode);
                    assert_ne!(e.decision, Decision::Reject);
                    assert_eq!(
                        e.anomaly,
                        mode == Mode::Monitor,
                        "{p:?} {rate} {mode:?} {size}"
                    );
                }
            }
        }
    }
}

#[test]
fn velocity_direction_teleport_and_flick_switches_have_independent_witnesses() {
    for enabled in [true, false] {
        let mut c = Config::default();
        c.features.velocity = enabled;
        let mut d = line(&c, 1000, false, Mode::Protect);
        let e = d.process(Point { x: 232, y: 0 }, 33000, Mode::Protect, &c);
        assert_eq!(e.decision == Decision::Reject, enabled, "velocity {e:?}");
        c.features.velocity = false;
        c.features.direction = enabled;
        assert_eq!(
            fault(&c, 1000, false, 80, 1000, Mode::Protect).decision == Decision::Reject,
            enabled,
            "direction"
        );
        c.features.teleport = enabled;
        let mut d = Detector::default();
        d.process(Point::default(), 0, Mode::Protect, &c);
        assert_eq!(
            d.process(Point { x: 900, y: 0 }, 1000, Mode::Protect, &c)
                .decision
                == Decision::Reject,
            enabled,
            "teleport"
        );
        let mut c = Config::default();
        c.features.flick = enabled;
        let mut d = Detector::default();
        let mut x = 0;
        for (i, step) in [0, 12, 24, 56, 100, 170, 260, 385].into_iter().enumerate() {
            x += step;
            d.process(Point { x, y: 0 }, i as u64 * 2000, Mode::Protect, &c);
        }
        assert_eq!(
            d.process(Point { x: x + 550, y: 0 }, 14008, Mode::Protect, &c)
                .decision
                == Decision::Reject,
            !enabled,
            "flick"
        );
    }
}

#[test]
fn boundary_evidence_is_optional_and_normal_seams_are_safe() {
    let screens = [
        Monitor {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 900,
        },
        Monitor {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 900,
        },
    ];
    for enabled in [true, false] {
        let mut c = Config::default();
        c.features.monitor = enabled;
        c.features.velocity = false;
        c.features.direction = false;
        c.features.teleport = false;
        for start in [-100, -7] {
            let mut d = Detector::default();
            for i in 0..=6 {
                d.process_with_monitors(
                    Point {
                        x: start + i,
                        y: 300,
                    },
                    i as u64 * 1000,
                    Mode::Protect,
                    &c,
                    &screens,
                );
            }
            let e = d.process_with_monitors(
                Point {
                    x: if start == -100 { 110 } else { 1 },
                    y: 300,
                },
                7000,
                Mode::Protect,
                &c,
                &screens,
            );
            assert_eq!(
                e.decision == Decision::Reject,
                enabled && start == -100,
                "{e:?}"
            );
            assert!(e.transition.is_some());
        }
    }
}

#[test]
fn burst_windows_decay_and_release_does_not_train_anomalies() {
    for enabled in [true, false] {
        let mut c = Config::default();
        c.features.burst = enabled;
        let mut d = Detector::default();
        d.process(Point::default(), 0, Mode::Protect, &c);
        for i in 1..=3 {
            let e = d.process(Point { x: 1200, y: 0 }, i * 1000, Mode::Protect, &c);
            assert_eq!(e.decision == Decision::Reject, i < 3);
            assert_eq!(e.burst_counts, if enabled { [i as u8; 3] } else { [0; 3] });
        }
        for (at, counts) in [(25000, [0, 3, 3]), (110000, [0, 0, 3]), (1_100_000, [0; 3])] {
            let e = d.process(Point { x: 1201, y: 0 }, at, Mode::Protect, &c);
            assert!(!e.anomaly);
            assert_eq!(e.burst_counts, if enabled { counts } else { [0; 3] });
        }
    }
}

#[test]
fn jitter_and_surface_recover_after_oscillation() {
    for enabled in [false, true] {
        let mut c = Config::default();
        c.features.jitter = enabled;
        c.features.surface = enabled;
        let mut d = line(&c, 1000, false, Mode::Protect);
        let mut jitter = 0;
        let mut lowest = 100;
        for i in 1..=60 {
            let e = d.process(
                Point {
                    x: 32 + (i % 2) as i32 * 2,
                    y: 0,
                },
                32000 + i * 1000,
                Mode::Protect,
                &c,
            );
            if e.kind == Some(Kind::RandomJitter) && e.decision == Decision::Reject {
                jitter += 1;
            }
            assert_eq!(e.stability_score.is_some(), enabled);
            lowest = lowest.min(e.stability_score.unwrap_or(100));
        }
        assert_eq!(jitter > 0, enabled);
        if enabled {
            assert!(lowest < 90);
        }
        let mut score = None;
        for i in 1..=2500 {
            let e = d.process(
                Point { x: 32 + i, y: 0 },
                92000 + i as u64 * 1000,
                Mode::Protect,
                &c,
            );
            assert_ne!(e.decision, Decision::Reject);
            score = e.stability_score;
        }
        assert_eq!(score.is_some(), enabled);
        if enabled {
            assert!(score.unwrap() > 95);
        }
    }
}

#[test]
fn drift_is_observed_only_and_stops_after_stable_tracking() {
    for enabled in [true, false] {
        let mut c = Config::default();
        c.features.drift = enabled;
        let mut d = line(&c, 1000, false, Mode::Protect);
        for i in 1..=2 {
            assert_eq!(
                d.process(Point { x: 1200, y: 0 }, 32000 + i * 1000, Mode::Protect, &c)
                    .decision,
                Decision::Reject
            );
        }
        let mut seen = false;
        for i in 1..=600 {
            let e = d.process(
                Point { x: 32 + i, y: 0 },
                34000 + i as u64 * 1000,
                Mode::Protect,
                &c,
            );
            assert_ne!(e.decision, Decision::Reject);
            if e.kind == Some(Kind::SensorDrift) {
                assert_eq!(e.decision, Decision::ObserveOnly);
                assert!(i < 250, "persistent false drift after recovery at {i}");
                seen = true;
            }
        }
        assert_eq!(seen, enabled);
    }
}

#[test]
fn oscillation_frequency_and_directional_noise_at_all_rates() {
    let mut failures = Vec::new();
    for hz in RATES {
        let mut c = Config::default();
        c.features.jitter = true;
        for alternating in [false, true] {
            let mut d = Detector::default();
            let mut found = false;
            for i in 0..=32 {
                let x = if alternating { (i % 2) * 2 } else { i };
                let e = d.process(
                    Point { x, y: 0 },
                    i as u64 * 1_000_000 / hz,
                    Mode::Monitor,
                    &c,
                );
                if e.kind == Some(Kind::RandomJitter) {
                    assert_eq!(e.decision, Decision::ObserveOnly);
                    assert!(e.observed_oscillation >= 0.85);
                    assert!(
                        (e.oscillation_hz - hz as f64 / 2.).abs() < 1e-6,
                        "{hz} Hz, measured {}",
                        e.oscillation_hz
                    );
                    found = true;
                }
            }
            if found != alternating {
                failures.push((hz, alternating));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn oscillation_does_not_suppress_slow_manual_adjustments() {
    let mut c = Config::default();
    c.features.jitter = true;
    let mut d = Detector::default();
    for i in 0..=32 {
        let e = d.process(
            Point { x: i % 2, y: 0 },
            i as u64 * 25_000,
            Mode::Protect,
            &c,
        );
        assert!(!e.anomaly);
    }
}

#[test]
fn jitter_has_no_persistent_dead_zone_in_protect_mode() {
    for hz in RATES {
        let mut c = Config::default();
        c.features.jitter = true;
        let mut d = Detector::default();
        let mut rejected = 0;
        let mut streak = 0;
        for i in 0..64 {
            let event = d.process(
                Point {
                    x: (i % 2) * 2,
                    y: 0,
                },
                i as u64 * 1_000_000 / hz,
                Mode::Protect,
                &c,
            );
            if event.decision == Decision::Reject {
                rejected += 1;
                streak += 1;
            } else {
                streak = 0;
            }
            assert!(streak <= 2);
        }
        assert!((1..48).contains(&rejected), "{hz}Hz suppressed {rejected}");
        for i in 64..80 {
            let e = d.process(
                Point { x: i - 60, y: 0 },
                i as u64 * 1_000_000 / hz,
                Mode::Protect,
                &c,
            );
            assert_ne!(e.decision, Decision::Reject);
        }
    }
}

#[test]
fn drift_monitor_catches_one_pixel_steps_after_instability_at_each_rate() {
    let mut missing = Vec::new();
    for rate in RATES {
        let c = Config::default();
        let mut d = line(&c, rate, false, Mode::Monitor);
        let dt = 1_000_000 / rate;
        for (i, x) in [(33, 1200), (34, 32)] {
            assert!(
                d.process(Point { x, y: 0 }, i * dt, Mode::Monitor, &c)
                    .anomaly
            );
        }
        let mut found = false;
        for i in 1..=20 {
            let e = d.process(
                Point { x: 32 + i, y: 0 },
                (34 + i as u64) * dt,
                Mode::Monitor,
                &c,
            );
            found |= e.kind == Some(Kind::SensorDrift);
        }
        if !found {
            missing.push(rate);
        }
    }
    assert!(missing.is_empty(), "drift not reported: {missing:?}");
}
