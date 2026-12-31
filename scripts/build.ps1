[CmdletBinding()]
param(
    [ValidateSet('x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnullvm')]
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$OutputDirectory = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
Push-Location $root
try {
    if (-not $env:GPUI_FXC_PATH -and -not (Get-Command fxc.exe -ErrorAction SilentlyContinue)) {
        $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
        if (Test-Path $sdk) {
            $compiler = Get-ChildItem -Path $sdk -Directory | Sort-Object Name -Descending |
                ForEach-Object { Join-Path $_.FullName 'x64\fxc.exe' } |
                Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
            if ($compiler) { $env:GPUI_FXC_PATH = $compiler }
        }
    }
    cargo build --locked --workspace --exclude glide-setup --release --target $Target
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed ($LASTEXITCODE)." }
    $metadata = cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the Cargo target directory.' }
    $binary = Join-Path $metadata.target_directory "$Target\release\plexa-glide.exe"
    New-Item -Path $output -ItemType Directory -Force | Out-Null
    Copy-Item -LiteralPath $binary -Destination (Join-Path $output 'Plexa.Glide.exe') -Force
    Get-Item -LiteralPath (Join-Path $output 'Plexa.Glide.exe')
}
finally {
    Pop-Location
}
