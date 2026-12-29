#requires -Version 7.4
# Run only in the dedicated disposable Windows job. No signing or publication.
[CmdletBinding()]
param(
    [switch]$Run,
    [ValidateSet('online', 'offline')][string]$Installer = 'online'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if (!$Run -or !$IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:LGSM_RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or
    $env:RUNNER_ARCH -cne 'X64' -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
    $env:GITHUB_REPOSITORY -ine 'SZSLGJCOM/LanGame-Server-Manager' -or $env:GITHUB_REF -cne 'refs/heads/master' -or
    (Test-Path Env:TAURI_SIGNING_PRIVATE_KEY)) {
    throw 'This check requires explicit dispatch on a GitHub-hosted Windows runner without a signing key.'
}

$repo = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if ($repo -ine $env:GITHUB_WORKSPACE -or ![IO.Path]::IsPathFullyQualified($env:RUNNER_TEMP)) {
    throw 'Expected the job checkout and a separate runner temporary directory.'
}
$product = 'LanGame Server Manager'
$profileDir = Join-Path $env:LOCALAPPDATA 'LanGame\ServerManager'
$uninstallKey = "Microsoft\Windows\CurrentVersion\Uninstall\$product"
$registrations = 'HKCU:\Software','HKCU:\Software\WOW6432Node','HKLM:\Software','HKLM:\Software\WOW6432Node' |
    ForEach-Object { Join-Path $_ $uninstallKey }
$protected = @($registrations) + @(
    "HKCU:\Software\Entro Genesis\$product", "HKCU:\Software\LanGame Team\$product",
    "$env:LOCALAPPDATA\$product", "$env:LOCALAPPDATA\cn.langame.servermanager", $profileDir
)
foreach ($drive in [IO.DriveInfo]::GetDrives()) {
    if ($drive.DriveType -eq 'Fixed') { $protected += Join-Path $drive.Name 'LanGame' }
}

function Assert-IdleProduct {
    if (Get-Process -Name langame-desktop,install_catalog -ErrorAction SilentlyContinue) {
        throw 'An existing client, runtime or catalog process prevents installer testing.'
    }
}

function Assert-CleanRunner {
    Assert-IdleProduct
    foreach ($path in $protected) {
        if (Test-Path -LiteralPath $path) { throw 'Existing product or server data detected. Refusing installation.' }
    }
}

function Read-InstallerDigest([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

function Invoke-Setup([string]$Path, [string]$Arguments, [string]$Digest) {
    Assert-IdleProduct
    if ((Read-InstallerDigest $Path) -ine $Digest) { throw 'Installer bytes changed or failed verification.' }
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    if (!$process.WaitForExit(300000) -or $process.ExitCode -ne 0) { throw "NSIS failed or timed out: $Arguments" }
}

function Confirm-Product([string]$Version, [string]$DesktopHash, [string]$CatalogHash) {
    $keys = @(Get-ItemProperty -LiteralPath $registrations -ErrorAction SilentlyContinue)
    if ($keys.Count -ne 1 -or $keys[0].DisplayVersion -cne $Version -or $keys[0].DisplayName -cne $product -or
        $keys[0].InstallLocation.Trim('"') -ine $installDir -or $keys[0].UninstallString.Trim('"') -ine $uninstaller -or
        !(Test-Path -LiteralPath $uninstaller -PathType Leaf) -or
        (Read-InstallerDigest $desktop) -ine $DesktopHash -or (Read-InstallerDigest $catalog) -ine $CatalogHash) {
        throw "Installed files or Windows registration differ from $Version."
    }
    Write-Host "Verified $Version registration, desktop SHA-256 $DesktopHash and catalog SHA-256 $CatalogHash"
    Read-InstallerDigest $uninstaller
}

# The production service opens its own per-user pipe. Check the live child handle
# before each v2 request, including shutdown, even when the runner started empty.
function Invoke-InstalledService($Process, [ValidateSet('ensure_storage_ready','runtime_service_shutdown')][string]$Command) {
    $name = 'LanGame.Runtime.' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    if ($Command -eq 'runtime_service_shutdown') { $name += '.Control' }
    $pipe = [IO.Pipes.NamedPipeClientStream]::new('.', $name, 'InOut', 'Asynchronous', 'Identification')
    $timeout = [Threading.CancellationTokenSource]::new(60000)
    try {
        $pipe.Connect(30000)
        [uint32]$owner = 0
        if (![Native.InstallerPipe]::GetNamedPipeServerProcessId($pipe.SafePipeHandle.DangerousGetHandle(), [ref]$owner) -or
            $owner -ne $Process.Id -or $Process.HasExited) { throw 'Unexpected service owner.' }
        $data = [Text.Encoding]::UTF8.GetBytes((@{protocol=2; command=$Command; args=@{}} | ConvertTo-Json -Compress))
        $pipe.Write([BitConverter]::GetBytes($data.Length), 0, 4)
        $pipe.Write($data, 0, $data.Length)
        $header = [byte[]]::new(4)
        $null = $pipe.ReadExactlyAsync($header, 0, 4, $timeout.Token).AsTask().GetAwaiter().GetResult()
        $size = [BitConverter]::ToUInt32($header, 0)
        if ($size -lt 1 -or $size -gt 65536) { throw 'Invalid service response size.' }
        $body = [byte[]]::new($size)
        $null = $pipe.ReadExactlyAsync($body, 0, $size, $timeout.Token).AsTask().GetAwaiter().GetResult()
        $reply = ([Text.Encoding]::UTF8.GetString($body) | ConvertFrom-Json).result.Ok
        if ($Command -eq 'runtime_service_shutdown' -and $reply.shutdown_completed -and $reply.pid -eq $Process.Id) {
            $ack = [Text.Encoding]::UTF8.GetBytes('true')
            $pipe.Write([BitConverter]::GetBytes($ack.Length), 0, 4)
            $pipe.Write($ack, 0, $ack.Length)
            $pipe.Flush()
        }
        $reply
    } finally {
        $pipe.Dispose()
        $timeout.Dispose()
    }
}

function Test-InstalledRuntime([string]$LocalData) {
    $service = Start-Process -FilePath $desktop -ArgumentList '--runtime-service' -PassThru -WindowStyle Hidden `
        -Environment @{ LOCALAPPDATA = $LocalData }
    try { $status = Invoke-InstalledService $service 'ensure_storage_ready' }
    finally {
        $stopped = Invoke-InstalledService $service 'runtime_service_shutdown'
        if (!$stopped.shutdown_completed -or $stopped.pid -ne $service.Id -or
            !$service.WaitForExit(60000) -or $service.ExitCode -ne 0) { throw 'Installed runtime did not exit cleanly.' }
    }
    $locator = Join-Path $LocalData 'LanGame\ServerManager\storage-location.json'
    $location = Get-Content -LiteralPath $locator -Raw | ConvertFrom-Json
    $db = Join-Path $location.app_data_root 'db\lgs.db'
    if (!$status.database_exists -or !$status.migrations_applied -or (Get-Item -LiteralPath $db).Length -eq 0) {
        throw 'The installed runtime did not initialize and migrate the database.'
    }
    # Older locations can contain a forward slash in app-data/ServerManager.
    if (![IO.Path]::IsPathFullyQualified($status.database_path) -or
        [IO.Path]::GetFullPath($status.database_path) -ine [IO.Path]::GetFullPath($db)) {
        throw 'The runtime opened a different database than the saved storage location.'
    }
    $files = @($locator, $db, (Join-Path $location.app_data_root 'settings.json'))
    Get-FileHash -LiteralPath $files -Algorithm SHA256
}

function Assert-DataPreserved($Inventory) {
    if (@($Inventory).Count -ne 3) { throw 'Incomplete storage inventory.' }
    foreach ($file in $Inventory) {
        if ((Read-InstallerDigest $file.Path) -ine $file.Hash) { throw 'Setup changed persistent application data.' }
    }
}

function Test-InstalledRelease([string]$LocalData) {
    $uninstallHash = Confirm-Product $version $desktopHash $catalogHash
    $modules = Join-Path $installDir 'modules'
    $events = @(& $catalog --games-root $games --modules-root $modules probe | ForEach-Object { $_ | ConvertFrom-Json })
    if ($LASTEXITCODE -ne 0) { throw 'Installed catalog probe failed.' }
    $info = @($events | Where-Object event -eq 'environment')
    $ids = @($events | Where-Object event -eq 'before' | ForEach-Object { $_.probe.module_id })
    if ($info.Count -ne 1 -or $info[0].modules_root -ine $modules -or $info[0].games_root -ine $games -or
        $info[0].module_count -ne $expectedIds.Count -or $ids.Count -ne $expectedIds.Count -or
        (Compare-Object $expectedIds $ids -CaseSensitive)) {
        throw 'Installed catalog does not match the supported games.'
    }
    $before = Test-InstalledRuntime $LocalData
    Invoke-Setup $uninstaller '/S' $uninstallHash
    # NSIS can exit its launcher and delete uninstall.exe before removing the registry entry.
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    $removed = $registrations + @($uninstaller,$desktop,$catalog,"$modules\*\module.toml")
    while ($removed | Where-Object { Test-Path -Path $_ }) {
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Uninstall left a program file or registration.' }
        Start-Sleep -Milliseconds 250
    }
    Assert-DataPreserved $before
    Write-Host "Verified $($ids.Count) modules, runtime startup, coordinated shutdown and uninstall with preserved data."
}

Assert-CleanRunner
$root = Join-Path $env:RUNNER_TEMP ('lgsm-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $root
$installDir = Join-Path $root 'Installed product'
$desktop = Join-Path $installDir 'langame-desktop.exe'
$catalog = Join-Path $installDir 'install_catalog.exe'
$uninstaller = Join-Path $installDir 'uninstall.exe'
$games = (New-Item -ItemType Directory -Path (Join-Path $root 'games')).FullName
$expectedIds = @(Get-Content -Raw -LiteralPath "$repo\scripts\game-module-ids.json" | ConvertFrom-Json)
$sourceIds = @(Get-ChildItem -Path "$repo\modules\*\module.toml" -File | ForEach-Object { $_.Directory.Name })
if (!$expectedIds.Count -or (Compare-Object $expectedIds $sourceIds -CaseSensitive)) {
    throw 'Source modules do not match the supported games.'
}
$previousVersion = '0.3.3'
$previous = Join-Path $root 'previous.exe'
$previousHash = '488fd93d3bb47d5e2df1465bad31736c3b8b1973cd61b7f3de19f315f196741f'
Invoke-WebRequest -Uri "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/v$previousVersion/LanGame.Server.Manager_${previousVersion}_x64-setup.exe" -OutFile $previous -TimeoutSec 180
if ((Read-InstallerDigest $previous) -ine $previousHash) { throw 'Unexpected previous installer digest.' }

# Use the same WebView2 configuration as the release, without a signing key or an update feed.
$offline = $Installer -eq 'offline'
$plan = Join-Path $root 'plan'
& "$repo\scripts\build_desktop_update_artifacts.ps1" -OutputRoot $plan -DryRun -OfflineInstaller:$offline
$releaseConfig = Get-Content -LiteralPath "$plan\tauri.release.conf.json" -Raw | ConvertFrom-Json
$webview = $releaseConfig.bundle.windows.webviewInstallMode
$expectedMode = if ($offline) { 'offlineInstaller' } else { 'embedBootstrapper' }
if ($webview.type -cne $expectedMode -or $webview.silent -ne $true) { throw 'Unexpected WebView2 install mode.' }
$target = Join-Path $root 'target'
$tools = (New-Item -Path (Join-Path $target '.tauri') -ItemType Directory).FullName
$bootstrap = 'MicrosoftEdgeWebview2Setup.exe'
$runtime = 'MicrosoftEdgeWebView2RuntimeInstaller.exe'
if (!$offline) {
    $null = & 7z.exe e -r "-o$tools" $previous $bootstrap
    if ($LASTEXITCODE -ne 0 -or (Read-InstallerDigest "$tools\$bootstrap") -ine '63e5bf691a7ef836950a28ab98dca63a0572bdadabe15a69588e61cf7f1812a1' -or
        (Get-AuthenticodeSignature -LiteralPath "$tools\$bootstrap").Status -ne 'Valid') {
        throw 'WebView2 bootstrapper did not match the accepted release.'
    }
}

$override = Join-Path $root 'ci.json'
@{
    build = @{ beforeBuildCommand = $null }
    bundle = @{ useLocalToolsDir = $true; windows = @{ webviewInstallMode = $webview } }
} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $override -Encoding utf8NoBOM
$previousTarget = $env:CARGO_TARGET_DIR
Push-Location "$repo\apps\desktop"
try {
    $version = (Get-Content -Raw -LiteralPath 'src-tauri\tauri.conf.json' | ConvertFrom-Json).version
    if (!(Test-Path -LiteralPath 'dist\index.html')) { throw 'The frontend build artifact is required.' }
    $env:CARGO_TARGET_DIR = $target
    & node .\node_modules\@tauri-apps\cli\tauri.js build --bundles nsis --config $override -- --locked
    if ($LASTEXITCODE -ne 0) { throw 'Tauri NSIS build failed.' }
} finally { Pop-Location; $env:CARGO_TARGET_DIR = $previousTarget }

$release = Join-Path $target 'release'
$current = Join-Path $release "bundle\nsis\$($product)_$($version)_x64-setup.exe"
$setupHash = Read-InstallerDigest $current
$payload = Join-Path $root 'payload'
$null = & 7z.exe e -r -aos "-o$payload" $current $bootstrap $runtime
$expected = if ($offline) { $runtime } else { $bootstrap }
if ($LASTEXITCODE -ne 0 -or @(Get-ChildItem -LiteralPath $payload -File).Count -ne 1) {
    throw 'Expected one embedded WebView2 installer.'
}
$embedded = Join-Path $payload $expected
$signature = Get-AuthenticodeSignature -LiteralPath $embedded
if ($signature.Status -ne 'Valid' -or
    $signature.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false) -cne 'Microsoft Corporation' -or
    (!$offline -and (Read-InstallerDigest $embedded) -ine (Read-InstallerDigest "$tools\$bootstrap"))) {
    throw 'WebView2 payload did not match the requested Microsoft installer.'
}
Write-Host "Verified $Installer setup SHA-256 $setupHash and Microsoft $expected SHA-256 $(Read-InstallerDigest $embedded)"
$catalogHash = Read-InstallerDigest "$release\install_catalog.exe"
# Tauri 2.13.1 tags the executable before packaging, then restores the build output.
$desktopHash = @'
from pathlib import Path
import hashlib, sys
image = Path(sys.argv[1]).read_bytes()
marker = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
if image.count(marker) != 1:
    sys.exit("Expected one Tauri bundle marker")
print(hashlib.sha256(image.replace(marker, b"__TAURI_BUNDLE_TYPE_VAR_NSS")).hexdigest())
'@ | & python -I -B -S - "$release\langame-desktop.exe"
if ($LASTEXITCODE -ne 0) { throw 'Could not derive the NSIS image hash.' }
Add-Type -Name InstallerPipe -Namespace Native -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("kernel32.dll")]
public static extern bool GetNamedPipeServerProcessId(System.IntPtr pipe, out uint processId);
'@

Assert-CleanRunner
if (Test-Path -LiteralPath $installDir) { throw 'Installation directory already exists.' }
Invoke-Setup $previous "/S /D=$installDir" $previousHash
$null = Confirm-Product $previousVersion 'e5fdadc4f50db24cebefd754d6ee15cbcd2e65809d3a84145ffafe9a8cf9e00a' '37a2b07bd5b42fc49182fc77f9e2fe834bd787594d94968227b6101f9822f098'
$previousData = Test-InstalledRuntime $env:LOCALAPPDATA
# Omit /R so the silent upgrade does not launch an interactive tray application.
Invoke-Setup $current '/S /UPDATE' $setupHash
Assert-DataPreserved $previousData
Write-Host "Upgrade preserved the $previousVersion location, database and settings."
Test-InstalledRelease $env:LOCALAPPDATA
# Keep the upgraded data and give only the next service process an empty local data directory.
$freshData = (New-Item -ItemType Directory -Path (Join-Path $root 'fresh-data')).FullName
Invoke-Setup $current "/S /D=$installDir" $setupHash
Test-InstalledRelease $freshData
