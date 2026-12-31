use glide_core::{CAPACITY, History, Motion, Point, Vector, ramp, robust_stats};

use crate::detection::{MovementStyle, Tracking, axis_jump, geometry, sweep_error};
use crate::{
    AnomalyKind, Config, Mode, Monitor, MonitorTransition, MovementState, SurfaceStability,
};

const WINDOW_US: u64 = 80_000;
const MIN_SAMPLES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decision {
    #[default]
    Accept,
    Reject,
    ObserveOnly,
    FailOpen,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reasons(u32);

impl Reasons {
    const BASELINE: Self = Self(1 << 11);
    const IDLE: Self = Self(1 << 12);
    const TIMING: Self = Self(1 << 13);
    pub const RECOVERY: Self = Self(1 << 14);
    pub const CURSOR_MISMATCH: Self = Self(1 << 15);
    pub const SAFETY: Self = Self(1 << 16);
    const NUMERIC: Self = Self(1 << 17);
    pub const SPATIAL: Self = Self(1 << 18);
    pub const REBASED: Self = Self(1 << 19);

    pub const CORNER: Self = Self(1 << 8);
    pub const BOUNDARY: Self = Self(1 << 7);
    pub const NO_PHYSICAL_REPORT: Self = Self(1 << 25);
    pub const INJECTED: Self = Self(1 << 26);
    pub const LABELS: [&'static str; 27] = [
        "Speed",
        "Distance",
        "Acceleration",
        "Prediction",
        "Axis",
        "Direction",
        "Perpendicular residual",
        "Monitor boundary",
        "Corner proximity",
        "Repeated anomalies",
        "Oscillation",
        "Starting baseline",
        "Inactivity",
        "Invalid interval",
        "Burst recovery",
        "Cursor out of sync",
        "Safety bypass",
        "Invalid calculation",
        "Spatial teleport",
        "Cursor revalidated",
        "Hampel outlier",
        "Kalman innovation",
        "Residual covariance",
        "Surface change",
        "Raw Input heading",
        "No physical hook report",
        "Injected input",
    ];

    pub fn contains(self, reason: Self) -> bool {
        self.0 & reason.0 != 0
    }

    pub fn labels(self) -> impl Iterator<Item = &'static str> {
        Self::LABELS
            .into_iter()
            .enumerate()
            .filter_map(move |(index, label)| (self.0 & (1 << index) != 0).then_some(label))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Detection {
    pub evidence: crate::Evidence,
    pub decision: Decision,
    pub score: f64,
    pub anomaly: bool,
    pub reasons: Reasons,
    pub motion: Motion,
    pub speed_threshold: f64,
    pub distance_threshold: f64,
    pub kind: Option<AnomalyKind>,
    pub axis_kind: Option<AnomalyKind>,
    pub transition: Option<MonitorTransition>,
    pub movement_state: MovementState,
    pub stability: SurfaceStability,
    pub stability_score: Option<u8>,
    pub burst_counts: [u8; 3],
    pub observed_oscillation: f64,
    pub oscillation_hz: f64,
}

impl Detection {
    pub fn note(&mut self, cause: Reasons) {
        self.reasons.0 |= cause.0;
    }

    pub fn fail_open(&mut self, cause: Reasons) {
        self.decision = Decision::FailOpen;
        self.reasons.0 |= cause.0;
    }
}

#[derive(Default)]
pub struct Detector {
    predictor: crate::prediction::Predictor,
    observed: Option<(Point, u64)>,
    accepted: Option<(Point, u64)>,
    velocity: Vector,
    reference: Vector,
    history: History,
    observations: History,
    tracking: Tracking,
    style: MovementStyle,
    movement: MovementState,
    pending_movement: MovementState,
    movement_since: u64,
    recovery_until: u64,
    rejection_start: Option<u64>,
    rejections: u8,
    mode: Mode,
}

impl Detector {
    pub fn reset(&mut self) {
        self.tracking = Tracking::default();
        self.style = MovementStyle::default();
        self.reset_motion();
    }

    fn reset_motion(&mut self) {
        self.predictor.reset();
        self.observed = None;
        self.accepted = None;
        self.velocity = Vector::default();
        self.reference = Vector::default();
        self.history.clear();
        self.observations.clear();
        self.recovery_until = 0;
        self.movement = MovementState::Idle;
        self.pending_movement = MovementState::Idle;
        self.clear_rejections();
    }

    pub fn accepted_position(&self) -> Option<Point> {
        self.accepted.map(|(point, _)| point)
    }

    /// Re-anchor a pending rejection without restarting its safety budget.
    pub fn revalidate_cursor(
        &mut self,
        actual: Point,
        target: Point,
        detection: &mut Detection,
    ) -> bool {
        let Some((baseline, at)) = self.accepted else {
            return false;
        };
        if detection.decision != Decision::Reject {
            return false;
        }
        let offset =
            (baseline.x.abs_diff(actual.x) as f64).hypot(baseline.y.abs_diff(actual.y) as f64);
        if offset == 0.0 {
            return true;
        }
        let corrected =
            (actual.x.abs_diff(target.x) as f64).hypot(actual.y.abs_diff(target.y) as f64);
        // A small baseline error cannot explain a much larger teleport.
        // A moved cursor near the target, on the other hand, indicates a warp.
        if offset > 2.0
            && (offset > 96.0
                || (corrected < 500.0
                    && (corrected < 96. || offset > 6. || offset > corrected * 0.04))
                || offset > corrected * 0.10
                || detection.score < 0.90)
        {
            return false;
        }
        self.accepted = Some((actual, at));
        if offset > 2.0 {
            self.predictor.reset();
            self.velocity = Vector::default();
            self.reference = Vector::default();
            self.history.clear();
            self.observations.clear();
            detection.note(Reasons::REBASED);
        }
        true
    }

    pub fn synchronize(&mut self, point: Point, timestamp_us: u64) {
        self.reset_motion();
        self.accepted = Some((point, timestamp_us));
    }

    pub fn process(&mut self, point: Point, now: u64, mode: Mode, config: &Config) -> Detection {
        self.process_with_monitors(point, now, mode, config, &[])
    }

    pub fn process_with_monitors(
        &mut self,
        point: Point,
        now: u64,
        mode: Mode,
        config: &Config,
        displays: &[Monitor],
    ) -> Detection {
        self.process_with_raw_heading(point, now, mode, config, displays, None)
    }

    pub fn process_with_raw_heading(
        &mut self,
        point: Point,
        now: u64,
        mode: Mode,
        config: &Config,
        displays: &[Monitor],
        heading: Option<Point>,
    ) -> Detection {
        if mode != self.mode {
            self.reset();
            self.mode = mode;
        }
        if mode == Mode::Off || !config.is_valid() {
            self.reset();
            return Detection {
                decision: Decision::FailOpen,
                reasons: Reasons::SAFETY,
                ..Detection::default()
            };
        }

        let prior_observation = self.observed.replace((point, now));
        let Some((baseline, accepted_at)) = self.accepted else {
            self.accepted = Some((point, now));
            return Detection {
                decision: Decision::FailOpen,
                reasons: Reasons::BASELINE,
                ..Detection::default()
            };
        };

        let idle_or_invalid = prior_observation
            .is_some_and(|(_, last)| now <= last || now - last >= config.inactivity_ms * 1_000);
        let elapsed = now.saturating_sub(accepted_at);
        if idle_or_invalid || elapsed < 25 || elapsed >= config.inactivity_ms * 1_000 {
            let compressed = !idle_or_invalid && (1..25).contains(&elapsed);
            let motion = Motion::between(
                baseline,
                point,
                now,
                elapsed as f64 / 1_000.0,
                Vector::default(),
                Vector::default(),
            );
            let idle = elapsed >= config.inactivity_ms * 1_000;
            // Equal timestamps have no usable speed but still carry a position.
            // A backwards clock is never eligible.
            let simultaneous =
                now == accepted_at || prior_observation.is_some_and(|(_, last)| now == last);
            let spatial = (compressed || idle || simultaneous)
                && now >= accepted_at
                && prior_observation.is_none_or(|(_, last)| now >= last)
                && config.features.intelligent
                && config.features.teleport
                && mode != Mode::Calibrate
                && ((config.spatial_floor()..=32_768.0).contains(&motion.distance)
                    || self.spatial_break(motion, config, displays, point))
                && (idle || !config.features.flick || !self.ramping_flick(motion));
            let transverse = (!idle
                && (compressed || simultaneous)
                && now >= accepted_at
                && prior_observation.is_none_or(|(_, last)| now >= last)
                && mode != Mode::Calibrate
                && config.features.intelligent)
                .then(|| self.spatial_sideways(motion, config, true))
                .flatten();
            if spatial || transverse.is_some() {
                // Time is not a speed measurement here. Keep the actual cursor
                // anchor for validation and discard stale derivatives after idle.
                if idle {
                    self.synchronize(baseline, now);
                }
                let mut result = Detection {
                    motion,
                    anomaly: true,
                    kind: if spatial {
                        Some(AnomalyKind::Teleport)
                    } else {
                        transverse
                    },
                    score: 0.99,
                    reasons: if idle { Reasons::IDLE } else { Reasons::TIMING },
                    decision: Decision::ObserveOnly,
                    ..Detection::default()
                };
                if spatial {
                    result.note(Reasons::SPATIAL);
                } else {
                    result.reasons.0 |= (1 << 4) | (1 << 5) | (1 << 6);
                    result.axis_kind = Some(if motion.delta.y.abs() > motion.delta.x.abs() {
                        AnomalyKind::VerticalSpike
                    } else {
                        AnomalyKind::HorizontalSpike
                    });
                }
                result.reasons.0 |= 1 << 1;
                self.display_evidence(&mut result, config, displays, baseline, point);
                self.finish(&mut result, config, now);
                return self.resolve(result, config, mode, point, now);
            }
            // Queued reports can arrive much closer together than sensor polls.
            // Follow the cursor without training on the apparent velocity.
            let continuation = (compressed || simultaneous)
                && (motion.distance == 0.0
                    || (motion.distance <= 3.0
                        && motion.delta.cosine(self.velocity).is_some_and(|c| c >= 0.9)));
            if continuation {
                self.accepted = Some((point, now));
                self.clear_rejections();
            } else {
                let backwards =
                    now < accepted_at || prior_observation.is_some_and(|(_, last)| now < last);
                let recovery_until = self.recovery_until;
                self.synchronize(point, now);
                if !backwards && (compressed || simultaneous) {
                    self.recovery_until = recovery_until;
                }
            }
            let mut result = Detection {
                decision: Decision::FailOpen,
                reasons: if elapsed >= config.inactivity_ms * 1_000 {
                    Reasons::IDLE
                } else {
                    Reasons::TIMING
                },
                motion,
                ..Detection::default()
            };
            if now > accepted_at
                && (compressed || elapsed >= config.inactivity_ms * 1_000)
                && motion.distance >= 900.0
                && config.features.intelligent
                && config.features.teleport
                && mode != Mode::Calibrate
            {
                result.kind = Some(AnomalyKind::Teleport);
                result.anomaly = true;
                result.score = 0.70;
                result.reasons.0 |= 1 << 1;
            }
            self.finish(&mut result, config, now);
            return result;
        }

        let motion = Motion::between(
            baseline,
            point,
            now,
            elapsed as f64 / 1_000.0,
            self.velocity,
            self.reference,
        );
        let mut detection = Detection {
            motion,
            speed_threshold: config.calibrated_speed.max(2.0),
            distance_threshold: config.displacement,
            decision: if mode == Mode::Protect {
                Decision::Accept
            } else {
                Decision::ObserveOnly
            },
            ..Detection::default()
        };

        if let Some((previous, at)) = prior_observation {
            let delta = Vector {
                x: f64::from(point.x) - f64::from(previous.x),
                y: f64::from(point.y) - f64::from(previous.y),
            };
            self.observations.push(Motion {
                timestamp_us: now,
                dt_ms: (now - at) as f64 / 1_000.0,
                distance: (delta.x * delta.x + delta.y * delta.y).sqrt(),
                delta,
                ..Motion::default()
            });
        }
        let Some(candidate) = self.predictor.preview(point, motion) else {
            self.synchronize(point, now);
            detection.fail_open(Reasons::NUMERIC);
            return detection;
        };
        detection.evidence = candidate.evidence;
        if mode != Mode::Calibrate && config.features.intelligent {
            self.classify(&mut detection, config, displays, baseline, point, heading);
        }
        self.finish(&mut detection, config, now);
        let result = self.resolve(detection, config, mode, point, now);
        if !result.anomaly && result.decision != Decision::FailOpen {
            self.predictor.accept(candidate);
        }
        result
    }

    fn resolve(
        &mut self,
        mut detection: Detection,
        config: &Config,
        mode: Mode,
        point: Point,
        now: u64,
    ) -> Detection {
        let motion = detection.motion;
        if !detection.score.is_finite() {
            self.synchronize(point, now);
            detection.score = 0.0;
            detection.fail_open(Reasons::NUMERIC);
            return detection;
        }
        let limit = config.rejection_limit;
        // The time budget limits continued suppression. A forwarded normal
        // report ends the burst and must not start a new recovery interval.
        let suppressible =
            mode == Mode::Protect && detection.kind != Some(AnomalyKind::SensorDrift);
        if detection.anomaly
            && suppressible
            && (now < self.recovery_until
                || (detection.burst_counts[0] > 4 && self.rejections == 0)
                || self.rejections >= limit
                || self
                    .rejection_start
                    .is_some_and(|start| now.saturating_sub(start) >= config.rejection_ms * 1000))
        {
            let until = self
                .recovery_until
                .max(now.saturating_add(if now < self.recovery_until { 0 } else { 16_000 }));
            self.synchronize(point, now);
            self.recovery_until = until;
            detection.movement_state = MovementState::Recovery;
            detection.fail_open(Reasons::RECOVERY);
            return detection;
        }
        if detection.anomaly {
            if suppressible {
                self.rejection_start.get_or_insert(now);
                self.rejections += 1;
                detection.decision = Decision::Reject;
            } else {
                // Windows will accept this position in monitor mode. Rebase and discard
                // velocity across the jump so the anomaly cannot enter the estimator.
                detection.decision = Decision::ObserveOnly;
                self.clear_rejections();
                self.accepted = Some((point, now));
                self.predictor.reset();
            }
            return detection;
        }

        self.accepted = Some((point, now));
        self.velocity = motion.velocity;
        let alpha = -(-motion.dt_ms / 22.0).exp_m1();
        self.reference.x += alpha * (motion.velocity.x - self.reference.x);
        self.reference.y += alpha * (motion.velocity.y - self.reference.y);
        self.history.push(motion);
        self.style.record(motion);
        self.update_movement(now, motion, config);
        self.clear_rejections();
        detection
    }

    fn classify(
        &self,
        result: &mut Detection,
        config: &Config,
        displays: &[Monitor],
        origin: Point,
        target: Point,
        heading: Option<Point>,
    ) {
        let motion = result.motion;
        let flags = config.features;
        if motion.distance >= config.displacement {
            self.score(result, config);
            let flick = flags.flick && self.ramping_flick(motion);
            let extreme = flags.teleport
                && !flick
                && motion.distance >= if motion.dt_ms > 16.0 { 900.0 } else { 500.0 }
                && motion.speed
                    > (motion.predicted_speed * 4.0)
                        .max(config.calibrated_speed * 1.25)
                        .max(65.0)
                && motion.prediction_error > motion.distance * 0.82
                && (!flags.flick
                    || self
                        .velocity
                        .cosine(motion.velocity)
                        .is_none_or(|alignment| {
                            alignment < 0.9 || motion.speed > self.velocity.length() * 3.0
                        }));
            if extreme {
                result.anomaly = true;
                result.score = result.score.max(0.94);
                result.reasons.0 |= (1 << 0) | (1 << 1) | (1 << 3);
                result.kind = Some(AnomalyKind::Teleport);
            } else if self.spatial_break(motion, config, displays, target) {
                result.anomaly = true;
                result.kind = Some(AnomalyKind::Teleport);
                result.score = result.score.max(0.99);
                result.note(Reasons::SPATIAL);
                result.reasons.0 |= 1 << 1;
            }
        }
        if !result.anomaly
            && (self.style.interval_ms == 0.0
                || motion.dt_ms
                    <= (self.style.interval_ms * 4.0 + self.style.interval_sigma_ms * 4.0).max(8.0))
            && let Some(evidence) = axis_jump(
                &self.history,
                motion,
                config.micro_min,
                config.micro_max,
                flags,
                heading,
            )
        {
            if evidence.raw {
                result.reasons.0 |= 1 << 24;
            }
            result.score = result.score.max(evidence.score);
            let uncertainty = if flags.surface && config.automatic_thresholds {
                self.tracking
                    .score
                    .map_or(0.0, |score| 0.05 * (1.0 - f64::from(score) / 75.0).max(0.0))
            } else {
                0.0
            };
            let precise = config.automatic_thresholds
                && matches!(
                    self.movement,
                    MovementState::Precision | MovementState::Slow
                )
                && result.evidence.efficiency > 0.90
                && result.evidence.joint();
            let sensitivity = if precise { 0.035 } else { 0. };
            let threshold =
                (config.score - 0.10).max(0.78) + uncertainty + config.surface_noise * 0.025
                    - sensitivity;
            if evidence.score >= threshold {
                result.kind = Some(if evidence.directional {
                    result.reasons.0 |= 1 << 5;
                    AnomalyKind::DirectionSpike
                } else {
                    AnomalyKind::MicroJump
                });
                result.reasons.0 |= (1 << 4) | (1 << 6);
                result.axis_kind = Some(evidence.kind);
                result.anomaly = true;
            }
        }
        if !result.anomaly
            && self.spatial_sideways(motion, config, false) == Some(AnomalyKind::MicroJump)
        {
            result.score = result.score.max(0.87);
            if result.score > config.score {
                result.anomaly = true;
                result.kind = Some(AnomalyKind::MicroJump);
                result.axis_kind = Some(if motion.delta.y.abs() > motion.delta.x.abs() {
                    AnomalyKind::VerticalSpike
                } else {
                    AnomalyKind::HorizontalSpike
                });
                result.reasons.0 |= (1 << 4) | (1 << 6);
            }
        }
        self.fuse(result, config);
        self.display_evidence(result, config, displays, origin, target);
        if !result.anomaly
            && (flags.jitter || flags.drift || flags.surface)
            && motion.distance <= 3.0
        {
            self.small_patterns(result, flags.jitter, flags.drift);
        }
    }

    fn fuse(&self, result: &mut Detection, config: &Config) {
        let e = result.evidence;
        if !e.ready {
            return;
        }
        if e.hampel.iter().any(|&z| z > config.deviation) {
            result.reasons.0 |= 1 << 20;
        }
        if e.gate() == 3 {
            result.reasons.0 |= 1 << 21;
        }
        if e.mahalanobis_sq > 13.816 {
            result.reasons.0 |= 1 << 22;
        }
        // Treat NIS and empirical residual covariance as one prediction group.
        if !e.joint() {
            return;
        }
        let motion = result.motion;
        let transverse = e.efficiency >= config.calibrated_efficiency.clamp(0.92, 0.98)
            && e.angle_deg > 48.
            && e.angle_deg < 132.
            && e.perpendicular.abs() >= config.micro_min
            && e.hampel[6] >= config.deviation
            && e.hampel[4] >= config.deviation;
        let vertical = motion.delta.y.abs() > motion.delta.x.abs();
        let axis = if vertical {
            config.features.vertical
        } else {
            config.features.horizontal
        };
        if result.anomaly {
            result.score = (result.score + 0.02).min(1.);
        } else if config.features.direction
            && config.features.micro_jump
            && axis
            && transverse
            && motion.distance <= config.micro_max
            && motion.distance > config.calibrated_step * 1.5
            && e.hampel[0].max(e.hampel[1]) >= 8.
            && motion.predicted_speed < 3.
            && !self.ramping_flick(motion)
            && self.history.recent(motion.timestamp_us, 8, 16_000).count() == 8
            && self
                .velocity
                .cosine(motion.velocity)
                .is_some_and(|v| v < 0.65)
            && !matches!(self.movement, MovementState::Fast | MovementState::Flick)
        {
            result.score = result.score.max(0.86);
            if result.score > config.score {
                result.kind = Some(AnomalyKind::MicroJump);
                result.axis_kind = Some(if vertical {
                    AnomalyKind::VerticalSpike
                } else {
                    AnomalyKind::HorizontalSpike
                });
                result.reasons.0 |= (1 << 4) | (1 << 6);
                result.anomaly = true;
            }
        }
    }

    fn spatial_break(
        &self,
        m: Motion,
        config: &Config,
        displays: &[Monitor],
        target: Point,
    ) -> bool {
        let corner = config.corner_candidate(target, m.distance, displays);
        if !config.features.teleport
            || (!corner && !(config.spatial_floor()..=32_768.).contains(&m.distance))
        {
            return false;
        }
        if m.dt_ms >= config.inactivity_ms as f64 {
            return true;
        }
        if config.features.flick && self.ramping_flick(m) {
            return false;
        }
        // Require an isolated step, or a sharp change away from an established
        // path. Ordinary fast approaches to a corner keep their momentum.
        let mut recent_peak = 0.0_f64;
        let mut peak = 0.0_f64;
        let mut direction = Vector::default();
        let mut travel = 0.;
        let mut moving = 0;
        for (index, prior) in self.history.recent(m.timestamp_us, 24, 60_000).enumerate() {
            if index < 6 && m.timestamp_us.saturating_sub(prior.timestamp_us) <= 40_000 {
                recent_peak = recent_peak.max(prior.distance);
            }
            if prior.distance == 0. {
                continue;
            }
            peak = peak.max(prior.distance);
            direction.x += prior.delta.x;
            direction.y += prior.delta.y;
            travel += prior.distance;
            moving += 1;
            if moving == 6 {
                break;
            }
        }
        let isolated = if corner {
            m.distance > peak * 3.5
        } else {
            m.distance > recent_peak.max(40.) * 5. || self.rejections != 0
        };
        isolated
            || (moving >= 3
                && direction.length() >= travel * 0.94
                && m.distance > peak * if corner { 1.5 } else { 3.5 }
                && direction.cosine(m.delta).is_some_and(|cos| cos < 0.25))
    }

    fn display_evidence(
        &self,
        result: &mut Detection,
        config: &Config,
        displays: &[Monitor],
        origin: Point,
        target: Point,
    ) {
        let motion = result.motion;
        let flags = config.features;
        if result.anomaly || motion.distance >= 180.0 || displays.len() > 1 {
            let (transition, corner) = geometry(displays, origin, target);
            result.transition = transition.map(|mut t| {
                t.expected_px = motion.predicted_speed * motion.dt_ms;
                t.speed = motion.speed;
                t
            });
            if flags.monitor
                && transition.is_some_and(|entry| entry.boundary_distance >= 28.0)
                && (result.anomaly
                    || (motion.distance >= 180.0
                        && motion.prediction_error >= motion.distance * 0.9
                        && motion.speed > motion.predicted_speed.max(3.0) * 5.0
                        && self
                            .history
                            .recent(motion.timestamp_us, 5, WINDOW_US)
                            .count()
                            == 5))
            {
                result.anomaly = true;
                result.score = result.score.max(0.91);
                result.kind = Some(AnomalyKind::CrossMonitorJump);
                result.note(Reasons::BOUNDARY);
            }
            if result.anomaly && flags.corner && corner && motion.distance >= 96. {
                result.kind = Some(AnomalyKind::CornerTeleport);
                result.note(Reasons::CORNER);
                result.score = (result.score + 0.035).min(1.0);
            }
        }
    }

    fn small_patterns(&self, result: &mut Detection, jitter: bool, drift: bool) {
        let now = result.motion.timestamp_us;
        let (mut x, mut y, mut travel, mut reversals, mut count) = (0.0, 0.0, 0.0, 0, 0);
        let mut last: Option<&Motion> = None;
        let mut elapsed = 0.;
        // Twelve moving samples at 125 Hz span 88 ms. Bound each step
        // separately so slow intentional corrections cannot form a burst.
        for sample in self.observations.recent(now, 16, 96_000) {
            if sample.dt_ms > 12. || !(1.0..=3.0).contains(&sample.distance) {
                break;
            }
            x += sample.delta.x;
            y += sample.delta.y;
            travel += sample.distance;
            elapsed = now.saturating_sub(sample.timestamp_us) as f64 / 1000.;
            if last.is_some_and(|v| {
                v.delta.x * sample.delta.x + v.delta.y * sample.delta.y
                    < -0.6 * v.distance * sample.distance
            }) {
                reversals += 1;
            }
            last = Some(sample);
            count += 1;
        }
        let oscillating = count >= 8 && reversals >= count - 2 && f64::hypot(x, y) <= travel * 0.20;
        if oscillating {
            result.observed_oscillation = f64::from(reversals) / f64::from(count - 1);
            result.oscillation_hz = 500. * f64::from(reversals) / elapsed.max(0.025);
        }
        if jitter && oscillating {
            result.kind = Some(AnomalyKind::RandomJitter);
            result.reasons.0 |= 1 << 10;
            result.score = 0.91;
            result.anomaly = true;
        } else if drift
            && count >= 12
            && reversals == 0
            && x.hypot(y) >= travel * 0.95
            && travel == f64::from(count)
            && (self.tracking.within(now, 120_000) >= 2 || self.tracking.cusum >= 10.)
        {
            result.kind = Some(AnomalyKind::SensorDrift);
            result.score = 0.55;
            result.anomaly = true;
        }
    }

    fn update_movement(&mut self, now: u64, motion: Motion, config: &Config) {
        let fast = config
            .calibrated_speed
            .max(self.style.median_speed * 1.35)
            .max(12.0)
            * 0.7;
        let speed = self.reference.length();
        let next = if now < self.recovery_until {
            MovementState::Recovery
        } else if motion.speed > fast * 1.7 && motion.acceleration > 3.5 {
            MovementState::Flick
        } else if speed > fast {
            MovementState::Fast
        } else if speed > 3.5 {
            MovementState::Normal
        } else if speed > 1.1 {
            MovementState::Slow
        } else if speed > 0.08 {
            MovementState::Precision
        } else {
            MovementState::Idle
        };
        if next != self.pending_movement {
            self.pending_movement = next;
            self.movement_since = now;
        } else if now.saturating_sub(self.movement_since) >= 8_000 {
            self.movement = next;
        }
    }

    fn finish(&mut self, result: &mut Detection, config: &Config, now: u64) {
        let flags = config.features;
        let quality = if result.anomaly && result.kind != Some(AnomalyKind::SensorDrift) {
            0.85
        } else if result.observed_oscillation > 0.0 {
            0.38 * result.observed_oscillation
        } else if self.movement == MovementState::Precision && result.motion.distance > 0.0 {
            0.06 * ramp(
                result.motion.prediction_error / result.motion.distance,
                0.45,
                1.4,
            )
        } else {
            0.0
        };
        if flags.burst || flags.surface || flags.drift {
            if flags.surface {
                self.tracking.observe_change(
                    result.evidence.nis,
                    result.observed_oscillation.max(quality),
                    result.anomaly && result.kind != Some(AnomalyKind::SensorDrift),
                    result.motion.dt_ms,
                );
                result.evidence.cusum = self.tracking.cusum;
                if self.tracking.cusum >= 8. {
                    result.reasons.0 |= 1 << 23;
                }
            }
            self.tracking.record(now, quality >= 0.8, quality);
        }
        if flags.burst {
            result.burst_counts = self.tracking.burst_counts(now);
            if result.anomaly && result.burst_counts[0] >= 2 {
                result.reasons.0 |= 1 << 9;
                if result.burst_counts[0] >= 3 && result.kind == Some(AnomalyKind::VelocitySpike) {
                    result.kind = Some(AnomalyKind::BurstAnomaly);
                }
            }
        }
        if flags.surface {
            result.stability = self.tracking.state;
            result.stability_score = self.tracking.score;
        }
        result.movement_state = if now < self.recovery_until {
            MovementState::Recovery
        } else if result.burst_counts[1] >= 3 {
            MovementState::Unstable
        } else {
            self.movement
        };
    }

    fn clear_rejections(&mut self) {
        self.rejections = 0;
        self.rejection_start = None;
    }

    fn spatial_sideways(&self, m: Motion, c: &Config, queued: bool) -> Option<AnomalyKind> {
        if !(c.micro_min..500.).contains(&m.distance)
            || (!queued
                && (!c.features.micro_jump || m.distance > c.micro_max + 3. || m.dt_ms > 12.))
            || (!c.features.direction && !c.features.micro_jump)
            || (if m.delta.y.abs() > m.delta.x.abs() {
                !c.features.vertical
            } else {
                !c.features.horizontal
            })
        {
            return None;
        }
        let mut net = Vector::default();
        let mut length = 0.;
        let mut peak = 0.0_f64;
        let mut count = 0;
        // Collect enough moving samples at 125 Hz without letting a stale
        // heading survive a pause. At high rates keep the short window.
        for r in self.history.recent(m.timestamp_us, 96, 96_000) {
            let age = m.timestamp_us.saturating_sub(r.timestamp_us);
            if r.dt_ms > 20. || (age > 20_000 && (count == 0 || count >= 8)) || count == 24 {
                break;
            }
            if r.distance == 0. {
                continue;
            }
            net.x += r.delta.x;
            net.y += r.delta.y;
            length += r.distance;
            peak = peak.max(r.distance);
            count += 1;
        }
        let n = net.length();
        if count < 8 || n < length * 0.98 || n < 6. {
            return None;
        }
        let cross = (net.x * m.delta.y - net.y * m.delta.x).abs() / n;
        let forward = (net.x * m.delta.x + net.y * m.delta.y) / n;
        let along = forward.abs();
        let sideways = cross >= (peak * 6.).max(12.) && along <= peak * 2. + 1.;
        // For small residuals, require continuous forward movement on a
        // nearly straight path. Receipt times need not match polling times.
        if cross <= c.micro_max {
            let precise = n >= length * 0.999
                && cross >= peak * 3.5
                && forward >= 0.5
                && forward <= peak * 1.5
                && m.distance > c.calibrated_step * 1.5;
            return (c.features.micro_jump
                && cross >= c.micro_min
                && ((queued && sideways) || precise))
                .then_some(AnomalyKind::MicroJump);
        }
        // A diagonal report can jump on both axes. Require a much larger
        // discontinuity and a strong cross-track component for that case.
        let diagonal = c.features.teleport
            && m.distance >= c.displacement.max(96.)
            && m.distance >= peak * 12.
            && cross >= m.distance * 0.70;
        (queued && c.features.direction && (sideways || diagonal))
            .then_some(AnomalyKind::DirectionSpike)
    }

    fn ramping_flick(&self, sample: Motion) -> bool {
        let mut recent = self.history.recent(sample.timestamp_us, 3, 32_000);
        let (Some(a), Some(b), Some(c)) = (recent.next(), recent.next(), recent.next()) else {
            return false;
        };
        let follows = |x: &Motion, y: &Motion| x.delta.cosine(y.delta).is_some_and(|v| v > 0.96);
        a.distance >= 10.0
            && a.speed > b.speed
            && b.speed > c.speed
            && follows(&sample, a)
            && follows(a, b)
            && follows(b, c)
            && sample.distance <= 2.5 * a.distance
            && sample.distance <= 1.6 * (2.0 * a.distance - b.distance).max(a.distance)
    }

    fn score(&self, result: &mut Detection, config: &Config) {
        let motion = result.motion;
        let recent = || {
            self.history
                .recent(motion.timestamp_us, config.history, WINDOW_US)
        };
        if recent().take(MIN_SAMPLES).count() < MIN_SAMPLES {
            return;
        }

        let mut values = [0.0; CAPACITY];
        let mut stats = |project: fn(&Motion) -> f64| {
            let mut count = 0;
            for previous in recent() {
                values[count] = project(previous);
                count += 1;
            }
            robust_stats(&mut values[..count])
        };
        let (median_speed, speed_sigma) = stats(|s| s.speed);
        let (distance_rate, distance_sigma) = stats(|s| s.distance / s.dt_ms.sqrt());
        let (accel, accel_sigma) = stats(|s| s.acceleration);
        let (prediction_rate, prediction_sigma) = stats(|s| s.prediction_error / s.dt_ms);
        let (median_vx, sigma_vx) = stats(|s| s.velocity.x);
        let (median_vy, sigma_vy) = stats(|s| s.velocity.y);

        let cosine = motion.velocity.cosine(self.reference);
        let relative_error = motion.prediction_error / motion.distance;
        let recent_speed = self.velocity.length();
        result.speed_threshold = result
            .speed_threshold
            .max(median_speed + config.deviation * speed_sigma.max(0.2))
            .max(median_speed * config.velocity_multiplier)
            .max(recent_speed * 1.5);
        result.distance_threshold = result
            .distance_threshold
            .max((distance_rate + config.deviation * distance_sigma.max(0.5)) * motion.dt_ms.sqrt())
            .max(config.calibrated_speed * motion.dt_ms);
        let accel_z = positive_z(
            motion.acceleration,
            accel.max(config.calibrated_acceleration),
            accel_sigma,
            0.2,
        );
        let prediction_z = positive_z(
            motion.prediction_error / motion.dt_ms,
            prediction_rate.max(config.calibrated_prediction_speed),
            prediction_sigma,
            0.3,
        );
        let axis_z = ((motion.velocity.x - median_vx).abs() / sigma_vx.max(0.25))
            .max((motion.velocity.y - median_vy).abs() / sigma_vy.max(0.25));
        let signals = [
            ramp(motion.speed / result.speed_threshold, 1.0, 2.5),
            ramp(motion.distance / result.distance_threshold, 1.0, 3.0),
            ramp(accel_z, 6.0, 18.0),
            ramp(prediction_z * config.prediction_sensitivity, 6.0, 18.0),
            ramp(axis_z, 8.0, 24.0),
            cosine.map_or(0.0, |alignment| (1.0 - alignment) / 2.0) * config.direction_sensitivity,
        ];
        let protected = config.features.flick
            && (relative_error < 0.35
                || motion.speed <= config.calibrated_speed
                || self.ramping_flick(motion));
        let flick = protected
            || (config.features.flick
                && cosine.is_some_and(|value| value > 0.88)
                && motion.speed <= recent_speed * 2.4);
        let [speed, distance, acceleration, prediction, axis, direction] = signals;
        let axis = if (motion.velocity.y - median_vy).abs() / sigma_vy.max(0.25)
            >= (motion.velocity.x - median_vx).abs() / sigma_vx.max(0.25)
        {
            axis * f64::from(config.features.vertical)
        } else {
            axis * f64::from(config.features.horizontal)
        };
        let direction = direction * f64::from(config.features.direction);
        let axis = axis.max(direction);
        let kinematics = distance.max(speed * f64::from(config.features.velocity));
        let model = prediction.max(acceleration * 0.85);
        result.score = 0.45 * kinematics + 0.40 * model + 0.15 * axis;
        for (index, signal) in signals.into_iter().enumerate() {
            if signal >= 0.65 {
                result.reasons.0 |= 1 << index;
            }
        }
        if flick {
            result.score *= 0.65;
        }
        result.score = result.score.clamp(0.0, 1.0);
        let threshold = config.score
            + if matches!(self.movement, MovementState::Fast | MovementState::Flick) {
                0.035
            } else {
                0.0
            };
        result.anomaly = !flick
            && config.features.velocity
            && speed > 0.0
            && prediction >= 0.65
            && result.score > threshold;
        if result.anomaly {
            result.kind = Some(if direction >= 0.75 && relative_error > 1.05 {
                AnomalyKind::DirectionSpike
            } else {
                AnomalyKind::VelocitySpike
            });
        } else if !protected
            && let Some(evidence) = sweep_error(&self.history, motion, config.features, flick)
            && evidence.score > threshold
        {
            result.anomaly = true;
            result.kind = Some(AnomalyKind::PredictionError);
            result.axis_kind = Some(evidence.kind);
            result.score = evidence.score;
            result.reasons.0 |= (1 << 2) | (1 << 3) | (1 << 4);
        } else if config.features.direction
            && direction >= 0.73
            && relative_error > 1.0
            && distance > 0.7
            && prediction > 0.9
            && acceleration > 0.8
            && !flick
            && result.score >= threshold
        {
            let (x, y, travel) = recent()
                .take(24)
                .fold((0., 0., 0.), |(x, y, travel), item| {
                    (x + item.delta.x, y + item.delta.y, travel + item.distance)
                });
            if travel > 0.0 && f64::hypot(x, y) >= travel * 0.92 {
                result.anomaly = true;
                result.kind = Some(AnomalyKind::DirectionSpike);
            }
        }
    }
}

fn positive_z(value: f64, center: f64, sigma: f64, floor: f64) -> f64 {
    (value - center).max(0.0) / sigma.max(floor)
}
