# Architecture

When the telemetry queue is idle in Monitor or Protect, the worker samples the visible cursor after a 16 ms receive timeout. It records movement of at least 256 pixels (96 pixels at a qualifying display corner), subject to the configured displacement floor, only across unchanged physical callback counts and safety generations. Gaps over 100 ms, invalid samples and cleared intervals reset the comparison. These observed relocations go to Event History and a separate session counter. They cannot reject input and are excluded from calibration and physical suppression totals. The worker does not adjust the cursor or write absolute cursor samples to disk.

A dedicated message-only window on glide-raw registers mouse-only Raw Input with device notifications. It reads the current WM_INPUT via GetRawInputData and drains up to four additional 64-report batches via GetRawInputBuffer before returning to the message loop. This follows [the Windows ordering rules](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-raw-input). The reader uses x64 mouse records, bounds its work and dispatches the original message for cleanup. Relative and absolute streams have separate origins and units. Device records are bounded to 16 active entries. No raw coordinates are written by default. The hook never waits for the raw thread. If raw movement accompanies changing cursor positions for eight successive checks with no callback progress, the owner receives a reinstall request. It checks the counter again before acting. A five-second cooldown prevents restart loops. This does not diagnose a fully hung desktop or simultaneous loss of both input streams.

Crossbeam's bounded channel carries telemetry. The hook reads ArcSwap snapshots. The predictor stores a fixed ArrayVec of accepted observations and a scratch array. See [dependency review](dependencies.md).

Plexa Glide is a Rust 2024 workspace. The Windows application uses Zed's published GPUI 0.2.2 and the Direct3D Windows backend. Plexa Glide uses direct GPUI components with its own colors, sidebar, charts, and controls.

| Crate | Responsibility |
| --- | --- |
| glide-core | Fixed motion ring, vector calculations, median and MAD |
| glide-engine | Decision state machine, validated profiles, and bounded calibration |
| glide-windows | Mouse callback, emergency control, tray, window events, bounded aggregation |
| glide-settings | Versioned configuration, named profiles, atomic JSON replacement, aggregate totals |
| glide-charts | 100 ms buckets, extrema-preserving downsampling, bounded in-memory event history |
| glide-ui | GPUI sidebar, title bar, controls, vector charts, history, and configuration workflows |
| glide-simulator | Labelled CSV, deterministic replay, classification metrics, and benchmarks |

GPUI runs on the application thread. A dedicated Win32 message loop owns the hook, detector, and short-term motion state. A second Win32 loop handles global shortcuts independently. The shell icon and its synchronous context menu live on a separate thread, so leaving the menu open does not block the emergency shortcut. A worker consumes a bounded sample queue and coalesces changes sent to GPUI. A settings writer handles persistence separately.

The callback snapshots validated configuration through ArcSwap and reads an atomic safety ticket. Changes in modes, configuration, or desktop state invalidate decisions computed using an earlier ticket. One bounded FIFO preserves capture order. Once 2,048 reports are pending, only anomalies can enter the remaining 128 slots. When all 2,176 slots are full, even an anomaly can lose its detail row. The hook increments its detection and suppression counters independently and counts every dropped report. A background worker updates telemetry and stores aggregate totals. No file operations run in a Windows input callback.

Windows signals display, session, and power transitions to the tray host. GPUI renders from the engine snapshot while visible. Closing a window hides it when a tray icon is available. The named per-session mutex and a private restore message route a second launch to the existing window.

See the [Argus source](https://github.com/Ray-lea/Argus/tree/39b9ab15d88474203ed2442c5b91c5293504d6df) and [GPUI 0.2.2](https://docs.rs/gpui/0.2.2/gpui/).
