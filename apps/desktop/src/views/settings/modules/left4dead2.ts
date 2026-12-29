import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

export const left4Dead2SettingsDefinition = createSurvivalDedicatedSettingsDefinition(
  "left4dead2",
  ["room", "world", "access", "network"],
  [
    { id: "voice", sectionId: "network", keys: ["voice_chat", "all_talk"] },
    { id: "network", sectionId: "network", keys: ["rcon_password"] }
  ]
);
