import type { SettingsModuleDefinition } from "../module-types";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

const sandbox = createSurvivalDedicatedSettingsDefinition(
  "garrysmod",
  ["room", "world", "workshop", "access", "network"],
  [
    { id: "world", sectionId: "world", keys: ["game_mode", "sbox_persist"] },
    {
      id: "workshop", sectionId: "workshop",
      keys: ["workshop_collection_id", "workshop_item_ids", "workshop_auto_update"]
    },
    {
      id: "players", sectionId: "world",
      keys: ["sbox_weapons", "gmod_maxammo", "gmod_suit", "sbox_godmode", "sbox_playershurtplayers", "mp_falldamage"]
    },
    { id: "access", sectionId: "access", keys: ["sbox_noclip", "physgun_limited"] },
    { id: "bones", sectionId: "access", keys: ["sbox_bonemanip_npc", "sbox_bonemanip_player", "sbox_bonemanip_misc"] },
    {
      id: "limits", sectionId: "limits",
      keys: ["sbox_maxprops", "sbox_maxragdolls", "sbox_maxnpcs", "sbox_maxsents"]
    },
    {
      id: "assembly", sectionId: "limits",
      keys: ["sbox_maxvehicles", "sbox_maxwheels", "sbox_maxthrusters", "sbox_maxhoverballs",
        "sbox_maxbuttons", "sbox_maxballoons", "sbox_maxconstraints", "sbox_maxropeconstraints"]
    },
    {
      id: "effects", sectionId: "limits",
      keys: ["sbox_maxeffects", "sbox_maxcameras", "sbox_maxdynamite", "sbox_maxlamps", "sbox_maxlights", "sbox_maxemitters"]
    },
    { id: "voice", sectionId: "network", keys: ["voice_chat", "all_talk"] },
    { id: "network", sectionId: "network", keys: ["allow_download", "allow_upload"] }
  ]
);

export const garrysModSettingsDefinition: SettingsModuleDefinition = {
  ...sandbox,
  getSections: (t) => [
    ...(sandbox.getSections?.(t) ?? []),
    {
      id: "limits",
      title: t("garrysmod.settings.sections.limits", undefined, "Spawn limits"),
      description: t("garrysmod.settings.sections.limitsDescription", undefined, "Limit the objects each player can spawn in Sandbox.")
    }
  ]
};
