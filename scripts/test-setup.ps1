[CmdletBinding()]
param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$dist = (Resolve-Path -LiteralPath $OutputDirectory).Path
$setup = Get-Item -LiteralPath (Join-Path $dist 'Plexa.Glide.Setup.exe')
if ($setup.VersionInfo.FileDescription -ne 'Plexa Glide Setup') { throw 'Incorrect setup resources.' }
$bytes = [IO.File]::ReadAllBytes($setup.FullName)
$app = [IO.File]::ReadAllBytes((Join-Path $dist 'Plexa.Glide.exe'))
# Verify the actual release executable is present, byte-for-byte, in the setup image.
$latin = [Text.Encoding]::GetEncoding(28591)
$image = $latin.GetString($bytes)
if (!$image.Contains($latin.GetString($app))) { throw 'Incorrect embedded release executable.' }
if (!$image.Contains('Third-party notices') -or !$image.Contains('windows-registry-0.5.3')) {
    throw 'Missing setup notices.'
}
Get-FileHash -LiteralPath $setup.FullName
