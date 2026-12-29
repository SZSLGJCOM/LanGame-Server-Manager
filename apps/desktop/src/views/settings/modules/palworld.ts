import type { TranslateFn } from "../../../i18n";
import type { SettingsModuleDefinition, SettingsModuleFieldGroup } from "../module-types";
import type { GuidedFieldCopy, GuidedSettingsField, GuidedSettingsSection } from "../settings-schema";

function buildPalworldSections(t: TranslateFn, _locale?: string): GuidedSettingsSection[] {
  return [
    {
      id: "access",
      title: t("palworld.module.sections.access.title", undefined, "Access"),
      description: t("palworld.module.sections.access.description", undefined, "Join credentials, authentication, and cross-platform access.")
    },
    {
      id: "services",
      title: t("palworld.module.sections.services.title", undefined, "Services & Logs"),
      description: t("palworld.module.sections.services.description", undefined, "Server log output.")
    },
    {
      id: "world",
      title: t("palworld.module.sections.world.title", undefined, "World & Features"),
      description: t("palworld.module.sections.world.description", undefined, "Fast travel, logout behavior, build restrictions, global Palbox, stat growth, and randomizer toggles.")
    },
    {
      id: "pvp",
      title: t("palworld.module.sections.pvp.title", undefined, "PvP & Death"),
      description: t("palworld.module.sections.pvp.description", undefined, "PvP switches, death handling, logout penalties, and PvP-specific map visibility.")
    },
    {
      id: "rates",
      title: t("palworld.module.sections.rates.title", undefined, "Rates & Progression"),
      description: t("palworld.module.sections.rates.description", undefined, "Time, XP, capture, drops, combat, hunger, stamina, durability, and hatch pacing.")
    },
    {
      id: "performance",
      title: t("palworld.module.sections.performance.title", undefined, "Performance & Limits"),
      description: t("palworld.module.sections.performance.description", undefined, "Simulation budgets, replication distance, dropped-item limits, and launch-thread tuning.")
    },
    {
      id: "advanced",
      title: t("palworld.module.sections.advanced.title", undefined, "Advanced"),
      description: t("palworld.module.sections.advanced.description", undefined, "Advanced engine switches.")
    }
  ];
}

function readCatalogText(t: TranslateFn, key: string): string | undefined {
  const value = t(key, undefined, "");
  return value.trim() ? value : undefined;
}

function getPalworldFieldCopy(key: string, t: TranslateFn): GuidedFieldCopy | undefined {
  const title = readCatalogText(t, `settings.schema.palworld.${key}.title`);
  const description = readCatalogText(t, `settings.schema.palworld.${key}.description`);

  if (!title) {
    return undefined;
  }

  return { title, description };
}

function getPalworldEnumOptionLabel(fieldKey: string, value: unknown, t: TranslateFn): string | undefined {
  if (typeof value !== "string") {
    return undefined;
  }

  return readCatalogText(t, `settings.schema.palworld.${fieldKey}.option.${value}`);
}

interface PalworldGroupSpec {
  id: string;
  layoutClass: string;
  keys: string[];
}

const PALWORLD_GROUPS: Record<string, PalworldGroupSpec[]> = {
  access: [
    {
      id: "join-gate",
      layoutClass: "access-gate",
      keys: [
        "admin_password", "use_auth", "crossplay_platforms", "ban_list_url", "allow_client_mod",
        "chat_post_limit_per_minute"
      ]
    }
  ],
  network: [
    {
      id: "discovery",
      layoutClass: "network-discovery",
      keys: ["public_ip", "public_port"]
    },
    {
      id: "operator-interfaces",
      layoutClass: "network-interfaces",
      keys: ["rest_api_enabled", "gamedata_api_enabled"]
    },
    {
      id: "voice-chat",
      layoutClass: "network-voice",
      keys: ["enable_voice_chat", "voice_chat_max_volume_distance", "voice_chat_zero_volume_distance"]
    }
  ],
  services: [
    {
      id: "host-observability",
      layoutClass: "services-observability",
      keys: ["log_format"]
    },
    {
      id: "save-cadence",
      layoutClass: "services-saves",
      keys: ["use_backup_save_data", "auto_save_span"]
    }
  ],
  world: [
    {
      id: "base-capacity",
      layoutClass: "world-bases",
      keys: [
        "base_camp_max_num", "base_camp_max_num_in_guild", "base_camp_worker_max_num",
        "guild_player_max_num", "guild_rejoin_cooldown_minutes", "max_building_limit_num",
        "max_building_limit_num_per_player"
      ]
    },
    {
      id: "player-feedback",
      layoutClass: "world-feedback",
      keys: ["join_left_message", "enable_building_player_uid_display"]
    },
    {
      id: "travel-and-events",
      layoutClass: "world-travel",
      keys: [
        "enable_fast_travel", "enable_fast_travel_only_base_camp", "enable_invader_enemy",
        "enemy_camp_spawn_near_base", "enable_predator_boss_pal", "build_area_limit",
        "invisible_other_guild_base_camp_area_fx"
      ]
    },
    {
      id: "continuity-and-reset",
      layoutClass: "world-continuity",
      keys: [
        "exist_player_after_logout", "is_start_location_select_by_map",
        "auto_reset_guild_no_online_players", "auto_reset_guild_time_no_online_players",
        "auto_transfer_master_threshold_days", "hardcore", "character_recreate_in_hardcore",
        "drop_item_alive_max_hours"
      ]
    },
    {
      id: "global-progression",
      layoutClass: "world-progression",
      keys: [
        "allow_global_palbox_export", "allow_global_palbox_import", "allow_enhance_stat_health",
        "allow_enhance_stat_attack", "allow_enhance_stat_stamina", "allow_enhance_stat_weight",
        "allow_enhance_stat_work_speed"
      ]
    },
    {
      id: "randomizer-and-input",
      layoutClass: "world-randomizer",
      keys: [
        "randomizer_type", "randomizer_seed", "is_randomizer_pal_level_random", "enable_aim_assist_pad",
        "enable_aim_assist_keyboard"
      ]
    }
  ],
  pvp: [
    {
      id: "conflict-core",
      layoutClass: "pvp-conflict",
      keys: ["is_pvp", "enable_player_to_player_damage", "enable_friendly_fire"]
    },
    {
      id: "death-and-loss",
      layoutClass: "pvp-death",
      keys: [
        "death_penalty", "pal_lost", "can_pickup_other_guild_death_penalty_drop", "block_respawn_time",
        "respawn_penalty_duration_threshold", "respawn_penalty_time_scale"
      ]
    },
    {
      id: "map-intel-and-bonus",
      layoutClass: "pvp-intel",
      keys: [
        "display_pvp_item_num_on_world_map_base_camp", "display_pvp_item_num_on_world_map_player",
        "additional_drop_item_when_player_killing_in_pvp_mode_enabled",
        "additional_drop_item_when_player_killing_in_pvp_mode",
        "additional_drop_item_num_when_player_killing_in_pvp_mode"
      ]
    }
  ],
  rates: [
    {
      id: "world-pace",
      layoutClass: "rates-pace",
      keys: [
        "day_time_speed_rate", "night_time_speed_rate", "exp_rate", "pal_capture_rate",
        "fishing_difficulty_rate", "pal_spawn_num_rate", "work_speed_rate", "supply_drop_span",
        "pal_egg_default_hatching_time"
      ]
    },
    {
      id: "resource-and-building",
      layoutClass: "rates-resource",
      keys: [
        "collection_drop_rate", "collection_object_hp_rate", "collection_object_respawn_speed_rate",
        "enemy_drop_item_rate", "monster_farm_action_speed_rate", "build_object_hp_rate",
        "build_object_damage_rate", "build_object_deterioration_damage_rate", "item_weight_rate",
        "equipment_durability_damage_rate", "item_corruption_multiplier"
      ]
    },
    {
      id: "player-and-pal-combat",
      layoutClass: "rates-survival",
      keys: [
        "player_damage_rate_attack", "player_damage_rate_defense", "player_stomach_decreace_rate",
        "player_stamina_decreace_rate", "player_auto_hp_regene_rate",
        "player_auto_hp_regene_rate_in_sleep", "pal_damage_rate_attack", "pal_damage_rate_defense",
        "pal_stomach_decreace_rate", "pal_stamina_decreace_rate", "pal_auto_hp_regene_rate",
        "pal_auto_hp_regene_rate_in_sleep"
      ]
    },
    {
      id: "progression-locks",
      layoutClass: "rates-locks",
      keys: ["deny_technology_list"]
    }
  ],
  performance: [
    {
      id: "guild-processing",
      layoutClass: "performance-guilds",
      keys: ["auto_transfer_master_check_interval_seconds", "max_guilds_per_frame"]
    },
    {
      id: "item-and-sync",
      layoutClass: "performance-items",
      keys: [
        "server_replicate_pawn_cull_distance", "item_container_force_mark_dirty_interval",
        "player_data_pal_storage_update_check_tick_interval", "drop_item_max_num",
        "physics_active_drop_item_max_num", "drop_item_max_num_unko",
        "building_name_display_cache_ttl_seconds"
      ]
    },
    {
      id: "launch-threads",
      layoutClass: "performance-threads",
      keys: ["launch_perf_threads", "launch_worker_threads_enabled", "worker_thread_count"]
    }
  ],
  advanced: [
    {
      id: "internal-flags",
      layoutClass: "advanced-internal",
      keys: ["active_unko"]
    }
  ]
};

function buildPalworldFieldGroups(sectionId: string, fields: GuidedSettingsField[], t: TranslateFn): SettingsModuleFieldGroup[] {
  const fieldsByKey = new Map(fields.map((field) => [field.key, field]));
  const groups: SettingsModuleFieldGroup[] = [];

  function addGroup(id: string, layoutClass: string, members: GuidedSettingsField[]) {
    if (!members.length) return;
    groups.push({
      id,
      title: t(`palworld.module.groups.${id}.title`),
      description: t(`palworld.module.groups.${id}.description`),
      layoutClass,
      fields: members
    });
  }

  for (const spec of PALWORLD_GROUPS[sectionId] ?? []) {
    const members: GuidedSettingsField[] = [];
    for (const key of spec.keys) {
      const field = fieldsByKey.get(key);
      if (field) {
        members.push(field);
        fieldsByKey.delete(key);
      }
    }
    addGroup(spec.id, spec.layoutClass, members);
  }

  addGroup("additional", `${sectionId}-additional`, [...fieldsByKey.values()]);
  return groups.length ? groups : [{ id: "default", fields }];
}

export const palworldSettingsDefinition: SettingsModuleDefinition = {
  id: "palworld",
  getSections: buildPalworldSections,
  buildFieldGroups: (sectionId, fields, _locale, t) => buildPalworldFieldGroups(sectionId, fields, t),
  getFieldCopy: (key, t) => getPalworldFieldCopy(key, t),
  getEnumOptionLabel: (fieldKey, value, _locale, t) => getPalworldEnumOptionLabel(fieldKey, value, t)
};
