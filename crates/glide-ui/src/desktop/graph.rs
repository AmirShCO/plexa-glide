use super::components::{Palette, card, label};
use glide_charts::{Bucket, Metric};
use gpui::{prelude::*, *};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Plot {
    pub metric: Metric,
    pub right_us: u64,
    pub seconds: u64,
    pub threshold: f64,
    pub overview: bool,
}

pub fn graph(
    plot: Plot,
    points: Arc<[Bucket]>,
    p: Palette,
    on_mouse: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let (low, high) = scale(plot, &points);
    let latest = points
        .last()
        .filter(|last| last.value(plot.metric).last.is_finite())
        .map(|last| format!("{:.2} {}", last.value(plot.metric).last, plot.metric.unit()))
        .unwrap_or_else(|| "—".into());
    let peak = points
        .iter()
        .map(|bucket| bucket.value(plot.metric).peak().1)
        .filter(|value| value.is_finite())
        .reduce(|peak, value| {
            if value.abs() > peak.abs() {
                value
            } else {
                peak
            }
        })
        .map(|peak| format!("{peak:.2} {}", plot.metric.unit()))
        .unwrap_or_else(|| "—".into());
    card(p)
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(label(
                    format!("{}  {}", plot.metric.label(), plot.metric.unit()),
                    p.text,
                ))
                .child(label(format!("Latest {latest}    Peak {peak}"), p.dim)),
        )
        .child(
            div()
                .w_full()
                .h(px(250.))
                .flex()
                .child(
                    div()
                        .w(px(54.))
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(label(format_scale(high), p.dim))
                        .child(label(format_scale((high + low) / 2.), p.dim))
                        .child(label(format_scale(low), p.dim)),
                )
                .child(
                    div()
                        .id("live-plot")
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .on_mouse_move(move |_, _, cx| on_mouse(cx))
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, window, cx| {
                                    let geometry = Geometry {
                                        plot,
                                        bounds,
                                        low,
                                        high,
                                    };
                                    paint(geometry, &points, window, p);
                                    hover(geometry, &points, window, cx, p);
                                },
                            )
                            .size_full(),
                        ),
                ),
        )
        .child(
            div()
                .pl(px(54.))
                .flex()
                .justify_between()
                .child(label(format!("−{} s", plot.seconds), p.dim))
                .child(label(format!("−{} s", plot.seconds / 2), p.dim))
                .child(label("Now", p.dim)),
        )
        .child(
            div()
                .pl(px(54.))
                .flex()
                .flex_wrap()
                .gap_4()
                .child(label("━  Observed", p.primary))
                .when(plot.metric == Metric::Speed, |row| {
                    row.child(label("━  Predicted", p.teal))
                })
                .when(
                    plot.metric == Metric::Speed || plot.metric == Metric::Score,
                    |row| row.child(label("━  Threshold", p.warning)),
                )
                .when(plot.overview, |row| {
                    row.child(label("┄  Score (0–1)", p.teal))
                })
                .child(label("●  Suppressed", p.danger)),
        )
}

fn format_scale(value: f32) -> String {
    if value.abs() >= 10. {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

fn scale(plot: Plot, points: &[Bucket]) -> (f32, f32) {
    if plot.metric == Metric::Score {
        return (0., 1.);
    }
    if plot.metric == Metric::Stability {
        return (0., 100.);
    }
    let low = points.iter().fold(0.0_f32, |low, bucket| {
        low.min(bucket.value(plot.metric).min)
    });
    let high = points.iter().fold(1.0_f32, |high, bucket| {
        let other = if plot.metric == Metric::Speed {
            bucket.speed_limit.max(bucket.predicted_speed)
        } else {
            0.
        };
        high.max(bucket.value(plot.metric).max).max(other)
    });
    (low * 1.06, high * 1.10)
}

#[derive(Clone, Copy)]
struct Geometry {
    plot: Plot,
    bounds: Bounds<Pixels>,
    low: f32,
    high: f32,
}

impl Geometry {
    fn span(self) -> u64 {
        self.plot.seconds * 1_000_000
    }

    fn x(self, timestamp: u64) -> Pixels {
        let age = self.plot.right_us.saturating_sub(timestamp) as f32;
        self.bounds.right() - self.bounds.size.width * (age / self.span() as f32).clamp(0., 1.)
    }

    fn y(self, value: f32) -> Pixels {
        self.score_y((value - self.low) / (self.high - self.low))
    }

    fn score_y(self, value: f32) -> Pixels {
        self.bounds.bottom() - self.bounds.size.height * value.clamp(0., 1.)
    }
}

fn grid(bounds: Bounds<Pixels>, window: &mut Window, p: Palette) {
    let mut path = PathBuilder::stroke(px(1.));
    for i in 0..=4 {
        let y = bounds.top() + bounds.size.height * (i as f32 / 4.);
        path.move_to(point(bounds.left(), y));
        path.line_to(point(bounds.right(), y));
    }
    for i in 0..=10 {
        let x = bounds.left() + bounds.size.width * (i as f32 / 10.);
        path.move_to(point(x, bounds.top()));
        path.line_to(point(x, bounds.bottom()));
    }
    stroke(path, p.border, window);
}

fn stroke(path: PathBuilder, color: u32, window: &mut Window) {
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}

fn paint(g: Geometry, points: &[Bucket], window: &mut Window, p: Palette) {
    let plot = g.plot;
    let bounds = g.bounds;
    grid(bounds, window, p);
    let mut observed = PathBuilder::stroke(px(1.75));
    let mut envelope = PathBuilder::stroke(px(0.8));
    let mut predicted = PathBuilder::stroke(px(1.));
    let mut limit = PathBuilder::stroke(px(1.));
    let mut score = PathBuilder::stroke(px(1.));
    let mut prior = None;
    let mut peak = None;
    for (index, bucket) in points.iter().enumerate() {
        let last_at = bucket.last_at_us();
        let x = g.x(last_at);
        let values = bucket.value(plot.metric);
        if !values.last.is_finite() {
            prior = None;
            continue;
        }
        let connect = prior.is_some_and(|last| bucket.follows(last));
        if !connect
            && points.get(index + 1).is_none_or(|next| {
                !next.follows(bucket) || !next.value(plot.metric).last.is_finite()
            })
        {
            dot(point(x, g.y(values.last)), p.primary, window);
        }
        let push = |path: &mut PathBuilder, target| {
            if connect {
                path.line_to(target);
            } else {
                path.move_to(target);
            }
        };
        push(&mut observed, point(x, g.y(values.last)));
        if values.max != values.min {
            envelope.move_to(point(x, g.y(values.min)));
            envelope.line_to(point(x, g.y(values.max)));
        }
        let (peak_at, peak_value) = values.peak();
        if peak.is_none_or(|(value, _): (f32, _)| peak_value.abs() > value.abs()) {
            peak = Some((peak_value, point(g.x(peak_at), g.y(peak_value))));
        }
        if plot.metric == Metric::Speed {
            push(&mut predicted, point(x, g.y(bucket.predicted_speed)));
            push(&mut limit, point(x, g.y(bucket.speed_limit)));
        }
        if plot.overview {
            let (at, value) = bucket.value(Metric::Score).peak();
            push(&mut score, point(g.x(at), g.score_y(value)));
        }
        prior = Some(bucket);
    }
    if plot.metric == Metric::Score || plot.overview {
        let y = g.score_y(plot.threshold as f32);
        limit.move_to(point(bounds.left(), y));
        limit.line_to(point(bounds.right(), y));
    }
    stroke(envelope, p.primary, window);
    stroke(predicted, p.teal, window);
    stroke(limit, p.warning, window);
    stroke(score, p.teal, window);
    stroke(observed, p.primary, window);
    if let Some((_, point)) = peak {
        dot(point, p.primary, window);
    }
    for (at, value) in points
        .iter()
        .filter_map(|bucket| bucket.rejected_marker(plot.metric))
    {
        dot(point(g.x(at), g.y(value)), p.danger, window);
    }
}

fn dot(center: Point<Pixels>, color: u32, window: &mut Window) {
    window.paint_quad(fill(
        Bounds::new(
            point(center.x - px(2.), center.y - px(2.)),
            size(px(4.), px(4.)),
        ),
        rgb(color),
    ));
}

fn hover(g: Geometry, points: &[Bucket], window: &mut Window, cx: &mut App, p: Palette) {
    let bounds = g.bounds;
    let mouse = window.mouse_position();
    if !bounds.contains(&mouse) || bounds.size.width <= px(0.) {
        return;
    }
    let age = ((bounds.right() - mouse.x) / bounds.size.width) * g.span() as f32;
    let target = g.plot.right_us.saturating_sub(age.max(0.) as u64);
    let nearest = points
        .iter()
        .filter(|bucket| bucket.value(g.plot.metric).last.is_finite())
        .min_by_key(|bucket| bucket.last_at_us().abs_diff(target));
    let Some(bucket) = nearest
        .filter(|bucket| bucket.last_at_us().abs_diff(target) <= (g.span() / 240).max(200_000))
    else {
        return;
    };
    let x = g.x(bucket.last_at_us());
    let mut crosshair = PathBuilder::stroke(px(1.));
    crosshair.move_to(point(x, bounds.top()));
    crosshair.line_to(point(x, bounds.bottom()));
    stroke(crosshair, p.dim, window);
    let range = bucket.value(g.plot.metric);
    let text = format!(
        "{:.2} {}   ·   {:.2}s ago   ·   Peak {:.2}",
        range.last,
        g.plot.metric.unit(),
        g.plot.right_us.saturating_sub(bucket.last_at_us()) as f64 / 1_000_000.0,
        range.peak().1
    );
    let origin = point(
        (mouse.x + px(10.))
            .min(bounds.right() - px(239.))
            .max(bounds.left()),
        bounds.top() + px(8.),
    );
    window.paint_quad(fill(
        Bounds::new(origin, size(px(238.), px(23.))),
        rgb(p.sidebar),
    ));
    let length = text.len();
    let line = window.text_system().shape_line(
        text.into(),
        px(11.),
        &[TextRun {
            len: length,
            font: font("Segoe UI Variable"),
            color: rgb(p.text).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    );
    let _ = line.paint(
        point(origin.x + px(6.), origin.y + px(1.)),
        px(20.),
        window,
        cx,
    );
}

pub fn spark(metric: Metric, points: Arc<[Bucket]>, p: Palette) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let mut path = PathBuilder::stroke(px(1.));
            let plot = Plot {
                metric,
                right_us: 0,
                seconds: 10,
                threshold: 0.,
                overview: false,
            };
            let points = &points[points.len().saturating_sub(48)..];
            let (Some(first), Some(last)) = (points.first(), points.last()) else {
                return;
            };
            let (low, high) = scale(plot, points);
            let start = first.last_at_us();
            let span = (last.last_at_us() - start).max(1) as f32;
            let mut prior = None;
            for bucket in points {
                let value = bucket.value(metric).last;
                if !value.is_finite() {
                    prior = None;
                    continue;
                }
                let y = ((value - low) / (high - low)).clamp(0., 1.);
                let position = point(
                    bounds.left()
                        + bounds.size.width * ((bucket.last_at_us() - start) as f32 / span),
                    bounds.bottom() - bounds.size.height * y,
                );
                if prior.is_some_and(|last| bucket.follows(last)) {
                    path.line_to(position);
                } else {
                    path.move_to(position);
                }
                prior = Some(bucket);
            }
            stroke(path, p.primary, window);
        },
    )
    .w(px(66.))
    .h(px(22.))
}
