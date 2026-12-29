# 存档导入 / Save import

[简体中文](#简体中文) | [English](#english)

## 简体中文

在服务器实例的 **维护 → 导入存档** 中选择来源文件并检查导入内容。

42 款游戏中，39 款支持迁入已有专服存档或指定的持久数据。Squad 没有持久世界存档。《求生之路 2》原版战役请在配置中选择起始地图，无法恢复上一局的装备与玩家位置。

Tabletop Simulator 的专服与客户端共用当前 Windows 账户下的 `Documents/My Games/Tabletop Simulator`。管理器不接管该目录，也不提供自动导入、槽位切换或桌游存档备份。请另外备份这个目录，实例归档也不包含它。请用独立 Windows 账户，按随服的 `DEDICATED-SERVER-COMMANDS.txt` 从 `Saves` 加载可信的桌面 JSON，或选择创意工坊桌面。

| 游戏 | 导入范围与必要条件 |
| --- | --- |
| Arma Reforger | 先在配置中开启「继续最近的存档」，核对场景 ID。选择 profile/.save/game，保留完整的存档点和 WorldState，排除 ownerToken.bin |
| Bellwright | 选择 Saved/SaveGames，保留与世界名匹配的 `<世界名>_auto.sav` 及备份 |
| ICARUS | 选择 Prospects，保留与 ProspectID 匹配的原始 JSON 文件名。将 LoadProspect 设为任务名。若要进入大厅选择任务，请清空 LoadProspect 并关闭 ResumeProspect |
| StarRupture | 选择 SaveGames，保留目标会话目录内同名的 .sav 和 .met。未指定文件时选择修改时间最新的完整存档。时间相同时，先在配置中保存要导入的 .sav 文件名。导入完成前无法启动该存档 |
| ARK ASE / ASA | 当前地图、玩家和部落；来源服务器 ID 映射到目标实例，集群数据另行处理 |
| Conan Exiles | 原生 game_0.db 或旧 Game.db；由游戏执行版本升级 |
| Garry's Mod | 在 Sandbox 中选原地图和非空的 `sbox_persist` 标识。选择可信的 `garrysmod/data/persist` 目录，只替换匹配的 `<地图>_<标识>.txt`（上限 1 MiB）。空页会清除该组道具。客户端场景、`sv.db` 和插件数据另行处理 |
| HumanitZ | 完整 SaveGames，匹配 SaveName |
| 我的世界基岩版 | 选择单个世界目录，保留 `level.dat` 和完整的 `db`。只替换 `worlds/<level_name>`，其他世界保留。Java 版世界需另行转换 |
| Nightingale | Offline 世界、Profiles 及配套 CurrentDeploy 选择 |
| Project Zomboid | 多人世界与角色记录；登录账户库不迁入，使用原用户名及 SteamID |
| SCUM | 原生专服 SaveFiles 数据库 |
| Soulmask | Level01_Main 专服世界，其他地图转换另行处理 |
| RimWorld Together | 完整 Assets，保留用户名与聚落关联 |
| Rust | 世界、地图与玩家数据库；保留目标 cfg 和 Rust+ 身份 |
| Satisfactory | 世界 .sav；启动后经游戏内 Server Manager 选择加载 |
| 7 Days to Die | 选中世界与配套 GeneratedWorlds；匹配真实地图名和存档名 |
| Sons of the Forest / The Forest | 选中专服槽位；启动方式必须为 Continue |
| 太空工程师 | 选择含未压缩 `Sandbox.sbc` 和 `SANDBOX_0_0_0_.sbs` 的完整世界目录，仅替换 `data/Saves/<world_name>`。保留随附的 `Sandbox_config.sbc`、体素和备份。仅有 `.sbsB5` 缓存无法恢复世界 |
| The Isle（Evrima） | 正常关闭同版本的两端专服，选择 `TheIsle/Saved/PlayerData`，将同次停服的 `TheIslePersistence.db` 和 `TheIslePersistence.counter` 成对迁入。排除旧版 `.sav`、配置及日志。若有 `-wal` 等数据库日志，请重新正常停服取档，切勿删除日志 |
| Unturned | 成套 Level 与 Players，匹配地图 |
| Windrose | 停服后的完整 Default；配置与原生世界 ID 一致 |

迁移**基岩版附加包**时，保留可信世界目录中的 `behavior_packs`、`resource_packs` 和对应的 [`world_behavior_packs.json`、`world_resource_packs.json`](https://learn.microsoft.com/en-us/minecraft/creator/documents/createaworldtemplate?view=minecraft-bedrock-stable#variation-add-on-packs)。[服务器根目录的共享包](https://learn.microsoft.com/en-us/minecraft/creator/documents/bedrockserver/getting-started?view=minecraft-bedrock-stable#shared-resource-and-behavior-packs)不随世界导入或存档备份迁移。请单独备份自行安装的共享包，按世界引用的版本补齐依赖，避免覆盖新版原厂文件。

**太空工程师**已有世界的 `Sandbox_config.sbc` 会覆盖 `Sandbox.sbc` 中的世界设置，导入时须保留同一次停服的文件。世界存档包含模组引用，导入前请确认模组仍可下载。需要变更时，先在独立副本上使用 [Keen 专服工具](https://www.spaceengineersgame.com/assign-admin-steam-xbox/)核对 `Steam:<ID>` 或 `mod.io:<ID>`、加载顺序和依赖，保存并停服后再导入。LanGame 不代管模组订阅。

**The Isle** 在 LGSM 实例中使用 `data/Saved/PlayerData`。从另一实例迁入时，先停服并将该目录复制到管理器目录之外。导入会替换全部玩家记录，保留目标服的 `PlayerBans.json`。恢复存档备份会还原整个 `PlayerData`，包括当时的封禁名单。整实例归档还会保留启动配置和日志，可能含有 EOS 凭据，请勿对外分享。

另外支持以下 15 款游戏的专服存档导入：Abiotic Factor、Astroneer、Barotrauma、Core Keeper、Don't Starve Together、Enshrouded、Minecraft Java、Necesse、Palworld、Return to Moria、Romestead、RuneScape: Dragonwilds、Terraria、Valheim、V Rising。

单机转专服的限制单独显示：ARK、Palworld、HumanitZ 等原房主身份不会自动转换；SCUM 单机转换不支持；Nightingale 的单机迁移按游戏自己的流程进行。支持本地世界文件迁入，也不代表版本、Mod 或角色身份已完成转换。

导入要求双方停服，检查后确认；自动建立可恢复的导入前备份，保留来源及目标服务器配置。七日杀世界和生成地图分别备份、分别计算保留数量，失败时两个导入范围一起回滚。布局和文件校验不能替代启动游戏后核对世界与玩家。

逐游戏限制与原始资料保留在 [存档支持数据](../apps/desktop/src/save-import/guides.json)，界面按当前游戏展示。

## English

Choose the source files in the server instance under **Maintenance → Import save** and review what will be imported.

Of the 42 games, 39 support importing existing dedicated-server saves or specific persistent data. Squad has no persistent world save. For a vanilla Left 4 Dead 2 campaign, select the starting map in Configuration. This cannot restore equipment or player positions from the previous match.

Tabletop Simulator shares `Documents/My Games/Tabletop Simulator` between the dedicated server and client under the current Windows account. LanGame leaves this folder alone and offers no automatic import, slot switching or table backups. Back it up separately, as instance archives also exclude this folder. Use a separate Windows account and follow the bundled `DEDICATED-SERVER-COMMANDS.txt` to load a trusted table JSON from `Saves` or choose a Steam Workshop table.

| Game | Import scope and requirements |
| --- | --- |
| Arma Reforger | Enable Resume Latest Save in Configuration, then select profile/.save/game for the configured scenario. Keep each savepoint and WorldState intact and exclude ownerToken.bin |
| Bellwright | Select Saved/SaveGames with the matching `<world>_auto.sav` and its backups |
| ICARUS | Select Prospects and keep original JSON filenames matching ProspectID. Set LoadProspect to the prospect name. To choose in the lobby, clear LoadProspect and disable ResumeProspect |
| StarRupture | Select SaveGames with the session directory and matching .sav and .met pairs. A blank filename selects the newest complete pair by .sav modification time. For ties, save the desired .sav filename in Configuration before importing. Startup requires the selected pair to be present |
| ARK ASE / ASA | Current map, players and tribes; source server IDs are mapped to the target instance, cluster data is handled separately |
| Conan Exiles | Native game_0.db or legacy Game.db; the game performs the version upgrade |
| Garry's Mod | Select Sandbox, the original map and a nonempty `sbox_persist` ID. Choose a trusted `garrysmod/data/persist` folder. Only the matching `<map>_<ID>.txt` file is replaced (1 MiB limit). Empty pages clear the props on that page. Handle client scenes, `sv.db` and add-on data separately |
| HumanitZ | Complete SaveGames matching SaveName |
| Minecraft Bedrock | Select one world with `level.dat` and the complete `db` directory. Only `worlds/<level_name>` is replaced. Other worlds are retained. Java Edition worlds require separate conversion |
| Nightingale | Offline world, Profiles and the matching CurrentDeploy selection |
| Project Zomboid | Multiplayer world and character records; the login account database is not imported, original usernames and SteamIDs are used |
| SCUM | Native dedicated-server SaveFiles database |
| Soulmask | Level01_Main dedicated world; other map conversion is handled separately |
| RimWorld Together | Complete Assets, preserving username and settlement association |
| Rust | World, map and player databases; target cfg and Rust+ identity are preserved |
| Satisfactory | World .sav; loaded through the in-game Server Manager after startup |
| 7 Days to Die | Selected world and matching GeneratedWorlds; real map and save names must match |
| Sons of the Forest / The Forest | Selected dedicated slot; start mode must be Continue |
| Space Engineers | Select a complete world folder with uncompressed `Sandbox.sbc` and `SANDBOX_0_0_0_.sbs`. Only `data/Saves/<world_name>` is replaced. Keep any `Sandbox_config.sbc`, voxel files and backups together. The `.sbsB5` cache alone cannot restore the world |
| The Isle (Evrima) | Shut down both servers on matching builds. Select `TheIsle/Saved/PlayerData` with `TheIslePersistence.db` and `TheIslePersistence.counter` from the same shutdown. Exclude old `.sav` files, configuration and logs. If database journals such as `-wal` remain, shut down cleanly and take a fresh copy. Never discard the journals |
| Unturned | Matching Level and Players set for the map |
| Windrose | Complete Default after the server stops; configuration and native world ID must match |

**Bedrock add-ons** travel with a trusted world when you include its `behavior_packs`, `resource_packs` and corresponding [`world_behavior_packs.json` and `world_resource_packs.json`](https://learn.microsoft.com/en-us/minecraft/creator/documents/createaworldtemplate?view=minecraft-bedrock-stable#variation-add-on-packs). World imports and save backups exclude [shared packs in the server root](https://learn.microsoft.com/en-us/minecraft/creator/documents/bedrockserver/getting-started?view=minecraft-bedrock-stable#shared-resource-and-behavior-packs). Back up custom shared packs separately and restore the versions the world requires without overwriting updated game files.

**Space Engineers mods** are referenced by the world save. Check that the downloads are still available. Keep `Sandbox_config.sbc` and `Sandbox.sbc` from the same shutdown because the former overrides the checkpoint settings when present. To change mods, work on a separate copy with [Keen’s dedicated server tool](https://www.spaceengineersgame.com/assign-admin-steam-xbox/). Check the `Steam:<ID>` or `mod.io:<ID>` entries, load order and dependencies, then save and stop the server before importing. LanGame does not manage subscriptions.

**The Isle** uses `data/Saved/PlayerData` in LGSM. To transfer from another instance, stop it and copy that folder outside the manager’s directories first. Import replaces all player records and keeps the destination’s `PlayerBans.json`. Restoring a save backup restores the entire `PlayerData` directory, including its ban list as of the backup date. Keep full instance archives private. They also retain startup configuration and logs that may contain EOS credentials.

Dedicated-server save import is also supported for these 15 games: Abiotic Factor, Astroneer, Barotrauma, Core Keeper, Don't Starve Together, Enshrouded, Minecraft Java, Necesse, Palworld, Return to Moria, Romestead, RuneScape: Dragonwilds, Terraria, Valheim, V Rising.

Single-player-to-dedicated limits are shown separately: original host identities for ARK, Palworld, HumanitZ and others are not converted automatically; SCUM single-player conversion is not supported; Nightingale single-player migration follows the game's own process. Support for importing local world files does not mean versions, Mods or character identities have been converted.

Import requires both servers to be stopped and is confirmed after review. A recoverable pre-import backup is created automatically and source and target server configurations are preserved. 7 Days to Die worlds and generated maps are backed up and retained separately, and both scopes roll back together on failure. Layout and file checks do not replace verifying the world and players after starting the game.

Per-game limits and original references are kept in the [save support data](../apps/desktop/src/save-import/guides.json); the interface shows the entry for the current game.
