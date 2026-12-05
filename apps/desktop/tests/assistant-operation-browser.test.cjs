const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("real assistant dialog preserves native focus, exact review text and confirmation lifecycle", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "assistant-operation-browser.html", keyboard: true,
    screenshotPath: process.env.LANGAME_ASSISTANT_SCREENSHOT });
  assert.deepEqual(report.browser_errors, []);
  assert.equal(report.checks, 21);
  console.log(`ASSISTANT_BROWSER ${JSON.stringify(report)}`);
});
