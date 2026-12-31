# Desktop controls and diagnostics

## Access and cursor relocations

Run normally on the interactive Windows desktop. The manifest uses asInvoker. Elevation is not required for typical desktop monitoring. A different input desktop, an application using its own input stream or a program that moves the pointer directly can fall outside desktop protection.

When physical reports stop, Performance counts large cursor relocations separately. Search Event History for “Cursor relocation”. A matching “Injected input” reason means Windows flagged injected input during that sampling interval. It does not identify the source application. These are observations only. Fast movements between samples can be missed.

## Checking missed jumps

In Performance, “Anomalies passed through” counts fail-open anomalies processed by the statistics worker in this session. Cursor mismatch means the cursor moved too far from the expected origin or could not be verified. Recovery means the safety limit was reached. Other includes safety bypasses. These counters exclude Monitor Only observations and cannot count jumps the detector never flagged. Check Dropped telemetry for missing reports.

## Advanced tracking

Raw Input runs independently of tray actions. Performance → Mouse diagnostics shows buffered reports and sideways sensor outliers for each mouse. Every profile with intelligent and directional detection enabled can use a fresh raw heading to corroborate a sharp sideways break on the desktop. Look for “Raw Input heading” in Event History. Windows desktop suppression still uses the low-level hook. The utility does not filter another application's raw input stream.

Performance → Mouse diagnostics reports separate motion rates, driver rates when available, sensor-count outliers, interval estimates and hook recoveries. To estimate DPI for a relative mouse, measure a straight two-inch sweep over five seconds. Windows can deliver fewer background reports than the sensor produces.

Calibration lets you choose a mouse and add a ten-second problem-surface stage. Apply to Custom and save a named profile. Select it explicitly on the Profiles page. The desktop hook has a shared coordinate space and cannot identify each mouse with certainty. Use one mouse at a time during calibration. The filter never waits for a matching raw report.

Event History shows statistical evidence for individual decisions. The score is heuristic. A high innovation or surface change alone never authorizes a rejection. See [detection](algorithm.md), [calibration](calibration.md) and [dependencies](dependencies.md).

Plexa Glide is a native Windows 11 utility that detects sudden cursor jumps, small tracking errors, and suspicious movement across displays. First launch uses the Adaptive profile in Monitor Only. Enable protection from Overview or the tray when you want the app to suppress high-evidence events.

## Run

Extract the Windows x64 archive and open **Plexa.Glide.exe**. The close button hides the window when the tray icon is available. Use the tray to reopen or exit. A second manual launch restores the existing window.

| Shortcut | Action |
| --- | --- |
| Ctrl + Alt + G | Toggle protection |
| Ctrl + Alt + Shift + G | Emergency disable |
| Ctrl + Alt + M | Monitor Only |

Blocking requires a registered emergency shortcut and an installed mouse hook. Emergency disable takes effect on a separate Windows thread. Plexa Glide forwards button, wheel, injected, unclassified, and ordinary movement events. The detector evaluates screen-coordinate motion and has limited information about a mouse's physical sensor. An isolated deliberate flick can resemble a faulty reading.

**Protection → Advanced Detection** controls individual detectors, flick protection, jitter reduction, and micro-jump bounds. Overview shows movement state, tracking stability, and recent anomalies. Performance plots measured motion and surface stability over time. The surface score estimates observed tracking behavior.

**Settings → Startup & Background** controls per-user Windows sign-in launch, tray startup, automatic protection, profile restoration, the optional notification, and a startup delay. Sign-in launch and automatic protection are opt-in. When moving the portable executable, open it from the new location and use **Use this executable at sign-in**. If Windows Startup Apps disabled the entry, re-enable it there to resume sign-in launch. Windows controls when it launches registered apps. [Microsoft Run key documentation](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys)

| Command-line argument | Behavior |
| --- | --- |
| `--autostart` | Apply the sign-in preferences |
| `--minimized` | Open in the tray |
| `--monitor-only` | Use Monitor Only, including when another copy is running |
| `--disable-protection` | Bypass filtering and request emergency disable from an existing instance |

The app works offline. It stores preferences, named calibration profiles, and aggregate counters in `%LOCALAPPDATA%\Plexa\Glide`. Live history expires from bounded memory. CSV export includes relative time, motion deltas, and classification results.
