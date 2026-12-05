const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("manual player controls stay secondary without discarding an in-progress draft", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "manual-player-actions-browser.html" });
  assert.deepEqual(report.browser_errors, []);
  assert.equal(report.checks, 10);
  console.log(`MANUAL_PLAYER_ACTIONS_BROWSER ${JSON.stringify(report)}`);
});
