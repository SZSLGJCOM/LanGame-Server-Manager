const assert = require("node:assert/strict");
const test = require("node:test");
const { deferred, flush, instanceActionFixture } = require("./helpers/instance-action-fixture.cjs");

const backup = { backup_id: "backup-a", display_name: null, backup_path: "backups/a", file_count: 1 };
const actions = [
  ["createInstanceBackup", "handleCreateBackup", ["a"]],
  ["restoreInstanceBackup", "handleRestoreBackup", ["a", backup.backup_id]],
  ["renameInstanceBackup", "handleRenameBackup", ["a", backup, "Renamed backup"]],
  ["deleteInstanceBackup", "handleDeleteBackup", ["a", backup]]
];

for (const [apiName, actionName, args] of actions) {
  for (const [initial, current, cached] of [["a", "b", true], ["a", null, false], ["a", "a", true], ["b", "a", false]]) {
    test(`${actionName} preserves newer settings and follows selection ${initial} -> ${current}`, async () => {
      const mutation = deferred(), listing = deferred();
      const refreshed = [{ ...backup, backup_id: "refreshed-a" }];
      const h = instanceActionFixture({ api: {
        [apiName]: () => mutation.promise, listInstanceBackups: () => listing.promise
      } });
      h.state.selectedId = initial;
      if (cached) h.state.detailsById.a = h.details;
      const pending = h.actions[actionName](...args);
      mutation.resolve({ ...backup, safeguard_backup_id: "safeguard-a" });
      await flush();
      assert.deepEqual(h.state.calls.map(call => [call.name, call.args[0]]), [[apiName, "a"], ["listInstanceBackups", "a"]]);

      const latest = { ...h.details, settings_json: '{"retention":8}' };
      h.state.detailsById = { a: latest };
      h.state.selectedId = current;
      const before = { backups: current ? [{ ...backup, backup_id: current }] : [] };
      h.state.selected = before;
      listing.resolve(refreshed);
      await pending;
      assert.equal(h.state.detailsById.a, latest);
      if (current === "a") assert.equal(h.state.selected.backups, refreshed);
      else assert.equal(h.state.selected, before);
      assert.equal(h.state.activity.at(-1).tone, undefined);
      assert.ok(!h.state.activity.at(-1).key.endsWith("Failed"));
    });
  }
}

test("an older poll cannot bring a deleted backup back into the selected panel", async () => {
  const stale = deferred();
  let reads = 0;
  const h = instanceActionFixture({ api: {
    deleteInstanceBackup: async () => backup,
    listInstanceBackups: async () => ++reads === 1 ? stale.promise : []
  } });
  const poll = h.reader().load("a", {
    signal: new AbortController().signal, onProgress() {},
    onUpdate(patch) { if (patch.backups) h.state.selected = patch; }
  });
  await flush();
  const deletion = h.actions.handleDeleteBackup("a", backup);
  await flush();
  assert.equal(reads, 1, "a pending native list read still owns its slot");
  stale.resolve([backup]);
  await Promise.all([poll, deletion]);
  assert.equal(reads, 2);
  assert.deepEqual(h.state.selected.backups, []);
});

test("a hanging backup refresh cannot leave a completed rename waiting indefinitely", async () => {
  const listing = deferred();
  const h = instanceActionFixture({ api: {
    renameInstanceBackup: async () => backup, listInstanceBackups: () => listing.promise
  } });
  const pending = h.actions.handleRenameBackup("a", backup, "New name");
  await flush();
  h.expireReads();
  assert.equal(await pending, true);
  assert.equal(h.state.activity.at(-1).key, "activity.operationRefreshFailed");
  assert.match(h.state.activity.at(-1).params.refreshMessage, /servers\.loading\.timeout/);
  listing.resolve([backup]);
  await flush();
  assert.equal(h.state.selected, null);
  assert.equal(h.state.calls.filter(call => call.name === "renameInstanceBackup").length, 1);
});

test("a backup readback cannot repopulate a retiring instance", async () => {
  const listing = deferred();
  const h = instanceActionFixture({ api: {
    createInstanceBackup: async () => backup, listInstanceBackups: () => listing.promise
  } });
  const pending = h.actions.handleCreateBackup("a");
  await flush();
  h.state.retiring.add("a");
  listing.resolve([backup]);
  await pending;
  assert.equal(h.state.selected, null);
  assert.equal(h.state.activity.at(-1).key, "activity.instanceBackupCreated");
});

test("inline backup names are trimmed, can be cleared and skip unchanged folder names", async () => {
  const h = instanceActionFixture({ api: { renameInstanceBackup: async () => backup } });
  assert.equal(await h.actions.handleRenameBackup("a", backup, "  Named backup  "), true);
  assert.equal(await h.actions.handleRenameBackup("a", { ...backup, display_name: "Named backup" }, "  "), true);
  assert.equal(await h.actions.handleRenameBackup("a", backup, "a"), true);
  const renamed = h.state.calls.filter(call => call.name === "renameInstanceBackup");
  assert.deepEqual(renamed.map(call => call.args), [["a", "backup-a", "Named backup"], ["a", "backup-a", null]]);
  assert.equal(h.state.activity.at(-1).key, "activity.instanceBackupRenamed");
});
