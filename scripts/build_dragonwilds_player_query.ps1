param(
    [Parameter(Mandatory = $true)][string]$OutDir
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# Cargo may inherit pwsh's PSModulePath while invoking Windows PowerShell 5.
# Load this host's built-in commands explicitly, including those used by the
# shared proxy builder, without changing user or machine environment settings.
foreach ($moduleName in @('Microsoft.PowerShell.Management', 'Microsoft.PowerShell.Utility', 'Microsoft.PowerShell.Security')) {
    $moduleManifest = [IO.Path]::Combine($PSHOME, 'Modules', $moduleName, $moduleName + '.psd1')
    Import-Module -Name $moduleManifest -ErrorAction Stop
}
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
. (Join-Path $PSScriptRoot 'build_control_output.ps1')
$output = Resolve-ControlBuildOutput -OutDir $OutDir -ProjectRoot $projectRoot -CargoLeaf 'dragonwilds-player-query'
foreach ($path in @($output, $projectRoot)) {
    if ($path.IndexOfAny([char[]]'%!&|<>^"') -ge 0 -or $path.Contains("`n") -or $path.Contains("`r")) {
        throw 'MSVC build paths contain unsupported command characters.'
    }
}
. (Join-Path $PSScriptRoot 'build_unreal_proxy.ps1')
$extensions = Join-Path $projectRoot 'modules/runescapedragonwilds/extensions'
$proxyInputs = Get-UnrealProxyInputs $output $extensions
$generator = Get-UnrealProxyGenerator
[IO.Directory]::CreateDirectory($output) | Out-Null
Assert-PlainControlBuildOutput $output
$mapping = New-UnrealProxyDrive $output
try {
    $shortRoot = $mapping.Drive + '\'
    $shortSource = Get-UnrealProxySources $shortRoot $proxyInputs
    # The shared builder repeats both SHA-256 and Git blob checks and verifies the
    # signed system version.dll before generating its forwarding exports.
    $buildSource = [IO.Path]::GetFullPath((Join-Path $extensions 'proxy-build'))
    $shortBuild = Get-UnrealProxyBuildDirectory $shortRoot $buildSource
    # Regenerate only this verified project's CMake metadata: a prior build may
    # have used the original long path or a different temporary drive letter.
    & cmake --fresh -S $buildSource -B $shortBuild -G $generator -A x64 "-DLGSM_PROXY_SOURCE_DIR=$shortSource"
    if ($LASTEXITCODE -ne 0) { throw ('Short-path CMake configure failed: ' + $LASTEXITCODE) }
    & (Join-Path $extensions 'build-proxy.ps1') -SourceDirectory $shortSource -OutputDirectory $shortBuild -Generator $generator
    foreach ($name in @('version.dll', 'LgsmPlayerControl.dll', 'LICENSE-UE4SS.txt', 'LICENSE-fmt.txt')) {
        Copy-Item -LiteralPath (Join-Path $shortBuild ('bin/Release/' + $name)) -Destination (Join-Path $output $name)
    }
} finally {
    Remove-UnrealProxyDrive $mapping
}
Write-Output (Join-Path $output 'version.dll')
