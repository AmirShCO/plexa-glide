#![forbid(unsafe_code)]

use glide_core::Point;
use glide_engine::{Config, Decision, Detector, Mode};
use std::io::{self, BufRead};

pub const RATES: [u64; 7] = [125, 250, 500, 1_000, 2_000, 4_000, 8_000];

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub new_session: bool,
    pub us: u64,
    pub point: Point,
    pub jump: bool,
}

pub fn synthetic(rate: u64, seconds: u64) -> impl Iterator<Item = Frame> {
    let rate = rate.clamp(1, 20_000);
    (0..rate.saturating_mul(seconds)).map(move |index| {
        let us = index.saturating_mul(1_000_000) / rate;
        let ms = us as f64 / 1_000.;
        let mut x = (ms * 1.4 + 190.0 * (ms / 82.0).sin()) as i32;
        let mut y = (145.0 * (ms / 56.0).sin()) as i32;
        let phase = (index / rate) % 8;
        let subsection = index % rate;
        // One moderate and one large jump per second. Include sensor bursts
        // and intentional fast sweeps so the dataset exercises recovery.
        let jump = subsection == rate / 3
            || subsection == rate * 3 / 4
            || (phase == 4 && subsection == rate * 3 / 4 + 1);
        if phase >= 5 {
            let phase_ms = ms % 8_000.0;
            let envelope = (std::f64::consts::PI * (phase_ms - 5_000.0) / 3_000.0)
                .sin()
                .powi(2);
            let sweep = envelope * 110.0 * (ms / 12.0).sin();
            x = x.saturating_add(sweep as i32);
            y = y.saturating_add((envelope * 400.0 * (ms / 26.0).sin()) as i32);
        }
        if jump {
            let amplitude = if subsection == rate / 3 { 180 } else { 920 };
            match phase % 3 {
                0 => y = y.saturating_sub(amplitude),
                1 => x = x.saturating_add(amplitude),
                _ => {
                    x = x.saturating_sub(amplitude);
                    y = y.saturating_add(amplitude);
                }
            }
        }
        Frame {
            new_session: false,
            us,
            point: Point {
                x: x.saturating_sub(1920),
                y,
            },
            jump,
        }
    })
}

pub fn read_csv(reader: impl BufRead) -> impl Iterator<Item = io::Result<Frame>> {
    let mut new_session = false;
    reader.lines().enumerate().filter_map(move |(index, line)| {
        let parse = || -> io::Result<Option<Frame>> {
            let line = line?;
            let trimmed = line.trim();
            if trimmed == "# session" {
                new_session = true;
                return Ok(None);
            }
            if trimmed.is_empty()
                || trimmed.starts_with('#')
                || (index == 0 && trimmed == "us,x,y,jump")
            {
                return Ok(None);
            }
            let mut columns = trimmed.split(',').map(str::trim);
            let invalid = || {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Invalid dataset row {}", index + 1),
                )
            };
            let us = columns
                .next()
                .and_then(|value| value.parse().ok())
                .ok_or_else(invalid)?;
            let x = columns
                .next()
                .and_then(|value| value.parse().ok())
                .ok_or_else(invalid)?;
            let y = columns
                .next()
                .and_then(|value| value.parse().ok())
                .ok_or_else(invalid)?;
            let jump = match columns.next() {
                Some("0") => false,
                Some("1") => true,
                _ => return Err(invalid()),
            };
            if columns.next().is_some() {
                return Err(invalid());
            }
            Ok(Some(Frame {
                new_session: std::mem::take(&mut new_session),
                us,
                point: Point { x, y },
                jump,
            }))
        };
        parse().transpose()
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Evaluation {
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub missed: usize,
}

impl Evaluation {
    pub fn record(&mut self, expected: bool, rejected: bool) {
        match (expected, rejected) {
            (true, true) => self.tp += 1,
            (false, true) => self.fp += 1,
            (false, false) => self.tn += 1,
            (true, false) => self.missed += 1,
        }
    }

    pub fn precision(self) -> f64 {
        fraction(self.tp, self.tp + self.fp)
    }
    pub fn recall(self) -> f64 {
        fraction(self.tp, self.tp + self.missed)
    }
    pub fn false_positive_rate(self) -> f64 {
        fraction(self.fp, self.fp + self.tn)
    }
    pub fn false_negative_rate(self) -> f64 {
        fraction(self.missed, self.missed + self.tp)
    }
    pub fn f1(self) -> f64 {
        fraction(2 * self.tp, 2 * self.tp + self.fp + self.missed)
    }
}

fn fraction(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.
    } else {
        numerator as f64 / denominator as f64
    }
}

pub fn evaluate(frames: impl IntoIterator<Item = Frame>, config: &Config) -> Evaluation {
    let mut detector = Detector::default();
    let mut result = Evaluation::default();
    for frame in frames {
        if frame.new_session {
            detector.reset();
        }
        let event = detector.process(frame.point, frame.us, Mode::Protect, config);
        result.record(frame.jump, event.decision == Decision::Reject);
    }
    result
}
