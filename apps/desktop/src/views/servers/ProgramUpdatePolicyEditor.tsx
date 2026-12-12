import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { ActivityNotice } from "../../components/ActivityNotice";
import { ConfigurationActionHelp } from "../settings/ConfigurationFieldHelp";
import type { TranslateFn } from "../../i18n";
import type { InstanceDetails, ModuleDetails, SaveInstanceSettingsOptions, UpdateInstanceInput } from "../../types";
import { useInstanceSettingsSaveCoordinator } from "../settings/InstanceSettingsSaveContext";
import { normalizeConfigurationSaveError } from "../settings/configuration-save-error";
import { parseSettingsObject, serializeSettingsObject } from "../settings/guided-settings";
import { MaintenanceChip, MaintenanceHelp } from "./MaintenanceToolbar";
import { mergeStartupUpdatePolicy, readStartupUpdatePolicies, supportsModUpdates, supportsProgramUpdates,
  updatePolicyOptions, type ProgramUpdatePolicy, type StartupUpdatePolicies, type UpdatePolicyScope } from "./program-update-policy";

interface Props {
  details: InstanceDetails;
  moduleDetails: ModuleDetails | null;
  t: TranslateFn;
  readOnly?: boolean;
  onSaveSettings?(input: UpdateInstanceInput, options?: SaveInstanceSettingsOptions): Promise<InstanceDetails | undefined>;
}

const saveOwners = { program: "program:update-policy", mods: "mods:update-policy" };

export function ProgramUpdatePolicyEditor(props: Props) {
  return <PolicyEditors key={props.details.summary.id} {...props} />;
}

function PolicyEditors({ details, moduleDetails, t, readOnly, onSaveSettings }: Props) {
  const coordinator = useInstanceSettingsSaveCoordinator();
  const pending = useRef(false);
  const [saving, setSaving] = useState<UpdatePolicyScope | null>(null);
  // Both editors use the last confirmed write until the parent refresh delivers a new snapshot.
  const [snapshot, setSnapshot] = useState({ observed: details.settings_json, latest: details.settings_json });
  const latestJson = snapshot.observed === details.settings_json ? snapshot.latest : details.settings_json;
  if (snapshot.observed !== details.settings_json) {
    setSnapshot({ observed: details.settings_json, latest: details.settings_json });
  }
  const parsed = parseSettingsObject(latestJson, t);
  let policies: StartupUpdatePolicies | null = null;
  let readError = parsed.error;
  if (parsed.value) {
    try { policies = readStartupUpdatePolicies(parsed.value); }
    catch { readError = t("servers.programPolicy.invalid"); }
  }
  const ready = moduleDetails?.summary.id === details.summary.module_id;
  const idle = ["stopped", "error"].includes(details.summary.status.toLowerCase())
    && details.active_run == null && details.summary.active_process_count === 0;

  async function persist(scope: UpdatePolicyScope, baselineJson: string, policy: ProgramUpdatePolicy): Promise<boolean> {
    if (pending.current || !parsed.value || !onSaveSettings) return false;
    const latestSettings = parsed.value;
    pending.current = true;
    setSaving(scope);
    try {
      await coordinator.runOperation(details.summary.id, async () => {
        const baseline = parseSettingsObject(baselineJson, t);
        if (!baseline.value) throw new Error(baseline.error ?? t("servers.programPolicy.invalid"));
        const next = mergeStartupUpdatePolicy(latestSettings, baseline.value, scope, policy);
        const result = await onSaveSettings({ id: details.summary.id, settings_json: serializeSettingsObject(next),
          bind_ip: details.summary.bind_ip, ports: details.ports,
          auto_backup_on_stop: details.auto_backup_on_stop, backup_retention_count: details.backup_retention_count
        }, { expectedSettingsJson: latestJson, silent: true, throwOnError: true });
        const persisted = result && parseSettingsObject(result.settings_json, t).value;
        if (!result || result.summary.id !== details.summary.id || !persisted) throw new Error(t("servers.programPolicy.saveFailed"));
        const expected = readStartupUpdatePolicies(next);
        const saved = readStartupUpdatePolicies(persisted);
        if (saved.program !== expected.program || saved.mods !== expected.mods) throw new Error(t("servers.programPolicy.saveFailed"));
        setSnapshot((current) => current.latest === latestJson ? { ...current, latest: result.settings_json } : current);
      }, saveOwners[scope]);
      return true;
    } finally {
      pending.current = false;
      setSaving(null);
    }
  }

  const shared = { instanceId: details.summary.id, latestJson, readError, t, readOnly: Boolean(readOnly),
    idle, saving, canSave: Boolean(onSaveSettings), persist };
  return <>
    <PolicyForm {...shared} scope="program" policy={policies?.program} availability={
      !ready ? "loading" : supportsProgramUpdates(moduleDetails) ? "ready" : "manual"} />
    {ready && supportsModUpdates(moduleDetails) && <PolicyForm {...shared} scope="mods" policy={policies?.mods} availability="ready" />}
  </>;
}

interface PolicyFormProps {
  scope: UpdatePolicyScope;
  availability: "loading" | "manual" | "ready";
  policy?: ProgramUpdatePolicy;
  instanceId: string;
  latestJson: string;
  readError: string | null;
  readOnly: boolean;
  idle: boolean;
  saving: UpdatePolicyScope | null;
  canSave: boolean;
  t: TranslateFn;
  persist(scope: UpdatePolicyScope, baselineJson: string, policy: ProgramUpdatePolicy): Promise<boolean>;
}

function PolicyForm({ scope, availability, policy, instanceId, latestJson, readError, readOnly, idle, saving, canSave, t, persist }: PolicyFormProps) {
  const coordinator = useInstanceSettingsSaveCoordinator();
  const mounted = useRef(true);
  const [draft, setDraft] = useState<{ baseline: string; policy: ProgramUpdatePolicy } | null>(null);
  const [status, setStatus] = useState<"idle" | "saved" | "failed">("idle");
  const [error, setError] = useState<string | null>(null);
  const controlId = useId();
  const value = draft?.policy ?? policy ?? "";
  const dirty = Boolean(draft && draft.policy !== policy);
  const disabled = readOnly || availability !== "ready" || !idle || saving !== null || Boolean(readError) || !canSave;
  const isProgram = scope === "program";
  const prefix = isProgram ? "servers.programPolicy" : "servers.modPolicy";
  const owner = saveOwners[scope];
  const summary = availability === "manual" ? t("servers.maintenance.programManual")
    : availability === "ready" && policy ? t(`${prefix}.${policy}`) : undefined;

  useEffect(() => {
    mounted.current = true;
    if (!readOnly && !readError) void coordinator.runOperation(instanceId, async () => undefined, owner);
    return () => { mounted.current = false; };
  }, [coordinator, instanceId, readOnly, owner]);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || !dirty || !draft) return;
    setError(null);
    try {
      if (await persist(scope, draft.baseline, draft.policy) && mounted.current) {
        setDraft(null); setStatus("saved");
      }
    } catch (cause) {
      if (!mounted.current) return;
      const failure = normalizeConfigurationSaveError(cause);
      setError(failure.state === "conflict" || cause instanceof Error && cause.message === "update_policy_conflict"
        ? t("servers.programPolicy.conflict") : failure.message);
      setStatus("failed");
    }
  }

  return <MaintenanceChip icon={isProgram ? "settings" : "package"} label={t(`${prefix}.title`)} value={summary}
    className={isProgram ? "server-program-policy" : "server-mod-policy"}
    help={t(isProgram ? "servers.programPolicy.sharedHint" : "servers.modPolicy.scopeHint")}>
    <form className="server-save-policy-editor" onSubmit={(event) => void save(event)} aria-busy={saving === scope}>
      {readError && <ActivityNotice tone="error">{readError}</ActivityNotice>}
      {availability === "loading" ? <p className="form-note" role="status">{t("servers.programPolicy.loading")}</p>
        : availability === "manual" ? <p className="form-note">{t("servers.programPolicy.unsupported")}</p>
          : <>
            <label className="server-backup-policy-field" htmlFor={controlId}>
              <MaintenanceHelp className="detail-label" help={t(`${prefix}.${value || "automatic"}Hint`)}>
                {t("servers.programPolicy.label")}</MaintenanceHelp>
              <select id={controlId} name={isProgram ? "programUpdatePolicy" : "modUpdatePolicy"} className="settings-schema-input" value={value}
                disabled={disabled} aria-invalid={Boolean(readError)}
                onChange={(event) => {
                  if (disabled) return;
                  const next = updatePolicyOptions[scope].find((choice) => choice === event.target.value);
                  if (!next) return;
                  setDraft({ baseline: draft?.baseline ?? latestJson, policy: next });
                  setStatus("idle"); setError(null);
                }}>
                {value === "" && <option value="" disabled>{t("servers.programPolicy.invalid")}</option>}
                {updatePolicyOptions[scope].map((choice) => <option key={choice} value={choice}>{t(`${prefix}.${choice}`)}</option>)}
              </select>
            </label>
            {!idle && !readOnly && <p className="form-note" role="note">{t("servers.programPolicy.stopFirst")}</p>}
          </>}
      {error && <ActivityNotice tone="error">{error}</ActivityNotice>}
      {!readOnly && availability === "ready" && <div className="server-backup-policy-footer">
        <ActivityNotice tone={saving === scope ? "info" : "success"}>
          {saving === scope ? t("servers.backups.policySaving") : status === "saved" ? t("servers.backups.policySaved") : ""}
        </ActivityNotice>
        {(draft || status === "failed") && <button type="button" className="ghost-button" disabled={saving !== null}
          onClick={() => {
            if (saving !== null) return;
            setDraft(null); setError(null); setStatus("idle");
            if (!readError) void coordinator.runOperation(instanceId, async () => undefined, owner);
          }}>{t("servers.savePolicy.reload")}</button>}
        <ConfigurationActionHelp reason={!idle ? t("servers.programPolicy.stopFirst") : readError ? readError : !dirty ? t("servers.maintenance.noChanges") : null}><button type="submit" className="secondary-button" disabled={disabled || !dirty}>{t("servers.backups.policySave")}</button></ConfigurationActionHelp>
      </div>}
    </form>
  </MaintenanceChip>;
}
