import type { SettingsModuleDefinition } from "../module-types";
import { isWindowsSaveName } from "../windows-save-name";
import { createSurvivalDedicatedSettingsDefinition } from "./survival-dedicated";

const ICARUS_FIELD_GROUPS = [
  { id: "access", sectionId: "access", keys: ["admin_password", "allow_non_admins_to_launch", "allow_non_admins_to_delete"] },
  { id: "world", sectionId: "world", keys: ["shutdown_if_not_joined_seconds", "shutdown_if_empty_seconds"] }
] as const;

export const icarusSettingsDefinition: SettingsModuleDefinition = {
  ...createSurvivalDedicatedSettingsDefinition("icarus", ["room", "access", "world"], ICARUS_FIELD_GROUPS),
  getFieldValidationMessage({ field, value, t }) {
    if (typeof value !== "string") return undefined;
    if (field.key === "server_name" && (!value.trim() || /["\x00-\x1f\x7f-\x9f]/.test(value))) {
      return t("icarus.settings.validation.serverName");
    }
    if (field.key === "load_prospect" && value && !isWindowsSaveName(value)) {
      return t("icarus.settings.validation.prospectName");
    }
    return undefined;
  }
};
