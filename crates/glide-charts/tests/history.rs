use glide_charts::{EventHistory, Telemetry};
use glide_engine::Detection;

fn movement(at_us: u64, anomaly: bool) -> Telemetry {
    Telemetry {
        at_us,
        detection: Detection {
            anomaly,
            ..Detection::default()
        },
        processing_us: 0.,
        input_rate_hz: 0,
    }
}

#[test]
fn recent_detections_exclude_normal_motion_and_keep_newest_four() {
    let mut history = EventHistory::default();
    for at_us in 1..=20 {
        history.record(movement(at_us, at_us % 3 == 0));
    }
    let detections: Vec<_> = history
        .recent_detections()
        .map(|event| event.at_us)
        .collect();
    assert_eq!(detections, [18, 15, 12, 9]);
    assert_eq!(history.newest_first().count(), 20);
}

#[test]
fn normal_motion_evicts_raw_rows_but_only_explicit_clear_removes_recent_detections() {
    let mut history = EventHistory::default();
    history.record(movement(10, true));
    for _ in 0..2_047 {
        history.record(movement(10, false));
    }
    assert_eq!(history.recent_detections().count(), 1);

    history.record(movement(10, false));
    assert_eq!(history.newest_first().count(), 2_049);
    assert_eq!(history.recent_detections().count(), 1);
    for at_us in 11..=80_010 {
        history.record(movement(at_us, false));
    }
    assert_eq!(history.recent_detections().next().unwrap().at_us, 10);
    assert_eq!(
        history
            .newest_first()
            .filter(|event| event.detection.anomaly)
            .count(),
        1
    );

    history.record(movement(20, true));
    history.clear();
    assert_eq!(history.newest_first().count(), 0);
    assert_eq!(history.recent_detections().count(), 0);
    history.record(movement(30, true));
    assert_eq!(history.recent_detections().next().unwrap().at_us, 30);
}

#[test]
fn archived_detections_are_bounded_and_never_duplicate_live_rows() {
    let mut history = EventHistory::default();
    for i in 0..300 {
        history.record(movement(i / 2, true));
    }
    for i in 0..2048 {
        history.record(movement(150 + i, false));
    }
    history.record(movement(3000, true));
    let anomalies: Vec<_> = history
        .newest_first()
        .filter(|event| event.detection.anomaly)
        .map(|event| event.at_us)
        .collect();
    assert_eq!(anomalies.len(), 129);
    assert_eq!(&anomalies[..3], &[3000, 149, 149]);
    assert_eq!(anomalies.last(), Some(&86));
    assert_eq!(history.newest_first().count(), 2048 + 128);
}
