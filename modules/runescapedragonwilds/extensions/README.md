# Dragonwilds 玩家扩展安装

LanGame 使用独立的 `LgsmPlayerQuery` Lua 扩展读取专服当前连接名单。加载器由官方 UE4SS 核心和本目录脚本构建的 `version.dll` 代理组成。官方核心和代理随应用打包。独立运行副本在启动准备阶段校验内嵌发行包及必要文件，再部署代理、专用配置、Lua 脚本、启用标记和请求目录；首次准备无需下载加载器，也无需在开服机上安装编译器。

## 自动准备

2026-12-19 在 Windows build `27442398` 上连续两次开服，均读取到完整的空服名单。首次开服时请求立即保存，在定时保存前确认游戏写盘。停服后恢复刚才截取的存档，第二次开服成功加载。管理器的保存回执仍为“已请求”。此版本暂不支持在线封禁和解封，未实测多人连接或跨版本读档。[27442398 原生验证记录](../native-evidence/2026-12-19-public-build-27442398-native.json)

2026-12-11 验证了当晚发布的 Windows build `27267061`（`1.1.0.2`）。管理器支持新的专服程序哈希，可以读取当前名单、请求立即保存，并在重新开服时载入保存的世界。另用上一版本的测试存档验证了停服封禁与解封，两次新进程分别读到封禁与解封后的状态。运行中的封禁、解封均返回 `api_unavailable`，游戏的原生名单保留原值。[27267061 原生验证记录](../native-evidence/2026-12-11-public-build-27267061-native.json)

同日也验证了 Windows build `27119874`。使用测试世界两次开服，每次均取得两次完整的空服名单。手动保存后取得的新存档在下一次开服时成功加载。服务器拒绝了不存在的踢人目标。另用游戏已记录的合成 EOS 账号验证停服封禁和解封。管理器两次都保留了原始 INI，下一次开服分别读到该账号已封禁、已解封，对照账号始终保持封禁。该版本的在线封禁与解封桥不可用。[27119874 原生验证记录](../native-evidence/2026-12-11-public-build-27119874-native.json)

2026-11-22 的 build `26670300`（`1.0.2.2` / `++dominion+hotfix-CL-261625`）已完成静态 PE 契约核对（92 项断言、与 build `26574459` 的 8 个完整 unwind 函数归一化等价及三版实机 PE 只读回归），并在隔离 Windows 测试机的普通交互会话完成全套实服复验：生产加载器两轮启动均取得两次完整空名单并拒绝停服进程；当前唯一内嵌控制 DLL（`206336` 字节，`1f8bc0f3...`）通过合成 EOS 账号封禁（`false->true`）、新进程解封（`true->false`）、第三次新进程读回（`false->false`），三个进程树均经原生控制台 `quit` 正常退出 0；正式管理流程的四轮启停（耗时 `271.69s`）、备份和归档中断恢复以及停前精确手动存档检查点跨重启原生回读也全部通过，产品保存回执仍为“已请求”。详见[2026-11-22 静态记录](../native-evidence/2026-11-22-public-build-26670300-static.json)、[2026-11-22 原生证据](../native-evidence/2026-11-22-public-build-26670300-native.json)与 [evidence.json](evidence.json)；这些检查使用独立新世界，不覆盖真实玩家认证、踢出、封禁后连接或旧世界迁移。

2026-11-14 的 build `26574459` 已在隔离 Windows 测试机的普通用户会话复验：生产加载器两轮启动均取得两次完整空名单；当前内嵌控制 DLL 通过合成 EOS 账号封禁、新进程解封、第三次启动读回，三个进程树均正常退出 0。正式管理流程的四轮启动与停止、备份和归档恢复也通过，并独立验证了手动保存时截取的存档在新进程中加载；产品保存回执仍为“已请求”。详见[当前原生证据](../native-evidence/2026-11-14-public-build-26574459-native.json)。这些检查使用独立新世界，不覆盖真实玩家认证、踢出、封禁后连接或旧世界迁移。

点击启动后，加载器在游戏进程启动前准备，阶段和失败原因显示在启动日志。已运行的服务器不热装加载器，单独刷新玩家列表也不安装。下次正常停止并启动后生效。只处理独立运行副本，加载器接受 build `25811348`、`25991736`、`26087591`、`26161880`、`26419371`、`26574459`、`26670300`、`27119874`、`27267061`、`27442398` 的固定 Shipping 程序哈希。各玩家操作仍有独立的能力与版本检查。未知版本跳过自动安装，已归 LanGame 管理且哈希未改的旧代理会停用，游戏仍可原生启动。此时玩家查询、手动保存及依赖同一加载器的玩家操作不可用。不改动用户自己的加载器。

构建时由 `scripts/build_ue4ss_runtime.ps1` 获取固定官方资产，或通过 `LANGAME_UE4SS_ARCHIVE` 复用已校验的本地归档。两种输入均核对准确长度和 SHA-256，应用启动不再访问下载源；固定资产及哈希见 [SOURCE.md](SOURCE.md)。安装只取核心、许可证和必要 SDK backend，不启用官方示例 Mod、调试工具或其他扩展。代理随应用构建并内嵌，构建入口为 `scripts/build_dragonwilds_player_query.ps1`，源码缓存与产物位于 Cargo `OUT_DIR`。

安装记录文件归属和内容哈希，支持中断后继续准备；先准备完整核心与脚本，最后发布 `version.dll`。重复启动核对受管文件并复用。发现已有其他加载器时保留原配置；受管文件被修改时拒绝覆盖并报告冲突。未知游戏版本会停用归属明确且未被修改的旧代理，暂不提供依赖扩展的能力，并继续原生启动。共享程序、已有 Mod 环境或手动管理需求使用下方说明。

加载器准入、当前名单、手动保存和封禁分别校验。手动保存使用游戏反射接口；原生封禁桥接受 build `25811348`、`25991736`、`26161880`、`26419371`、`26574459`、`26670300`，build `26087591` 仍未取得独立原生配置。`26161880` 已核对当前二进制的调用与对象布局，并通过只读 PE 回归；该版本的实际封禁、解封和重启持久化尚待隔离实服验收。验证来源和许可范围见 [SOURCE.md](SOURCE.md)，保存请求与持久化确认的区别见 [保存契约](../control/LgsmPlayerControl/SAVE.md)。空服名单读取不能代替真实多人加入、退出、重连、平台认证与服主权限验收。

2026-11-10 已在 1.0.2 build `26419371`（Shipping SHA-256 `f7840d934fccb6f3ca0b01e781abf4463f3718ebb29418985cd9281bbd3a8fb2`）的隔离副本复验：生产加载器首次安装及两轮原生启动均取得完整空名单，测试 1 项通过、用时 18.10 秒。本次生产内嵌 `LgsmPlayerControl.dll` 的 SHA-256 为 `a1267a30b259c7fa2c9addb5c0e0d6d143a7c32cb4e708a736299d04fca432cf`；合成 EOS 账号经原生 INI importer 导入后，通过三次新进程完成封禁、重启读回后解封、再次重启读回，内存与 INI 标志一致，每轮均正常退出 0。机器记录见 [本次原生证据](../native-evidence/2026-11-10-public-build-26419371-native.json)。本次使用新版创建的世界，未验证跨版本旧存档，也未验证真人踢出、被封禁账号重连或客户端认证。

只读 `LgsmPlayerQuery` 中的数字标识仅区分本次运行的会话，不授予操作权限。另行准备的控制扩展使用完整原生 EOS 身份和当前连接授予动作，见下方“玩家操作”。`IsPlayerReady` 表达游戏就绪，不单独证明 EOS 账号认证。

## 构建专服代理

代理必须导出 Windows `version.dll` 的 API，不能把 `dwmapi.dll` 简单改名。本目录只构建官方代理生成器及必要依赖，不构建 UE4SS 核心，不使用 Nexus 的二进制或 RSDWTools 代码。

构建需要 64 位 Windows、64 位 PowerShell、CMake，以及带 C++ 工具和 Windows SDK 的 Visual Studio。已验证工具链为 CMake `4.2.1`、Visual Studio 2026、MSVC `19.51.36252.0` 和 Windows SDK `10.0.28000.0`。使用其他工具链时，生成的 DLL 哈希可能不同。

1. 从仓库根目录打开 PowerShell，准备仓库外的源码缓存目录和构建输出目录。
2. 首次运行时使用 `-DownloadSources`。脚本只从两个固定上游版本获取 [proxy-sources.json](proxy-sources.json) 列出的 32 个源码文件，并逐一验证 SHA-256 和 Git blob。已有文件哈希不符时停止并保留文件。

```powershell
$sourceDirectory = Read-Host '代理源码缓存目录完整路径（仓库外）'
$outputDirectory = Read-Host '代理构建输出目录完整路径（与源码目录分开）'
.\modules\runescapedragonwilds\extensions\build-proxy.ps1 `
    -SourceDirectory $sourceDirectory `
    -OutputDirectory $outputDirectory `
    -DownloadSources
```

源码准备完成后，同一命令去掉 `-DownloadSources` 即可离线构建。脚本仍会核对全部源码哈希，以及本机 `System32/version.dll` 的 Windows 签名。构建目录不能复用其他 CMake 项目。

成功后，输出目录包含：

- `bin/Release/version.dll`：安装到专服的代理。
- `bin/Release/LICENSE-UE4SS.txt` 和 `LICENSE-fmt.txt`：随代理保留的许可证。
- `proxy-build-evidence.json`：本次构建使用的源码清单哈希、系统 DLL 哈希、输出 DLL 哈希和退出码。

`proxy_generator.exe`、对象文件和导入库仅用于构建，无须安装到服务器。代理使用静态 C++ 运行库，只依赖 Windows 的 `KERNEL32.dll`、`USER32.dll` 和 `SHELL32.dll`。

## 手动首次安装

以下步骤用于**没有已有加载器的独立安装目录**。已有模组环境不要直接覆盖配置；使用下方「已有加载器」说明。

1. 在 LanGame 中停止目标实例，并确认所有使用同一安装目录的实例均已停止。
2. 下载官方固定资产 [UE4SS_v3.0.1-1125-g527a483b.zip](https://github.com/UE4SS-RE/RE-UE4SS/releases/download/experimental/UE4SS_v3.0.1-1125-g527a483b.zip)。它的 SHA-256 必须为 `4f9762f812329a640c8cfa14444c2bb97ecc213b8320bd4c5433383c3eef48f7`。官方 [`experimental-latest` 发布页](https://github.com/UE4SS-RE/RE-UE4SS/releases/tag/experimental-latest)是可移动 tag，不能用来定位固定的 `1125` 资产；下载链接本身也不能替代哈希核对。不自动替换成新版本，也不使用 `zDEV` 包。
3. 从仓库根目录运行以下 PowerShell 命令。目标安装目录必须包含 `RSDragonwildsServer.exe` 和实际专服程序。

```powershell
$ErrorActionPreference = 'Stop'
$extensionSource = (Resolve-Path -LiteralPath '.\modules\runescapedragonwilds\extensions').Path
$serverRoot = (Resolve-Path -LiteralPath (Read-Host 'Dragonwilds 专服安装目录完整路径')).Path
$zipPath = (Resolve-Path -LiteralPath (Read-Host '已保存的 UE4SS 1125 ZIP 完整路径')).Path
$proxyOutput = (Resolve-Path -LiteralPath (Read-Host '代理构建输出目录完整路径')).Path
$builtProxy = Join-Path $proxyOutput 'bin\Release\version.dll'
$buildEvidence = Get-Content -LiteralPath (Join-Path $proxyOutput 'proxy-build-evidence.json') -Raw | ConvertFrom-Json
$win64 = Join-Path $serverRoot 'RSDragonwilds\Binaries\Win64'
$loader = Join-Path $win64 'ue4ss'
$proxy = Join-Path $win64 'version.dll'

if (-not (Test-Path -LiteralPath (Join-Path $serverRoot 'RSDragonwildsServer.exe') -PathType Leaf) -or
    -not (Test-Path -LiteralPath (Join-Path $win64 'RSDragonwildsServer-Win64-Shipping.exe') -PathType Leaf)) {
    throw '目标不是完整的 Dragonwilds 专用服务器安装目录。'
}
if ((Test-Path -LiteralPath $proxy) -or (Test-Path -LiteralPath $loader) -or
    (Test-Path -LiteralPath (Join-Path $win64 'dwmapi.dll'))) {
    throw '目标已有加载器文件，安装已停止。'
}
$running = Get-CimInstance Win32_Process | Where-Object {
    $_.ExecutablePath -and $_.ExecutablePath.StartsWith(
        $serverRoot.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)
}
if ($running) { throw '目标目录仍有运行中的进程，请先停止对应实例。' }
if ((Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash -ne
    '4f9762f812329a640c8cfa14444c2bb97ecc213b8320bd4c5433383c3eef48f7') {
    throw 'UE4SS ZIP 与固定官方资产的哈希不符。'
}
if ($buildEvidence.ue4ss_commit -ne '527a483b63b4dd0104fe1ca1a3934a06b87fcfb2' -or
    $buildEvidence.build_exit_code -ne 0 -or
    (Get-FileHash -LiteralPath $builtProxy -Algorithm SHA256).Hash -ne $buildEvidence.proxy_sha256) {
    throw '代理文件与本目录构建脚本的成功记录不符。'
}

$extractRoot = Join-Path ([IO.Path]::GetTempPath()) ('langame-dragonwilds-loader-' + [Guid]::NewGuid().ToString('N'))
Expand-Archive -LiteralPath $zipPath -DestinationPath $extractRoot
New-Item -ItemType Directory -Path $loader | Out-Null
Copy-Item -LiteralPath $builtProxy -Destination $proxy
Copy-Item -LiteralPath (Join-Path $proxyOutput 'bin\Release\LICENSE-UE4SS.txt'),(Join-Path $proxyOutput 'bin\Release\LICENSE-fmt.txt') -Destination $loader
Copy-Item -LiteralPath (Join-Path $extractRoot 'ue4ss\UE4SS.dll'),(Join-Path $extractRoot 'ue4ss\LICENSE') -Destination $loader
Copy-Item -LiteralPath (Join-Path $extractRoot 'ue4ss\UE4SS_SDK_Backends') -Destination $loader -Recurse
Copy-Item -LiteralPath (Join-Path $extensionSource 'UE4SS-settings.ini') -Destination $loader
Get-FileHash -LiteralPath $proxy,(Join-Path $loader 'UE4SS.dll') -Algorithm SHA256
Write-Output ('解压目录：' + $extractRoot)
```

命令不复制默认 `Mods`、`mods.txt`、调试工具或原始 `dwmapi.dll`。官方核心 `ue4ss/UE4SS.dll` 的 SHA-256 应为 `91d5444f41d19d0bb502f0fbdc15d76421e20359e898caa39e41e134c8f87958`；代理哈希应与本次 `proxy-build-evidence.json` 一致。

4. 在 LanGame 中重新启动实例。启动准备阶段会生成 `ue4ss/Mods/LgsmPlayerQuery/enabled.txt`、`Scripts/main.lua` 和安装根目录下的 `langame_player_query/`。
5. 等待世界加载完成，再刷新玩家选项卡。空服应显示空名单；未就绪、扩展未加载或采集不完整时应显示错误，最后一次响应不能代替当前名单。

## 玩家操作

同一次启动准备还会安装单独归属的 `LgsmPlayerControl` 脚本和原生桥，复用只读名单扩展的固定加载器。玩家页可对当前在线账号执行踢出。支持原生封禁桥的版本还可以封禁当前在线账号，或通过“被封禁”名单或完整的 32 位小写十六进制 EOS 账号 ID 解除封禁。管理员身份由游戏内管理。

“封禁列表”读取本实例运行目录的 `RSDragonwilds/Saved/Config/WindowsServer/DedicatedServer.ini`，列出 `KnownPlayerList` 中 `bIsBanned=True` 的账号。运行中解封依赖当前版本的原生控制扩展。停止独立实例后，可在“手动查询”输入已在此服务器出现过的完整 EOS 账号，选择“下次启动时封禁”。解除封禁可以选择名单中的账号操作。两种持久变更均在下次启动时生效。管理器将原始 INI 备份到实例的 `config/native-ban-recovery`，只更改游戏已有记录的封禁标志，原子替换并读回。未知账号无法添加封禁，已有的权限和名称由游戏维护。名单刷新失败时，已显示的条目仅供查看。

在 build `27119874` 中，服主可通过游戏内管理页对已知玩家执行封禁和解封。实测发现该管理页通过玩家控制器提交管理请求，空服中没有玩家控制器。对已封禁合成账号发起管理器在线解封时，原生扩展返回 `api_unavailable`，两条测试账号的标志在正常关服后仍与原值一致。Jagex 说明运行中编辑配置会丢失。[官方架服指南](https://runescapedragonwilds.help.jagex.com/hc/en-gb/articles/45365343055249-Dedicated-Servers-How-to-Guide) · [实测记录](../native-evidence/2026-12-11-public-build-27119874-native.json)

在这个 Windows 构建上，游戏的 `OnPlayerLoggedIn` 广播只传入已登录玩家，没有拒绝参数。引擎允许在 C++ 的 `PreLogin` 阶段拒绝连接，但专服和固定 UE4SS 加载器未向 Lua 开放这一入口。Redpoint 文档中的 `RESTRICT_GAME_ACCESS` 需要 Epic 产品级制裁权限。管理器因此沿用游戏自己的封禁名单，运行中踢出只影响当次连接。[引擎准入契约](https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/Engine/AGameModeBase/PreLogin?application_version=5.6) · [UE4SS 动态委托](https://github.com/UE4SS-RE/RE-UE4SS/blob/527a483b63b4dd0104fe1ca1a3934a06b87fcfb2/docs/lua-api/classes/multicastdelegateproperty.md) · [Redpoint 网络认证](https://github.com/RedpointGames/docs/blob/main/docs/setup/networking/authentication.mdx#preventing-banned-players-from-connecting-to-servers)

Windows 第三方扩展 World Warden 2.1.12 公开了本机 HTTP 和 RCON 接口。作者说明各命令入口按角色解析目标、按 PSN 授权，安装步骤会替换管理器现有加载器占用的 `version.dll`。作者文档未说明独立服务账号能否按已保存的离线 EOS ID 操作，本次也未取得可实测的发布包。Takaro 的龙之荒野扩展仅支持 Linux，公开验证对应 build `27119874`。[World Warden 发布页](https://www.nexusmods.com/runescapedragonwilds/mods/795) · [Takaro 平台说明](https://takaro.io/docs/supported-games/official/dragonwilds)

控制扩展绑定当前服务器启动、连接、会话令牌和账号，在游戏线程调用原生接口。踢出需确认连接消失；封禁需同时确认离线、原生 `KnownPlayerList` 和实际 INI 标志；解封需确认两份名单标志。原生派发回执本身不表示成功。超时或结果未知时先刷新，不自动重发。

封禁与解封的 C++ 桥按 Shipping 完整 SHA-256 选择 build `25811348`、`25991736`、`26161880`、`26419371`、`26574459` 或 `26670300` 的原生入口，且只接受上述固定 UE4SS 核心。六个版本共用已核对的对象和参数布局；入口、类对象及虚表地址分别绑定各自版本，不扫描或猜测未知版本。其他游戏版本、归属文件改动或原生检查失败时不开放这两项操作；反射踢人和只读名单继续按各自能力检查。手动保存通过游戏原生反射接口提交，返回“已请求保存”，详见 [保存契约](../control/LgsmPlayerControl/SAVE.md)。停止后重新启动实例可准备当前应用的已验证文件，外来加载器和被修改的文件会保留并报告问题。不要在游戏运行时手动替换脚本或 DLL。

## 同网连接与邀请码

[官方专服说明](https://github.com/runescape/rsdw-dedicated/blob/main/README.md#joining-from-the-same-network)指出 Worlds 列表使用服务器公网地址；同一局域网应直接连接内网地址和游戏端口，公网访问还需要游戏与 Beacon UDP 端口可达。服务器出现在列表中不证明可加入。该说明解释网络连接失败，不能单独证明“角色类型不符”的根因；角色提示还需对照客户端选角模式及同一次连接的日志。

## 已有加载器与故障排查

对于已有加载器，LanGame 只在本目录专用配置匹配时准备名单脚本，不替换二进制、不覆盖已有配置或 `mods.txt`。其他模组可能使用不同的调度和生命周期设置，不能仅打开 `HookEngineTick` 后就认定兼容。已有加载器与已验证组合不一致时，使用独立安装目录和独立世界的实例。

首先查看 `RSDragonwilds/Binaries/Win64/ue4ss/UE4SS.log`。确认核心为 `527a483b`，日志包含 `Mod 'LgsmPlayerQuery' has enabled.txt, starting mod.`，且没有 Lua 加载错误。没有 UE4SS 日志时，检查 `version.dll` 是否与实际专服程序同目录，以及 `ue4ss/UE4SS.dll` 是否完整；专服不依靠默认 `dwmapi.dll` 启动加载器。

Lua 未自动准备时，检查是否通过 LanGame 重新启动、专用配置是否完整匹配。修改配置或替换 DLL 前停止实例。游戏或加载器升级后，已有验证结果不能证明新组合兼容；不要改用加入、退出日志拼接名单。
