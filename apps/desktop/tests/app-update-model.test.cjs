const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const Module = require("node:module");
const { transpileTypeScript } = require("../scripts/typescript_source_tools.cjs");

const modelPath = path.resolve(__dirname, "..", "src", "app-update-model.ts");
const loaded = new Module(modelPath, module);
loaded._compile(transpileTypeScript(fs.readFileSync(modelPath, "utf8"), modelPath), modelPath);
const { appUpdateReleaseUrl, appUpdateStateFromCheck } = loaded.exports;

test("manual update downloads open the discovered version's official release page", () => {
  assert.equal(appUpdateReleaseUrl("0.2.0"),
    "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/tag/v0.2.0");
  for (const version of [undefined, null, "", "0.2.0\n", "v0.2.0", "01.2.0", "0.2.0-beta.1",
    "../latest", "0.2.0?redirect=example.org", "https://example.org", "9".repeat(65) + ".0.0"]) {
    assert.equal(appUpdateReleaseUrl(version), null, `Unexpected download link for ${String(version)}`);
  }
});

test("update checks use the host version and begin with an empty transfer", () => {
  const available = appUpdateStateFromCheck({
    status: "available", update: { version: "0.3.0", currentVersion: "0.2.0" }
  });
  assert.equal(available.currentVersion, "0.2.0");
  assert.equal(available.availableVersion, "0.3.0");
  assert.equal(available.contentLength, null);
  assert.equal(available.downloadedBytes, 0);
  assert.equal(available.downloadPercent, 0);
  assert.equal(available.error, null);
  const current = appUpdateStateFromCheck({ status: "current", current_version: "0.3.0" });
  assert.equal(current.currentVersion, "0.3.0");
  assert.equal(current.availableVersion, null);
});
