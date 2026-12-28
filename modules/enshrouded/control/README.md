# Enshrouded server control

This independently implemented Windows x64 bridge is installed as `dbghelp.dll`
beside the owned dedicated-server executable. `MiniDumpWriteDump` always forwards
to the Windows system DLL. Control starts only when the adjacent plain directory
`.langame-enshrouded-control` contains a plain `enable` file whose entire contents
are `LGSM_ENSHROUDED_CONTROL_1\n` (LF, no BOM). The Rust installer owns the runtime
marker, instance binding, payload integrity and stopped-process installation.
Files or directories with reparse attributes are rejected. The enable file is an
explicit local opt-in, not a password; an operator able to replace the DLL already
has process code execution authority.

The compiled profiles cover these exact official executable SHA256 digests:

| Steam public build | Executable SHA256 | Admitted scope |
| --- | --- | --- |
| 25967645 | `4de2acdd3b18e562f129bc488a2daea2da16b00341497304423e1e18c49a83ba` | Player control and world saving; earlier acceptance below |
| 25988414 | `b627639ce4a3f8c940fe90afa1d36ed59db3ff9ced24e935890eb7c99b04d5bf` | Player control; immediate world saving remains unsupported |
| 26083076 | `d7baa768eb00aa895d9f5a1cd8747ccf66858c7b542f50983092b2e3261588ee` | Player-control ABI checked statically and world saving verified below |
| 26404334 | `c5c9fe50c6398d2adedd98923c2d04bf9d9b4af64c1447ac167cdf8f874ff84f` | Player observation and world saving. Kick, ban and unban use the statically matched dispatcher. |
| 26430253 | `f0d824be7fcd48ebfe2458ff5c28da26060c2074e3ec1fcac587e5a1d508aeb2` | 1.0.1.2: player observation, world saving, kick, ban and offline unban; direct static ABI inspection and inert PE tests. |

The release profile inventory is [supported-builds.json](supported-builds.json).
On build **27235125** (server game version 1321983), the signed Enshwick
alpha.17 loader initialized Admin Tools 0.2.0. Its startup log reported that
the world-loaded event was unavailable, and Admin Tools never opened its RCON
listener. A separate Luau mod read the active test world through the public
SDK. Immediate save, kick, ban and unban each returned unavailable. The
dedicated server still saved the world during normal shutdown. For this build
the stock server documents moderation through the in-game Social tab and ban
list edits while stopped. [Public API acceptance](../reference-fixtures/2026-12-11-public-admin-api-build-27235125.json)

### Local player management with Takaro

**Manage players locally with Takaro** is optional. LanGame checks the server executable,
ZIP and DLL against the reviewed SHA-256 values before using a package.

| Steam build | Game build | Connector |
| --- | --- | --- |
| 27410843 | 1326332 | [Takaro 0.15.1](https://github.com/gettakaro/connectors/releases/tag/enshrouded-v0.15.1) or 0.14.0 |
| 27235125 | 1321983 | Takaro 0.15.1, 0.14.0 or a previously verified 0.12.1 or 0.13.0 preview |

The [upstream Windows guide](https://github.com/gettakaro/connectors/blob/463040631d185f1b6b2394fec04aada8ffd5d503/games/enshrouded/README.md)
lists both builds for the same DLL. The [publisher’s test report](https://github.com/gettakaro/connectors/releases/download/enshrouded-v0.15.1/takaro-enshrouded-0.15.1.verify-proton-1326332.json)
records the executable hash for 27410843 and a successful startup and health check under Proton.
The [local API](https://github.com/gettakaro/connectors/blob/463040631d185f1b6b2394fec04aada8ffd5d503/games/enshrouded/mod/docs/API.md)
must report the expected game build and installed plugin version before moderation actions.

LanGame reuses a matching ZIP from `extensions/enshrouded` in its data directory.
For offline setup, put `takaro-enshrouded-plugin-proton-1326332-0.15.1.zip` there.
With an empty cache LanGame downloads the stable release. The older preview assets
were withdrawn. Cached previews remain available for 27235125 only.

Updates and repairs upgrade an older managed connector to the preferred stable release.
If the upgrade fails, a compatible installed connector remains in place and the
maintenance log records the reason. External copies remain under operator control.

The connector serves the player list and
moderation through authenticated HTTP on `127.0.0.1:18890`. One instance per host can
use that port. When the port is busy, the game build is unsupported or a verified
package is unavailable, the instance can start without the connector. LanGame
records the reason and removes only its own unchanged proxy. An external or
modified proxy that cannot be safely disabled still blocks startup. Stopped
maintenance can prepare the connector while another instance uses the port.
LanGame verifies the connected socket belongs to the selected game
process before sending the instance's credential, and disables the connector's cloud
connection. Live bans require a logged-in player. The connector can remove an existing
ban when its account cache maps the native ban to the same Steam identity.
The local HTTP API has no independent world-save command. [Candidate and stock acceptance](../reference-fixtures/2026-12-11-takaro-local-management.json)

Adding a compiled profile is not publication or real-client acceptance: the
independent release tool also requires the final DLL's moderation test receipt.
On 26404334 and 26430253 the extension verifies the dispatcher entry and five additional
loaded-code windows. If any of these six differ, the roster and save hooks
keep their independent admission checks. The extension reports
`moderation_supported: false` and rejects kick, ban and unban on the owner
thread. The manager also suppresses player action bindings and offline unban.
Both the on-disk digest and loaded PE/entry bytes must match. Unknown builds retain
dump forwarding and do not install control hooks. No game binary is distributed.

## Independent updates and maintenance

LanGame maintains this bridge in this repository. Steam does not provide this
extension or guarantee the internal functions it uses. A game hotfix can move
those functions even when their behavior remains the same. Each supported profile
therefore pins the executable digest, PE identity and native entry bytes; new
builds require inspection and validation before they can control players.

Before starting an Enshrouded instance, the manager hashes its actual executable
and selects only locally verified exact-build support from the signed cache or
built-in payload. Missing compatible support is optional: the unchanged owned
proxy is retired before normal game startup continues without the extension.
Unknown or modified `dbghelp.dll` files are preserved and block startup because
they would still be injected. Local ownership, path, publication and cleanup
failures also block startup; they are not treated as an unavailable update.
Hashing, signature checks and file work run off the async executor.

Each normal start may also launch one bounded background check of the published
signed feed. Until a signed revision has been verified, the manager uses
[GitHub's matching references](https://docs.github.com/en/rest/git/refs#list-matching-references)
to look for the exact `refs/tags/enshrouded-control` tag. Without it, the manager
skips the manifest and signature downloads. A versioned DLL tag alone does not
publish the feed. After verifying a revision, the manager checks the feed directly
and reports missing assets even if the cached DLL has been removed.

Startup never waits for the network or maintenance work. Concurrent
starts do not queue extra checks; after an attempt ends, a later normal start may
check again. Downloads only update the application cache. They cannot replace a
live runtime DLL, restart a server, change game configuration or update the game.
A downloaded compatible extension is prepared at the next normal stop/start.
An explicit program update or validation on a stopped independent instance
checks the signed feed, with a 20-second budget including any wait for another
refresh. A start that actually updated or repaired the game also performs this
check before launching it. The same operation installs any verified matching
bundle. Explicit maintenance reports when it used a verified local bundle
because the source was unavailable, or when no compatible bundle exists.
An unknown executable disables native player-management actions and shows
the reason beside the buttons; the server remains available for normal gameplay.
Immediate saving also requires an admitted save profile. When preparation has
already identified an unsupported executable, saving reports the incompatible
game version before opening absent control files, and sends no request. A
player-control-only profile reports that saving is unsupported separately.

The independent trust root is [update-public-key.pub](update-public-key.pub),
separate from the desktop updater's key. Both the manifest and the DLL use standard
four-line minisign `ED` signatures (Ed25519 over Blake2b-512), including a signed
purpose comment. Signatures, exact executable membership, payload length/digest
and a monotonic revision are checked before caching/installing; installed signed
evidence is verified again when native control is opened. Public download URLs
are derived from the fixed repository and signed version, never supplied as
arbitrary URLs by metadata.

- Moving feed: `https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/enshrouded-control/manifest.json`
- Feed signature: the same URL with `.minisig` appended.
- Immutable payload: `.../releases/download/enshrouded-control-v<version>/Lgsm.Enshrouded.Control_<version>_windows-x86_64.dll`, plus `.minisig`.

These GitHub releases are marked prerelease and `make_latest=false` so the desktop
application's stable update feed remains independent. The extension's own feed
is its production channel despite that GitHub display label. The versioned
payload and signatures are never overwritten. The small moving manifest/signature
pair cannot be replaced atomically through GitHub's asset API; clients reject
mixed pairs during publication and retain verified support.

The manifest contract is deliberately bounded:

```json
{
  "schema": 1,
  "module_id": "enshrouded",
  "protocol": 1,
  "target": "windows-x86_64",
  "version": "1.0.0",
  "revision": 1,
  "profiles": [
    {"game_build_id": "25988414", "executable_sha256": "b627639ce4a3f8c940fe90afa1d36ed59db3ff9ced24e935890eb7c99b04d5bf"}
  ],
  "dll": {
    "asset_name": "Lgsm.Enshrouded.Control_1.0.0_windows-x86_64.dll",
    "sha256": "<final-DLL-sha256>",
    "size": 123456
  }
}
```

The example is explanatory metadata, not a signed release. Unknown fields are
rejected. Every release increments both the strict `major.minor.patch` version
and the positive revision; previously verified profiles must be retained. The
DLL limit is 1 MiB. The exact signed comments are
`lgsm-enshrouded-control-manifest:1` and
`lgsm-enshrouded-control-dll:<version>`.

### Detecting game updates

[track-enshrouded-build.yml](../../../.github/workflows/track-enshrouded-build.yml)
is a manual maintainer diagnostic (`workflow_dispatch`). It has no schedule,
client event submission or automatic publication. Run it when investigating a
reported failure. If the exact feed tag is absent, the report records
`feed_status: unpublished` and `supported: null`. The workflow emits
`supported=unknown` and skips issue creation. A failed tag lookup, malformed
response, missing asset for a published tag or invalid signature fails the check.
The workflow downloads Valve's
[official SteamCMD](https://developer.valvesoftware.com/wiki/SteamCMD), refreshes
anonymous app metadata for app `2278520`, reads `depots/branches/public/buildid`,
then compares it with the cryptographically verified published feed. A new build
opens one compatibility issue, deduplicated across open and closed issues. The
job retains a small detection report. Metadata/network/signature errors fail the
job instead of claiming that the game is supported.

Player-management compatibility is maintained manually in this repository when
a failure is reported; keeping every game build current is not a prerequisite
for opening or playing on a server. Detection does not alter profiles, sign or
release code. The maintainer must
obtain the official binary in isolation, inspect the native ABI/entry points,
run the C++/Rust tests, and verify real kick, ban and unban on the target build.
Keeping a signed updater cannot make an unknown native ABI safe automatically.

### Build, sign and publish a verified extension

The independent private key is a PKCS8 Ed25519 file in the publisher's protected
local directory. It must never be committed, uploaded, printed, or embedded in
the app. Preserve a secure backup of the established key; generating a different
root would require a desktop update before existing clients could trust it.
`scripts/enshrouded_control_package.cjs init` is a one-time provisioning command,
not a release step. Create and restrict its repository-external parent directory
to the publisher account before using it. No private key is needed for ordinary
development or verification.

Build into a new external directory with `build_enshrouded_control.ps1 -RunTests`.
After the actual moderation acceptance, save a private local receipt:

```json
{
  "schema": 1,
  "dll_sha256": "<final-DLL-sha256>",
  "profiles": "<the exact supported-builds.json array, not this placeholder>",
  "verified_actions": ["kick", "ban", "unban"],
  "evidence": "<local native and real-client acceptance evidence location>"
}
```

The receipt binds the exact compiled payload/profile inventory to the maintainer's
real-action evidence. It is not distributed with the public artifacts and does
not prove those actions automatically. Keep test account names, addresses and
credentials out of public release notes.

From the repository root, choose an unused external staging directory:

```powershell
$extensionStaging = 'C:\ReleaseStaging\enshrouded-control-1.0.0'
$env:LGSM_ENSHROUDED_SIGNING_KEY_PATH = Join-Path $env:LOCALAPPDATA 'LanGame\Publisher\EnshroudedControl\signing-key.pem'
node scripts/enshrouded_control_package.cjs package `
  --dll 'C:\ReleaseStaging\enshrouded-native\dbghelp.dll' `
  --profiles (Join-Path (Get-Location) 'modules\enshrouded\control\supported-builds.json') `
  --acceptance 'C:\ReleaseStaging\enshrouded-moderation-acceptance.json' `
  --version 1.0.0 --revision 1 --private-key $env:LGSM_ENSHROUDED_SIGNING_KEY_PATH --out $extensionStaging
python -B scripts/publish_enshrouded_control.py --directory $extensionStaging
```

The first command signs and independently verifies the package; existing staging
directories are refused. The second is a local verification/dry run and makes
no network requests. After the complete tested source is committed and available
on GitHub, publish it using that exact commit:

```powershell
python -B scripts/publish_enshrouded_control.py --directory $extensionStaging `
  --source-commit '<exact-40-character-source-commit>' --execute
```

For the first release, publish and verify this feed together with desktop 0.1.3.
Later manual fixes can ship as small signed extensions or with a desktop release.
A source push alone does not distribute a compiled fix to installed clients.
No periodic tracking job or automatic adaptation/publishing service is needed.

The publisher uses `GITHUB_TOKEN`/`GH_TOKEN`, or Git's configured credential
helper, without printing credentials. It verifies local signatures/checksums,
rejects revision rollback or mutation of existing versioned files, uploads and
reads back all immutable assets, publishes that version, and only then advances
the small signed feed. The immutable release includes the DLL/signature,
manifest/signature, `LICENSE.txt`, `LICENSE.minhook.txt` and `SHA256SUMS`; both
licenses are copied unchanged from source and linked from the release notes.
It rejects unexpected feed assets and concurrent feed
advancement. A damaged/incomplete existing feed fails closed for maintainer
repair unless it belongs to the current publisher's recorded interrupted update.
Before changing the feed, it atomically saves a publication intent beside the
staging directory, binding the original signed pair, exact target hashes/version/
revision and feed release ID. Repeating the same publication command recovers
missing, mixed or completed target files only when every remote file is either
the original bytes or the verified target bytes. It revalidates the immutable
target before recovery, rejects unrelated/newer content, and removes the intent
after successful feed verification. Keep that intent and staging directory until
publication succeeds. This first implementation uses GitHub directly; it does not provide a
regional extension mirror or an availability guarantee.

Run the maintenance regressions without private keys:

```powershell
node --test scripts/tests/enshrouded_control_package.test.cjs
python -B -m unittest scripts.tests.test_track_enshrouded_build scripts.tests.test_publish_enshrouded_control
```

The signed fixtures under `apps/desktop/src-tauri/test-data/enshrouded-extension`
use a discarded one-time test key and inert text payload. Their public key is
independent of production and cannot authorize a real extension.

## Identity and native calls

The native addresses are specific to each executable:

| Build | `updatePlayers` | identity helper | `accountAction` | helper caller A | helper caller B |
| --- | --- | --- | --- | --- | --- |
| 25967645 | `0x7b33e0` | `0x9f54d0` | `0x79ba20` | `0x7b3aaf` | `0x7b489e` |
| 25988414 | `0x7b34c0` | `0x9f5bc0` | `0x79bb00` | `0x7b3b8f` | `0x7b497e` |
| 26083076 | `0x7b5800` | `0x9f7600` | `0x79de40` | `0x7b5ecf` | `0x7b6cbe` |
| 26404334 | `0x7bed90` | `0xa01f50` | `0x7a6e50` | `0x7bf45f` | `0x7c02a3` |

The transparent update observer enters the original `updatePlayers` after
restoring its original registers, flags, stack and return address. The native
helper has verified inputs RCX=output, RDX=session manager, R8D=full session handle,
and AL=0 for success. Its two original `updatePlayers` return sites are pinned
per profile. The second observer
calls the relocated original helper with these three inputs, then copies logical
identity fields and name bytes from the native caller's own deep-copy output.
It preserves native return registers/flags and ordinary unwind behavior. It never
retains native name pointers, reads the active snapshot tables itself, or installs
a publication hook.

At each update entry the bridge compares all 16 current server slots with its
private cache. Nonzero handles require phase byte 3, the complete full handle,
the same name, Steam platform byte 3, nonzero native account hash/platform ID,
fresh native observation within 1,000 ms, and no duplicate identity. Other occupied
phases and missing/unknown identities make `complete=false`; an all-empty slot
table is a complete empty observation. Phase 3 describes the native connected
state used here, and does not assert that a character has entered the world.
The Rust consumer independently verifies the platform ID to native hash mapping.

Every invalidation retires a bridge generation. A new observed identity gets a
new nonzero generation, including a reused full handle after an observed departure
or transition. Server/manager or owner-thread changes permanently disable authority
for that process. Native immunity is the server-slot permission byte AND **1**;
The native copied projection flag at +0x148 equal to 1 also sets immunity (2 does
not); both independent native guards are represented. No permission bits or
native immunity guards are modified.

`accountAction` has verified RCX=Server and RDX=0x18-byte event inputs
(native account hash at +8, action byte at +0x14: 0 kick, 1 ban, 2 unban). Only the
existing update owner thread calls it. Its own fresh session/hash and immunity
checks remain intact. Returning from this call means **dispatched** only. The
Rust caller confirms departure and the canonical native configuration; absence of
confirmation is an unknown/partial result and must not cause automatic redispatch.

## Protocol 1

All files are confined to `.langame-enshrouded-control`. Outputs are bounded to
64 KiB and written using plain `*.tmp` files and atomic replacement. After a crash,
the owning installer may retire the three plain owned `players.json.tmp`,
`response.json.tmp` and `status.json.tmp` files while the process is stopped. An
unexpected existing temporary file causes fail-closed behavior.

`players.json` has exactly these fields:

```json
{"protocol":1,"pid":123,"creation_time":"456","run_id":"0123456789abcdef0123456789abcdef","sequence":"10","tick_ms":"10000","complete":true,"issue":"none","players":[{"session_handle":64,"generation":"1","account_id":"7105925790711809417","platform":3,"platform_id":"76561197960265729","name":"Synthetic player","moderation_immune":false}]}
```

The example uses the independently verified synthetic platform/hash pair; it is not a real player account.
`creation_time` is the raw Windows creation FILETIME u64. `run_id` is 16 bytes
generated with `BCryptGenRandom`, serialized as 32 lowercase hex characters.
`sequence`, `tick_ms`, `generation`, `account_id` and `platform_id` are decimal
u64 strings without leading zeroes. `tick_ms` uses `GetTickCount64`. Sequence
increases at each native update, and the worker publishes the latest observation
every 100 ms while updates arrive. `issue` is `none` on a complete snapshot and a
bounded ASCII reason otherwise. The observer never performs file I/O.

`request.txt` is at most 1,024 ASCII bytes, LF-only, with this exact field order,
exactly one trailing LF and no extra/unknown/duplicate fields:

```text
LGSM_ENSHROUDED_CONTROL_1
request_id=0123456789abcdef0123456789abcdef
run_id=fedcba9876543210fedcba9876543210
action=ban
snapshot_sequence=10
session_handle=64
generation=1
account_id=7105925790711809417
expires_at_tick=15000
```

IDs are exactly 32 lowercase hex characters. Action is `kick`, `ban` or `unban`.
Numbers are unsigned decimal with overflow checking and no leading zeroes.
The runtime must bind requests to the selected run and original snapshot tick,
and publish them atomically. Online actions require a nonzero handle/generation,
a nonzero sequence no newer than current, a complete fresh current snapshot,
the same current handle/generation/hash, and no immunity. Offline unban requires
handle, generation and sequence all zero, a nonzero account hash, and a fresh
live bridge observation. Expired requests or expiry over 15 seconds in the future
are rejected. The Rust caller further limits expiry to the selected tick +15s
and current tick +5s.

There is one outstanding queue slot and 16 history slots. Pending/dispatching
records are retained; completed records are reusable only after their request
expiry. When all slots are occupied, new requests are rejected rather than
evicting an unexpired nonce. Run identity and bounded expiry are checked before
reserving history. Identical IDs reuse the recorded response; changed payloads
with the same ID are rejected. Busy queues reject rather than overwrite.
Stopping retires pending requests. Only the native owner callback dispatches.

`response.json` has exactly:

```json
{"protocol":1,"pid":123,"creation_time":"456","run_id":"0123456789abcdef0123456789abcdef","request_id":"fedcba9876543210fedcba9876543210","action":"ban","account_id":"7105925790711809417","status":"dispatched","issue":"none"}
```

Moderation status is `dispatched` or `rejected`; immediate world saves may also
return `completed` after the exact native persistence operation succeeds. Rejection
includes a bounded ASCII `issue`.
`status.json` is separate diagnostic metadata and includes the pinned executable
digest. It carries no player names, platform IDs or account hashes. Players and
responses are private protocol data, not audit/log records.

## Build and verification

```powershell
.\scripts\build_enshrouded_control.ps1 -OutDir C:\absolute\external\build -RunTests
```

The MSVC x64 Build Tools are required. All objects, executables and `dbghelp.dll`
go to `OutDir`, which must be outside the source repository. Original bridge
sources use `/W4 /WX`; untouched upstream MinHook is built with `/W4` and retains
its existing warnings. The tests exercise the original ABI via real MinHook
trampolines, flags/return values, virtual unwind points, strict protocol parsing,
cache generations, stale/changed targets and immunity. Synthetic tests do not
prove actual player moderation; isolated native verification is a separate step.

Once enabled, the module and all installed hooks/trampolines stay pinned until
process exit. `EnshroudedControlStop` stops sampling/worker and joins the worker;
it does not unload installed hooks. The owning runtime removes/replaces the
payload only after the owned process actually exits.

Each actual MinHook trampoline is checked against its fixed 5/6-byte relocated
prefix and 14-byte absolute handoff. A private read-only V2 unwind record describes
only the relocated PUSH/ALLOC effects, without falsely declaring that handoff an
epilogue. V1 incorrectly treats this FF25 as an already-restored tail epilogue;
simply increasing the prologue size does not repair that behavior. V2 encoding
is cross-checked against the [LLVM emitter](https://llvm.org/doxygen/MCWin64EH_8cpp_source.html).
Before enabling either hook, every byte offset of both real trampolines is looked
up with `RtlLookupFunctionEntry` (exact registered table/base required) and tested
with `RtlVirtualUnwind` against synthetic caller RIP/RSP/RBX/RBP. An unsupported
unwinder or any registration/protection/lookup failure disables control while the
original server continues. Registered tables and metadata remain until process
exit, including failed setup after a successful registration.

## Third-party source

Only [official MinHook v1.3.4](https://github.com/TsudaKageyu/minhook/tree/c3fcafdc10146beb5919319d0683e44e3c30d537)
is vendored, at commit `c3fcafdc10146beb5919319d0683e44e3c30d537`. Its original
[LICENSE.txt](vendor/minhook/LICENSE.txt) includes the MinHook/HDE BSD notices;
[SOURCE-MANIFEST.json](vendor/minhook/SOURCE-MANIFEST.json) records upstream Git
blob IDs and SHA256 hashes. It contains no downloaded precompiled DLL. The bridge
and native layout handling were independently implemented from verified binary
facts; no unlicensed third-party connector implementation was incorporated.

## Immediate world saving (2026-10-20)

Read-only inspection of the pinned build `25967645` executable
(`4de2acdd3b18e562f129bc488a2daea2da16b00341497304423e1e18c49a83ba`)
identifies `ForceSave`, `keen::ecs::ForceSave` and
`keen::ds::ecs::ForceSave` as ECS type metadata. These strings do not establish a
callable force-save function or a server command.

Further inspection identified the engine's actual save-request entry at RVA
`0x7ada80`, with ABI `void(Server*)`. Its ordinary autosave caller is `0x7b14df`;
the same entry is used on a player's departure (`0x7b294a`). The separate shutdown
path also calls this helper, but the helper itself neither disconnects players
nor stops a world. It preserves native save admission and queues native
serialization; the bridge never writes native save flags or copies live files.
The existing verified `updatePlayers` observer supplies its owning `Server*` and
owner thread. The exact executable hash and all 32 entry bytes must match before
this save entry becomes available. Build `25988414` retains its separately
verified moderation support but has no admitted save profile yet.

### Build 26430253 / 1.0.1.2 (2026-11-05)

The official public depot `2278521` manifest `8886672487109033979` was acquired
with SteamCMD validation. [Hotfix 1.0.1.2](https://enshrouded.com/en-US/news/changelog-for-hotfix-5-v1012)
identifies release SVN 1287369. Direct inspection of this executable confirms
the existing event, identity-copy, immunity, slot and save-state contracts.
The identity-copy entry moved to `0xa01f40`; its observer return sites remain
`0x7bf45f` and `0x7c02a3`. The account dispatcher remains at `0x7a6e50`, but
its disconnect and unban-queue callees moved to `0xa02c90` and `0xa0ea90`.
The new profile pins the corresponding complete 32-byte windows separately.
Unban still consumes the native account hash before online-player enumeration.

The native profile, Rust installer allowlist and release inventory all include
the new executable and retain the four earlier profiles. The
[static record](../reference-fixtures/2026-11-05-native_control_build_26430253.json)
records direct inspection of the new binary, not a full comparison with the
unavailable 1.0.1.1 binary. The previous source rejected the new executable;
the updated source passes inert admission and capability mutation checks.
The MSVC native tests and source-registration consistency tests passed. No game
process, real-client moderation, installer package or deployment was involved.

### Build 26404334 (2026-11-04)

The Steam public server reports Keen SVN 1285601, corresponding to
[Hotfix 1.0.1.1](https://enshrouded.com/en-US/news/changelog-for-hotfix-4-v1011).
This build uses a larger update stack frame. Its two identity lookup calls
still provide the output buffer, manager and full handle. Their return RVAs
are `0x7bf45f` and `0x7c02a3`. The exact executable, loaded PE, entry bytes
and both call destinations must match. The local copy routine and its record
copier have the same normalized instruction sequences as build 26083076.

The native save helper at `0x7b9390` binds the request to the same context and
sequence. The persistence check at `0x7c4b10` advances phase 5 to phase 6 on
success. The result path retains the native failure bit and idle transition.
The new stack operands and relocations have their own full 32-byte fingerprints.

The first 26404334 candidate admitted world saving and player observation. On
an isolated Windows host, two fresh non-administrator processes returned
matching completed receipts and wrote their world files. A third loaded an
independent copy of the second 42,833-byte world and reached Run with the same
digest before any save request. All three reported complete empty rosters and
exited with code 0 after Ctrl+C. A synthetic offline unban was rejected by the
extension in that candidate. The exact artifact identities and before/after hashes are in the
[runtime record](../reference-fixtures/2026-11-04-control_build_26404334.json).

The moderation source subsequently bound the official handler at `0x7a6e50`.
Its seven contiguous PE unwind regions contain matches for all 400 non-padding
instructions of the preceding build. All 55 internal direct branches reach
their corresponding destinations. The six added instructions write a
diagnostic code on three array-capacity error paths. The engine still uses
the full session handle, copied native account hash, immunity flags and
separate disconnect reasons for kick and ban. Offline unban uses the supplied
account hash and marks the native configuration dirty. See the
[static moderation record](../reference-fixtures/2026-11-04-native_moderation_build_26404334.json)
for the matched calls and loaded-code gates. This source revision has no new
runtime or real-client moderation receipt.

### Build 26083076 compatibility (2026-10-21)

The current executable is not admitted by adding its hash alone. Its PE timestamp
is `1792507668` and image size is `31264768`, rather than the earlier `31256576`.
The inspected entry RVAs are `updatePlayers=0x7b5800`, `localCopy=0x9f7600`,
`accountAction=0x79de40`, and `saveWorld=0x7afea0`; the two copied-identity return
sites are `0x7b5ecf` and `0x7b6cbe`. The save completion windows moved to
`0x7bb58c` and `0x7b97fe`. The latter has a changed RIP-relative displacement;
its complete new 32-byte signature is pinned separately, not masked at runtime.

An offline Capstone 5.0.7 comparison checked all 1,261 update instructions,
400 account-action instructions, 36 copy instructions, 21 save-entry instructions,
1,057 persistence-state-machine instructions and 129 result instructions against
build 25967645. Only direct-call/RIP relocation and the explicitly compared switch
table RVAs were normalized; internal branches and both switch target offsets
also match. The bridge's Server/save-context/World bindings and flags/phase/
request-sequence offsets remain unchanged. A deeper engine persistence callee
does have shifted internal fields; the bridge never reads that opaque object and
continues to call the game's own implementation.
The copied-identity record, full-handle enumeration and native identity-hash
assignment were also compared and retain their existing layouts.

`native_profile_tests.exe <official-executable-path>` constructs an inert virtual
PE image without executing game code. Both 25967645 and 26083076 pass their exact
identity and native-entry checks. Altering the PE size or a moderation entry
rejects the profile; altering the save, commit or result window disables saving.
The ordinary unknown test executable is rejected. The MSVC `-RunTests` suite also
retains the observer ABI, trampoline unwind, protocol, generation and request
history tests. These checks do not constitute real-client moderation acceptance
on the new build or publication of a signed extension release.

The current production DLL also passed two isolated native save cycles on this
build. Each current `save_world` request was published once, returned a matching
`completed/none` receipt and changed the native `world0.ksd` digest while the game
kept running. Both native Ctrl+C shutdowns exited with code 0. A third fresh
process loaded the exact 42,833-byte snapshot produced by the second manual save
from a separate task-only save directory, reached native `Run`, and retained the
same digest through loading without receiving a save request; it also exited
normally with code 0. No user configuration, existing instance or user save was
used or changed. This checks native persistence and exact-byte recovery for the
newly generated zero-player world; it does not establish player-content recovery,
power-loss durability, real-client moderation or deployment to an existing host.

`world-save.json` is a separate protocol-1 snapshot containing `pid`, decimal
string `creation_time`, `run_id`, decimal strings `sequence`, `tick_ms` and
`generation`, boolean `ready`, and ASCII `issue`. The opaque generation retires
whenever the native Server/save context/World binding changes or unloads.
Readiness requires a current World, native saving enabled and initialized, no
pending save and no shutdown. A save request uses the existing bounded request
envelope with `action=save_world`, `snapshot_sequence` and `generation` from this
fresh snapshot, and `session_handle=0`/`account_id=0`. Moderation validation cannot
authorize this action. Native owner-thread validation binds it to the same run,
current world generation and readiness before invoking the native helper once.
The shared bounded history makes identical request IDs replay their original
receipt; a timeout must never automatically resend.

The native helper's void return establishes admission only. A save now retains
its single-flight request and exact Server/context/World generation plus the
native context's request sequence (`+0x80`) until native completion. Immediately
after the one call, the admitted state must be phase 1 / flags 7. Native
serialization and persistence remain in the engine (`0x7b7330` leading to
`0x7b80d0`); phase 5 calls the native persistence completion check (`0x730820`)
at `0x7b9180`, and only its successful result advances to phase 6 and then idle.
The success branch at `0x7b745b` clears pending to phase 0 / flags 6. Native
terminal failure clears pending while retaining error bit 8, so it cannot
produce a completed receipt. The executable hash and loaded 32-byte windows at
the request, commit-check and result branches must all match.

The observer must actually see that same operation at phase 6 / flags 7 before
accepting its return to phase 0 / flags 6. Merely observing idle after admission
could also represent an unseen reset and stays unconfirmed. A skipped phase-6
sample is not inferred from timing or file changes. Only this full sequence yields
`status=completed, issue=none` and a confirmed desktop result. Native error bit 8
is an error; a changed context, generation, sequence, shutdown, invalid state or
120-second observation timeout remains unconfirmed. The bridge never repeats
the save. A dispatched receipt, a void return, a newer file timestamp or an
adjacent log line never establishes completion. This follows the native
persistence contract; it makes no extra power-loss durability guarantee.

Historical isolated acceptance on 2026-10-19 (before the completion-receipt observer)
used ordinary copied program files and a newly generated
private `world0.ksd`, without copying user configuration or saves. The production
DLL received one `save_world` IPC request on build `25967645`; native flags moved
from 6 to 7 and native save phase from 0 to 1, then returned to idle phase 0/flags
6. The current 42,750-byte world changed SHA256 and modification time while the
server remained running. A subsequent fresh process deserialized that exact
saved file and reached `Run` without another save request. This is actual native
save/restart evidence, distinct from the synthetic protocol and generation tests.

The 2026-10-20 completion observer passed the MSVC control test suite, including
admission versus completion, phases 1-6, terminal error, changed request sequence,
changed generation, a missed phase-6 observation, reset after commit and deadline
cases. A newly built production acceptance executable then ran two isolated
native cycles against the read-only local package: ordinary Start installed the
extension automatically, each formal `save_world` action returned confirmed only
after the native phase-6 boundary, and both normal Stops exited with code 0.
The second cycle used a fresh managed process and passed native readiness again.
Independent process and port checks found both native processes, the fixture,
the test process and its console host gone after cleanup. This verifies the new
native completion path; it does not add player-content or power-loss claims.
