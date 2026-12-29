import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

export const tabletopSimulatorSettingsDefinition = createSurvivalDedicatedSettingsDefinition(
  "tabletopsimulator",
  ["room", "access", "network"]
);
