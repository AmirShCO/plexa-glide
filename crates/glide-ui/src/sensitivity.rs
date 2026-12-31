pub(crate) const MIN_SCORE: f64 = 0.65;
pub(crate) const MAX_SCORE: f64 = 0.98;

pub(crate) fn score_at(x: f32, left: f32, width: f32) -> Option<f64> {
    if !x.is_finite() || !left.is_finite() || !width.is_finite() || width <= 0.0 {
        return None;
    }
    let fraction = ((f64::from(x) - f64::from(left)) / f64::from(width)).clamp(0.0, 1.0);
    Some(quantize(MIN_SCORE + (MAX_SCORE - MIN_SCORE) * fraction))
}

pub(crate) fn keyboard_score(key: &str, score: f64) -> Option<f64> {
    match key {
        "left" | "down" => Some(quantize(score - 0.01)),
        "right" | "up" => Some(quantize(score + 0.01)),
        "home" => Some(MIN_SCORE),
        "end" => Some(MAX_SCORE),
        _ => None,
    }
}

fn quantize(score: f64) -> f64 {
    ((score * 100.0).round() / 100.0).clamp(MIN_SCORE, MAX_SCORE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_score_accounts_for_track_offset_and_clamps_drag() {
        assert_eq!(score_at(25.0, 100.0, 330.0), Some(0.65));
        assert_eq!(score_at(250.0, 100.0, 330.0), Some(0.80));
        assert_eq!(score_at(500.0, 100.0, 330.0), Some(0.98));
        assert_eq!(score_at(130.0, 100.0, 0.0), None);
        assert_eq!(score_at(f32::NAN, 100.0, 330.0), None);
    }

    #[test]
    fn keyboard_steps_stay_inside_the_validated_score_range() {
        assert_eq!(keyboard_score("right", 0.80), Some(0.81));
        assert_eq!(keyboard_score("left", 0.65), Some(0.65));
        assert_eq!(keyboard_score("right", 0.98), Some(0.98));
        assert_eq!(keyboard_score("end", 0.80), Some(0.98));
        assert_eq!(keyboard_score("home", 0.80), Some(0.65));
        assert_eq!(keyboard_score("tab", 0.80), None);
    }
}
