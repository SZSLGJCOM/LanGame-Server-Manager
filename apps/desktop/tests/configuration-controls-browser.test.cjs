const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("configuration navigation separates selection from disclosure and editor controls share dimensions", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "configuration-controls-browser.html",
    viewport: { width: 1560, height: 1000 }, screenshotPath: process.env.LANGAME_CONTROL_SCREENSHOT });
  console.log(`CONFIGURATION_CONTROLS_BROWSER ${JSON.stringify(report)}`);
  assert.deepEqual(report.selections, ["world", "rules"], "Disclosure must not change the selected category");
  assert.equal(report.measurements.length, 19);
  assert.deepEqual(report.browser_errors, []);
  assert.deepEqual(report.violations, []);
});
