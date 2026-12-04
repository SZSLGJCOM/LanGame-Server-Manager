# Unturned native manual save

The module's `save_world` action sends exactly one `Save` to the current
managed `main` process. It keeps the server running and does not create a backup.

The dedicated server receives its native command on managed stdin. LanGame
does not install the former SaveControl module or Harmony payload for saving.
Existing gameplay Modules, Workshop content and loader configuration are retained.

A successful native submission returns `save_completion=requested`. Maintenance
and the server card report that the save request was sent and the game performs
the save. This is not a per-request disk-completion, content-readback or
power-loss guarantee. A delivery error or timeout remains unknown; the manager
does not automatically repeat the save. Check the game console before retrying.

## Existing worlds from earlier releases

Unturned reads everything after `+LanServer/` or `+InternetServer/` as the
ServerID. Earlier manager versions could place optional flags there and create
a second directory such as `Servers/<instance-id> -LogGameplayConfig`.

If the manager reports an old directory, stop the server and retain copies of
all its ServerID directories outside `Servers`. Identify the world you used
from its `Level` and `Players` contents. Put that server's files in
`Servers/<instance-id>` and move the suffixed directories outside `Servers`.
Keep the copies until the selected world, player data and a new backup have
been verified. Changing flags between runs could have created several worlds.
