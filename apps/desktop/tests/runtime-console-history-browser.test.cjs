const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("runtime console retains live history across polls and recovers after a reset", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "runtime-console-history-browser.html", keyboard: true,
    viewport: { width: 1280, height: 900 }, screenshotPath: process.env.LANGAME_RUNTIME_HISTORY_SCREENSHOT });
  assert.equal(report.scenarios, 32);
  assert.deepEqual(report.blocked_command_states, ["module-unavailable", "instance-stopped", "dispatch-unavailable"]);
  assert.deepEqual(report.browser_errors, []);
  console.log(`RUNTIME_CONSOLE_HISTORY_BROWSER ${JSON.stringify(report)}`);
});
