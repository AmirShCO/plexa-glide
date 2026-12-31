# Performance

Measurements were taken on an Intel Core i5-14600KF with Windows 11 build 26300, using Rust 1.101.0. The native release used the LLVM-MinGW x64 target. The portable Criterion run used Ubuntu 24.04 under WSL2. The release configuration enables Thin LTO, one codegen unit, and strips linker symbols.

## Windows handler replay

The native release test calls the same Windows movement handler that runs inside the low-level hook. Each rate used a smooth two-axis trajectory, 1,000 warm-up reports and 32,000 timed reports. Measurements include the safety checks, configuration and display snapshot reads, detector, counters, and non-blocking queue publication. The test drains the queue outside each timed call. It uses synthetic timestamps and an empty display cache. All reports passed through without anomaly flags. These measurements exclude OS input delivery, the outer callback, the next hook in the chain, and the cursor validation specific to tentative rejections.

| Simulated Hz | Mean µs | Median µs | P95 µs | P99 µs | Max µs |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 125 | 2.662 | 2.5 | 3.1 | 4.3 | 204.7 |
| 250 | 2.481 | 2.4 | 2.9 | 3.2 | 148.5 |
| 500 | 2.246 | 2.3 | 2.7 | 3 | 205.4 |
| 1000 | 1.345 | 0.7 | 2.5 | 2.8 | 223.4 |
| 2000 | 0.384 | 0.4 | 0.4 | 0.7 | 78 |
| 4000 | 0.354 | 0.3 | 0.4 | 0.7 | 134.6 |
| 8000 | 0.344 | 0.3 | 0.4 | 0.4 | 187.2 |

Reproduce on Windows with `cargo test --locked --release -p glide-windows --lib measure_native_handler -- --ignored --nocapture`. The maximum includes any scheduling interruptions during a timed call.

At 8,000 Hz the longest measured call exceeded the 125 µs report interval. The detector replay allocation test counted zero allocations.

## Synthetic detection accuracy

Adaptive and Balanced each detected 238 of 238 synthetic faults in 254,000 reports, with zero false positives or misses. Precision, recall and F1 were 1.000. This gives zero observed false positives per hour over only 112 synthetic seconds. Conservative missed two at 125 Hz. The vertical fixture passed for all profiles.

On the advanced fixture with five independent tracks, Adaptive and Balanced each scored 12 TP, 256 TN, 0 FP and 0 FN. Removing the four session markers without changing coordinates, timestamps or labels gave 12 TP, 252 TN, 4 FP and 0 FN (precision 0.750, recall 1.000, F1 0.857). An unexplained relocation after inactivity can resemble a teleport. These data cannot establish accuracy for a particular physical mouse.

## History retention

Overview keeps the four most recent anomalies in an independent in-memory queue. Event History retains the latest 2,048 reports plus up to 128 older anomalies. Each anomaly moves to the archive only when its report leaves the live queue, so identical timestamps are safe. Clearing Event History clears all three queues and excludes pending samples captured before the clear action. Exiting discards the queues.

## Reproduce

```text
cargo bench --workspace
cargo run --release -p glide-simulator
cargo run --release -p glide-simulator -- tests/datasets/vertical-jump.csv
cargo run --release -p glide-simulator -- tests/datasets/advanced-movement.csv
cargo test -p glide-simulator --test replay detector_allocates_nothing_during_replay
```
