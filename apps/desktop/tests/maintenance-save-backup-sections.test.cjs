const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const test = require("node:test");
const React = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const { transpileTypeScript } = require("../scripts/typescript_source_tools.cjs");

for (const extension of [".ts", ".tsx"]) {
  require.extensions[extension] = (loaded, filename) => {
    loaded._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
  };
}
require.extensions[".css"] = () => {};
const t = (key) => key;

function load(relative, mocks = {}) {
  const filename = path.join(__dirname, "../src", relative);
  const originalRequire = Module.createRequire(filename);
  const loaded = new Module(filename, module);
  loaded.filename = filename;
  loaded.require = (specifier) => Object.hasOwn(mocks, specifier) ? mocks[specifier] : originalRequire(specifier);
  loaded._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
  return loaded.exports;
}

function findElement(value, predicate) {
  if (Array.isArray(value)) return value.flatMap((child) => findElement(child, predicate));
  if (!value || typeof value !== "object" || !value.props) return [];
  return [...(predicate(value) ? [value] : []), ...findElement([value.props.children, value.props.policies], predicate)];
}

const children = ["AiBroadcastWorkbench", "ArkClusterPanel", "ArkClusterSnapshotSection", "BackupTable", "DailyMaintenanceEditor",
  "ImmediateWorldSave", "InstanceAutostartEditor", "InstanceIsolationPanel", "InstancePanelReadStatus", "InstanceProgramMaintenance",
  "MaintenanceWorkspace", "MoriaNativeSettingsEditor", "ProgramUpdatePolicyEditor", "RuntimePerformanceEditor", "RuntimeRecoveryEditor",
  "SaveImportPanel", "SaveSlotTable", "SavePolicyEditor", "ScumWipeSettingsEditor"];

function loadMaintenanceWorkspace() {
  const mocks = { "../../api": {}, "../../ark-clusters": { isArkModule: (id) => id === "arksurvivalascended" } };
  for (const name of children) {
    const component = () => null;
    Object.defineProperty(component, "name", { value: name });
    mocks[`./${name}`] = { [name]: component };
  }
  return load("views/servers/ServerMaintenanceWorkspace.tsx", mocks).ServerMaintenanceWorkspace;
}

const ServerMaintenanceWorkspace = loadMaintenanceWorkspace();
function maintenance(moduleId, overrides = {}) {
  const root = ServerMaintenanceWorkspace({ active: true, locale: "zh-CN", t,
    details: { summary: { id: "fixture", module_id: moduleId, status: "stopped", active_process_count: 0 },
      config_file_path: "D:/fixture/config/instance.json", backup_uses_declared_saves_path: true },
    moduleDetails: null, selectedBackups: [], onOpenLocalPath: () => {}, onResumeAutoRefresh: () => {}, ...overrides });
  const sections = root.props.sections;
  const section = (id) => sections.find((entry) => entry.id === id);
  const named = (id, name) => findElement([section(id).persistentContent, section(id).content], (element) => element.type?.name === name);
  return { sections, section, named, broadcast: root.props.broadcast };
}

test("saves and backups are two consolidated maintenance entries", () => {
  const onSaveSettings = async () => {};
  const view = maintenance("minecraft", { onSaveSettings });
  assert.deepEqual(view.sections.map((entry) => entry.id), ["saves", "backups", "runtime"]);
  assert.equal(view.section("saves").title, "servers.maintenance.savesTitle");
  assert.equal(view.section("backups").title, "servers.maintenance.backupsTitle");

  assert.equal(view.named("saves", "ImmediateWorldSave").length, 1);
  assert.deepEqual(view.named("saves", "SavePolicyEditor").map((element) => element.props.scope), ["native"]);
  assert.equal(view.named("saves", "SaveImportPanel").length, 1);
  const [browser] = view.named("saves", "SaveSlotTable");
  assert.equal(browser.props.instanceId, "fixture");
  assert.equal(browser.props.backupId, undefined);
  assert.equal(typeof browser.props.onOpenLocalPath, "function");

  assert.equal(view.named("backups", "BackupTable").length, 1);
  assert.equal(typeof view.named("backups", "BackupTable")[0].props.onOpenLocalPath, "function");
  assert.deepEqual(view.named("backups", "SavePolicyEditor").map((element) => element.props.scope), ["backup"]);
  assert.deepEqual(view.named("backups", "DailyMaintenanceEditor").map((element) => element.props.action), ["backup"]);
  assert.deepEqual(view.named("runtime", "DailyMaintenanceEditor").map((element) => element.props.action), ["restart"]);
  for (const name of ["InstanceIsolationPanel", "InstanceAutostartEditor", "RuntimeRecoveryEditor",
    "RuntimePerformanceEditor", "ProgramUpdatePolicyEditor"]) {
    assert.equal(view.named("runtime", name).length, 1, name);
  }
  for (const section of ["saves", "backups"]) {
    const [policy] = view.named(section, "SavePolicyEditor");
    assert.equal(policy.props.onSaveSettings, onSaveSettings);
    assert.equal(policy.props.details.summary.id, "fixture");
    assert.equal(policy.props.readOnly, false);
  }
  assert.equal(view.named("backups", "ArkClusterSnapshotSection").length, 0, "Only ARK exposes cluster snapshots");
});

test("Source servers explain exactly what can be recovered without disabling instance file backups", () => {
  for (const [id, messages, scope, frequency] of [
    ["left4dead2", require("../src/i18n/games/left4dead2.en.ts").EN_US_LEFT_4_DEAD_2_MESSAGES, /cannot resume a campaign/, /Not applicable/],
    ["left4dead2", require("../src/i18n/games/left4dead2.zh-cn.ts").ZH_CN_LEFT_4_DEAD_2_MESSAGES, /无法续接原版战役/, /不适用/],
    ["garrysmod", require("../src/i18n/games/garrysmod.en.ts").EN_US_GARRYS_MOD_MESSAGES, /garrysmod\/data.*exclude sv\.db/, /normal shutdown/],
    ["garrysmod", require("../src/i18n/games/garrysmod.zh-cn.ts").ZH_CN_GARRYS_MOD_MESSAGES, /garrysmod\/data.*不含 sv\.db/, /正常关服/]
  ]) {
    const view = maintenance(id, { t: key => messages[key] ?? key, onCreateBackup: assert.fail });
    const [chip] = view.named("saves", "MaintenanceChip");
    assert.match(chip.props.disabledReason, scope);
    assert.match(chip.props.disabledReason, frequency);
    const notes = findElement(view.section("backups").content, element => element.props.role === "note");
    assert.equal(notes.length, 1);
    assert.match(renderToStaticMarkup(notes[0]), scope);
    assert.equal(view.named("saves", "SaveSlotTable").length, 1);
    assert.equal(view.named("backups", "MaintenanceAction")[0].props.disabled, false);
    assert.equal(view.named("backups", "BackupTable")[0].props.canRestoreBackup, true);
  }
});

test("Tabletop Simulator explains shared table saves, keeps history and permits restart scheduling", () => {
  const history = [{ backup_id: "legacy", backup_kind: "manual" }];
  for (const catalog of [
    require("../src/i18n/games/tabletopsimulator.zh-cn.ts").ZH_CN_TABLETOP_SIMULATOR_MESSAGES,
    require("../src/i18n/games/tabletopsimulator.en.ts").EN_US_TABLETOP_SIMULATOR_MESSAGES
  ]) {
    const translate = key => catalog[key] ?? key;
    const note = translate("servers.tabletopsimulator.sharedSaves");
    assert.match(note, /Documents\/My Games\/Tabletop Simulator\/Saves/);
    assert.match(note, /实例归档也不包含|Instance archives also exclude/);
    for (const archive of [undefined, { backups: { entries: history, truncated: false, issues: [] }, maintenance: {} }]) {
      const view = maintenance("tabletopsimulator", {
        t: translate, archive, selectedBackups: archive ? [] : history,
        details: { summary: { id: "table", module_id: "tabletopsimulator", status: "stopped", active_process_count: 0 },
          backup_uses_declared_saves_path: false },
        onCreateBackup: assert.fail, onRestoreBackup: assert.fail
      });
      assert.deepEqual(view.named("saves", "SaveSlotTable"), []);
      assert.equal(view.named("saves", "SaveImportPanel").length, 1);
      for (const id of ["saves", "backups"]) {
        const notes = findElement(view.section(id).content, element => element.props.role === "note");
        assert.equal(notes.length, 1);
        assert.ok(renderToStaticMarkup(notes[0]).includes(note));
      }
      for (const name of ["MaintenanceAction", "SavePolicyEditor", "DailyMaintenanceEditor"]) {
        assert.deepEqual(view.named("backups", name), [], name);
      }
      const [table] = view.named("backups", "BackupTable");
      assert.equal(table.props.backups, history);
      assert.equal(table.props.restoreSupported, false);
      assert.equal(table.props.canRestoreBackup, false);
      assert.equal(table.props.onRestoreBackup, undefined);
      const [restart] = view.named("runtime", "DailyMaintenanceEditor");
      assert.equal(restart.props.action, "restart");
      assert.equal(restart.props.readOnly, Boolean(archive));
      if (!archive) {
        const [directories] = view.named("runtime", "InstanceIsolationPanel");
        assert.equal(directories.props.moduleId, "tabletopsimulator");
      }
    }
  }
});

test("a limited fallback save directory still allows instance backup and restore for Conan Exiles", () => {
  const view = maintenance("conanexiles", {
    details: { summary: { id: "conan", module_id: "conanexiles", status: "stopped", active_process_count: 0 },
      backup_uses_declared_saves_path: false },
    onRestoreBackup: assert.fail
  });
  assert.equal(view.named("saves", "SaveSlotTable").length, 1);
  assert.equal(view.named("backups", "MaintenanceAction")[0].props.label, "servers.details.backupNow");
  assert.equal(view.named("backups", "BackupTable")[0].props.canRestoreBackup, true);
  assert.equal(view.named("backups", "DailyMaintenanceEditor")[0].props.action, "backup");
  assert.ok(findElement(view.section("backups").content,
    element => element.props.description === "servers.backups.scopeWarningBody").length);
});

test("navigation matches the available maintenance sections and keeps broadcast last", () => {
  const { MaintenanceWorkspace } = load("views/servers/MaintenanceWorkspace.tsx", { "../../i18n": { useI18n: () => ({ t }) } });
  const view = maintenance("arksurvivalascended", { aiSettings: {} });
  assert.equal(view.broadcast.type.name, "AiBroadcastWorkbench");
  assert.equal(view.broadcast.props.active, true);
  const sections = view.sections.map(({ id, title, icon }) => ({ id, title, icon, content: id }));
  const html = renderToStaticMarkup(React.createElement(MaintenanceWorkspace, { active: true, sections, broadcast: "News" }));
  const ids = ["saves", "backups", "runtime", "cluster", "broadcast"];
  assert.deepEqual([...html.matchAll(/data-configuration-section-id="([^"]+)"/g)].map((match) => match[1]), ids);
  assert.deepEqual([...html.matchAll(/data-maintenance-section="([^"]+)"/g)].map((match) => match[1]), ids);
  assert.doesNotMatch(html, /role="tablist"|<details\b/);
});

test("save and backup lists have distinct localized accessible labels", () => {
  const { ZH_CN_EXTRA_MESSAGES } = require("../src/i18n-messages-zh-extra.ts");
  const { EN_US_EXTRA_MESSAGES } = require("../src/i18n-messages-en-extra.ts");
  for (const [catalog, saves, backups] of [[ZH_CN_EXTRA_MESSAGES, "存档列表", "备份列表"], [EN_US_EXTRA_MESSAGES, "Save list", "Backup list"]]) {
    const view = maintenance("minecraft", { t: key => catalog[key] });
    for (const [section, label] of [["saves", saves], ["backups", backups]]) {
      const cards = findElement(view.section(section).content, element => element.type === "section");
      assert.deepEqual(cards.map(card => card.props["aria-label"]), [label]);
    }
  }
});

test("autosave availability follows each game's editable native save policy", () => {
  const { listSettingsModuleIds } = require("../src/views/settings/module-registry.ts");
  const { nativeSavePolicyKeys } = require("../src/views/settings/save-policy.ts");
  for (const id of listSettingsModuleIds()) {
    const [chip] = maintenance(id).named("saves", "MaintenanceChip");
    if (nativeSavePolicyKeys(id).length) assert.equal(chip.props.disabledReason, null, id);
    else assert.match(chip.props.disabledReason, /servers\.savePolicy\.frequency/, id);
  }
});

test("ARK cluster snapshots live under backups while cluster operations keep their entry", () => {
  const view = maintenance("arksurvivalascended");
  assert.deepEqual(view.sections.map((entry) => entry.id), ["saves", "backups", "runtime", "cluster"]);
  assert.equal(view.section("cluster").title, "servers.maintenance.cluster");
  assert.equal(view.named("backups", "ArkClusterSnapshotSection").length, 1);
  assert.equal(view.named("cluster", "ArkClusterPanel").length, 1);
  assert.equal(view.named("cluster", "ArkClusterSnapshotSection").length, 0);
  assert.equal(view.named("cluster", "ArkClusterPanel")[0].props.renderMaintenance, undefined);
});

test("archived instances keep both entries read-only and never list live files", () => {
  const view = maintenance("arksurvivalascended", {
    archive: { backups: { entries: [], truncated: false, issues: [] }, maintenance: { crash_restart_limit: 3 } }
  });
  assert.equal(view.named("saves", "SaveSlotTable").length, 0);
  assert.equal(view.named("backups", "ArkClusterSnapshotSection").length, 0);
  assert.ok(view.named("saves", "SavePolicyEditor").every((element) => element.props.readOnly === true));
  assert.equal(view.named("backups", "BackupTable")[0].props.canRestoreBackup, false);
});

test("backup restore is enabled only for writable stopped instances with a restore handler", () => {
  const { BackupTable } = load("views/servers/BackupTable.tsx", {
    "./SaveFileBrowser": { SaveFileBrowser: () => null },
    "../../components/BackupRenameAction": { BackupRenameAction: () => null },
    "../../components/InlineConfirmAction": { InlineConfirmAction: () => null }
  });
  const backup = { backup_id: "snapshot", backup_path: "C:/fixture/snapshot", backup_kind: "manual",
    created_at_unix_ms: 1, file_count: 1, total_bytes: 32 };
  for (const [readOnly, canRestoreBackup, handler, disabled] of [
    [false, true, true, false], [true, true, true, true],
    [false, false, true, true], [false, true, false, true]
  ]) {
    const markup = renderToStaticMarkup(React.createElement(BackupTable, {
      backups: [backup], instanceId: "fixture", locale: "en-US", t,
      readOnly, canRestoreBackup, onRestoreBackup: handler ? () => {} : undefined
    }));
    const restore = [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)]
      .find(([, , content]) => content.includes("servers.backups.restore"));
    assert.ok(restore, "The restore action is visible");
    assert.equal(/\bdisabled(?:=|\s|$)/.test(restore[1]), disabled,
      JSON.stringify({ readOnly, canRestoreBackup, handler }));
  }
  const markup = renderToStaticMarkup(React.createElement(BackupTable, {
    backups: [{ ...backup, backup_kind: "auto_stop", crash_recovery: true }],
    instanceId: "fixture", locale: "en-US", t, canRestoreBackup: true
  }));
  assert.match(markup, /servers\.backups\.kind\.crashRecovery/);
  assert.doesNotMatch(markup, /servers\.backups\.kind\.auto_stop/);
  const history = renderToStaticMarkup(React.createElement(BackupTable, {
    backups: [backup], instanceId: "fixture", locale: "en-US", t, canRestoreBackup: false,
    restoreSupported: false, onRestoreBackup: assert.fail
  }));
  assert.match(history, /snapshot/);
  assert.match(history, /servers\.backups\.showFiles/);
  assert.doesNotMatch(history, /servers\.backups\.restore/);
});

test("backup and restore controls require no active or unresolved runtime", () => {
  for (const [status, activeRun, activeProcessCount, expectedDisabled] of [
    ["stopped", null, 0, false], ["error", null, 0, false],
    ["running", null, 0, true], ["starting", null, 0, true], ["stopping", null, 0, true],
    ["error", null, 1, true],
    ["error", { processes: [{ status: "running", process_key: "server" }] }, 0, true],
    ["stopped", { processes: [] }, 0, true]
  ]) {
    const backupRequests = [];
    const view = maintenance("minecraft", {
      details: { summary: { id: "fixture", module_id: "minecraft", status, active_process_count: activeProcessCount },
        active_run: activeRun, config_file_path: "D:/fixture/config/instance.json", backup_uses_declared_saves_path: true },
      onCreateBackup: (id) => backupRequests.push(id)
    });
    const action = view.named("backups", "MaintenanceAction").find((element) => element.props.label === "servers.details.backupNow");
    assert.ok(action);
    const markup = renderToStaticMarkup(action);
    assert.equal(/<button\b[^>]*\bdisabled(?:=|\s|>)/.test(markup), expectedDisabled, status);
    action.props.onClick();
    assert.deepEqual(backupRequests, expectedDisabled ? [] : ["fixture"], status);
    assert.equal(view.named("backups", "BackupTable")[0].props.canRestoreBackup, !expectedDisabled, status);
  }
});

function backupCount(content) {
  const [help] = findElement(content, (element) => typeof element.props.children === "function"
    && element.props.description !== undefined);
  const rendered = help.props.children({ anchorRef() {}, interactionProps: {}, descriptionId: undefined });
  const [count] = findElement(rendered, (element) => element.props.className === "server-backup-count");
  return { total: count.props.children, breakdown: help.props.description };
}

test("unreadable or truncated archive backup metadata cannot be reported as an empty backup history", () => {
  for (const retained of [{ entries: [], truncated: false, issues: ["Retained metadata is unreadable"] },
    { entries: [], truncated: true, issues: [] }]) {
    const content = maintenance("minecraft", { archive: { backups: retained, maintenance: { crash_restart_limit: 3 } } }).section("backups").content;
    const counts = backupCount(content);
    assert.deepEqual(counts, { total: "—", breakdown: null }, "unknown counts never read as an empty history");
    assert.deepEqual(findElement(content, (element) => element.type.name === "BackupTable"), []);
    assert.ok(findElement(content, (element) => element.type === "p" && element.props.role === "status").length > 0);
  }
});

test("pending and failed live backup reads distinguish missing data from a known list", () => {
  const entries = ["manual", "pre_restore", "manual", "auto_stop"].map(backup_kind => ({ backup_kind }));
  for (const panelLoadState of [{ pending: ["backups"], errors: {} }, { pending: [], errors: { backups: "Read failed" } }]) {
    const empty = maintenance("minecraft", { panelLoadState });
    assert.deepEqual(backupCount(empty.section("backups").content), { total: "—", breakdown: null });
    assert.equal(empty.named("backups", "BackupTable").length, 0);
    const view = maintenance("minecraft", { selectedBackups: entries, panelLoadState });
    assert.deepEqual(backupCount(view.section("backups").content), { total: 4,
      breakdown: "servers.backups.manualTitle 2 · servers.backups.autoTitle 1 · servers.backups.safeguardTitle 1" });
    assert.equal(view.named("backups", "BackupTable")[0].props.backups, entries);
  }
});

test("a readable empty archive and a normal empty instance retain the shared empty backup list", () => {
  for (const archive of [undefined, { backups: { entries: [], truncated: false, issues: [] },
    maintenance: { crash_restart_limit: 3 } }]) {
    const content = maintenance("minecraft", { archive }).section("backups").content;
    const counts = backupCount(content);
    assert.deepEqual(counts, { total: 0,
      breakdown: "servers.backups.manualTitle 0 · servers.backups.autoTitle 0 · servers.backups.safeguardTitle 0" });
    const [table] = findElement(content, (element) => element.type.name === "BackupTable");
    assert.deepEqual(table.props.backups, []);
  }
});

test("instance backups and cluster snapshots share one size formatter", () => {
  const { formatStorageSize } = load("views/servers/format-storage-size.ts");
  assert.equal(formatStorageSize(512), "512 B");
  assert.equal(formatStorageSize(2048), "2 KB");
  assert.equal(formatStorageSize(1572864), "1.5 MB");
  assert.equal(formatStorageSize(3 * 1024 ** 3), "3.00 GB");
  assert.equal(formatStorageSize(-1), "—");
  const source = (file) => fs.readFileSync(path.join(__dirname, "../src/views/servers", file), "utf8");
  for (const file of ["BackupTable.tsx", "ArkClusterBackupPanel.tsx", "SaveFileTable.tsx", "SaveSlotTable.tsx"]) {
    assert.match(source(file), /formatStorageSize\(/, `${file} must use the shared size formatter`);
  }
  assert.doesNotMatch(source("ArkClusterBackupPanel.tsx"), /1048576|MiB/);
  assert.doesNotMatch(source("BackupTable.tsx"), /function formatBackupSize/);
});

test("the save file listing is requested by instance and backup id, never by a UI path", () => {
  const api = fs.readFileSync(path.join(__dirname, "../src/api.ts"), "utf8");
  assert.match(api, /invokeOrMock<SaveFileListing>\("list_instance_save_files", \{ instanceId, backupId \}\)/);
  const source = (file) => fs.readFileSync(path.join(__dirname, "../src/views/servers", file), "utf8");
  assert.match(source("use-save-file-listing.ts"), /listInstanceSaveFiles\(instanceId, backupId\)/);
  assert.match(source("SaveFileBrowser.tsx"), /useSaveFileListing\(instanceId, backupId\)/);
  assert.match(source("SaveSlotTable.tsx"), /useSaveFileListing\(instanceId, null\)/);
});

function slotFixture() {
  const entry = (relative_path, is_directory, size_bytes = 0) => ({ relative_path, is_directory, size_bytes, modified_at_unix_ms: 1800000000000 });
  return {
    instance_id: "fixture", backup_id: null, root_path: "D:\\Saves", exists: true, truncated: false, skipped_links: [],
    slot_model: "native",
    entries: [entry("Multiplayer/Slot2", true), entry("Multiplayer/Slot2/__RESUME__", false, 6),
      entry("Multiplayer/Slot4", true), entry("Multiplayer/Slot4/__RESUME__", false, 9), entry("notes.txt", false, 1)],
    slots: [
      { id: "d:Multiplayer/Slot2", name: "Slot2", label: { kind: "save_slot", value: "2" }, kind: "native", paths: ["Multiplayer/Slot2"],
        size_bytes: 6, file_count: 1, modified_at_unix_ms: 1800000000000, current: true },
      { id: "d:Multiplayer/Slot4", name: "Slot4", label: { kind: "save_slot", value: "4" }, kind: "native", paths: ["Multiplayer/Slot4"],
        size_bytes: 9, file_count: 1, modified_at_unix_ms: null, current: false },
      { id: "t:", name: "", label: null, kind: "files", paths: ["notes.txt"], size_bytes: 1, file_count: 1, modified_at_unix_ms: 1, current: false }
    ]
  };
}

function loadSlotTable(listing, lan = false) {
  return load("views/servers/SaveSlotTable.tsx", {
    "@tauri-apps/api/core": { isTauri: () => !lan },
    "../../api-transport": { shouldUseLanApi: () => lan },
    "../../view-models": { formatTime: () => "TIME", formatRelativeTime: () => "RELATIVE" },
    "./use-save-file-listing": { useSaveFileListing: () => ({ listing, error: null, loading: false, reload: async () => {} }) }
  });
}

test("save slots render as read-only backup-style rows with the current slot marked", () => {
  const { renderToStaticMarkup } = require("react-dom/server");
  const React = require("react");
  const listing = slotFixture();
  const { SaveSlotTable, slotFolder, slotName } = loadSlotTable(listing);
  const opened = [];
  const html = renderToStaticMarkup(React.createElement(SaveSlotTable, { instanceId: "fixture", locale: "zh-CN", t,
    onOpenLocalPath: (value) => opened.push(value) }));
  assert.equal((html.match(/class="server-file-backup-row"/g) ?? []).length, 3, "one shared-style row per slot");
  assert.equal((html.match(/data-current="true"/g) ?? []).length, 1);
  assert.match(html, /servers\.saveSlots\.current/);
  assert.match(html, /servers\.saveSlots\.label\.save_slot/);
  assert.match(html, /servers\.saveSlots\.neverSaved/);
  assert.match(html, /servers\.saveSlots\.looseFiles/);
  assert.match(html, /aria-expanded="false"/);
  assert.doesNotMatch(html, /servers\.backups\.(restore|delete)|server-backup-rename/, "save slots are read-only");
  assert.equal(slotFolder(listing, listing.slots[0]), "D:\\Saves\\Multiplayer\\Slot2");
  assert.equal(slotFolder(listing, listing.slots[2]), "D:\\Saves");
  assert.equal(slotName(listing.slots[2], t), "servers.saveSlots.looseFiles");
  const { entriesUnder } = load("views/servers/SaveFileTable.tsx", { "../../view-models": { formatTime: () => "TIME" } });
  assert.deepEqual(entriesUnder(listing.entries, listing.slots[0].paths).map((entry) => entry.relative_path),
    ["Multiplayer/Slot2", "Multiplayer/Slot2/__RESUME__"], "Slot2 must not include Slot4 or loose files");
  const fallback = renderToStaticMarkup(React.createElement(loadSlotTable({ ...listing, slot_model: "fallback" }).SaveSlotTable,
    { instanceId: "fixture", locale: "zh-CN", t }));
  assert.match(fallback, /servers\.saveSlots\.fallbackNote/);
  const lan = renderToStaticMarkup(React.createElement(loadSlotTable(listing, true).SaveSlotTable, { instanceId: "fixture", locale: "zh-CN", t }));
  assert.match(lan, /servers\.saveFiles\.localOnly/);
  assert.doesNotMatch(lan, /server-file-backup-row/);
});

test("ARK cluster start/stop and cluster snapshots lock each other across categories", () => {
  const cleanups = [];
  const react = { useCallback: (fn) => fn, useSyncExternalStore: (_subscribe, read) => read(),
    useEffect: (effect) => { const cleanup = effect(); if (cleanup) cleanups.push(cleanup); } };
  const { useArkClusterActivity } = load("views/servers/ark-cluster-activity.ts", { react });
  assert.equal(useArkClusterActivity("ark-a", "snapshot", false), false);
  useArkClusterActivity("ark-a", "operation", true);
  assert.equal(useArkClusterActivity("ark-a", "snapshot", false), true, "start/stop must lock snapshots");
  assert.equal(useArkClusterActivity("ark-b", "snapshot", false), false, "another cluster stays unlocked");
  useArkClusterActivity("ark-a", "operation", false);
  assert.equal(useArkClusterActivity("ark-a", "snapshot", true), false);
  assert.equal(useArkClusterActivity("ark-a", "operation", false), true, "snapshot work must lock start/stop");
  cleanups.forEach((cleanup) => cleanup());
  assert.equal(useArkClusterActivity("ark-a", "operation", false), false, "unmounting releases the lock");

  const source = (name) => fs.readFileSync(path.join(__dirname, "../src/views/servers", name), "utf8");
  assert.match(source("ArkClusterPanel.tsx"), /useArkClusterActivity\(instanceId, "operation", !!busy\)/);
  assert.match(source("ArkClusterPanel.tsx"), /disabled=\{loading \|\| !!busy \|\| snapshotBusy \|\| report\.start_blocked\}/);
  assert.match(source("ArkClusterMaintenance.tsx"), /const snapshotBusy = loading \|\| working \|\| backupBusy \|\| !!pending \|\| !!inspectionError;/);
  assert.match(source("ArkClusterMaintenance.tsx"), /useArkClusterActivity\(instanceId, "snapshot", snapshotBusy\)/);
});
