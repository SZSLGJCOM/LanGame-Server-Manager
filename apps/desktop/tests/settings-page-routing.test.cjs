const assert = require("node:assert/strict");
const childProcess = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
require("./helpers/register-configuration-imports.cjs");

const root = path.resolve(__dirname, "..", "..", "..");
const modulesDir = path.join(root, "modules");
const { listSettingsModuleIds } = require("../src/views/settings/module-registry.ts");

function readBundledModuleIds() {
  return fs.readdirSync(modulesDir)
    .filter((moduleId) =>
      fs.existsSync(path.join(modulesDir, moduleId, "module.toml")) &&
      fs.existsSync(path.join(modulesDir, moduleId, "schema.json"))
    )
    .sort();
}

test("all bundled games resolve through the unified Configuration registry", () => {
  const bundledModuleIds = readBundledModuleIds();
  const auditModuleIds = JSON.parse(childProcess.execFileSync(
    process.execPath,
    [path.join(root, "scripts", "read_settings_module_ids.cjs")],
    { cwd: root, encoding: "utf8" }
  ));
  assert.deepEqual(listSettingsModuleIds(), bundledModuleIds);
  assert.deepEqual(auditModuleIds, bundledModuleIds);
});
