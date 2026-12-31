use glide_charts::{Metric, ObservedRate, Telemetry, Timeline};
use glide_engine::{Decision, Detection};

#[test]
fn downsampling_retains_peaks_and_rejections() {
    let mut timeline = Timeline::default();
    for (at_us, speed, decision) in [
        (100_000, 1.0, Decision::Accept),
        (130_000, 90.0, Decision::Reject),
        (220_000, 2.0, Decision::Accept),
    ] {
        let mut detection = Detection {
            decision,
            ..Detection::default()
        };
        detection.motion.speed = speed;
        timeline.record(Telemetry {
            at_us,
            detection,
            processing_us: 3.0,
            input_rate_hz: if at_us < 200_000 { 1_000 } else { 500 },
        });
    }
    let points = timeline.visible(300_000, 10, 1);
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].value(Metric::Speed).max, 90.0);
    assert_eq!(points[0].value(Metric::Speed).last, 2.0);
    assert_eq!(points[0].rejected, 1);
    assert_eq!(points[0].value(Metric::Rate).max, 1_000.0);
    assert_eq!(points[0].value(Metric::Rate).last, 500.0);
}

#[test]
fn rate_counts_observations_even_when_no_telemetry_is_kept() {
    let mut rate = ObservedRate::default();
    for ms in 0..100 {
        assert_eq!(rate.record(ms * 1_000), 0);
    }
    assert_eq!(rate.record(100_000), 1_000);
    assert_eq!(rate.record(125_000), 1_000);
    assert_eq!(rate.record(200_000), 20);
    assert_eq!(rate.record(600_000), 0);
}

#[test]
fn downsampled_markers_keep_their_own_timestamps_and_values() {
    let mut timeline = Timeline::default();
    for (at_us, movement_x, speed, decision) in [
        (101_000, -90., 17., Decision::Accept),
        (102_000, 18., 23., Decision::Reject),
        (224_000, 45., 100., Decision::Accept),
        (225_000, 12., 8., Decision::Reject),
        (227_000, 10., 4., Decision::Accept),
    ] {
        let mut detection = Detection {
            decision,
            ..Detection::default()
        };
        detection.motion.delta.x = movement_x;
        detection.motion.speed = speed;
        timeline.record(Telemetry {
            at_us,
            detection,
            processing_us: 1.,
            input_rate_hz: 0,
        });
    }

    let points = timeline.visible(300_000, 10, 1);
    let bucket = &points[0];
    assert_eq!(bucket.last_at_us(), 227_000);
    assert_eq!(bucket.value(Metric::Horizontal).peak(), (101_000, -90.));
    assert_eq!(bucket.value(Metric::Speed).peak(), (224_000, 100.));
    assert_eq!(bucket.rejected, 2);
    assert_eq!(bucket.rejected_marker(Metric::Speed), Some((225_000, 8.)));
    assert_eq!(
        bucket.rejected_marker(Metric::Horizontal),
        Some((225_000, 12.))
    );
}

#[test]
fn downsampling_keeps_motion_on_either_side_of_an_idle_gap_separate() {
    let mut timeline = Timeline::default();
    for at_us in [110_000, 210_000, 950_000, 1_010_000] {
        timeline.record(Telemetry {
            at_us,
            detection: Detection::default(),
            processing_us: 0.,
            input_rate_hz: 0,
        });
    }
    let points = timeline.visible(1_100_000, 10, 1);
    let last_times: Vec<_> = points.iter().map(|bucket| bucket.last_at_us()).collect();
    assert_eq!(last_times, [210_000, 1_010_000]);
}

#[test]
fn stability_warmup_does_not_plot_a_synthetic_zero() {
    let mut timeline = Timeline::default();
    for (at_us, stability_score) in [(100_000, None), (202_000, Some(77)), (220_000, Some(81))] {
        timeline.record(Telemetry {
            at_us,
            detection: Detection {
                stability_score,
                ..Detection::default()
            },
            processing_us: 0.,
            input_rate_hz: 0,
        });
    }
    let points = timeline.visible(300_000, 10, 1_000);
    assert!(!points[0].value(Metric::Stability).last.is_finite());
    let merged = timeline.visible(300_000, 10, 1);
    let range = merged[0].value(Metric::Stability);
    assert_eq!((range.min, range.max, range.last), (77.0, 81.0, 81.0));
}
