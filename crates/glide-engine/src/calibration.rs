use glide_core::Motion;
use std::sync::OnceLock;

use crate::Config;

const CAPACITY_PER_STAGE: usize = 2_000;
const STAGE_END: [u64; 5] = [5_000_000, 15_000_000, 20_000_000, 25_000_000, 35_000_000];

#[derive(Debug, thiserror::Error)]
pub enum CalibrationError {
    #[error("Calibration still in progress.")]
    Active,
    #[error("Insufficient clean movement in one or more stages. Retry on the selected device.")]
    Sparse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Slow,
    Normal,
    Fast,
    Turns,
    Surface,
    Complete,
}

impl Stage {
    pub const fn instruction(self) -> &'static str {
        match self {
            Self::Slow => "Move slowly across your usual work area.",
            Self::Normal => "Move at your normal working pace.",
            Self::Fast => "Make several fast, deliberate sweeps.",
            Self::Turns => "Make quick, deliberate changes of direction.",
            Self::Surface => {
                "Move slowly on the problem surface. These samples measure noise only."
            }
            Self::Complete => "Review the collected motion and apply the recommendation.",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Reading {
    step: f64,
    direction: f64,
    speed: f64,
    acceleration: f64,
    residual_speed: f64,
    interval: f64,
}

#[derive(Default)]
pub struct Calibration {
    began: Option<u64>,
    readings: [Vec<Reading>; 5],
    last_recorded: [u64; 5],
    surface: bool,
    previous: [Option<glide_core::Vector>; 5],
    summary: OnceLock<Option<Recommendation>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Recommendation {
    pub surface_samples: usize,
    pub flick_speed: f64,
    pub config: Config,
    pub samples: usize,
    pub probable_outliers: usize,
    pub median_interval_ms: f64,
    pub quality: &'static str,
}

impl Calibration {
    pub fn start(&mut self, now: u64) {
        self.start_session(now, false);
    }

    pub fn start_session(&mut self, now: u64, surface: bool) {
        self.cancel();
        self.surface = surface;
        self.began = Some(now);
    }

    pub fn cancel(&mut self) {
        self.began = None;
        self.readings.iter_mut().for_each(Vec::clear);
        self.last_recorded = [0; 5];
        self.previous = [None; 5];
        self.summary.take();
    }

    fn phase(&self, now: u64) -> Option<(usize, u64)> {
        let elapsed = now.checked_sub(self.began?)?;
        let index = STAGE_END.partition_point(|end| elapsed >= *end);
        Some((
            if index == 4 && !self.surface {
                5
            } else {
                index
            },
            elapsed,
        ))
    }

    pub fn stage(&self, now: u64) -> Option<Stage> {
        let (index, _) = self.phase(now)?;
        Some(
            [
                Stage::Slow,
                Stage::Normal,
                Stage::Fast,
                Stage::Turns,
                Stage::Surface,
                Stage::Complete,
            ][index],
        )
    }

    pub fn remaining_seconds(&self, now: u64) -> u64 {
        self.phase(now)
            .and_then(|(index, elapsed)| {
                STAGE_END
                    .get(index)
                    .map(|end| (end - elapsed).div_ceil(1_000_000))
            })
            .unwrap_or(0)
    }

    pub fn record(&mut self, motion: Motion) {
        let Some((index, _)) = self.phase(motion.timestamp_us) else {
            return;
        };
        let Some(stage) = self.readings.get_mut(index) else {
            return;
        };
        // Uniform time sampling prevents a fast polling device from filling a stage
        // in its first fraction of a second.
        if stage.len() == CAPACITY_PER_STAGE
            || motion.dt_ms <= 0.0
            || motion.speed <= 0.0
            || (!stage.is_empty()
                && motion
                    .timestamp_us
                    .saturating_sub(self.last_recorded[index])
                    < 5_000)
        {
            return;
        }
        let reading = Reading {
            step: motion.distance,
            direction: self.previous[index]
                .and_then(|v| v.cosine(motion.delta))
                .unwrap_or(1.)
                .clamp(0., 1.),
            speed: motion.speed,
            acceleration: motion.acceleration,
            residual_speed: motion.prediction_error / motion.dt_ms,
            interval: motion.dt_ms,
        };
        if [
            reading.speed,
            reading.acceleration,
            reading.residual_speed,
            reading.interval,
            reading.step,
            reading.direction,
        ]
        .into_iter()
        .all(f64::is_finite)
        {
            stage.push(reading);
            self.previous[index] = Some(motion.delta);
            self.last_recorded[index] = motion.timestamp_us;
            // A queued report from the last stage can arrive after the UI
            // first requests the result. Recompute only when data changed.
            self.summary.take();
        }
    }

    pub fn recommend(&self, now: u64, config: Config) -> Option<Recommendation> {
        self.result(now, config).ok()
    }
    pub fn result(&self, now: u64, mut config: Config) -> Result<Recommendation, CalibrationError> {
        if self.stage(now) != Some(Stage::Complete) {
            return Err(CalibrationError::Active);
        }
        let summary =
            (*self.summary.get_or_init(|| self.analyze())).ok_or(CalibrationError::Sparse)?;
        config.calibrated_step = summary.config.calibrated_step;
        config.calibrated_efficiency = summary.config.calibrated_efficiency;
        config.surface_noise = summary.config.surface_noise;
        config.calibrated_speed = summary.config.calibrated_speed;
        config.calibrated_acceleration = summary.config.calibrated_acceleration;
        config.calibrated_prediction_speed = summary.config.calibrated_prediction_speed;
        Ok(Recommendation { config, ..summary })
    }

    fn analyze(&self) -> Option<Recommendation> {
        if self.readings[..if self.surface { 5 } else { 4 }]
            .iter()
            .any(|stage| stage.len() < 30)
        {
            return None;
        }
        let mut usable = Vec::new();
        let mut upper = 0.0_f64;
        let mut probable_outliers = 0;
        let mut flick_speed = 0.;
        for (i, stage) in self.readings[..4].iter().enumerate() {
            let typical = percentile(stage.iter().map(|r| r.speed), 0.90);
            let cutoff = (typical * 4.0).max(32.0);
            let mut clean = Vec::new();
            for reading in stage {
                if reading.speed > cutoff || reading.step >= 500. {
                    probable_outliers += 1;
                } else {
                    clean.push(*reading);
                }
            }
            if clean.len() < 20 {
                return None;
            }
            let p98 = percentile(clean.iter().map(|r| r.speed), 0.98);
            if i == 2 {
                flick_speed = p98;
            }
            upper = upper.max(p98);
            usable.extend(clean);
        }
        let samples = usable.len() + probable_outliers;
        let reference = percentile(usable.iter().map(|r| r.residual_speed), 0.98);
        let surface = &self.readings[4];
        let noisy = surface
            .iter()
            .filter(|r| r.residual_speed > reference.max(1.) * 1.5 || r.step >= 500.)
            .count();
        let config = Config {
            calibrated_step: percentile(usable.iter().map(|r| r.step), 0.50).min(1000.),
            calibrated_efficiency: percentile(usable.iter().map(|r| r.direction), 0.50),
            surface_noise: noisy as f64 / surface.len().max(1) as f64,
            calibrated_speed: (upper * 1.35).clamp(0.0, 300.0),
            calibrated_acceleration: percentile(usable.iter().map(|r| r.acceleration), 0.98)
                .clamp(0.0, 600.0),
            calibrated_prediction_speed: reference.clamp(0., 300.),
            ..Config::default()
        };
        Some(Recommendation {
            flick_speed,
            surface_samples: surface.len(),
            config,
            samples,
            probable_outliers,
            median_interval_ms: percentile(usable.iter().map(|r| r.interval), 0.50),
            quality: if samples >= 240 && probable_outliers * 20 <= samples {
                "Good"
            } else {
                "Limited"
            },
        })
    }
}

fn percentile(values: impl Iterator<Item = f64>, q: f64) -> f64 {
    let mut values: Vec<_> = values.collect();
    let rank = ((values.len() - 1) as f64 * q).round() as usize;
    *values.select_nth_unstable_by(rank, f64::total_cmp).1
}
