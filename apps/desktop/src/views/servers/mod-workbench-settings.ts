import type { RefObject } from "react";
import type { LocaleCode, TranslateFn } from "../../i18n";
import type { InstanceDetails, SaveInstanceSettingsOptions, UpdateInstanceInput } from "../../types";
import { parseSettingsObject } from "../settings/guided-settings";
import { validateAbioticModField } from "../settings/modules/abioticfactor-mods";
import { validateProjectZomboidMapOrder } from "../settings/modules/projectzomboid";
import type { SettingsObject } from "../settings/settings-schema";
import { applyArkModChange, arkModFields, ArkModScopeError, assertArkModChangeBase,
  readArkModMapOverrides, type ArkModChange } from "./ark-map-mods";
import { changedSettingKeys, mergeSettingPatch } from "./mod-settings-patch";
import { ASA_RAW_MOD_WARNING } from "./mod-workbench-asa";
import { instanceBlocksModChanges } from "./mod-workbench-model";

export type SaveModSettings = (input: UpdateInstanceInput, options?: SaveInstanceSettingsOptions) => Promise<InstanceDetails | undefined>;
type CollectionRemoval = SaveInstanceSettingsOptions["collectionRemoval"];

interface ModSettingsEditorOptions {
  instanceId: string;
  moduleId: string;
  readOnly: boolean;
  blocked: RefObject<boolean>;
  invalidArkProjection: boolean;
  readDetails: (instanceId: string) => Promise<InstanceDetails>;
  onSaveSettings?: SaveModSettings;
  locale: LocaleCode;
  t: TranslateFn;
}

/** Each operation keeps its original instance and draft base across downloads and metadata reads. */
export function createModSettingsEditor({
  instanceId, moduleId, readOnly, blocked, invalidArkProjection, readDetails, onSaveSettings, locale, t
}: ModSettingsEditorOptions) {
  function readOnlyError() {
    return new Error(t("servers.archives.workspace.restoreForMods", undefined, "Restore this instance to manage Mods."));
  }

  function requireSave() {
    if (readOnly || !onSaveSettings) throw readOnlyError();
    return onSaveSettings;
  }

  function checkStopped(details?: InstanceDetails) {
    if (blocked.current || (details && instanceBlocksModChanges(details))) {
      throw new Error(t("servers.mods.stopBeforeChanges", undefined, "Stop the instance before changing Mods."));
    }
  }

  function arkError(failure: unknown) {
    if (!(failure instanceof ArkModScopeError)) throw failure;
    switch (failure.code) {
      case "changed": return new Error(locale === "zh-CN" ? "此 MOD 的目标配置已在别处修改，请重新读取已保存配置后再保存。"
        : "This Mod's target configuration changed elsewhere. Reload saved configuration before saving.");
      case "scope": return new Error(locale === "zh-CN" ? "所选地图已变更，请刷新后重新选择。" : "The selected maps changed. Reload and select them again.");
      case "raw-flags": return new Error(t("servers.mods.asaRawFlagsWarning", undefined, ASA_RAW_MOD_WARNING));
      case "shape": return new Error(locale === "zh-CN" ? "MOD 地图配置无效，请检查已保存的配置。" : "Mod map configuration is invalid. Review the saved configuration.");
    }
  }

  async function readWritableInstanceState() {
    if (readOnly) throw readOnlyError();
    checkStopped();
    if (invalidArkProjection) {
      throw new Error(locale === "zh-CN" ? "地图 MOD 配置无效，请刷新后重试。" : "Map Mod settings are invalid. Reload and retry.");
    }
    const details = await readDetails(instanceId);
    if (details.summary.id !== instanceId || details.summary.module_id !== moduleId) {
      throw new Error(t("activity.settingsBaselineMissing", undefined, "The current server settings are not loaded. Reload the server and retry."));
    }
    checkStopped(details);
    const { value, error } = parseSettingsObject(details.settings_json, t);
    if (!value) throw new Error(error || t("servers.mods.configSaveFailed", undefined, "Unable to read instance settings."));
    if (arkModFields(moduleId).length) {
      try { readArkModMapOverrides(value, moduleId); }
      catch (failure) { throw arkError(failure); }
    }
    return { details, settings: value };
  }

  async function commit(save: SaveModSettings, details: InstanceDetails, settings: SettingsObject, removal?: CollectionRemoval) {
    await save({
      id: instanceId,
      bind_ip: details.summary.bind_ip,
      auto_backup_on_stop: details.auto_backup_on_stop,
      backup_retention_count: details.backup_retention_count,
      settings_json: JSON.stringify(settings, null, 2),
      ports: details.ports
    }, {
      expectedSettingsJson: details.settings_json,
      ...(removal ? { collectionRemoval: removal } : {}),
      throwOnError: true,
      silent: true
    });
    return settings;
  }

  async function persistSettings(next: SettingsObject, base: SettingsObject, removal?: CollectionRemoval,
    validateCurrent?: (current: SettingsObject) => void): Promise<SettingsObject> {
    const save = requireSave();
    const dirtyKeys = changedSettingKeys(base, next, [...Object.keys(base), ...Object.keys(next)]);
    if (!dirtyKeys.length && !removal?.retainCollection) return base;
    if (moduleId === "projectzomboid" && dirtyKeys.includes("map_name")) {
      const validation = validateProjectZomboidMapOrder(next.map_name, t);
      if (validation) throw new Error(validation);
    }

    const latest = await readWritableInstanceState();
    validateCurrent?.(latest.settings);
    const concurrent = changedSettingKeys(base, latest.settings, dirtyKeys);
    const conflicts = changedSettingKeys(next, latest.settings, concurrent);
    if (conflicts.includes("steam_workshop_collections")) {
      throw new Error(t("servers.mods.collections.conflict", undefined, "The instance's collections changed elsewhere. Reload and retry."));
    }
    if (moduleId === "projectzomboid" && conflicts.includes("map_name")) {
      throw new Error(t("projectzomboid.mods.maps.conflict", undefined, "Map order changed elsewhere. Reload the saved order before applying your changes."));
    }
    if (conflicts.length) {
      throw new Error(t("servers.mods.configurationConflict", undefined, "Mod configuration changed elsewhere. Reload the saved settings before applying your draft."));
    }
    const merged = mergeSettingPatch(latest.settings, next, dirtyKeys);
    if (moduleId === "abioticfactor") {
      const validation = validateAbioticModField("mod_ids", merged.mod_ids, merged, t)
        ?? validateAbioticModField("mods_directory", merged.mods_directory, merged, t);
      if (validation) throw new Error(validation);
    }
    return commit(save, latest.details, merged, removal);
  }

  async function persistArkModChange(change: ArkModChange, base: SettingsObject) {
    const save = requireSave();
    const latest = await readWritableInstanceState();
    let next: SettingsObject;
    try {
      assertArkModChangeBase(base, latest.settings, moduleId, change);
      next = applyArkModChange(latest.settings, moduleId, change);
    } catch (failure) {
      throw arkError(failure);
    }
    return commit(save, latest.details, next);
  }

  return { readWritableInstanceState, persistSettings, persistArkModChange };
}
