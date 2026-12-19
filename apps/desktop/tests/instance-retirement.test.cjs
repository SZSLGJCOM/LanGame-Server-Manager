const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const { transpileTypeScript } = require("../scripts/typescript_source_tools.cjs");
const { programCleanupDetails, emptyProgramCleanup } = require("./helpers/program-cleanup-fixture.cjs");

function load(relative, dependencies) {
  const filename = path.join(__dirname, "../src", relative);
  const exports = {};
  vm.runInNewContext(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), {
    exports, require: (id) => {
      assert.ok(Object.hasOwn(dependencies, id), `Unexpected dependency ${id}`);
      return dependencies[id];
    }
  }, { filename });
  return exports;
}

function deferred() {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

test("retirement protects only the owned instance while merging unrelated runtime updates", () => {
  const react = { useRef: (value) => ({ current: value }), useCallback: (fn) => fn,
    useState: (initial) => [initial(), () => {}] };
  const retirement = load("hooks/useInstanceRetirement.ts", { react }).useInstanceRetirement();
  retirement.begin("a", "archive");
  const a = { id: "a", status: "Stopped" }, b = { id: "b", status: "Stopped" };
  const latestB = { id: "b", status: "Running" };
  const merged = retirement.mergeInstances([a, b], [latestB]);
  assert.equal(merged.find((item) => item.id === "a"), a);
  assert.equal(merged.find((item) => item.id === "b"), latestB);
  assert.equal(retirement.mergeInstances([b], [a, latestB]).some((item) => item.id === "a"), false);
  assert.equal(retirement.mergeInstances([a, b], [latestB], "a").some((item) => item.id === "a"), false);
  retirement.finish("a");
  const after = retirement.mergeInstances(merged, [latestB]);
  assert.equal(after.some((item) => item.id === "a"), false, "completed retirement cannot retain its earlier protected card");
  assert.equal(after[0], latestB);
});

function harness(kind) {
  const react = {
    useRef: (value) => ({ current: value }),
    useState: (initial) => [typeof initial === "function" ? initial() : initial, () => {}],
    useCallback: (callback) => callback
  };
  const retirement = load("hooks/useInstanceRetirement.ts", { react }).useInstanceRetirement();
  const native = deferred();
  const refreshed = deferred();
  const refreshStarted = deferred();
  const state = {
    selectedId: "a", panel: "a", nativeCalls: 0, refreshes: 0,
    bootstrap: { state: { instances: [{ id: "a" }, { id: "b" }] } },
    details: { a: {}, b: {} }, activities: []
  };
  const invoke = (id) => {
    assert.equal(id, "a");
    assert.equal(retirement.isPending(id), true, "retirement owns the instance before native IPC starts");
    state.nativeCalls++;
    return native.promise;
  };
  const actions = load("hooks/useDesktopActions.ts", {
    react,
    "../api": { [kind === "delete" ? "deleteInstance" : "archiveInstance"]: invoke },
    "../app-state": { describeError: (error) => error.message },
    "../app-ui": { message: (key, params, options) => ({ key, params, ...options }), programCleanupDetails },
    "../i18n": { useI18n: () => ({ t: (key) => key }) },
    "./useSteamCmdActions": {}, "../installation-cancellation": {}, "../install-state-presentation": {},
    "../steam-installation-account": {},
    "../instance-panel-loader": {}, "../server-start-error": {}, "../server-stop-error": {},
    "../views/settings/InstanceSettingsSaveContext": { useInstanceSettingsSaveCoordinator: () => ({}) }
  }).useInstanceActions({
    retirement,
    getCurrentInstanceId: () => state.selectedId,
    setSelectedInstanceId: (id) => { state.selectedId = id; },
    clearSelectedInstancePanel: () => { state.panel = null; },
    setBootstrap: (update) => { state.bootstrap = update(state.bootstrap); },
    setInstanceDetailsById: (update) => { state.details = update(state.details); },
    setActivity: (activity) => state.activities.push(activity),
    reloadBootstrap: () => { state.refreshes++; refreshStarted.resolve(); return refreshed.promise; }
  });
  const result = { instance_name: "A", previous_instance_root: "fixture/a", archived_instance_root: "fixture/archive/a",
    saves_archived_with_instance_root: true, program_cleanup: emptyProgramCleanup() };
  return { state, retirement, native, refreshed, refreshStarted, result,
    execute: () => kind === "delete" ? actions.handleDeleteInstance("a") : actions.handleArchiveInstance("a") };
}

for (const kind of ["delete", "archive"]) {
  test(`${kind}: pending spans native cleanup and refresh, and duplicate submission does not run twice`, async () => {
    const h = harness(kind);
    const revision = h.retirement.currentRevision();
    const pending = h.execute();
    assert.equal(h.retirement.isPending("a"), true);
    assert.notEqual(h.retirement.currentRevision(), revision);
    assert.deepEqual(h.state.bootstrap.state.instances.map(({ id }) => id), ["a", "b"]);
    await h.execute();
    assert.equal(h.state.nativeCalls, 1);
    h.native.resolve(h.result);
    await h.refreshStarted.promise;
    assert.equal(h.retirement.isPending("a"), true);
    assert.deepEqual(h.state.bootstrap.state.instances.map(({ id }) => id), ["b"]);
    assert.equal(h.state.panel, null);
    assert.equal(h.state.selectedId, null);
    assert.equal(Object.hasOwn(h.state.details, "a"), false);
    h.refreshed.resolve();
    await pending;
    assert.equal(h.retirement.isPending(), false);
    assert.match(h.state.activities.at(-1).key, /instance(?:Deleted|Archived)$/);
  });

  for (const refreshFails of [false, true]) {
    test(`${kind}: preserve a later selection on refresh ${refreshFails ? "failure" : "success"}`, async () => {
      const h = harness(kind);
      const pending = h.execute();
      h.state.selectedId = "b";
      h.state.panel = "b";
      h.native.resolve(h.result);
      await h.refreshStarted.promise;
      if (refreshFails) h.refreshed.reject(new Error("Inventory unavailable"));
      else h.refreshed.resolve();
      await pending;
      assert.equal(h.state.refreshes, 1);
      assert.equal(h.state.selectedId, "b");
      assert.equal(h.state.panel, "b");
      assert.deepEqual(h.state.bootstrap.state.instances.map(({ id }) => id), ["b"]);
      const key = kind === "delete" ? "activity.instanceDeleted" : "activity.instanceArchived";
      const activity = h.state.activities.at(-1);
      assert.equal(activity.key, refreshFails ? "activity.instanceRemovalRefreshFailed" : key);
      if (refreshFails) {
        assert.equal(activity.params.message, key);
        assert.equal(activity.params.refreshMessage, "Inventory unavailable");
      }
      assert.equal(h.retirement.isPending(), false);
    });
  }

  test(`${kind}: actual failure remains actionable and releases pending only after reconciliation`, async () => {
    const h = harness(kind);
    const error = new Error("Owned file could not be removed");
    const pending = h.execute();
    const rejected = assert.rejects(pending, (actual) => Object.is(actual, error));
    h.native.reject(error);
    await h.refreshStarted.promise;
    assert.equal(h.retirement.isPending("a"), true);
    assert.equal(h.state.selectedId, "a");
    assert.equal(Object.hasOwn(h.state.details, "a"), true);
    h.refreshed.resolve();
    await rejected;
    assert.equal(h.state.refreshes, 1);
    assert.equal(h.retirement.isPending(), false);
    assert.equal(h.state.activities.at(-1).key, kind === "delete" ? "activity.instanceDeleteFailed" : "activity.instanceArchiveFailed");
    assert.equal(h.state.activities.at(-1).params.message, error.message);
  });
}

test("archiving reports the retained external snapshot", async () => {
  const h = harness("archive");
  const pending = h.execute();
  h.native.resolve({ ...h.result, saves_archived_with_instance_root: false,
    preserved_external_saves_path: "external/world", external_saves_backup_id: "snapshot-a" });
  h.refreshed.resolve();
  await pending;
  assert.equal(h.state.refreshes, 1);
  assert.equal(h.state.activities.at(-1).key, "activity.instanceArchivedWithExternalSnapshot");
  assert.equal(h.state.activities.at(-1).params.savesPath, "external/world");
});

test("successful deletion distinguishes retained programs from failed removal", async () => {
  const h = harness("delete");
  const pending = h.execute();
  h.native.resolve({ ...h.result, program_cleanup: { removed_install_roots: ["fixture/obsolete"], preserved_data_paths: [],
    retained_installs: [{ install_root: "fixture/archive-source", reason: "archive_dependency" }] } });
  h.refreshed.resolve();
  await pending;
  const activity = h.state.activities.at(-1);
  assert.equal(activity.key, "activity.completedWithProgramCleanup");
  assert.equal(activity.tone, "warning");
  assert.equal(activity.params.message, "activity.instanceDeleted");
  assert.deepEqual(h.state.bootstrap.state.instances.map(({ id }) => id), ["b"]);
});
