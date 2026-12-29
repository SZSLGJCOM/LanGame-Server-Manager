import type { SettingsModuleDefinition } from "../module-types";
import { isWindowsSaveName } from "../windows-save-name";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

const BEDROCK_FIELD_GROUPS = [
  {
    id: "world", sectionId: "world",
    keys: ["level_seed", "gamemode", "force_gamemode", "difficulty", "allow_cheats"]
  },
  {
    id: "clients", sectionId: "world",
    keys: ["texturepack_required", "disable_custom_skins", "disable_player_interaction"]
  },
  {
    id: "access", sectionId: "access",
    keys: ["online_mode", "allow_list", "default_player_permission_level", "player_idle_timeout", "chat_restriction"]
  },
  {
    id: "performance", sectionId: "performance",
    keys: ["view_distance", "tick_distance", "max_threads", "client_side_chunk_generation_enabled", "server_build_radius_ratio"]
  },
  {
    id: "tickingAreas", sectionId: "performance",
    keys: ["persistent_ticking_area_max_count", "persistent_ticking_area_max_chunks", "transient_ticking_area_max_chunks"]
  },
  {
    id: "warnings", sectionId: "performance",
    keys: ["server_performance_warning_threshold_ms", "server_performance_warning_cooldown_minutes"]
  },
  {
    id: "advanced", sectionId: "advanced",
    keys: ["content_log_file_enabled", "content_log_console_output_enabled", "content_log_level"]
  },
  {
    id: "movement", sectionId: "advanced",
    keys: ["server_authoritative_movement_strict", "server_authoritative_dismount_strict",
      "server_authoritative_entity_interactions_strict", "player_position_acceptance_threshold"]
  },
  {
    id: "combat", sectionId: "advanced",
    keys: ["server_authoritative_entity_attack_request_validation", "server_authoritative_entity_attack_range_validation",
      "server_authoritative_entity_attack_range_tolerance", "player_movement_action_direction_threshold"]
  }
] as const;

export const minecraftBedrockSettingsDefinition: SettingsModuleDefinition = {
  ...createSurvivalDedicatedSettingsDefinition(
    "minecraftbedrock",
    ["room", "world", "access", "network", "performance", "advanced"],
    BEDROCK_FIELD_GROUPS
  ),
  getFieldValidationMessage({ field, value, t }) {
    if (field.key === "level_name" && typeof value === "string" && !isWindowsSaveName(value)) {
      return t("minecraftbedrock.settings.validation.levelName");
    }
    return undefined;
  }
};
