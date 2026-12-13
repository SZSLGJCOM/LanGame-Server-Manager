import type { MessageCatalog } from "../../i18n-config";

export const EN_US_STARRUPTURE_MESSAGES: MessageCatalog = {
  "starrupture.settings.validation.sessionName": "Enter a valid Windows folder name for the session.",
  "starrupture.settings.validation.saveName": "Enter a valid Windows .sav file name without a path.",
  "starrupture.settings.sections.room": "Room Settings",
  "starrupture.settings.sections.roomDescription": "Select the session and save to load at startup.",
  "starrupture.settings.sections.runtime": "Runtime",
  "starrupture.settings.sections.runtimeDescription": "Choose when the server saves its world.",
  "starrupture.settings.groups.runtime.title": "World Saves",
  "starrupture.settings.groups.runtime.description": "The dedicated server writes saves into the selected session folder.",
  "settings.schema.starrupture.session_name.title": "Session Name",
  "settings.schema.starrupture.session_name.description": "Folder under StarRupture/Saved/SaveGames. Use up to 20 characters. Changing this name selects a different world.",
  "settings.schema.starrupture.save_game_name.title": "Save File",
  "settings.schema.starrupture.save_game_name.description": "Leave blank to create an empty session or load its most recently modified .sav with a matching .met file. Enter a .sav filename to always load that file.",
  "settings.schema.starrupture.save_game_interval.title": "Autosave Interval (seconds)",
  "settings.schema.starrupture.save_game_interval.description": "Time between native autosaves. Shorter intervals reduce the amount of progress at risk if the server stops unexpectedly."
};
