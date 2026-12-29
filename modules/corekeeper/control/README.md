# Native current-world save control

Starting the instance automatically prepares its save extension before creating
the game process. This detaches a shared program into the instance's private
runtime, compiles the fixed repository source with the Windows Framework
compiler and the verified installed SDK, and installs or refreshes the owned
native Mod.

Core Keeper uses its bundled `PugMod.IMod` loader; no BepInEx or external loader is
needed. The native package's `Manager.EarlyInit` adds `PugMod.SideLoader` unless
`-safemode` is present. `SideLoader.Init` reads
`Application.streamingAssetsPath/Mods`; there is no `-enablemods` requirement in
the inspected build. The extension is installed as
`CoreKeeperServer_Data/StreamingAssets/Mods/LanGameSaveControl/`, with
`ModManifest.json` and `LanGame.CoreKeeper.Save.dll`.

This local extension requires `skipSafetyChecks` and
`accessesExtraAssemblies` for pinned, authenticated local IPC and reflection.
These permissions apply only to this Mod. Harmony patching is disabled; no
native method body, writer thread, filesystem call or other Mod is changed.

For Steam app 1963720, the manager checks a complete set of assembly fingerprints
before installation. The Mod also verifies the game, SDK and ECS assemblies it uses.
The [build 27381648 fingerprints](../reference-fixtures/2026-12-26-native-save-27381648.json)
cover all seven files, including `Pug.ECS.SystemGroups.dll` for the 1.3.1 series.
The manager rejects mixed versions. Save and reload results below apply to the
specific builds tested.

The save API and its IL were compared across builds 25537714 and 25825323.
In 1.3.0.7 only `Pug.Other.dll` changed in the six-file set. On build 26331994 the
production Mod rejected an empty world and dispatched a save after the game
initialized the world. A third process decompressed and loaded the exact
44,233-byte snapshot observed before shutdown.
[Native save evidence](../reference-fixtures/2026-11-04-native_save_build_26331994.json)

Build 26596989 (1.3.1) moves `SerializationSystemGroup` into
`Pug.ECS.SystemGroups.dll`. The manager and Mod verify this seventh dependency
for that build. The initialized server dispatched the save, and a separate
server decompressed and loaded the same 44,532-byte file copied before shutdown.
[1.3.1 native save evidence](../reference-fixtures/2026-12-02-native_save_build_26596989.json)

The 1.3.1.1 hotfix changes only `Pug.Other.dll` in the seven-file set.
A second process loaded the 44,538-byte world captured before the first process
shut down. [1.3.1.1 native save evidence](../reference-fixtures/2026-12-03-native-save-27087006.json)

Version 1.3.1.2 replaces five of the seven assemblies. The project Mod returned
`dispatched` on an initialized test world. A fresh server process loaded the
44,565-byte world captured before shutdown.
[1.3.1.2 native save evidence](../reference-fixtures/2026-12-11-native-save-27121972.json)

On the game's `IMod.Update` thread, the extension validates the current ECS
manager, loaded server world, shutdown state and `SaveSystem.SaveIsPending`.
A native entity query also requires a world object eligible for serialization.
A new empty world can report loaded before creating any such objects; writing
only its metadata would fail the native loader's `ObjectDataSerializedCD`
requirement on restart. That state is rejected as `world_not_ready` before
queueing or writing. The extension does not resume simulation to create objects.
It calls `ECSManager.QueueNewServerSave()` once, preserving its Boolean result.
This is the game's ordinary automatic-save queue. `SaveSystem.Save()` is not
used because it disables player and inventory systems for shutdown saving.

An empty server pauses simulation. While the request is pending, the extension
flushes the queued event and advances `SerializeWorldRunSystem`, the native chunk
preparation normally performed by simulation. It then advances the
serialization-group / BeginSimulation ECB / serialization-group sequence used
by `SaveSystem.SaveDone`, every 200 ms with
the protocol's two-minute deadline. It never advances the simulation clock,
queues a second save or waits synchronously for the serialization worker.
World changes, expiry and disposal release the pending operation without retry.

`SerializeWorldSystem.LastWorldWrite` changes after the game submits serialized
bytes to its own filesystem queue. Advancement ends only after that changes,
the native serialization state is `Idle`, and no save trigger remains. This
also drains a request queued while an earlier automatic save is in progress. The
receipt is `dispatched`, displayed as a requested save, never `completed`.
Serialization errors leave the request unconfirmed. The extension does not
infer disk success from a timestamp, log line or another task's write, and does
not replace the game's serialization, filesystem or error handling.

## Shared protocol and installer boundary

`SaveProtocol.cs` and `SaveFiles.cs` also compile into the V Rising and Sons of the
Forest extensions. Source is embedded in the desktop application; callers cannot
supply C# source, arbitrary native objects, reflection targets or filenames.
The only operation is `save`. All native calls run on the game's main thread.

Each startup creates a fresh run nonce and credential in
`.langame-world-save/session.txt`, injected through the module-specific process
environment. Requests have a fixed ASCII schema, a unique nonce and a five-second
native admission deadline. The manager verifies the current primary executable,
program ownership and Windows process creation identity, pins ordinary files and
ancestors, and publishes once. The peer publishes a `dispatching` marker before
the native call, then `dispatched`, an explicitly confirmed `completed`, a
definitive preflight rejection, or `unknown`.
The last 64 nonce results prevent duplicate execution of replayed frames.

A timeout, process change, failed reply publication or exception after admission
is an unknown outcome. It is never retried automatically. A `dispatched` result
is a pending receipt, not disk completion. The actual blocking worker retains
both the instance mutation guard and storage lease if its caller is cancelled.
Only an adapter's explicit `SaveReceipt.Completed` can emit a completed frame;
bool acceptance continues to emit dispatched. Both terminal receipts are cached
by nonce and recovered from the persisted response after a loader reload.
An asynchronous adapter can return `Pending` and observe its own native
operation on subsequent owner-thread ticks. The loop owns at most one such
request, retains its nonce and cached executing receipt, and bounds observation
with a monotonic two-minute deadline. Submission or completion updates that same cached nonce;
failure, expiry or disposal releases observer ownership without native replay.
An already available native completion is recorded before expiring an otherwise
unfinished observation; the manager's independent 125-second total deadline
still bounds the caller's wait.

The `.langame-world-save.json` receipt records source and installed payload hashes
plus pending publication identities. Unknown or changed plugin files are
preserved. Refresh only repairs or replaces verified owned files; first-time
installation uses exclusive creation. User save directories are never edited by
the installer.

Database status alone does not authorize preparation. Windows process enumeration
also checks the selected module's fixed executable against the canonical private
runtime path before any loader/plugin publication and session refresh. An
unmanaged process using that path blocks those writes. Before publishing a save,
the same check requires exactly the current managed PID; a second process sharing
the program and IPC directory is rejected. Other instances using different
canonical program paths do not block this instance.

Run the isolated protocol checks with PowerShell:

```powershell
& modules/corekeeper/control/Test-Control.ps1
```

These checks exercise real pinned file IPC with synthetic native callbacks. They
do not start a server or prove native disk completion. Runtime compatibility must
be checked again when native package hashes change.

Native acceptance uses both admitted server packages: an uninitialized empty
world rejects without writing, and an initialized world's manual snapshot is
copied before shutdown and loaded in a separate process. Normal shutdown saves
are not used as evidence that the preceding manual save succeeded.

Build the production extension against the admitted package with
`Build-Control.ps1 -Module corekeeper -RuntimeRoot <runtime> -OutputDirectory <external-output>`.
