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
$output = Resolve-ControlBuildOutput -OutDir $OutDir -ProjectRoot $projectRoot -CargoLeaf 'unreal-loader-proxies'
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
    # Repeat the immutable Git identity check in addition to each download hash.
    foreach ($entry in $proxyInputs.Files) {
        $sourceBytes = [IO.File]::ReadAllBytes((Join-Path $shortSource $entry.path))
        $blobPrefix = [Text.Encoding]::UTF8.GetBytes('blob ' + $sourceBytes.Length + [char]0)
        $blobHasher = [Security.Cryptography.SHA1]::Create()
        try {
            $blob = [BitConverter]::ToString($blobHasher.ComputeHash([byte[]]($blobPrefix + $sourceBytes))).Replace('-', '').ToLowerInvariant()
        } finally { $blobHasher.Dispose() }
        if ($blob -ne $entry.git_blob) { throw ('Proxy source Git identity mismatch: ' + $entry.path) }
    }
    # Generate real forwarding exports from the signed local Windows targets; a
    # renamed dwmapi.dll does not provide VERSION/DSOUND's imported functions.
    $buildSource = [IO.Path]::GetFullPath((Join-Path $projectRoot 'apps/desktop/src-tauri/native/unreal-loader-proxy'))
    $shortBuild = Get-UnrealProxyBuildDirectory $shortRoot $buildSource
    # Regenerate only this verified project's CMake metadata: a prior build may
    # have used the original long path or a different temporary drive letter.
    foreach ($proxyName in @('version', 'dsound')) {
        $systemDll = Join-Path $env:WINDIR ('System32/' + $proxyName + '.dll')
        if ((Get-AuthenticodeSignature -LiteralPath $systemDll).Status -ne 'Valid') {
            throw ('The local system proxy target is not signed: ' + $proxyName)
        }
        $proxyBuild = $shortBuild + '-' + $proxyName
        & cmake --fresh -S $buildSource -B $proxyBuild -G $generator -A x64 "-DLGSM_PROXY_SOURCE_DIR=$shortSource" "-DUE4SS_PROXY_PATH=$systemDll"
        if ($LASTEXITCODE -ne 0) { throw ('Proxy CMake configure failed: ' + $LASTEXITCODE) }
        & cmake --build $proxyBuild --config Release --target proxy --parallel 2
        if ($LASTEXITCODE -ne 0) { throw ('Proxy native build failed: ' + $LASTEXITCODE) }
        Copy-Item -LiteralPath (Join-Path $proxyBuild ('bin/Release/' + $proxyName + '.dll')) -Destination (Join-Path $output ($proxyName + '.dll'))
    }
    Copy-Item -LiteralPath (Join-Path $shortSource 'LICENSE') -Destination (Join-Path $output 'LICENSE-UE4SS.txt')
    Copy-Item -LiteralPath (Join-Path $shortSource 'deps/third/fmt-11.2.0/LICENSE') -Destination (Join-Path $output 'LICENSE-fmt.txt')
} finally {
    Remove-UnrealProxyDrive $mapping
}
Write-Output (Join-Path $output 'version.dll')
