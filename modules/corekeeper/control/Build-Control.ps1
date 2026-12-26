param(
    [Parameter(Mandatory)][ValidateSet('corekeeper','vrising','sonsoftheforest')][string]$Module,
    [Parameter(Mandatory)][string]$RuntimeRoot,
    [string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\..'))
$runtime = (Resolve-Path -LiteralPath $RuntimeRoot).Path
if (!$OutputDirectory) { $OutputDirectory=Join-Path ([IO.Path]::GetTempPath()) ('langame-save-build-'+[Guid]::NewGuid().ToString('N')) }
$output = [IO.Path]::GetFullPath($OutputDirectory)
if ($output.StartsWith($runtime.TrimEnd('\')+'\',[StringComparison]::OrdinalIgnoreCase) -or $output -eq $runtime) {throw 'Build output must be outside the inspected runtime.'}
[IO.Directory]::CreateDirectory($output) | Out-Null
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$references=[Collections.Generic.List[string]]::new()
if ($Module -eq 'corekeeper') {
    $expected=@{
        'CoreKeeperServer_Data/Managed/PugMod.SDK.Runtime.dll'='ed2157a69174d6e85331d2744e3e3c9c43fa7e1e69be344aac1158c3f711ec5d'
        'CoreKeeperServer_Data/Managed/UnityEngine.CoreModule.dll'='d184eb633e67cd97d5a0eb0faf3a8f05bdfe17e56c3cef5595cf15c685030aa6'
        'CoreKeeperServer_Data/Managed/netstandard.dll'='6ae62e082dc494a2433984177f60ca4db5fae69b1f360a8b33754172b310b8c5'
    }
    $primary='CoreKeeperServer_Data/Managed/Pug.Other.dll'
    $entities='CoreKeeperServer_Data/Managed/Unity.Entities.dll'
    $components='CoreKeeperServer_Data/Managed/Pug.ECS.Components.dll'
    $groups='CoreKeeperServer_Data/Managed/Pug.ECS.SystemGroups.dll'
    $primaryDigest=(Get-FileHash -LiteralPath (Join-Path $runtime $primary) -Algorithm SHA256).Hash.ToLowerInvariant()
    switch ($primaryDigest) {
        { $_ -in @('631b58cfb806e838bc0c770963b3ec13edeba368007e2ad91e280bd7bf8ad2b0','74836f1660d8e3dd9f7893fecf7a10827dff7c92a73d76139ff6cb5c93544c23') } {
            $expected[$primary]=$primaryDigest
            $expected[$entities]='e4f03d5dcc4547f2730218fd128e918a26d24590f31b827d334c09a0de2e762a'
            $expected[$components]='c2822ba48eec76430167963ddfd885eb2d5225cf5193850f1833583a27401d0f'
        }
        '042b6db4b62a34c5354b19e478302b723b3c89a4e6c6912ffd0ce91c78311938' {
            $expected[$primary]='042b6db4b62a34c5354b19e478302b723b3c89a4e6c6912ffd0ce91c78311938'
            $expected[$entities]='d73687d44b81ceccb1f0416cd373d75e2dc58d8d998ed26310e31f48650a6c1d'
            $expected[$components]='564660969f1c3630fbe6e133e118ced32906682bc8b53839a139211cc4fd177f'
            $expected['CoreKeeperServer_Data/Managed/PugMod.SDK.Runtime.dll']='6f1bd3ea3c46c7e6392c42f27bca6baf1bfb13a4eaa89756941eb51e193e7664'
        }
        { $_ -in @('255071580fed4d6ff31c713a6b6e57e3ee4da4f39b0aedea30ba75af719ccf70','b687127873be72230e586dcdd0822950b6eab0471d4e55c263d0c09ef1cba713') } {
            $expected[$primary]=$primaryDigest
            $expected[$entities]='bcd59ce2bc10f1269fcbabe8787e1a50dc7ad55b32def09e2a36710433921698'
            $expected[$components]='de19cd1a4e2ca3e3b1de6fced68d7293a0b6ab992899202bbe1d587b5f2b8554'
            $expected['CoreKeeperServer_Data/Managed/PugMod.SDK.Runtime.dll']='9bfd90a44be0deee7611447d956a4a20c2d788f9cd5415240198efbf7898dbc1'
            $expected[$groups]='3bb28694146109d84eedda2c2304e48bf34cad8c03f252dead8ef1ea50a5582f'
        }
        '3345ee780cf91988cf189d57e2f9efb98c1aba5a70c3a9d0d23793ce27fde709' {
            $expected[$primary]=$primaryDigest
            $expected[$entities]='81d2778e6a89cbbe033c56a2dd89a2d96331729e59491a862b43be028ef00d6d'
            $expected[$components]='546a070f9bbe87c4749a06d6c17dfd91f97fa45412228f8bc6ee1aaff1901eaa'
            $expected['CoreKeeperServer_Data/Managed/PugMod.SDK.Runtime.dll']='149fbe2991ea37912a15e256953c14a0d9065515afa7f18d27c77ee9df39aaa8'
            $expected[$groups]='85d56b8bb091b8b3cb7e84d17972207903751eebd945da0dc220f0b675a1009f'
        }
        '00ab56b820184a6641c520da101c94f10d0d397ac3ab06681758c926dab69df0' {
            $expected[$primary]=$primaryDigest
            $expected[$entities]='58d855449c256c961ba6d775a213873fd9fe873bd8b9a958c0d9b8bd98bb6c52'
            $expected[$components]='b5709f76a05a7f2957b361e3f27d8ee619811b4a6598e017140cb53917f57c8a'
            $expected['CoreKeeperServer_Data/Managed/PugMod.SDK.Runtime.dll']='fda91b9bceee1f9981c899e82cbff8d14e8e74e22cc2d5f4451c306ff5a2518b'
            $expected[$groups]='eeaa096a6037b814e571fff68c6665bed24cf58dfb45b1a4d208445fc1eadbc3'
        }
        default {throw 'Unsupported Core Keeper native package.'}
    }
    $source='CoreKeeperSave.cs'; $assembly='LanGame.CoreKeeper.Save.dll'
} else {
    if ($Module -eq 'vrising') {
        $manifest=Get-Content -LiteralPath (Join-Path $repository 'apps/desktop/src-tauri/assets/mod-loaders/vrising.json') -Raw | ConvertFrom-Json -AsHashtable
        $runtimePrefix='dotnet/';$sdkPrefix='BepInEx/core/'
        $sdk=@('BepInEx.Core.dll','BepInEx.Unity.IL2CPP.dll','0Harmony.dll','Il2CppInterop.Runtime.dll','Il2CppInterop.Common.dll')
        $source='VRisingSave.cs';$assembly='LanGame.VRising.Save.dll'
    } else {
        $manifest=Get-Content -LiteralPath (Join-Path $repository 'modules/sonsoftheforest/control/redloader.json') -Raw | ConvertFrom-Json -AsHashtable
        $runtimePrefix='_Redloader/dotnet/';$sdkPrefix='_Redloader/net6/'
        $sdk=@('RedLoader.dll','SonsSdk.dll');$source='SonsSave.cs';$assembly='LanGame.Sons.Save.dll'
    }
    $expected=@{}
    foreach($path in $manifest.files.Keys) {
        $name=[IO.Path]::GetFileName($path)
        if ($path.StartsWith($runtimePrefix,[StringComparison]::Ordinal) -and $path.Substring($runtimePrefix.Length) -eq $name -and
            !$name.EndsWith('.Native.dll',[StringComparison]::Ordinal) -and ($name -like 'System.*.dll' -or $name -in @('mscorlib.dll','netstandard.dll','Microsoft.CSharp.dll'))) {$expected[$path]=$manifest.files[$path]}
    }
    foreach($name in $sdk) {$path=$sdkPrefix+$name;$expected[$path]=$manifest.files[$path]}
}
foreach($path in ($expected.Keys | Sort-Object)) {
    $file=Join-Path $runtime $path
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expected[$path]) {throw "SDK identity mismatch: $path"}
    if ($Module -ne 'corekeeper' -or $path -notin @($primary,$entities,$components,$groups)) {$references.Add('/reference:'+$file)}
}
$arguments=@('/nologo','/noconfig','/target:library','/langversion:5','/warnaserror+')
if ($Module -eq 'corekeeper') {foreach($name in @('System.dll','System.Core.dll')) {$arguments+='/reference:'+(Join-Path (Split-Path $compiler) $name)}}
else {$arguments+=@('/nostdlib+','/warnaserror-:1701')}
$arguments+='/out:'+(Join-Path $output $assembly)
$arguments+=$references.ToArray()
if ($Module -eq 'sonsoftheforest') {$arguments+='/resource:'+(Join-Path $repository 'modules/sonsoftheforest/control/manifest.json')+',LanGame.Sons.manifest.json'}
$arguments+=@((Join-Path $PSScriptRoot 'SaveProtocol.cs'),(Join-Path $PSScriptRoot 'SaveFiles.cs'),(Join-Path $repository "modules/$Module/control/$source"))
if ($Module -eq 'corekeeper') {
    $arguments+=Join-Path $PSScriptRoot 'CoreKeeperSaveNative.cs'
} elseif ($Module -eq 'sonsoftheforest') {
    $arguments+=Join-Path $repository 'modules/sonsoftheforest/control/SonsSaveCompletion.cs'
}
& $compiler $arguments
if ($LASTEXITCODE -ne 0) {throw "Fixed extension compilation failed ($LASTEXITCODE)."}
Write-Output (Join-Path $output $assembly)
