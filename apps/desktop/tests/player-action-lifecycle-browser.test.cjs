const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("player actions retain request ownership through selection, refresh and instance changes", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "player-action-lifecycle-browser.html" });
  assert.deepEqual(report.browser_errors, []);
  assert.equal(report.checks, 14);
  console.log(`PLAYER_ACTION_LIFECYCLE_BROWSER ${JSON.stringify(report)}`);
});
