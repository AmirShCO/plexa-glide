use arrayvec::ArrayVec;
use glide_core::{Motion, Point, robust_stats};
use nalgebra::{Matrix2, Matrix2x4, Matrix4, Vector2, Vector4};

const N: usize = 32;
const GATES: [f64; 3] = [5.991, 9.210, 13.816];

#[derive(Default, Clone, Copy, Debug)]
pub struct Evidence {
    pub nis: f64,
    pub mahalanobis_sq: f64,
    pub innovation_px: f64,
    pub hampel: [f64; 7],
    pub perpendicular: f64,
    pub angle_deg: f64,
    pub efficiency: f64,
    pub cusum: f64,
    pub ready: bool,
}

impl Evidence {
    pub fn gate(self) -> usize {
        GATES.partition_point(|v| *v <= self.nis)
    }
    pub fn joint(self) -> bool {
        self.ready
            && self.gate() == 3
            && self.mahalanobis_sq > GATES[2]
            && self.hampel[5] > 5.0
            && (self.hampel[6] > 5.0 || self.hampel[4] > 6.0)
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    values: [f64; 7],
    residual: Vector2<f64>,
    step: Vector2<f64>,
    time: u64,
}

#[derive(Clone, Copy, Default)]
struct Model {
    x: Vector4<f64>,
    p: Matrix4<f64>,
    accel: f64,
}

pub(crate) struct Candidate {
    model: Model,
    sample: Sample,
    pub evidence: Evidence,
}

#[derive(Default)]
pub(crate) struct Predictor {
    state: Option<Model>,
    history: ArrayVec<Sample, N>,
    next: usize,
    scratch: [f64; N],
}

fn solve_distance(cov: Matrix2<f64>, v: Vector2<f64>) -> Option<f64> {
    let result = v.dot(&cov.cholesky()?.solve(&v));
    result.is_finite().then_some(result.max(0.))
}

impl Predictor {
    pub fn reset(&mut self) {
        self.state = None;
        self.history.clear();
        self.next = 0;
    }

    fn stats(&mut self, project: impl Fn(&Sample) -> f64) -> (f64, f64) {
        for (dst, item) in self.scratch.iter_mut().zip(&self.history) {
            *dst = project(item);
        }
        robust_stats(&mut self.scratch[..self.history.len()])
    }

    fn distance(&mut self, residual: Vector2<f64>) -> Option<f64> {
        let (mx, sx) = self.stats(|s| s.residual.x);
        let (my, sy) = self.stats(|s| s.residual.y);
        let center = Vector2::new(mx, my);
        let scale = Vector2::new(sx.max(0.5), sy.max(0.5));
        let mut weight = 0.;
        let mut mean = Vector2::zeros();
        let mut second = Matrix2::zeros();
        for s in &self.history {
            let d = s.residual - center;
            let w = (9.0 / d.component_div(&scale).norm_squared().max(9.0)).min(1.);
            mean += w * d;
            second += w * (d * d.transpose());
            weight += w;
        }
        if weight <= 0. || !weight.is_finite() {
            return None;
        }
        mean /= weight;
        let cov = second / weight - mean * mean.transpose() + Matrix2::identity() * 0.5625;
        solve_distance(cov, residual - center - mean)
    }

    // Preview computes a private posterior. Only accept() can publish it.
    pub fn preview(&mut self, point: Point, m: Motion) -> Option<Candidate> {
        let t = m.dt_ms;
        if !(0.025..=1000.).contains(&t) {
            return None;
        }
        let z = Vector2::new(f64::from(point.x), f64::from(point.y));
        let step = Vector2::new(m.delta.x, m.delta.y);
        let prev = self.state.unwrap_or_else(|| Model {
            x: Vector4::new(z.x - step.x, z.y - step.y, 0., 0.),
            p: Matrix4::from_diagonal(&Vector4::new(1., 1., 16., 16.)),
            accel: 1.,
        });
        let mut f = Matrix4::identity();
        f[(0, 2)] = t;
        f[(1, 3)] = t;
        let h = Matrix2x4::new(1., 0., 0., 0., 0., 1., 0., 0.);
        let g = Matrix2x4::new(0.5 * t * t, 0., t, 0., 0., 0.5 * t * t, 0., t).transpose();
        let q = prev.accel.clamp(0.08, 8.).powi(2);
        let prior = f * prev.x;
        let p = f * prev.p * f.transpose() + q * (g * g.transpose());
        let r = Matrix2::identity() * 0.75;
        let residual = z - h * prior;
        let s = h * p * h.transpose() + r;
        let chol = s.cholesky()?;
        let nis = residual.dot(&chol.solve(&residual));
        let k = chol.solve(&(h * p)).transpose();
        let a = Matrix4::identity() - k * h;
        let cov = a * p * a.transpose() + k * r * k.transpose();
        let model = Model {
            x: prior + k * residual,
            p: (cov + cov.transpose()) * 0.5,
            accel: prev.accel * 0.9 + 0.1 * m.acceleration.min(12.),
        };
        if !nis.is_finite()
            || !model
                .p
                .iter()
                .chain(model.x.iter())
                .all(|v| v.is_finite() && v.abs() < 1e20)
        {
            return None;
        }
        let mut sum = Vector2::<f64>::zeros();
        let mut length = 0.;
        for s in &self.history {
            if m.timestamp_us.saturating_sub(s.time) <= 16_000 {
                sum += s.step;
                length += s.values[4];
            }
        }
        let net = sum.norm();
        let cross = sum.x * step.y - sum.y * step.x;
        let perp = cross / net.max(1.);
        let mut evidence = Evidence {
            nis: nis.max(0.),
            innovation_px: residual.norm(),
            perpendicular: perp,
            efficiency: net / length.max(1.),
            angle_deg: if net >= 1. && m.distance > 0. {
                cross.abs().atan2(sum.dot(&step)).to_degrees()
            } else {
                0.
            },
            ..Default::default()
        };
        let values = [
            m.velocity.x,
            m.velocity.y,
            m.speed,
            m.acceleration,
            m.distance,
            evidence.innovation_px,
            perp,
        ];
        // Do not spend seven order statistics on sub-pixel noise.
        if m.distance >= 3. && self.history.len() >= 5 {
            for (i, floor) in [0.25, 0.25, 0.3, 0.2, 0.75, 0.75, 0.75]
                .into_iter()
                .enumerate()
            {
                let (median, sigma) = self.stats(|s| s.values[i]);
                evidence.hampel[i] = (values[i] - median).abs() / sigma.max(floor);
            }
            evidence.mahalanobis_sq = self.distance(residual)?;
            evidence.ready = true;
        }
        Some(Candidate {
            model,
            sample: Sample {
                values,
                residual,
                step,
                time: m.timestamp_us,
            },
            evidence,
        })
    }

    pub fn accept(&mut self, candidate: Candidate) {
        self.state = Some(candidate.model);
        if self.history.is_full() {
            self.history[self.next] = candidate.sample;
        } else {
            self.history.push(candidate.sample);
        }
        self.next = (self.next + 1) % N;
    }
}
