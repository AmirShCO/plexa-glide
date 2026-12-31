# Plexa Glide development checklist

- [x] Validate accepted-only causal prediction, allocation-free replay, lost-hook recovery and explicit session boundaries.
- [x] Exercise all eight GPUI pages, resize, calibration entry and cancellation, and profile switching in an isolated QA build.

- [x] Build and launch a native GPUI window.
- [x] Test portable motion statistics, scoring, and fail-open behavior.
- [x] Measure deterministic replay accuracy, allocation count, and algorithm latency.
- [x] Implement the Windows hook, separate hotkeys, tray, and single-instance routing.
- [x] Integrate live views, calibration, profiles, and persistence.
- [x] Verify closing to tray, restoring on relaunch, and the responding GPUI window on Windows 11.
- [x] Complete portable and native Windows automated workspace checks.
- [x] Integrate micro-jumps, display-aware scoring, adaptive tracking, and advanced GPUI controls.
- [x] Add per-user sign-in registration, startup preferences, and fail-open recovery.
- [x] Exercise the Windows emergency shortcut, duplicate sign-in controls, and minimized GPUI startup with isolated settings.
- [x] Measure native movement handler latency through queue publication with synthetic Windows reports at seven rates.
- [ ] Verify real sign-in launch and Windows Startup Apps toggling without changing the main account's startup configuration.
- [ ] Verify the detector on real mixed-DPI displays, including display removal and reconnection during input.
- [ ] Validate physical mouse suppression and flick handling on a fault-prone surface.
- [ ] Complete interactive QA for calibration, DPI, snapping, and Raw Input contexts.
- [ ] Verify the archive on a clean Windows machine.
