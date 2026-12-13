import type { MessageCatalog } from "../../i18n-config";

export const ZH_CN_BELLWRIGHT_MESSAGES: MessageCatalog = {
  "bellwright.settings.sections.room": "房间配置",
  "bellwright.settings.sections.roomDescription": "选择要加载的世界，设置人数和加入密码。",
  "bellwright.settings.sections.performance": "性能",
  "bellwright.settings.sections.performanceDescription": "根据主机的 CPU 性能调整服务器帧率。",
  "bellwright.settings.groups.performance.title": "世界模拟",
  "bellwright.settings.groups.performance.description": "帧率上限仅影响服务器模拟，玩家可自行调整画面设置。",
  "bellwright.settings.validation.serverName": "请输入服务器名称，不能包含双引号或控制字符。",
  "bellwright.settings.validation.saveName": "请输入有效的 Windows 文件名，不要填写路径，也不要以空格或句点结尾。",
  "settings.schema.bellwright.server_name.title": "服务器名称",
  "settings.schema.bellwright.server_name.description": "玩家可在《颂钟长鸣》的服务器列表中搜索此名称。",
  "settings.schema.bellwright.world_save_name.title": "世界存档名",
  "settings.schema.bellwright.world_save_name.description": "填写文件名前缀，省略 _auto.sav。使用新名称会创建新世界，原存档仍保留。",
  "settings.schema.bellwright.max_players.title": "最大玩家数",
  "settings.schema.bellwright.max_players.description": "可同时在线的玩家人数上限。",
  "settings.schema.bellwright.server_password.title": "加入密码",
  "settings.schema.bellwright.server_password.description": "留空时任何人都可以加入。LanGame 通过服务器进程的环境变量传递密码。",
  "settings.schema.bellwright.server_fps_cap.title": "服务器帧率上限",
  "settings.schema.bellwright.server_fps_cap.description": "服务器每秒最多处理的帧数。数值越高，CPU 占用可能越高。"
};
