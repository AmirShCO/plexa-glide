use super::{AnomalyKind, Features};
use glide_core::{History, Motion, Vector, ramp, robust_stats};

/// Compare the candidate with a short constant-acceleration extrapolation.
/// A broad speed distribution during a sweep can hide a single bad axis.
pub(crate) fn sweep_error(
    history: &History,
    sample: Motion,
    features: Features,
    aligned: bool,
) -> Option<AxisEvidence> {
    if !features.velocity
        || !(2.0..=12.0).contains(&sample.dt_ms)
        || sample.distance < 120.0
        || sample.prediction_error < sample.distance * 0.55
    {
        return None;
    }
    let mut recent = history.recent(sample.timestamp_us, 10, 100_000);
    let mut last = recent.next()?;
    let mut prior = recent.next()?;
    let residual = |current: &Motion, last: &Motion, prior: &Motion| {
        let ratio = (current.dt_ms + last.dt_ms) / (last.dt_ms + prior.dt_ms);
        let axis = |v: f64, a: f64, b: f64| (v - a - (a - b) * ratio).abs();
        Vector {
            x: axis(current.velocity.x, last.velocity.x, prior.velocity.x),
            y: axis(current.velocity.y, last.velocity.y, prior.velocity.y),
        }
    };
    let error = residual(&sample, last, prior);
    let vertical = error.y > error.x;
    // The smoothed heading can lag behind a curve. Override alignment only
    // when a slowing component surges while the other keeps moving smoothly.
    if aligned {
        let (a, b, c, cross, previous_cross) = if vertical {
            (
                prior.velocity.y,
                last.velocity.y,
                sample.velocity.y,
                sample.velocity.x,
                last.velocity.x,
            )
        } else {
            (
                prior.velocity.x,
                last.velocity.x,
                sample.velocity.x,
                sample.velocity.y,
                last.velocity.y,
            )
        };
        if a * b <= 0.0
            || b * c <= 0.0
            || b.abs() >= a.abs() * 0.9
            || c.abs() < b.abs() * 2.5
            || cross * previous_cross <= 0.0
            || cross.abs() < c.abs() * 0.2
            || cross.abs() > previous_cross.abs() * 1.5
        {
            return None;
        }
    }
    let (peak, other, kind, enabled) = if vertical {
        (
            error.y,
            error.x,
            AnomalyKind::VerticalSpike,
            features.vertical,
        )
    } else {
        (
            error.x,
            error.y,
            AnomalyKind::HorizontalSpike,
            features.horizontal,
        )
    };
    if !enabled
        || peak * sample.dt_ms < 90.0
        || peak < other * 4.0
        || sample.speed < last.speed * 1.5
    {
        return None;
    }
    let comparable = |m: &Motion| (0.7..=1.4).contains(&(m.dt_ms / sample.dt_ms));
    if !comparable(last) || !comparable(prior) {
        return None;
    }
    let mut errors = [0.0; 8];
    let mut changing = 0;
    let mut cross_travel = 0.0;
    let mut count = 0;
    for older in recent {
        if !comparable(older) {
            break;
        }
        let e = residual(last, prior, older);
        cross_travel += if vertical {
            last.delta.x.abs()
        } else {
            last.delta.y.abs()
        };
        if (last.velocity.x - prior.velocity.x).hypot(last.velocity.y - prior.velocity.y) > 0.5 {
            changing += 1;
        }
        errors[count] = if vertical { e.y } else { e.x };
        count += 1;
        last = prior;
        prior = older;
    }
    // Preserve single-axis reversals. Require sustained movement on the
    // unaffected axis, even when it turns at the current report.
    if count < 6 || changing < 3 || cross_travel < count as f64 * 2.0 {
        return None;
    }
    let (median, sigma) = robust_stats(&mut errors[..count]);
    let deviation = (peak - median) / sigma.max(0.75);
    (deviation >= if aligned { 14.0 } else { 7.0 } && peak > median * 4.0).then(|| AxisEvidence {
        score: 0.84 + 0.13 * ramp(deviation, 7.0, 18.0),
        kind,
        directional: false,
        raw: false,
    })
}

pub(crate) struct AxisEvidence {
    pub score: f64,
    pub kind: AnomalyKind,
    pub directional: bool,
    pub raw: bool,
}

pub(crate) fn axis_jump(
    history: &History,
    sample: Motion,
    min: f64,
    max: f64,
    features: Features,
    heading: Option<glide_core::Point>,
) -> Option<AxisEvidence> {
    if (!features.micro_jump && !features.direction) || sample.distance < min {
        return None;
    }
    const LIMIT: usize = 24;
    // Count actual pixel steps. Keep time spent on repeated coordinates in
    // the reference speed without letting duplicates crowd out motion.
    let mut x = [0.0; LIMIT];
    let mut y = [0.0; LIMIT];
    let (mut sum, mut travel, mut time, mut count) = (Vector::default(), 0.0, 0.0, 0);
    for motion in history.recent(sample.timestamp_us, 192, 145_000) {
        let age = sample.timestamp_us.saturating_sub(motion.timestamp_us);
        if motion.dt_ms > 24.0 || (age > 24_000 && count >= 8) {
            break;
        }
        time += motion.dt_ms;
        if motion.distance == 0.0 {
            continue;
        }
        if count == 0 && age > 24_000 {
            return None;
        }
        x[count] = motion.velocity.x;
        y[count] = motion.velocity.y;
        sum.x += motion.delta.x;
        sum.y += motion.delta.y;
        travel += motion.distance;
        count += 1;
        if count == LIMIT {
            break;
        }
    }
    let net = sum.length();
    if count < 4 || net < 5.0 || net < travel * 0.92 {
        return None;
    }
    let reference = Vector {
        x: sum.x / time,
        y: sum.y / time,
    };
    let parallel = (sample.delta.x * sum.x + sample.delta.y * sum.y) / net;
    let perpendicular = (sample.delta.x * sum.y - sample.delta.y * sum.x).abs() / net;
    let expected = net / time * sample.dt_ms;
    // At 8 kHz a single pixel per report already means 8 px/ms. Require
    // stronger relative evidence when velocity alone suggests a flick.
    let raw = heading
        .is_some_and(|h| (sum.x * f64::from(h.x) + sum.y * f64::from(h.y)) >= net * 0.985)
        && perpendicular >= (expected * 8.).max(20.)
        && parallel.abs() <= expected * 1.5 + 1.
        && net >= travel * 0.985;
    if count < 5 && !raw {
        return None;
    }
    let abrupt = perpendicular >= (expected * 6.0).max(12.0)
        && parallel.abs() <= expected * 2.0 + 1.0
        && net >= travel * 0.97
        && (count >= 8 || raw);
    let directional = perpendicular > max;
    if directional {
        if !features.direction || !abrupt || (sample.distance > 160.0 && net / time > 2.0) {
            return None;
        }
    } else if !features.micro_jump
        || perpendicular < min
        || (!abrupt
            && (net / time > 4.0
                || parallel < expected * 0.45
                || parallel > expected * 1.9 + 1.0
                || perpendicular < expected * 0.9))
    {
        return None;
    }
    // A long straight window can outlive the start of a turn. Check the
    // last two moving reports before treating the bend as a sideways fault.
    if features.flick && !abrupt {
        let lateral = |vx: f64, vy: f64| (vx * sum.y - vy * sum.x) / net;
        let current = lateral(sample.velocity.x, sample.velocity.y);
        let last = lateral(x[0], y[0]);
        let prior = lateral(x[1], y[1]);
        let earlier = lateral(x[2], y[2]);
        if last * current > 0.0
            && (prior - earlier) * current > 0.0
            && (last - prior) * current > 0.0
            && last.abs() >= current.abs() * 0.25
            && sample
                .velocity
                .cosine(Vector { x: x[0], y: y[0] })
                .is_some_and(|c| c >= 0.75)
        {
            return None;
        }
    }
    for index in 0..count {
        x[index] -= reference.x;
        y[index] -= reference.y;
    }
    let (cx, sx) = robust_stats(&mut x[..count]);
    let (cy, sy) = robust_stats(&mut y[..count]);
    let z = |velocity, estimate, center, sigma: f64| {
        let residual: f64 = velocity - estimate - center;
        (residual * sample.dt_ms).abs() / (sigma * sample.dt_ms).max(0.75)
    };
    let zx = z(sample.velocity.x, reference.x, cx, sx);
    let zy = z(sample.velocity.y, reference.y, cy, sy);
    let (axis_z, kind, enabled) = if zy >= zx {
        (zy, AnomalyKind::VerticalSpike, features.vertical)
    } else {
        (zx, AnomalyKind::HorizontalSpike, features.horizontal)
    };
    (enabled && axis_z >= 5.5).then(|| AxisEvidence {
        score: 0.79 + 0.20 * ramp(axis_z, 5.5, 17.0),
        kind,
        directional,
        raw,
    })
}
