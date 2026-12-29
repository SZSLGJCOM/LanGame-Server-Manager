const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");

const desktopRoot = path.resolve(__dirname, "..");

require("./helpers/register-mock-imports.cjs");
// Register styles after source extensions so extensionless imports resolve TypeScript first.
require.extensions[".css"] = (module) => module._compile("", module.filename);

const { invokeMock } = require(path.join(desktopRoot, "src", "api-mock.ts"));

const { listSettingsModuleIds } = require(path.join(desktopRoot, 'src/views/settings/module-registry.ts'));

test('all modules default autostart off and save it independently from native settings and backup policy', async () => {
  const ids = listSettingsModuleIds();
  assert.deepEqual([...ids].sort(), require("../../../scripts/game-module-ids.json"));
  for (const moduleId of ids) {
    const created = await invokeMock('create_instance_record', { input: { name: 'Autostart fixture', module_id: moduleId } });
    const instanceId = created.summary.id;
    const original = await invokeMock('read_instance_details_from_storage', { instanceId });
    assert.equal(original.summary.autostart, false, moduleId);
    const enabled = await invokeMock('update_instance_autostart', { instanceId, autostart: true });
    assert.deepEqual(enabled, { ...original, summary: { ...original.summary, autostart: true } }, moduleId);
    const input = { id: instanceId, bind_ip: original.summary.bind_ip,
      auto_backup_on_stop: true, backup_retention_count: 12,
      settings_json: original.settings_json, ports: original.ports };
    if (moduleId === 'tabletopsimulator') {
      assert.equal(original.auto_backup_on_stop, false);
      await assert.rejects(
        invokeMock('update_instance_record_if_current', { input, expectedSettingsJson: original.settings_json }),
        /Tabletop Simulator.*Documents/,
      );
      assert.deepEqual(await invokeMock('read_instance_details_from_storage', { instanceId }), enabled);
      input.auto_backup_on_stop = false;
    }
    const policy = await invokeMock('update_instance_record_if_current', { input, expectedSettingsJson: original.settings_json });
    assert.equal(policy.summary.autostart, true, moduleId);
    assert.equal(policy.auto_backup_on_stop, moduleId !== 'tabletopsimulator', moduleId);
    assert.equal(policy.backup_retention_count, 12, moduleId);
    const disabled = await invokeMock('update_instance_autostart', { instanceId, autostart: false });
    assert.deepEqual(disabled, { ...policy, summary: { ...policy.summary, autostart: false } }, moduleId);
  }
});

test('autostart rejects non-booleans before mutation', async () => {
  const instanceId = 'srv-dst-1';
  const before = await invokeMock('read_instance_details_from_storage', { instanceId });
  for (const autostart of [undefined, null, 'false', 0]) {
    await assert.rejects(invokeMock('update_instance_autostart', { instanceId, autostart }), /boolean/);
  }
  assert.deepEqual(await invokeMock('read_instance_details_from_storage', { instanceId }), before);
});
