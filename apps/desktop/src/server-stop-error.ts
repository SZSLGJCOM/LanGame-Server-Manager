import { message, type UiMessage } from "./app-ui";

// A shutdown rejection can describe a finalized run. Only the owner that
// observed the full process tree and persisted all exits can attest to that.
export function finalizedStopErrorMessage(instanceId: string, error: string): UiMessage | null {
  let result: unknown;
  try {
    result = JSON.parse(error);
  } catch {
    return null;
  }
  if (!result || typeof result !== "object"
    || !("code" in result)
    || !("instance_id" in result) || result.instance_id !== instanceId
    || !("active_process_count" in result) || result.active_process_count !== 0
    || !("auto_backup_skipped" in result) || typeof result.auto_backup_skipped !== "boolean") return null;

  const unknown = result.code === "shutdown_exit_unknown";
  const issues = unknown && "exits" in result ? result.exits
    : result.code === "native_shutdown_crash" && "crashes" in result ? result.crashes : null;
  if (!Array.isArray(issues) || !issues.length) return null;

  const exits: string[] = [];
  let missingCode = false;
  for (const issue of issues) {
    if (!issue || typeof issue.process_key !== "string" || !issue.process_key.trim()) return null;
    const code = issue.exit_code;
    if (code === null) {
      missingCode = true;
      exits.push(`${issue.process_key} ?`);
      continue;
    }
    if (!Number.isInteger(code) || code === 0 || code < -2147483648 || code > 2147483647) return null;
    const label = code < 0 ? "0x" + (code >>> 0).toString(16).toUpperCase().padStart(8, "0") : String(code);
    exits.push(`${issue.process_key} ${label}`);
  }
  if (missingCode !== unknown) return null;
  if (unknown) {
    return message(result.auto_backup_skipped
      ? "activity.serverExitUnknownBackupSkipped"
      : "activity.serverExitUnknown", { exits: exits.join(", ") }, { tone: "error" });
  }
  if ("module_id" in result && result.module_id === "arksurvivalascended"
    && issues.some(issue => issue.exit_code === 777003)) {
    return message(result.auto_backup_skipped
      ? "activity.asaShutdownCrashBackupSkipped"
      : "activity.asaShutdownCrash", { exits: exits.join(", ") }, { tone: "error" });
  }
  if ("module_id" in result && result.module_id === "conanexiles" && issues.length === 1) {
    const recovery = "recovery_backup_created" in result ? result.recovery_backup_created : null;
    if (result.auto_backup_skipped && typeof recovery === "boolean") {
      return message(recovery ? "activity.conanRecoveryCreated" : "activity.conanRecoveryFailed",
        { exits: exits.join(", ") }, { tone: "error" });
    }
    if (!result.auto_backup_skipped) {
      return message("activity.conanShutdownCrash", { exits: exits.join(", ") }, { tone: "error" });
    }
  }
  return message(result.auto_backup_skipped
    ? "activity.serverStoppedAbnormallyBackupSkipped"
    : "activity.serverStoppedAbnormally", { exits: exits.join(", ") }, { tone: "error" });
}
