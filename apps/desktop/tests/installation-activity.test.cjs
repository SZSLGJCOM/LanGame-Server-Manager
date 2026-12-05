const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const React = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const { transpileTypeScript } = require("../scripts/typescript_source_tools.cjs");
for (const extension of [".ts", ".tsx"]) {
  require.extensions[extension] = (module, filename) => {
    module._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
  };
}
const { selectActiveInstallationJob, installationJobPercent, completedInstallationJob, installationResultKey } = require("../src/installation-job.ts");
const { InstallationActivity } = require("../src/components/InstallationActivity.tsx");
const { ZH_CN_UI_MESSAGES } = require("../src/i18n-messages-zh-ui.ts");
const { EN_US_EXTRA_MESSAGES } = require("../src/i18n-messages-en-extra.ts");
const job = (changes = {}) => ({ id: "install-game", label: "Install game", kind: "DownloadGame", status: "Running",
  cancellable: true, cancel_requested: false,
  target_id: "game", progress_percent: 12, detail: "Raw diagnostic", output_excerpt: "Console output",
  install_progress: { phase: "downloading", downloaded_bytes: 512 * 1024, total_bytes: 1024 * 1024, percent: 50, elapsed_seconds: 8 }, ...changes });
function render(value, catalog = ZH_CN_UI_MESSAGES, extra = {}) {
  const t = (key, params = {}) => Object.entries(params).reduce((text, [key, value]) => text.replaceAll(`{${key}}`, String(value)), catalog[key] ?? key);
  return renderToStaticMarkup(React.createElement(InstallationActivity, { job: value, name: "Game", locale: "zh-CN", t, ...extra }));
}

test("runtime checks, downloads and actual installs have distinct activity labels", () => {
  const runtime = job({ id: "instance-runtime-environment:instance:attempt", kind: "ValidateGame" });
  for (const [phase, zh, en] of [
    ["queued", "等待检查运行环境", "Waiting to check runtime prerequisites"],
    ["preparing", "正在准备运行环境", "Preparing runtime prerequisites"],
    ["verifying", "正在检查运行环境", "Checking runtime prerequisites"],
    ["downloading", "正在下载", "Downloading"],
    ["installing", "正在安装", "Installing"],
    ["ready", "运行环境已就绪", "Runtime prerequisites are ready"],
  ]) {
    const current = { ...runtime, install_progress: { ...runtime.install_progress, phase } };
    assert.ok(render(current).includes(zh));
    assert.ok(render(current, EN_US_EXTRA_MESSAGES).includes(en));
  }
  assert.equal(installationResultKey({ ...runtime, status: "Completed" }), "installation.runtimeCompleted");
  assert.equal(installationResultKey({ ...runtime, status: "Failed" }), "installation.failed");
  assert.equal(installationResultKey(job({ kind: "ValidateGame", status: "Completed" })), "installation.validated");
});

test("global footer chooses active installation over queued work and excludes unrelated jobs", () => {
  const queued = job({ id: "queued", install_progress: { phase: "queued" } });
  const running = job();
  const unrelated = job({ id: "other", kind: "StartInstance" });
  assert.equal(selectActiveInstallationJob([unrelated, queued, running]), running);
  assert.equal(selectActiveInstallationJob([unrelated, queued]), queued);
  assert.equal(selectActiveInstallationJob([unrelated, job({ status: "Completed" })]), null);
});

test("pre-start Workshop protection appears in the footer and the start operation owns its outcome", () => {
  const cache = job({ id: "instance-workshop-update:server:123", kind: "DownloadWorkshop",
    install_progress: { phase: "verifying", percent: null, elapsed_seconds: 7,
      verification: { stage: "cleaning_recovery_data", completed_bytes: 0, total_bytes: 0, completed_files: 23, total_files: 0 } } });
  const manual = { ...cache, id: "workshop-download:378160973" };
  assert.equal(selectActiveInstallationJob([manual, cache]), cache);
  assert.equal(selectActiveInstallationJob([manual]), null);
  const html = render(cache, EN_US_EXTRA_MESSAGES);
  assert.match(html, /Removing recovery files/);
  assert.match(html, /23 files/);
  assert.doesNotMatch(html, /aria-valuenow=|KB\/s/);
  assert.equal(completedInstallationJob([cache], [{ ...cache, status: "Completed" }]), null);
});

test("the footer offers stop only for controllable work and keeps progress while stopping", () => {
  const normal = render(job(), ZH_CN_UI_MESSAGES, { onStop() {} });
  assert.match(normal, /<button[^>]*class="shell-task-stop"[^>]*aria-label="停止"[^>]*><svg/);
  assert.ok(normal.indexOf('class="shell-task-stop"') > normal.indexOf('class="shell-task-elapsed"'));
  assert.doesNotMatch(normal.replace(/<[^>]*>/g, ""), /停止/);
  const stopping = render(job({ cancel_requested: true }), ZH_CN_UI_MESSAGES, { onStop() {} });
  assert.match(stopping, /<button[^>]*disabled=""[^>]*aria-label="停止中…"[^>]*aria-busy="true"/);
  assert.match(stopping, /role="progressbar"/);
  assert.doesNotMatch(render(job({ cancellable: false }), ZH_CN_UI_MESSAGES, { onStop() {} }), /<button/);
  assert.doesNotMatch(render(job({ status: "Cancelled" }), ZH_CN_UI_MESSAGES, { onStop() {} }), /<button|role="progressbar"/);
});

test("preparation shows the actual Steam connection or configuration step without invented progress", () => {
  for (const [detail, expected] of [
    ["Connecting anonymously to Steam Public...", "正在连接 Steam"],
    ["[2026-09-20 15:57:53] Loading Steam API...", "正在初始化 Steam"],
    ["[2026-09-20 15:37:16] Waiting for client config...", "正在获取 Steam 配置"],
    ["Waiting for user info...", "正在获取账户信息"],
    ["[2026-09-20 15:58:34] app_update 2857200", "正在获取游戏信息"],
    ["Update state (0x11) preallocating, progress: 0.00 (0 / 100)", "正在分配磁盘空间"],
    ["SteamCMD: Checking SteamCMD updates...", "正在检查 SteamCMD"],
    ["SteamCMD reported missing configuration. Retrying once...", "正在重试安装"],
  ]) {
    const html = render(job({ detail, install_progress: { phase: "preparing", percent: null } }));
    assert.match(html.replace(/<[^>]*>/g, ""), new RegExp(expected));
    assert.doesNotMatch(html, /aria-valuenow=|aria-label="下载速度:/);
  }
});

test("real download progress appears in the shared footer with concise text and diagnostics on hover", () => {
  const html = render(job());
  assert.match(html, /class="shell-task-activity is-active"/);
  assert.match(html, /role="progressbar"[^>]*aria-valuenow="50"/);
  assert.match(html, /512 KB \/ 1 MB/);
  assert.match(html, /aria-label="下载速度: —"/);
  assert.match(html.replace(/<[^>]*>/g, ""), /Game：正在下载/);
  assert.doesNotMatch(html.replace(/<[^>]*>/g, ""), /Raw diagnostic|Console output/);
  assert.match(render(job(), EN_US_EXTRA_MESSAGES), /Game: Downloading/);
});

test("retry context remains visible through later connection and download steps", () => {
  const waiting = job({ detail: "Retry 1: [2026-09-20 15:58:33] Waiting for client config...", install_progress: { phase: "preparing", percent: null } });
  assert.match(render(waiting).replace(/<[^>]*>/g, ""), /重试 1 · 正在获取 Steam 配置/);
  const downloading = job({ detail: "Retry 1: Update state (0x61) downloading, progress: 50.0 (512 / 1024)" });
  assert.match(render(downloading).replace(/<[^>]*>/g, ""), /重试 1 · 正在下载/);
  assert.match(render(downloading), /aria-valuenow="50"/);
  assert.match(render(waiting, EN_US_EXTRA_MESSAGES).replace(/<[^>]*>/g, ""), /Retry 1 · Fetching Steam configuration/);
});

test("unknown stages never use the old estimated job percentage and validation never claims a network speed", () => {
  for (const progress of [null, { phase: "preparing", percent: null }, { phase: "downloading", total_bytes: null, percent: null }]) {
    const value = job({ install_progress: progress });
    assert.equal(installationJobPercent(value), null);
    assert.doesNotMatch(render(value), /aria-valuenow=/);
  }
  const html = render(job({ install_progress: { phase: "verifying", percent: 72, downloaded_bytes: 1000, total_bytes: 2000, elapsed_seconds: 12 } }));
  assert.match(html, /aria-valuenow="72"/);
  assert.doesNotMatch(html, /aria-label="下载速度:|KB\/s|1 KB \/ 2 KB/);
});

test("verification labels distinguish Steam work from manager checks", () => {
  for (const [detail, expected, english] of [
    ["Update state (0x81) verifying update, progress: 50.0 (50 / 100)", "Steam 正在校验文件", "Steam is verifying files"],
    ["Success! App '728470' fully installed.", "正在确认 Steam 安装结果", "Confirming Steam installation"],
    ["Completing Steam shared dependencies for AppID 728470: [228980]", "正在补齐 Steam 运行依赖", "Completing Steam runtime dependencies"],
    ["Verifying installed server files...", "正在检查服务器程序", "Checking server program"],
    ["Recording the original server package inventory...", "正在记录原版程序清单", "Recording original program inventory"],
    ["SteamCMD: Verifying installation...", "正在验证 SteamCMD", "Verifying SteamCMD"],
  ]) {
    const value = job({ detail, install_progress: { phase: "verifying", percent: null } });
    assert.ok(render(value).replace(/<[^>]*>/g, "").includes(expected));
    assert.ok(render(value, EN_US_EXTRA_MESSAGES).replace(/<[^>]*>/g, "").includes(english));
  }
});

test("manager verification reports measured local bytes and files without download speed", () => {
  for (const [stage, expected, english] of [
    ["steam_files", "正在核验原版文件", "Verifying original Steam files"],
    ["package_files", "正在复核程序文件", "Checking program files"],
    ["preserving_data", "正在保护服务器数据", "Preserving server data"],
    ["restoring_data", "正在恢复服务器数据", "Restoring server data"],
  ]) {
    const value = job({ install_progress: { phase: "verifying", percent: 25, elapsed_seconds: 18,
      downloaded_bytes: null, total_bytes: null,
      verification: { stage, completed_bytes: 512 * 1024, total_bytes: 2 * 1024 * 1024, completed_files: 3, total_files: 12 } } });
    const html = render(value);
    assert.ok(html.replace(/<[^>]*>/g, "").includes(expected));
    assert.match(html, /512 KB \/ 2 MB · 3 \/ 12 个文件/);
    assert.match(html, /aria-valuenow="25"/);
    assert.doesNotMatch(html, /aria-label="下载速度:|KB\/s/);
    const en = render(value, EN_US_EXTRA_MESSAGES);
    assert.ok(en.replace(/<[^>]*>/g, "").includes(english));
    assert.match(en, /512 KB \/ 2 MB · 3 \/ 12 files/);
  }
});

test("server data work shows measured bytes and files before its total is known", () => {
  for (const [stage, files, english] of [["preserving_data", 0, "Preserving server data"], ["restoring_data", 1, "Restoring server data"]]) {
    const value = job({ install_progress: { phase: "verifying", percent: 100,
      downloaded_bytes: null, total_bytes: null,
      verification: { stage, completed_bytes: 512 * 1024, total_bytes: 0, completed_files: files, total_files: 0 } } });
    const html = render(value, EN_US_EXTRA_MESSAGES);
    assert.ok(html.includes(english));
    assert.match(html, /512 KB/);
    if (files) assert.match(html, /512 KB · 1 file</);
    assert.doesNotMatch(html, /aria-valuenow=|100%|\/ 0|KB\/s/);
    assert.equal(installationJobPercent(value), null);
  }
});

test("rechecking the same server files changes the activity label when progress starts again", () => {
  for (const [stage, done, english, chinese] of [
    ["checking_recovery_data", 8, "Checking recovery copy", "正在校验恢复副本"],
    ["checking_source_data", 0, "Rechecking source files", "正在复核源文件"],
    ["checking_restored_data", 0, "Checking restored files", "正在校验恢复后的文件"],
  ]) {
    const percent = done / 8 * 100;
    const value = job({ install_progress: { phase: "verifying", percent, elapsed_seconds: 20,
      verification: { stage, completed_bytes: done * 1024, total_bytes: 8192, completed_files: done, total_files: 8 } } });
    for (const [catalog, expected] of [[EN_US_EXTRA_MESSAGES, english], [ZH_CN_UI_MESSAGES, chinese]]) {
      const html = render(value, catalog);
      assert.ok(html.replace(/<[^>]*>/g, "").includes(expected));
      assert.ok(html.includes(`aria-valuenow="${percent}"`));
    }
  }
});

test("saving inventory remains a distinct unmeasured step until the operation completes", () => {
  const value = job({ install_progress: { phase: "verifying", percent: 100, elapsed_seconds: 20,
    downloaded_bytes: null, total_bytes: null,
    verification: { stage: "recording_baseline", completed_bytes: 2 * 1024 * 1024, total_bytes: 2 * 1024 * 1024,
      completed_files: 12, total_files: 12 } } });
  const html = render(value);
  assert.match(html.replace(/<[^>]*>/g, ""), /正在保存程序清单/);
  assert.match(html, /12 \/ 12 个文件/);
  assert.doesNotMatch(html, /aria-valuenow=|2 MB \/ 2 MB|安装已完成|aria-label="下载速度:/);
  assert.equal(installationJobPercent(value), null);
  assert.match(render(value, EN_US_EXTRA_MESSAGES).replace(/<[^>]*>/g, ""), /Saving program inventory/);
});

test("official verification waits for known totals without displaying zero of zero files", () => {
  const value = job({ install_progress: { phase: "verifying", percent: null, elapsed_seconds: 20,
    downloaded_bytes: null, total_bytes: null,
    verification: { stage: "steam_files", completed_bytes: 0, total_bytes: 0, completed_files: 0, total_files: 0 } } });
  const html = render(value);
  assert.match(html.replace(/<[^>]*>/g, ""), /正在核验原版文件/);
  assert.match(html, /shell-task-meter is-indeterminate/);
  assert.doesNotMatch(html, /aria-valuenow=|0 \/ 0|个文件|aria-label="下载速度:/);
  assert.equal(installationJobPercent(value), null);
  assert.doesNotMatch(render(value, EN_US_EXTRA_MESSAGES), /0 \/ 0 files/);
});

test("verification counters cannot leak into download state or render invalid measurements", () => {
  const verification = { stage: "package_files", completed_bytes: 2048, total_bytes: 1024, completed_files: -1, total_files: 4 };
  const verifying = render(job({ install_progress: { phase: "verifying", percent: null, verification } }));
  assert.doesNotMatch(verifying, /2 KB \/ 1 KB|-1 \/ 4/);
  const downloading = render(job({ install_progress: { phase: "downloading", percent: 50, downloaded_bytes: 512,
    total_bytes: 1024, verification: { ...verification, completed_bytes: 512, completed_files: 2 } } }));
  assert.match(downloading, /0.5 KB \/ 1 KB/);
  assert.doesNotMatch(downloading.replace(/<[^>]*>/g, ""), /复核|个文件/);
});

test("recovered installations report their terminal result exactly on the active-to-terminal transition", () => {
  const previous = job();
  for (const status of ["Completed", "Failed", "Cancelled"]) {
    const terminal = job({ status });
    assert.equal(completedInstallationJob([previous], [terminal]), terminal);
    assert.equal(completedInstallationJob([terminal], [terminal]), null);
  }
  assert.equal(completedInstallationJob([previous], [job({ id: "another", status: "Completed" })]), null);
});

test("installation progress has one global footer surface and no cover banner", () => {
  const catalog = fs.readFileSync(require.resolve("../src/views/library/LibraryCatalogPage.tsx"), "utf8");
  assert.doesNotMatch(catalog, /library-job-banner|activeJob/);
  const shell = fs.readFileSync(require.resolve("../src/components/AppShell.tsx"), "utf8");
  assert.match(shell, /<footer[\s\S]*<InstallationActivity[\s\S]*<\/footer>/);
});
