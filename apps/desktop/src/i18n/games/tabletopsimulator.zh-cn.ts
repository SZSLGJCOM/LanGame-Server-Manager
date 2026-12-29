import type { MessageCatalog } from "../../i18n-config";

export const ZH_CN_TABLETOP_SIMULATOR_MESSAGES: MessageCatalog = {
  "servers.tabletopsimulator.relaySummary": "Steam 中继",
  "servers.tabletopsimulator.relayInstructions": "请使用与服务器相同的游戏版本。公开桌可在游戏内的服务器列表中查找。加入私密桌时，请向服主私下索取服务器 Steam ID 和本次开服的六位加入码。若没有额外密码，在主菜单按反引号键打开 System Console，输入 connect SERVER_ID \"\" PASSCODE。",
  "servers.tabletopsimulator.sharedSaves": "专服与 Windows 客户端共用桌面存档。LanGame 无法备份或恢复这些存档，实例归档也不包含它们。请先停服并关闭游戏，再单独备份专服账户的 Documents/My Games/Tabletop Simulator/Saves 文件夹。",
  "servers.tabletopsimulator.archiveConfirm": "归档此实例？\n归档不包含共享的桌面存档，\n请另行备份。",
  "tabletopsimulator.settings.sections.room": "房间配置",
  "tabletopsimulator.settings.sections.roomDescription": "开服需要 Steam 游戏服务器登录令牌和 Tabletop Simulator 主机令牌。首次启动会提示如何添加缺少的 Windows 凭据。",
  "tabletopsimulator.settings.sections.access": "管理员",
  "tabletopsimulator.settings.sections.accessDescription": "选择加入后拥有管理权限的 Steam 账号。",
  "tabletopsimulator.settings.sections.network": "网络",
  "tabletopsimulator.settings.sections.networkDescription": "设置公开桌的显示地区。玩家通过 Steam 中继连接。",
  "tabletopsimulator.settings.groups.room.title": "桌子可见性",
  "tabletopsimulator.settings.groups.room.description": "请私下分享服务器的 Steam ID 和本次开服的加入码。",
  "tabletopsimulator.settings.groups.access.title": "桌子管理员",
  "tabletopsimulator.settings.groups.access.description": "管理员名单修改后，重启服务器生效。",
  "tabletopsimulator.settings.groups.network.title": "服务器列表",
  "tabletopsimulator.settings.groups.network.description": "选择服务器列表中公开桌的国家或地区代码。",
  "settings.schema.tabletopsimulator.private_server.title": "私密桌",
  "settings.schema.tabletopsimulator.private_server.description": "开启后，桌子不会出现在服务器列表中。关闭后会公开列出桌子。在实例的 logs/TabletopSimulator.log 中查看 Hosting on server 和 Server Passcode。只向受邀者私下分享服务器 Steam ID 和六位加入码。每次重启都会生成新码。请勿分享完整日志或 tts-api.json。",
  "settings.schema.tabletopsimulator.admin_steam_ids.title": "管理员 Steam ID",
  "settings.schema.tabletopsimulator.admin_steam_ids.description": "最多填写 24 个个人账号的 SteamID64，每行一个，或用英文逗号分隔，不要加空格。重启时 LanGame 会将名单写入 -ttsServerAdmins 启动参数。请让玩家加入后在游戏内核对权限。",
  "settings.schema.tabletopsimulator.server_country.title": "服务器列表地区",
  "settings.schema.tabletopsimulator.server_country.description": "为公开桌填写两位英文字母的国家或地区代码，例如 US 或 DE。留空使用服务器默认值。"
};
