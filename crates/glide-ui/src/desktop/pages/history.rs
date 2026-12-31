use super::*;
use crate::desktop::Column;
use glide_charts::Telemetry;
use glide_engine::{Decision, Reasons};
use std::{
    io::{BufWriter, Write},
    path::Path,
};

const DECISIONS: [&str; 5] = [
    "All decisions",
    "Accepted",
    "Suppressed",
    "Observed",
    "Fail open",
];
fn reason_filter(index: usize) -> &'static str {
    if index == 0 {
        "All reasons"
    } else {
        Reasons::LABELS[index - 1]
    }
}

impl Dashboard {
    pub fn event_history(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let source;
        let events = if let Some(frozen) = &self.history.frozen {
            frozen
        } else {
            source = self.engine.history();
            &source
        };
        let query = self.history.query.to_lowercase();
        let mut matching: Vec<_> = events
            .iter()
            .copied()
            .filter(|event| {
                let decision = decision_label(event.detection.decision);
                (self.history.decision == 0 || decision == DECISIONS[self.history.decision])
                    && (self.history.reason == 0
                        || event
                            .detection
                            .reasons
                            .labels()
                            .any(|reason| reason == reason_filter(self.history.reason)))
                    && (query.is_empty()
                        || decision.to_lowercase().contains(&query)
                        || event
                            .detection
                            .kind
                            .is_some_and(|kind| kind.name().to_lowercase().contains(&query))
                        || event
                            .detection
                            .reasons
                            .labels()
                            .any(|reason| reason.to_lowercase().contains(&query)))
            })
            .collect();
        matching.sort_by(|a, b| {
            let order = match self.history.column {
                Column::Time => a.at_us.cmp(&b.at_us),
                Column::Distance => a
                    .detection
                    .motion
                    .distance
                    .total_cmp(&b.detection.motion.distance),
                Column::Dx => a
                    .detection
                    .motion
                    .delta
                    .x
                    .total_cmp(&b.detection.motion.delta.x),
                Column::Dy => a
                    .detection
                    .motion
                    .delta
                    .y
                    .total_cmp(&b.detection.motion.delta.y),
                Column::Speed => a
                    .detection
                    .motion
                    .speed
                    .total_cmp(&b.detection.motion.speed),
                Column::Score => a.detection.score.total_cmp(&b.detection.score),
                Column::Reason => a
                    .detection
                    .reasons
                    .labels()
                    .cmp(b.detection.reasons.labels()),
                Column::Decision => {
                    decision_label(a.detection.decision).cmp(decision_label(b.detection.decision))
                }
            };
            if self.history.ascending {
                order
            } else {
                order.reverse()
            }
        });
        self.history.matching = matching;
        let count = self.history.matching.len();
        self.section(p, "Last 2,048 movements and up to 128 older detections. Time is measured from app launch.")
            .size_full().overflow_hidden()
            .child(div().flex().gap_2().flex_wrap().items_center()
                .child(edit_field("event-search", &self.history.query, "Search decisions or reasons", p, cx.listener(|view, event: &KeyDownEvent, _, cx| {
                    edit_text(&mut view.history.query, event, 96, cx);
                    cx.notify();
                })))
                .child(button("decision-filter", DECISIONS[self.history.decision], self.history.decision != 0, p)
                    .on_click(cx.listener(|view, _, _, cx| { view.history.decision = (view.history.decision + 1) % DECISIONS.len(); cx.notify(); })))
                .child(button("reason-filter", reason_filter(self.history.reason), self.history.reason != 0, p)
                    .on_click(cx.listener(|view, _, _, cx| { view.history.reason = (view.history.reason + 1) % (Reasons::LABELS.len() + 1); cx.notify(); })))
                .child(button("pause-history", if self.history.frozen.is_some() { "Resume" } else { "Pause" }, self.history.frozen.is_some(), p)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.history.frozen = if view.history.frozen.is_some() { None } else { Some(view.engine.history()) };
                        cx.notify();
                    })))
                .child(button("clear-history", "Clear", false, p)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.engine.clear_history();
                        if let Some(frozen) = &mut view.history.frozen { frozen.clear(); }
                        view.history.selected = None;
                        cx.notify();
                    })))
                .child(button("export-events", "Export visible CSV…", false, p)
                    .on_click(cx.listener(|view, _, _, cx| {
                        let events = view.history.matching.clone();
                        view.export_file("plexa-glide-events.csv", cx, move |path| export_events(path, &events));
                    }))))
            .child(label("CSV includes relative times, movement deltas, event rates and detection details. Share only if you intend to disclose that data.", p.dim))
            .child(card(p).min_h(px(0.)).flex_1().flex().flex_col().overflow_hidden()
                .child(div().flex().px_2().py_1().gap_1().children(table_columns().map(|(column, name, weight)| {
                    let text = if column == self.history.column { format!("{name} {}", if self.history.ascending { "↑" } else { "↓" }) } else { name.into() };
                    button(name, text, column == self.history.column, p).min_w(px(0.)).flex_grow().flex_basis(px(weight))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.history.ascending = if view.history.column == column { !view.history.ascending } else { column != Column::Time };
                            view.history.column = column;
                            cx.notify();
                        }))
                })))
                .when(count == 0, |node| node.child(div().p_4().child(label("No matching events.", p.dim))))
                .when(count != 0, |node| node.child(uniform_list("history-rows", count, cx.processor(move |view, visible: std::ops::Range<usize>, _, cx| {
                    visible.filter_map(|index| view.history.matching.get(index).copied().map(|event| {
                        event_row(event, p).id(index).cursor_pointer()
                            .hover(move |style| style.bg(rgb(p.hover)))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.history.selected = Some(event);
                                cx.notify();
                            }))
                    })).collect()
                })).flex_1().min_h(px(0.)).w_full())))
            .when_some(self.history.selected, |node, event| {
                let motion = event.detection.motion;
                let detection = event.detection;
                let reasons = detection.reasons.labels().collect::<Vec<_>>().join(", ");
                node.child(card(p).p_2().flex().items_center().justify_between().gap_2()
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col()
                        .when(detection.evidence.ready,|node|node.child(label(format!("NIS {:.2}  ·  D² {:.2}  ·  Innovation {:.2} px  ·  CUSUM {:.2}  ·  Turn {:.1}°",detection.evidence.nis,detection.evidence.mahalanobis_sq,detection.evidence.innovation_px,detection.evidence.cusum,detection.evidence.angle_deg),p.dim)))
                        .when_some(detection.transition,|node,t|node.child(label(format!("Display {} → {}  ·  Boundary {:.1} px  ·  Expected {:.1} px  ·  Heading {:.1}°",t.from+1,t.to+1,t.boundary_distance,t.expected_px,t.heading_deg),p.dim)))
                        .child(label(format!("{} · {} · {} Hz · {}",
                            detection.kind.map_or_else(|| decision_label(detection.decision), |kind| kind.name()),
                            detection.movement_state.name(), event.input_rate_hz, reasons), p.text))
                        .child(label(format!("{:.3} s  ·  {:.3} ms interval  ·  {:.2} px/ms² acceleration  ·  {:.2} px prediction error  ·  {:.2} µs processing",
                            event.at_us as f64 / 1_000_000.0, motion.dt_ms, motion.acceleration, motion.prediction_error, event.processing_us), p.dim)))
                    .child(button("close-event-detail", "Close details", false, p).on_click(cx.listener(|view, _, _, cx| {
                        view.history.selected = None;
                        cx.notify();
                    }))))
            })
            .into_any_element()
    }
}

fn decision_label(decision: Decision) -> &'static str {
    match decision {
        Decision::Accept => "Accepted",
        Decision::Reject => "Suppressed",
        Decision::ObserveOnly => "Observed",
        Decision::FailOpen => "Fail open",
    }
}

fn table_columns() -> [(Column, &'static str, f32); 8] {
    [
        (Column::Time, "Time", 54.),
        (Column::Distance, "Distance", 57.),
        (Column::Dx, "ΔX", 38.),
        (Column::Dy, "ΔY", 38.),
        (Column::Speed, "Speed", 51.),
        (Column::Score, "Score", 42.),
        (Column::Reason, "Reason", 111.),
        (Column::Decision, "Decision", 74.),
    ]
}

pub(super) fn event_row(event: Telemetry, p: Palette) -> Div {
    let detection = event.detection;
    let motion = detection.motion;
    let reasons = detection.reasons.labels().collect::<Vec<_>>().join(", ");
    let values = [
        format!("{:.3}s", event.at_us as f64 / 1e6),
        format!("{:.0} px", motion.distance),
        format!("{:.0}", motion.delta.x),
        format!("{:.0}", motion.delta.y),
        format!("{:.2}", motion.speed),
        format!("{:.2}", detection.score),
        if reasons.is_empty() {
            "—".into()
        } else {
            reasons
        },
        decision_label(detection.decision).into(),
    ];
    div()
        .h(px(27.))
        .w_full()
        .flex()
        .px_2()
        .gap_1()
        .items_center()
        .border_t_1()
        .border_color(rgb(p.border))
        .children(
            values
                .into_iter()
                .zip(table_columns())
                .map(|(value, (column, _, weight))| {
                    let color =
                        if column == Column::Decision && detection.decision == Decision::Reject {
                            p.danger
                        } else {
                            p.text
                        };
                    label(value, color)
                        .flex_grow()
                        .flex_basis(px(weight))
                        .min_w(px(0.))
                        .pl_2()
                        .truncate()
                }),
        )
}

fn anomaly_cells(p: Palette, color: u32, values: [String; 7]) -> Div {
    div()
        .flex()
        .w_full()
        .gap_1()
        .px_2()
        .py_1()
        .border_t_1()
        .border_color(rgb(p.border))
        .children(
            values
                .into_iter()
                .zip([56., 122., 63., 65., 44., 68., 116.])
                .map(|(value, weight)| {
                    label(value, color)
                        .min_w(px(0.))
                        .flex_grow()
                        .flex_basis(px(weight))
                        .truncate()
                }),
        )
}

pub(super) fn anomaly_header(p: Palette) -> Div {
    anomaly_cells(
        p,
        p.dim,
        [
            "Time",
            "Anomaly type",
            "Distance",
            "Velocity",
            "Score",
            "Action",
            "Monitor transition",
        ]
        .map(String::from),
    )
}

pub(super) fn anomaly_row(event: Telemetry, p: Palette) -> Div {
    let detection = event.detection;
    anomaly_cells(
        p,
        p.text,
        [
            format!("{:.3} s", event.at_us as f64 / 1e6),
            detection.kind.map_or("—", |kind| kind.name()).into(),
            format!("{:.0} px", detection.motion.distance),
            format!("{:.2} px/ms", detection.motion.speed),
            format!("{:.2}", detection.score),
            decision_label(detection.decision).into(),
            detection.transition.map_or_else(
                || "—".into(),
                |entry| format!("{} → {}", entry.from + 1, entry.to + 1),
            ),
        ],
    )
}

fn export_events(path: &Path, events: &[Telemetry]) -> std::io::Result<()> {
    let file = std::fs::File::create_new(path)?;
    write_events(BufWriter::new(file), events)
}

fn write_events(mut writer: impl Write, events: &[Telemetry]) -> std::io::Result<()> {
    writeln!(
        writer,
        "time_us,distance_px,delta_x_px,delta_y_px,speed_px_ms,score,reasons,decision,kind,axis,movement,interval_ms,prediction_error_px,observed_hz,processing_us,nis,mahalanobis_sq,innovation_px,perpendicular_px,angle_deg,efficiency,cusum,oscillation_hz,robust_ready"
    )?;
    for event in events {
        let detection = event.detection;
        let motion = detection.motion;
        let reasons = detection.reasons.labels().collect::<Vec<_>>().join("|");
        writeln!(
            writer,
            "{},{:.2},{:.2},{:.2},{:.4},{:.4},{},{},{},{},{},{:.3},{:.2},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.2},{:.3},{:.3},{:.2},{}",
            event.at_us,
            motion.distance,
            motion.delta.x,
            motion.delta.y,
            motion.speed,
            detection.score,
            reasons,
            decision_label(detection.decision),
            detection.kind.map_or("", |kind| kind.name()),
            detection.axis_kind.map_or("", |kind| kind.name()),
            detection.movement_state.name(),
            motion.dt_ms,
            motion.prediction_error,
            event.input_rate_hz,
            event.processing_us,
            detection.evidence.nis,
            detection.evidence.mahalanobis_sq,
            detection.evidence.innovation_px,
            detection.evidence.perpendicular,
            detection.evidence.angle_deg,
            detection.evidence.efficiency,
            detection.evidence.cusum,
            detection.oscillation_hz,
            detection.evidence.ready
        )?;
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::{Reasons, Telemetry, write_events};
    use glide_engine::{AnomalyKind, Detection, MovementState};

    #[test]
    fn corner_export_separates_audit_from_suppression() {
        let mut detected = Detection {
            kind: Some(AnomalyKind::CornerTeleport),
            anomaly: true,
            decision: glide_engine::Decision::Reject,
            ..Default::default()
        };
        detected.note(Reasons::BOUNDARY);
        detected.note(Reasons::CORNER);
        let mut observed = Detection {
            kind: Some(AnomalyKind::CursorRelocation),
            anomaly: true,
            decision: glide_engine::Decision::ObserveOnly,
            ..Default::default()
        };
        observed.note(Reasons::CORNER);
        observed.note(Reasons::NO_PHYSICAL_REPORT);
        let mut output = Vec::new();
        let events = [detected, observed].map(|detection| Telemetry {
            detection,
            at_us: 1000,
            input_rate_hz: 0,
            processing_us: 0.,
        });
        write_events(&mut output, &events).unwrap();
        let csv = String::from_utf8(output).unwrap();
        assert!(csv.contains("Monitor boundary|Corner proximity,Suppressed,Corner teleport,"));
        assert!(
            csv.contains("Corner proximity|No physical hook report,Observed,Cursor relocation,")
        );
    }

    #[test]
    fn export_retains_reasons_and_submillisecond_timing() {
        let mut detection = Detection {
            kind: Some(AnomalyKind::MicroJump),
            axis_kind: Some(AnomalyKind::VerticalSpike),
            movement_state: MovementState::Slow,
            ..Detection::default()
        };
        detection.motion.dt_ms = 0.125;
        detection.fail_open(Reasons::CURSOR_MISMATCH);
        let mut output = Vec::new();
        write_events(
            &mut output,
            &[Telemetry {
                at_us: 125,
                detection,
                processing_us: 0.5,
                input_rate_hz: 8000,
            }],
        )
        .unwrap();
        let csv = String::from_utf8(output).unwrap();
        let mut lines = csv.lines();
        let header = lines.next().unwrap();
        let row = lines.next().unwrap();
        assert_eq!(header.split(',').count(), row.split(',').count());
        assert!(row.ends_with(
            "Cursor out of sync,Fail open,Micro-jump,Vertical spike,Slow,0.125,0.00,8000,0.500,0.000,0.000,0.000,0.000,0.00,0.000,0.000,0.00,false"
        ));
    }
}
