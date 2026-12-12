[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$NsisRoot,
    [switch]$CompileOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$nsis = (Resolve-Path -LiteralPath (Join-Path $NsisRoot 'makensis.exe')).Path
$plugins = (Resolve-Path -LiteralPath (Join-Path $NsisRoot 'Plugins/x86-unicode/additional')).Path
$hooks = Join-Path $repoRoot 'apps/desktop/src-tauri/installer/hooks.nsh'
$languages = Join-Path $repoRoot 'apps/desktop/src-tauri/installer/languages'
$tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
$fixtureRoot = Join-Path $tempRoot ('lgsm-installer-guard-' + [guid]::NewGuid().ToString('N') + ' with spaces')
$null = New-Item -ItemType Directory -Path $fixtureRoot
$utf8 = [System.Text.UTF8Encoding]::new($false)
$ownedProcesses = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()
$scenarios = 0

function Write-Fixture([string]$Name, [string]$Source) {
    $path = Join-Path $fixtureRoot $Name
    [System.IO.File]::WriteAllText($path, $Source, $utf8)
    $path
}

function Compile-Fixture([string]$Path, [string[]]$Defines = @()) {
    $compilerOutput = & $nsis /V2 @Defines $Path 2>&1
    if ($LASTEXITCODE -ne 0) { throw "NSIS compilation failed: $compilerOutput" }
    if ($compilerOutput -match 'unknown variable/constant') { throw "Unresolved NSIS symbol: $compilerOutput" }
}

function Run-Guard([string]$Executable, [string]$Receipt, [int]$ExpectedExit) {
    $process = Start-Process -FilePath $Executable -ArgumentList '/S' -PassThru -WindowStyle Hidden
    $ownedProcesses.Add($process)
    if (-not $process.WaitForExit(20000)) { throw 'Fixture guard exceeded its bounded deadline.' }
    if ($process.ExitCode -ne $ExpectedExit) {
        throw "Expected guard exit $ExpectedExit, got $($process.ExitCode)."
    }
    if ((Test-Path -LiteralPath $Receipt) -ne ($ExpectedExit -eq 0)) {
        throw 'Installer reached its file mutation section despite a rejected process guard.'
    }
    $script:scenarios++
}

try {
    # The probe is a disposable sleeping process, never the real desktop/runtime.
    $probeName = 'lgsm-probe-' + [guid]::NewGuid().ToString('N') + '.exe'
    $probeExe = Join-Path $fixtureRoot $probeName
    $readyPath = Join-Path $fixtureRoot 'probe-ready.txt'
    $probeSource = @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
Name "LGSM disposable process probe"
OutFile "@PROBE@"
!include FileFunc.nsh
Section
!ifdef LOCK_FILE
  System::Call 'kernel32::CreateFileW(w "${LOCK_FILE}", i 0x80000000, i 1, p 0, i 3, i 0x80, p 0) p .r2'
  StrCmp $2 -1 0 +3
  SetErrorLevel 1
  Quit
!endif
  FileOpen $0 "@READY@" w
  FileWrite $0 "ready"
  FileClose $0
  ${GetParameters} $0
  ${GetOptions} $0 "/DURATION=" $1
  Sleep $1
!ifdef LOCK_FILE
  System::Call 'kernel32::CloseHandle(p r2)'
!endif
SectionEnd
'@
    $probeFile = Write-Fixture 'probe.nsi' ($probeSource.Replace('@PROBE@', $probeExe).Replace('@READY@', $readyPath))
    Compile-Fixture $probeFile
    $lockerExe = Join-Path $fixtureRoot 'image-lock.exe'
    $lockerFile = Write-Fixture 'image-lock.nsi' ($probeSource.Replace('@PROBE@', $lockerExe).Replace('@READY@', $readyPath))
    Compile-Fixture $lockerFile @("/DLOCK_FILE=$probeExe")

    function Start-Probe([int]$Duration, [switch]$HoldImageLock) {
        if (Test-Path -LiteralPath $readyPath) { Remove-Item -LiteralPath $readyPath }
        $executable = if ($HoldImageLock) { $lockerExe } else { $probeExe }
        $process = Start-Process -FilePath $executable -ArgumentList "/DURATION=$Duration" -PassThru -WindowStyle Hidden
        $ownedProcesses.Add($process)
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        while (-not (Test-Path -LiteralPath $readyPath)) {
            if ($process.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'Probe did not become ready.' }
            Start-Sleep -Milliseconds 20
        }
        return $process
    }

    $source = @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
SilentUnInstall silent
Name "LGSM disposable maintenance guard"
!define PRODUCTNAME "LGSM disposable maintenance guard"
!define VERSION "0.1.0"
OutFile "${OUTPUT}"
!include MUI2.nsh
!include LogicLib.nsh
!addplugindir "@PLUGINS@"
!include "@HOOKS@"
; Tauri loads process.nsh between the hooks file and the install section.
!macro CheckIfAppIsRunning executablePath productName
  !error "The unsafe default guard must have been replaced."
!macroend
Var PassiveMode
Var UpdateMode
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!include "@LANGUAGES@\English.nsh"
!include "@LANGUAGES@\SimpChinese.nsh"
Section
  StrCpy $PassiveMode 1
  StrCpy $UpdateMode ${UPDATE}
  !insertmacro NSIS_HOOK_PREINSTALL
  !insertmacro CheckIfAppIsRunning "@PROBE@" "LGSM disposable process probe"
  FileOpen $0 "${RECEIPT}" w
  FileWrite $0 "install reached"
  FileClose $0
  WriteUninstaller "${UNINSTALLER}"
SectionEnd
Section "Uninstall"
  StrCpy $PassiveMode 1
  StrCpy $UpdateMode 0
  !insertmacro CheckIfAppIsRunning "@PROBE@" "LGSM disposable process probe"
  FileOpen $0 "${UNINSTALL_RECEIPT}" w
  FileWrite $0 "uninstall reached"
  FileClose $0
SectionEnd
'@
    $fixtureSource = $source.Replace('@PLUGINS@', $plugins).Replace('@HOOKS@', $hooks)
    $fixtureSource = $fixtureSource.Replace('@LANGUAGES@', $languages).Replace('@PROBE@', $probeExe)
    $fixture = Write-Fixture 'guard.nsi' $fixtureSource
    $manual = Join-Path $fixtureRoot 'manual.exe'
    $update = Join-Path $fixtureRoot 'update.exe'
    $manualReceipt = Join-Path $fixtureRoot 'manual-reached.txt'
    $updateReceipt = Join-Path $fixtureRoot 'update-reached.txt'
    $uninstaller = Join-Path $fixtureRoot 'uninstall.exe'
    $uninstallReceipt = Join-Path $fixtureRoot 'uninstall-reached.txt'
    $common = @("/DUNINSTALLER=$uninstaller", "/DUNINSTALL_RECEIPT=$uninstallReceipt")
    Compile-Fixture $fixture ($common + @("/DOUTPUT=$manual", "/DRECEIPT=$manualReceipt", '/DUPDATE=0'))
    Compile-Fixture $fixture ($common + @("/DOUTPUT=$update", "/DRECEIPT=$updateReceipt", '/DUPDATE=1'))

    & (Join-Path $PSScriptRoot 'test_desktop_installer_language.ps1') -NsisRoot $NsisRoot -CompileOnly:$CompileOnly
    & (Join-Path $PSScriptRoot 'test_desktop_installer_resources.ps1') -NsisRoot $NsisRoot -CompileOnly:$CompileOnly

    if ($CompileOnly) {
        Write-Output 'NSIS compilation passed for both languages and install/uninstall guards; execution was not requested.'
        return
    }

    Run-Guard $manual $manualReceipt 0
    Remove-Item -LiteralPath $manualReceipt
    $probe = Start-Probe 30000
    Run-Guard $manual $manualReceipt 10
    if ($probe.HasExited) { throw 'Manual install killed the running process.' }
    # _?= keeps this disposable uninstaller in-process so its exit is observable.
    $uninstallProcess = Start-Process -FilePath $uninstaller -ArgumentList @('/S', "_?=$fixtureRoot") -PassThru -WindowStyle Hidden
    $ownedProcesses.Add($uninstallProcess)
    if (-not $uninstallProcess.WaitForExit(5000) -or $uninstallProcess.ExitCode -ne 10 -or $probe.HasExited -or
        (Test-Path -LiteralPath $uninstallReceipt)) { throw 'Uninstall did not safely refuse the live probe.' }
    $scenarios++
    Run-Guard $update $updateReceipt 10
    if ($probe.HasExited) { throw 'Updater killed the running process after its wait budget.' }
    $probe.Kill()
    $probe.WaitForExit()
    $probe = Start-Probe 1400
    Run-Guard $update $updateReceipt 0
    if (-not $probe.HasExited) { throw 'Updater proceeded before the process exited.' }
    $uninstallProcess = Start-Process -FilePath $uninstaller -ArgumentList @('/S', "_?=$fixtureRoot") -PassThru -WindowStyle Hidden
    $ownedProcesses.Add($uninstallProcess)
    if (-not $uninstallProcess.WaitForExit(5000) -or $uninstallProcess.ExitCode -ne 0 -or
        -not (Test-Path -LiteralPath $uninstallReceipt)) { throw 'Idle uninstall did not proceed.' }
    $scenarios++
    # A process can disappear while another handle still excludes image writes.
    # The updater must not enter file replacement just because enumeration is empty.
    Remove-Item -LiteralPath $updateReceipt
    $lockedHash = (Get-FileHash -LiteralPath $probeExe -Algorithm SHA256).Hash
    $writer = [IO.File]::Open($probeExe, [IO.FileMode]::Open, [IO.FileAccess]::Write,
        [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
    try {
        Run-Guard $update $updateReceipt 10
    } finally {
        $writer.Dispose()
    }
    if ((Get-FileHash -LiteralPath $probeExe -Algorithm SHA256).Hash -ne $lockedHash) {
        throw 'Readiness probing changed bytes while another writer held the file.'
    }
    $imageLock = [IO.File]::Open($probeExe, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try {
        Run-Guard $update $updateReceipt 10
    } finally {
        $imageLock.Dispose()
    }
    if ((Get-FileHash -LiteralPath $probeExe -Algorithm SHA256).Hash -ne $lockedHash) {
        throw 'Readiness probing changed the existing executable.'
    }
    $locker = Start-Probe 1400 -HoldImageLock
    Run-Guard $update $updateReceipt 0
    if (-not $locker.HasExited -or (Get-FileHash -LiteralPath $probeExe -Algorithm SHA256).Hash -ne $lockedHash) {
        throw 'Updater did not wait for the image lock to clear without changing existing bytes.'
    }
    Remove-Item -LiteralPath $updateReceipt
    $attributes = [IO.File]::GetAttributes($probeExe)
    try {
        [IO.File]::SetAttributes($probeExe, $attributes -bor [IO.FileAttributes]::ReadOnly)
        Run-Guard $update $updateReceipt 10
    } finally {
        [IO.File]::SetAttributes($probeExe, $attributes)
    }
    $absentImage = Join-Path $fixtureRoot 'inactive-probe.exe'
    Move-Item -LiteralPath $probeExe -Destination $absentImage
    try {
        Run-Guard $update $updateReceipt 0
        if (Test-Path -LiteralPath $probeExe) { throw 'Readiness probing created a missing executable.' }
    } finally {
        Move-Item -LiteralPath $absentImage -Destination $probeExe
    }
    Write-Output "NSIS maintenance guard: $scenarios scenarios passed; real application and data untouched."
}
finally {
    foreach ($process in $ownedProcesses) {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
    $resolved = [System.IO.Path]::GetFullPath($fixtureRoot)
    if (-not $resolved.StartsWith($tempRoot.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase) -or
        (Split-Path -Leaf $resolved) -notlike 'lgsm-installer-guard-*') {
        throw 'Refusing cleanup outside the owned system-temp fixture.'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
