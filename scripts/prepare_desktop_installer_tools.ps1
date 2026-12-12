[CmdletBinding()]
param([Parameter(Mandatory = $true)][string]$OutputRoot)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or [string]::IsNullOrWhiteSpace($env:RUNNER_TEMP)) {
    throw 'Installer tools require a Windows runner with RUNNER_TEMP.'
}
$package = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../apps/desktop/package.json') -Raw | ConvertFrom-Json
if ($package.devDependencies.'@tauri-apps/cli' -cne '2.13.0') {
    throw 'Review the installer tool pins when changing the Tauri CLI version.'
}
$runnerTemp = [IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd('\')
$output = [IO.Path]::GetFullPath($OutputRoot)
if (-not $output.StartsWith($runnerTemp + '\', [StringComparison]::OrdinalIgnoreCase) -or
    (Test-Path -LiteralPath $output)) {
    throw 'Installer tools need a new directory beneath RUNNER_TEMP.'
}

# NSIS and plugin releases match the pinned Tauri bundler.
# https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.13.0/crates/tauri-bundler/src/bundle/windows/nsis/mod.rs
# SHA256 digests and sizes are also pinned from the corresponding official GitHub release assets.
$downloads = @(
    @{
        name = 'nsis-3.13.zip'
        url = 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip'
        bytes = 2363925
        sha1 = 'db14f8af2ea346b786c6ae19343f61aaf5e09b8e'
        sha256 = 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8'
    },
    @{
        name = 'nsis_tauri_utils.zip'
        url = 'https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.6.1/nsis_tauri_utils.zip'
        bytes = 61899
        sha1 = 'bd8bbdd7767fbd2cc5965654bd6a1405ba35a3f8'
        sha256 = '83aede92017ac290a7f2bd606b01950cab2c0e88093d5f2dc9d2ae83bd94db96'
    }
)
New-Item -ItemType Directory -Path $output | Out-Null
foreach ($download in $downloads) {
    $path = Join-Path $output $download.name
    Invoke-WebRequest -Uri $download.url -OutFile $path -MaximumRedirection 3 -TimeoutSec 120
    if ((Get-Item -LiteralPath $path).Length -ne $download.bytes -or
        (Get-FileHash -LiteralPath $path -Algorithm SHA1).Hash.ToLowerInvariant() -cne $download.sha1 -or
        (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -cne $download.sha256) {
        throw "Installer tool download does not match the pinned asset: $($download.name)"
    }
}
Expand-Archive -LiteralPath (Join-Path $output 'nsis-3.13.zip') -DestinationPath $output
$nsisRoot = Join-Path $output 'nsis-3.13'
$plugins = Join-Path $nsisRoot 'Plugins/x86-unicode/additional'
New-Item -ItemType Directory -Path $plugins -Force | Out-Null
$pluginRoot = Join-Path $output 'nsis_tauri_utils'
Expand-Archive -LiteralPath (Join-Path $output 'nsis_tauri_utils.zip') -DestinationPath $pluginRoot
$plugin = Join-Path $pluginRoot 'Plugins/x86-unicode/nsis_tauri_utils.dll'
if ((Get-FileHash -LiteralPath $plugin -Algorithm SHA256).Hash -cne 'FC918620B9B0CF5166BF2D341E961C60A10B27161F668225E6BFF41E5371A8B9') {
    throw 'Unexpected NSIS Unicode plugin for the installer fixtures.'
}
Copy-Item -LiteralPath $plugin -Destination $plugins
if (-not (Test-Path -LiteralPath (Join-Path $nsisRoot 'makensis.exe') -PathType Leaf)) {
    throw 'The verified archive did not contain makensis.exe.'
}
Write-Output $nsisRoot
