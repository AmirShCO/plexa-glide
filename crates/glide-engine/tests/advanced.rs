use glide_core::Point;

#[test]
fn spatial_teleports_ignore_delivery_speed_and_recover_at_the_original_cursor() {
    for dt in [
        0, 1, 8, 24, 25, 125, 1000, 8000, 16000, 65500, 149000, 155_000, 5_000_000,
    ] {
        for size in [750, 1200] {
            for mode in [Mode::Monitor, Mode::Protect, Mode::Calibrate] {
                let mut detector = Detector::default();
                let config = Config::default();
                for i in 0..32 {
                    detector.process(Point { x: i, y: 20 }, i as u64 * 1000, mode, &config);
                }
                let now = 31_000 + dt;
                let event = detector.process(
                    Point {
                        x: 32,
                        y: 20 + size,
                    },
                    now,
                    mode,
                    &config,
                );
                assert_eq!(
                    event.anomaly,
                    mode != Mode::Calibrate,
                    "{dt} {mode:?} {event:?}"
                );
                assert_eq!(event.decision == Decision::Reject, mode == Mode::Protect);
                if mode == Mode::Protect {
                    assert_eq!(detector.accepted_position(), Some(Point { x: 31, y: 20 }));
                    assert_ne!(
                        detector
                            .process(Point { x: 32, y: 20 }, now + 1000, mode, &config)
                            .decision,
                        Decision::Reject
                    );
                }
            }
        }
    }
}

#[test]
fn accelerating_flick_survives_compressed_delivery_but_orthogonal_fault_does_not() {
    for dt in [0, 8, 125, 2000] {
        for lateral in [false, true] {
            let config = Config::default();
            let mut d = Detector::default();
            let mut x = 0;
            for (i, step) in [0, 10, 30, 60, 110, 180, 270, 385].into_iter().enumerate() {
                x += step;
                assert_ne!(
                    d.process(Point { x, y: 0 }, i as u64 * 2000, Mode::Protect, &config)
                        .decision,
                    Decision::Reject
                );
            }
            let target = if lateral {
                Point { x, y: 550 }
            } else {
                Point { x: x + 550, y: 0 }
            };
            assert_eq!(
                d.process(target, 14000 + dt, Mode::Protect, &config)
                    .decision
                    == Decision::Reject,
                lateral
            );
        }
    }
}

#[test]
fn burst_extension_only_blocks_large_faults_for_a_bounded_time() {
    for limit in [1, 2, 3, 4] {
        let config = Config {
            rejection_limit: limit,
            ..Config::default()
        };
        let mut d = Detector::default();
        d.process(Point::default(), 0, Mode::Protect, &config);
        let cap = u64::from(limit);
        for i in 1..=cap {
            assert_eq!(
                d.process(Point { x: 0, y: 1000 }, i * 125, Mode::Protect, &config)
                    .decision,
                Decision::Reject
            );
        }
        assert_eq!(
            d.process(
                Point { x: 0, y: 1000 },
                (cap + 1) * 125,
                Mode::Protect,
                &config
            )
            .decision,
            Decision::FailOpen
        );
    }
}

#[test]
fn closely_delivered_reports_keep_the_direction_but_never_force_a_rejection() {
    let config = Config::default();
    for hz in [1000, 2000, 4000, 8000] {
        for extra in [0, 1] {
            let mut detector = Detector::default();
            let period = 1_000_000 / hz;
            for i in 0..24 {
                let t = period * 2 * i;
                let x = i as i32 * (1 + extra);
                let a = detector.process(Point { x, y: 0 }, t, Mode::Protect, &config);
                assert!(!a.anomaly);
                let b =
                    detector.process(Point { x: x + extra, y: 0 }, t + 8, Mode::Protect, &config);
                assert_eq!(b.decision, Decision::FailOpen);
                assert!(!b.anomaly);
            }
            let point = Point {
                x: 24 * (1 + extra),
                y: 26,
            };
            let jump = detector.process(point, 48 * period, Mode::Protect, &config);
            assert_eq!(
                jump.decision,
                Decision::Reject,
                "{hz} Hz, extra {extra}: {jump:?}"
            );
        }
    }
}

#[test]
fn short_delivery_interval_preserves_recovery_and_reports_extreme_displacement() {
    let mut detector = Detector::default();
    let mut config = Config::default();
    config.features.burst = false;
    for i in 0..20 {
        detector.process(Point { x: i, y: 0 }, i as u64 * 125, Mode::Protect, &config);
    }
    let jump = Point { x: 20, y: 1450 };
    for time in [2500, 2625] {
        assert_eq!(
            detector
                .process(jump, time, Mode::Protect, &config)
                .decision,
            Decision::Reject
        );
    }
    let recovered = detector.process(jump, 2750, Mode::Protect, &config);
    assert_eq!(recovered.decision, Decision::FailOpen);
    let origin = Point::default();
    let close = detector.process(origin, 2758, Mode::Protect, &config);
    assert_eq!(close.decision, Decision::FailOpen);
    assert!(close.anomaly);
    assert_eq!(close.kind, Some(AnomalyKind::Teleport));
    assert_eq!(detector.accepted_position(), Some(origin));
    let next = detector.process(jump, 3000, Mode::Protect, &config);
    assert_eq!(next.decision, Decision::FailOpen);
    assert_eq!(next.movement_state, MovementState::Recovery);
}

#[test]
fn variable_cadence_preserves_small_corrections_and_detects_perpendicular_spikes() {
    for hz in [60, 90, 100, 125, 250, 500, 1000, 2000, 4000, 8000] {
        for across in [2, 19, 56, 180, 500, 1850] {
            let mut detector = Detector::default();
            let config = Config::default();
            let mut now = 0;
            for i in 0..40 {
                now += if i % 2 == 0 {
                    900_000 / hz
                } else {
                    1_100_000 / hz
                };
                detector.process(Point { x: i, y: 50 }, now, Mode::Protect, &config);
            }
            let event = detector.process(
                Point {
                    x: 39,
                    y: 50 + across,
                },
                now + 700_000 / hz,
                Mode::Protect,
                &config,
            );
            assert_eq!(
                event.decision == Decision::Reject,
                across > 2,
                "{hz} Hz {across}px"
            );
        }
    }
}

#[test]
fn stationary_reports_between_pixel_steps_do_not_hide_a_sideways_jump() {
    let mut detector = Detector::default();
    let config = Config::default();
    for i in 0..160 {
        detector.process(
            Point { x: i / 8, y: 0 },
            i as u64 * 125,
            Mode::Protect,
            &config,
        );
    }
    let event = detector.process(Point { x: 20, y: 23 }, 20_000, Mode::Protect, &config);
    assert_eq!(event.decision, Decision::Reject);
}

#[test]
fn gaming_rates_handle_quantized_motion_and_abrupt_sideways_errors() {
    for hz in [1000, 2000, 4000, 8000] {
        let interval = 1_000_000 / hz;
        for (step, along, across) in [(1, 1, 19), (1, 0, 32), (2, 2, 55), (1, 0, 2)] {
            let mut detector = Detector::default();
            let config = Config::default();
            for i in 0..100 {
                detector.process(
                    Point { x: i * step, y: 0 },
                    i as u64 * interval,
                    Mode::Protect,
                    &config,
                );
            }
            let event = detector.process(
                Point {
                    x: 99 * step + along,
                    y: across,
                },
                100 * interval,
                Mode::Protect,
                &config,
            );
            assert_eq!(
                event.decision == Decision::Reject,
                across > 2,
                "{hz} Hz {across}px {event:?}"
            );
        }
    }
}

#[test]
fn slow_reports_still_supply_enough_history_for_a_micro_jump() {
    for interval in [4_000, 8_000, 10_000] {
        let mut detector = Detector::default();
        let config = Config::default();
        for i in 0..12 {
            detector.process(
                Point { x: i * 2, y: 0 },
                i as u64 * interval,
                Mode::Protect,
                &config,
            );
        }
        let result = detector.process(
            Point { x: 24, y: 19 },
            12 * interval,
            Mode::Protect,
            &config,
        );
        assert_eq!(result.decision, Decision::Reject, "{interval} us");
    }
}
use glide_engine::{AnomalyKind, Config, Decision, Detector, Mode, Monitor, MovementState};

#[test]
fn slow_axis_motion_rejects_isolated_tracking_errors_but_allows_small_corrections() {
    for vertical in [false, true] {
        for size in [5, 12, 19, 30] {
            let mut detector = Detector::default();
            let config = Config::default();
            let point = |along, across| {
                if vertical {
                    Point {
                        x: across,
                        y: along,
                    }
                } else {
                    Point {
                        x: along,
                        y: across,
                    }
                }
            };
            for index in 0..12 {
                detector.process(
                    point(index * 2, 0),
                    index as u64 * 2_000,
                    Mode::Protect,
                    &config,
                );
            }
            assert_eq!(
                detector
                    .process(point(24, 2), 24_000, Mode::Protect, &config)
                    .decision,
                Decision::Accept
            );
            let anomaly = detector.process(point(26, 2 + size), 26_000, Mode::Protect, &config);
            assert_eq!(
                anomaly.decision,
                Decision::Reject,
                "vertical={vertical} size={size}"
            );
            assert_eq!(anomaly.kind, Some(AnomalyKind::MicroJump));
            assert_eq!(
                anomaly.axis_kind,
                Some(if vertical {
                    AnomalyKind::HorizontalSpike
                } else {
                    AnomalyKind::VerticalSpike
                })
            );
            assert_eq!(
                detector
                    .process(point(28, 2), 28_000, Mode::Protect, &config)
                    .decision,
                Decision::Accept
            );
        }
    }
}

#[test]
fn micro_jump_and_axis_switches_are_independent() {
    for disable_axis in [false, true] {
        let mut config = Config::default();
        if disable_axis {
            config.features.vertical = false;
        } else {
            config.features.micro_jump = false;
        }
        let mut detector = Detector::default();
        for x in 0..20 {
            detector.process(
                Point { x: x * 2, y: 50 },
                x as u64 * 2_000,
                Mode::Protect,
                &config,
            );
        }
        assert_eq!(
            detector
                .process(Point { x: 40, y: 69 }, 40_000, Mode::Protect, &config)
                .decision,
            Decision::Accept
        );
        assert_eq!(
            detector
                .process(Point { x: 42, y: 960 }, 42_000, Mode::Protect, &config)
                .decision,
            Decision::Reject
        );
    }
}

#[test]
fn mixed_virtual_desktop_geometry_preserves_seams_and_flags_long_jumps() {
    let horizontal = [
        Monitor {
            left: -1280,
            top: -100,
            right: 0,
            bottom: 924,
        },
        Monitor {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
    ];
    let vertical = [
        Monitor {
            left: -120,
            top: -1200,
            right: 1480,
            bottom: 0,
        },
        Monitor {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
    ];
    for (screens, start, crossing, destination) in [
        (
            horizontal,
            Point { x: -4, y: 150 },
            Point { x: 3, y: 152 },
            Point { x: 1400, y: 890 },
        ),
        (
            vertical,
            Point { x: 150, y: -4 },
            Point { x: 152, y: 3 },
            Point { x: 890, y: 960 },
        ),
    ] {
        let config = Config::default();
        let mut detector = Detector::default();
        detector.process_with_monitors(start, 0, Mode::Protect, &config, &screens);
        assert_eq!(
            detector
                .process_with_monitors(crossing, 2_000, Mode::Protect, &config, &screens)
                .decision,
            Decision::Accept
        );

        let remote = if start.x < 0 {
            Point { x: -304, y: 150 }
        } else {
            Point { x: 150, y: -244 }
        };
        detector.reset();
        detector.process_with_monitors(remote, 8_000, Mode::Protect, &config, &screens);
        let fault =
            detector.process_with_monitors(destination, 10_000, Mode::Protect, &config, &screens);
        assert_eq!(fault.kind, Some(AnomalyKind::CrossMonitorJump));
        assert_eq!(fault.decision, Decision::Reject);
        assert!(fault.transition.unwrap().boundary_distance > 28.0);
        detector.reset();
        detector.process_with_monitors(remote, 12_000, Mode::Protect, &config, &screens[1..]);
        let removed = detector.process_with_monitors(
            destination,
            14_000,
            Mode::Protect,
            &config,
            &screens[1..],
        );
        assert_eq!(removed.kind, Some(AnomalyKind::Teleport));
        assert!(removed.transition.is_none());
    }
}

#[test]
fn abrupt_off_axis_teleports_after_fast_travel_are_not_flicks() {
    let mut misses = Vec::new();
    for profile in [
        glide_engine::Profile::Strong,
        glide_engine::Profile::Adaptive,
    ] {
        let cfg = profile.config();
        for delay in [125, 1000, 8000, 16000, 24000] {
            for (step, jump) in [(110, 510), (150, 680), (180, 810)] {
                let mut d = Detector::default();
                for i in 0..=5 {
                    assert!(
                        !d.process(
                            Point { x: i * step, y: 0 },
                            i as u64 * 8000,
                            Mode::Protect,
                            &cfg
                        )
                        .anomaly
                    );
                }
                let event = d.process(
                    Point {
                        x: step * 5,
                        y: jump,
                    },
                    40000 + delay,
                    Mode::Protect,
                    &cfg,
                );
                if event.decision != Decision::Reject {
                    misses.push((profile, delay, step, jump));
                }
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}

#[test]
fn corner_matrix_covers_real_monitor_edges_and_queued_reports() {
    let displays = [
        Monitor {
            left: -1600,
            top: -120,
            right: 0,
            bottom: 780,
        },
        Monitor {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
    ];
    let mut failures = [0; 3];
    for profile in [
        glide_engine::Profile::Strong,
        glide_engine::Profile::Adaptive,
    ] {
        let cfg = profile.config();
        for screen in displays {
            for (x, sx) in [(screen.left, 1), (screen.right - 1, -1)] {
                for (y, sy) in [(screen.top, 1), (screen.bottom - 1, -1)] {
                    for inset in [0, 10] {
                        let target = Point {
                            x: x + inset * sx,
                            y: y + inset * sy,
                        };
                        let origin = Point {
                            x: target.x + 120 * sx,
                            y: target.y + 90 * sy,
                        };
                        for dt in [0, 8, 125, 8000, 48000, 200000] {
                            for mode in [Mode::Protect, Mode::Monitor] {
                                let mut d = Detector::default();
                                d.process_with_monitors(origin, 0, mode, &cfg, &displays);
                                let ev = d.process_with_monitors(target, dt, mode, &cfg, &displays);
                                failures[0] += usize::from(!ev.anomaly);
                                failures[1] += usize::from(
                                    (ev.decision == Decision::Reject) != (mode == Mode::Protect),
                                );
                                failures[2] +=
                                    usize::from(ev.kind != Some(AnomalyKind::CornerTeleport));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(
        failures, [0; 3],
        "missed, wrong action, wrong classification"
    );
}

#[test]
fn corner_guard_preserves_intentional_approach_and_respects_controls() {
    let screens = [Monitor {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }];
    for dt in [0, 8, 8000] {
        let cfg = Config::default();
        let mut d = Detector::default();
        for (i, x) in [490, 480, 450, 390, 300, 170].into_iter().enumerate() {
            assert!(
                !d.process_with_monitors(
                    Point { x, y: 0 },
                    i as u64 * 8000,
                    Mode::Protect,
                    &cfg,
                    &screens
                )
                .anomaly
            );
        }
        assert!(
            !d.process_with_monitors(Point::default(), 40000 + dt, Mode::Protect, &cfg, &screens)
                .anomaly
        );
    }
    for disable in 0..5 {
        let mut cfg = Config::default();
        let mut mode = Mode::Protect;
        match disable {
            0 => cfg.features.corner = false,
            1 => cfg.features.teleport = false,
            2 => cfg.features.intelligent = false,
            3 => mode = Mode::Calibrate,
            _ => mode = Mode::Off,
        }
        let mut d = Detector::default();
        d.process_with_monitors(Point { x: 120, y: 90 }, 0, mode, &cfg, &screens);
        assert!(
            !d.process_with_monitors(Point::default(), 8000, mode, &cfg, &screens)
                .anomaly
        );
    }
}

#[test]
fn corner_crossing_preserves_both_reasons_and_the_safety_budget() {
    let screens = [
        Monitor {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        },
        Monitor {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
    ];
    let mut d = Detector::default();
    let cfg = Config::default();
    d.process_with_monitors(Point { x: -100, y: 110 }, 0, Mode::Protect, &cfg, &screens);
    for i in 1..=3 {
        let event =
            d.process_with_monitors(Point::default(), i * 1000, Mode::Protect, &cfg, &screens);
        assert_eq!(event.kind, Some(AnomalyKind::CornerTeleport));
        assert_eq!(event.decision == Decision::Reject, i <= 2);
        assert!(event.transition.is_some());
        assert!(event.reasons.labels().any(|s| s == "Monitor boundary"));
        assert!(event.reasons.labels().any(|s| s == "Corner proximity"));
    }
}

#[test]
fn corners_and_fast_clean_motion_have_separate_outcomes() {
    let config = Config::default();
    let screen = [Monitor {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }];
    let mut detector = Detector::default();
    detector.process_with_monitors(Point { x: 500, y: 400 }, 0, Mode::Protect, &config, &screen);
    let corner = detector.process_with_monitors(
        Point { x: 1919, y: 1079 },
        2_000,
        Mode::Protect,
        &config,
        &screen,
    );
    assert_eq!(corner.kind, Some(AnomalyKind::CornerTeleport));
    detector.reset();
    let mut x = 50;
    for (index, dx) in [2, 6, 12, 28, 55, 100, 155, 190, 230, 180, 120, 50]
        .into_iter()
        .enumerate()
    {
        x += dx;
        assert_ne!(
            detector
                .process_with_monitors(
                    Point { x, y: 50 },
                    index as u64 * 2_000,
                    Mode::Protect,
                    &config,
                    &screen
                )
                .decision,
            Decision::Reject
        );
    }
    detector.reset();
    detector.process_with_monitors(
        Point { x: 1880, y: 1079 },
        100_000,
        Mode::Protect,
        &config,
        &screen,
    );
    assert_ne!(
        detector
            .process_with_monitors(
                Point { x: 1919, y: 1079 },
                106_000,
                Mode::Protect,
                &config,
                &screen
            )
            .decision,
        Decision::Reject
    );
}

#[test]
fn burst_recovers_and_jitter_is_opt_in() {
    for enabled in [false, true] {
        let mut config = Config::default();
        config.features.jitter = enabled;
        let mut detector = Detector::default();
        let mut rejected = 0;
        let mut recovery = false;
        for i in 0..50 {
            let event = detector.process(
                Point {
                    x: 100 + (i % 2) as i32 * 2,
                    y: 100,
                },
                i * 2_000,
                Mode::Protect,
                &config,
            );
            rejected += usize::from(event.decision == Decision::Reject);
            recovery |= event.movement_state == MovementState::Recovery;
        }
        assert_eq!(rejected > 0, enabled);
        assert!(rejected < 30);
        assert_eq!(recovery, enabled);
        let event = detector.process(Point { x: 103, y: 100 }, 500_000, Mode::Protect, &config);
        assert_eq!(event.decision, Decision::FailOpen);
        assert!(event.stability_score.is_some());
    }
}
