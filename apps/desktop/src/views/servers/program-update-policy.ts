import type { ModuleDetails } from "../../types";
import type { SettingsObject } from "../settings/settings-schema";
import { moduleHasModWorkbench } from "./mod-workbench-capability";

export const updatePolicyOptions = {
  program: ["automatic", "fast", "pinned"],
  mods: ["automatic", "fast"]
} as const;
export type UpdatePolicyScope = keyof typeof updatePolicyOptions;
export type ProgramUpdatePolicy = typeof updatePolicyOptions.program[number];
export type ModUpdatePolicy = typeof updatePolicyOptions.mods[number];
export interface StartupUpdatePolicies {
  program: ProgramUpdatePolicy;
  mods: ModUpdatePolicy;
}

function readPolicySection<T extends string>(section: unknown, key: string, options: readonly [T, ...T[]]): T {
  if (section === undefined) return options[0];
  if (!section || typeof section !== "object" || Array.isArray(section)
    || Object.keys(section).some((field) => field !== "policy")) throw new Error(`${key}_invalid`);
  if (!("policy" in section)) return options[0];
  const policy = options.find((option) => option === section.policy);
  if (policy === undefined) throw new Error(`${key}_invalid`);
  return policy;
}

export function readProgramUpdatePolicy(settings: SettingsObject): ProgramUpdatePolicy {
  return readPolicySection(settings.program_update, "program_update", updatePolicyOptions.program);
}

export function readStartupUpdatePolicies(settings: SettingsObject): StartupUpdatePolicies {
  const program = readProgramUpdatePolicy(settings);
  // A legacy fast-start setting applied to both program and mods.
  const mods = settings.mod_update === undefined && program === "fast" ? "fast"
    : readPolicySection(settings.mod_update, "mod_update", updatePolicyOptions.mods);
  return { program, mods };
}

export function supportsProgramUpdates(module: ModuleDetails): boolean {
  const install = module.install;
  if (!install) return false;
  return install.download_url_windows != null ? install.download_integrity_windows != null
    : (module.summary.steam_app_id ?? 0) > 0 || install.source === "minecraft_java";
}

export function supportsModUpdates(module: ModuleDetails): boolean {
  if (!moduleHasModWorkbench(module.summary.id, module)) return false;
  return (module.summary.id !== "unturned" && module.workshop?.provider.toLowerCase() === "steam"
    && (module.workshop.consumer_app_id ?? 0) > 0)
    || module.mods?.source?.provider.toLowerCase() === "thunderstore";
}

export function mergeStartupUpdatePolicy(
  latest: SettingsObject, baseline: SettingsObject, scope: UpdatePolicyScope, policy: ProgramUpdatePolicy
): SettingsObject {
  const current = readStartupUpdatePolicies(latest);
  if (readStartupUpdatePolicies(baseline)[scope] !== current[scope] && current[scope] !== policy) {
    throw new Error("update_policy_conflict");
  }
  if (scope === "mods") {
    if (policy === "pinned") throw new Error("mod_update_invalid");
    return { ...latest, mod_update: { policy } };
  }
  const next: SettingsObject = { ...latest, program_update: { policy } };
  if (latest.mod_update === undefined && (policy === "fast") !== (current.mods === "fast")) {
    next.mod_update = { policy: current.mods };
  }
  return next;
}
