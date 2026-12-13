import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

const ARMA_REFORGER_FIELD_GROUPS = [
  {
    id: "world",
    sectionId: "world",
    keys: ["disable_third_person", "disable_voice_ui", "disable_proximity_voice_ui", "cross_faction_radio"]
  },
  {
    id: "session",
    sectionId: "world",
    keys: ["load_session_save", "keep_session_save"]
  }
] as const;

export const armaReforgerSettingsDefinition = createSurvivalDedicatedSettingsDefinition(
  "armareforger",
  ["room", "access", "world", "performance", "network", "advanced"],
  ARMA_REFORGER_FIELD_GROUPS
);
