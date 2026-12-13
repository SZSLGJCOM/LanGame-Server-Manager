import type { SettingsModuleDefinition } from "../module-types";
import { isWindowsSaveName } from "../windows-save-name";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

export const starRuptureSettingsDefinition: SettingsModuleDefinition = {
  ...createSurvivalDedicatedSettingsDefinition("starrupture", ["room"]),
  getFieldValidationMessage({ field, value, t }) {
    if (typeof value !== "string") return undefined;
    if (field.key === "session_name" && !isWindowsSaveName(value)) {
      return t("starrupture.settings.validation.sessionName");
    }
    if (field.key === "save_game_name" && value && !isWindowsSaveName(value)) {
      return t("starrupture.settings.validation.saveName");
    }
    return undefined;
  }
};
