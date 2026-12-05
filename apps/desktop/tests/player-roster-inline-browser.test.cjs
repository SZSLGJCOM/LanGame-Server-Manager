const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("roster actions confirm beside their buttons and native Enter never bypasses review", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "player-roster-inline-browser.html", keyboard: true,
    screenshotPath: process.env.LANGAME_ROSTER_SCREENSHOT });
  assert.deepEqual(report.browser_errors, []);
  assert.equal(report.checks, 17);
  console.log(`ROSTER_INLINE_BROWSER ${JSON.stringify(report)}`);
});
