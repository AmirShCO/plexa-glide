mod axes;
mod geometry;
mod tracking;

pub(crate) use axes::{axis_jump, sweep_error};
pub(crate) use geometry::geometry;
pub use geometry::{Monitor, MonitorTransition};
use serde::{Deserialize, Serialize};
pub(crate) use tracking::{MovementStyle, Tracking};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Features {
    pub intelligent: bool,
    pub teleport: bool,
    pub micro_jump: bool,
    pub vertical: bool,
    pub horizontal: bool,
    pub direction: bool,
    pub velocity: bool,
    pub monitor: bool,
    pub corner: bool,
    pub burst: bool,
    pub surface: bool,
    pub jitter: bool,
    pub drift: bool,
    pub flick: bool,
}

impl Default for Features {
    fn default() -> Self {
        Self {
            intelligent: true,
            teleport: true,
            micro_jump: true,
            vertical: true,
            horizontal: true,
            direction: true,
            velocity: true,
            monitor: true,
            corner: true,
            burst: true,
            surface: true,
            jitter: false,
            drift: true,
            flick: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnomalyKind {
    Teleport,
    MicroJump,
    VerticalSpike,
    HorizontalSpike,
    VelocitySpike,
    AccelerationSpike,
    DirectionSpike,
    PredictionError,
    RandomJitter,
    SensorDrift,
    BurstAnomaly,
    CrossMonitorJump,
    CornerTeleport,
    CursorRelocation,
}

impl AnomalyKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Teleport => "Teleport",
            Self::MicroJump => "Micro-jump",
            Self::VerticalSpike => "Vertical spike",
            Self::HorizontalSpike => "Horizontal spike",
            Self::VelocitySpike => "Velocity spike",
            Self::AccelerationSpike => "Acceleration spike",
            Self::DirectionSpike => "Direction spike",
            Self::PredictionError => "Prediction error",
            Self::RandomJitter => "Random jitter",
            Self::SensorDrift => "Possible drift",
            Self::BurstAnomaly => "Anomaly burst",
            Self::CrossMonitorJump => "Cross-monitor jump",
            Self::CornerTeleport => "Corner teleport",
            Self::CursorRelocation => "Cursor relocation",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovementState {
    #[default]
    Idle,
    Precision,
    Slow,
    Normal,
    Fast,
    Flick,
    Unstable,
    Recovery,
}

impl MovementState {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Precision => "Precision",
            Self::Slow => "Slow",
            Self::Normal => "Normal",
            Self::Fast => "Fast",
            Self::Flick => "Flick",
            Self::Unstable => "Unstable",
            Self::Recovery => "Recovery",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurfaceStability {
    #[default]
    InsufficientData,
    Excellent,
    Good,
    Fair,
    Poor,
    Unstable,
}

impl SurfaceStability {
    pub const fn name(self) -> &'static str {
        match self {
            Self::InsufficientData => "Insufficient data",
            Self::Excellent => "Excellent",
            Self::Good => "Good",
            Self::Fair => "Fair",
            Self::Poor => "Poor",
            Self::Unstable => "Unstable",
        }
    }
}
