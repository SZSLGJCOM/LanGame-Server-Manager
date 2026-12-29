import { message, type UiMessage } from "../app-ui";
import { previewDontStarveWorldStart } from "../api";
import { previewTerrariaModWorld, type WorldStartConfirmation } from "../api-terraria-world";
import { useTerrariaWorldConsent } from "./servers/useTerrariaWorldConsent";
import { describeError, type RuntimeRefreshIssue } from "../app-state";
import { Fragment, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { AiSettings } from "../ai-settings";
import { ServerCardFrame } from "./servers/ServerCardFrame";
import { ServerCardWorldSave } from "./servers/ServerCardWorldSave";
import { supportsInstanceSaveBackups } from "./settings/save-policy";
import { SaveImportOperationsProvider } from "./servers/SaveImportOperations";
import { ShellIcon } from "../components/ShellIcon";
import { ActivityNotice } from "../components/ActivityNotice";
import { InlineConfirmAction } from "../components/InlineConfirmAction";
import { InlineConfirmReview } from "../components/InlineConfirmReview";
import { inspectInstanceRemoval, isStorageManagementAvailable } from "../api-storage";
import { formatInstanceRemovalPlan } from "./servers/instance-removal-presentation";
import { useI18n } from "../i18n";
import type {
  BindAddressCandidate,
  DstWorldImportResult,
  ExecuteInstancePlayerActionInput,
  ExecuteInstancePlayerActionResult,
  InstanceBackupResult,
  InstanceDetails,
  InstancePlayerAccessMutationInput,
  InstancePlayerAccessMutationResult,
  InstanceRuntimeOverview,
  InstanceRuntimeCommandResult,
  InstanceSummary,
  InstanceConnectionInfo,
  LaunchPlan,
  ModuleDetails,
  RuntimeWindowSnapshot,
  RuntimeCommandDispatchOptions,
  SaveInstanceSettingsOptions,
  ServerWorkspaceSection,
  UpdateInstanceInput,
  BackgroundJob,
  SteamWorkshopDownloadResult
} from "../types";
import { formatInstanceStatus } from "../view-models";
import {
  instanceHasRunningProcess,
  type RuntimeActionPending
} from "../runtime-action-state";
import {
  resolveServerPrimaryAction,
  ServerInstallationRequestGate,
  type ServerInstallationIntent,
  type ServerModuleInstallation
} from "../server-primary-action";
import { RuntimeSurfaceWorkbench } from "./servers/RuntimeSurfaceWorkbench";
import { useSteamWorkshopAccount } from "./servers/useSteamWorkshopAccount";
import type { SteamInstallationAccountContext } from "../steam-installation-account";
import { moduleRequiresSteamCmd } from "../module-installation-dependency";
import { collectRuntimeLogPaths, type RuntimeLogStartupBoundary } from "../runtime-log-stream";
import { runtimeActionStore, type RuntimeActionOperation } from "../runtime-action-store";
import { normalizeInstanceStatus } from "../instance-status";
import {
  ConfigurationWorkspace, GMToolsWorkbench, ModWorkbench, PlayerCenterWorkbench, ServerMaintenanceWorkspace
} from "./servers/DeferredServerWorkspaces";
import { InstanceUnavailablePanel } from "./servers/InstanceUnavailablePanel";
import type { InstancePanelLoadState } from "../instance-panel-loader";
import { ServerDetailTabs, type ServerDetailTab, type ServerDetailTabSpec } from "./servers/ServerDetailTabs";
import { buildServerDetailTabSpecs } from "./servers/server-detail-tab-specs";
import { useConfigurationFieldHelp } from "./settings/ConfigurationFieldHelp";
import { useInstanceSettingsSaveCoordinator } from "./settings/InstanceSettingsSaveContext";
import { InstanceSettingsDraftInvalidError } from "./settings/instance-settings-save-queue";
import { DstWorldStartError, prepareDstWorldStart } from "./servers/dst-world-start";
import { ServerCardConnection } from "./servers/ServerCardConnection";
import { ArchivedServerCard, DeletionErrorCard } from "./servers/ArchivedServerCard";
import { ServerArchiveDetails } from "./servers/ServerArchiveDetails";
import { ArchivedInstanceWorkspace } from "./servers/ArchivedInstanceWorkspace";
import { useInstanceArchives } from "./servers/useInstanceArchives";
import { useInstanceConnections } from "../hooks/useInstanceConnections";
import type { InstanceRetirementKind } from "../hooks/useInstanceRetirement";
import "./servers/instance-themes.css";
import "./servers/workbench.css";
import "./servers/server-archives.css";

interface ServersViewProps {
  onArchivesChanged: () => Promise<void>;
  aiSettings: AiSettings;
  assistantCanRun: boolean;
  bindAddressCandidates: BindAddressCandidate[];
  instances: InstanceSummary[];
  moduleInstallations: Partial<Record<string, ServerModuleInstallation>>;
  instanceLaunchPlans: Partial<Record<string, LaunchPlan>>;
  instanceLaunchFailures: Partial<Record<string, true>>;
  jobs?: BackgroundJob[];
  section: ServerWorkspaceSection;
  onWorkspaceSectionChange: (section: ServerWorkspaceSection) => void;
  selectedInstanceId: string | null;
  instanceRetirements?: ReadonlyMap<string, InstanceRetirementKind>;
  selectedDetails: InstanceDetails | null;
  panelLoadState?: InstancePanelLoadState | null;
  selectedBackups: InstanceBackupResult[];
  selectedModuleDetails: ModuleDetails | null;
  selectedModuleDetailsError: string | null;
  runtime: InstanceRuntimeOverview | null;
  runtimeWindows: RuntimeWindowSnapshot | null;
  launchPlan: LaunchPlan | null;
  launchPlanError: string | null;
  refreshIssue: RuntimeRefreshIssue | null;
  onActivity: (value: UiMessage) => void;
  onResumeAutoRefresh: () => void;
  onSelectInstance: (instanceId: string) => void;
  onStart: (instanceId: string, expectedWorldStart?: WorldStartConfirmation, operation?: RuntimeActionOperation) => void | Promise<void>;
  onStop: (instanceId: string, operation?: RuntimeActionOperation) => void | Promise<void>;
  onInstallModule: (moduleId: string, validate: boolean, account?: SteamInstallationAccountContext) => Promise<void>;
  onOpenModuleLibrary: (moduleId: string) => void;
  onCreateInstance: () => void;
  onPickDirectory: (currentPath?: string | null) => Promise<string | null>;
  onImportDontStarveWorldData: (instanceId: string, sourcePath: string) => Promise<DstWorldImportResult>;
  onOpenLocalPath: (path: string) => void;
  onSendRuntimeCommand: (
    instanceId: string,
    command: string,
    processKey?: string | null,
    options?: RuntimeCommandDispatchOptions
  ) => Promise<InstanceRuntimeCommandResult | null>;
  onSuppressRuntimeWindows: (instanceId: string) => Promise<void>;
  onCreateBackup: (instanceId: string) => void;
  onDeleteInstance: (instanceId: string) => void | Promise<void>;
  onArchiveInstance: (instanceId: string) => void | Promise<void>;
  onRestoreBackup: (instanceId: string, backupId: string) => void;
  onRenameBackup: (instanceId: string, backup: InstanceBackupResult, displayName: string) => Promise<boolean>;
  onDeleteBackup: (instanceId: string, backup: InstanceBackupResult) => void | Promise<void>;
  onSaveSettings: (input: UpdateInstanceInput, options?: SaveInstanceSettingsOptions) => Promise<InstanceDetails | undefined>;
  onSaveAutostart: (instanceId: string, autostart: boolean) => Promise<void>;
  onApplyPlayerAccessMutation: (
    input: InstancePlayerAccessMutationInput
  ) => Promise<InstancePlayerAccessMutationResult>;
  onExecutePlayerAction?: (input: ExecuteInstancePlayerActionInput) => Promise<ExecuteInstancePlayerActionResult>;
}

function metric(label: string, value: string, meta: string, icon: "server" | "settings" | "monitor" | "shield") {
  return (
    <article className="workspace-metric">
      <div className="workspace-metric-icon">
        <ShellIcon name={icon} className="workspace-metric-icon-svg" />
      </div>
      <div className="workspace-metric-copy">
        <div className="workspace-metric-label">{label}</div>
        <div className="workspace-metric-value">{value}</div>
        <div className="workspace-metric-meta">{meta}</div>
      </div>
    </article>
  );
}

function matchesQuery(instance: InstanceSummary, query: string): boolean {
  if (!query) {
    return true;
  }

  return `${instance.name} ${instance.id} ${instance.module_id}`.toLowerCase().includes(query);
}

interface ServerListCardProps {
  instance: InstanceSummary;
  retirement?: InstanceRetirementKind;
  storageBusy?: boolean;
  connection?: InstanceConnectionInfo;
  connectionFailed: boolean;
  bindAddressCandidates: BindAddressCandidate[];
  onConnectionRead: (connection: InstanceConnectionInfo) => void;
  onActivity: (value: UiMessage) => void;
  active: boolean;
  t: ReturnType<typeof useI18n>["t"];
  onSelectInstance: (instanceId: string) => void;
  onDeleteInstance: (instanceId: string) => void | Promise<void>;
  onArchiveInstance: (instanceId: string) => void | Promise<void>;
  onStart: (instanceId: string) => void;
  onStop: (instanceId: string) => void;
  pendingAction?: RuntimeActionPending | null;
  worldReview: ReturnType<typeof useTerrariaWorldConsent>["review"];
  installation?: ServerModuleInstallation;
  launchPlan?: LaunchPlan;
  launchFailed?: boolean;
  pendingInstallation?: ServerInstallationIntent;
  jobs?: BackgroundJob[];
  onInstall: (moduleId: string, intent: ServerInstallationIntent) => void;
  onOpenModuleLibrary: (moduleId: string) => void;
  onOpenInstanceMaintenance: (instanceId: string) => void;
}

function ServerListCard(props: ServerListCardProps) {
  const removalPending = useRef(false);
  const [removing, setRemoving] = useState(false);
  const primary = useRef<HTMLButtonElement>(null);
  const returnToStart = useRef(false);
  useLayoutEffect(() => {
    if (!props.worldReview && returnToStart.current && primary.current && !primary.current.disabled) {
      returnToStart.current = false;
      primary.current.focus();
    }
  }, [props.worldReview, props.pendingAction]);

  const actionModel = resolveServerPrimaryAction({
    instanceId: props.instance.id,
    moduleId: props.instance.module_id,
    status: props.instance.status,
    hasRunningProcess: instanceHasRunningProcess(props.instance),
    pendingRuntime: props.pendingAction,
    installation: props.installation,
    launchPlan: props.launchPlan,
    launchFailed: props.launchFailed,
    pendingInstallation: props.pendingInstallation,
    jobs: props.jobs
  });
  const deleteBlocked = actionModel.deleteBlocked || removing || props.storageBusy || Boolean(props.retirement);
  const archiveAvailable = isStorageManagementAvailable();
  async function removeInstance(kind: "archive" | "delete") {
    if (deleteBlocked || removalPending.current || (kind === "archive" && !archiveAvailable)) return;
    removalPending.current = true;
    setRemoving(true);
    try {
      await (kind === "archive" ? props.onArchiveInstance : props.onDeleteInstance)(props.instance.id);
    } finally {
      removalPending.current = false;
      setRemoving(false);
    }
  }
  const statusLabel = props.retirement
    ? props.t(props.retirement === "delete" ? "activity.deletingInstance" : "activity.archivingInstance", { id: props.instance.name })
    : formatInstanceStatus(actionModel.displayedStatus, props.t);

  return <ServerCardFrame id={props.instance.id} name={props.instance.name} moduleId={props.instance.module_id}
    active={props.active} status={actionModel.displayedStatus} statusLabel={statusLabel}
    onSelect={() => props.onSelectInstance(props.instance.id)}
    actions={<div className="row-card-actions row-card-actions--server server-list-card-actions">
              {props.worldReview && <InlineConfirmReview wrapperClassName="server-list-card-confirm server-list-card-new-world"
                label={props.t("terraria.start.newWorldTitle")} scrollable
                message={props.t("terraria.start.worldTooNew", {
                  original: props.worldReview.world.world_file, next: props.worldReview.world.suggested_world_file
                })}
                confirmLabel={props.t("terraria.start.createAndStart")}
                onCancel={() => { returnToStart.current = true; props.worldReview?.respond(false); }}
                onDismissOutside={() => props.worldReview?.respond(false)}
                onConfirm={() => { returnToStart.current = true; props.worldReview?.respond(true); }} />}
              <InlineConfirmAction
                wrapperClassName="server-list-card-confirm server-list-card-delete server-list-card-confirm--primary"
                type="button"
                className="secondary-button danger server-list-card-icon-action"
                disabled={deleteBlocked}
                scopeKey={`${props.instance.id}:${props.active}`}
                confirmation={props.t("servers.details.deleteInstanceConfirm")}
                prepareConfirmation={async () => formatInstanceRemovalPlan(await inspectInstanceRemoval(props.instance.id), props.t)}
                confirmLabel={props.t("common.delete")}
                confirmClassName="server-list-card-primary-action danger"
                cancelIcon={<ShellIcon name="x" className="server-list-card-action-icon" />}
                revealOnOpen
                onConfirm={() => removeInstance("delete")}
                aria-label={`${props.t("servers.details.deleteInstance")}: ${props.instance.name}`}
                title={
                  actionModel.deleteBlocked
                    ? props.t("servers.details.deleteInstanceRequiresStop")
                    : props.t("servers.details.deleteInstance")
                }
              >
                <ShellIcon name="trash" className="server-list-card-action-icon" />
              </InlineConfirmAction>
              <InlineConfirmAction wrapperClassName="server-list-card-confirm server-list-card-archive server-list-card-confirm--primary"
                type="button" className="secondary-button server-list-card-icon-action"
                disabled={deleteBlocked || !archiveAvailable} scopeKey={`${props.instance.id}:${props.active}`}
                confirmation={props.t(supportsInstanceSaveBackups(props.instance.module_id)
                  ? "servers.details.archiveInstanceConfirm" : "servers.tabletopsimulator.archiveConfirm")}
                confirmLabel={props.t("servers.details.archiveInstance")}
                confirmClassName="server-list-card-primary-action danger"
                cancelIcon={<ShellIcon name="x" className="server-list-card-action-icon" />}
                revealOnOpen
                onConfirm={() => removeInstance("archive")}
                aria-label={`${props.t("servers.details.archiveInstance")}: ${props.instance.name}`}
                title={props.t(!archiveAvailable ? "servers.details.archiveHostOnly" : actionModel.deleteBlocked
                  ? "servers.details.archiveInstanceRequiresStop" : "servers.details.archiveInstance")}>
                <ShellIcon name="inbox" className="server-list-card-action-icon" />
              </InlineConfirmAction>
            </div>}
    metadata={props.retirement ? null : <ServerCardConnection instance={props.instance} connection={props.connection}
              failed={props.connectionFailed} candidates={props.bindAddressCandidates}
              onRead={props.onConnectionRead} onActivity={props.onActivity}
              afterCopy={<ServerCardWorldSave instance={props.instance}
                supported={props.installation?.hasImmediateWorldSave === true}
                disabled={Boolean(props.pendingAction || props.storageBusy || props.retirement)}
                onActivity={props.onActivity} />} />}
    primary={<button ref={primary}
              type="button"
              className={actionModel.className}
              disabled={actionModel.disabled || Boolean(props.retirement)}
              aria-busy={actionModel.ariaBusy || Boolean(props.retirement)}
              aria-label={`${props.t(actionModel.labelKey)}: ${props.instance.name}`}
              title={props.t(actionModel.labelKey)}
              onClick={() => {
                if (actionModel.disabled || props.retirement) return;
                if (actionModel.action === "stop") props.onStop(props.instance.id);
                else if (actionModel.action === "start") props.onStart(props.instance.id);
                else if (actionModel.action === "install" || actionModel.action === "repair") props.onInstall(props.instance.module_id, actionModel.action);
                else if (actionModel.action === "library") props.onOpenModuleLibrary(props.instance.module_id);
                else if (actionModel.action === "maintenance") props.onOpenInstanceMaintenance(props.instance.id);
              }}
            >
              <ShellIcon name={actionModel.iconName} className="server-list-card-action-icon" />
              <span>{props.t(actionModel.labelKey)}</span>
            </button>} />;
}

function ServerListRunningFilter(props: { checked: boolean; onChange: (checked: boolean) => void }) {
  const { t } = useI18n();
  const label = t("servers.list.onlyRunning");
  const help = useConfigurationFieldHelp(useId(), label, undefined, undefined, "instructions");
  return <label className="server-list-filter" ref={help.anchorRef} {...help.interactionProps}>
    <input
      type="checkbox"
      aria-label={label}
      aria-describedby={help.descriptionId}
      checked={props.checked}
      onChange={(event) => props.onChange(event.target.checked)}
    />
    {help.helpNode}
  </label>;
}

export function ServersView(props: ServersViewProps) {
  const { locale, t } = useI18n();
  const archives = useInstanceArchives(props.onArchivesChanged);
  const [listMode, setListMode] = useState<"normal" | "archived">("normal");
  const [selectedArchiveId, setSelectedArchiveId] = useState<string | null>(null);
  const [selectedDeletionId, setSelectedDeletionId] = useState<string | null>(null);
  const [pendingRemovals, setPendingRemovals] = useState(0);
  const storageBusy = archives.loading || pendingRemovals > 0 || archives.operation !== null || Boolean(props.instanceRetirements?.size);
  const selectedRetirement = props.instanceRetirements?.get(props.selectedInstanceId ?? "");
  const settingsSaveCoordinator = useInstanceSettingsSaveCoordinator();
  const readableInstances = useMemo(() => props.instances.filter((instance) => !props.instanceRetirements?.has(instance.id)),
    [props.instances, props.instanceRetirements]);
  const listConnections = useInstanceConnections(readableInstances, selectedRetirement ? null : props.selectedDetails);
  const runtimeActionsByInstanceId = useSyncExternalStore(runtimeActionStore.subscribe, runtimeActionStore.getSnapshot);
  const detailPanelId = useId();
  const [requestedDetailTab, setActiveDetailTab] = useState<ServerDetailTab>("runtime");
  const [requestedArchiveDetailTab, setArchiveDetailTab] = useState<ServerDetailTab>("runtime");
  const [retainedGmInstanceId, setRetainedGmInstanceId] = useState<string | null>(null);
  const [installationsByModuleId, setInstallationsByModuleId] = useState<Partial<Record<string, ServerInstallationIntent>>>({});
  const installationGateRef = useRef<ServerInstallationRequestGate | null>(null);
  if (!installationGateRef.current) installationGateRef.current = new ServerInstallationRequestGate();
  const installationGate = installationGateRef.current;
  const [searchText, setSearchText] = useState("");
  const [onlyRunning, setOnlyRunning] = useState(false);
  const normalizedSearchText = useMemo(() => searchText.trim().toLowerCase(), [searchText]);
  const pendingDeletions = archives.list?.pending_deletions ?? [];
  const pendingIds = new Set(pendingDeletions.map((entry) => entry.instance_id));
  const visibleDeletions = onlyRunning ? [] : pendingDeletions.filter((entry) =>
    `${entry.instance_name} ${entry.instance_id} ${entry.module_id}`.toLowerCase().includes(normalizedSearchText));
  const visibleArchives = archives.available ? (archives.list?.archives ?? []).filter((entry) =>
    `${entry.instance_name ?? ""} ${entry.instance_id ?? ""} ${entry.archive_id} ${entry.module_id ?? ""}`.toLowerCase().includes(normalizedSearchText)) : [];
  const selectedDeletion = pendingDeletions.find((entry) => entry.operation_id === selectedDeletionId);
  const selectedArchive = archives.list?.archives.find((entry) => entry.archive_id === selectedArchiveId);
  const terrariaWorld = useTerrariaWorldConsent(listMode === "normal" && !selectedDeletion && !selectedRetirement
    && props.instances.some((instance) => instance.id === props.selectedInstanceId && !pendingIds.has(instance.id))
    ? props.selectedInstanceId : null);
  const worldReviewId = terrariaWorld.review?.world.instance_id;
  const visibleInstances = useMemo(
    () =>
      props.instances.filter((instance) =>
        instance.id === worldReviewId || ((!onlyRunning || instanceHasRunningProcess(instance)) && matchesQuery(instance, normalizedSearchText))
      ),
    [onlyRunning, normalizedSearchText, props.instances, worldReviewId]
  );
  const runningCount = props.instances.filter((instance) => instanceHasRunningProcess(instance)).length;
  const autostartCount = props.instances.filter((instance) => instance.autostart).length;
  const selectedPorts = props.selectedDetails?.ports.length ?? 0;
  const selectedInstance = props.instances.find((instance) => instance.id === props.selectedInstanceId);
  const selectedStartupPending = runtimeActionsByInstanceId[props.selectedInstanceId ?? ""] === "starting"
    || normalizeInstanceStatus(selectedInstance?.status ?? props.selectedDetails?.summary.status) === "starting";
  const selectedDetailsError = props.panelLoadState ? props.panelLoadState.errors.details : props.refreshIssue?.message;
  const selectedDetailsLoading = props.panelLoadState?.pending.includes("details") ?? !selectedDetailsError;
  const selectedRemovalBlocked = !selectedInstance || resolveServerPrimaryAction({
    instanceId: selectedInstance.id, moduleId: selectedInstance.module_id, status: selectedInstance.status,
    hasRunningProcess: instanceHasRunningProcess(selectedInstance),
    pendingRuntime: runtimeActionsByInstanceId[selectedInstance.id]
  }).deleteBlocked;
  const launchWindowPolicy = props.launchPlan?.window_policy ?? props.selectedModuleDetails?.process?.window_policy ?? "background";
  const launchHostSurface = props.launchPlan?.host_surface
    ?? props.selectedModuleDetails?.process?.host_surface
    ?? (launchWindowPolicy === "external" ? "external_window" : "managed_terminal");
  const selectedModuleId = props.selectedDetails?.summary.module_id ?? "";
  const detailTabs = buildServerDetailTabSpecs({ moduleId: selectedModuleId,
    moduleDetails: props.selectedModuleDetails, t });
  // Capability fallback must preserve navigation intent across card changes and loading.
  const activeDetailTab = detailTabs.find((tab) => tab.id === requestedDetailTab)?.disabled
    ? "runtime" : requestedDetailTab;
  const selectedDetailsId = props.selectedDetails?.summary.id ?? null;
  const [configurationTarget, setConfigurationTarget] = useState<{ instanceId: string; fieldKey: string } | null>(null);
  useEffect(() => { setConfigurationTarget(null); }, [props.selectedInstanceId]);
  const steamAccount = useSteamWorkshopAccount(props.selectedInstanceId ? { kind: "instance", id: props.selectedInstanceId } : null);
  const [steamCmdSelected, setSteamCmdSelected] = useState(false);
  const [retainedSteamModInstanceId, setRetainedSteamModInstanceId] = useState<string | null>(null);
  const [retainedSteamMaintenanceInstanceId, setRetainedSteamMaintenanceInstanceId] = useState<string | null>(null);
  type QueuedInstallation = { instanceId: string; moduleId: string; intent: ServerInstallationIntent; selected: boolean };
  const [queuedInstallation, setQueuedInstallation] = useState<QueuedInstallation | null>(null);
  const queuedInstallationRef = useRef<QueuedInstallation | null>(null);
  const selectedInstanceIdRef = useRef(props.selectedInstanceId);
  selectedInstanceIdRef.current = props.selectedInstanceId;
  useEffect(() => { setSteamCmdSelected(false); }, [props.selectedInstanceId]);

  useEffect(() => {
    setRetainedGmInstanceId((previous) => activeDetailTab === "gm"
      ? selectedDetailsId : previous === selectedDetailsId ? previous : null);
  }, [activeDetailTab, selectedDetailsId]);

  useEffect(() => {
    if (props.section === "settings") {
      setActiveDetailTab("settings");
    }
  }, [props.section]);

  async function runRuntimeAction(instanceId: string, intent: "start" | "stop") {
    let startup: { moduleId: string; boundary: RuntimeLogStartupBoundary } | undefined;
    if (intent === "start") {
      const selected = props.selectedDetails?.summary.id === instanceId;
      // Capture before settings/preflight awaits: native output may arrive before
      // the runtime tab mounts, and the previous producer may still be draining.
      const boundary: RuntimeLogStartupBoundary = {
        instanceId, startedAtUnixMs: Date.now(),
        previousLogPaths: collectRuntimeLogPaths(selected ? props.selectedDetails : null, selected ? props.runtime : null)
      };
      const moduleId = props.instances.find(instance => instance.id === instanceId)?.module_id;
      if (moduleId) startup = { moduleId, boundary };
    }
    const operation = runtimeActionStore.begin(instanceId, intent, { startup,
      startupPending: normalizeInstanceStatus(props.instances.find(instance => instance.id === instanceId)?.status) === "starting" });
    if (!operation) return;
    props.onActivity(message(intent === "start" ? "activity.startingServer"
      : operation.cancelsStartup ? "activity.cancellingServerStartup" : "activity.stoppingServer", { id: instanceId }));

    try {
      if (intent === "start") {
        props.onSelectInstance(instanceId);
        setActiveDetailTab("runtime");
        props.onWorkspaceSectionChange("overview");
        await operation.ready;
        if (!operation.isCurrent()) return;
        let expectedWorldStart: WorldStartConfirmation | undefined;
        const instance = props.instances.find((item) => item.id === instanceId);
        if (instance?.module_id === "dontstarve") {
          expectedWorldStart = await prepareDstWorldStart(instanceId, {
            flush: (id) => settingsSaveCoordinator.flush(id),
            preview: previewDontStarveWorldStart
          });
        } else {
          await settingsSaveCoordinator.flush(instanceId);
          if (instance?.module_id === "terraria" && operation.isCurrent()) {
            const world = await previewTerrariaModWorld(instanceId);
            if (world) {
              if (world.instance_id !== instanceId) throw new Error(t("terraria.start.previewChanged"));
              if (!await terrariaWorld.ask(world, operation.isCurrent)) {
                if (operation.isCurrent()) props.onActivity(message("terraria.start.worldUnchanged"));
                return;
              }
              expectedWorldStart = { create_terraria_world: world };
            }
          }
        }
        if (!operation.isCurrent()) return;
        await props.onStart(instanceId, expectedWorldStart, operation);
      } else {
        let saveFailure: string | null = null;
        try {
          if (!operation.cancelsStartup) await settingsSaveCoordinator.flushBeforeStop(instanceId);
        } catch (error) {
          // A failed live API must be reported, but must not prevent stopping a broken server.
          saveFailure = describeError(error);
        }
        await props.onStop(instanceId, operation);
        if (saveFailure) props.onActivity(message("settings.configuration.save.failed", { message: saveFailure }, { tone: "error" }));
      }
    } catch (error) {
      if (!operation.isCurrent()) return;
      props.onActivity(startup?.moduleId === "terraria"
        ? message("terraria.start.prepareFailed", { message: describeError(error) }, { tone: "error" })
        : error instanceof DstWorldStartError
        ? message(`dst.start.error.${error.code}`, undefined, { fallback: error.message, tone: "error" })
        : error instanceof InstanceSettingsDraftInvalidError
          ? message("dst.start.error.invalid", undefined, { tone: "error" })
        : message("dst.start.error.prepare", { message: describeError(error) }, { tone: "error" }));
    } finally {
      operation.finish();
    }
  }

  function installationAccount(returnTab: ServerDetailTab): SteamInstallationAccountContext | undefined {
    const target = steamAccount.target;
    const module = props.selectedModuleDetails;
    const appId = module?.summary.steam_app_id;
    if (!target || !steamAccount.available || !module || module.summary.id !== props.selectedDetails?.summary.module_id
      || !moduleRequiresSteamCmd(module.summary, module.install) || typeof appId !== "number" || !Number.isSafeInteger(appId) || appId <= 0) return undefined;
    return { target, expectedAppId: appId, loginAccount: steamAccount.loginAccount, isCurrentOwner: steamAccount.isCurrentOwner,
      requestAccount: async () => {
        if (!steamAccount.isCurrentOwner()) throw new Error("installation_cancelled");
        if (returnTab === "maintenance") setRetainedSteamMaintenanceInstanceId(target.id);
        setSteamCmdSelected(true); setActiveDetailTab("runtime"); props.onWorkspaceSectionChange("overview");
        try {
          const account = await steamAccount.requestAccount("server-install");
          if (!steamAccount.isCurrentOwner()) throw new Error("installation_cancelled");
          setActiveDetailTab(returnTab);
          return account;
        } finally {
          setRetainedSteamMaintenanceInstanceId((current) => current === target.id ? null : current);
        }
      } };
  }

  function queueInstallationAction(instanceId: string, moduleId: string, intent: ServerInstallationIntent) {
    if (queuedInstallationRef.current || installationsByModuleId[moduleId]) return;
    const request = { instanceId, moduleId, intent, selected: false };
    queuedInstallationRef.current = request; setQueuedInstallation(request);
    props.onSelectInstance(instanceId);
  }

  function openInstanceMaintenance(instanceId: string) {
    queuedInstallationRef.current = null; setQueuedInstallation(null);
    setSelectedDeletionId(null);
    setSteamCmdSelected(false);
    props.onSelectInstance(instanceId);
    setActiveDetailTab("maintenance");
    props.onWorkspaceSectionChange("overview");
  }

  useEffect(() => {
    const request = queuedInstallationRef.current;
    if (!request) return;
    if (props.selectedInstanceId !== request.instanceId) {
      if (request.selected) { queuedInstallationRef.current = null; setQueuedInstallation(null); }
      return;
    }
    request.selected = true;
    if (props.panelLoadState?.instanceId === request.instanceId && props.panelLoadState.errors.details) {
      queuedInstallationRef.current = null; setQueuedInstallation(null);
      props.onActivity(message("activity.installFailed", { moduleId: request.moduleId, message: props.panelLoadState.errors.details }));
      return;
    }
    if (selectedDetailsId !== request.instanceId || !steamAccount.isCurrentOwner()) return;
    if (props.selectedModuleDetails?.summary.id !== request.moduleId && !props.selectedModuleDetailsError) return;
    queuedInstallationRef.current = null; setQueuedInstallation(null);
    void runInstallationAction(request.moduleId, request.intent).catch((error) => {
      props.onActivity(message("activity.installFailed", { moduleId: request.moduleId, message: describeError(error) }));
    });
  }, [queuedInstallation, props.selectedInstanceId, selectedDetailsId, props.panelLoadState, props.selectedModuleDetails,
    props.selectedModuleDetailsError, steamAccount.isCurrentOwner]);

  async function runInstallationAction(moduleId: string, intent: ServerInstallationIntent) {
    await installationGate.run(moduleId, intent, async (targetId, validate) => {
      setInstallationsByModuleId((current) => ({ ...current, [targetId]: intent }));
      try {
        await props.onInstallModule(targetId, validate, installationAccount(activeDetailTab));
      } finally {
        setInstallationsByModuleId((current) => {
          const { [targetId]: _completed, ...rest } = current;
          return rest;
        });
      }
    });
  }

  function activateDetailTab(tab: ServerDetailTabSpec) {
    setActiveDetailTab(tab.id);
    props.onWorkspaceSectionChange(tab.id === "settings" ? "settings" : "overview");
  }

  function selectDetailTab(tab: ServerDetailTabSpec) {
    if (tab.disabled) {
      return;
    }
    activateDetailTab(tab);
  }

  async function retireInstance(instanceId: string, action: ServersViewProps["onArchiveInstance"]) {
    setPendingRemovals((count) => count + 1);
    try {
      await action(instanceId);
    } finally {
      try { await archives.refresh(); }
      finally { setPendingRemovals((count) => count - 1); }
    }
  }

  const hasInstances = props.instances.length > 0;
  const hasArchives = Boolean(archives.list?.archives.length);
  // Keep unresolved recovery work visible even when there are no active instances.
  const canShowServerSetup = !hasInstances && !props.selectedInstanceId && !archives.operation && pendingRemovals === 0
    && !archives.error && !archives.notices.some((notice) => notice.tone === "error")
    && pendingDeletions.length === 0 && !archives.list?.issues.length;
  const showFirstServer = canShowServerSetup && !hasArchives
    && (!archives.available || (archives.list !== null && !archives.loading));
  const showEmptyWorkspace = canShowServerSetup && (listMode === "normal" || showFirstServer);
  const showMetrics = !showEmptyWorkspace && (hasInstances || hasArchives || pendingDeletions.length > 0
    || Boolean(props.selectedInstanceId) || pendingRemovals > 0 || archives.operation !== null);
  useEffect(() => {
    if (showEmptyWorkspace) setListMode("normal");
  }, [showEmptyWorkspace]);
  const detailScrollClassName = [
    "server-detail-scroll",
    `server-detail-scroll--${activeDetailTab}`
  ].join(" ");

  return (
    <SaveImportOperationsProvider><div className={`page-grid workspace-page servers-page${!showMetrics ? " servers-page--no-metrics" : ""}${showEmptyWorkspace ? " servers-page--empty" : ""}`}>
      {archives.error && <ActivityNotice tone="error" action={
        <button type="button" className="secondary-button" onClick={() => void archives.refresh()} disabled={archives.loading}>{t("common.refresh")}</button>
      }>{archives.error}</ActivityNotice>}
      {archives.notices.map((notice, index) => <ActivityNotice key={`archive-notice-${index}`} tone={notice.tone}>{notice.text}</ActivityNotice>)}
      {archives.list?.issues.map((issue, index) => <ActivityNotice key={`archive-issue-${index}`} tone="warning">{issue}</ActivityNotice>)}

      {showMetrics ? <section className="workspace-metrics">
        {metric(t("servers.metrics.total"), String(props.instances.length), t("servers.metrics.running", { count: runningCount }), "server")}
        {metric(t("servers.metrics.autostart"), String(autostartCount), t("servers.metrics.autostartMeta"), "settings")}
        {metric(
          t("servers.metrics.currentStatus"),
          props.selectedDetails ? formatInstanceStatus(props.selectedDetails.summary.status, t)
            : props.selectedInstanceId ? t(selectedDetailsError || !selectedDetailsLoading
              ? "servers.unavailable.status" : "servers.loading.details") : t("common.notSelected"),
          props.selectedDetails?.summary.name ?? props.instances.find(instance => instance.id === props.selectedInstanceId)?.name
            ?? t("servers.metrics.currentStatusMeta"),
          "monitor"
        )}
        {metric(
          t("servers.metrics.registeredPorts"),
          String(selectedPorts),
          props.selectedDetails ? t("servers.metrics.registeredPortsReady") : t("servers.metrics.registeredPortsPending"),
          "shield"
        )}
      </section> : null}

      <section className="workspace-section-grid server-layout-grid">
        {!showEmptyWorkspace && <section className="server-list-panel" aria-label={t("servers.list.title")}>
          <div className="panel-head server-list-controls">
            <div className="server-list-search-row">
            <div className="server-list-search-field">
              <ShellIcon name="search" className="server-list-search-icon" />
              <input
                type="search"
                className="text-input server-list-search"
                value={searchText}
                onChange={(event) => setSearchText(event.target.value)}
                placeholder={t("servers.list.searchPlaceholder", undefined, "Search instances")}
                aria-label={t("servers.list.searchPlaceholder", undefined, "Search instances")}
              />
            </div>
            <div className="server-list-mode-toggle" role="group" aria-label={t("servers.list.mode")}>
              {(["normal", "archived"] as const).map((mode) => <button key={mode} type="button" data-server-list-mode={mode}
                aria-pressed={listMode === mode} disabled={mode === "archived" && !archives.available}
                autoFocus={mode === "archived" && listMode === "archived" && !hasInstances}
                title={!archives.available && mode === "archived" ? t("storage.hostOnly") : undefined}
                onClick={() => { setListMode(mode); setSelectedDeletionId(null); if (archives.available) void archives.refresh(); }}>
                {t(`servers.list.${mode}`)}
              </button>)}
            </div>
            </div>
            <div className="server-list-filters">
              <span className="server-list-result-count" role="status">
                {t("servers.list.results", {
                  count: listMode === "archived" ? visibleArchives.length : visibleInstances.filter((instance) => !pendingIds.has(instance.id)).length + visibleDeletions.length,
                  total: listMode === "archived" ? archives.list?.archives.length ?? 0 : props.instances.filter((instance) => !pendingIds.has(instance.id)).length + pendingDeletions.length
                }, "{count} of {total} instances")}
              </span>
              {listMode === "normal" ? <ServerListRunningFilter checked={onlyRunning} onChange={setOnlyRunning} />
                : <button type="button" className="secondary-button server-archives-refresh" disabled={storageBusy}
                  onClick={() => void archives.refresh()} aria-label={t("common.refresh")} title={t("common.refresh")}><ShellIcon name="refresh" /></button>}
            </div>
          </div>

          <div className="table-list">
            {listMode === "archived" ? <>
              {archives.loading && <p className="server-list-notice" role="status">{t("storage.loadingArchives")}</p>}
              {!archives.loading && !archives.error && visibleArchives.length === 0 && <p className="server-list-notice">{t(normalizedSearchText ? "servers.archives.noMatches" : "storage.emptyArchives")}</p>}
              {visibleArchives.map((archive) => <ArchivedServerCard key={archive.archive_id} archive={archive}
                active={archive.archive_id === selectedArchiveId} disabled={storageBusy}
                restoring={archives.operation?.id === archive.archive_id && archives.operation.kind === "restore"}
                onSelect={() => setSelectedArchiveId((current) => current === archive.archive_id ? null : archive.archive_id)}
                onRestore={() => archives.restore(archive)} onPurge={() => archives.purge(archive)}
                onOpenLocalPath={props.onOpenLocalPath} />)}
            </> : <>
            {visibleDeletions.map((entry) => <Fragment key={entry.operation_id}><DeletionErrorCard entry={entry}
              active={entry.operation_id === selectedDeletionId} disabled={storageBusy}
              onSelect={() => setSelectedDeletionId((current) => current === entry.operation_id ? null : entry.operation_id)}
              onRetry={() => archives.retry(entry)} />
              {entry.operation_id === selectedDeletionId && <ServerArchiveDetails deletion={entry} />}
            </Fragment>)}
            {visibleInstances.filter((instance) => !pendingIds.has(instance.id)).map((instance) => (
              <ServerListCard
                key={instance.id}
                instance={instance}
                retirement={props.instanceRetirements?.get(instance.id)}
                connection={listConnections.connections[instance.id]}
                connectionFailed={listConnections.failed}
                bindAddressCandidates={props.bindAddressCandidates}
                onConnectionRead={listConnections.acceptConnection}
                onActivity={props.onActivity}
                active={!selectedDeletion && instance.id === props.selectedInstanceId}
                t={t}
                onSelectInstance={(id) => {
                  if (queuedInstallationRef.current?.instanceId !== id) { queuedInstallationRef.current = null; setQueuedInstallation(null); }
                  setSelectedDeletionId(null); props.onSelectInstance(id);
                }}
                onArchiveInstance={(id) => retireInstance(id, props.onArchiveInstance)}
                onDeleteInstance={(id) => retireInstance(id, props.onDeleteInstance)}
                storageBusy={storageBusy}
                onStart={(instanceId) => void runRuntimeAction(instanceId, "start")}
                onStop={(instanceId) => void runRuntimeAction(instanceId, "stop")}
                pendingAction={runtimeActionsByInstanceId[instance.id] ?? null}
                worldReview={worldReviewId === instance.id ? terrariaWorld.review : null}
                installation={props.moduleInstallations[instance.module_id]}
                launchPlan={props.instanceLaunchPlans[instance.id]}
                launchFailed={props.instanceLaunchFailures[instance.id]}
                pendingInstallation={installationsByModuleId[instance.module_id]
                  ?? (queuedInstallation?.moduleId === instance.module_id ? queuedInstallation.intent : undefined)}
                jobs={props.jobs}
                onInstall={(moduleId, intent) => queueInstallationAction(instance.id, moduleId, intent)}
                onOpenModuleLibrary={props.onOpenModuleLibrary}
                onOpenInstanceMaintenance={openInstanceMaintenance}
              />
            ))}
            {!hasInstances && pendingDeletions.length === 0 && <p className="server-list-notice">{t("servers.list.emptyNormal")}</p>}
            </>}
          </div>
        </section>}

        <section className="server-detail-panel">
          {listMode === "archived" && !showEmptyWorkspace ? selectedArchive ? (
            <ArchivedInstanceWorkspace key={selectedArchive.archive_id} archive={selectedArchive}
              requestedTab={requestedArchiveDetailTab} onTabChange={setArchiveDetailTab} />
          ) : (
            <div className="detail-stack detail-stack--server">
              <div className="server-workspace-empty">
                <div className="server-workspace-empty-symbol"><ShellIcon name="inbox" className="server-workspace-empty-icon" /></div>
                <h3>{t("servers.archives.selectTitle")}</h3>
                <p>{t("servers.archives.selectDetails")}</p>
              </div>
            </div>
          ) : selectedRetirement ? (
            <div className="detail-stack detail-stack--server" data-instance-retirement={props.selectedInstanceId}>
              <div className="server-workspace-empty" role="status" aria-busy="true">
                <div className="server-workspace-empty-symbol"><ShellIcon name="loader" className="server-workspace-empty-icon" /></div>
                <p>{t(selectedRetirement === "delete" ? "activity.deletingInstance" : "activity.archivingInstance", {
                  id: props.instances.find((instance) => instance.id === props.selectedInstanceId)?.name ?? props.selectedInstanceId ?? ""
                })}</p>
              </div>
            </div>
          ) : props.selectedDetails && props.selectedDetails.summary.id === props.selectedInstanceId ? (
            <div className="detail-stack detail-stack--server">
              <div className="server-detail-subheader">
                <ServerDetailTabs tabs={detailTabs} activeTab={activeDetailTab}
                  panelId={detailPanelId}
                  label={t("servers.tabs.detailSectionsAria", undefined, "Instance detail sections")}
                  onSelect={selectDetailTab} />
              </div>

              <div key={props.selectedDetails.summary.id} className={detailScrollClassName}
                id={detailPanelId} role="tabpanel" aria-labelledby={`${detailPanelId}-${activeDetailTab}`}>
              {activeDetailTab === "settings" && props.selectedDetails ? (
                <ConfigurationWorkspace
                  details={props.selectedDetails}
                  requestedFieldKey={configurationTarget?.instanceId === selectedDetailsId ? configurationTarget.fieldKey : undefined}
                  onFieldNavigationHandled={() => setConfigurationTarget(null)}
                  moduleDetails={props.selectedModuleDetails}
                  moduleDetailsError={props.selectedModuleDetailsError}
                  onRetryModuleDetails={props.onResumeAutoRefresh}
                  bindAddressCandidates={props.bindAddressCandidates}
                  launchPlanError={props.launchPlanError}
                  onSave={props.onSaveSettings}
                />
              ) : null}

              <ServerMaintenanceWorkspace active={activeDetailTab === "maintenance"}
                account={installationAccount("maintenance")} accountBusy={steamAccount.busy}
                keepProgramMaintenance={retainedSteamMaintenanceInstanceId === selectedDetailsId}
                details={props.selectedDetails} moduleDetails={props.selectedModuleDetails}
                locale={locale} t={t} selectedBackups={props.selectedBackups}
                panelLoadState={props.panelLoadState} jobs={props.jobs} runtime={props.runtime}
                aiSettings={props.aiSettings} assistantCanRun={props.assistantCanRun}
                onResumeAutoRefresh={props.onResumeAutoRefresh}
                onCreateBackup={props.onCreateBackup} onRestoreBackup={props.onRestoreBackup}
                onRenameBackup={props.onRenameBackup} onDeleteBackup={props.onDeleteBackup}
                onSaveSettings={props.onSaveSettings} onSaveAutostart={props.onSaveAutostart}
                onPickDirectory={props.onPickDirectory} onImportDontStarveWorldData={props.onImportDontStarveWorldData}
                onOpenLocalPath={props.onOpenLocalPath} />

              {(activeDetailTab === "mods" || retainedSteamModInstanceId === selectedDetailsId) && props.selectedDetails ? (
                <div hidden={activeDetailTab !== "mods"} style={{ height: "100%", minHeight: 0 }}>
                <ModWorkbench
                  key={props.selectedDetails.summary.id}
                  details={props.selectedDetails}
                  onOpenSettings={(fieldKey) => {
                    if (!selectedDetailsId) return;
                    setConfigurationTarget({ instanceId: selectedDetailsId, fieldKey });
                    setActiveDetailTab("settings");
                    props.onWorkspaceSectionChange?.("settings");
                  }}
                  moduleDetails={props.selectedModuleDetails}
                  jobs={props.jobs}
                  launchPlan={props.launchPlan}
                  onSaveSettings={props.onSaveSettings}
                  steamAccount={steamAccount}
                  onSteamAccountRequired={async (retry: (accountName: string) => Promise<SteamWorkshopDownloadResult>) => {
                    const instanceId = selectedDetailsId;
                    if (!instanceId || selectedInstanceIdRef.current !== instanceId || !steamAccount.isCurrentOwner()) throw new Error("installation_cancelled");
                    setRetainedSteamModInstanceId(instanceId);
                    setSteamCmdSelected(true);
                    setActiveDetailTab("runtime");
                    props.onWorkspaceSectionChange("overview");
                    try {
                      const accountName = await steamAccount.requestAccount();
                      if (selectedInstanceIdRef.current !== instanceId) throw new Error("installation_cancelled");
                      setActiveDetailTab("mods");
                      return await retry(accountName);
                    } finally {
                      setRetainedSteamModInstanceId((current) => current === instanceId ? null : current);
                    }
                  }}
                />
                </div>
              ) : null}

              {activeDetailTab === "runtime" || selectedStartupPending ? (
                <RuntimeSurfaceWorkbench
                  active={activeDetailTab === "runtime"}
                  steamAccount={steamAccount}
                  steamCmdSelected={steamCmdSelected}
                  onSteamCmdSelected={setSteamCmdSelected}
                  details={props.selectedDetails}
                  moduleDetails={props.selectedModuleDetails}
                  runtime={props.runtime}
                  runtimeWindows={props.runtimeWindows}
                  panelLoadState={props.panelLoadState}
                  onRetryReads={props.onResumeAutoRefresh}
                  startupPending={selectedStartupPending}
                  startupBoundary={runtimeActionStore.startupBoundary(props.selectedDetails.summary.id)}
                  launchHostSurface={launchHostSurface}
                  onSendRuntimeCommand={props.onSendRuntimeCommand}
                  onSuppressRuntimeWindows={props.onSuppressRuntimeWindows}
                />
              ) : null}

              {activeDetailTab === "players" && props.selectedDetails ? (
                <PlayerCenterWorkbench
                  details={props.selectedDetails}
                  moduleDetails={props.selectedModuleDetails}
                  runtime={props.runtime}
                  onSaveSettings={props.onSaveSettings}
                  onApplyPlayerAccessMutation={props.onApplyPlayerAccessMutation}
                  onExecutePlayerAction={props.onExecutePlayerAction}
                  onOpenSettings={() => {
                    setActiveDetailTab("settings");
                    props.onWorkspaceSectionChange("settings");
                  }}
                />
              ) : null}

              {props.selectedDetails && (activeDetailTab === "gm" || retainedGmInstanceId === props.selectedDetails.summary.id) ? (
                <div hidden={activeDetailTab !== "gm"}>
                  <GMToolsWorkbench details={props.selectedDetails} />
                </div>
              ) : null}
              </div>
            </div>
          ) : props.selectedInstanceId ? (
            <InstanceUnavailablePanel key={props.selectedInstanceId} instanceId={props.selectedInstanceId}
              moduleId={selectedInstance?.module_id}
              error={selectedDetailsError} loading={selectedDetailsLoading}
              deleteDisabled={storageBusy || selectedRemovalBlocked}
              onRetry={props.onResumeAutoRefresh} onDelete={(id) => retireInstance(id, props.onDeleteInstance)}
              onOpenLocalPath={props.onOpenLocalPath} />
          ) : (
            <div className="detail-stack detail-stack--server">
            <div className="server-workspace-empty">
              <div className="server-workspace-empty-symbol">
                <ShellIcon name="server" className="server-workspace-empty-icon" />
              </div>
              <h3>{hasInstances
                ? t("servers.details.selectTitle", undefined, "Select an instance")
                : t(showFirstServer ? "servers.list.noInstances" : "servers.details.noActiveTitle")}</h3>
              <p>{hasInstances
                ? t("servers.details.empty")
                : t(showFirstServer ? "servers.list.noInstancesBody"
                  : hasArchives ? "servers.details.archivedBody" : "servers.details.noActiveBody")}</p>
              {showEmptyWorkspace ? <div className="server-workspace-empty-actions">
                <button type="button" className="primary-button" onClick={props.onCreateInstance}>
                  {t("library.detail.createServer")}
                </button>
                <button type="button" className="secondary-button" disabled={!hasArchives || storageBusy || !archives.available}
                  title={!archives.available ? t("storage.hostOnly") : undefined}
                  onClick={() => { setSearchText(""); setListMode("archived"); void archives.refresh(); }}>
                  {t("servers.archives.openRestore")}
                </button>
              </div> : null}
            </div>
            </div>
          )}
        </section>
      </section>
    </div></SaveImportOperationsProvider>
  );
}
