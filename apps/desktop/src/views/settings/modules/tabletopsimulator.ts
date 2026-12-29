import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

export const tabletopSimulatorSettingsDefinition = createSurvivalDedicatedSettingsDefinition(
  "tabletopsimulator",
  ["room", "workshop", "access", "network"]
);
