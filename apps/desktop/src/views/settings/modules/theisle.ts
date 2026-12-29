import type { SettingsModuleDefinition } from "../module-types";
import { TheIsleFirstStart } from "./theisle-first-start";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

export const theIsleSettingsDefinition: SettingsModuleDefinition = {
  ...createSurvivalDedicatedSettingsDefinition("theisle", ["room", "gameplay", "world"], [
    { id: "players", sectionId: "gameplay", keys: ["enable_global_chat", "allow_recording_replay"] },
    {
      id: "survival", sectionId: "gameplay",
      keys: ["enable_diets", "growth_multiplier", "enable_mutations", "corpse_decay_multiplier"]
    },
    { id: "daylight", sectionId: "world", keys: ["day_length_minutes", "night_length_minutes"] },
    { id: "plants", sectionId: "world", keys: ["spawn_plants", "plant_spawn_multiplier"] },
    { id: "wildlife", sectionId: "world", keys: ["spawn_ai", "ai_spawn_interval", "ai_density"] },
    { id: "migration", sectionId: "world", keys: ["enable_migration", "enable_mass_migration", "enable_patrol_zones"] }
  ]),
  specializedRenderers: {
    "theisle-first-start": {
      kind: "module-addon", sectionId: "room", placement: "before-fields", Renderer: TheIsleFirstStart
    }
  },
  isFieldDisabled({ key }, settings) {
    if (key === "plant_spawn_multiplier") return settings.spawn_plants === false;
    if (key === "ai_spawn_interval" || key === "ai_density") return settings.spawn_ai === false;
    return false;
  }
};
