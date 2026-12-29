# 玩家中心能力矩阵 / Player Center capability matrix

当前 42 款游戏中，34 款已声明在线名单采集器，其中部分接口需要额外配置、扩展或公开玩家名称。本表记录模块声明的采集方式和操作归属，不表示已对每款游戏执行真实在线服务器验收。契约测试根据模块清单、Schema、模拟投影和响应样本校验 42 款游戏；协议解析及传输边界由 Rust 测试验证。

## 展示与操作规则

- `structured`：提供实时快照，并可对后端绑定的目标执行清单中明确声明的行操作。
- `read_only`：提供实时名称或身份信息，行本身没有管理动作。名称不等同于可用于管理的账号 ID。
- `manual_id`：尚无可靠的实时名单解析器，保留需要手工输入目标的既有管理操作。
- `unsupported`：尚无可用的实时名单采集器和手工玩家操作；仍可显示有来源的在线人数。
- 访问名单独立于在线名单。管理员、白名单、封禁记录均不用于生成在线玩家。表中访问名单列记录 Schema 管理的名单；游戏原生封禁名单另见下文。
- 在线玩家均可选中查看已取得的身份、会话及其他详情。选择只读记录不授予管理权限；不可用操作显示具体原因，并与对应按钮建立可访问说明关联。
- 所有游戏的左侧选项卡只切换查看的名单；右侧操作区始终保留一份由模块能力决定的固定操作列表，不随在线、封禁或其他名单替换整区、隐藏操作或重复增加同名动作。当前列表、选中目标、身份、数据新鲜度、服务器状态和处理中状态只决定按钮是否可用。名单条目不会仅因保存了账号就获得在线动作权限，踢出等动作仍须匹配当前有效在线快照。
- 手工操作可与实时列表共存；列表触发动作、已绑定的行操作、访问名单消费的动作和广播不会重复出现在手工操作区。`pending_adapter` 下的运行管理动作不开放。

## 游戏原生封禁列表

玩家中心 header 的“封禁列表”与在线玩家列表并列。名单直接读取游戏自己的持久文件，停服或玩家离线后仍可查看；不会把它写成应用设置或在启动时重建。从列表解封要求成功刷新名单并选择精确原生身份，后端在执行前再次读取名单。除 Squad 外，解封要求服务器运行；Squad 修改持久文件，停服时也可操作，重启后生效。文件读取失败、未知格式或并发变化均不能显示为已确认的空名单。原生命令提交后重新读取名单，记录仍在或刷新失败时显示结果尚未确认，不把提交当作解封成功。

原先支持的手工 ID 解封仍通过“手动查询”使用同一个右侧按钮，名单读取失败不会移除该入口；由既有原生命令契约校验目标，仅报告命令已发送。Palworld 玩家 GUID 不能作为平台 UserID 解封，Squad 没有手工账号解封的原生命令，Dragonwilds 仍保留既有名单与扩展校验。

下表中的路径以实例实际运行程序目录为根，Necesse 的路径以实例目录为根。

| 游戏 | 原生持久来源 | 解封及身份边界 |
| --- | --- | --- |
| Conan Exiles | `ConanSandbox/Saved/blacklist.txt`；`原生ID:显示名` | 使用原生 ID 调用既有 `unbanplayer`，不把显示名或平台标签转换成账号。 |
| Palworld | `Pal/Saved/SaveGames/banlist.txt`；平台 UserID 与可选玩家 GUID | REST 解封只接收原生 UserID。仅有 GUID 的旧记录仍显示，但禁用解封，避免将 GUID 当作平台账号。 |
| RimWorld Together | `Assets/Users` 的玩家文件中的 `Username`、`IsBanned` | 通过原生 `pardon`；只投影用户名和封禁标记，不暴露密码、哈希或 IP。 |
| Soulmask | `WS/Saved/BlackAccountList.txt`；逐行 Steam64 或完整 `32hex\|32hex` | 原生 Source RCON `usp 1 0` 解封，`usp 1 1` 封禁；账号加引号，可信边界校验完整身份。未显式设置权限模式时启动默认 `-serverpm=2`，已有自定义组合保留。 |
| ARK ASA / ASE | `ShooterGame/Binaries/Win64/BanList.txt` | 两款原生注册 `UnbanPlayer`，默认相对 Win64 工作目录读写。ASA 格式 `id,name,expiry`，到期值为 Unix 秒，0 永久、严格 `now > expiry` 过期；缺失名称或到期列按原生默认值处理。ASE 按首个逗号分隔 ID 与完整名称，无逗号行不加载。重复账号以最后记录为准。ASA 已知 ID/其他显示名碰撞拒绝解封，防止原生名称 fallback。名单不复制给新实例，更新时保留。 |
| Squad | `SquadGame/ServerConfig/Bans.cfg`；Steam64 或 EOS 身份与到期时间 | 独占打开文件，保留原文恢复副本，只删除精确目标的记录。允许停服编辑；明确提示重启后生效，不自动重启，不把文件删除当作运行中缓存已解除。 |
| Necesse | `data/cfg/banned.cfg`；原生小写用户名或 authentication token | 原生 `unban` 接收原 token；该身份与在线玩家名称分开，不猜测 Steam64。 |
| Unturned | `Servers/<instance-id>/Server/Blacklist.dat`，原生 v2–v4 二进制 | 按原生到期规则读取有效 Steam 账号，使用既有 `Unban`；未知版本拒绝。IP、管理员、理由与硬件标识不进入名单 DTO。 |
| RuneScape: Dragonwilds | `DedicatedServer.ini` 的 `KnownPlayerList` | 保留原有 EOS 原生扩展、持久标记确认及解封流程。 |

Squad 当前 build 25295557 的 `AdminReloadServerConfig` 只刷新管理员和远程封禁源，本地封禁仍保存在 GameSession 缓存中；登录及定时检查均读取该缓存。隔离原生进程验证：两条虚拟封禁载入缓存后，经应用实现精确删行，磁盘剩一条；配置重载返回成功，但同一稳定缓存仍有两条；原生正常停服保留磁盘删行结果，重启后新缓存只剩保留的账号。只读内存探针核验测试进程路径、程序哈希、创建时间和容器前后状态，不修改进程或读取其他进程。应用不提供误导性的“重载后即时解封”，文件原文保留在实例 `config/native-ban-recovery/`；并发写入、删除或回读失败均明确报告，失败不自动回滚覆盖游戏的新封禁。

隔离测试使用完整程序副本、新存档、新凭据、本机端口和虚拟 ID，未修改实际实例或真实封禁。Soulmask app 3017310 build 25361728 已验证旧 `unban` 返回 `Not Found` 且不删记录，原生 `usp 1 1/0` 会在上述路径精确增删 Steam 形式及 Epic 复合形式的虚拟账号；原生保存退出、重启后 `lsp` 确认两种账号重新加载，账号黑名单保持启用，再次原生解封只删除指定目标。命令与权限语义另见[原始远程控制说明](https://saraserenity.net/soulmask/remote_console.php)和[权限说明](https://saraserenity.net/soulmask/server_permissions.php)。ARK ASA build 25535041、ASE build 21241282 均已验证 `UnbanPlayer` 实际文件删除、其余记录保留、重启加载后再次精确删除；ASA 原生保存包含到期字段，ASE 完整保留名称中的逗号。原生 `Unbanned` 回复本身不作为成功证据。

Conan、Palworld 的目录和格式由安装包读写函数核对；Necesse、Unturned 核对本机空文件及完整原生读取布局；RimWorld Together 依据官方 `26.8.31.1` 标签源码及程序集。浏览器验收使用生产 React 组件和替代 IPC，截图为构造数据。虚拟账号测试覆盖服务端持久化和原生管理接口，不代表完成 Steam/EOS 客户端认证、真实玩家拒绝重连与解封后加入验收。Project Zomboid 的 SQLite 封禁列表暂未纳入当前原生封禁列表读取范围。

## 在线能力与应用访问名单

| Module / 模块 | Online mode / 在线模式 | Manual ID actions / 手工 ID 动作 | Access lists / 访问名单 | Evidence / 证据 |
| --- | --- | --- | --- | --- |
| `abioticfactor` | read_only | — | `admin` | `codec:a2s_players` |
| `arksurvivalascended` | structured | `unban_player`, `allow_no_check`, `disallow_no_check` | `admin`, `allow`, `priority` | `codec:ark_list_players` |
| `arksurvivalevolved` | structured | `unban_player` | `admin`, `allow`, `priority` | `codec:ark_list_players` |
| `armareforger` | read_only | — | — | `codec:a2s_players` |
| `astroneer` | read_only | — | — | `codec:astroneer_players` |
| `barotrauma` | read_only | — | `admin` | `codec:barotrauma_players` |
| `bellwright` | unsupported | — | — | `unavailable:pending_adapter` |
| `conanexiles` | structured | `unban_player` | — | `codec:conan_list_players` |
| `corekeeper` | read_only | — | `admin`, `block` | `codec:a2s_players` |
| `dontstarve` | structured | — | `admin`, `allow`, `block` | `codec:dst_client_table_v1` |
| `enshrouded` | structured | `unban_player` | `block` | `codec:enshrouded_native_players` |
| `garrysmod` | unsupported | — | — | `unavailable:pending_adapter` |
| `humanitz` | structured | — | `admin`, `block`, `priority` | `codec:humanitz_players` |
| `icarus` | read_only | — | — | `codec:a2s_players` |
| `left4dead2` | unsupported | — | — | `unavailable:pending_adapter` |
| `minecraft` | read_only | `kick_player`, `ban_player`, `unban_player`, `op_player`, `deop_player`, `whitelist_add`, `whitelist_remove` | `admin`, `allow`, `block` | `codec:minecraft_players` |
| `minecraftbedrock` | manual_id | `whitelist_add`, `whitelist_remove` | — | `unavailable:runtime_actions` |
| `necesse` | read_only | `check_permission`, `set_permission`, `ban_player`, `unban_player` | `admin` | `codec:necesse_players` |
| `nightingale` | read_only | — | — | `codec:nightingale_players` |
| `palworld` | structured | `unban_player` | — | `codec:palworld_players` |
| `projectzomboid` | structured | `ban_steamid`, `unban_user`, `set_access_level`, `remove_from_whitelist` | — | `codec:zomboid_players` |
| `returntomoria` | read_only | — | — | `codec:return_to_moria_players` |
| `rimworld` | manual_id | `kick_user`, `ban_user`, `unban_user`, `op_player`, `deop_player` | — | `unavailable:runtime_actions` |
| `romestead` | read_only | — | — | `codec:romestead_players` |
| `runescapedragonwilds` | structured | `unban_player` | — | `codec:dragonwilds_players` |
| `rust` | structured | — | `admin`, `block`, `priority` | `codec:rust_player_list` |
| `satisfactory` | read_only | — | — | `codec:satisfactory_frm_players` |
| `scum` | read_only | — | `admin` | `codec:scum_players` |
| `sevendaystodie` | structured | — | `admin`, `allow`, `block` | `codec:seven_days_players` |
| `sonsoftheforest` | read_only | — | `admin` | `codec:a2s_players` |
| `soulmask` | read_only | `kick_player`, `ban_player`, `unban_player` | — | `codec:soulmask_players` |
| `spaceengineers` | read_only | — | — | `codec:a2s_players` |
| `squad` | structured | `kick_player_id`, `ban_player_id` | `admin`, `priority` | `codec:squad_list_players` |
| `starrupture` | unsupported | — | — | `unavailable:pending_adapter` |
| `tabletopsimulator` | unsupported | — | `admin` | `unavailable:pending_adapter` |
| `terraria` | read_only | `kick_player`, `ban_player` | `block` | `codec:terraria_players` |
| `theforest` | read_only | — | — | `codec:a2s_players` |
| `theisle` | unsupported | — | — | `unavailable:pending_adapter` |
| `unturned` | read_only | `add_admin`, `remove_admin`, `kick_player`, `ban_player`, `unban_player`, `permit_player`, `unpermit_player` | `admin` | `codec:a2s_players` |
| `valheim` | read_only | — | `admin`, `allow`, `block` | `codec:a2s_players` |
| `vrising` | read_only | — | `admin`, `block` | `codec:a2s_players` |
| `windrose` | read_only | — | — | `codec:windrose_players` |

## 采集路径与限制

- **Space Engineers** 使用游戏 UDP 端口查询。Windows 构建 `26815074` 已验证 A2S_INFO 人数与完整 A2S_PLAYER 空表。非空名单、重名玩家和管理员动作仍待实测。

- **饥荒联机版**：Master 分片生成带请求标识的结构化名单，通过原生 `GetPlayerClientTable()` 排除独立服务器 Host 记录，保留尚未选角的真人；玩家页、概览和全局人数使用同一名单，按唯一 Klei ID 计数。保留原有 Klei ID 和控制台踢出能力，发送时再次核对目标仍在线；发送成功只表示命令已提交，不代表玩家已经离线。运行时 `admin` 表示有效权限，与持久 `admin_list` 成员身份不同；服务器所有者、Steam 组权限或本次启动已载入的配置也可能使玩家成为管理员。仅有名单内的条目可移除，名单修改下次启动应用，不能据此宣称已撤销其他来源的管理员权限。
- **Rust、ARK ASA/ASE、Conan Exiles、Project Zomboid、Squad**：分别解析服务器直接响应，校验当前协议的身份字段和可绑定动作。ARK 的 Steam、Epic 和 EOS 标识按实际格式区分；Conan 使用其内部 UserID，不能把全部 ID 都标成 Steam ID。
- **ARK 中文账户名**：`ListPlayers` 的人数、在线身份和管理绑定保持权威；名称含问号或替换字符时，优先从当前地图对应账号的原生 `.arkprofile` 读取 `MyData.PlayerName`，核对档案内 `UniqueID`，严格解码 UTF-16。此路径不要求安装扩展，支持 ASE profile v1 与 ASA profile v7；不扫描历史玩家、不读取备份、不把角色名当账户名。首次档案尚未生成、昵称尚未保存或档案暂时不可读时，已安装的 `LgsmArkTools` 可补充实时名称；仍无可靠来源则保留查询名称，下一次刷新继续尝试，列表不增加安装提示。存档只读且限制单文件与整次读取量，账号、权限和在线人数不从存档推导。
- **7 Days to Die**：Telnet `listplayers` 提供名称、平台账号和跨平台账号；管理目标使用服务器 `InternalId` 对应的跨平台账号，缺失时才使用平台账号。已识别的 Steam / EOS 账号支持从在线行踢出和立即封禁 10 年；不会用可复用的实体 ID 执行动作。即时封禁后从本实例原生 `serveradmin.xml` 核验目标记录，再保存到管理器黑名单并刷新左侧名单；保留原生到期时间的时分秒，不把发送命令等同于保存成功。管理员、白名单和持久黑名单从左侧切换，在线选中玩家后可直接填写名单操作所需参数。黑名单中的解除封禁同时移除持久条目，并在服务器运行时发送离线账号解封命令；其他未声明即时同步的名单变更仍在下次启动生效。契约依据本机安装包静态核验，协议样本为合成数据，不代表完成了真实多人服务器验收。
- **Minecraft Java**：RCON `list uuids` 提供名称和 UUID。格式依据本机安装的 Mojang 26.2 服务端；行只读。
- **Palworld**：REST API 返回名称、平台用户 ID 和延迟。当前运行的完整名单支持踢出和封禁，动作绑定响应中的 `userId`；解封通过手动用户 ID 操作执行。广播、保存和停服同样使用 REST API，成功必须收到 HTTP 200。新建实例默认启用 REST API 并生成管理员密码；已有实例需启用 REST API。官方已弃用 RCON，LanGame 不再通过它管理 Palworld。[官方 REST API](https://docs.palworldgame.com/category/rest-api/)
- **Nightingale**：HTTP `/status` 提供人数和名称；503 表示尚未就绪，不当成空名单。当前接口不提供可绑定管理动作的稳定身份。
- **HumanitZ**：原生 RCON 响应不能按标准 Source RCON 的请求 ID 和空命令结束帧读取。专用传输先用完整 `info` 确认人数，再读取 `Players` 的原生姓名与完整 NetID 行，核对行数后才发布身份与踢出绑定；零人仅由完整 `info` 确认，不用超时推断。build 26335264 已观察到 `Steam64_+_|ProductUserId`，同时保留 `EpicAccountId|ProductUserId` 和 `|ProductUserId`；原始大小写及前缀不可丢失，昵称不作为管理目标。名单变化造成计数不一致时本轮查询失败。已测试 build 23914958 的默认 EOS 会话模式不回复 A2S，生产保留原生联机方式。默认关闭的 RCON 需要配置并启用，缺失或失败时人数保持未知。管理员和预留名额名单重启生效；封禁名单通过原生 ban/unban 发送，回包不代表副作用已核实。将 `ReserveSlots` 设为 `MaxPlayers` 可通过 `F_ReservedSlots.txt` 限制准入。原生游戏已停用独立的 `F_MVPAccess.txt` 名单，管理器保留已有文件及设置数据，移除对应编辑入口。
- **Necesse、Romestead、Terraria**：发送只读命令后，从当前日志位置读取新增输出；人数、记录格式及完整行必须吻合。采集期间串行发送控制台命令，历史日志不进入本次快照。此类没有请求标识的控制台名单只读；Terraria 支持安装包内的本地化人数结束语。
- **Astroneer**：原生 TCP 控制台执行 `DSListPlayers`，只取 `inGame=true` 的玩家。需要非空控制台密码及独立 TCP 端口；空密码时配置模板关闭接口。GUID 按 Astroneer 身份显示，不标成 Steam ID。
- **Soulmask**：通过原生 Echo TCP 管理口执行 `lp`，按页码读取所有页面，并使用本轮随机未知命令的响应确认每页结束；最后 `dc` 仅关闭管理连接。Steam ID 来自在线表，列表只读，既有手工管理保留。
- **Barotrauma**：实例独立运行目录和 Windows ConPTY 提供真正的控制台输入输出；`clientlist` 带本轮请求标识，必须同时匹配回显及名单起止标记。仅显示原始客户端描述和延迟，不把含角色信息的描述猜成账号或为交互式管理命令伪造完成状态。
- **Return to Moria**：`native_console` 采集器通过独立 Windows 辅助进程附着受管服务器控制台，执行[官方只读 `players` 命令](https://northbeachgames.freshdesk.com/support/solutions/articles/154000217148-commands-while-the-server-is-running)。辅助进程校验 PID、创建时间和可执行文件身份，并以请求的起止标记限定响应；人数、记录数和结束标记必须一致。保留原始玩家标签，不把括号内容猜成账号 ID，行无管理动作。需要 `console_enabled=true` 并重启服务器，配置不完整时提供配置入口。实服版本与验收范围见下方“证据与验收边界”。
- **Satisfactory**：安装兼容的 [Ficsit Remote Monitoring](https://github.com/porisius/FicsitRemoteMonitoring/blob/main/docs/modules/ROOT/pages/dedicatedserver.adoc) 服务端扩展后，如果已开启 FRM HTTP 自动启动，管理器从本实例 `GameUserSettings.ini` 读取端口，经本机回环地址调用 `GET /api/getPlayer`；否则调用游戏 HTTPS API 的 `frm/getPlayer` 扩展。只取 `Online=true`，Actor ID 不当作账号。两个通道均不发送管理员令牌；缺少扩展、世界未就绪、鉴权失败或响应错误有独立状态。
- **Windrose**：安装已验证的 UE4SS 加载器及专用配置后，启动准备部署独立的 `LgsmPlayerQuery` 只读脚本。脚本在游戏线程读取当前世界的 `GameNetDriver.ClientConnections`，逐项关联控制器、玩家状态并与完整 `PlayerArray` 对照；登录未完成、世界切换、无效身份或调度器未响应均不能生成完整名单。桌面通过实例运行目录中的随机请求标识交换读取结果；`PlayerId` 仅作会话标识，行只读。安装要求与版本证据见 `modules/windrose/extensions/`。Windrose+ 的缓存状态、角色回退、存档及邀请码不进入此数据源。
- **RuneScape: Dragonwilds**：独立运行副本在启动前准备固定 UE4SS 加载器，以及分别归属的只读名单和玩家控制扩展。控制名单要求正式 `L_World`、完整连接/玩家数组、就绪检查及原生 EOS 身份；踢出和封禁绑定当前启动与连接。“被封禁”页签独立读取实际运行目录 `DedicatedServer.ini` 的原生 `KnownPlayerList`，保留重启前封禁和离线账号，选中后按完整 EOS 账号解除封禁。停服仍可查看，解封需要服务器运行；读取失败保留上次名单并禁用过期操作。踢出确认离线，封禁确认离线及原生/INI 两份标志，解封确认两份标志；不会经设置保存重写游戏名单。未知版本或扩展未准备时只读名单不授予动作。安装、构建和限制见 `modules/runescapedragonwilds/extensions/README.md`；原生 A2S 仍未接入。
- **SCUM** 仅在兼容版本上通过 [`LgsmPlayerQuery` 扩展](../modules/scum/extensions/README.md)读取 `The_Island` 世界的当前连接，并与玩家状态数组交叉核对。名称和会话 ID 只读，不能用作 Steam64 或管理目标。Steam build `27055135` 请使用原版服务端，该版本尚未验证实时名单。扩展不可用时显示错误，不能据此判断服务器无人在线。
- **Enshrouded** 按专服版本和实例设置选择玩家管理方式。两种方式都要核对名单人数与实时 A2S 查询结果。玩家进出时人数可能暂时不一致，请刷新名单后再操作。
  - 在[支持 Takaro 的版本](../modules/enshrouded/control/README.md#local-player-management-with-takaro)上，启动前勾选「用 Takaro 在本机管理玩家」即可查看在线名单、踢出或封禁在线玩家。解封要求插件能将原生封禁记录对应到同一 Steam 账号。连接器固定使用 `127.0.0.1:18890`，每台主机同时只能有一个实例使用。游戏仍会自动保存并在正常停服时保存，Takaro 不提供立即保存。
  - [原生扩展](../modules/enshrouded/control/README.md)仅部署到程序指纹匹配的独立实例目录。扩展读取游戏提供的玩家身份副本，以完整会话句柄、桥接代次和当前名称核对目标。扩展未提供会话开始时间，在线时长保持未知。踢出和封禁由服务器线程执行，保留原生保护。封禁须确认玩家离开并写入 `bannedAccounts`，解封须确认原生记录已删除后再同步管理器名单。版本不匹配、加载器冲突或扩展不可用时，A2S 或连续日志提供的名称仅供查看。
  - 原生封禁使用 `bannedAccounts[].accountId`，不能直接填入 Steam64。[原生账号哈希证据](../modules/enshrouded/reference-fixtures/2026-10-16-native_account_hash.json)记录了转换验证。2026-10-16 的 Windows 测试服用一个测试账号验证了管理员保护、普通玩家即时封禁、拒绝重连、解封后重新加入，以及 LGSM 在线操作和手工解封时的名单同步。该结果仅适用于实测原生扩展（SHA256 `3e2dbca3aea16278f0a917244d54b96e21b76b9ae75c6130923fbb4e0e3a50bf`），未覆盖 Takaro、其他构建、多人场景或桌面界面实机验收。
- **Valheim**：停服后显式启用账号管理，会为实例独立程序准备 [服务端管理扩展](../modules/valheim/control/README.md) 和已审核的 BepInEx；普通启动不自动安装加载器。已验证版本从同一当前原生 peer 获取完整 Platform User ID、角色名与管理员状态，保留账号大小写，以当前运行和原生会话 UUID 维持选择。选中玩家后的管理员、许可名单修改保存后重载原生权限，核对目标名单及在线管理员状态；失败保留已保存配置并明确报告未确认效果。非空许可名单仅允许列出的账号进入。扩展不可用时，A2S_INFO 人数和完整连续的当前运行日志仍可提供只读名称，存档历史不参与在线名单，会话 owner 和角色名不能猜成账号 ID。角色名封禁可能影响同名角色且可通过改名绕过，不能用于管理员或许可名单；保存封禁名单未核验即时踢出，游戏原生检查可能自动重读，重启保证使用新名单。当前不声明即时踢出或封禁动作。
- **Core Keeper、Sons of the Forest、Unturned、V Rising、The Forest、Abiotic Factor**：在已声明的查询端口尝试 A2S_PLAYER。协议只保证名称、分数和在线时长，不保证账号 ID，也不保证每款游戏、平台或服务器设置都会返回名字。返回匿名行、仅人数、拒绝或超时时明确展示对应状态，保留可确认的人数。特别是启用跨平台后，查询行为可能不同；不能把“已接入查询”写成“每服必有名单”。压缩分包暂不支持，失败时不生成空名单。

## 尚不能建立实时名单的游戏

| 游戏 | 已确认的边界 / 尚缺证据 |
| --- | --- |
| Minecraft Bedrock | 在「手动查询」输入 Xbox 玩家代号。允许名单的添加、移除和重启持久化已用带空格的测试名验证。空服的 `list` 输出不足以确认在线玩家身份。 |
| Garry’s Mod、Left 4 Dead 2 | 已验证局域网地图和空服状态。没有足够的真人与机器人响应样本可建立在线名单。 |
| Tabletop Simulator | 启动时将管理员 SteamID64 传给 `-ttsServerAdmins`，改动在重启时生效。尚未验证实际玩家加入后的权限和在线管理。 |
| 恐龙岛（Evrima） | 专用控制台只用于停服。排队与 RCON 已关闭，尚未用客户端验证在线名单、玩家身份或管理操作。 |
| RimWorld Together | 本机 26.6.23.1 的 `list` 返回连接数和 IP；`deeplist` 枚举历史用户数据。[登录源码](https://github.com/RimWorld-Together/Rimworld-Together/blob/26.6.23.1/Source/Server/PacketManagers/PM_Login.cs)已将用户名绑定到连接，因此技术上可自行补结构化查询；但用户名绑定早于全部登录检查，必须建立认证完成状态并处理断线并发。该版本的 [CC BY-NC-ND 4.0 许可](https://github.com/RimWorld-Together/Rimworld-Together/blob/26.6.23.1/LICENSE)未授予分享修改版的权利，配套改版分发需另行解决许可；不能将其描述为只能等待上游提供技术接口。既有手工用户名管理保留。模块已适配 26.8.31.1：该版本取消原生白名单，现用服务器密码准入；历史名单与设置保留，原白名单实例必须设置密码后才能启动。新版配置依据标签源码和程序集核对，不将旧版在线探针视为新版运行验证。 |

## 证据与验收边界

2026-09-08 的隔离实服探针已确认 Astroneer build 24411584 的认证及零人 JSON、Soulmask build 25117179 的零人表头及多页控制台响应、The Forest build 3488796 和 Abiotic Factor build 24343458 的 A2S 零人响应。Barotrauma 1.13.4.0 已通过生产启动路径的 ConPTY 实服测试：连续两次请求标识不同的零人查询完整，退出码为 0。Moria build 21872765 和 Windrose build 24913903 均通过生产启动路径及实际采集器的双请求空服验证，测试进程树已回收；Windrose 还验证了停服后拒绝旧进程身份及响应。Dragonwilds build 24574222 已通过独立 UE4SS 专服代理、生产 Lua 和实际 Rust 采集器的双请求空服验证，重启产生不同运行标识，停服后旧进程及响应被拒绝。Satisfactory build 24656085、SML 3.12.0、FRM 1.5.3 已通过实际采集器的双请求空服验证：从实例原生配置读取 HTTP 端口，返回不同快照标识的完整空名单，世界就绪并正常停服。SCUM build 24973389 已通过独立只读扩展的双请求空服验证及 28 项 Lua 构造测试。**这些实服结果不覆盖真实多人、重名或中文名。** 多人 FRM 样本仍依据上游源码构造。

响应样本位于 `apps/desktop/src-tauri/test-data/live-players/`。各 `SOURCE.md` 或 `evidence.json` 记录官方文档、上游源码或本机安装包版本；多人样本是依据这些来源构造的协议测试数据，**不是实际在线玩家抓包**；实服空结果在对应来源文件中单独标识。A2S 使用本地 UDP fixture 验证挑战、分包、匿名行及异常响应。

名单刷新检查当前运行实例、进程和配置；传输受整体时间、帧数、字节数及行数限制。鉴权失败、配置缺失、响应不完整、名称未公开和未接入适配器分别呈现。失败时旧记录标为上次在线并移除可执行动作；不把失败显示成“当前无人在线”。

Source RCON、WebSocket 和 Telnet 的完整命令交换限时 8 秒，HumanitZ 为 12 秒；HTTP、UDP 及日志采集分别有独立的总预算。UI 的响应预览长度不再截断内部名单解析所需的响应。

新增或调整游戏能力时，同步修改模块契约、消费者、测试和本表。真实服务器验收仍应覆盖零人、多人、重名、中文名、服务器重启及配置变化；未执行的真实服务器场景不得写成已通过。

## English summary

This page is maintained in Chinese; the capability table above uses bilingual headers and module IDs. Key points:

- Of the current 42 games, 34 declare an online roster collector; some interfaces need extra configuration, an extension, or public player names. The table records the collection method and action ownership declared by each module; it does not mean a real online-server acceptance has been run for every game. Contract tests check all 42 games against module manifests, schemas, mock projections and response samples; protocol parsing and transport bounds are verified by Rust tests.
- Online modes in the table: `structured` (11 modules: live snapshot plus row actions explicitly declared in the manifest), `read_only` (23 modules: live names or identities without row actions; a name is not a manageable account ID), `manual_id` (2 modules, RimWorld Together and Minecraft Bedrock, with manually entered targets) and `unsupported` (6 modules, no live roster or manual player actions).
- Access lists (admin, allow, block, priority) are independent from the online roster and are never used to generate online players.
- The native ban list reads each game's own persistent file and remains viewable after the server stops or players go offline. Unbanning requires a successful refresh and selecting an exact native identity; a submitted native command is not reported as a successful unban until the list is re-read. Except for Squad, unbanning requires the server to be running; Squad edits the persistent file, can be used while stopped, and takes effect after restart.
- Roster refresh checks the current running instance, process and configuration, and transports are bounded by total time, frames, bytes and lines. Authentication failures, missing configuration, incomplete responses, unpublished names and missing adapters are shown separately; a failure is never displayed as "nobody online".
- Response samples live in `apps/desktop/src-tauri/test-data/live-players/`. Multiplayer samples are constructed protocol test data, **not captures of real online players**.
