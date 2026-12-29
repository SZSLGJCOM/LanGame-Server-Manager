import type { MessageCatalog } from "../../i18n-config";

export const EN_US_TABLETOP_SIMULATOR_MESSAGES: MessageCatalog = {
  "servers.tabletopsimulator.relaySummary": "Steam relay",
  "servers.tabletopsimulator.relayInstructions": "Use the same game version as the server. Find public tables in the in-game server browser. For a private table, ask the host privately for the server Steam ID and current six-digit passcode. If there is no extra password, press the backtick key at the main menu to open System Console and enter connect SERVER_ID \"\" PASSCODE.",
  "servers.tabletopsimulator.sharedSaves": "The server and Windows client share table saves. LanGame cannot back up or restore these tables. Instance archives also exclude them. Stop the server, close the game and back up Documents/My Games/Tabletop Simulator/Saves under the server account separately.",
  "servers.tabletopsimulator.archiveConfirm": "Archive this instance?\nShared table saves are excluded.\nBack them up separately.",
  "tabletopsimulator.settings.sections.room": "Room settings",
  "tabletopsimulator.settings.sections.roomDescription": "Hosting requires a Steam game server login token and a Tabletop Simulator host token. The first launch explains how to add any missing Windows credentials.",
  "tabletopsimulator.settings.sections.access": "Administrators",
  "tabletopsimulator.settings.sections.workshop": "Steam Workshop",
  "tabletopsimulator.settings.sections.workshopDescription": "The dedicated server opens the table before it loads the game.",
  "tabletopsimulator.settings.groups.workshop.title": "Game to load at startup",
  "tabletopsimulator.settings.groups.workshop.description": "Choose a public item you trust. Workshop games can run scripts.",
  "tabletopsimulator.settings.sections.accessDescription": "Choose which Steam accounts have administrator privileges.",
  "tabletopsimulator.settings.sections.network": "Network",
  "tabletopsimulator.settings.sections.networkDescription": "Choose the region shown for a public table. Steam relays handle connections.",
  "tabletopsimulator.settings.groups.room.title": "Table visibility",
  "tabletopsimulator.settings.groups.room.description": "Share the server Steam ID and the current passcode privately.",
  "tabletopsimulator.settings.groups.access.title": "Table administrators",
  "tabletopsimulator.settings.groups.access.description": "Changes to the administrator list take effect after restart.",
  "tabletopsimulator.settings.groups.network.title": "Server browser",
  "tabletopsimulator.settings.groups.network.description": "Set the country code shown for a public table.",
  "settings.schema.tabletopsimulator.private_server.description": "Private tables are hidden from the server browser. Turning this off lists the table publicly. Find Hosting on server and Server Passcode in the instance’s logs/TabletopSimulator.log. Share the server Steam ID and six-digit passcode privately with invited players only. Restarting generates a new code. Never share the full log or tts-api.json."
};
