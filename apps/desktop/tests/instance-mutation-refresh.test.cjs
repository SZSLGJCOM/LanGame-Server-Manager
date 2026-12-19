const assert = require("node:assert/strict");
const test = require("node:test");
const { instanceActionFixture } = require("./helpers/instance-action-fixture.cjs");

const backup = { backup_id: "backup-a", backup_path: "backups/a", file_count: 1, safeguard_backup_id: "safeguard-a" };
const start = { summary: { id: "a", name: "Server A" }, run_id: 2, warnings: [] };
const cases = [
  { name: "window suppression", api: "suppressInstanceRuntimeWindows", result: { visible_window_count_before: 1,
    remaining_visible_window_count: 0, suppressed_window_count: 1 },
    run: (actions) => actions.handleSuppressRuntimeWindows("a"),
    failureKey: "activity.runtimeWindowsSuppressFailed", refresh: "panel" },
  { name: "server creation", api: "createInstance", result: { summary: start.summary },
    run: (actions) => actions.handleCreateServer({ module_id: "valheim", name: "Server A" }),
    failureKey: "activity.createServerFailed", refresh: "bootstrap" },
  { name: "server start", api: "startInstance", result: start,
    run: (actions) => actions.handleStartServer("a"), success: true, failure: false,
    failureKey: "activity.startServerFailed", refresh: "bootstrap" },
  { name: "server stop", api: "stopInstance", result: { summary: start.summary, outcome: "stopped",
    auto_backup_error: null, run_id: 2, session_id: null, pid: null, log_path: null,
    exit_code: 0, process_count: 0, processes: [] },
    run: (actions) => actions.handleStopServer("a"),
    failureKey: "activity.stopServerFailed", refresh: "bootstrap" },
  { name: "backup creation", api: "createInstanceBackup", result: backup,
    run: (actions) => actions.handleCreateBackup("a"),
    failureKey: "activity.instanceBackupFailed", refresh: "backups" },
  { name: "backup restoration", api: "restoreInstanceBackup", result: backup,
    run: (actions) => actions.handleRestoreBackup("a", backup.backup_id),
    failureKey: "activity.instanceBackupRestoreFailed", refresh: "backups" },
  { name: "backup rename", api: "renameInstanceBackup", result: backup,
    run: (actions) => actions.handleRenameBackup("a", backup, "New name"), success: true, failure: false,
    failureKey: "activity.instanceBackupRenameFailed", refresh: "backups" },
  { name: "backup deletion", api: "deleteInstanceBackup", result: backup,
    run: (actions) => actions.handleDeleteBackup("a", backup),
    failureKey: "activity.instanceBackupDeleteFailed", refresh: "backups" }
];

for (const operation of cases) {
  test(`${operation.name}: view failure cannot replace the successful operation result`, async () => {
    const refreshError = new Error("View unavailable");
    const h = instanceActionFixture({
      api: { [operation.api]: async () => operation.result,
        ...(operation.refresh === "panel" ? { readInstanceRuntimeWindowSnapshot: async () => { throw refreshError; } } : {}),
        ...(operation.refresh === "backups" ? { listInstanceBackups: async () => { throw refreshError; } } : {}) },
      reloadBootstrap: operation.refresh === "bootstrap" ? async () => { throw refreshError; } : undefined
    });
    assert.equal(await operation.run(h.actions), operation.success);
    const activity = h.state.activity.at(-1);
    assert.equal(activity.key, "activity.operationRefreshFailed");
    assert.match(activity.params.refreshMessage, /View unavailable/);
    assert.equal(h.state.activity.some((value) => value.key === operation.failureKey), false);
    assert.equal(h.state.calls.filter((call) => call.name === operation.api).length, 1, "refresh must never repeat the mutation");
  });

  test(`${operation.name}: actual operation rejection keeps its original failure`, async () => {
    const h = instanceActionFixture({ api: {
      [operation.api]: async () => { throw new Error("Operation rejected"); }
    } });
    assert.equal(await operation.run(h.actions), operation.failure);
    assert.equal(h.state.activity.at(-1).key, operation.failureKey);
    assert.equal(h.state.calls.filter((call) => call.name === operation.api).length, 1);
    assert.equal(h.state.calls.some((call) => call.name === "readInstanceDetails" || call.name === "listInstanceBackups"), false);
    assert.equal(h.state.bootstrapRefreshes, 0);
  });
}

const arkCrash = {
  code: "native_shutdown_crash", instance_id: "a", active_process_count: 0,
  message: "The game exited abnormally.", auto_backup_skipped: false,
  crashes: [{ run_id: 56, process_key: "main", exit_code: -1073740791, reason: "STATUS_STACK_BUFFER_OVERRUN" }]
};

test("a confirmed native crash refreshes the stopped instance once and keeps the exit code visible", async () => {
  const payload = JSON.stringify(arkCrash);
  for (const rejection of [payload, new Error(payload)]) {
    const h = instanceActionFixture({ api: { stopInstance: async () => { throw rejection; } } });
    await h.actions.handleStopServer("a");
    assert.equal(h.state.bootstrapRefreshes, 1);
    assert.equal(h.state.runtimeRefreshes, 1);
    const activity = h.state.activity.at(-1);
    assert.equal(activity.key, "activity.serverStoppedAbnormally");
    assert.equal(activity.tone, "error");
    assert.match(activity.params.exits, /main.*0xC0000409/);
    assert.equal(h.state.calls.filter(call => call.name === "stopInstance").length, 1);
    assert.ok(!h.state.calls.some(call => call.name === "logFrontendEvent"), "the backend already recorded the native failure");
  }
});

test("a refresh failure preserves the shutdown crash and never repeats the stop", async () => {
  const h = instanceActionFixture({
    api: { stopInstance: async () => { throw JSON.stringify(arkCrash); } },
    reloadBootstrap: async () => { throw new Error("View unavailable"); }
  });
  await h.actions.handleStopServer("a");
  const activity = h.state.activity.at(-1);
  assert.equal(activity.key, "activity.operationRefreshFailed");
  assert.equal(activity.tone, "error");
  assert.match(activity.params.message, /serverStoppedAbnormally|0xC0000409/);
  assert.match(activity.params.refreshMessage, /View unavailable/);
  assert.equal(h.state.calls.filter(call => call.name === "stopInstance").length, 1);
});

test("shutdown errors preserve backup status and show only the affected game's recovery advice", async () => {
  for (const [module, enabled, created, key, exitCode = 777003, label = "777003"] of [
    ["conanexiles", true, true, "activity.conanRecoveryCreated"],
    ["conanexiles", true, true, "activity.conanRecoveryCreated", -1073741819, "0xC0000005"],
    ["conanexiles", true, null, "activity.serverStoppedAbnormallyBackupSkipped", -1073741571, "0xC00000FD"],
    ["conanexiles", true, false, "activity.conanRecoveryFailed"],
    ["conanexiles", false, null, "activity.conanShutdownCrash"],
    ["arksurvivalascended", true, null, "activity.asaShutdownCrashBackupSkipped"],
    ["arksurvivalascended", false, null, "activity.asaShutdownCrash"],
    ["arksurvivalascended", true, null, "activity.serverStoppedAbnormallyBackupSkipped", 9, "9"],
    ["dontstarve", true, null, "activity.serverStoppedAbnormallyBackupSkipped"]
  ]) {
    const receipt = { ...arkCrash, module_id: module, auto_backup_skipped: enabled,
      recovery_backup_created: created, crashes: [{ process_key: "main", exit_code: exitCode }] };
    const h = instanceActionFixture({ api: { stopInstance: async () => { throw JSON.stringify(receipt); } } });
    await h.actions.handleStopServer("a");
    const activity = h.state.activity.at(-1);
    assert.equal(activity.key, key);
    assert.equal(activity.tone, "error");
    assert.equal(activity.params.exits, "main " + label);
    assert.equal(h.state.runtimeRefreshes, 1);
  }
});

test("a failed DST shard retains its own exit code even when the primary exited normally", async () => {
  const result = { ...arkCrash, crashes: [{ run_id: 12, process_key: "volcano", exit_code: 9 }] };
  const h = instanceActionFixture({ api: { stopInstance: async () => { throw JSON.stringify(result); } } });
  await h.actions.handleStopServer("a");
  const activity = h.state.activity.at(-1);
  assert.equal(activity.key, "activity.serverStoppedAbnormally");
  assert.equal(activity.params.exits, "volcano 9");
  assert.equal(h.state.runtimeRefreshes, 1);
});

test("a finalized stop with missing shard codes refreshes without claiming a clean stop or inventing a code", async () => {
  for (const skipped of [false, true]) {
    const result = { code: "shutdown_exit_unknown", instance_id: "a", active_process_count: 0,
      auto_backup_skipped: skipped, exits: [{ process_key: "master", exit_code: null }, ...arkCrash.crashes] };
    const h = instanceActionFixture({ api: { stopInstance: async () => { throw JSON.stringify(result); } } });
    await h.actions.handleStopServer("a");
    const activity = h.state.activity.at(-1);
    assert.equal(activity.key, skipped ? "activity.serverExitUnknownBackupSkipped" : "activity.serverExitUnknown");
    assert.equal(activity.tone, "error");
    assert.equal(activity.params.exits, "master ?, main 0xC0000409");
    assert.equal(h.state.runtimeRefreshes, 1);
    assert.equal(h.state.calls.filter(call => call.name === "stopInstance").length, 1);
  }
});

test("a stop never claims complete exit for an unconfirmed, unrelated or invalid failure", async () => {
  for (const error of [
    { ...arkCrash, active_process_count: 1 }, { ...arkCrash, instance_id: "b" },
    { ...arkCrash, crashes: [] }, { ...arkCrash, crashes: [{ process_key: "main", exit_code: null }] },
    { ...arkCrash, code: "shutdown_timeout" },
    { ...arkCrash, code: "shutdown_exit_unknown", exits: arkCrash.crashes },
    { ...arkCrash, code: "shutdown_exit_unknown", active_process_count: 1, exits: [{ process_key: "main", exit_code: null }] }
  ]) {
    const h = instanceActionFixture({ api: { stopInstance: async () => { throw JSON.stringify(error); } } });
    await h.actions.handleStopServer("a");
    assert.equal(h.state.activity.at(-1).key, "activity.stopServerFailed");
    assert.equal(h.state.bootstrapRefreshes, 0);
  }
});

test("all crashed maps and the skipped automatic backup remain visible together", async () => {
  const error = { ...arkCrash, auto_backup_skipped: true, crashes: [...arkCrash.crashes,
    { run_id: 57, process_key: "map-extra", exit_code: -1073741819, reason: "STATUS_ACCESS_VIOLATION" }] };
  const h = instanceActionFixture({ api: { stopInstance: async () => { throw JSON.stringify(error); } } });
  await h.actions.handleStopServer("a");
  const activity = h.state.activity.at(-1);
  assert.equal(activity.key, "activity.serverStoppedAbnormallyBackupSkipped");
  assert.match(activity.params.exits, /main.*0xC0000409.*map-extra.*0xC0000005/);
  assert.equal(activity.tone, "error");
});

test("backup acknowledgement and list refresh remain available without instance details", async () => {
  const h = instanceActionFixture({ api: {
    createInstanceBackup: async () => backup,
    listInstanceBackups: async () => [backup],
    readInstanceDetails: async () => { throw new Error("Details unavailable"); }
  } });
  await h.actions.handleCreateBackup("a");
  const activity = h.state.activity.at(-1);
  assert.equal(activity.key, "activity.instanceBackupCreated");
  assert.equal(activity.params.name, "Server A");
  assert.deepEqual(h.state.selected.backups, [backup]);
  assert.deepEqual(h.state.calls.map(call => call.name), ["createInstanceBackup", "listInstanceBackups"]);
});

test("a start warning remains available when its view refresh fails", async () => {
  const warning = { code: "program_update_using_installed", provider: null, reason: null,
    item_ids: [], message: "Using installed program", log_path: null, map_key: null, http_status: null };
  const h = instanceActionFixture({ api: { startInstance: async () => ({ ...start, warnings: [warning] }) },
    reloadBootstrap: async () => { throw new Error("Inventory unavailable"); } });
  assert.equal(await h.actions.handleStartServer("a"), true);
  const activity = h.state.activity.at(-1);
  assert.equal(activity.key, "activity.operationRefreshFailed");
  assert.equal(activity.runtimeStartNotice.warnings[0], warning);
});
