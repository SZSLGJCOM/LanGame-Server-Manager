<p align="center">
  <a href="https://langame.cn/products/langame-server-manager/"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg"><img src="assets/logo.svg" alt="LanGame Server Manager" width="420"></picture></a>
</p>

# LanGame Server Manager

[简体中文](README.md) | [English](README.en.md)

[官网](https://langame.cn/) · [产品页](https://langame.cn/products/langame-server-manager/) · [使用文档](docs/README.md#简体中文) · [开服教程](https://langame.cn/hosting/)

LanGame Server Manager 是一款 Windows 桌面应用，可以在闲置的笔记本、台式机或 Windows Server 上安装、配置和管理游戏专用服务器。

> ⭐ 如果 LanGame Server Manager 让你开服更省心，欢迎点个 Star 支持一下，给我们继续打磨的动力！

<p align="center">
  <img src="assets/lgsm-system-49eec728.webp" alt="LanGame Server Manager 界面" width="920">
</p>

## 功能

- 安装、校验和更新专服，自动准备 SteamCMD 和所需运行库
- 按游戏编辑原生配置，为不同实例设置端口和[自启动策略](docs/server-configuration.md#实例自动启动)
- 按游戏支持的方式[安装、更新和管理 Mod](docs/server-configuration.md#各游戏的-mod-支持)
- 内置 LanGameCMD 在后台托管服务器，无需单独打开命令行窗口
- 资源与实例状态监控
- [玩家管理](docs/player-center-capability-matrix.md)和部分游戏支持的 GM 工具
- [导入存档](docs/game-save-import.md#简体中文)、[备份恢复与实例归档](docs/runtime-lifecycle.md#备份恢复与归档)
- 可选的 LAN AI 助手（使用自己的模型服务）

当前源码支持 [42 款游戏](docs/games.md#简体中文)。已发布安装包的游戏列表以对应版本为准。

## 下载与开始

从 [GitHub Releases](https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases) 下载 Windows x64 安装包，支持 Windows 10、Windows 11 和 Windows Server。

- **在线版** `_x64-setup.exe` 体积较小，缺少 WebView2 时会从微软下载。
- **离线版** `_x64-offline-setup.exe` 内含完整的 WebView2 安装程序。两种安装包都需要另行下载游戏服务器文件。

1. 在「游戏库」选择游戏，点击「安装服务器文件」。部分游戏需要登录有下载权限的 Steam 账号。
2. 安装完成后填写实例名称，点击「创建实例」。多开前请核对[端口、程序和存档的隔离方式](docs/server-configuration.md#多实例隔离)。
3. 在「服务器」中选择实例，按[首次开服要求](docs/server-configuration.md#首次开服要求)准备配置或主机令牌，保存设置后点击「启动」。

支持直连的游戏可通过局域网或 Radmin VPN、Hamachi 等组网工具联机。应用配置 Windows 防火墙时可能需要管理员授权。玩家无法连接时，请检查防火墙提示和端口。公网直连可能还需要路由器端口映射，详见[联机教程](https://langame.cn/networking/)。

## 开发

[从源码构建](docs/development.md#简体中文) · [贡献指南](CONTRIBUTING.md#简体中文) · [隐私说明](PRIVACY.md#简体中文)

## 许可

源码可见，非商业使用免费。欢迎个人和玩家社群开服、学习源码及私下修改。

未经书面授权，不得商用（包括业务引流）、二次打包、独立发布修改版，或把本项目冒充为自有产品。详见[许可协议](LICENSE)。

## LanGame 产品

- [LanGame OS Orbit](https://langame.cn/products/langame-os-orbit/)：面向 PC 玩家的 AI 游戏终端，同网玩家可在 Orbit 中发现并加入受支持的服务
- [LanGame OS Stellar](https://langame.cn/products/langame-os-stellar/)：面向电竞空间与专业场馆的 AI 管理平台
- [LanGame OS Lunet](https://langame.cn/products/langame-os-lunet/)：手机也能玩电脑游戏，让 Android 成为你的随身游戏掌机。支持串流，并持续开发本地模拟器与 PC 游戏本地运行体验

## 社区

欢迎注明出处的介绍、教程、评测和分享，推荐直接链接[官方仓库](https://github.com/SZSLGJCOM/LanGame-Server-Manager)或[官方下载页](https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases)。

[Issues](https://github.com/SZSLGJCOM/LanGame-Server-Manager/issues) · [报告安全问题](SECURITY.md#简体中文) · [微信公众号](assets/wechat-official-account.jpg)
