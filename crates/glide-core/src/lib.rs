#![forbid(unsafe_code)]

pub const CAPACITY: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Vector {
    pub x: f64,
    pub y: f64,
}

impl Vector {
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn cosine(self, other: Self) -> Option<f64> {
        let a = self.length();
        let b = other.length();
        (a >= 0.15 && b >= 0.15)
            .then(|| ((self.x * other.x + self.y * other.y) / (a * b)).clamp(-1.0, 1.0))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    pub timestamp_us: u64,
    pub dt_ms: f64,
    pub delta: Vector,
    pub distance: f64,
    pub velocity: Vector,
    pub speed: f64,
    pub acceleration: f64,
    pub prediction_error: f64,
    pub predicted_speed: f64,
}

impl Motion {
    pub fn between(
        previous: Point,
        point: Point,
        timestamp_us: u64,
        dt_ms: f64,
        velocity: Vector,
        reference: Vector,
    ) -> Self {
        let delta = Vector {
            x: f64::from(point.x) - f64::from(previous.x),
            y: f64::from(point.y) - f64::from(previous.y),
        };
        if dt_ms <= 0.0 || !dt_ms.is_finite() {
            return Self {
                timestamp_us,
                delta,
                distance: delta.length(),
                ..Self::default()
            };
        }
        let current = Vector {
            x: delta.x / dt_ms,
            y: delta.y / dt_ms,
        };
        Self {
            timestamp_us,
            dt_ms,
            delta,
            distance: delta.length(),
            velocity: current,
            speed: current.length(),
            acceleration: (current.x - velocity.x).hypot(current.y - velocity.y) / dt_ms,
            prediction_error: (delta.x - reference.x * dt_ms).hypot(delta.y - reference.y * dt_ms),
            predicted_speed: reference.length(),
        }
    }
}

pub struct History {
    samples: [Motion; CAPACITY],
    next: usize,
    len: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            samples: [Motion::default(); CAPACITY],
            next: 0,
            len: 0,
        }
    }
}

impl History {
    pub fn clear(&mut self) {
        self.next = 0;
        self.len = 0;
    }

    pub fn push(&mut self, sample: Motion) {
        self.samples[self.next] = sample;
        self.next = (self.next + 1) % CAPACITY;
        self.len = (self.len + 1).min(CAPACITY);
    }

    pub fn recent(&self, now: u64, limit: usize, horizon_us: u64) -> impl Iterator<Item = &Motion> {
        (0..self.len.min(limit))
            .map(|offset| &self.samples[(self.next + CAPACITY - 1 - offset) % CAPACITY])
            .take_while(move |sample| now.saturating_sub(sample.timestamp_us) <= horizon_us)
    }
}

pub fn robust_stats(values: &mut [f64]) -> (f64, f64) {
    fn midpoint(values: &mut [f64]) -> f64 {
        let len = values.len();
        let (lower, upper_middle, _) = values.select_nth_unstable_by(len / 2, f64::total_cmp);
        if len % 2 == 1 {
            return *upper_middle;
        }
        let lower_middle = lower.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        lower_middle.midpoint(*upper_middle)
    }

    if values.is_empty() {
        return (0.0, 0.0);
    }
    let center = midpoint(values);
    for value in values.iter_mut() {
        *value = (*value - center).abs();
    }
    (center, 1.4826 * midpoint(values))
}

pub fn ramp(value: f64, low: f64, high: f64) -> f64 {
    ((value - low) / (high - low)).clamp(0.0, 1.0)
}
