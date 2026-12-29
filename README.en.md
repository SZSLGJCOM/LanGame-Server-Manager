<p align="center">
  <a href="https://langame.cn/products/langame-server-manager/"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg"><img src="assets/logo.svg" alt="LanGame Server Manager" width="420"></picture></a>
</p>

# LanGame Server Manager

[简体中文](README.md) | [English](README.en.md)

[Website](https://langame.cn/) · [Product page](https://langame.cn/products/langame-server-manager/) · [Documentation](docs/README.md#english) · [Hosting guides](https://langame.cn/hosting/)

LanGame Server Manager is a Windows desktop app for installing, configuring, and running dedicated game servers on a spare laptop, desktop PC, or Windows Server machine.

> ⭐ If LanGame Server Manager makes hosting easier for you, consider giving it a Star to support continued development!

<p align="center">
  <img src="assets/lgsm-system-49eec728.webp" alt="LanGame Server Manager interface" width="920">
</p>

## Features

- Server installation, file verification, and updates with managed SteamCMD and required runtimes
- Native game settings, per-instance ports, and [automatic startup](docs/server-configuration.md#automatic-instance-startup)
- [Mod installation, updates, and management](docs/server-configuration.md#mod-support-by-game) for supported games
- LanGameCMD runs servers in the background without opening a separate console window
- Resource and instance status monitoring
- [Player management](docs/player-center-capability-matrix.md#english-summary) and GM tools for supported games
- [Save import](docs/game-save-import.md#english), [backups, recovery, and instance archiving](docs/runtime-lifecycle.md#saving-shutdown-and-retained-data)
- Optional LAN AI assistant (bring your own model service)

The current source supports [42 games](docs/games.md#english). Game availability in the installer depends on the release.

## Download and get started

Download a Windows x64 installer from [GitHub Releases](https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases). The app runs on Windows 10, Windows 11, and Windows Server.

- **Online** `_x64-setup.exe` is smaller and downloads WebView2 from Microsoft if needed.
- **Offline** `_x64-offline-setup.exe` includes the full WebView2 installer. Both editions download game server files separately.

1. In **Library**, select a game and click **Install server files**. Some games require a Steam account with access to the server tool.
2. Once installed, enter a name and click **Create instance**. Before running multiple instances, check how the game [handles ports, program files, and saves](docs/server-configuration.md#instance-isolation).
3. Select the instance in **Servers**. Check the [first launch requirements](docs/server-configuration.md#first-launch-requirements) for configuration files or host tokens, save your settings, and click **Start**.

Games that support direct connections can use your LAN or a virtual network such as Radmin VPN or Hamachi. The app may request administrator approval to configure Windows Firewall. If players cannot connect, check firewall warnings and port settings. Public connections may also require port forwarding on your router. See the [networking guide](https://langame.cn/networking/).

## Development

[Build from source](docs/development.md#english) · [Contributing](CONTRIBUTING.md#english) · [Privacy](PRIVACY.md#english)

## License

Source-available and free for noncommercial use. Individuals and player communities are welcome to host games, study the source, and make private changes.

Commercial use (including business promotion and customer acquisition), repackaging, independent modified releases, or presenting this project as your own product require prior written authorization. See the [license](LICENSE).

## LanGame products

- [LanGame OS Orbit](https://langame.cn/products/langame-os-orbit/): an AI game terminal for PC players; players on the same network can discover and join supported servers from Orbit
- [LanGame OS Stellar](https://langame.cn/products/langame-os-stellar/): an AI venue management platform for esports spaces
- [LanGame OS Lunet](https://langame.cn/products/langame-os-lunet/): play PC games on your phone and turn Android into your portable gaming handheld. Streaming is supported, with local emulators and on-device PC gaming under continued development

## Community

Introductions, tutorials, reviews, and sharing with attribution are welcome. Please link to the [official repository](https://github.com/SZSLGJCOM/LanGame-Server-Manager) or [official downloads](https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases).

[Issues](https://github.com/SZSLGJCOM/LanGame-Server-Manager/issues) · [Report a security issue](SECURITY.md#english) · [WeChat Official Account](assets/wechat-official-account.jpg)
