# Build from source

Use Windows 11, Rustup, Visual Studio Build Tools with C++ x64, and the Windows SDK. Ensure the developer shell can find the MSVC linker and resource compiler. Set `GPUI_FXC_PATH` to the SDK's x64 `fxc.exe` if it is outside PATH and the default SDK location.

```powershell
.\scripts\test.ps1 -Bench
.\scripts\release.ps1
```

The workspace pins Rust 1.101.0 and GPUI 0.2.2. The release script defaults to `x86_64-pc-windows-msvc`. With an LLVM-MinGW-based Rust host and target, pass `-Target x86_64-pc-windows-gnullvm` and configure the matching linker, C compiler, and resource compiler.

Build and release both accept `-OutputDirectory .\dist\next` to stage fresh artifacts while an earlier executable is running.

## Windows Setup

The release script also produces `Plexa.Glide.Setup.exe`. Run the release script to package the payload. A plain Cargo build of `glide-setup` has no embedded application and refuses to install. The release script verifies the embedded executable and notices with `scripts/test-setup.ps1`.

Setup installs for the current Windows user under `%LOCALAPPDATA%\Programs\Plexa Glide`. Exit the portable copy from the tray first. If you previously enabled sign-in for a portable copy, choose **Use this executable at sign-in** in the installed app. Run Setup again to reinstall. Remove it through **Settings → Apps → Installed apps**. Settings and saved profiles are retained.

The Windows tests use temporary directories, Start menu and desktop shortcut fixtures, and separate registry keys. Run `cargo test --locked --release -p glide-setup` to exercise installation, rollback, repair and removal.

### Signing the installer

Local builds are unsigned. For release builds, sign the finished `Plexa.Glide.Setup.exe` with the intended code-signing certificate after packaging, then rerun `scripts/test-setup.ps1 -OutputDirectory .\dist`. Generate the public checksums **after** signing. Rebuilding replaces the signed output.

The v0.1.0-beta Setup asset uses a self-signed certificate named **Plexa Glide Beta**. Its SHA-256 certificate fingerprint is `B6E3D0FC98166B4787FB24837BD5AAB8668425840D432C7EDF90023CCE91931F`. The time stamp establishes the signing time. Publisher identity has no independent certification.

## Replay

For portable validation, run `cargo test --workspace` and `cargo run --release -p glide-simulator`. The simulator also accepts a labelled CSV path. See [testing](testing.md) and [performance](performance.md) for the validation scope.
