# Build from source

Use Windows 11, Rustup, Visual Studio Build Tools with C++ x64, and the Windows SDK. Ensure the developer shell can find the MSVC linker and resource compiler. Set `GPUI_FXC_PATH` to the SDK's x64 `fxc.exe` if it is outside PATH and the default SDK location.

```powershell
.\scripts\test.ps1 -Bench
.\scripts\release.ps1
```

The workspace pins Rust 1.101.0 and GPUI 0.2.2. The release script defaults to `x86_64-pc-windows-msvc`. With an LLVM-MinGW-based Rust host and target, pass `-Target x86_64-pc-windows-gnullvm` and configure the matching linker, C compiler, and resource compiler.

Build and release both accept `-OutputDirectory .\dist\next` to stage fresh artifacts while an earlier executable is running.

For portable validation, run `cargo test --workspace` and `cargo run --release -p glide-simulator`. The simulator also accepts a labelled CSV path. See [testing](testing.md) and [performance](performance.md) for the validation scope.
