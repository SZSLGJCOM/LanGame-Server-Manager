# Current-world native save

Starting the instance automatically prepares its independent runtime, installs and configures the fixed official UE4SS **3.0.1-1125-g527a483b**, a correctly generated genuine upstream **DSOUND proxy**, and the owned `LgsmWorldSave` policy and native bridge before creating the game process. This Shipping image imports `DSOUND.dll`; it does not import the default DWM proxy or the version proxy. Renaming a DLL does not supply the required exports. The generated proxy is bundled with LanGame; users need no native build tools. Archive/core/proxy hashes are checked and required [native-save settings](UE4SS-settings.ini) are merged while preserving unrelated fields, comments and existing Mods. A compatible verified loader can be reused; ambiguous entries, unknown core/proxy files and externally edited owned files are preserved and reported as conflicts. Owned interrupted publication can resume. Shared program files remain untouched. The private mod contains `Scripts/main.lua`, `enabled.txt` and `native/LgsmConanSaveControl.dll` plus its ownership marker.

The adapter selects a profile by the complete executable hash and requires the paired Dreamworld provider listed below.

| Build | File | SHA-256 |
| --- | --- | --- |
| 25488622 | `ConanSandboxServer-Win64-Shipping.exe` | `2c3fef162b159bd16124b7ea8030884aa1f66e7b1d966e63542407e590d04fa1` |
| 25488622 | `Dreamworld.dll` | `d076d5d223360f133e365ef37901ff9789eb68186a8f6d66494038f4864684b2` |
| 25792439 | `ConanSandboxServer-Win64-Shipping.exe` | `d0ea317e7e037e68454414f12828d5995cc9e519b9c34eda264be1954d352b14` |
| 25792439 | `Dreamworld.dll` | `2eec9aa9aa443fb476db583cfdc5044285ccc246df0a60e93155fb37e14324b6` |
| 26552396 | `ConanSandboxServer-Win64-Shipping.exe` | `fe11b4c2292f468b7d3d017261ee7cf5b850537f690bebc6854a4260a05e4394` |
| 26552396 | `Dreamworld.dll` | `66d26b63424218b8831a8478ff2cb5166bdd9dad35107727c2b5e57a442fafdf` |
| 26672347 | `ConanSandboxServer-Win64-Shipping.exe` | `1954037ce360eb330d0ee90bbc1ae0d9beb9d1ea42fe7cc7fb31db4c0306be6a` |
| 26672347 | `Dreamworld.dll` | `bef60c18c3a8aa9cf8677da6bb0de0d7ee8b341991abb8b898ddb9d944ee8b32` |
| 27317456 | `ConanSandboxServer-Win64-Shipping.exe` | `fae4a25c7458b0ea52c6f4738e53c2b979d89ccf682fc5eac80f8137a8daeeb8` |
| 27317456 | `Dreamworld.dll` | `960cb69d166b28e6b2ae8512f43ac406c03c2d4f7e5bfaefd26bc115493c0195` |
| 27518758 | `ConanSandboxServer-Win64-Shipping.exe` | `94434a59e89b4710eb159a8191a0aaebafa8fd3148093c3996a59ae7924f40f6` |
| 27518758 | `Dreamworld.dll` | `960cb69d166b28e6b2ae8512f43ac406c03c2d4f7e5bfaefd26bc115493c0195` |
| All profiles | `ue4ss/UE4SS.dll` | `91d5444f41d19d0bb502f0fbdc15d76421e20359e898caa39e41e134c8f87958` |

The loader also installs the unmodified [Conan UE 5.8 virtual-function layout](VTableLayout.ini) from [UE4SS commit `b0d470ba0ff2cb9ba1832b7b9fad01a1cd4fc1a6`](https://github.com/UE4SS-RE/RE-UE4SS/blob/b0d470ba0ff2cb9ba1832b7b9fad01a1cd4fc1a6/assets/CustomGameConfigs/Conan%20Exiles%20Enhanced/VTableLayout.ini), SHA-256 `20bd7529e536c9267b60f8b13990785401bf3cb4c091d2f59dd94105ccba2c10`. All admitted executable/provider pairs use that layout; other modules retain their own profiles. The required settings explicitly select engine version 5.8 before the loader parses the layout. In this pinned UE4SS build, parsing precedes automatic engine detection; leaving the override unset incorrectly gives `FProperty` the older `UField` inheritance. A conflicting operator version override is preserved and reported. Conan's additional `FProperty` virtual function shifts `GetMinAlignment` to slot 46. Without this layout, UE4SS calls slot 45, receives a pointer instead of an alignment, and may abort initialization depending on the loaded address. The upstream [intermittent-initialization fix](https://github.com/UE4SS-RE/RE-UE4SS/commit/3fe752355dd240e09e50c6e4ad4524053da555c7) and subsequent 5.8 layout update cover this distinction. The layout is installed before proxy activation and is tracked by the existing ownership receipt. An earlier complete owned runtime can gain the missing layout; unknown or externally edited layout files are preserved as conflicts. Upstream [MIT terms](LICENSE-UE4SS.txt) apply to this file.

The native bridge verifies actual loaded-module paths, pins/hashes these files and rejects a changed contract. It calls the whole-world persistence component, not the reflected **CharacterPersistenceComponent.ForceSave** method.

The following evidence uses build 25488622 addresses. In 25792439 the save entry, writer, pre-removal flush, transfer entry, class singleton and weak-owner accessor move to `0x44e3350`, `0x44e3440`, `0x44e48e0`, `0x4e74ee0`, `0xaaf0d70` and `0x167faf0`. Their instruction bodies and field offsets are unchanged after resolving relocated references; the native class metadata still names `WorldPersistenceComponent`. Every Dreamworld PE section is byte-identical, including its SQL worker, exports and result layout. Both complete file identities remain pinned.

Build 26552396 uses save entry `0x44e9560`, writer `0x44e9650`, pre-removal flush `0x44eaaf0`, transfer entry `0x4ea6920`, class singleton `0xab67430` and weak-owner accessor `0x1684500`. Its complete current functions, class ownership and Dreamworld callback/result ABI were independently reconstructed; the prior 25792439 files were unavailable, so no old/new byte equivalence is claimed for this update. The [2026-11-14 contract record](../reference-fixtures/2026-11-14-native_contract_build_26552396.json) binds both file hashes and records the verification scope.

Build 26672347 (Hotfix 3.1.1 re-release) uses save entry `0x44e9500`, writer `0x44e95f0`, pre-removal flush `0x44eaa90`, transfer entry `0x4ea6ca0`, class singleton `0xab68430` and weak-owner accessor `0x16844d0`. The seven complete save-related functions and 84-byte leaf accessor retain their instructions, internal branches, fields and constants after resolving relocated external references. Class registration, SQL transaction text and the direct callback chain were checked separately. All nine Dreamworld PE sections and its imports/exports remain byte-identical; only its checksum and certificate table changed. The full new executable/provider pair remains mandatory. Bounded FField/FProperty registration and alignment-slot checks support retaining the existing loader layout; this is not an exhaustive comparison of every engine virtual table. The [2026-11-16 contract record](../reference-fixtures/2026-11-16-native_contract_build_26672347.json) records these identities, evidence and the separate native acceptance result.

The current native ready message ends with a period: `Entered application state 'WorldPersistenceDone'.` Startup now accepts that exact final message as well as the previously supported form without a period, while retaining the owned A2S response requirement. An initial isolated trial loaded its world and answered A2S but reached the 600-second startup deadline because the punctuation was rejected. Extra trailing text, partial world states and server-name echoes remain invalid.

| Fixed-image evidence | Contract |
| --- | --- |
| `UDbTransfer::SaveWorldState`, RVA `0x4e6ea00` | Finds the current game mode's WorldPersistenceComponent and calls `0x44dd2a0` before exporting current database state. |
| Whole-world flush, RVA `0x44dd2a0` | Takes component plus a completion carrier, compacts the pending persistent-actor set and calls native writer `0x44dd390`. |
| Writer, RVA `0x44dd390` | Requires the native database provider's ready state `2`, opens the engine's database transaction, walks the pending world objects, invokes their native serialization and submits the native database completion. |
| Pre-removal flush, RVA `0x44e2850` | Establishes the 0x48-byte native JobBase ABI: 0x40-byte MSVC `std::function<void(std::shared_ptr<QueryResultBase>)>` and the originating Dreamworld thread ID. The adapter now constructs that actual compiler-generated callable and retains its request-owned completion state. It does not fabricate a callable/vtable. |
| Dreamworld `DBEngineSQLite::AsyncQuery`, export RVA `0x5ab0` | Receives this request's builder and owned callable. The default builder dispatches each SQL result to this callable; its native result index and last-statement flag identify the complete sequence. |
| Dreamworld SQL worker, RVA `0x11bb90` | Performs SQL prepare/step/finalize and records native query status before dispatching the owned per-statement callback. `IsDone` is assigned before executing the final statement, so it is never polled as completion on its own. |
| Component class singleton, RVA `0xaac3dd0` | Exact `/Script/UE4Dreamworld.WorldPersistenceComponent`. Its outer and native weak game-mode reference at `0x150` must match the authoritative current game mode; its cached world at `0xc0` must match the authoritative current world. |

The policy initializes the pinned UE4SS EngineTick dispatcher during mod loading with one empty callback. The fixed upstream [lazy hook registration](https://github.com/UE4SS-RE/RE-UE4SS/blob/527a483b63b4dd0104fe1ca1a3934a06b87fcfb2/UE4SS/src/Mod/LuaMod.cpp#L4169) runs synchronously on the first dispatch and can outlast the short request queue deadline. Initialization reads no world, publishes no request and calls no native save; the existing request deadlines, world checks and no-resend behavior remain unchanged.

During mod loading, a separate request-free native entry verifies and pins the complete executable, fixed loader and paired Dreamworld provider. It checks the already loaded module paths and fixed code/export guards, without reading a request, looking up a world or calling a save. The cached result is reused; failed preparation leaves the native contract unavailable. This keeps static file hashing outside the short request deadline.

UObject lookup, native probes, saves and completion observations run only on EngineTick. The authenticated protocol selects the unique server GameNetDriver and retains its begun-play world, game mode, game state, owning game instance and exact persistence component. The bridge rechecks the fixed class, owner/world, weak owner and ready database before entry. Process-only launch identity, current managed/native PID and creation identity, boot/world tokens, closed request fields, short deadlines and a bounded native replay table prevent stale or duplicate dispatch. An unknown native receipt is written before the one native entry. There is no automatic resend after any timeout, exception or incomplete receipt. Optional Conan probe diagnostics contain only closed stage/phase labels, emit at most eight lines per probe and never participate in readiness or completion.

Queue admission uses the fixed loader's [steady-clock delayed-action elapsed time](https://github.com/UE4SS-RE/RE-UE4SS/blob/527a483b63b4dd0104fe1ca1a3934a06b87fcfb2/UE4SS/src/Mod/LuaMod.cpp#L5361), with the existing 3000 ms budget. Integer Unix seconds remain the request-freshness and receipt timestamps; they no longer measure queue duration, which could previously expire after only two to three actual seconds. Each dispatch, including a completion poll, owns a separate timer budget. Its sentinel only marks that budget expired and cannot cancel a later request or poll. A missing/retired timer rejects admission. All world lookup and native request handling still require EngineTick; already-entered native work retains its original 30-second completion limit.

The current adapter observes the original native job without invoking another save. It confirms only after receiving every unique native result index from zero through the final statement, with at least the BEGIN/END statements and successful status for every statement. Native aggregate mode also requires its complete owned result and all successful statuses. Any SQL error reports failure only after that owned sequence settles. A missing, malformed, duplicate, late or mismatched callback remains unknown. No file timestamp, shared autosave event or bare void return can confirm this request. This contract covers the world's native pending persistent-actor transaction; it does not claim a hardware fsync or serialize unrelated game state.

Every pending poll republishes the exact original nonce, operation, timestamp and world/component addresses. The native replay cache observes that job only, rejects changed keys and retains unexpired entries under saturation. The overall deadline is also bounded by a monotonic clock. One outstanding job remains busy after a timeout or world change until its actual callbacks settle; expiry never cancels a job or permits its callback storage to be freed. Callback modules are pinned for process lifetime and the one bounded state survives Lua cancellation. Existing shutdown, backup and moderation behavior are separate.

## Native acceptance

On [Windows build 27518758](../reference-fixtures/2026-12-19-native_contract_build_27518758.json),
the managed **Save current world** action received a successful native SQL
receipt. Only build metadata changed in the Shipping executable since
27317456. The complete Dreamworld file still matches.

**Enable automatic backup on stop and stop this instance separately.**
Keep RCON available and check the result before restarting. Tray exit now
allows five minutes for all servers and backups combined. The extra time
allows slow teardown to finish but cannot prevent a game crash. One
authenticated `shutdown` requested engine exit in under a second, but the
publisher launcher took 154 seconds to exit and returned **777003**.
Closing the game's own control window reproduced the fault. Both runs
used the stock server without a loader, mods or players.

In a separate diagnostic run, the unmodified Shipping server reported
the key distribution service stopped, closed its log and faulted during
C runtime exit callbacks. The debugger recorded the same write access
violation in the game executable at first and second chance. The package
lacks matching private symbols to identify the callback. The managed run
also returned **777003** and preserved a
verified recovery copy. Check player progress before restarting.

Build **27317456** supports **Save current world** through the bundled
bridge. The writer changed since 26672347. The component layout, transaction
boundaries, callback path and ten Dreamworld routines were rechecked against
the new pair. In isolated Windows runs, the bridge received successful SQL
completion callbacks. A fresh process reopened a snapshot taken before
shutdown. All 108 actor identities matched and SQLite integrity checks
passed. This test world had no players. [Build and test record](../reference-fixtures/2026-12-15-native_contract_build_27317456.json)

**Shutdown can still crash after a confirmed save.** A normal RCON stop
returned 777003. In a separate diagnostic run the plugin stopped polling
with no pending work before shutdown. The same exit callback still faulted
after the server closed its log. Manual saving and shutdown have separate
results.

On Windows build **27317456**, a server could log receipt of `shutdown`
and drop the connection before the game thread requested an exit. LanGame
keeps the authenticated RCON connection open for the first reply within
the existing transport deadline. It sends no follow-up query or second
shutdown command. Use **Stop** in LanGame. The interactive console rejects
a direct `shutdown` command because it would bypass exit checks and backup
handling. A clean stop requires a confirmed exit code of zero. A missing
or nonzero exit code prevents a normal stop backup.

If the server returns **777003** (Unreal crash reporter failure) or
**0xC0000005** (Windows access violation) during a requested shutdown,
LanGame preserves the original exit code. With automatic stop backups
enabled, it waits for all processes to exit and makes a separate **Crash
recovery** copy. It checks the staged `game_0.db` for the
`actor_position` table and runs SQLite [quick_check](https://www.sqlite.org/pragma.html#pragma_quick_check)
with the [WAL](https://www.sqlite.org/wal.html#readonly) if present. Only a
verified copy can replace the previous recovery copy. This leaves normal
backups and their retention limit unchanged. The stop still fails and
scheduled maintenance cannot restart the server. Check player progress
before reopening. SQLite cannot confirm which changes the game saved.

If the most recent run recorded either of these failures, reopening
LanGame pauses automatic startup for this instance. Check the world and
backups, then start the server manually. LanGame keeps your startup
preference and checks the newest run next time. This check also covers
the same failures during play. It leaves the running manager's crash
restart policy unchanged.

On 2026-12-14, the unmodified **27317456** server reproduced the fault
without a manager or mods. After the game closed its log, the Windows
debugger recorded a write access violation on the game thread while the
C runtime was executing exit callbacks. A separate run through the
publisher launcher returned [777003](https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/Core/ECrashExitCodes?application_version=5.8).
Both stopped databases passed `quick_check` with 108 actor positions.

The 2026-12-12 test used public Windows build **27317456**. The publisher
launcher took 183.272 seconds to exit after one authenticated RCON shutdown.
The launcher and Shipping process both returned **777003**. An independent
close request to the game's own Windows control window completed teardown
and returned the same code after 103.732 seconds. Both stopped databases
passed SQLite `quick_check`. The exception stack for the earlier build is
in the December 11 record below. [Shutdown evidence](../reference-fixtures/2026-12-12-shutdown_build_27317456.json) · [Funcom launcher window control](https://forums.funcom.com/t/shutting-down-a-server-thats-running-as-a-background-service/70478/3)

The Conan module now allows **240 seconds** for normal shutdown. Using the
stock shutdown checkpoint, the managed desktop reopened all 108 saved actor
identity records. Its regular stop action reached the server over RCON.
Windows reported the Shipping process exit 108.977 seconds later, and LGSM
recorded 777003, the crash flag, the stop timestamp and zero active runs. The
database still contained all 108 records after stopping. [Managed desktop and SQLite results](../reference-fixtures/2026-12-12-shutdown_build_27317456.json)

Stock RCON listed 25 commands and rejected `SaveAll`. The authenticated
server console exported 284 commands and 7,633 variables. It acknowledged
`exec SaveAll` and an unknown command with the same generic receipt. SQLite
showed no change during two observation windows per command. Neither
stock command provided a verified on-demand world save. [Command inventories and SQLite observations](../reference-fixtures/2026-12-12-shutdown_build_27317456.json) · [Enhanced Dev Kit](https://exiles-enhanced.inflexion.io/modding/)

On 2026-12-11, a fresh anonymous SteamCMD query still returned
Windows build 27294868. Stock RCON listed 25 commands. Its save filter returned
no matching command, and its SQL interface could read the 29 tables already in
the test database. The Enhanced Dev Kit documents mod persistence and
administration. Its published guidance does not identify a command to flush
every loaded subsystem during play. Whole-world manual save remains
unavailable on this build. [Dedicated server documentation](https://www.conanexiles.com/dedicated-servers/) · [Enhanced Dev Kit](https://exiles-enhanced.inflexion.io/modding/)

The authenticated server console exported 284 registered commands and 7,631
variables on this build. On a test database with 108 actor positions, two
attempts to run `SaveAll` through that console returned the same generic
acknowledgement as an unknown command. The SQLite change counter and WAL length
stayed constant across all four observation intervals. The test database
passed `quick_check` after shutdown.

The same executable exited with 777003 through both the publisher launcher
and the managed desktop. Normal shutdown reached game teardown before a fault
in the executable's exit callbacks. The stopped test databases passed SQLite
checks. Funcom's December FLS announcement covers its identity-service
migration. [Build and shutdown evidence](../reference-fixtures/2026-12-11-shutdown_build_27294868.json) · [Funcom migration announcement](https://forums.funcom.com/t/conan-exiles-enhanced-planned-fls-migration/304484)

On 2026-12-02, Enhanced **3.2.0** (Steam build **27042000**) passed two stock RCON startup and shutdown cycles. The second process opened the database written by the first. The bundled immediate-save extension remains unavailable for this executable. The stock RCON command list has no immediate world-save command. [Package identities and native results](../reference-fixtures/2026-12-02-stock_rcon_build_27042000.json)

On 2026-11-16, build **26672347** passed the strict manual-save acceptance and a separate four-cycle standard lifecycle on the same immutable manager build. The strict run confirmed one owned SQL save, restored the exact pre-stop SQLite checkpoint after normal shutdown and loaded it in a fresh process without a second save; both processes exited with code zero. The standard lifecycle confirmed four saves and four normal exits, restored 13 backup files, preserved 16 save files and one native config during library uninstall, and recovered an interrupted archive commit. The final records bind all source files, the test binary, full logs and zero-process cleanup. Earlier failed trials and partial successes remain recorded in the [2026-11-16 contract and acceptance record](../reference-fixtures/2026-11-16-native_contract_build_26672347.json).

On 2026-11-14, build **26552396** passed two separate existing native acceptance entries on an isolated Windows host. The strict `native_manual_save` run confirmed its original native SQL completion, captured the exact SQLite checkpoint before stopping, restored it after normal shutdown and loaded it in a fresh process without sending another save. Both processes exited normally with code zero. The standard `native_package_lifecycle` run completed four normal startup/save/stop cycles, verified 13 restored backup files, retained 15 save files and one native config during library uninstall, and recovered an interrupted archive commit. All four save requests received native SQL completion confirmation. See the [current contract and acceptance record](../reference-fixtures/2026-11-14-native_contract_build_26552396.json).

These were new empty-player worlds. The strict manual checkpoint readback and standard file-level backup/archive recovery have distinct scopes: content-level identity of a backup-restored Conan world remains unsupported by the optional restored-world verifier. The earlier combined trial stopped at that explicit boundary and remains recorded as failed. No assertion or profile allowlist was weakened, and no populated-player/building migration, GUI or multiplayer acceptance is claimed.

The following is historical admission-only evidence, before the owned SQL completion adapter. On 2026-10-19 a normal task-owned program copy excluded all original Saved data, Steam configuration/cache/logs and application ownership metadata. It used a new private world and loopback bind arguments. The genuine upstream proxy was built from the 32 hash-checked source files at fixed UE4SS commit `527a483b63b4dd0104fe1ca1a3934a06b87fcfb2`; the local system DSOUND DLL's signature was checked before generating its 12 forwarding exports. CMake and native link succeeded. The tested proxy SHA-256 was `e0066aeb6abad295ee5f27a5da06254c00859058f8babfdaf2dfc78e922312d0`. No injector or system DLL replacement was used.

Normal startup loaded that proxy, the fixed loader and production payload. The current native database reached ready state; production saveprobe returned ready. **One** authenticated save request returned `invoked=true`, `call_returned=true`, `write_confirmed=false`, with a matching native `returned` receipt and no crash. The new world's `game_0.db` and native WAL were readable after the process was reclaimed; SQLite `quick_check` returned `ok`, with 16 native actor-position and 16 game-event records. No client/constructed character or building was imported, and the initial world had zero loaded mutable persistent actors.

A separate startup of the same private Saved directory loaded the native database, completed `WorldPersistenceDone`, and reached the unchanged production saveprobe ready state. No second save request was sent. Both trials ended with zero task-owned processes remaining. This proved the actual native whole-world flush entry and database reopen in an empty-world fixture; it did not prove a populated-player/building reload or per-request completion.

The strict `/W4 /WX` native build and malformed-request tests cover both adapters. The deterministic Lua fixture executes the actual policy and production protocol, including wrong owner/class, changed worlds, client/ambiguous drivers, replay, nonce/PID mismatches and deadline races. It mocks external boundaries and is not substituted for the native trial.

References: [fixed upstream proxy generator](https://github.com/UE4SS-RE/RE-UE4SS/tree/527a483b63b4dd0104fe1ca1a3934a06b87fcfb2/UE4SS/proxy_generator), [UE4SS Lua API](https://docs.ue4ss.com/lua-api.html). Method/class/ABI evidence comes from the installed official build and its actual private native run, rather than a save-sounding console command.
