const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

for (const viewport of [{ width: 1560, height: 900 }, { width: 960, height: 600 }]) {
  test(`SCUM wipe switches require explicit safe maintenance saves at ${viewport.width}×${viewport.height}`, { timeout: 90000 }, async () => {
    const report = await runBrowserFixture({
      fixturePath: "scum-wipe-workspace-browser.html", viewport, fixtureCleanup: true,
      contentSecurityPolicy: "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; connect-src 'self'",
      screenshotPath: process.env.LANGAME_CONFIGURATION_REVIEW_DIR
        ? path.join(process.env.LANGAME_CONFIGURATION_REVIEW_DIR, `scum-wipe-${viewport.width}x${viewport.height}.png`) : undefined
    });
    assert.equal(report.cases.length, 6);
    assert.deepEqual(report.browser_errors, []);
    console.log(`SCUM_WIPE_WORKSPACE_BROWSER ${JSON.stringify(report)}`);
  });
}
