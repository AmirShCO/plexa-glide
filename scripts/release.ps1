[CmdletBinding()]
param(
    [ValidateSet('x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnullvm')]
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$OutputDirectory = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dist = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
& (Join-Path $PSScriptRoot 'build.ps1') -Target $Target -OutputDirectory $dist
$staging = Join-Path $dist "Plexa-Glide-v0.1.0-beta-win-x64"
if (Test-Path -LiteralPath $staging) {
    $staging = Join-Path $dist ("stage-" + [guid]::NewGuid().ToString('N'))
}
New-Item -Path $staging -ItemType Directory -Force | Out-Null
Copy-Item -LiteralPath @(
    (Join-Path $dist 'Plexa.Glide.exe'),
    (Join-Path $root 'README.md'),
    (Join-Path $root 'CHANGELOG.md'),
    (Join-Path $root 'THIRD-PARTY-NOTICES.md')
) -Destination $staging -Force
Copy-Item -LiteralPath (Join-Path $root 'docs') -Destination $staging -Recurse -Force
$branding = Join-Path $staging 'assets\branding'
New-Item -Path $branding -ItemType Directory -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $root 'assets\branding\mark.svg') -Destination $branding
Set-Content -LiteralPath (Join-Path $staging 'BUILD-TARGET.txt') -Value $Target -Encoding utf8
$manifest = Join-Path $root 'Cargo.toml'
$metadata = cargo metadata --locked --format-version 1 --manifest-path $manifest --filter-platform $Target | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Could not read dependency license metadata.' }
$packages = @{}
$nodes = @{}
foreach ($package in $metadata.packages) { $packages[$package.id] = $package }
foreach ($node in $metadata.resolve.nodes) { $nodes[$node.id] = $node }
$entry = $metadata.packages | Where-Object { $_.name -eq 'plexa-glide' } | Select-Object -First 1
$pending = [Collections.Generic.Queue[string]]::new()
$visited = [Collections.Generic.HashSet[string]]::new()
$pending.Enqueue($entry.id)
$installer = $metadata.packages | Where-Object { $_.name -eq 'glide-setup' } | Select-Object -First 1
$pending.Enqueue($installer.id)
$licenses = Join-Path $staging 'licenses'
New-Item -Path $licenses -ItemType Directory -Force | Out-Null
$index = [Collections.Generic.List[string]]::new()
while ($pending.Count -gt 0) {
    $id = $pending.Dequeue()
    if (-not $visited.Add($id)) { continue }
    $package = $packages[$id]
    foreach ($dependency in $nodes[$id].deps) {
        if ($dependency.dep_kinds | Where-Object { $null -eq $_.kind }) {
            $pending.Enqueue($dependency.pkg)
        }
    }
    if (-not $package.source) { continue }
    $name = "$($package.name)-$($package.version)"
    $index.Add("$name | $($package.license) | $($package.repository)")
    $directory = Split-Path $package.manifest_path -Parent
    $files = @(Get-ChildItem -LiteralPath $directory -File | Where-Object {
        $_.Name -match '^(LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE)([._-]|$)'
    })
    if ($package.license_file) {
        $files += Get-Item -LiteralPath (Join-Path $directory $package.license_file)
    }
    if ($files.Count -gt 0) {
        $destination = Join-Path $licenses $name
        New-Item -Path $destination -ItemType Directory -Force | Out-Null
        $files | Sort-Object FullName -Unique | Copy-Item -Destination $destination -Force
    }
}
$index | Sort-Object | Set-Content -LiteralPath (Join-Path $licenses 'INDEX.txt') -Encoding utf8
foreach ($required in 'nalgebra','arrayvec','arc-swap','crossbeam-channel','thiserror') {
    if (-not ($index -match "^$required-[0-9]")) { throw "Missing license metadata for $required" }
}
# Some Cargo archives give their license files Unix-epoch timestamps. ZIP has a
# 1980–2107 date range, so normalize only the copied staging files.
Get-ChildItem -LiteralPath $staging -Recurse -Force | ForEach-Object {
    if ($_.LastWriteTime.Year -lt 1980 -or $_.LastWriteTime.Year -gt 2107) {
        $_.LastWriteTime = [DateTime]::new(2000, 1, 1)
    }
}
$archive = Join-Path $dist "Plexa-Glide-v0.1.0-beta-win-x64.zip"
Compress-Archive -Path (Join-Path $staging '*') -DestinationPath $archive -Force
Get-FileHash -LiteralPath $archive -Algorithm SHA256

# Build a single offline installer after the portable payload is complete.
$notices = [Text.StringBuilder]::new()
[void]$notices.AppendLine([IO.File]::ReadAllText((Join-Path $staging 'THIRD-PARTY-NOTICES.md')))
Get-ChildItem -LiteralPath $licenses -Recurse -File | Sort-Object FullName | ForEach-Object {
    [void]$notices.AppendLine($_.FullName.Substring($licenses.Length + 1))
    [void]$notices.AppendLine([IO.File]::ReadAllText($_.FullName))
}
[IO.File]::WriteAllText((Join-Path $dist 'Notices.txt'),$notices.ToString())
$previous = $env:GLIDE_SETUP_PAYLOAD
try {
    $env:GLIDE_SETUP_PAYLOAD = $dist
    cargo build --locked --release --manifest-path $manifest -p glide-setup --target $Target
    if ($LASTEXITCODE -ne 0) { throw 'Setup build failed.' }
    $source = Join-Path $metadata.target_directory "$Target\release\glide-setup.exe"
    Copy-Item -LiteralPath $source -Destination (Join-Path $dist 'Plexa.Glide.Setup.exe') -Force
    & (Join-Path $PSScriptRoot 'test-setup.ps1') -OutputDirectory $dist
} finally {
    $env:GLIDE_SETUP_PAYLOAD = $previous
}
