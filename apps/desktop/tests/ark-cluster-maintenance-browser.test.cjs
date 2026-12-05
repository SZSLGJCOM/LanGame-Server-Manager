const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("ARK maintenance preserves explicit recovery scope, operation ownership and cleanup warnings", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "ark-cluster-maintenance-browser.html",
    viewport: { width: 1560, height: 900 }, screenshotPath: process.env.LANGAME_ARK_MAINTENANCE_SCREENSHOT });
  assert.equal(report.checks, 11);
  assert.deepEqual(report.browser_errors, []);
  console.log(`ARK_MAINTENANCE_BROWSER ${JSON.stringify(report)}`);
});
