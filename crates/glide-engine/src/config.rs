use crate::Features;
use glide_core::CAPACITY;
use serde::{Deserialize, Serialize};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Off,
    #[default]
    Monitor,
    Protect,
    Calibrate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Profile {
    Light,
    #[default]
    Balanced,
    Strong,
    Custom,
    Adaptive,
}

impl Profile {
    pub const ALL: [Self; 5] = [
        Self::Light,
        Self::Balanced,
        Self::Strong,
        Self::Adaptive,
        Self::Custom,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "Conservative",
            Self::Balanced => "Balanced",
            Self::Strong => "Strong",
            Self::Custom => "Custom",
            Self::Adaptive => "Adaptive",
        }
    }

    pub fn config(self) -> Config {
        let (score, displacement) = match self {
            Self::Light => (0.92, 120.0),
            Self::Balanced | Self::Custom | Self::Adaptive => (0.80, 70.0),
            Self::Strong => (0.70, 40.0),
        };
        Config {
            score,
            displacement,
            automatic_thresholds: self == Self::Adaptive,
            ..Config::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub score: f64,
    pub displacement: f64,
    pub velocity_multiplier: f64,
    pub deviation: f64,
    pub prediction_sensitivity: f64,
    pub direction_sensitivity: f64,
    pub history: usize,
    pub inactivity_ms: u64,
    pub rejection_limit: u8,
    pub rejection_ms: u64,
    pub calibrated_step: f64,
    pub calibrated_efficiency: f64,
    pub surface_noise: f64,
    pub device_id: u64,
    pub device_dpi: u32,
    pub device_motion_hz: u32,
    pub calibrated_speed: f64,
    pub calibrated_acceleration: f64,
    pub calibrated_prediction_speed: f64,
    pub features: Features,
    pub micro_min: f64,
    pub micro_max: f64,
    pub automatic_thresholds: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            score: 0.80,
            displacement: 70.0,
            velocity_multiplier: 2.5,
            deviation: 6.0,
            prediction_sensitivity: 1.0,
            direction_sensitivity: 1.0,
            history: 32,
            inactivity_ms: 150,
            rejection_limit: 2,
            rejection_ms: 12,
            calibrated_step: 0.,
            calibrated_efficiency: 0.,
            surface_noise: 0.,
            device_id: 0,
            device_dpi: 0,
            device_motion_hz: 0,
            calibrated_speed: 0.0,
            calibrated_acceleration: 0.0,
            calibrated_prediction_speed: 0.0,
            features: Features::default(),
            micro_min: 4.0,
            micro_max: 40.0,
            automatic_thresholds: true,
        }
    }
}

impl Config {
    /// Screen position is supporting evidence only. Require a substantial
    /// single step and respect the user's displacement floor and switches.
    pub fn corner_candidate(
        &self,
        target: glide_core::Point,
        distance: f64,
        displays: &[crate::Monitor],
    ) -> bool {
        self.features.intelligent
            && self.features.teleport
            && self.features.corner
            && (self.displacement.max(96.)..=32_768.).contains(&distance)
            && displays.iter().any(|s| s.near_corner(target))
    }

    /// Fallback for isolated steps without a usable velocity estimate.
    pub fn spatial_floor(&self) -> f64 {
        let floor: f64 = if self.score <= 0.70 && self.displacement <= 40. {
            256.
        } else {
            500.
        };
        floor.max(self.displacement)
    }

    pub fn is_valid(&self) -> bool {
        (0.65..=0.98).contains(&self.score)
            && (20.0..=1_000.0).contains(&self.displacement)
            && (1.5..=8.0).contains(&self.velocity_multiplier)
            && (2.0..=24.0).contains(&self.deviation)
            && (0.25..=3.0).contains(&self.prediction_sensitivity)
            && (0.0..=1.0).contains(&self.direction_sensitivity)
            && (8..=CAPACITY).contains(&self.history)
            && (40..=1_000).contains(&self.inactivity_ms)
            && (1..=4).contains(&self.rejection_limit)
            && (2..=24).contains(&self.rejection_ms)
            && (0.0..=1000.).contains(&self.calibrated_step)
            && (0.0..=1.).contains(&self.calibrated_efficiency)
            && (0.0..=1.).contains(&self.surface_noise)
            && self.device_dpi <= 100_000
            && self.device_motion_hz <= 1_000_000
            && (0.0..=300.0).contains(&self.calibrated_speed)
            && (0.0..=600.0).contains(&self.calibrated_acceleration)
            && (0.0..=300.0).contains(&self.calibrated_prediction_speed)
            && (3.0..=12.0).contains(&self.micro_min)
            && (15.0..=60.0).contains(&self.micro_max)
    }
}
