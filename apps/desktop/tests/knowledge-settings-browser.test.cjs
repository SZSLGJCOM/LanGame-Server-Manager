const assert = require("node:assert/strict");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");

test("knowledge settings fold diagnostics, distinguish restricted sources and preserve update lifecycle", { timeout: 90000 }, async () => {
  const report = await runBrowserFixture({ fixturePath: "knowledge-settings-browser.html", keyboard: true, screenshotPath: process.env.LANGAME_KNOWLEDGE_SCREENSHOT });
  assert.deepEqual(report.browser_errors, []);
  assert.equal(report.checks, 15);
  console.log(`KNOWLEDGE_BROWSER ${JSON.stringify(report)}`);
});
