# Shared by the two Windows builders that consume the pinned UE4SS sources.
function Get-UnrealProxyGenerator {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (-not (Test-Path -LiteralPath $vswhere -PathType Leaf)) { throw 'MSVC C++ Build Tools are required.' }
    $installationVersion = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationVersion
    if ($LASTEXITCODE -ne 0 -or -not $installationVersion) { throw 'MSVC x64 toolchain was not found.' }
    $generator = switch (([Version]$installationVersion).Major) {
        18 { 'Visual Studio 18 2026' }
        17 { 'Visual Studio 17 2022' }
        default { throw 'UE4SS proxy build requires Visual Studio 2022 or 2026.' }
    }
    if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) { throw 'CMake is required to build the UE4SS proxies.' }
    $cmakeVersionText = & cmake --version
    if ($LASTEXITCODE -ne 0 -or ($cmakeVersionText -join "`n") -notmatch 'cmake version (\d+\.\d+\.\d+)' -or
        [Version]$Matches[1] -lt [Version]'3.24.0') {
        throw 'CMake 3.24 or newer is required to build the UE4SS proxies.'
    }
    return $generator
}

# Source downloads, CMake metadata and MSBuild tlogs can exceed MAX_PATH.
# Keep all of them inside the existing mapped, Cargo-owned output directory.
# Per-drive mutexes separate concurrent builds; exact-target removal cannot
# remove a different mapping if another tool changes the drive concurrently.
if (-not ('LgsmUnrealProxyDriveMapping' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class LgsmUnrealProxyDriveMapping {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern uint QueryDosDevice(string name, StringBuilder target, int length);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool DefineDosDevice(uint flags, string name, string target);
    public static string Target(string drive) {
        var target = new StringBuilder(32768);
        if (QueryDosDevice(drive, target, target.Capacity) != 0) return target.ToString();
        int error = Marshal.GetLastWin32Error();
        if (error == 2) return null;
        throw new Win32Exception(error, "Cannot inspect the temporary proxy build drive.");
    }
    public static void Create(string drive, string target) {
        if (!DefineDosDevice(9, drive, target))
            throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot map the temporary proxy build drive.");
    }
    public static void Remove(string drive, string target) {
        if (!DefineDosDevice(15, drive, target))
            throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot remove the owned temporary proxy build drive.");
    }
}
'@
}

function New-UnrealProxyDrive([string]$Output) {
    $rawTarget = if ($output.StartsWith('\\')) { '\??\UNC\' + $output.TrimStart('\') } else { '\??\' + $output }
    $mapping = $null
    for ($letter = 90; $letter -ge 70; $letter--) {
        $drive = [string][char]$letter + ':'
        $mutex = [Threading.Mutex]::new($false, ('Local\LanGame.Dragonwilds.ProxyDrive.' + $letter))
        $held = $false
        $assigned = $false
        try {
            try { $held = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $held = $true }
            if (-not $held -or $null -ne [LgsmUnrealProxyDriveMapping]::Target($drive)) { continue }
            [LgsmUnrealProxyDriveMapping]::Create($drive, $rawTarget)
            $mapping = [pscustomobject]@{ Drive = $drive; Mutex = $mutex; Target = $rawTarget }
            $assigned = $true
            break
        } finally {
            if (-not $assigned) {
                if ($held) { $mutex.ReleaseMutex() }
                $mutex.Dispose()
            }
        }
    }
    if ($null -eq $mapping) { throw 'No unused temporary drive is available for the UE4SS proxy build.' }
    return $mapping
}

function Remove-UnrealProxyDrive($Mapping) {
    try { [LgsmUnrealProxyDriveMapping]::Remove($mapping.Drive, $mapping.Target) } finally {
        $mapping.Mutex.ReleaseMutex()
        $mapping.Mutex.Dispose()
    }
}

function Get-UnrealProxyResponse($Client, [string]$Url, [Threading.CancellationToken]$Token) {
    # GitHub can temporarily reject concurrent source requests with HTTP 503.
    # Keep the initial request and both retries inside the same file deadline.
    for ($attempt = 0; ; $attempt++) {
        $response = $Client.GetAsync($Url, [Net.Http.HttpCompletionOption]::ResponseHeadersRead, $Token).GetAwaiter().GetResult()
        if ($response.StatusCode -ne 503 -or $attempt -ge 2) { return $response }
        $response.Dispose()
        if ($Token.WaitHandle.WaitOne(1000 * (1 + 2 * $attempt))) {
            $Token.ThrowIfCancellationRequested()
        }
    }
}

function Get-UnrealProxyInputs([string]$Output, [string]$Extensions) {
    $sourceArchive = $env:LANGAME_PROXY_SOURCE_DIR
    if (-not [string]::IsNullOrEmpty($sourceArchive)) {
        if (-not [IO.Path]::IsPathRooted($sourceArchive) -or [IO.Path]::GetPathRoot($sourceArchive).Length -lt 3 -or
            -not (Test-Path -LiteralPath $sourceArchive -PathType Container)) {
            throw 'LANGAME_PROXY_SOURCE_DIR must be an existing absolute directory.'
        }
        $sourceArchive = [IO.Path]::GetFullPath($sourceArchive)
        $archivePrefix = $sourceArchive.TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar
        if ($output -eq $sourceArchive -or $output.StartsWith($archivePrefix, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Proxy build output must be outside the read-only source directory.'
        }
    } else { $sourceArchive = $null }
    $manifest = Get-Content -LiteralPath (Join-Path $extensions 'proxy-sources.json') -Raw | ConvertFrom-Json
    if ($manifest.schema -ne 1 -or $manifest.ue4ss_commit -ne '527a483b63b4dd0104fe1ca1a3934a06b87fcfb2' -or
        $manifest.fmt_version -ne '11.2.0' -or $manifest.files.Count -ne 32) {
        throw 'UE4SS proxy source manifest is not the verified fixed revision.'
    }
    return [pscustomobject]@{ Archive = $sourceArchive; Files = $manifest.files }
}

function Get-UnrealProxySources([string]$ShortRoot, $Inputs) {
    $sourceArchive = $Inputs.Archive
    if ($sourceArchive) {
        $archivePrefix = $sourceArchive.TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar
    }
    # Cargo owns this cache, so cleanup follows the existing managed build retention.
    # Only the 32 pinned source files are cached, with at most 2 MiB per file.
    $source = Join-Path $shortRoot 'sources'
    Assert-PlainControlBuildOutput $source
    $sourcePrefix = $source.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
    $maximumSourceBytes = 2MB
    Add-Type -AssemblyName System.Net.Http
    $client = [Net.Http.HttpClient]::new()
    $budget = [Diagnostics.Stopwatch]::StartNew()
    try {
        foreach ($entry in $Inputs.Files) {
            $path = [IO.Path]::GetFullPath((Join-Path $source $entry.path))
            if (-not $path.StartsWith($sourcePrefix, [StringComparison]::OrdinalIgnoreCase) -or
                $entry.url -notmatch '^https://raw\.githubusercontent\.com/(UE4SS-RE/RE-UE4SS/527a483b63b4dd0104fe1ca1a3934a06b87fcfb2|fmtlib/fmt/40626af88bd7df9a5fb80be7b25ac85b122d6c21)/' -or
                $entry.sha256 -notmatch '^[a-f0-9]{64}$') {
                throw 'UE4SS proxy source entry is outside the fixed source manifest.'
            }
            if ($sourceArchive) {
                $archivePath = [IO.Path]::GetFullPath((Join-Path $sourceArchive $entry.path))
                if (-not $archivePath.StartsWith($archivePrefix, [StringComparison]::OrdinalIgnoreCase) -or
                    -not (Test-Path -LiteralPath $archivePath -PathType Leaf)) {
                    throw ('Missing proxy source in LANGAME_PROXY_SOURCE_DIR: ' + $entry.path)
                }
                if ((Get-Item -LiteralPath $archivePath).Length -gt $maximumSourceBytes -or
                    (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash -ne $entry.sha256) {
                    throw ('Configured proxy source SHA-256 mismatch: ' + $entry.path)
                }
                if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
                    [IO.Directory]::CreateDirectory((Split-Path -Parent $path)) | Out-Null
                    Assert-PlainControlBuildOutput (Split-Path -Parent $path)
                    Copy-Item -LiteralPath $archivePath -Destination $path
                }
            }
            if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
                $remainingMilliseconds = 300000 - $budget.ElapsedMilliseconds
                if ($remainingMilliseconds -le 0) { throw 'UE4SS proxy source download exceeded its five-minute budget.' }
                [IO.Directory]::CreateDirectory((Split-Path -Parent $path)) | Out-Null
                Assert-PlainControlBuildOutput (Split-Path -Parent $path)
                $partial = $path + '.' + [Guid]::NewGuid().ToString('N') + '.partial'
                $cancellation = [Threading.CancellationTokenSource]::new()
                $cancellation.CancelAfter([int][Math]::Min(60000, $remainingMilliseconds))
                $response = $null
                $inputStream = $null
                $fileStream = $null
                try {
                    $response = Get-UnrealProxyResponse $client $entry.url $cancellation.Token
                    $response.EnsureSuccessStatusCode() | Out-Null
                    if ($response.Content.Headers.ContentLength -gt $maximumSourceBytes) { throw ('Proxy source exceeds the download size limit: ' + $entry.path) }
                    $inputStream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
                    $fileStream = [IO.File]::Open($partial, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
                    $buffer = [byte[]]::new(16384)
                    $total = 0
                    while (($read = $inputStream.ReadAsync($buffer, 0, $buffer.Length, $cancellation.Token).GetAwaiter().GetResult()) -gt 0) {
                        $total += $read
                        if ($total -gt $maximumSourceBytes) { throw ('Proxy source exceeds the download size limit: ' + $entry.path) }
                        $fileStream.Write($buffer, 0, $read)
                    }
                    $fileStream.Dispose()
                    $fileStream = $null
                    if ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -ne $entry.sha256) {
                        throw ('Downloaded proxy source SHA-256 mismatch: ' + $entry.path)
                    }
                    Move-Item -LiteralPath $partial -Destination $path
                } finally {
                    if ($null -ne $fileStream) { $fileStream.Dispose() }
                    if ($null -ne $inputStream) { $inputStream.Dispose() }
                    if ($null -ne $response) { $response.Dispose() }
                    $cancellation.Dispose()
                    if (Test-Path -LiteralPath $partial -PathType Leaf) { Remove-Item -LiteralPath $partial }
                }
            }
            if ((Get-Item -LiteralPath $path).Length -gt $maximumSourceBytes -or
                (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $entry.sha256) {
                throw ('Cached proxy source SHA-256 mismatch; file preserved: ' + $entry.path)
            }
        }
    } finally {
        $client.Dispose()
        $budget.Stop()
    }
    return $source
}

function Get-UnrealProxyBuildDirectory([string]$ShortRoot, [string]$BuildSource) {
    # Cargo-owned outputs can be reused by the checkout and an immutable source
    # snapshot. Keep each CMake binary tree bound to its own source directory.
    $canonicalSource = $buildSource.Replace('\', '/').TrimEnd('/').ToLowerInvariant()
    $sourceHasher = [Security.Cryptography.SHA256]::Create()
    try {
        $buildName = 'build-' + [BitConverter]::ToString(
            $sourceHasher.ComputeHash([Text.Encoding]::UTF8.GetBytes($canonicalSource))
        ).Replace('-', '').ToLowerInvariant()
    } finally { $sourceHasher.Dispose() }
    $build = Join-Path $shortRoot $buildName
    Assert-PlainControlBuildOutput $build
    $cache = Join-Path $build 'CMakeCache.txt'
    if (Test-Path -LiteralPath $cache -PathType Leaf) {
        $cachedHome = Get-Content -LiteralPath $cache | Where-Object { $_.StartsWith('CMAKE_HOME_DIRECTORY:INTERNAL=') }
        if ($cachedHome -ne ('CMAKE_HOME_DIRECTORY:INTERNAL=' + $buildSource.Replace('\', '/'))) {
            throw 'The proxy build output belongs to another CMake project.'
        }
    }
    return $build
}
