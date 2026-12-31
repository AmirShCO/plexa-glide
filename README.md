<p align="center"><img src="assets/branding/mark.svg" width="64" alt=""></p>
<h1 align="center">Plexa Glide</h1>
<p align="center"><strong>Mouse jump detection and cursor protection for Windows 11</strong></p>
<p align="center">
  <a href="https://github.com/AmirShCO/plexa-glide/releases/download/v0.1.0-beta/Plexa.Glide.Setup.exe"><strong>Download Windows x64 Setup</strong></a> ·
  <a href="https://github.com/AmirShCO/plexa-glide/releases/download/v0.1.0-beta/Plexa-Glide-v0.1.0-beta-win-x64.zip">Portable ZIP</a> ·
  <a href="https://github.com/AmirShCO/plexa-glide/releases/tag/v0.1.0-beta">Release notes &amp; checksum</a> ·
  <a href="#troubleshooting">Troubleshooting</a>
</p>

Does your mouse cursor suddenly jump to a corner, skip a few pixels while you aim, or teleport to a second monitor? Plexa Glide records suspicious movement, shows what triggered each detection, and can block likely tracking errors on the Windows desktop.

![Overview showing the Adaptive profile, jump counters and observed versus predicted cursor velocity](docs/screenshots/overview.png)

## Get started

Choose either package for Windows 11 x64. Both contain the same application and share your saved profiles. Administrator access is normally unnecessary.

| Package | How to run it |
| --- | --- |
| [Windows Setup](https://github.com/AmirShCO/plexa-glide/releases/download/v0.1.0-beta/Plexa.Glide.Setup.exe) | Exit any running copy from the tray, open **Plexa.Glide.Setup.exe** and choose **Install**. Setup adds a Start menu entry and an optional desktop shortcut for your account. |
| [Portable ZIP](https://github.com/AmirShCO/plexa-glide/releases/download/v0.1.0-beta/Plexa-Glide-v0.1.0-beta-win-x64.zip) | Extract the archive and run **Plexa.Glide.exe** from the folder of your choice. |

**Beta signing notice.** Setup has a timestamped, self-signed Authenticode signature. Windows does not automatically trust this publisher and may show a warning. The application inside both packages is unsigned. Compare the download's SHA-256 hash with [SHA256SUMS.txt](https://github.com/AmirShCO/plexa-glide/releases/download/v0.1.0-beta/SHA256SUMS.txt) before running it.

<details>
<summary>Preview Setup, switch from portable or uninstall</summary>

![Plexa Glide Setup showing the per-user installation folder and optional desktop shortcut](docs/screenshots/setup.png)

Setup installs to `%LOCALAPPDATA%\Programs\Plexa Glide`. If your portable copy launches at sign-in, choose **Settings → Startup & Background → Use this executable at sign-in** in the installed app.

Run Setup again to reinstall. To uninstall, exit from the tray and use **Windows Settings → Apps → Installed apps → Plexa Glide**. Your settings and profiles stay on the computer.

</details>

### First run

1. Start with **Adaptive** in **Monitor Only**. Try the movement that usually causes the jump. Check **Event History** to see what the detector flagged. In this mode every movement passes through.
2. Choose **Enable protection** on Overview to let Plexa Glide suppress suspicious movement. Try a few deliberate flicks and normal monitor crossings before leaving it on.

**Press Ctrl + Alt + Shift + G to disable protection immediately.** Use Ctrl + Alt + G to toggle protection or Ctrl + Alt + M to return to Monitor Only. Closing the window hides it when the tray icon is available. To quit, choose Exit from the tray.

## Cursor protection

| What you notice | What to check |
| --- | --- |
| The pointer jumps to the edge or corner of the screen | Teleport protection checks the landing point against recent motion and display boundaries. |
| A slow, straight movement veers sideways | Micro-jump detection looks for small deviations during steady movement. Button-held drags can bypass protection. |
| The cursor skips vertically or horizontally | Axis, direction and velocity checks help distinguish a spike from a deliberate turn. |
| Fast flicks trigger false alarms | Try **Conservative** or calibrate a **Custom** profile using your usual flick speed. |
| Tracking gets jittery on one mouse pad | Compare surface stability and raw outliers, then include that surface in calibration. |

Open **Protection → Show Advanced Detection** to adjust individual checks. Choose **Conservative**, **Balanced**, **Strong**, **Adaptive** or **Custom**. The emergency shortcut and the desktop mouse hook must both be available before protection can turn on.

<details>
<summary>View advanced protection settings</summary>

![Protection page with individual teleport, micro-jump, axis and direction controls](docs/screenshots/protection.png)

</details>

## Raw Input and high-polling-rate mice

**Performance → Mouse diagnostics** shows reports for each mouse, measured motion rate, report intervals and raw sensor outliers. Compare these with the desktop velocity graph when a jump occurs. The observed rate can differ from the polling rate configured in your mouse software.

![Performance page showing live cursor velocity, processing time, dropped telemetry and per-device Raw Input diagnostics](docs/screenshots/performance.png)

Plexa Glide uses Windows Raw Input for device measurements and additional direction evidence. A low-level mouse hook handles desktop suppression. Games that read raw movement directly can still receive the original input. The [replay tests](docs/performance.md) cover simulated rates from 125 to 8,000 Hz. Physical mouse and driver combinations vary.

## Calibrate for your mouse and surface

Use one mouse at a time. Follow the slow, normal, fast and direction-change steps in **Calibration**. If the problem happens on a particular surface, select **Include problem surface**. Apply the result to **Custom**, save a named profile and select it under **Profiles**. [Calibration guide](docs/calibration.md)

<details>
<summary>View the guided calibration steps</summary>

![Calibration page showing mouse selection, the optional problem surface and four timed movement stages](docs/screenshots/calibration.png)

</details>

## Troubleshooting

- **A jump was detected but still happened.** Check the operating mode, then look at **Performance → Anomalies passed through**. Plexa Glide allows movement when it cannot verify the cursor position or reaches a recovery limit.
- **The pointer teleported with no detection.** Look for **Cursor relocation** in Event History and check **Dropped telemetry**. An app can reposition the pointer without a physical mouse report. Sampling can miss a short relocation or record it only after it happened.
- **Normal movement gets blocked.** Return to Monitor Only, review the event reason and try Conservative. A deliberate flick can look like a sensor fault.

[More diagnostics and startup options](docs/usage.md) · [Report a missed jump or false positive](https://github.com/AmirShCO/plexa-glide/issues/new?template=tracking.yml)

## Privacy and startup

Plexa Glide works offline. Preferences, profiles and aggregate counters stay in `%LOCALAPPDATA%\Plexa\Glide`. Recent motion history stays in bounded memory. CSV exports contain relative timing, movement deltas and classifications. Review exports before posting them publicly.

Sign-in launch and automatic protection are opt-in under **Settings → Startup & Background**.

## Development

The Windows app uses Rust and GPUI. The detector and replay simulator can run independently of the desktop interface.

```powershell
cargo test --locked --workspace --release
cargo run --locked --release -p glide-simulator
.\scripts\release.ps1
```

[Build prerequisites](docs/building.md) · [Architecture](docs/architecture.md) · [Detection algorithm](docs/algorithm.md) · [Testing](docs/testing.md) · [Dependencies](docs/dependencies.md) · [Third-party notices](THIRD-PARTY-NOTICES.md) · [Changelog](CHANGELOG.md)
