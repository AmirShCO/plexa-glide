use super::SurfaceStability;
use glide_core::{Motion, robust_stats};

const STYLE_BUCKET_US: u64 = 50_000;
const STYLE_BUCKETS: usize = 24;

#[derive(Clone, Copy, Default)]
struct StyleBucket {
    index: u64,
    samples: u32,
    distance: f64,
    elapsed_ms: f64,
}

/// Accepted samples are accumulated into 50 ms buckets. Each completed bucket
/// contributes once, independent of the number of high-rate reports it contains.
#[derive(Default)]
pub(crate) struct MovementStyle {
    buckets: [StyleBucket; STYLE_BUCKETS],
    index: u64,
    pub median_speed: f64,
    pub interval_ms: f64,
    pub interval_sigma_ms: f64,
}

impl MovementStyle {
    pub fn record(&mut self, sample: Motion) {
        let index = sample.timestamp_us / STYLE_BUCKET_US;
        if index != self.index {
            let mut speeds = [0.0; STYLE_BUCKETS];
            let mut intervals = [0.0; STYLE_BUCKETS];
            let mut count = 0;
            for bin in &self.buckets {
                if bin.samples != 0 && index > bin.index && index - bin.index < STYLE_BUCKETS as u64
                {
                    speeds[count] = bin.distance / bin.elapsed_ms;
                    intervals[count] = bin.elapsed_ms / f64::from(bin.samples);
                    count += 1;
                }
            }
            self.median_speed = robust_stats(&mut speeds[..count]).0;
            (self.interval_ms, self.interval_sigma_ms) = robust_stats(&mut intervals[..count]);
            self.index = index;
        }
        let bin = &mut self.buckets[(index % STYLE_BUCKETS as u64) as usize];
        if bin.index != index {
            *bin = StyleBucket {
                index,
                ..StyleBucket::default()
            };
        }
        bin.samples += 1;
        bin.distance += sample.distance;
        bin.elapsed_ms += sample.dt_ms;
    }
}

#[derive(Default)]
pub(crate) struct Tracking {
    pub cusum: f64,
    observed: u32,
    last: u64,
    strain: f64,
    pub score: Option<u8>,
    pub state: SurfaceStability,
    recent: [u64; 32],
    cursor: usize,
    count: usize,
}

impl Tracking {
    pub fn observe_change(&mut self, innovation: f64, noise: f64, burst: bool, dt: f64) {
        let change = (innovation / 13.816).clamp(0., 2.) * 0.42
            + noise.clamp(0., 1.) * 0.55
            + if burst { 0.75 } else { 0. };
        self.cusum = (self.cusum + (change - 0.3) * dt.clamp(0.125, 4.)).clamp(0., 16.);
    }
    pub fn record(&mut self, now: u64, suspicious: bool, quality: f64) {
        if suspicious {
            self.recent[self.cursor] = now;
            self.cursor = (self.cursor + 1) % self.recent.len();
            self.count = (self.count + 1).min(self.recent.len());
        }
        self.observed = self.observed.saturating_add(1);
        let dt = now.saturating_sub(self.last).min(16_000) as f64;
        self.last = now;
        let weight = if suspicious { 0.018 } else { 0.0 } + dt / 360_000.0;
        self.strain += weight * (quality - self.strain);
        if self.observed < 24 {
            return;
        }
        let score = (100.0 - 100.0 * self.strain.sqrt() - self.cusum * 1.5)
            .clamp(0., 100.)
            .round() as u8;
        self.score = Some(score);
        let score = match self.state {
            SurfaceStability::Excellent | SurfaceStability::Good => score.saturating_add(2),
            SurfaceStability::Poor | SurfaceStability::Unstable => score.saturating_sub(2),
            _ => score,
        };
        self.state = match score {
            90.. => SurfaceStability::Excellent,
            76.. => SurfaceStability::Good,
            60.. => SurfaceStability::Fair,
            40.. => SurfaceStability::Poor,
            _ => SurfaceStability::Unstable,
        };
    }

    pub fn within(&self, now: u64, window: u64) -> u8 {
        (0..self.count)
            .map(|offset| {
                self.recent[(self.cursor + self.recent.len() - 1 - offset) % self.recent.len()]
            })
            .take_while(|at| now.saturating_sub(*at) <= window)
            .count() as u8
    }

    pub fn burst_counts(&self, now: u64) -> [u8; 3] {
        let mut counts = [0; 3];
        for offset in 0..self.count {
            let index = (self.cursor + self.recent.len() - 1 - offset) % self.recent.len();
            let age = now.saturating_sub(self.recent[index]);
            if age > 1_000_000 {
                break;
            }
            counts[2] += 1;
            counts[1] += u8::from(age <= 100_000);
            counts[0] += u8::from(age <= 20_000);
        }
        counts
    }
}
