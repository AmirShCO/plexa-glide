use glide_engine::{Decision, Detector, Mode, Profile};
use glide_simulator::{Evaluation, Frame, RATES, evaluate, read_csv, synthetic};
use std::{
    hint::black_box,
    io::{self, BufReader},
    time::Instant,
};

fn main() -> io::Result<()> {
    if let Some(path) = std::env::args_os().nth(1) {
        let frames =
            read_csv(BufReader::new(std::fs::File::open(path)?)).collect::<io::Result<Vec<_>>>()?;
        for profile in [
            Profile::Light,
            Profile::Balanced,
            Profile::Strong,
            Profile::Adaptive,
        ] {
            print_report(
                profile.name(),
                evaluate(frames.iter().copied(), &profile.config()),
            );
        }
        return Ok(());
    }
    println!("Simulated rate | avg ns | p50 ns | p95 ns | p99 ns | max ns");
    for rate in RATES {
        let frames: Vec<_> = synthetic(rate, 16).collect();
        let mut times = vec![0; frames.len()];
        let mut detector = Detector::default();
        let config = Profile::Balanced.config();
        for (slot, Frame { us, point, .. }) in times.iter_mut().zip(frames.iter().copied()) {
            let start = Instant::now();
            let result = detector.process(black_box(point), black_box(us), Mode::Protect, &config);
            *slot = start.elapsed().as_nanos();
            black_box(result.decision == Decision::Reject);
        }
        let average = times.iter().sum::<u128>() / times.len() as u128;
        times.sort_unstable();
        let n = times.len() - 1;
        println!(
            "{rate:>14}  {average:>8}  {:>8}  {:>8}  {:>8}  {:>8}",
            times[n / 2],
            times[n * 95 / 100],
            times[n * 99 / 100],
            times[n]
        );
        for profile in [
            Profile::Light,
            Profile::Balanced,
            Profile::Strong,
            Profile::Adaptive,
        ] {
            print_report(
                profile.name(),
                evaluate(frames.iter().copied(), &profile.config()),
            );
        }
    }
    Ok(())
}

fn print_report(name: &str, report: Evaluation) {
    println!(
        "  {name:<8} TP={} FP={} TN={} FN={}  precision={:.3} recall={:.3} FPR={:.6} FNR={:.3} F1={:.3}",
        report.tp,
        report.fp,
        report.tn,
        report.missed,
        report.precision(),
        report.recall(),
        report.false_positive_rate(),
        report.false_negative_rate(),
        report.f1()
    );
}
