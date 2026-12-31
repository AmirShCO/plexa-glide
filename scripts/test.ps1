[CmdletBinding()]
param([switch]$Bench)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw 'Formatting check failed.' }
    cargo check --locked --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { throw 'Workspace check failed.' }
    cargo clippy --locked --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Clippy failed.' }
    cargo test --locked --workspace
    if ($LASTEXITCODE -ne 0) { throw 'Workspace tests failed.' }
    if ($Bench) {
        cargo bench --locked --workspace
        if ($LASTEXITCODE -ne 0) { throw 'Benchmarks failed.' }
        cargo run --locked --release -p glide-simulator
        if ($LASTEXITCODE -ne 0) { throw 'Simulator failed.' }
    }
}
finally {
    Pop-Location
}
