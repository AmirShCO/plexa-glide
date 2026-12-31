#![forbid(unsafe_code)]

mod history;
pub use history::EventHistory;

use glide_engine::{Decision, Detection};
use std::collections::VecDeque;

pub const BUCKET_US: u64 = 100_000;
pub const BUCKET_COUNT: usize = 3_001;
const CHART_IDLE_GAP_US: u64 = 200_000;

#[derive(Default)]
pub struct ObservedRate {
    window: u64,
    count: u32,
    completed_hz: u32,
}

impl ObservedRate {
    /// Returns the observed rate in the preceding complete 100 ms window.
    pub fn record(&mut self, at_us: u64) -> u32 {
        let window = at_us / BUCKET_US;
        if window != self.window {
            self.completed_hz = if window.checked_sub(self.window) == Some(1) {
                self.count.saturating_mul((1_000_000 / BUCKET_US) as u32)
            } else {
                0
            };
            self.count = 0;
            self.window = window;
        }
        self.count = self.count.saturating_add(1);
        self.completed_hz
    }
}

#[repr(usize)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Metric {
    #[default]
    Speed,
    Horizontal,
    Vertical,
    Acceleration,
    Prediction,
    Score,
    Rate,
    Processing,
    Stability,
}

impl Metric {
    pub const ALL: [Self; 9] = [
        Self::Speed,
        Self::Horizontal,
        Self::Vertical,
        Self::Acceleration,
        Self::Prediction,
        Self::Score,
        Self::Rate,
        Self::Processing,
        Self::Stability,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Speed => "Cursor velocity",
            Self::Horizontal => "Horizontal movement",
            Self::Vertical => "Vertical movement",
            Self::Acceleration => "Acceleration",
            Self::Prediction => "Prediction error",
            Self::Score => "Anomaly score",
            Self::Rate => "Input event rate",
            Self::Processing => "Processing time",
            Self::Stability => "Surface stability",
        }
    }

    pub const fn unit(self) -> &'static str {
        match self {
            Self::Speed => "px/ms",
            Self::Horizontal | Self::Vertical | Self::Prediction => "px",
            Self::Acceleration => "px/ms²",
            Self::Score => "",
            Self::Rate => "Hz",
            Self::Processing => "µs",
            Self::Stability => "/ 100",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub last: f32,
    peak_value: f32,
    peak_at_us: u64,
}

impl Range {
    pub fn peak(&self) -> (u64, f32) {
        (self.peak_at_us, self.peak_value)
    }

    fn one(value: f32, at_us: u64) -> Self {
        Self {
            min: value,
            max: value,
            last: value,
            peak_value: value,
            peak_at_us: at_us,
        }
    }

    fn merge(&mut self, other: Self) {
        if !other.last.is_finite() {
            return;
        }
        if !self.last.is_finite() {
            *self = other;
            return;
        }
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
        self.last = other.last;
        if other.peak_value.abs() > self.peak_value.abs() {
            self.peak_at_us = other.peak_at_us;
            self.peak_value = other.peak_value;
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Telemetry {
    pub at_us: u64,
    pub detection: Detection,
    pub processing_us: f32,
    pub input_rate_hz: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Bucket {
    pub at_us: u64,
    pub samples: u32,
    pub rejected: u32,
    pub speed_limit: f32,
    pub predicted_speed: f32,
    first_at_us: u64,
    last_at_us: u64,
    values: [Range; Metric::ALL.len()],
    rejected_sample: Option<RejectedSample>,
}

#[derive(Clone, Copy, Debug)]
struct RejectedSample {
    at_us: u64,
    values: [f32; Metric::ALL.len()],
}

impl Bucket {
    pub fn last_at_us(&self) -> u64 {
        self.last_at_us
    }

    pub fn follows(&self, prior: &Self) -> bool {
        self.first_at_us.saturating_sub(prior.last_at_us) <= CHART_IDLE_GAP_US
    }

    pub fn rejected_marker(&self, metric: Metric) -> Option<(u64, f32)> {
        self.rejected_sample
            .map(|sample| (sample.at_us, sample.values[metric as usize]))
            .filter(|(_, value)| value.is_finite())
    }

    pub fn value(&self, metric: Metric) -> Range {
        self.values[metric as usize]
    }

    fn from_event(event: Telemetry, at_us: u64) -> Self {
        let motion = event.detection.motion;
        let values = [
            motion.speed as f32,
            motion.delta.x as f32,
            motion.delta.y as f32,
            motion.acceleration as f32,
            motion.prediction_error as f32,
            event.detection.score as f32,
            event.input_rate_hz as f32,
            event.processing_us,
            event.detection.stability_score.map_or(f32::NAN, f32::from),
        ];
        let rejected = event.detection.decision == Decision::Reject;
        Self {
            at_us,
            samples: 1,
            rejected: u32::from(rejected),
            speed_limit: event.detection.speed_threshold as f32,
            predicted_speed: motion.predicted_speed as f32,
            first_at_us: event.at_us,
            last_at_us: event.at_us,
            values: values.map(|value| Range::one(value, event.at_us)),
            rejected_sample: rejected.then_some(RejectedSample {
                at_us: event.at_us,
                values,
            }),
        }
    }

    fn merge(&mut self, other: Self) {
        for (value, incoming) in self.values.iter_mut().zip(other.values) {
            value.merge(incoming);
        }
        self.samples += other.samples;
        self.rejected += other.rejected;
        self.last_at_us = other.last_at_us;
        if other.rejected_sample.is_some() {
            self.rejected_sample = other.rejected_sample;
        }
        self.speed_limit = other.speed_limit;
        self.predicted_speed = other.predicted_speed;
    }
}

pub struct Timeline {
    buckets: VecDeque<Bucket>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            buckets: VecDeque::with_capacity(BUCKET_COUNT),
        }
    }
}

impl Timeline {
    pub fn record(&mut self, event: Telemetry) {
        let at = event.at_us / BUCKET_US * BUCKET_US;
        let bucket = Bucket::from_event(event, at);
        if let Some(last) = self.buckets.back_mut()
            && last.at_us == at
        {
            last.merge(bucket);
            return;
        }
        if self.buckets.len() == BUCKET_COUNT {
            self.buckets.pop_front();
        }
        self.buckets.push_back(bucket);
    }

    pub fn visible(&self, end: u64, seconds: u64, columns: usize) -> Vec<Bucket> {
        let start = end.saturating_sub(seconds * 1_000_000);
        let span = (seconds * 1_000_000 / columns.max(1) as u64).max(BUCKET_US);
        let mut points: Vec<Bucket> = Vec::with_capacity(columns.min(BUCKET_COUNT) + 1);
        for &bucket in self
            .buckets
            .iter()
            .filter(|bucket| bucket.at_us >= start && bucket.at_us <= end)
        {
            if let Some(last) = points.last_mut()
                && (last.at_us - start) / span == (bucket.at_us - start) / span
                && bucket.follows(last)
            {
                last.merge(bucket);
            } else {
                points.push(bucket);
            }
        }
        points
    }
}
