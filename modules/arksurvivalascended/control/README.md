# ARK: Survival Ascended native manual save

The `save_world` action sends the original `saveworld` command through Source
RCON. Enable `rcon_enabled`, configure `admin_password` and the map's TCP `rcon`
port, then restart after configuration changes.

The manager validates every enabled running map before submission and sends
once per map. A later failure reports already-submitted and unattempted targets;
it does not replay earlier requests. Normal shutdown remains its separate
native save-and-exit sequence. The normal stop command allows 180 seconds for
native exit. Tests measured 112 seconds for a fresh Dragontopia world and 60
seconds after reopening its save. The separate desktop application exit
watchdog allows five minutes for all instances and backups combined.

Dragontopia startup uses the `advertising for join` log marker. The smoke check
and runtime readiness check both allow 30 minutes. On Windows dedicated build
27306884, a fresh test world advertised at 696 seconds, after the previous
600-second smoke window had expired.

For a selected address, the manager sets `MultiHome` in `GameUserSettings.ini`
and passes `-MULTIHOME=<address>`. On build 27306884, repeating the address
in the map URL caused The Island to listen on all interfaces with a single-word
session name. Omitting the URL option restored the requested loopback binding
on the same save. The Steam query port still listened on `0.0.0.0`. The manager
checks the selected address on the game UDP port before waiting for advertisement.

Saving no longer installs or calls `LgsmWorldSave.Save/Query` or a request-bound
writer-verification plugin. Existing ArkApi/AsaApi and LgsmArkTools used for other
operator features, game Mods and loader configuration are retained.

A successful native submission returns `save_completion=requested`. Maintenance
and the server card report that the save request was sent and the game performs
the save. This is not a per-request disk-completion, content-readback or
power-loss guarantee. A delivery error or timeout remains unknown; the manager
does not automatically repeat the save. Check the game console before retrying.
