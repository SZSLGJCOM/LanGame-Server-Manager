import type { SettingsModuleDefinition } from "../module-types";
import { isWindowsSaveName } from "../windows-save-name";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

export const spaceEngineersSettingsDefinition: SettingsModuleDefinition = {
  ...createSurvivalDedicatedSettingsDefinition(
    "spaceengineers",
    ["room", "world", "performance"],
    [
      {
        id: "world", sectionId: "world",
        keys: ["game_mode", "inventory_size", "auto_healing", "enable_jetpack", "show_player_names"]
      },
      {
        id: "production", sectionId: "world",
        keys: ["assembler_speed", "assembler_efficiency", "refinery_speed", "welder_speed", "grinder_speed"]
      },
      {
        id: "damage", sectionId: "world",
        keys: ["weapons_enabled", "thruster_damage", "destructible_blocks"]
      }
    ]
  ),
  getFieldValidationMessage({ field, value, t }) {
    if (field.key === "world_name" && typeof value === "string" &&
        (!isWindowsSaveName(value) || /^(?:LastSession|ViewedContent)\.sbl$/i.test(value))) {
      return t("spaceengineers.settings.validation.worldName");
    }
    return undefined;
  }
};
