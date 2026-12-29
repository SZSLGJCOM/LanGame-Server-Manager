import { useEffect, useId, useState, type ReactNode } from "react";
import { InlineConfirmAction } from "../../components/InlineConfirmAction";
import { ActivityNotice } from "../../components/ActivityNotice";
import { AstroneerNetworkRequirements } from "../../components/AstroneerNetworkRequirements";
import { ShellIcon } from "../../components/ShellIcon";
import { useI18n } from "../../i18n";
import type { CreateInstanceInput, InstanceProgramMode, ModuleDetails, ModuleSummary, SteamCmdStatus } from "../../types";
import { moduleRequiresSteamCmd, steamCmdInstallBlockReason } from "../../module-installation-dependency";
import { ConfigurationHelp } from "../settings/ConfigurationFieldHelp";
import { ConfigurationFieldResourceLink } from "../settings/ConfigurationFieldResourceLink";
import { suggestedName, type LibraryInstallTone } from "./library-shared";
import { LibraryProgramInventory, useModuleProgramInventory } from "./LibraryProgramInventory";

interface LibraryServerActionsProps {
  selected: ModuleSummary;
  selectedModuleDetails: ModuleDetails | null;
  steamCmdStatus: SteamCmdStatus | null;
  steamCmdBusy: boolean;
  installLabel: string;
  installBusy: boolean;
  installStatusClass: LibraryInstallTone;
  creating: boolean;
  creationStartedAt?: number;
  instanceName: string;
  onInstall: (moduleId: string, validate: boolean) => void;
  onUninstall: (moduleId: string) => void | Promise<void>;
  onCreateServer: (input: CreateInstanceInput) => Promise<void>;
  onInstanceNameChange: (value: string) => void;
}

export function LibraryServerActions(props: LibraryServerActionsProps) {
  const { t } = useI18n();
  const instanceNameId = useId();
  const programModeId = useId();
  const [choice, setChoice] = useState<{ moduleId: string; mode: InstanceProgramMode } | null>(null);
  const supportsSharedProgram = props.selectedModuleDetails?.runtime.program_sharing === "shared";
  const programMode = supportsSharedProgram
    ? choice?.moduleId === props.selected.id ? choice.mode : "shared"
    : "independent";
  const installState = String(props.selected.install_state ?? "").toLowerCase();
  const libraryInstalled = installState === "installed";
  const moduleId = props.selected.id;
  const terms = !libraryInstalled && (moduleId === "minecraftbedrock" || moduleId === "spaceengineers") ? moduleId : null;
  const [confirmedFor, setConfirmedFor] = useState<string | null>(null);
  useEffect(() => { setConfirmedFor(null); }, [terms]);
  const needsConfirmation = terms !== null && confirmedFor !== terms;
  const confirmationHint = needsConfirmation ? t("library.detail.confirmDownloadTerms") : undefined;
  const programInventory = useModuleProgramInventory(props.selected, programMode, "verified", props.installBusy);
  const creationReady = programInventory.data?.creation.can_create === true && !programInventory.loading;
  // Creating from an incomplete program or an archive can also fetch missing files.
  const canCreate = creationReady && !props.installBusy && !props.creating && !needsConfirmation;
  const installSource = props.selectedModuleDetails?.install?.source;
  const dependencyBlock = moduleRequiresSteamCmd(props.selected, props.selectedModuleDetails?.install)
    ? steamCmdInstallBlockReason(props.steamCmdStatus, props.steamCmdBusy) : null;
  const dependencyHint = dependencyBlock ? t(`library.detail.steamCmdDependency.${dependencyBlock}`) : undefined;
  const hasManagedInstallSource =
    Boolean(props.selected.steam_app_id) ||
    Boolean(props.selectedModuleDetails?.install?.download_url_windows) ||
    installSource === "minecraft_java";
  const installActionLabel = libraryInstalled || props.installBusy
    ? props.installLabel
    : hasManagedInstallSource
      ? t("library.detail.installServerFiles")
      : t("library.detail.installSourceMissing");
  const installActionHint = !libraryInstalled && !hasManagedInstallSource ? t("library.detail.installSourceMissingHint") : undefined;
  const canAcquire = !props.creating && !props.installBusy && hasManagedInstallSource && !dependencyBlock && !needsConfirmation;
  const canInstall = !libraryInstalled && canAcquire;
  const canCheckUpdates = installState !== "notinstalled" && canAcquire;
  const hasLibraryPrograms = programInventory.data?.installations.some((installation) =>
    installation.scope === "library" && (installation.pending_removal
      || String(installation.install_state).toLowerCase() !== "notinstalled"))
    ?? installState !== "notinstalled";
  const canUninstall = !props.creating && !props.installBusy && hasLibraryPrograms && hasManagedInstallSource;
  const checkUpdatesHint = !hasManagedInstallSource ? t("library.detail.updateUnavailableNoSource") : undefined;
  const uninstallHint = !hasManagedInstallSource
    ? t("library.detail.uninstallUnavailableNoSource")
    : !hasLibraryPrograms
      ? t("library.detail.uninstallUnavailableNotInstalled")
      : undefined;
  const createHint = programInventory.loading ? t("library.programs.loading")
    : programInventory.error ? t("library.programs.readFailed", { message: programInventory.error })
      : !creationReady ? programInventory.data?.creation.reason ?? t("library.programs.creationBlocked")
        : confirmationHint ?? t("library.detail.cleanCreationHint");

  return (
    <div className="library-sidebar-server-actions">
      {terms && <DownloadTerms key={terms} moduleId={terms} checked={!needsConfirmation}
        disabled={props.installBusy || props.creating} onChange={(checked) => setConfirmedFor(checked ? terms : null)} />}
      <div className="library-sidebar-maintenance-row">
        <LibraryActionHint hint={!libraryInstalled ? dependencyHint ?? installActionHint ?? confirmationHint : undefined} label={installActionLabel} disabled={!canInstall}>
          <button
            type="button"
            className={`primary-button library-install-state-button ${libraryInstalled ? "is-installed" : ""} ${props.installStatusClass}`.trim()}
            onClick={() => {
              if (canInstall) {
                props.onInstall(props.selected.id, false);
              }
            }}
            disabled={!canInstall}
          >
            {installActionLabel}
          </button>
        </LibraryActionHint>
        <LibraryActionHint hint={dependencyHint ?? checkUpdatesHint ?? confirmationHint ?? t("library.detail.validateInstall")} label={t("library.detail.validateInstall")} disabled={!canCheckUpdates}>
          <button type="button" className="secondary-button library-maintenance-icon" aria-label={t("library.detail.validateInstall")}
            onClick={() => { if (canCheckUpdates) props.onInstall(props.selected.id, true); }} disabled={!canCheckUpdates}>
            <ShellIcon name="refresh" aria-hidden="true" />
          </button>
        </LibraryActionHint>
        <LibraryActionHint hint={uninstallHint ?? t("library.detail.uninstallServerFiles")} label={t("library.detail.uninstallServerFiles")} disabled={!canUninstall}>
          <InlineConfirmAction className="secondary-button library-maintenance-icon" disabled={!canUninstall}
            aria-label={t("library.detail.uninstallServerFiles")}
            scopeKey={props.selected.id}
            confirmation={t("library.detail.uninstallConfirm", { name: props.selected.name })}
            onConfirm={async () => {
              try { await props.onUninstall(props.selected.id); }
              finally { programInventory.refresh(); }
            }}>
            <ShellIcon name="trash" aria-hidden="true" />
          </InlineConfirmAction>
        </LibraryActionHint>
      </div>

      <form
        className="form-stack library-create-server-form library-sidebar-create-form"
        aria-busy={props.creating}
        onSubmit={(event) => {
          event.preventDefault();
          if (!canCreate) return;
          void props.onCreateServer({
            name: props.instanceName.trim() || suggestedName(props.selected.name),
            module_id: props.selected.id,
            program_mode: programMode
          }).finally(programInventory.refresh);
        }}
      >
        <div className="library-create-field">
          <div className="astroneer-network-requirements-row">
            <label className="detail-label" htmlFor={instanceNameId}>{t("library.detail.instanceName")}</label>
            {props.selected.id === "astroneer" ? <AstroneerNetworkRequirements /> : null}
          </div>
          <input id={instanceNameId} className="text-input" value={props.instanceName} disabled={props.creating} onChange={(event) => props.onInstanceNameChange(event.target.value)} />
        </div>

        {supportsSharedProgram && <div className="library-program-choices">
          <ConfigurationHelp description={t("library.detail.programModeHint")}>{(help) => <div
            className="library-create-field" ref={help.anchorRef} {...help.interactionProps}>
            <label className="detail-label" htmlFor={programModeId}>{t("library.detail.programMode")}</label>
            <select id={programModeId} className="text-input" value={programMode} disabled={props.creating || props.installBusy}
              aria-describedby={help.descriptionId}
              onChange={(event) => setChoice({ moduleId: props.selected.id, mode: event.target.value === "shared" ? "shared" : "independent" })}>
              <option value="shared">{t("library.detail.sharedProgram")}</option>
              <option value="independent">{t("library.detail.independentProgram")}</option>
            </select>
          </div>}</ConfigurationHelp>
        </div>}

        <LibraryProgramInventory module={props.selected} data={programInventory.data} loading={programInventory.loading}
          error={programInventory.error} onRetry={programInventory.refresh} />
        <div className="button-row library-create-submit">
          <LibraryActionHint hint={createHint} label={t("library.detail.createServer")} disabled={!canCreate}>
            <button type="submit" className="primary-button" disabled={!canCreate}>
              {t(props.creating ? "library.detail.creatingServer" : "library.detail.createServer")}
            </button>
          </LibraryActionHint>
        </div>
        {props.creating && <CreationProgress startedAt={props.creationStartedAt} />}
      </form>
    </div>
  );
}

function DownloadTerms({ moduleId, checked, disabled, onChange }: {
  moduleId: "minecraftbedrock" | "spaceengineers";
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  const { t } = useI18n();
  const id = useId();
  const bedrock = moduleId === "minecraftbedrock";
  return <div className="library-install-terms">
    <label>
      <input type="checkbox" checked={checked} disabled={disabled} aria-describedby={id}
        onChange={(event) => onChange(event.target.checked)} />
      {t(bedrock ? "library.detail.bedrockConsent" : "library.detail.spaceEngineersLicense")}
    </label>
    <div id={id}>
      {bedrock ? <>
        <ConfigurationFieldResourceLink id={`${id}-eula`} t={t} url="https://www.minecraft.net/en-us/eula">
          {t("library.detail.minecraftEula")}
        </ConfigurationFieldResourceLink>
        <ConfigurationFieldResourceLink id={`${id}-services`} t={t} url="https://www.microsoft.com/servicesagreement">
          {t("library.detail.microsoftServicesAgreement")}
        </ConfigurationFieldResourceLink>
      </> : <ConfigurationFieldResourceLink id={`${id}-dedicated`} t={t} url="https://www.spaceengineersgame.com/dedicated-servers/">
        {t("library.detail.spaceEngineersRequirements")}
      </ConfigurationFieldResourceLink>}
    </div>
  </div>;
}

function LibraryActionHint({ hint, label, disabled, children }: { hint?: string; label: string; disabled: boolean; children: ReactNode }) {
  return <ConfigurationHelp description={hint}>{(help) => <span className="library-action-hint"
    ref={help.anchorRef} {...help.interactionProps} tabIndex={hint && disabled ? 0 : undefined}
    role={hint && disabled ? "group" : undefined} aria-label={hint && disabled ? label : undefined} aria-describedby={help.descriptionId}>
    {children}
  </span>}</ConfigurationHelp>;
}

function CreationProgress({ startedAt }: { startedAt?: number }) {
  const { t } = useI18n();
  const [now, setNow] = useState(Date.now);
  const [dismissed, setDismissed] = useState(false);
  useEffect(() => {
    if (dismissed) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [dismissed]);
  if (dismissed) return null;
  const seconds = Math.max(0, Math.floor((now - (startedAt ?? now)) / 1000));
  return <ActivityNotice onDismiss={() => setDismissed(true)}>{`${t("library.detail.creatingServerHint")} ${t("library.detail.creationElapsed", { seconds })}`}</ActivityNotice>;
}
