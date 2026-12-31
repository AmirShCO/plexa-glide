use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use glide_engine::{Detector, Mode, Profile};
use glide_simulator::{RATES, synthetic};
use std::{hint::black_box, time::Duration};

fn detector(c: &mut Criterion) {
    let mut group = c.benchmark_group("algorithm_replay");
    group.throughput(Throughput::Elements(1));
    group
        .measurement_time(Duration::from_secs(2))
        .warm_up_time(Duration::from_secs(1))
        .sample_size(30);
    for rate in RATES {
        let frames: Vec<_> = synthetic(rate, 4).collect();
        let config = Profile::Balanced.config();
        let mut state = Detector::default();
        let mut index = 0;
        group.bench_function(BenchmarkId::from_parameter(rate), |b| {
            b.iter(|| {
                let frame = frames[index];
                let result = state.process(
                    black_box(frame.point),
                    black_box(frame.us),
                    Mode::Protect,
                    &config,
                );
                index += 1;
                if index == frames.len() {
                    index = 0;
                }
                black_box(result)
            });
        });
    }
    group.finish();
}

criterion_group!(benches, detector);
criterion_main!(benches);
