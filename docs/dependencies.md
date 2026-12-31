# Dependency decisions

Plexa Glide targets Rust 1.101, Windows x64. Cargo.lock identifies the resolved versions. The release script enumerates production dependencies for the selected Windows target, gathers upstream license files and writes licenses/INDEX.txt. The following assessment covers technical compatibility and declared licenses.

| Library reviewed | Declared terms | Integration |
| --- | --- | --- |
| [hampel_filter 0.1.2](https://docs.rs/crate/hampel_filter/0.1.2/source/src/hampel.rs) | BSD-3-Clause or Apache-2.0 | Reviewed first. Rust 1.89 minimum. Efficient fixed buffers, but update includes the candidate and substitutes a median. No independent accepted-only commit. |
| [hampel 0.2.1](https://docs.rs/hampel/0.2.1/src/hampel/lib.rs.html) | MIT or Apache-2.0 | Fixed-size window. Inserts the current value before scoring and can return a replacement. |
| [nalgebra](https://docs.rs/nalgebra/0.34.2/nalgebra/) | Apache-2.0 | Fixed-size state and covariance, Cholesky solves. Version 0.34.2 declares Rust 1.87. |
| [arrayvec](https://docs.rs/arrayvec/) | MIT or Apache-2.0 | Inline accepted evidence ring. |
| [arc-swap](https://docs.rs/arc-swap/) | MIT or Apache-2.0 | Shared immutable configuration and display snapshots. |
| [crossbeam](https://docs.rs/crossbeam/) | MIT or Apache-2.0 | Use only [crossbeam-channel](https://docs.rs/crossbeam-channel/) for bounded FIFO and try_send. The umbrella crate would pull in unrelated components. |

Neither Hampel library is linked. Both can stream without waiting for future input, but a replacement-oriented update can learn a rejected fault. The native implementation exposes robust deviations, separate noise floors and a commit point shared by all detectors. It uses no heap allocation for its scratch storage.
