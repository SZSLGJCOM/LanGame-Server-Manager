<p align="center">
  <a href="https://langame.cn/products/langame-server-manager/"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg"><img src="assets/logo.svg" alt="LanGame Server Manager" width="420"></picture></a>
</p>

# LanGame Server Manager

[简体中文](README.md) | [English](README.en.md)

[Website](https://langame.cn/) · [Product page](https://langame.cn/products/langame-server-manager/) · [Documentation](docs/README.md#english) · [Hosting guides](https://langame.cn/hosting/)

LanGame Server Manager is a Windows desktop app for installing, configuring, and running dedicated game servers, turning a spare laptop, an old PC, or a Windows Server machine into a game host.

> ⭐ If LanGame Server Manager makes hosting easier for you, consider giving it a Star to support continued development!

<p align="center">
  <img src="assets/lgsm-system-49eec728.webp" alt="LanGame Server Manager interface" width="920">
</p>

## Features

- One-click server installation with managed SteamCMD and required runtimes
- Native per-game settings with isolated instances
- Mod installation, updates, and management
- LanGameCMD runs servers in the background without opening a separate console window
- Resource and instance status monitoring
- Player management, plus GM tools for supported games
- Save import, backup, and recovery
- Optional LAN AI assistant (bring your own model service)

Supports [36 games](docs/games.md#english).

## Download and get started

Download the Windows installer from [GitHub Releases](https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases), install it, and add a server in the app. Runs on Windows 10 / 11 and Windows Server.

Players on the same LAN can join directly, or you can pair it with networking tools such as Radmin VPN or Hamachi. On startup, the app tries to configure Windows Firewall and may request administrator approval. If the server starts but players cannot connect, check firewall warnings and port settings. For public hosting, configure port forwarding on your router. See the [networking guide](https://langame.cn/networking/).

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
