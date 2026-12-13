import type { SettingsModuleDefinition } from "../module-types";
import { isWindowsSaveName } from "../windows-save-name";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

const bellwrightBaseSettingsDefinition = createSurvivalDedicatedSettingsDefinition(
  "bellwright",
  ["room", "performance"],
  [{ id: "performance", sectionId: "performance", keys: ["server_fps_cap"] }]
);

export const bellwrightSettingsDefinition: SettingsModuleDefinition = {
  ...bellwrightBaseSettingsDefinition,
  id: "bellwright",
  getFieldValidationMessage({ field, value, t }) {
    if (typeof value !== "string") return undefined;
    if (field.key === "server_name" && (!value.trim() || /["\x00-\x1f\x7f-\x9f]/.test(value))) {
      return t("bellwright.settings.validation.serverName");
    }
    if (field.key === "world_save_name" && (!value.trim() || !isWindowsSaveName(value))) {
      return t("bellwright.settings.validation.saveName");
    }
    return undefined;
  }
};
