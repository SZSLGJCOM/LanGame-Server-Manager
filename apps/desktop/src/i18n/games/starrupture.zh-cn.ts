import type { MessageCatalog } from "../../i18n-config";

export const ZH_CN_STARRUPTURE_MESSAGES: MessageCatalog = {
  "starrupture.settings.validation.sessionName": "请填写符合 Windows 文件夹命名规则的会话名。",
  "starrupture.settings.validation.saveName": "请填写符合 Windows 文件命名规则的 .sav 文件名，省略路径。",
  "starrupture.settings.sections.room": "房间配置",
  "starrupture.settings.sections.roomDescription": "选择启动时要加载的会话和存档。",
  "starrupture.settings.sections.runtime": "运行设置",
  "starrupture.settings.sections.runtimeDescription": "设置服务器保存世界的时间间隔。",
  "starrupture.settings.groups.runtime.title": "世界存档",
  "starrupture.settings.groups.runtime.description": "服务器会将存档写入所选会话目录。",
  "settings.schema.starrupture.session_name.title": "会话名称",
  "settings.schema.starrupture.session_name.description": "对应 StarRupture/Saved/SaveGames 下的文件夹，最长 20 个字符。更改名称会切换到另一个世界。",
  "settings.schema.starrupture.save_game_name.title": "存档文件",
  "settings.schema.starrupture.save_game_name.description": "留空时，新会话会创建世界，已有会话会加载最近修改且配有同名 .met 文件的 .sav 存档。填写 .sav 文件名后，每次启动都加载该存档。",
  "settings.schema.starrupture.save_game_interval.title": "自动存档间隔（秒）",
  "settings.schema.starrupture.save_game_interval.description": "服务器两次自动保存之间的时间。间隔越短，意外停服时可能丢失的进度越少。"
};
