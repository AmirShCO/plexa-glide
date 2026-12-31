# Testing

## Protection test coverage

Run `cargo test --locked --release -p glide-engine --test protection_matrix` for the focused suite and `cargo test --locked --workspace --release` for the full suite. Windows-specific coverage requires a Windows target. The interactive tests are opt-in and need isolated settings and shortcuts.

| Area | Verification |
| --- | --- |
| Micro-jumps | 3,360 simulated decisions from 1–40 px, both signs and axes, seven rates and three delivery intervals. A stable path advances one pixel per report. This fixture covers 3,108 anomalies and 252 small corrections. |
| Controls | 14 feature mappings, 11 advanced control bounds, sensitivity input, per-axis disable, independent direction and micro-jump switches, all five profiles. |
| Large movement | Velocity, direction, teleport, cross-display and corner triggers, accelerating flicks, curves and normal display crossings. |
| Noise | Oscillation frequency, tiny monotonic motion, slow manual adjustments, surface decay, drift expiry, repeated faults, recovery and release. |
| Windows | Cursor revalidation, hook recovery, emergency shortcut, injected input, primary/middle/secondary drag bypass, raw buffering, device selection and unplug, telemetry overflow. |
| Application | Calibration stages and reset, settings and named profiles, startup options, tray, history retention and CSV, chart downsampling and numeric stability. |

The tests use deterministic sensor and cursor fixtures. They do not measure physical polling accuracy, sensor-specific failures or behavior inside every game. A direct application warp can only be observed after it happens. A real Windows sign-in, hot-plug of mixed-DPI displays and full guided calibration on physical devices remain hardware checks.

## Corner regression suite

Run `cargo test --locked --workspace --release` for all standard cases. The corner matrix tests 384 combinations of display, corner, inset, profile, timing and mode. The 150-pixel fixture previously missed all 384 cases. Protect now rejects all 192 simulated faults and Monitor reports the other 192. The separate fast-travel suite covers 30 off-axis teleports. Fourteen previously passed through. All 30 now trigger rejection. The allocation test replays 700 corner faults across seven rates.

Additional tests verify clean approaches, disabled controls, calibration, safety limits, dual-monitor classification, cursor audit, profile persistence, CSV and counters. These simulations do not establish real-world recall. Actual desktop jumps without a physical callback can only be reported after they happen, subject to sampling.

## Windows beta validation

The native release workspace suite passed 113 tests. Two opt-in probes passed for handler timing and hook recovery. The six-second recovery probe received no live motion, so it only verified registration and simulated recovery. No labeled physical fault capture was available.

An isolated QA copy used a distinct instance name, F23/F22 in place of G/M and temporary settings because a previous instance was running. Three runtime tests passed for conflicts, sign-in options, emergency disable, second launch, tray and shutdown. GPUI rendered all eight pages, resized from 1100 × 720 to 945.6 × 632 logical pixels, opened advanced controls, entered and cancelled calibration, switched to Strong and returned to Monitor. Render instrumentation verified page visits. Visual inspection of every setting, live chart behavior under sustained input, a full physical calibration and a real Windows sign-in remain manual checks.

For replay CSV, an explicit `# session` line begins a new independent track. A timestamp gap alone does not separate tracks. The advanced fixture contains five separately generated tracks. To evaluate a single stream, omit the separators and retain all labels. A relocation between two starting positions can then resemble a real teleport.

Run `cargo test --release -p glide-windows --lib windows_raw_registration -- --ignored --nocapture` on a Windows desktop. This opt-in test removes its own monitoring hook and supplies synthetic watchdog evidence, then receives live events for six seconds. Its offline diagnostic adds a 750-pixel fault to temporary relative movement segments. It never injects those faults into Windows or saves the relative samples. Real faults need separate ground truth.

## Telemetry saturation

The native Windows test `chart_backlog_preserves_a_real_detector_decision_and_resumes_after_drain` holds the consumer idle for 8,000 synthetic ordinary movements and then a sideways jump in Monitor Only. It checks the hook counters, drop total, both history views, maximum displacement and subsequent ordinary publication. The reserve test fills all 2,176 slots, verifies that the next report drops, then clears history with a detection still pending. The pending report cannot restore cleared rows.

## Investigating a missed jump

The closely delivered input tests use 1,000, 2,000, 4,000 and 8,000 nominal reports per second with 8 microseconds between reports within each pair. Both repeated positions and one-pixel forward steps precede a 26-pixel lateral error on a normally timed report. A separate Windows handler test checks that a 1,200-pixel displacement within 8 microseconds reaches Recent detections as a fail-open event. No physical device is used by these tests.

In Event History, pause the live list immediately after the jump and select the row. Sort by distance to locate large movements. The detail panel includes the observed hook event rate, interval, movement state, prediction error and decision reasons. A rate of zero can occur during the first incomplete measurement window. The live list holds 2,048 reports and up to 128 older detected anomalies. A missed jump can expire with the ordinary reports. Overview separately retains the last four detected anomalies.

For a **Fail open** decision, the reason distinguishes a new baseline, inactivity, an invalid interval, burst recovery, cursor desynchronization, a safety bypass or a numeric failure. Cursor desynchronization means the hook could not verify the position against its accepted baseline. A safety bypass can occur if protection changes while an event is being processed. The original anomaly evidence remains available alongside the bypass reason.

Export visible CSV writes only the selected view on explicit request. Its first eight fields retain the original order. Additional fields identify the anomaly, affected axis, movement state, interval, prediction error, observed report rate and processing time. This diagnostic export contains relative movement data. The simulator uses a separate labelled input format.

The history regression feeds 80,000 ordinary movements after a detection and checks the four-row Overview queue independently from the rolling detail table. Explicit Clear empties both. The variable-rate regression uses alternating intervals at 60, 90, 100, 125, 250, 500, 1,000, 2,000, 4,000 and 8,000 Hz. It checks a two-pixel correction and isolated 19, 56, 180, 500 and 1,850 pixel sideways errors. A separate case repeats each coordinate across eight 125 µs reports.

The gaming-rate replay uses 1,000, 2,000, 4,000 and 8,000 reports per second. It exercises one- and two-pixel steps, an abrupt perpendicular error with no forward component, a simultaneous forward and sideways error, and a two-pixel correction. Physical mouse polling and Windows report delivery can differ. Verify with each mouse's configured polling rate and the observed event rate on Overview.

For the Protection sensitivity slider, drag from Stronger toward Lighter and verify that the displayed score follows the thumb. Release inside and outside the track, and check that the Custom profile receives the released value. Verify that Escape cancels a drag. With the slider focused, Left and Right adjust by 0.01, Home selects 0.65, and End selects 0.98. Tab moves focus onward. Reopen the application and verify that the applied Custom value persists.

## Automated checks

Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --workspace --release`, and `cargo bench --workspace`. The Windows test script also runs the simulator with `-Bench`.

The native hook handler unit test supplies deterministic timestamps and both Windows injected-movement flags. It verifies pass-through, exclusion from telemetry and observed totals, and a fresh detector baseline on the following movement. It runs without moving the desktop cursor or registering a second hook. Actual Windows input delivery requires an interactive check.

Run `cargo run --release -p glide-simulator -- tests/datasets/vertical-jump.csv` to replay a labelled fixture. Its header is `us,x,y,jump`. Timestamp values are monotonically increasing microseconds from capture start. Coordinates are signed screen pixels. Set the label to 1 for a sensor jump and 0 for legitimate input. The simulator can also generate deterministic, labelled motion at seven nominal rates. Charts and tests use generated input only when explicitly run as simulator or test code.

Replay `tests/datasets/advanced-movement.csv` separately for signed 5–30 px tracking errors, 500–4,900 px teleports, slow motion, smooth curves, and accelerating flicks. The engine tests exercise negative coordinates, horizontal and vertical display seams, simulated geometry replacement, corner evidence, drag-independent detector controls, and bounded burst recovery. The isolated Windows registry test writes only a temporary test key. It covers Unicode and spaces, changing the executable path, idempotent removal, and preserving a neighboring value.

The ignored Windows runtime tests require an interactive desktop, free Plexa shortcuts, and no running Plexa Glide instance. In the shell that runs the tests, point `LOCALAPPDATA` to a new temporary directory and set `PLEXA_GLIDE_TEST_INSTANCE=1`. Then run `cargo test -p glide-windows --test windows_runtime -- --ignored --test-threads=1`. The tests verify the emergency shortcut and a shortcut collision, hook and tray registration, duplicate-instance routing, sign-in protection eligibility, and the emergency latch after a duplicate `--disable-protection` request. Use a separate shell or restore the original environment afterward.

## Windows verification cases

During ordinary use of the earlier LLVM-MinGW beta on the Windows 11 host, persisted lifetime counters advanced from zero to six recorded suppressions. This confirms that the running hook reached the suppression accounting path. No labelled physical-motion trace or independent cursor measurement was collected for those events, so the count does not establish that each suppressed event was a sensor fault.

- Launch a clean profile. Confirm Monitor Only, tray icon, and all shortcut registrations.
- Move the physical mouse across a normal surface. Confirm measurements and event history update. Use a faulty surface and compare movement with protection disabled and enabled. Confirm rejected and accepted movement against the actual cursor.
- Try the emergency shortcut repeatedly, including while the tray menu is open and the window is hidden. Verify protection cannot activate if another application has registered the emergency shortcut first.
- Verify normal clicks, vertical and horizontal scrolling, injected movement, slow tracking, sudden intentional flicks, fast sweeps, and rapid reversals.
- Move across mixed-DPI monitors with negative screen coordinates. Test monitor unplug, lock and unlock, suspend and resume, remote session transitions, resize and snapping.
- Pause and resume charts. Verify the four ranges, hover inspection, the virtual event table, filtering, and diagnostic export. Complete, cancel, and retry calibration.
- Relaunch with the original window visible, minimized, and hidden. Confirm the existing window restores and only one hook remains installed. Exit through the tray.
- On a disposable Windows user profile, enable sign-in launch in the app, verify the Run entry, and sign out and back in. Exercise minimized startup, the delay, notification, profile behavior, and opt-in protection. Move the application, update the stored path from Settings, and repeat. Disable the entry from Windows Startup Apps, confirm the app shows the disabled state, then remove the entry from Plexa Glide.
- Launch the archive on a clean Windows 11 machine without Rust or Visual Studio. Check runtime imports and measure idle and active memory and CPU separately from replay benchmarks.

Screen coordinates are not raw sensor counts. Windows Raw Input applications and games need their own tests. Report physical suppression and recovery separately from simulated or injected input.
