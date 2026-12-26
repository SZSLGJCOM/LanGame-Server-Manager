const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");
const { runBrowserFixture } = require("./helpers/runtime-browser-process.cjs");
const workspaceModules = ["ConfigurationWorkspace", "ModWorkbench", "PlayerCenterWorkbench", "GMToolsWorkbench", "ServerMaintenanceWorkspace"];

// Bundled Vite requests use opaque route IDs. Observe the workspace factories
// in each delivered patch, including the separate retry entry.
function workspaceEntries(code) {
  const entries = [];
  const factories = /\.registerFactory\("src\/views\/(?:settings|servers)\/(\w+)\.tsx(\?module-retry)?"/g;
  for (const [, name, retry] of code.matchAll(factories)) {
    if (workspaceModules.includes(name)) entries.push(name + (retry ?? ""));
  }
  return entries;
}

for (const viewport of [{ width: 1560, height: 900 }, { width: 960, height: 600 }]) {
  test(`server detail navigation survives instance and archive card changes at ${viewport.width}x${viewport.height}`, { timeout: 90000 }, async () => {
    let failedModRequest = false;
    const workspaceRequests = [];
    const report = await runBrowserFixture({ fixturePath: "server-detail-navigation-browser.html", viewport, bundleWithMiddleware: true,
      fixtureMiddleware(request, response, next) {
        const url = new URL(request.url, "http://fixture.local");
        if (url.pathname === "/__workspace_requests") {
          response.writeHead(200, { "Content-Type": "application/json" });
          response.end(JSON.stringify(workspaceRequests));
          return;
        }
        if (url.pathname === "/__rolldown_hmr_patch.js") {
          const end = response.end.bind(response);
          response.end = (body, ...args) => {
            if (response.statusCode === 200) {
              const entries = workspaceEntries(body.toString());
              workspaceRequests.push(...entries);
              if (!failedModRequest && entries.includes("ModWorkbench")) {
                failedModRequest = true;
                response.writeHead(503, { "Content-Type": "text/plain" });
                return end("Simulated unavailable workspace chunk");
              }
            }
            return end(body, ...args);
          };
        }
        next();
      },
      screenshotPath: process.env.LANGAME_DETAIL_NAVIGATION_SCREENSHOT_DIR
        ? path.join(process.env.LANGAME_DETAIL_NAVIGATION_SCREENSHOT_DIR, `server-detail-navigation-${viewport.width}x${viewport.height}.png`) : undefined });
    assert.equal(failedModRequest, true, "The real lazy module request must exercise load failure recovery");
    assert.equal(report.deferred_loading_verified, true);
    assert.equal(report.asa_platform_navigation_verified, true);
    assert.equal(report.asa_platform_target_consumed, true);
    assert.equal(report.asa_archive_read_only, true);
    assert.equal(report.instance_maintenance_navigation_verified, true);
    assert.equal(report.preview_failure_maintenance_verified, true);
    for (const name of workspaceModules) {
      assert.ok(workspaceRequests.includes(name),
        `${name} must load through its real lazy request instead of being included in the initial bundle`);
    }
    assert.deepEqual(report.normal_tabs, ["runtime", "settings", "mods", "players", "maintenance", "gm"]);
    assert.deepEqual(report.archive_tabs, ["runtime", "settings", "mods", "players", "maintenance"]);
    assert.ok(report.checks >= 45, "Loading, cross-game fallback and independent mode memory must be verified");
    assert.deepEqual(report.browser_errors, []);
    assert.deepEqual(report.unexpected_writes, []);
    console.log(`SERVER_DETAIL_NAVIGATION_BROWSER ${JSON.stringify({ viewport, checks: report.checks, status: report.status })}`);
  });
}
