import type { MessageCatalog } from "../../i18n-config";

export const EN_US_BELLWRIGHT_MESSAGES: MessageCatalog = {
  "bellwright.settings.sections.room": "Room Settings",
  "bellwright.settings.sections.roomDescription": "Choose a world and control who can join.",
  "bellwright.settings.sections.performance": "Performance",
  "bellwright.settings.sections.performanceDescription": "Adjust the server frame rate to suit the host CPU.",
  "bellwright.settings.groups.performance.title": "Server Simulation",
  "bellwright.settings.groups.performance.description": "The limit applies to the server simulation. Players set their own graphics options.",
  "bellwright.settings.validation.serverName": "Enter a server name without double quotes or control characters.",
  "bellwright.settings.validation.saveName": "Enter a valid Windows file name without the path or a trailing dot or space.",
  "settings.schema.bellwright.server_name.title": "Server Name",
  "settings.schema.bellwright.server_name.description": "Players search for this name in the Bellwright server browser.",
  "settings.schema.bellwright.world_save_name.title": "World Save Name",
  "settings.schema.bellwright.world_save_name.description": "Enter the save prefix without _auto.sav. A new name starts a new world and leaves the previous save in place.",
  "settings.schema.bellwright.max_players.title": "Max Players",
  "settings.schema.bellwright.max_players.description": "Maximum number of players who can join at the same time.",
  "settings.schema.bellwright.server_password.title": "Join Password",
  "settings.schema.bellwright.server_password.description": "Leave blank to allow anyone to join. LanGame passes the password to the server through its process environment.",
  "settings.schema.bellwright.server_fps_cap.title": "Server Frame Rate Limit",
  "settings.schema.bellwright.server_fps_cap.description": "Maximum server frames per second. A higher limit can increase CPU usage."
};
