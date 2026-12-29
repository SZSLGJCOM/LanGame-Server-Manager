# 支持的游戏 / Supported games

[简体中文](#简体中文) | [English](#english)

## 简体中文

LanGame Server Manager 支持以下 42 款游戏。安装方式、联机要求和存档支持因游戏而异。下表的模块链接指向对应的配置和启动参数。

[首次开服要求](server-configuration.md#首次开服要求) · [各游戏的 Mod 支持](server-configuration.md#各游戏的-mod-支持) · [玩家管理](player-center-capability-matrix.md) · [存档导入](game-save-import.md#简体中文)

| 游戏 | 模块 |
| --- | --- |
| 7 Days to Die | [`sevendaystodie`](../modules/sevendaystodie/) |
| Abiotic Factor | [`abioticfactor`](../modules/abioticfactor/) |
| ARK: Survival Ascended | [`arksurvivalascended`](../modules/arksurvivalascended/) |
| ARK: Survival Evolved | [`arksurvivalevolved`](../modules/arksurvivalevolved/) |
| Arma Reforger | [`armareforger`](../modules/armareforger/) |
| ASTRONEER | [`astroneer`](../modules/astroneer/) |
| Barotrauma | [`barotrauma`](../modules/barotrauma/) |
| Bellwright | [`bellwright`](../modules/bellwright/) |
| Conan Exiles Enhanced | [`conanexiles`](../modules/conanexiles/) |
| Core Keeper | [`corekeeper`](../modules/corekeeper/) |
| Don't Starve Together | [`dontstarve`](../modules/dontstarve/) |
| Enshrouded | [`enshrouded`](../modules/enshrouded/) |
| Garry's Mod | [`garrysmod`](../modules/garrysmod/) |
| HumanitZ | [`humanitz`](../modules/humanitz/) |
| ICARUS | [`icarus`](../modules/icarus/) |
| Left 4 Dead 2 | [`left4dead2`](../modules/left4dead2/) |
| Minecraft Bedrock | [`minecraftbedrock`](../modules/minecraftbedrock/) |
| Minecraft Java | [`minecraft`](../modules/minecraft/) |
| Necesse | [`necesse`](../modules/necesse/) |
| Nightingale | [`nightingale`](../modules/nightingale/) |
| Palworld | [`palworld`](../modules/palworld/) |
| Project Zomboid | [`projectzomboid`](../modules/projectzomboid/) |
| RimWorld Together | [`rimworld`](../modules/rimworld/) |
| Romestead | [`romestead`](../modules/romestead/) |
| RuneScape: Dragonwilds | [`runescapedragonwilds`](../modules/runescapedragonwilds/) |
| Rust | [`rust`](../modules/rust/) |
| Satisfactory | [`satisfactory`](../modules/satisfactory/) |
| SCUM | [`scum`](../modules/scum/) |
| Sons Of The Forest | [`sonsoftheforest`](../modules/sonsoftheforest/) |
| Soulmask | [`soulmask`](../modules/soulmask/) |
| Space Engineers | [`spaceengineers`](../modules/spaceengineers/) |
| Squad | [`squad`](../modules/squad/) |
| StarRupture | [`starrupture`](../modules/starrupture/) |
| Tabletop Simulator | [`tabletopsimulator`](../modules/tabletopsimulator/) |
| Terraria | [`terraria`](../modules/terraria/) |
| The Forest | [`theforest`](../modules/theforest/) |
| The Isle (Evrima) | [`theisle`](../modules/theisle/) |
| The Lord of the Rings: Return to Moria | [`returntomoria`](../modules/returntomoria/) |
| Unturned | [`unturned`](../modules/unturned/) |
| V Rising | [`vrising`](../modules/vrising/) |
| Valheim | [`valheim`](../modules/valheim/) |
| Windrose | [`windrose`](../modules/windrose/) |

### 安装与首次开服

通过 LanGameCMD 安装 Steam 专服。部分游戏需要有下载权限的账号。各项设置见[服务器配置](server-configuration.md#简体中文)，安装和更新模组前请查看[Mod 管理](mod-management.md#简体中文)。

- **我的世界基岩版**使用 [Minecraft 官方专服](https://www.minecraft.net/en-us/download/server/bedrock)，与 Java 版分开安装。允许名单默认开启且为空，首次联机前请添加玩家的 Xbox 玩家代号。
- **太空工程师**可以匿名下载，仍须满足[游戏许可要求](server-configuration.md#首次开服要求)。新世界名会创建新存档，继续游戏时请选择已有世界。
- **Garry’s Mod 和求生之路 2** 按局域网模式启动。玩家可在游戏控制台输入 `connect 主机地址:端口` 加入。
- **恐龙岛**的专服和客户端都要选择 `evrima` 分支。首次启动前请按[开发者开服说明](https://steamcommunity.com/app/376210/discussions/17/5315953514596839550/)准备实例的 `data/Engine.ini`。
- **Tabletop Simulator** 通过 Steam 中继连接，开服需要[两枚主机令牌](server-configuration.md#tabletop-simulator-主机凭据)。同一 Windows 账号下的客户端和专服共用存档，请单独备份 `Documents/My Games/Tabletop Simulator`。实例归档不包含该目录。

**Arma Reforger 授权范围**　Bohemia 的[支持说明](https://www.bohemia.net/en/support/arma-reforger)列出了本地和第三方托管方式。[专服许可协议](https://store.steampowered.com/eula/1874900_eula_1)另有限制，涉及与第三方软件联用、商业用途和再分发。使用外部管理器前，请向 Bohemia 确认授权范围。LanGame 通过 SteamCMD 获取专服，安装包不含游戏程序。

### Windows 实测范围（2026-12-29）

基岩版、太空工程师、求生之路 2、Garry’s Mod 和恐龙岛在独立临时库中使用真实专服，绑定回环地址。管理器完成 28 次启动和正常关服，每次均通过就绪检查并以 0 退出。五款均模拟了归档恢复中断，重试后核对了配置、存档和程序内容。测试用替身代替防火墙写入，未验证系统防火墙、外部可达性或真人加入。

| 专服与构建 | 已验证 | 范围限制 |
| --- | --- | --- |
| 我的世界基岩版 `1.26.71.1` | 从空库官方下载，重启、存档恢复、程序维护及归档恢复后共启动 5 次。恢复 7 个存档文件 | 允许名单用测试玩家代号验证 |
| 太空工程师 `26815074` | 启动 4 次，恢复 18 个存档文件。每次通过专服新日志确认世界加载，检查 Steam 查询响应和 Ctrl+C 关服 | 空服查询无法确认真人身份 |
| 求生之路 2 `26770943` | 启动 3 次，覆盖重启与归档后恢复。使用 RCON 发送 `quit` | 空服未产生可用于恢复的玩家存档 |
| Garry’s Mod `27128718` | 默认配置启动 3 次，启用沙盒持久化后启动 4 次。恢复 1 个数据文件并重新开服。使用伪控制台发送 `quit` | 空服备份验证了文件还原。标记物件跨重启读回另见[沙盒实测](../modules/garrysmod/config-sources.toml) |
| Tabletop Simulator `27741382` | 经 Steam 客户端取得工具，在断网沙盒验证参数和失败提示。两次发送 `WM_CLOSE` 后均正常退出 | 未使用真实主机令牌。在线开桌、加入、游戏内权限和对局保存仍待验证 |
| 恐龙岛（Evrima） `27525464` | 固定版本启动 4 次，另从空库安装后启动 5 次，覆盖重启、存档恢复、程序校验和归档恢复。每次均加载 Gateway、监听指定 UDP 端口并通过 Unreal 控制台 `quit` 正常退出。另测停服后成对导入玩家库 | 仅核对空服文件内容。未验证有玩家的存档、公开列表或管理操作 |

太空工程师、求生之路 2、Garry’s Mod 和恐龙岛的固定版本测试使用已下载的官方专服副本。恐龙岛还通过 LanGameCMD 匿名安装到空库，5 次启动前均完成自动更新检查，校验后仍使用 `evrima` 构建 `27525464`。本次没有跨版本升级。复测方法见[开发指南](development.md)。

## English

LanGame Server Manager supports the following 42 games. Installation, networking, and save support vary by game. Each module links to its configuration and launch parameters.

[First launch requirements](server-configuration.md#first-launch-requirements) · [Mod support by game](server-configuration.md#mod-support-by-game) · [Player management](player-center-capability-matrix.md#english-summary) · [Save import](game-save-import.md#english)

| Game | Module |
| --- | --- |
| 7 Days to Die | [`sevendaystodie`](../modules/sevendaystodie/) |
| Abiotic Factor | [`abioticfactor`](../modules/abioticfactor/) |
| ARK: Survival Ascended | [`arksurvivalascended`](../modules/arksurvivalascended/) |
| ARK: Survival Evolved | [`arksurvivalevolved`](../modules/arksurvivalevolved/) |
| Arma Reforger | [`armareforger`](../modules/armareforger/) |
| ASTRONEER | [`astroneer`](../modules/astroneer/) |
| Barotrauma | [`barotrauma`](../modules/barotrauma/) |
| Bellwright | [`bellwright`](../modules/bellwright/) |
| Conan Exiles Enhanced | [`conanexiles`](../modules/conanexiles/) |
| Core Keeper | [`corekeeper`](../modules/corekeeper/) |
| Don't Starve Together | [`dontstarve`](../modules/dontstarve/) |
| Enshrouded | [`enshrouded`](../modules/enshrouded/) |
| Garry's Mod | [`garrysmod`](../modules/garrysmod/) |
| HumanitZ | [`humanitz`](../modules/humanitz/) |
| ICARUS | [`icarus`](../modules/icarus/) |
| Left 4 Dead 2 | [`left4dead2`](../modules/left4dead2/) |
| Minecraft Bedrock | [`minecraftbedrock`](../modules/minecraftbedrock/) |
| Minecraft Java | [`minecraft`](../modules/minecraft/) |
| Necesse | [`necesse`](../modules/necesse/) |
| Nightingale | [`nightingale`](../modules/nightingale/) |
| Palworld | [`palworld`](../modules/palworld/) |
| Project Zomboid | [`projectzomboid`](../modules/projectzomboid/) |
| RimWorld Together | [`rimworld`](../modules/rimworld/) |
| Romestead | [`romestead`](../modules/romestead/) |
| RuneScape: Dragonwilds | [`runescapedragonwilds`](../modules/runescapedragonwilds/) |
| Rust | [`rust`](../modules/rust/) |
| Satisfactory | [`satisfactory`](../modules/satisfactory/) |
| SCUM | [`scum`](../modules/scum/) |
| Sons Of The Forest | [`sonsoftheforest`](../modules/sonsoftheforest/) |
| Soulmask | [`soulmask`](../modules/soulmask/) |
| Space Engineers | [`spaceengineers`](../modules/spaceengineers/) |
| Squad | [`squad`](../modules/squad/) |
| StarRupture | [`starrupture`](../modules/starrupture/) |
| Tabletop Simulator | [`tabletopsimulator`](../modules/tabletopsimulator/) |
| Terraria | [`terraria`](../modules/terraria/) |
| The Forest | [`theforest`](../modules/theforest/) |
| The Isle (Evrima) | [`theisle`](../modules/theisle/) |
| The Lord of the Rings: Return to Moria | [`returntomoria`](../modules/returntomoria/) |
| Unturned | [`unturned`](../modules/unturned/) |
| V Rising | [`vrising`](../modules/vrising/) |
| Valheim | [`valheim`](../modules/valheim/) |
| Windrose | [`windrose`](../modules/windrose/) |

### Installation and first launch

Use LanGameCMD to install Steam servers. Some games require a Steam account with access to the server tool. See [server configuration](server-configuration.md#english) for settings and [Mod management](mod-management.md#english) for installation and updates.

- **Minecraft Bedrock** uses the [official Minecraft server](https://www.minecraft.net/en-us/download/server/bedrock) and installs separately from Java. The allowlist starts enabled and empty. Add each player's Xbox gamertag before they join.
- **Space Engineers** allows anonymous downloads and requires a [valid game license](server-configuration.md#first-launch-requirements). A new world name creates a separate save. To resume a game, select the existing world.
- **Garry’s Mod and Left 4 Dead 2** run in LAN mode. Players can enter `connect <host>:<port>` in the game console to join.
- **The Isle** requires the `evrima` branch on both the server and the client. Before the first launch, prepare the instance’s `data/Engine.ini` using the [developer’s guide](https://steamcommunity.com/app/376210/discussions/17/5315953514596839550/).
- **Tabletop Simulator** connects through Steam relays and requires [two host tokens](server-configuration.md#tabletop-simulator-host-credentials). The game and servers under the same Windows account share saves. Back up `Documents/My Games/Tabletop Simulator` separately. Instance archives exclude that directory.

**Arma Reforger licensing**  Bohemia's [support page](https://www.bohemia.net/en/support/arma-reforger) describes local and third-party hosting. The [server EULA](https://store.steampowered.com/eula/1874900_eula_1) restricts use with third-party software, commercial use and redistribution. Confirm permission with Bohemia before using an external manager. LanGame obtains the server through SteamCMD and ships no game binaries.

### Windows verification on 2026-12-29

Bedrock, Space Engineers, Left 4 Dead 2, Garry’s Mod and The Isle ran on loopback in disposable libraries. All 28 launches passed readiness checks and all shutdowns returned exit code 0. For each server the tests interrupted archive restoration, recovered and compared configuration, save and program contents. A test double handled Windows Firewall changes. Firewall behavior, external connectivity and client joins remain unverified.

| Dedicated server and build | Verified | Limits |
| --- | --- | --- |
| Minecraft Bedrock `1.26.71.1` | Official download to an empty library and five launches covering restart, save restore, program maintenance and archive recovery. Restored seven save files | Allowlist tested with a synthetic gamertag |
| Space Engineers `26815074` | Four launches, 18 restored save files, world loading confirmed in each new native log, Steam queries and Ctrl+C shutdown | Empty server queries do not establish player identity |
| Left 4 Dead 2 `26770943` | Three launches including restart and archive recovery. Sent `quit` via RCON | No player saves were available to restore on the empty server |
| Garry’s Mod `27128718` | Three default launches and four with Sandbox persistence enabled. Restored one data file and relaunched. Sent `quit` via the pseudoconsole | The empty server verified file restoration. A [separate Sandbox test](../modules/garrysmod/config-sources.toml) verified that a marked prop survived a restart |
| Tabletop Simulator `27741382` | Installed with the Steam client. Tested argument handling and failure messages in an offline sandbox. Two `WM_CLOSE` shutdowns returned exit code 0 | No live host tokens. Hosting, joining, administrator privileges and session saves remain unverified |
| The Isle (Evrima) `27525464` | Four pinned launches and five after installation into an empty library, covering restart, save restore, file validation and archive restore. Each loaded Gateway, bound the selected UDP port and exited normally via Unreal console `quit`. Also imported the stopped server’s paired player files | Compared empty-server files only. Populated saves, public discovery and administration remain unverified |

Pinned runs used official copies for Space Engineers, Left 4 Dead 2, Garry’s Mod and The Isle. For The Isle, LanGameCMD also installed the server anonymously into an empty library. All five automatic pre-start update checks completed. Validation kept the `evrima` branch at build `27525464`. An upgrade between different builds remains untested. See the [development guide](development.md#english) to repeat the tests.
