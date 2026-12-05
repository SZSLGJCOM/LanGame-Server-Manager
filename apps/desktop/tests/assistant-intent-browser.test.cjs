const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("real assistant composer accepts natural-language tasks and clarification without manual policy controls", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "assistant-intent-browser.html",
    screenshotPath: process.env.LANGAME_ASSISTANT_INTENT_SCREENSHOT });
  assert.deepEqual(report.browser_errors, []);
  assert.equal(report.checks, 18);
  console.log(`ASSISTANT_INTENT_BROWSER ${JSON.stringify(report)}`);
});
