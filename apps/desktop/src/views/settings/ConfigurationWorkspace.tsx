import { ActivityNotice, ActivityNoticeTarget } from "../../components/ActivityNotice";
import { useContext, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ShellIcon } from "../../components/ShellIcon";
import { getLocalizedModuleDisplayName } from "../../store-media";
import { useI18n } from "../../i18n";
import type {
  BindAddressCandidate,
  InstanceDetails,
  ModuleDetails,
  SaveInstanceSettingsOptions,
  UpdateInstanceInput
} from "../../types";
import { ConfigurationSearchNavigation } from "./ConfigurationSearchNavigation";
import { buildConfigurationFieldIds } from "./ConfigurationField";
import { ConfigurationSaveStatus } from "./ConfigurationSaveStatus";
import { ConfigurationLoadError } from "./ConfigurationLoadError";
import { GuidedSettingsForm } from "./GuidedSettingsForm";
import { InstanceConnectionSettingsPanel } from "./InstanceConnectionSettingsPanel";
import { instanceRuntimeOwnsNetworkSettings } from "./instance-port-presentation";
import {
  buildConfigurationWorkspaceModel,
  resolveConfigurationSectionId
} from "./configuration-workspace-model";
import {
  findConfigurationSectionNode,
  focusConfigurationControl,
  groupConfigurationValidationIssues,
  mergeConfigurationPatch,
  resolveConfigurationFieldNavigation
} from "./configuration-workspace-state";
import {
  parseGuidedSettingsSchema,
  parseSettingsObject,
  readGuidedFieldValue,
  serializeSettingsObject,
  validateGuidedSettingsObject,
  writeGuidedFieldValue
} from "./guided-settings";
import {
  listConfigurationSpecializedRenderers,
  resolveSettingsModuleDefinition
} from "./module-registry";
import type {
  GuidedFieldChange,
  GuidedSettingsSchema,
  GuidedSettingsValidationIssue,
  SettingsObject
} from "./settings-schema";
import { useAutoSaveInstanceSettings } from "./useAutoSaveInstanceSettings";
import { useInstancePortRegistration } from "./useInstancePortRegistration";
import { useModuleConfigurationIcons } from "./useModuleConfigurationIcons";
import type { InstanceArchiveDetails } from "../../storage-management-types";
import { buildSavedConfigurationSchema } from "./saved-configuration-schema";
import { useArkMapAvailability } from "./useArkMapAvailability";
import { ArkMapAvailabilityNotice, ArkMapUnavailableWarning } from "./ArkMapAvailabilityNotice";
import { arkMapSelectionErrorMessage, buildArkMapSelectionPatch } from "./ark-cluster-maps";
import { astroneerNetworkDraftMatchesPersisted, readAstroneerAdvertisedAddress } from "../../astroneer-network-settings";

export interface ConfigurationWorkspaceProps {
  details: InstanceDetails;
  requestedFieldKey?: string;
  onFieldNavigationHandled?: () => void;
  moduleDetails: ModuleDetails | null;
  moduleDetailsError: string | null;
  onRetryModuleDetails: () => void;
  bindAddressCandidates: BindAddressCandidate[];
  launchPlanError: string | null;
  archive?: InstanceArchiveDetails;
  onSave?(
    input: UpdateInstanceInput,
    options?: SaveInstanceSettingsOptions
  ): Promise<InstanceDetails | undefined>;
}

interface ModelResult {
  model: ReturnType<typeof buildConfigurationWorkspaceModel> | null;
  error: string | null;
}

function buildModel(schema: GuidedSettingsSchema): ModelResult {
  try {
    return { model: buildConfigurationWorkspaceModel(schema), error: null };
  } catch (error) {
    return { model: null, error: String((error as Error).message || error) };
  }
}

function uniqueIssues(issues: GuidedSettingsValidationIssue[]): GuidedSettingsValidationIssue[] {
  const seen = new Set<string>();
  return issues.filter((issue) => {
    const signature = `${issue.fieldKey}\u0000${issue.message}`;
    if (seen.has(signature)) return false;
    seen.add(signature);
    return true;
  });
}

export function ConfigurationWorkspace(props: ConfigurationWorkspaceProps) {
  const { locale, t } = useI18n();
  const activityTarget = useContext(ActivityNoticeTarget);
  const readOnly = Boolean(props.archive);
  const [navigationOpen, setNavigationOpen] = useState(false);
  const navigationToggle = useRef<HTMLButtonElement>(null);
  const moduleId = props.details.summary.module_id;
  const configurationIcons = useModuleConfigurationIcons(
    props.moduleDetails?.summary.id === moduleId ? props.moduleDetails : null,
    props.details.summary.id
  );
  const moduleDefinition = useMemo(() => resolveSettingsModuleDefinition(moduleId), [moduleId]);
  const localizedModuleDetails = useMemo(() => {
    if (!props.moduleDetails) return null;
    const name = getLocalizedModuleDisplayName(
      props.moduleDetails.summary.id,
      locale,
      props.moduleDetails.summary.name
    );
    return name === props.moduleDetails.summary.name ? props.moduleDetails : {
      ...props.moduleDetails,
      summary: { ...props.moduleDetails.summary, name }
    };
  }, [locale, props.moduleDetails]);
  const arkMapAvailability = useArkMapAvailability(props.details, localizedModuleDetails, locale, t, !readOnly);
  const moduleContext = useMemo(() => ({ locale, t }), [locale, t]);
  const [bindIp, setBindIp] = useState(props.details.summary.bind_ip);
  const [settingsJson, setSettingsJson] = useState(() => {
    const parsed = parseSettingsObject(props.details.settings_json, t);
    if (readOnly || !parsed.value || !moduleDefinition?.initializeSettings) {
      return props.details.settings_json;
    }
    return serializeSettingsObject(moduleDefinition.initializeSettings(parsed.value, moduleContext));
  });
  const [observedSettingsJson, setObservedSettingsJson] = useState(props.details.settings_json);
  if (moduleId === "astroneer" && observedSettingsJson !== props.details.settings_json) {
    setObservedSettingsJson(props.details.settings_json);
    // Startup discovers and persists the advertised address. Follow it only while the editor is clean.
    if (settingsJson === observedSettingsJson) setSettingsJson(props.details.settings_json);
  }
  const [requestedSectionId, setRequestedSectionId] = useState<string | null>(() =>
    !readOnly && moduleId === "astroneer" && !readAstroneerAdvertisedAddress(props.details.settings_json) ? "network" : null);
  const [mapSelectionError, setMapSelectionError] = useState<string | null>(null);
  const [requestedFocusId, setRequestedFocusId] = useState<string | null>(null);
  const [networkValidationBlocked, setNetworkValidationBlocked] = useState(false);
  const { ports, defaultPorts, setPorts } = useInstancePortRegistration(
    props.details,
    localizedModuleDetails
  );

  const parsedModuleSchema = useMemo(() => parseGuidedSettingsSchema(localizedModuleDetails, locale, t,
    { fieldIcons: configurationIcons.icons }), [configurationIcons.icons, locale, localizedModuleDetails, t]);
  const moduleSchema = useMemo(() => arkMapAvailability ? { ...parsedModuleSchema,
    fields: parsedModuleSchema.fields.map((field) => field.key === "map_name"
      ? { ...field, suggestions: [...arkMapAvailability.choices] } : field)
  } : parsedModuleSchema, [arkMapAvailability?.choices, parsedModuleSchema]);
  const settingsParseResult = useMemo(
    () => parseSettingsObject(settingsJson, t),
    [settingsJson, t]
  );
  const schema = useMemo(() => readOnly
    ? buildSavedConfigurationSchema(moduleSchema, settingsParseResult.value ?? {}, t) : moduleSchema,
  [moduleSchema, readOnly, settingsParseResult.value, t]);
  const defaultContext = useMemo(() => ({
    instanceId: props.details.summary.id,
    instanceName: props.details.summary.name
  }), [props.details.summary.id, props.details.summary.name]);
  const modelResult = useMemo(() => buildModel(schema), [schema]);
  const model = modelResult.model;
  const networkLocked = instanceRuntimeOwnsNetworkSettings(props.details) || props.details.summary.active_process_count > 0;
  const validationSchema = useMemo(() => ({
    ...schema,
    fields: schema.fields.filter((field) =>
      !moduleDefinition?.isFieldDisabled?.(field, settingsParseResult.value ?? {}, networkLocked)
    )
  }), [moduleDefinition, networkLocked, schema, settingsParseResult.value]);
  const schemaIssues = useMemo(() => {
    if (readOnly || !settingsParseResult.value) return [];
    const activeFields = new Set(validationSchema.fields.map((field) => field.key));
    return validateGuidedSettingsObject(schema, settingsParseResult.value, defaultContext, t)
      .filter((issue) => activeFields.has(issue.fieldKey) ||
        ["maxLength", "maxUtf16Length", "number", "managedDirective"].includes(issue.reason));
  }, [defaultContext, schema, validationSchema, settingsParseResult.value, t, readOnly]);
  const moduleIssues = useMemo(() => {
    if (readOnly || !settingsParseResult.value) return [];
    const fieldIssues = validationSchema.fields.flatMap((field) => {
      const message = moduleDefinition?.getFieldValidationMessage?.({
        field,
        value: readGuidedFieldValue(field, settingsParseResult.value!, defaultContext),
        settings: settingsParseResult.value!,
        locale,
        t
      });
      return message ? [{ fieldKey: field.key, reason: "module", message }] : [];
    });
    return uniqueIssues([
      ...fieldIssues,
      ...(moduleDefinition?.getSettingsValidationIssues?.(settingsParseResult.value, moduleContext) ?? [])
    ]);
  }, [defaultContext, locale, moduleContext, moduleDefinition, validationSchema.fields, settingsParseResult.value, t, readOnly]);
  const validationIssues = useMemo(
    () => uniqueIssues([...schemaIssues, ...moduleIssues]),
    [moduleIssues, schemaIssues]
  );
  const validationNotices = useMemo(() => groupConfigurationValidationIssues(validationIssues), [validationIssues]);
  const loading = localizedModuleDetails === null && !props.moduleDetailsError;
  const moduleMismatch = Boolean(
    localizedModuleDetails && localizedModuleDetails.summary.id !== moduleId
  );
  const workspaceError = props.moduleDetailsError ?? schema.parseError ?? settingsParseResult.error ?? modelResult.error;
  const editorDisabled = readOnly || loading || moduleMismatch || Boolean(workspaceError);
  const validationBlocked = validationIssues.length > 0 || networkValidationBlocked;
  const saveBlocked = editorDisabled || validationBlocked;
  const { status: saveStatus, retry: retrySave } = useAutoSaveInstanceSettings({
    enabled: !readOnly,
    details: props.details,
    bindIp,
    autoBackupOnStop: props.details.auto_backup_on_stop,
    backupRetentionCount: String(props.details.backup_retention_count),
    settingsJson,
    ports,
    adoptExternalWrites: moduleId === "astroneer" && settingsJson === props.details.settings_json,
    ready: !loading && !moduleMismatch && !props.moduleDetailsError &&
      !schema.parseError && !modelResult.error,
    disabled: saveBlocked,
    onSave: props.onSave ? async (input, options) => {
      const saved = await props.onSave!(input, options);
      if (moduleId === "astroneer" && saved) {
        // Storage may normalize JSON. Never replace edits made while this write was in flight.
        setSettingsJson((current) => current === input.settings_json ? saved.settings_json : current);
      }
      return saved;
    } : undefined
  });

  const selectedSectionId = model
    ? resolveConfigurationSectionId(model, requestedSectionId)
    : null;
  const activeNode = model
    ? findConfigurationSectionNode(model.roots, selectedSectionId)
    : null;
  const activeGuidedFields = selectedSectionId
    ? schema.fields.filter((field) => field.sectionId === selectedSectionId)
    : [];
  const showIconNotice = moduleId === "dontstarve" &&
    ["mastergen", "mastersettings", "cavesgen", "cavessettings"].includes(selectedSectionId ?? "") &&
    Boolean(configurationIcons.error || configurationIcons.missing);
  const idPrefix = props.archive ? `configuration-archive-${props.archive.archive_id}` : `configuration-${moduleId}`;
  const rawJson = readOnly ? <details className="configuration-workspace__raw"
    open={Boolean(workspaceError || moduleMismatch) || undefined}>
    <summary>{t("servers.archives.configuration.rawJson", undefined, "Original configuration JSON")}</summary>
    <textarea className="settings-schema-input settings-schema-textarea configuration-workspace__raw-json"
      readOnly spellCheck={false} value={props.details.settings_json}
      aria-label={t("servers.archives.configuration.rawJson", undefined, "Original configuration JSON")} />
  </details> : null;

  useLayoutEffect(() => {
    setMapSelectionError(null);
  }, [props.details.summary.id, props.details.settings_json, locale]);

  useLayoutEffect(() => {
    if (!props.requestedFieldKey || !model || editorDisabled) return;
    const target = resolveConfigurationFieldNavigation(model, props.requestedFieldKey, idPrefix, readOnly);
    if (!target) return;
    setNavigationOpen(false);
    setRequestedSectionId(target.sectionId);
    setRequestedFocusId(target.inputId);
    props.onFieldNavigationHandled?.();
  }, [props.requestedFieldKey, props.onFieldNavigationHandled, model, idPrefix, readOnly, editorDisabled]);

  useLayoutEffect(() => {
    if (requestedFocusId && focusConfigurationControl(requestedFocusId)) {
      setRequestedFocusId(null);
    }
  }, [requestedFocusId, selectedSectionId]);

  function commitSettings(reducer: (settings: SettingsObject) => SettingsObject) {
    if (readOnly) return;
    setSettingsJson((currentJson) => {
      const parsed = parseSettingsObject(currentJson, t);
      return parsed.value ? serializeSettingsObject(reducer(parsed.value)) : currentJson;
    });
  }

  function applyPatch(current: SettingsObject, patch: SettingsObject): SettingsObject {
    return moduleDefinition?.applySettingsPatch?.(current, patch, moduleContext)
      ?? mergeConfigurationPatch(current, patch);
  }

  function handleFieldChange(field: Parameters<typeof writeGuidedFieldValue>[1], value: unknown) {
    if (field.key === "map_name" && arkMapAvailability && settingsParseResult.value) {
      try {
        const patch = buildArkMapSelectionPatch(settingsParseResult.value, String(value), arkMapAvailability.choices, { map_name: value });
        commitSettings((current) => applyPatch(current, patch));
        setMapSelectionError(null);
      } catch (cause) { setMapSelectionError(arkMapSelectionErrorMessage(cause, t)); }
      return;
    }
    commitSettings((current) => {
      const written = writeGuidedFieldValue(current, field, value);
      return applyPatch(current, { [field.key]: written[field.key] });
    });
  }

  function handleBatchChange(changes: GuidedFieldChange[]) {
    commitSettings((current) => {
      let written = current;
      const patch: SettingsObject = {};
      for (const change of changes) {
        written = writeGuidedFieldValue(written, change.field, change.value);
        patch[change.field.key] = written[change.field.key];
      }
      return applyPatch(current, patch);
    });
  }

  function navigateValidationField(fieldKey: string) {
    if (!model) return;
    const target = resolveConfigurationFieldNavigation(model, fieldKey, idPrefix, readOnly);
    if (!target) return;
    setNavigationOpen(false);
    setRequestedSectionId(target.sectionId);
    setRequestedFocusId(target.inputId);
  }

  const saveFailureMessage = saveStatus.state === "failed"
    ? t("settings.configuration.save.failed", { message: saveStatus.message }, "Save failed: {message}")
    : saveStatus.state === "conflict"
      ? t("settings.configuration.save.conflict", { message: saveStatus.message }, "Save conflict: {message}")
      : null;

  if (loading) {
    return <div className="configuration-workspace__local-state" data-configuration-state="loading" role={readOnly ? undefined : "status"}>
      {readOnly ? <p role="status">{t("settings.configuration.workspace.loading", undefined, "Loading game server configuration...")}</p>
        : t("settings.configuration.workspace.loading", undefined, "Loading game server configuration...")}
      {rawJson}
    </div>;
  }
  if (moduleMismatch) {
    return <div className="configuration-workspace__local-state" data-configuration-state="disabled">
      {t("settings.configuration.workspace.mismatch", undefined, "Configuration is waiting for the selected game module.")}
      {rawJson}
    </div>;
  }
  if (workspaceError) {
    return <ConfigurationLoadError error={workspaceError}
      onRetry={props.moduleDetailsError ? props.onRetryModuleDetails : undefined}
      repair={!readOnly && settingsParseResult.error ? { value: settingsJson, onChange: setSettingsJson } : undefined}>
      {rawJson}
    </ConfigurationLoadError>;
  }
  if (!localizedModuleDetails || !model || !selectedSectionId || !activeNode) {
    return <div className="configuration-workspace__local-state" data-configuration-state="empty">
      {t("settings.configuration.workspace.empty", undefined, "This game has no configurable server parameters.")}
      {rawJson}
    </div>;
  }

  const activeSpecializedRenderers = readOnly ? [] : listConfigurationSpecializedRenderers(
    moduleDefinition,
    selectedSectionId
  );
  const retainedRenderers = readOnly ? [] : Object.entries(moduleDefinition?.specializedRenderers ?? {})
    .flatMap(([id, registration]) => registration.kind === "module-addon" && registration.keepMounted &&
      registration.sectionId !== selectedSectionId
      ? [{ id, ...registration }] : []);
  const specializedRenderers = [...activeSpecializedRenderers, ...retainedRenderers];
  const showInstanceSaveStatus = activeGuidedFields.length > 0 ||
    activeNode.builtInEditor === "instance-network" ||
    !activeSpecializedRenderers.some((renderer) => renderer.saveMode && renderer.saveMode !== "instance-settings");
  const WorkspaceProvider = readOnly ? undefined : moduleDefinition?.workspaceProvider;
  const renderSpecializedRenderers = (placement: "before-fields" | "after-fields") => (
    settingsParseResult.value ? (
      <>
        {specializedRenderers.map((registration) => (
          (registration.placement ?? "after-fields") === placement ? (
            <div key={registration.id}
              id={registration.fieldKey
                ? `${idPrefix}-${registration.fieldKey.replace(/[^a-z0-9]+/gi, "-").toLowerCase()}-input`
                : undefined}
              className={registration.sectionId === selectedSectionId ? "configuration-workspace__addon" : "configuration-workspace__retained-addon"}
              hidden={registration.sectionId !== selectedSectionId}
              inert={registration.sectionId !== selectedSectionId}
              style={registration.sectionId !== selectedSectionId ? { display: "none" } : undefined}
              tabIndex={registration.fieldKey ? -1 : undefined}>
              <ActivityNoticeTarget.Provider value={registration.sectionId === selectedSectionId ? activityTarget
                : { element: null, dismissLabel: "" }}>
                <registration.Renderer sectionId={registration.sectionId} active={registration.sectionId === selectedSectionId}
                  fieldKey={registration.fieldKey} details={props.details}
                  moduleDetails={localizedModuleDetails} settings={settingsParseResult.value!}
                  arkMapAvailability={arkMapAvailability}
                  disabled={editorDisabled}
                  onNavigateField={navigateValidationField}
                  onPatch={(patch) => commitSettings((current) => applyPatch(current, patch))} />
              </ActivityNoticeTarget.Provider>
            </div>
          ) : null
        ))}
      </>
    ) : null
  );

  const workspace = (
    <section className="configuration-workspace">
      <div className="configuration-workspace__body" data-navigation-open={navigationOpen || undefined}
        onKeyDown={(event) => {
          if (event.key === "Escape" && !event.nativeEvent.isComposing && navigationOpen) {
            event.stopPropagation();
            setNavigationOpen(false);
            navigationToggle.current?.focus();
          }
        }}>
        <button type="button" ref={navigationToggle} className="configuration-workspace__navigation-toggle"
          aria-expanded={navigationOpen} aria-controls={`${idPrefix}-navigation`}
          onClick={() => setNavigationOpen((open) => !open)}>
          <ShellIcon name="list" aria-hidden="true" />
          {t("settings.configuration.workspace.sections")}
          <ShellIcon name="chevron-right" aria-hidden="true" />
        </button>
        <aside id={`${idPrefix}-navigation`} className="configuration-workspace__sidebar">
          <ConfigurationSearchNavigation model={model}
            selectedSectionId={selectedSectionId}
            onSelectSection={(sectionId) => {
              setRequestedSectionId(sectionId);
              setNavigationOpen(false);
              if (navigationToggle.current?.getClientRects().length) navigationToggle.current.focus();
            }}
            onSelectField={(fieldKey) => {
              setNavigationOpen(false);
              navigateValidationField(fieldKey);
            }} />
        </aside>
        <main className="configuration-workspace__main" data-configuration-scroll-owner>
          <div className="configuration-workspace__content">
            {showIconNotice ? <ActivityNotice tone="warning" action={configurationIcons.retryAvailable ?
              <button type="button" className="secondary-button" disabled={configurationIcons.loading} onClick={configurationIcons.retry}>
                {t("settings.configuration.icons.retry", undefined, "Reload icons")}
              </button> : undefined}>
              {configurationIcons.missing
                ? t("settings.configuration.icons.missing", undefined,
                  "No local game icons were found. Install or update the Don't Starve Together server, then reload the icons.")
                : t("settings.configuration.icons.unavailable", undefined,
                  "Setting icons are temporarily unavailable. All settings remain usable.")}
            </ActivityNotice> : null}
            {saveFailureMessage ? <ActivityNotice tone="error" action={
              <button type="button" className="secondary-button" onClick={retrySave}>
                {t("settings.configuration.save.retry", undefined, "Retry save")}
              </button>}>
              {saveFailureMessage}
            </ActivityNotice> : null}
            {validationNotices.map((notice) => <ActivityNotice tone="error"
              key={JSON.stringify([props.details.summary.id, notice.message, [...notice.fieldKeys].sort()])}
              action={<>{notice.fieldKeys.map((fieldKey) => {
                const target = resolveConfigurationFieldNavigation(model, fieldKey, idPrefix);
                const item = model.items.find((candidate) => candidate.fieldKey === fieldKey);
                return target && item ? <button type="button" className="secondary-button configuration-validation-target"
                  key={fieldKey} title={item.field.title} data-configuration-validation-field={fieldKey}
                  onClick={() => navigateValidationField(fieldKey)}>{item.field.title}</button> : null;
              })}</>}>
              {notice.message}
            </ActivityNotice>)}
            {renderSpecializedRenderers("before-fields")}
            {arkMapAvailability && selectedSectionId === "room" ? <>
              <ArkMapAvailabilityNotice availability={arkMapAvailability} />
              <ArkMapUnavailableWarning availability={arkMapAvailability}
                inputId={buildConfigurationFieldIds("map_name", idPrefix).inputId}
                map={String(settingsParseResult.value?.map_name ?? schema.fields.find((field) => field.key === "map_name")?.defaultValue ?? "")} />
              {mapSelectionError ? <ActivityNotice tone="error">{mapSelectionError}</ActivityNotice> : null}
            </> : null}
            {activeGuidedFields.length > 0 ? (
              <GuidedSettingsForm schema={schema} settings={settingsParseResult.value ?? {}}
                moduleDetails={localizedModuleDetails} selectedSectionId={selectedSectionId}
                disabled={editorDisabled} networkLocked={networkLocked} readOnly={readOnly} idPrefix={idPrefix}
                defaultContext={defaultContext} validationIssues={validationIssues} validationDisplay="activity"
                onChange={handleFieldChange} onBatchChange={handleBatchChange} />
            ) : null}

            {activeNode.builtInEditor === "instance-network" ? (
              <InstanceConnectionSettingsPanel details={props.details} moduleDetails={localizedModuleDetails}
                bindAddressCandidates={props.bindAddressCandidates} bindIp={bindIp} ports={ports}
                defaultPorts={readOnly ? [] : defaultPorts} disabled={editorDisabled}
                settings={settingsParseResult.value ?? undefined}
                joinAddressInputId={buildConfigurationFieldIds("public_ip", idPrefix, readOnly).inputId}
                onSettingsPatch={(patch) => commitSettings((current) => applyPatch(current, patch))}
                networkSettingsUnsaved={moduleId === "astroneer" && (!settingsParseResult.value
                  || !astroneerNetworkDraftMatchesPersisted(props.details.settings_json, settingsParseResult.value)
                  || saveStatus.state === "failed" || saveStatus.state === "conflict")}
                onBindIpChange={(value) => { if (!readOnly) setBindIp(value); }}
                onPortsChange={(value) => { if (!readOnly) setPorts(value); }}
                onValidationBlockedChange={setNetworkValidationBlocked} />
            ) : null}
            {renderSpecializedRenderers("after-fields")}
            {props.launchPlanError ? <ActivityNotice tone="error">{props.launchPlanError}</ActivityNotice> : null}
            {rawJson}
          </div>
        </main>
      </div>
      {!readOnly && showInstanceSaveStatus ? <ConfigurationSaveStatus status={saveStatus} validationBlocked={validationBlocked} t={t}
        scopeLabel={activeSpecializedRenderers.some((renderer) => renderer.saveMode && renderer.saveMode !== "instance-settings")
          ? t("settings.configuration.save.instanceScope", undefined, "Instance configuration") : undefined} /> : null}
    </section>
  );
  return WorkspaceProvider ? <WorkspaceProvider key={props.details.summary.id} details={props.details}>{workspace}</WorkspaceProvider> : workspace;
}
