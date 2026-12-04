# Terraria native manual save

The official Windows 1.4.6.2 server uses world format 329. LanGame sent one
save request and captured the primary world at midnight before shutdown. A
fresh process loaded the same file and returned midnight on `time`. Both
processes exited normally. Separate upgrade runs loaded the previous saves
from 1.4.6.1 and from the 1.4.5.6 to 1.4.5.8 chain.
See the [1.4.6.2 managed checkpoint and upgrade evidence](../reference-fixtures/2026-12-02-vanilla-1462.json).

Managed tModLoader v2026.10.3.1 runs Terraria 1.4.4.9 and uses world format
279. LanGame installed the new release and private .NET 8.0.0 into a fresh
runtime directory with the existing v2026.09.3.1 world and Workshop files.
With ExampleMod enabled, two managed processes loaded the same world and
selected the matching Mod version. Both shut down normally.
See the [tModLoader upgrade evidence](../reference-fixtures/2026-12-02-tmodloader-stable.json).

On vanilla 1.4.6 the GNS UDP socket shares the game TCP port and listens on all
interfaces. LanGame disables GNS for a specific bind address or a TCP-only
instance. The native TCP listener continues to use the configured address.
LanGame writes `upnp=0` when automatic port forwarding is off and `upnp=1`
when it is on. An isolated vanilla server with `upnp=0` accepted the native
time query while its TCP and GNS UDP sockets listened on the same port.

The module's `save_world` action sends exactly one `save` to the current
managed `main` process. It keeps the server running and does not create a backup.

The selected Terraria or tModLoader server receives its native command on
managed stdin. Existing runtime and Mod choices are retained. Saving does not
install a startup hook, rewrite the executable or require the retired writer
observer profile.

A successful native submission returns `save_completion=requested`. Maintenance
and the server card report that the save request was sent and the game performs
the save. This is not a per-request disk-completion, content-readback or
power-loss guarantee. A delivery error or timeout remains unknown; the manager
does not automatically repeat the save. Check the game console before retrying.
