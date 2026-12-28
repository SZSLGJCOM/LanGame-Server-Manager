# 运行与存档生命周期 / Runtime and save lifecycle

[简体中文](#简体中文) | [English](#english)

## 简体中文

本文说明启动、更新、保存、停止、备份与归档的职责和失败边界。各游戏的启动方式、保存动作和停服策略以 `modules/<id>/module.toml` 的 `process`、`runtime.player_actions`、`runtime.shutdown` 为准；扩展实现和兼容性要求见对应模块的 `control/README.md`。这里不维护第二份游戏命令表，也不表示某个游戏版本已通过发行验收。

### 调用链与所有权

React 页面和 hooks 通过 `api.ts` / `api-transport.ts` 调用 Tauri。桌面进程负责窗口、托盘、文件选择及应用更新；服务器操作通过当前用户命名管道进入后台 runtime service。后台拥有游戏进程、运行身份、任务、存储写入和恢复，界面重新连接不会重新执行业务操作。显式启用的 LAN HTTP 入口复用业务分发，保留本地专用操作的访问限制。

产品命令由 `command_registry.rs` 声明执行进程、访问范围和完成策略，Tauri commands 编排领域模块。`app-modules` 读取游戏定义；`app-steamcmd` 负责程序获取与更新；`app-runtime` 和 `app-platform-win` 管理进程；`app-storage` 管理实例、配置、存档、备份和归档。存储上下文租约、实例锁和安装锁由执行工作的任务持有，持续到实际完成或取消收尾，不能随界面等待方退出而提前释放。

### 启动、更新与扩展

手动开服、自启动、维护重启和集群成员共用 [RuntimeStart](../apps/desktop/src-tauri/src/commands_runtime_lifecycle.rs)。等待世界预览许可或实例锁时可以直接取消排队。取得锁后重新读取实例和世界，拒绝已经失效的确认。写入或安装开始后由执行任务持锁，直到完成或清理结束。

方舟集群按成员依次开服。另一个管理端停止同一集群时，会取消先前批次中尚未启动的成员。已启动的成员按各自的保存和停服流程退出。操作前会重新核对集群目录和成员，避免把旧请求用到重组后的集群。

新增游戏优先在模块定义里声明进程、就绪依据和超时。程序更新与模组来源接入[启动前更新](../apps/desktop/src-tauri/src/commands_runtime_start_program.rs)，原生插件与启动环境接入[扩展准备](../apps/desktop/src-tauri/src/commands_runtime_start_extensions.rs)。仅在游戏必须先运行一次才能生成世界时使用[首次初始化](../apps/desktop/src-tauri/src/commands_runtime_start_bootstrap.rs)。初始化未能确认进程退出时，保留其运行身份供停止操作使用，不再启动第二份进程。

启动先核对实例和程序归属、目录冲突、未完成恢复及程序安装状态。游戏更新遵循实例的固定版本或更新策略；更新之后检查运行环境和扩展，再创建游戏进程。扩展准备完成与游戏世界加载完成是不同状态。

停服实例手动更新或校验程序后，管理器会在同一操作内按新程序版本准备实例的托管插件文件。结果会标明缺少兼容包、使用本地已验证插件但未能确认最新版，以及已选装的方舟工具需要重新准备等情况。共享程序的各实例在各自下次启动时准备插件。运行中的命令仍按实际游戏版本、已加载世界和对应功能的回执判断。

ASTRONEER 沿用统一的“玩家连接地址”入口，选择地址时一并保存原生 PublicIP 与内部地址来源，不再提供额外联机方式选择。启动在复制或更新程序前检查地址：空值自动选址优先使用唯一可用的 Radmin 地址，无 Radmin 时才通过 ipify 和 AWS HTTPS 共用八秒预算查询出口 IPv4；多个 Radmin 候选需在同一地址入口选择。已保存的 Radmin 地址会重新校验本机网卡归属，失效时提前报错，不回退公网。已有显式地址不会自动更换。管理器允许显式局域网、VPN（包括 RFC1918 和 100.64/10）及公网 IPv4；公网查询结果仍须为公网地址。这只验证配置条件，不表示原生注册或玩家可达已经验证。

卡片、复制和邀请只使用已保存的公布地址及游戏 UDP 端口；未配置时不拿其他网卡地址代替，草稿未保存时禁止复制。联网要求保留在气泡中：原生服务仍需访问官方在线服务，出口地址发现和世界就绪均不等于玩家已进入。2026-11-09 已完成原生 1.45.1.0 的 Radmin 手工配置对照验证：公布地址对齐后官方目录有记录，Steam PC 客户端成功进入，原生查询报告一名在线玩家；见[验证记录](../modules/astroneer/reference-fixtures/2026-11-09-radmin-client-join.json)。这不代表离线局域网、任意 VPN 或其他平台已经验证。

启动操作和日志订阅持续到操作结束，不随服务器页面卸载而释放。切换到游戏库或其他实例再返回时，保留本次启动状态与进度，拒绝重复提交。后台列表、详情和运行概览将有效启动预约显示为“启动中”，仅修改查询结果，不将临时状态写入数据库；重新加载界面后读取当前启动日志，避免使用上一轮运行的就绪或失败信息。操作完成时刷新状态并保留用户当前选择。

LanGameCMD 的显示流以每个运行日志源的会话和版本标识排序，完整行增量追加，未完成末行替换预览；实际重复日志不会按文本去重。完整行继续写入原有托管日志，预览不参与就绪解析或持久化。界面按浏览器帧合并更新，首次打开、事件缺口和连接重建通过同版本的有界文档补读；原生日志使用精确位置的文档补丁，继续按当前进程过滤。控制台显示保留最近 400 行及有界内容预算，不改变磁盘日志的保留策略。

一次已接受的启动独立拥有启动记录和日志，不依赖游戏运行记录是否已经创建。自检、更新、校验、启动结果及诊断连续保留；进入运行状态只接续游戏日志，不清除启动区域。重新打开或刷新后读取本次启动回执，可分页回看磁盘仍保留的较早内容。失败、取消和服务中断保留各自状态；诊断按事件身份幂等记录，不以日志文本去重。

SteamCMD 原始 stdout/stderr 按各自字节偏移传递并独立组装 UTF-8，任务进度与原始记录分开。内部下载、校验等测量替换当前进度，阶段边界和终态落盘；完整原始行保持原样。原生日志在启动等待期间即可进入启动记录，运行读取只越过已确认保留的完整行位置；文件身份、进程身份或边界内容变化时不得沿用旧位置。

所有模块通过 `runtime.startup_readiness` 声明就绪依据与启动期限，由同一个启动流程等待、校验进程身份、处理取消及清理。日志型模块共享 `app-storage` 的精确阶段解析；协议型模块验证完整查询响应、当前世界或本轮状态文件。内置 A2S 模块同时要求本次最终加载日志，查询端口提前回应不能替代世界加载完成。进程存在、端口监听、旧日志和旧状态文件都不能单独完成启动。日志在创建进程前建立读取基线，所有地图或分片全部就绪后才登记“运行中”。模块没有声明依据时，在创建正式进程前报告错误，不退回“进程活着即成功”。

同一个红色按钮在“启动中”显示“取消”，取消收尾期间显示“取消中”并禁止重复点击；就绪后显示“停止”，不新增按钮。发起和取消携带同一个启动尝试标识，迟到的请求不能误停下一次启动。取消会清理本次拥有的整个进程树，并等待工作任务和清理结果确认；返回 `startup_cancelled`，不声称世界已保存，也不创建停服自动备份。就绪已经提交后，原按钮仍执行正常保存和优雅停服。

Valheim 自定义 `-logFile` 的健康观察接续本次启动的最终日志来源、完整行游标及类型化就绪状态，绑定托管日志、会话和操作系统进程身份后保存到实例拥有的日志元数据中。重启管理器或修改下次启动配置不会改变当前运行的来源；原生日志替换、截断或缺失会撤销就绪证据，不重播旧文件中的启动完成信息。原生日志只读，托管控制台、停服与保存证据仍使用原有记录。

| 结果 | 行为 |
| --- | --- |
| 更新源检查失败，现有程序完整且归属有效 | 可以使用已核验程序启动，并明确提示尚未确认最新版本 |
| 安装已开始但未完成，程序损坏或归属不一致 | 修复前不启动 |
| 附加扩展不兼容或下载失败，且能安全停用 | 使用游戏原生路径启动，限制该扩展提供的能力 |
| 旧注入器无法安全停用、未知文件冲突或清理失败 | 停止启动，保留数据和可诊断错误 |
| 缺少必要运行环境，准备失败或要求系统重启 | 停止启动并报告原因 |

扩展降级不能吞掉取消、并发写入或清理失败。下载超时必须先结束对应工作并释放资源，才能继续已验证安全的原生启动。停止操作独立使用模块声明的原生退出方式；如果某个游戏的管理器停服依赖同一扩展，例如 The Forest，应同时显示停服能力受限，不承诺不存在的原生替代。

程序目录发布若遇到目标冲突、阶段记录无效，或未收到发布成功回执且目标与回滚目录同时存在，会保留两者并报告恢复失败，核实归属前不自动覆盖或删除。

### 保存与停止

保存检查当前运行身份、已加载世界、实际能力和传输配置；旧运行的日志或回执不能授权新运行的保存。列表卡片、维护工作区及定时保存调用同一保存动作。结果区分“已请求”“原生确认完成”和“结果未知”，请求送达不等于存档已写入。未知结果不自动重发有副作用的保存请求。

正常停止执行模块声明的退出流程，并等待整个受管实例进程树退出。发送退出命令、收到回执或仅主进程退出都不足以报告完成。若等待超时或查询进程树、退出码失败，管理器保留进程句柄，供后续核实。启动脚本移交控制后，其退出码不能代表游戏进程。强制停止是独立操作。

停服时若游戏进程异常退出，管理器保留崩溃记录和退出码。只有确认整棵进程树已退出、运行记录已写入且剩余进程数为零，手动停服才会提示“已停止，游戏进程异常退出”并刷新实例状态。此时跳过停服自动备份，计划维护也不会继续重启。存档是否可用需要另行核实。

《流放者柯南》开启停服自动备份后，若专服在停服时以 `777003` 或 `0xC0000005` 退出，管理器会尝试另存恢复备份。若已收到 RCON 回复但等待退出超时，后台服务会继续跟踪这次运行。确认同一次运行异常结束后，管理器在副本上检查世界数据库，通过后才保留恢复备份。恢复备份不会挤掉正常备份，也不会将异常退出标为成功。后台服务在进程退出前关闭时，超时跟踪会中断。

《饥荒联机版》要求每个运行中的分片确认本次保存并以 0 退出。缺少保存回执时，即使重试时进程已退出，也不能确认保存成功。若分片退出码未知，界面用 `?` 标出该分片，同时列出其他异常退出码。以上情况都会阻止自动备份和计划重启。

稳定性统计和自动重启的连续失败次数使用已记录的运行结果。游戏正常停服时返回的非零退出码仍保留在历史中，不额外计为故障。

实例列表刷新和手动停服会核对进程退出状态。异常退出后的自动重启由后台心跳单独调度，每批按顺序启动。某个实例等待更新或加载世界时，管理器仍能处理其他实例的退出和停服。新到期的自动重启在当前批次结束后执行。

### 备份、恢复与归档

普通文件备份和恢复要求实例完全停止。手动保存不能建立在线文件复制的一致性，缺失存档目录也不能通过创建空目录伪装备份成功。备份先写临时目录再发布，保留已有备份。

恢复目录替换使用持久化恢复记录。中断后保留恢复副本并阻止不安全写入；重新恢复时先核对归属及内容，完成回滚或恢复。清理受阻时报告保留位置，不删除未确认归属或已改变的内容。

归档在停服后保存既有清单所覆盖的配置、存档、日志、备份和程序依赖。程序更新、卸载与归档恢复检查共享程序及归档依赖，不能因移除一个实例而破坏其他实例。还原前检查实例实际使用的存档目录是否与其他实例冲突。归档预览保留原自启动设置，恢复后的实例处于停止状态，自启动默认关闭。

### 验证边界

单元测试验证规则，合成进程验证生命周期，浏览器组件测试验证界面交互；它们不替代真实游戏加载和安装包验收。保存持久化验收在停服前捕获快照，排除周期及停服自动保存，随后由新进程读取具体世界内容。备份和归档恢复也先读回恢复内容，再执行新的保存。缺少可靠内容读取方式时，不把启动就绪当作恢复验收通过。

执行入口、隔离数据及证据要求见[开发指南](development.md#改动与验证)和[游戏接入验证](game-integration-validation.md#简体中文)。签名安装包、在线更新、安装、升级及卸载要求见[桌面发行指南](desktop-release.md)。验收记录应绑定源码、程序版本和实际环境，保存在仓库外的证据目录。

## English

This document describes ownership and failure boundaries for startup, updates, saving, shutdown, backup and archival. The authoritative game definitions are `process`, `runtime.player_actions` and `runtime.shutdown` in `modules/<id>/module.toml`. Each module's `control/README.md` documents extension compatibility. These definitions do not certify a game version for release.

### Request flow and ownership

React views and hooks call Tauri through `api.ts` / `api-transport.ts`. The desktop process owns windows, the tray, file selection and application updates. Server operations pass through a current-user named pipe to the runtime service, which owns game processes, run identities, tasks, storage mutations and recovery. Reconnecting the interface does not replay operations. The explicitly enabled LAN HTTP entry shares business dispatch while retaining local-only access restrictions.

`command_registry.rs` declares command execution, access and completion policy. Tauri commands coordinate game definitions in `app-modules`, acquisition in `app-steamcmd`, process ownership in `app-runtime` and `app-platform-win`, and persistent data in `app-storage`. Workers retain storage, instance and installation leases until execution or cancellation cleanup actually finishes.

### Startup and optional capabilities

Manual starts, autostart, maintenance restarts and cluster members share [RuntimeStart](../apps/desktop/src-tauri/src/commands_runtime_lifecycle.rs). A queued attempt can be cancelled while waiting for a world preview permit or the instance lock. Once admitted, it checks the latest instance and world against the confirmation. Workers retain their leases until writes, installation or cleanup finish.

ARK clusters start one member at a time. A stop from another client cancels the remaining launches in earlier batches for the same cluster. Running members follow their usual save and stop procedures. Each operation rechecks the directory and membership to avoid acting on a regrouped cluster.

Declare processes, readiness evidence and deadlines in the module definition first. Route program and mod providers through [prestart updates](../apps/desktop/src-tauri/src/commands_runtime_start_program.rs) and native plugins through [extension preparation](../apps/desktop/src-tauri/src/commands_runtime_start_extensions.rs). Use [bootstrap](../apps/desktop/src-tauri/src/commands_runtime_start_bootstrap.rs) only for games that need a preliminary run to create a world. When bootstrap cannot confirm shutdown, registration preserves the remaining process for Stop and skips the formal launch.

Startup checks ownership, conflicting paths, incomplete recovery and installation state. It applies the instance's update policy, checks runtime prerequisites and extensions, then creates the game process. A prepared extension does not establish world readiness.

When a stopped instance updates or validates its program, the same operation prepares its managed extension files for that program version. The result identifies a missing compatible package, a verified local extension whose latest release could not be confirmed, or an installed ARK tool that needs preparation. Instances sharing a program prepare their own extensions at their next start. Runtime actions still depend on the game version, world state and operation-specific acknowledgements.

ASTRONEER uses the common Player join address control, saving native PublicIP and internal source metadata together without a separate connection-mode selector. Before copying or updating programs, an empty automatic address selects the unique active Radmin address; without Radmin it uses ipify and AWS HTTPS under one eight-second budget. Multiple Radmin addresses require a choice in the same address control. Saved Radmin addresses are checked against fresh host adapters and fail before startup if unavailable, without public fallback. Existing explicit addresses are never automatically replaced. The manager accepts explicit LAN, VPN (including RFC1918 and 100.64/10), and public IPv4 endpoints; Internet discovery must still return a public address. These configuration checks do not establish native registration or client reachability.

Cards, copied endpoints and invitations use only the persisted advertised address and game UDP port. Missing configuration does not fall back to another adapter, and unsaved drafts disable copying. Network requirements remain in a help bubble: native online services are still required, and neither discovery nor world readiness proves a player joined. A manual Radmin comparison on native version 1.45.1.0 on 2026-11-09 aligned the advertised address, obtained the matching directory record, and admitted a Steam PC client; the native query reported one online player. See the [evidence record](../modules/astroneer/reference-fixtures/2026-11-09-radmin-client-join.json). Offline LAN, arbitrary VPNs and other client platforms were not validated.

Startup operations and their log subscriptions remain owned until completion, independently of the server page. Returning from the library or another instance preserves progress and prevents duplicate requests. Lists, details and runtime overviews project active startup reservations as Starting without persisting that temporary state. A reloaded interface reads the current startup log instead of readiness or failure evidence from an earlier run. Completion refreshes state without changing the user's current selection.

LanGameCMD orders each console source by its stream identity and document revision. Completed rows append; unfinished rows replace their preview, without text-based deduplication of real repeated output. Completed rows retain the existing durable transcript; previews never enter readiness parsing or persistent logs. The interface batches rendering by browser frame and reconciles initial loads, event gaps and reconnects from a bounded document at the same revision. Native logs use exact positional document patches and retain their current-process filtering. The visible console keeps the latest 400 rows within a content budget, independently of the existing disk retention policy.

Each accepted startup owns its receipt and transcript independently of game run registration. Preflight, updates, verification, startup outcomes and diagnostics remain available when the running console attaches. Reloading reads the current attempt and pages through earlier retained output. Failure, cancellation and interrupted-service states remain distinct. Diagnostics are idempotent by event identity, never by log text.

SteamCMD stdout and stderr carry independent byte offsets and UTF-8 record boundaries, separate from task progress. Internal download and verification measurements replace the live progress row; stage boundaries and final measurements are durable. Complete raw records remain intact. Native output is captured during startup waiting, and the running reader resumes after the confirmed complete-record checkpoint only while its file identity, process identity and checkpoint content still match.

The same red control displays Cancel during startup, Cancelling with repeat clicks disabled during cleanup, and Stop after readiness commits. A locally initiated start and its cancellation carry the same startup attempt ID, so a cancellation that reaches the service first prevents that delayed attempt from launching and cannot stop a replacement. Cancellation interrupts preparation and forcefully cleans up the owned startup process trees; its receipt waits for all workers and confirmed cleanup. It returns `startup_cancelled` without a run ID, world-save claim or automatic stop backup. Once readiness commits, the same Stop control uses the normal save and graceful shutdown path.

Every module declares its evidence and deadline in `runtime.startup_readiness`. One shared startup barrier owns waiting, process identity checks, cancellation and cleanup. Log providers reuse the exact stage parsers in `app-storage`; protocol providers require a complete owned response, selected world or fresh native status file. Bundled A2S modules also require their current final loading log: an early query response cannot establish world readiness. Process liveness, a bound port and historical output cannot establish readiness. Log cursors are captured before process creation, and every launched map or shard must be ready before Running is registered. A missing declaration fails before the formal launch instead of falling back to process liveness. ASA uses this same barrier with its final join advertisement; its native timestamps must belong to the current live process.

For a custom Valheim `-logFile`, health observation continues from the final launch's native source, complete-line cursor and typed readiness state. Instance-owned log metadata binds this handoff to the managed transcript, session and OS process identity. Restarting the manager or editing the next launch's settings cannot redirect the current run. Native file replacement, truncation or disappearance revokes readiness instead of replaying historical completion markers. Native logs remain read-only; managed console, shutdown and save evidence keep their existing records.

A failed source check may reuse verified installed bytes with an explicit warning that the latest version is unknown. An incomplete installation, invalid ownership or damaged program blocks startup. An unavailable optional extension permits native startup only when it can be safely disabled. Unknown injected files, failed cleanup and missing runtime prerequisites remain blocking errors. Cancellation and outstanding writes must finish before any fallback proceeds.

Shutdown uses the module's declared exit mechanism independently of optional saving. Where the game has no verified independent mechanism, such as The Forest's managed shutdown, extension failure also limits shutdown capability; the interface must expose that limitation.

Program publication preserves both directories and reports recovery failure when the destination conflicts, phase evidence is invalid, or both target and rollback exist without a successful publication receipt; it does not overwrite or delete them before ownership is established.

### Saving, shutdown and retained data

Saving requires the current run, a loaded world and valid capability and transport configuration. Cards, maintenance and scheduled saves use the same action. Delivery, native completion and an unknown result are distinct outcomes; old logs cannot confirm a new request. Unknown outcomes are not retried automatically.

Normal shutdown waits for the entire owned process tree. Command acceptance or the primary process exiting is insufficient. The manager retains process handles after a timeout or a failed tree or exit status query. After a script hands off control, its exit code cannot establish the game's exit status. Forced termination remains a separate operation.

If a game crashes during shutdown, the manager retains the crash record and exit code. A manual stop reports that the server stopped abnormally and refreshes the instance only after the entire tree has exited and the committed run records show zero active processes. The manager skips automatic stop backups and aborts scheduled restarts after a crash. Save integrity requires separate verification.

With automatic stop backups enabled, Conan Exiles can get a separate recovery backup after a shutdown crash with exit code `777003` or `0xC0000005`. If RCON replied but the exit deadline passed, the running service keeps watching that specific run. After confirming its abnormal exit, the manager checks a copy of the world database before keeping the backup. Recovery backups preserve both the normal backup history and the crash record. Closing the service before the process exits ends this tracking.

In Don't Starve Together, every running shard must acknowledge the current save and exit with code 0. Retrying after a shard exits cannot replace a missing save acknowledgement. The interface marks a missing shard exit code with `?` alongside any known abnormal exit codes. Missing acknowledgements and missing or abnormal shard exit codes block automatic backups and scheduled restarts.

Stability statistics and consecutive restart failures use the recorded outcome for each session. A nonzero code accepted during normal shutdown remains in history without counting as a failure.

Refreshing the instance list and stopping a server both reconcile process exits. The background heartbeat dispatches crash recovery separately, starting servers one at a time. While a server updates or loads a world, the manager can still process exits and stop requests for other instances. Restarts that become due during a batch wait for that batch to finish.

File backups and restores require a stopped instance. A save request does not establish online-copy consistency. Backup creation publishes a completed temporary directory and preserves existing backups. Restore replacement uses a persistent recovery journal; interrupted operations retain recovery copies and block unsafe writes until ownership and contents are verified. Cleanup failures report retained locations instead of discarding uncertain data.

Archival preserves the configuration, saves, logs, backups and program dependencies covered by its manifest. Program maintenance and removal check shared and archived dependencies so that one instance cannot invalidate another. Restore checks the actual save directory for conflicts with other instances. The archive preview shows the original autostart preference. Restored instances remain stopped with autostart disabled.

### Verification

Unit, synthetic-process and browser-component tests establish different boundaries. Real persistence acceptance captures the save before shutdown, excludes automatic saves, and verifies concrete world content through a new game process. Backup and archive recovery must read back restored content before another save. Startup readiness alone cannot establish content recovery.

See [Development](development.md#english) for isolated execution and evidence, [game integration validation](game-integration-validation.md#english) for game contracts, and the [desktop release guide](desktop-release.md) for signed-package, online-update, installation, upgrade and uninstall acceptance. Keep run-specific evidence outside the repository, bound to the tested source, program version and environment.
