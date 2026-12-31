use super::*;

use crate::sensitivity::{MAX_SCORE, MIN_SCORE, keyboard_score, score_at};
use glide_engine::{Config, Features, Stage};
use std::{cell::Cell, rc::Rc};

impl Dashboard {
    pub fn protection(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let config = self.settings.config();
        let preview = self
            .engine
            .snapshot(0, 1)
            .latest
            .map(|event| event.detection);
        let threshold = preview
            .filter(|detection| detection.speed_threshold > 0.0)
            .map(|detection| {
                format!(
                    "{:.2} px/ms speed  ·  {:.0} px distance",
                    detection.speed_threshold, detection.distance_threshold
                )
            })
            .unwrap_or_else(|| "Move the mouse to refresh the threshold preview.".into());
        let mut controls = card(p)
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(title("Detection sensitivity", 15., p))
            .child(self.sensitivity_slider(config.score, p, cx));
        for field in PARAMS {
            controls = controls.child(
                div()
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .pt_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(title(field.name, 13., p))
                            .child(label(field.help, p.dim)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                button(
                                    SharedString::from(format!("decrease-{}", field.name)),
                                    "−",
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.modify_config(cx, |config| (field.adjust)(config, -1))
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .w(px(66.))
                                    .text_center()
                                    .child(label((field.value)(config), p.text)),
                            )
                            .child(
                                button(
                                    SharedString::from(format!("increase-{}", field.name)),
                                    "+",
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.modify_config(cx, |config| (field.adjust)(config, 1))
                                    },
                                )),
                            ),
                    ),
            );
        }
        self.section(p, "Choose how Plexa Glide responds to unexpected movement.")
            .child(
                card(p)
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title("Operating mode", 15., p))
                    .child(div().flex().gap_2().flex_wrap().children(
                        [Mode::Protect, Mode::Monitor, Mode::Off].map(|mode| {
                            button(
                                mode_name(mode),
                                mode_name(mode),
                                self.engine.safety.mode() == mode,
                                p,
                            )
                            .on_click(cx.listener(move |view, _, _, cx| view.set_mode(mode, cx)))
                        }),
                    ))
                    .child(label(
                        if self.engine.safety.hotkey_ok() {
                            "Emergency shortcut is registered."
                        } else {
                            "Emergency shortcut unavailable. Free Ctrl + Alt + Shift + G, then select Protection enabled to retry."
                        },
                        p.dim,
                    )),
            )
            .child(
                card(p)
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title("Profile", 15., p))
                    .child(self.profile_buttons(p, cx))
                    .child(label(format!("Threshold preview  ·  {threshold}"), p.dim)),
            )
            .child(
                card(p).p_3().flex().flex_col().gap_2()
                    .child(button("advanced-detection", if self.advanced_detection { "Hide Advanced Detection" } else { "Show Advanced Detection" }, self.advanced_detection, p)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.advanced_detection = !view.advanced_detection;
                            cx.notify();
                        })))
                    .when(self.advanced_detection, |panel| {
                        panel.children(FEATURES.map(|(name, help, field)| {
                            let mut flags = config.features;
                            let enabled = *field(&mut flags);
                            div().flex().flex_col().items_start().gap_1()
                                .child(button(name, format!("{name}  ·  {}", if enabled { "On" } else { "Off" }), enabled, p)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        let mut flags = view.settings.config().features;
                                        let value = field(&mut flags);
                                        *value = !*value;
                                        view.settings.detection_features = Some(flags);
                                        view.save(cx);
                                    })))
                                .child(label(help, p.dim))
                        })).child(controls)
                    }),
            )
            .child(
                button("restore-protection", "Restore recommended settings", false, p).on_click(
                    cx.listener(|view, _, _, cx| {
                        view.settings.custom = Config::default();
                        view.settings.detection_features = None;
                        view.pick_profile(Profile::Adaptive, cx);
                    }),
                ),
            )
            .into_any_element()
    }

    fn sensitivity_slider(
        &self,
        score: f64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let shown = self.sensitivity_preview.unwrap_or(score);
        let track_bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
        let score_at_pointer = {
            let track_bounds = track_bounds.clone();
            move |x: Pixels| {
                let bounds = track_bounds.get()?;
                score_at(x.into(), bounds.left().into(), bounds.size.width.into())
            }
        };
        let pressed_score = score_at_pointer.clone();
        let dragged_score = score_at_pointer.clone();
        let release = move |view: &mut Dashboard,
                            event: &MouseUpEvent,
                            _: &mut Window,
                            cx: &mut Context<Self>| {
            if let Some(preview) = view.sensitivity_preview.take() {
                view.apply_score(score_at_pointer(event.position.x).unwrap_or(preview), cx);
                cx.notify();
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(
                format!("Heuristic score threshold   {shown:.2}"),
                p.dim,
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(label("Stronger", p.dim))
                    .child(
                        div()
                            .id("sensitivity-slider")
                            .flex_1()
                            .max_w(px(320.))
                            .h(px(28.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(rgb(p.surface))
                            .focusable()
                            .tab_index(0)
                            .cursor_pointer()
                            .focus(move |style| style.border_color(rgb(p.primary)))
                            .tooltip(move |_, cx| {
                                cx.new(|_| {
                                    Tooltip("Adjust with arrow keys, Home or End.".into(), p)
                                })
                                .into()
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                                    view.sensitivity_preview = pressed_score(event.position.x);
                                    cx.notify();
                                }),
                            )
                            .on_mouse_move(cx.listener(
                                move |view, event: &MouseMoveEvent, _, cx| {
                                    if view.sensitivity_preview.is_some()
                                        && event.pressed_button == Some(MouseButton::Left)
                                        && let Some(score) = dragged_score(event.position.x)
                                        && view.sensitivity_preview != Some(score)
                                    {
                                        view.sensitivity_preview = Some(score);
                                        cx.notify();
                                    }
                                },
                            ))
                            .on_mouse_up(MouseButton::Left, cx.listener(release.clone()))
                            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
                            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "escape"
                                    && view.sensitivity_preview.take().is_some()
                                {
                                    cx.notify();
                                    cx.stop_propagation();
                                } else if let Some(score) = keyboard_score(
                                    &event.keystroke.key,
                                    view.settings.config().score,
                                ) {
                                    view.apply_score(score, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        let track = Bounds::new(
                                            point(bounds.left() + px(7.), bounds.top()),
                                            size(
                                                (bounds.size.width - px(14.)).max(px(0.)),
                                                bounds.size.height,
                                            ),
                                        );
                                        track_bounds.set(Some(track));
                                        track
                                    },
                                    move |_, track, window, _| {
                                        if track.size.width <= px(0.) {
                                            return;
                                        }
                                        let proportion =
                                            ((shown - MIN_SCORE) / (MAX_SCORE - MIN_SCORE)) as f32;
                                        let filled = track.size.width * proportion.clamp(0., 1.);
                                        let left = track.left();
                                        let y = track.center().y;
                                        let mut rail = fill(
                                            Bounds::new(
                                                point(left, y - px(2.)),
                                                size(track.size.width, px(4.)),
                                            ),
                                            rgb(p.border),
                                        );
                                        rail.corner_radii = px(2.).into();
                                        window.paint_quad(rail);
                                        if filled > px(0.) {
                                            let mut active = fill(
                                                Bounds::new(
                                                    point(left, y - px(2.)),
                                                    size(filled, px(4.)),
                                                ),
                                                rgb(p.primary),
                                            );
                                            active.corner_radii = px(2.).into();
                                            window.paint_quad(active);
                                        }
                                        let mut thumb = fill(
                                            Bounds::new(
                                                point(left + filled - px(6.), y - px(6.)),
                                                size(px(12.), px(12.)),
                                            ),
                                            rgb(p.primary),
                                        );
                                        thumb.corner_radii = px(6.).into();
                                        window.paint_quad(thumb);
                                    },
                                )
                                .size_full(),
                            ),
                    )
                    .child(label("Lighter", p.dim)),
            )
    }

    fn apply_score(&mut self, score: f64, cx: &mut Context<Self>) {
        let had_preview = self.sensitivity_preview.take().is_some();
        if self.settings.config().score != score {
            self.modify_config(cx, |config| config.score = score);
        } else if had_preview {
            cx.notify();
        }
    }

    fn modify_config(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Config)) {
        let mut config = self.settings.config();
        edit(&mut config);
        if config.is_valid() {
            self.settings.custom = config;
            self.pick_profile(Profile::Custom, cx);
        }
    }

    pub fn calibration(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (stage, remaining) = self.engine.calibration_status();
        let recommendation = if stage == Some(Stage::Complete) {
            self.engine.calibration_recommendation()
        } else {
            None
        };
        let stages = [
            (Stage::Slow, "Slow movement", "5 s"),
            (Stage::Normal, "Normal movement", "10 s"),
            (Stage::Fast, "Fast intentional movement", "5 s"),
            (Stage::Turns, "Rapid directional changes", "5 s"),
            (Stage::Surface, "Problem surface (noise only)", "10 s"),
        ];
        self.section(p, "Measure how you move the mouse on the surface you normally use. Input passes through during calibration.")
            .child(card(p).p_4().flex().flex_col().gap_3()
                .when(stage.is_none(),|node|node.child(div().flex().flex_wrap().gap_2()
                    .child(button("all-mice","Desktop",self.calibration_mouse==0,p).on_click(cx.listener(|view,_,_,cx|{view.calibration_mouse=0;cx.notify();})))
                    .children(self.engine.input_health().mice.into_iter().map(|mouse|{
                        let n=mouse.number;
                        button(("cal-mouse",n as usize),format!("Mouse {n}"),self.calibration_mouse==n,p).on_click(cx.listener(move|view,_,_,cx|{view.calibration_mouse=n;cx.notify();}))
                    }))
                    .child(button("surface-stage","Include problem surface",self.problem_surface,p).on_click(cx.listener(|view,_,_,cx|{view.problem_surface = !view.problem_surface;cx.notify();})))))
                .child(label(if self.calibration_mouse==0 {"Desktop calibration uses all pointer movement." .to_owned()}else{format!("Use only Mouse {} during this session.",self.calibration_mouse)},p.dim))
                .children(stages.into_iter().take(if self.problem_surface{5}else{4}).map(|(item, name, duration)| {
                    div().flex().justify_between().items_center().border_b_1().border_color(rgb(p.border)).pb_2()
                        .child(div().flex().items_center().gap_2().child(indicator(if stage == Some(item) { p.primary } else { p.border }))
                            .child(title(name, 13., p)))
                        .child(label(duration, p.dim))
                }))
                .when_some(stage, |node, stage| node.child(title(stage.instruction(), 15., p)))
                .when(remaining != 0, |node| node.child(label(format!("{remaining} seconds remaining"), p.primary)))
                .when_some(recommendation, |node, result| node
                    .child(label(format!("Flick P98 {:.2} px/ms  ·  Median step {:.1} px  ·  Direction stability {:.0}%",result.flick_speed,result.config.calibrated_step,100.*result.config.calibrated_efficiency),p.text))
                    .when(result.surface_samples>0,|node|node.child(label(format!("{} surface samples  ·  {:.1}% high residuals",result.surface_samples,100.*result.config.surface_noise),p.dim)))
                    .child(label(format!("{} quality  ·  {} samples  ·  {} probable outliers", result.quality, result.samples, result.probable_outliers), p.text))
                    .child(label(format!("Median event interval {:.2} ms  ·  Recommended speed floor {:.2} px/ms", result.median_interval_ms, result.config.calibrated_speed), p.dim)))
                .when(stage == Some(Stage::Complete) && recommendation.is_none(), |node| node.child(label("Insufficient movement in at least one stage. Retry and keep moving through each stage.", p.warning))))
            .child(div().flex().gap_2().flex_wrap()
                .child(button("begin-calibration", if stage.is_some() { "Retry" } else { "Start calibration" }, stage.is_none(), p)
                    .on_click(cx.listener(|view, _, _, cx| view.start_calibration(cx))))
                .when(stage.is_some(), |node| node.child(button("cancel-calibration", "Cancel", false, p)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.calibration_generation = view.calibration_generation.wrapping_add(1);
                        view.engine.calibration_cancel();
                        cx.notify();
                    }))))
                .when_some(recommendation, |node, result| node.child(button("apply-calibration", "Apply to Custom", true, p)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.settings.custom = result.config;
                        view.pick_profile(Profile::Custom, cx);
                        view.engine.calibration_cancel();
                        view.feedback = Some("Calibration applied. Save it under Profiles to keep a named copy.".into());
                        cx.notify();
                    }))))
                .child(button("reset-calibration", "Reset measurements", false, p)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.calibration_generation = view.calibration_generation.wrapping_add(1);
                        view.engine.calibration_cancel();
                        view.settings.reset_calibration();
                        view.feedback = Some("Calibration cleared. Saved profiles are unchanged.".into());
                        view.save(cx);
                    }))))
            .into_any_element()
    }
}

struct Param {
    name: &'static str,
    help: &'static str,
    value: fn(Config) -> String,
    adjust: fn(&mut Config, i32),
}

type FeatureField = fn(&mut Features) -> &mut bool;

const FEATURES: [(&str, &str, FeatureField); 14] = [
    (
        "Intelligent Anomaly Detection",
        "Evaluate mouse input for anomalous motion.",
        |flags| &mut flags.intelligent,
    ),
    (
        "Teleport Protection",
        "Catch extreme departures from recent motion, including during warm-up.",
        |flags| &mut flags.teleport,
    ),
    (
        "Micro-Jump Protection",
        "Catch small sideways errors during steady, slow motion.",
        |flags| &mut flags.micro_jump,
    ),
    (
        "Vertical Spike Detection",
        "Use unexpected vertical motion as evidence.",
        |flags| &mut flags.vertical,
    ),
    (
        "Horizontal Spike Detection",
        "Use unexpected horizontal motion as evidence.",
        |flags| &mut flags.horizontal,
    ),
    (
        "Direction Anomaly Detection",
        "Use departures from a stable direction as supporting evidence.",
        |flags| &mut flags.direction,
    ),
    (
        "Velocity Spike Detection",
        "Compare abrupt speed increases with recent accepted motion.",
        |flags| &mut flags.velocity,
    ),
    (
        "Cross-Monitor Jump Protection",
        "Use boundary distance and motion evidence when a jump skips across displays.",
        |flags| &mut flags.monitor,
    ),
    (
        "Corner Teleport Detection",
        "Use corner proximity as supporting evidence for abrupt jumps.",
        |flags| &mut flags.corner,
    ),
    (
        "Burst Anomaly Detection",
        "Track closely spaced anomalies and report periods of instability.",
        |flags| &mut flags.burst,
    ),
    (
        "Adaptive Surface Detection",
        "Estimate observed tracking stability and raise the evidence required for micro-jumps when tracking becomes irregular.",
        |flags| &mut flags.surface,
    ),
    (
        "Jitter Reduction",
        "Suppress repeated, rapid, near-stationary oscillations.",
        |flags| &mut flags.jitter,
    ),
    (
        "Drift Monitoring",
        "Report sustained tiny movement after unstable tracking.",
        |flags| &mut flags.drift,
    ),
    (
        "Intentional Flick Protection",
        "Preserve rapid, coherent motion, including movements within calibration.",
        |flags| &mut flags.flick,
    ),
];

const PARAMS: [Param; 11] = [
    Param {
        name: "Minimum displacement",
        help: "Starting displacement threshold for the large-jump path.",
        value: |c| format!("{:.0} px", c.displacement),
        adjust: |c, d| c.displacement = (c.displacement + f64::from(d) * 10.).clamp(20., 1000.),
    },
    Param {
        name: "Minimum micro-jump",
        help: "Smallest perpendicular error eligible for micro-jump protection.",
        value: |c| format!("{:.0} px", c.micro_min),
        adjust: |c, d| c.micro_min = (c.micro_min + f64::from(d)).clamp(3., 12.),
    },
    Param {
        name: "Maximum micro-jump",
        help: "Largest perpendicular error eligible for micro-jump protection.",
        value: |c| format!("{:.0} px", c.micro_max),
        adjust: |c, d| c.micro_max = (c.micro_max + f64::from(d)).clamp(15., 60.),
    },
    Param {
        name: "Velocity multiplier",
        help: "How far above typical speed a candidate must travel.",
        value: |c| format!("{:.2}×", c.velocity_multiplier),
        adjust: |c, d| {
            c.velocity_multiplier = (c.velocity_multiplier + f64::from(d) * 0.25).clamp(1.5, 8.)
        },
    },
    Param {
        name: "Statistical deviation",
        help: "Robust deviations added to the median moving threshold.",
        value: |c| format!("{:.1}", c.deviation),
        adjust: |c, d| c.deviation = (c.deviation + f64::from(d)).clamp(2., 24.),
    },
    Param {
        name: "Prediction sensitivity",
        help: "Weight of departures from recent predicted motion.",
        value: |c| format!("{:.2}×", c.prediction_sensitivity),
        adjust: |c, d| {
            c.prediction_sensitivity =
                (c.prediction_sensitivity + f64::from(d) * 0.25).clamp(0.25, 3.)
        },
    },
    Param {
        name: "Direction sensitivity",
        help: "Contribution from abrupt changes in direction.",
        value: |c| format!("{:.0}%", c.direction_sensitivity * 100.),
        adjust: |c, d| {
            c.direction_sensitivity = (c.direction_sensitivity + f64::from(d) * 0.1).clamp(0., 1.)
        },
    },
    Param {
        name: "History length",
        help: "Maximum accepted samples considered in the recent window.",
        value: |c| c.history.to_string(),
        adjust: |c, d| c.history = (c.history as i32 + d * 8).clamp(8, 256) as usize,
    },
    Param {
        name: "Inactivity timeout",
        help: "Reset motion history after a pause.",
        value: |c| format!("{} ms", c.inactivity_ms),
        adjust: |c, d| c.inactivity_ms = (c.inactivity_ms as i32 + d * 10).clamp(40, 1000) as u64,
    },
    Param {
        name: "Consecutive rejections",
        help: "Hard limit for consecutive suppressions. Default 2, range 1 to 4.",
        value: |c| c.rejection_limit.to_string(),
        adjust: |c, d| c.rejection_limit = (i32::from(c.rejection_limit) + d).clamp(1, 4) as u8,
    },
    Param {
        name: "Rejection timeout",
        help: "Force recovery after this time. Default 12 ms, range 2 to 24 ms.",
        value: |c| format!("{} ms", c.rejection_ms),
        adjust: |c, d| c.rejection_ms = (c.rejection_ms as i32 + d).clamp(2, 24) as u64,
    },
];

#[cfg(test)]
mod protection_controls_tests {
    use super::{Config, FEATURES, PARAMS};
    #[test]
    fn every_protection_switch_controls_its_own_field() {
        let defaults = Config::default().features;
        for (index, (name, _, switch)) in FEATURES.iter().enumerate() {
            let mut flags = defaults;
            let field = switch(&mut flags);
            *field = !*field;
            let values = |f: glide_engine::Features| {
                [
                    f.intelligent,
                    f.teleport,
                    f.micro_jump,
                    f.vertical,
                    f.horizontal,
                    f.direction,
                    f.velocity,
                    f.monitor,
                    f.corner,
                    f.burst,
                    f.surface,
                    f.jitter,
                    f.drift,
                    f.flick,
                ]
            };
            for (i, (a, b)) in values(defaults).into_iter().zip(values(flags)).enumerate() {
                assert_eq!(a != b, i == index, "{name}");
            }
        }
    }
    #[test]
    fn advanced_controls_clamp_and_produce_valid_runtime_snapshots() {
        for p in &PARAMS {
            let mut c = Config::default();
            for _ in 0..150 {
                (p.adjust)(&mut c, -1);
                assert!(c.is_valid(), "{}", p.name);
            }
            let min = (p.value)(c);
            for _ in 0..150 {
                (p.adjust)(&mut c, 1);
                assert!(c.is_valid(), "{}", p.name);
            }
            let max = (p.value)(c);
            assert_ne!(min, max, "{}", p.name);
            (p.adjust)(&mut c, 1);
            assert_eq!((p.value)(c), max);
        }
    }
}
