# Changelog

## [0.1.0-beta](https://github.com/AmirShCO/plexa-glide/releases/tag/v0.1.0-beta)

First public beta for Windows 11 x64.

The release now includes a per-user Windows installer alongside the original portable ZIP. Setup provides Start menu integration, an optional desktop shortcut, reinstallation and removal through Windows Settings.

- Detect sudden cursor teleports, corner jumps, cross-monitor anomalies and small sideways tracking errors.
- Preview detections in Monitor Only or enable desktop protection with a separate emergency shortcut.
- Inspect Raw Input reports by device, compare live movement graphs and export event details to CSV.
- Calibrate against normal movement and a problem surface, then save named profiles.
- Run in the system tray with optional sign-in launch and automatic protection.

### Known limitations

Some applications move the cursor directly or process raw reports independently. These movements can escape desktop protection. Intentional flicks can resemble tracking faults. See [validation coverage](docs/testing.md) for the remaining hardware checks.
