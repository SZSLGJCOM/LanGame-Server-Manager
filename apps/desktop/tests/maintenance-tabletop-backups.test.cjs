const assert = require("node:assert/strict");
const test = require("node:test");
require("./helpers/register-mock-imports.cjs");
const { invokeMock } = require("../src/api-mock.ts");

test("Tabletop Simulator mock refuses save operations without blocking restart policies or instance archives", async () => {
  const { summary } = await invokeMock("create_instance_record", {
    input: { module_id: "tabletopsimulator", name: "Shared tables" }
  });
  const instanceId = summary.id;
  const read = () => invokeMock("read_instance_details_from_storage", { instanceId });
  const details = await read();
  assert.equal(details.auto_backup_on_stop, false);
  const files = await invokeMock("list_instance_save_files", { instanceId });
  assert.deepEqual(files.entries, []);
  assert.deepEqual(files.slots, []);
  const unavailable = /Tabletop Simulator saves are shared with the Windows client in Documents/;
  await assert.rejects(invokeMock("create_instance_backup", { instanceId }), unavailable);
  await assert.rejects(invokeMock("restore_instance_backup", { instanceId, backupId: "legacy" }), unavailable);
  assert.deepEqual(await invokeMock("list_instance_backups", { instanceId }), []);
  const input = { id: instanceId, bind_ip: "192.0.2.23", auto_backup_on_stop: true, backup_retention_count: 5,
    settings_json: details.settings_json, ports: details.ports };
  const update = () => invokeMock("update_instance_record_if_current", { input, expectedSettingsJson: details.settings_json });
  await assert.rejects(update(), unavailable);
  assert.deepEqual(await read(), details, "a rejected backup setting never commits the other edits");
  input.auto_backup_on_stop = false;
  assert.equal((await update()).summary.bind_ip, input.bind_ip);
  const schedule = (action, enabled) => invokeMock("update_instance_maintenance_schedule", {
    input: { instanceId, action, enabled, timeLocal: "04:00", expectedRevision: 0 }
  });
  await assert.rejects(schedule("backup", true), unavailable);
  assert.equal((await schedule("backup", false)).enabled, false);
  assert.equal((await schedule("restart", true)).enabled, true);
  const archive = await invokeMock("archive_instance_record", { instanceId });
  const restored = await invokeMock("restore_instance_archive", { input: { archive_id: archive.archive_id } });
  assert.equal(restored.instance_id, instanceId);
  assert.equal((await read()).auto_backup_on_stop, false);
  assert.deepEqual(await invokeMock("list_instance_backups", { instanceId }), []);
});
