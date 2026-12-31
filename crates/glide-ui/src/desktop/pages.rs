mod controls;
mod history;
mod preferences;

use super::{
    Dashboard, Page,
    components::*,
    graph::{Plot, graph, spark},
};
use glide_charts::Metric;
use glide_engine::{Mode, MovementState, Profile};
use gpui::{prelude::*, *};
use std::sync::Arc;

impl Dashboard {
    fn section(&self, p: Palette, description: &'static str) -> Div {
        div()
            .w_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title(self.page.label(), 21., p))
                    .child(label(description, p.dim)),
            )
            .when_some(self.feedback.clone(), |node, message| {
                node.child(card(p).px_3().py_2().child(label(message, p.warning)))
            })
    }

    fn profile_buttons(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap_2()
            .flex_wrap()
            .children(Profile::ALL.map(|profile| {
                button(
                    profile.name(),
                    profile.name(),
                    self.settings.profile == profile,
                    p,
                )
                .on_click(cx.listener(move |view, _, _, cx| view.pick_profile(profile, cx)))
            }))
    }

    pub fn overview(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let snapshot = self.engine.snapshot(30, 420);
        let latest_speed = snapshot
            .latest
            .map(|event| format!("{:.2} px/ms", event.detection.motion.speed))
            .unwrap_or_else(|| "—".into());
        let mode = self.engine.safety.mode();
        let rate = if mode == Mode::Off || !self.engine.safety.hook_ok() {
            "—".to_owned()
        } else {
            format!(
                "{} Hz",
                snapshot.latest.map_or(0, |event| event.input_rate_hz)
            )
        };
        let entity = cx.entity().downgrade();
        let recent = self.engine.recent_detections();
        let header = div()
            .flex()
            .justify_between()
            .items_center()
            .gap_3()
            .flex_wrap()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title("Overview", 21., p))
                    .child(label(
                        format!(
                            "{} profile  ·  {}",
                            self.settings.profile.name(),
                            mode_name(mode)
                        ),
                        p.dim,
                    )),
            )
            .child(
                button(
                    "overview-mode",
                    if mode == Mode::Protect {
                        "Disable protection"
                    } else {
                        "Enable protection"
                    },
                    mode == Mode::Protect,
                    p,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.set_mode(
                        if view.engine.safety.mode() == Mode::Protect {
                            Mode::Off
                        } else {
                            Mode::Protect
                        },
                        cx,
                    );
                })),
            );
        let totals = [
            ("Detected anomalies", snapshot.session.detected.to_string()),
            ("Suppressed jumps", snapshot.session.suppressed.to_string()),
            ("Cursor speed", latest_speed),
            ("Observed event rate", rate),
        ];
        let stats = snapshot.advanced;
        let stability = stats.stability_score.map_or_else(
            || stats.stability.name().to_owned(),
            |score| format!("{} · {score}/100", stats.stability.name()),
        );
        let movement = snapshot
            .latest
            .map_or(MovementState::Idle, |event| event.detection.movement_state);
        let measurements = [
            ("Surface stability estimate", stability),
            ("Movement state", movement.name().into()),
            (
                "Micro-jumps prevented",
                stats.micro_jumps_prevented.to_string(),
            ),
            ("Teleports prevented", stats.teleports_prevented.to_string()),
            (
                "Cross-monitor anomalies",
                stats.cross_monitor_anomalies.to_string(),
            ),
            (
                "Largest detected displacement",
                format!("{:.0} px", stats.largest_detected_displacement),
            ),
            (
                "Average processing latency",
                stats
                    .processing_average()
                    .map_or_else(|| "—".into(), |us| format!("{us:.2} µs")),
            ),
        ];
        div()
            .w_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(header)
            .when_some(self.feedback.clone(), |node, message| {
                node.child(label(message, p.warning))
            })
            .when_some(self.engine.status(), |node, message| {
                node.child(label(message, p.warning))
            })
            .child(div().flex().gap_2().children(totals.map(|(name, value)| {
                card(p)
                    .flex_1()
                    .min_w(px(0.))
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(name, p.dim))
                    .child(title(value, 20., p))
            })))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(measurements.map(|(name, value)| {
                        card(p)
                            .flex_1()
                            .min_w(px(145.))
                            .px_3()
                            .py_2()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(label(name, p.dim))
                            .child(title(value, 14., p))
                    })),
            )
            .child(graph(
                Plot {
                    metric: Metric::Speed,
                    right_us: snapshot.end_us,
                    seconds: 30,
                    threshold: self.settings.config().score,
                    overview: true,
                },
                snapshot.points.into(),
                p,
                move |cx| {
                    let _ = entity.update(cx, |_, cx| cx.notify());
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .items_center()
                    .child(label("Sensitivity profile", p.dim))
                    .child(self.profile_buttons(p, cx)),
            )
            .child(
                card(p)
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(title("Recent detections", 14., p))
                            .child(button("all-events", "Event History", false, p).on_click(
                                cx.listener(|view, _, _, cx| {
                                    view.page = Page::History;
                                    cx.notify();
                                }),
                            )),
                    )
                    .when(recent.is_empty(), |node| {
                        node.child(label(
                            "No anomalies detected in the current history.",
                            p.dim,
                        ))
                    })
                    .when(!recent.is_empty(), |node| {
                        node.child(history::anomaly_header(p))
                    })
                    .children(
                        recent
                            .into_iter()
                            .map(|event| history::anomaly_row(event, p)),
                    ),
            )
            .into_any_element()
    }

    pub fn performance(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let live;
        let snapshot = if let Some(frozen) = &self.frozen {
            frozen
        } else {
            live = self.engine.snapshot(self.seconds, 440);
            &live
        };
        let threshold = self.settings.config().score;
        let start = snapshot.end_us.saturating_sub(self.seconds * 1_000_000);
        let points: Arc<[_]> = snapshot
            .points
            .iter()
            .copied()
            .filter(|bucket| bucket.at_us >= start)
            .collect::<Vec<_>>()
            .into();
        let entity = cx.entity().downgrade();
        self.section(
            p,
            "Movement and processing measurements from the active mouse hook.",
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .children([10, 30, 60, 300].map(|seconds| {
                    button(
                        ("time-range", seconds as usize),
                        if seconds == 300 {
                            "5 min".into()
                        } else {
                            format!("{seconds} s")
                        },
                        self.seconds == seconds,
                        p,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.seconds = seconds;
                        cx.notify();
                    }))
                }))
                .child(
                    button(
                        "pause-graph",
                        if self.frozen.is_some() {
                            "Resume"
                        } else {
                            "Pause"
                        },
                        self.frozen.is_some(),
                        p,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.frozen = if view.frozen.is_some() {
                            None
                        } else {
                            Some(view.engine.snapshot(300, 3_000))
                        };
                        cx.notify();
                    })),
                ),
        )
        .child(
            div()
                .flex()
                .gap_3()
                .child(
                    div()
                        .w(px(190.))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(Metric::ALL.map(|metric| {
                            let latest = points
                                .last()
                                .map(|bucket| {
                                    format!("{:.2} {}", bucket.value(metric).last, metric.unit())
                                })
                                .unwrap_or_else(|| "—".into());
                            button(metric.label(), "", self.metric == metric, p)
                                .w_full()
                                .h(px(43.))
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .truncate()
                                        .child(metric.label())
                                        .child(label(latest, p.dim)),
                                )
                                .child(spark(metric, points.clone(), p))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.metric = metric;
                                    cx.notify();
                                }))
                        })),
                )
                .child(div().flex_1().min_w(px(0.)).child(graph(
                    Plot {
                        metric: self.metric,
                        right_us: snapshot.end_us,
                        seconds: self.seconds,
                        threshold,
                        overview: false,
                    },
                    points,
                    p,
                    move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    },
                ))),
        )
        .child(
            card(p)
                .p_3()
                .flex()
                .gap_4()
                .flex_wrap()
                .child(label(
                    format!("Session input events  {}", snapshot.session.observed),
                    p.dim,
                ))
                .child(label(
                    format!("Anomalies passed through  ·  Cursor mismatch {}  ·  Recovery {}  ·  Other {}",snapshot.advanced.cursor_bypasses,snapshot.advanced.recovery_bypasses,snapshot.advanced.other_bypasses),
                    p.dim,
                ))
                .child(label(
                    format!("Cursor relocations without physical reports  {}",snapshot.advanced.relocations),p.dim,
                ))
                .child(label(
                    format!("Dropped telemetry  {}", snapshot.session.dropped),
                    p.dim,
                ))
                .child(label(
                    format!("Lifetime suppressed  {}", snapshot.lifetime.suppressed),
                    p.dim,
                )),
        )
        .child(self.mouse_diagnostics(p, cx))
        .into_any_element()
    }

    fn mouse_diagnostics(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let health = self.engine.input_health();
        let off = self.engine.safety.mode() == Mode::Off;
        let status = if !health.online {
            "Raw Input unavailable"
        } else if off {
            "Monitoring off"
        } else if health.pending {
            "Hook recovery pending"
        } else if !self.engine.safety.hook_ok() {
            "Mouse hook unavailable"
        } else {
            "Raw Input on"
        };
        card(p).p_3().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().justify_between().gap_2()
                .child(title("Mouse diagnostics",14.,p))
                .child(label(format!("{status}  ·  Hook restarts  {}",health.restarts),p.dim)))
            .when(health.online && !off && health.mice.is_empty(),|node| node.child(label("Move a mouse to see its individual reports.",p.dim)))
            .children(health.mice.into_iter().map(|mouse| {
                let number = mouse.number;
                let driver = if mouse.driver_hz==0 { "unknown".to_owned() } else { format!("{} Hz",mouse.driver_hz) };
                let estimate = mouse.dpi.map_or_else(||"DPI unmeasured".to_owned(),|dpi|format!("≈ {dpi} DPI"));
                div().border_t_1().border_color(rgb(p.border)).pt_2().flex().flex_wrap().items_center().gap_2().justify_between()
                    .child(div().flex().flex_col().gap_1()
                        .child(title(format!("Mouse {number}  ·  {estimate}"),13.,p))
                        .child(label(format!("Motion {} Hz  ·  Peak {} Hz  ·  Driver {driver}",mouse.motion_hz,mouse.peak_hz),p.text))
                        .child(label(format!("{} reports  ·  {} buffered  ·  {} raw outliers  ·  {} sideways",mouse.reports,mouse.buffered,mouse.outliers,mouse.transverse),p.dim))
                        .child(label(format!("{}  ·  {:.0} µs mean interval  ·  {:.0}/100 stability",if mouse.absolute{"Absolute"}else{"Relative"},mouse.mean_interval_us,mouse.stability),p.dim))
                        .when(mouse.invalid_sweep,|node|node.child(label("Sweep too short or uneven. Try again.",p.warning))))
                    .when(!off && !mouse.measuring && !mouse.absolute,|node|node.child(button(("measure-dpi",number as usize),"Measure DPI",false,p)
                        .on_click(cx.listener(move |view,_,_,cx|{
                            view.engine.measure_dpi(number);
                            let timer = cx.background_executor().clone();
                            cx.spawn(async move |view,cx|{
                                timer.timer(std::time::Duration::from_millis(5050)).await;
                                let _ = view.update(cx,|_,cx|cx.notify());
                            }).detach();
                            cx.notify();
                        }))))
                    .when(mouse.measuring,|node|node.child(label("Move 5.08 cm now, then hold still.",p.primary)))
            }))
            .child(label("To estimate DPI, click Measure DPI and move that mouse 5.08 cm (2 in) in a straight line within 5 seconds. Hold still until the result appears.",p.dim))
            .child(label("Motion rate counts moving reports. Raw outliers are unusual sensor counts, not confirmed faults.",p.dim))
    }

    pub fn about(&self, p: Palette) -> AnyElement {
        self.section(p, "Intelligent mouse stabilizer for Windows 11.")
            .child(card(p).p_4().flex().flex_col().gap_2()
                .child(title("Plexa Glide 0.1.0-beta", 19., p))
                .child(label("Smooth movement. Precise control.", p.text))
                .child(label("Plexa Glide uses local motion statistics to identify unusually large jumps. The score is a heuristic. An isolated deliberate flick can resemble a tracking error.", p.dim)))
            .child(card(p).p_4().flex().flex_col().gap_2()
                .child(title("Global shortcuts", 15., p))
                .child(label("Ctrl + Alt + G                  Toggle protection", p.text))
                .child(label("Ctrl + Alt + Shift + G      Emergency disable", p.text))
                .child(label("Ctrl + Alt + M                  Monitor Only", p.text)))
            .child(card(p).p_4().flex().flex_col().gap_2()
                .child(title("Privacy", 15., p))
                .child(label("Plexa Glide runs offline. Its mouse hook processes screen coordinates locally. Diagnostic CSV files are created only when you export them.", p.dim))
                .child(label("Raw Input behavior in games requires separate validation.", p.dim)))
            .into_any_element()
    }
}

fn edit_field(
    id: &'static str,
    text: &str,
    placeholder: &'static str,
    p: Palette,
    listener: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    card(p)
        .id(id)
        .focusable()
        .tab_index(0)
        .px_2()
        .h(px(28.))
        .w(px(190.))
        .flex()
        .items_center()
        .truncate()
        .focus(move |style| style.border_color(rgb(p.primary)))
        .on_key_down(listener)
        .child(label(
            if text.is_empty() {
                placeholder.to_owned()
            } else {
                text.to_owned()
            },
            if text.is_empty() { p.dim } else { p.text },
        ))
}

fn edit_text(text: &mut String, event: &KeyDownEvent, maximum: usize, cx: &mut App) {
    let key = &event.keystroke;
    if key.modifiers.control && key.key == "a" {
        text.clear();
    } else if key.modifiers.control && key.key == "v" {
        if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let remaining = maximum.saturating_sub(text.chars().count());
            text.extend(
                pasted
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(remaining),
            );
        }
    } else if key.key == "backspace" {
        text.pop();
    } else if !key.modifiers.control
        && !key.modifiers.alt
        && let Some(chars) = &key.key_char
    {
        let remaining = maximum.saturating_sub(text.chars().count());
        text.extend(
            chars
                .chars()
                .filter(|character| !character.is_control())
                .take(remaining),
        );
    }
}
