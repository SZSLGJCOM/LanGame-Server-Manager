import React, { act } from "react";
import { createRoot } from "react-dom/client";
import { bootstrapApp, readInstanceDetails, readModuleDetails } from "../../src/api";
import { I18nProvider, useI18n, type LocaleCode } from "../../src/i18n";
import { ProgramUpdatePolicyEditor } from "../../src/views/servers/ProgramUpdatePolicyEditor";
import type { ProgramUpdatePolicy } from "../../src/views/servers/program-update-policy";
import { InstanceSettingsSaveProvider, useInstanceSettingsSaveCoordinator } from "../../src/views/settings/InstanceSettingsSaveContext";
import type { InstanceSettingsSaveCoordinator } from "../../src/views/settings/instance-settings-save-coordinator";
import type { InstanceDetails, ModuleDetails, UpdateInstanceInput } from "../../src/types";
import "../../src/app.css";
import "../../src/views/servers/instance-themes.css";
import "../../src/views/servers/workbench.css";

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
localStorage.setItem("langame.locale", "zh-CN");
document.documentElement.dataset.theme = "dark";
const errors: string[] = [];
addEventListener("error", (event) => errors.push(event.message));
addEventListener("unhandledrejection", (event) => errors.push(String(event.reason)));
const originalError = console.error;
console.error = (...args) => { errors.push(args.map(String).join(" ")); originalError(...args); };
const nonce = new URLSearchParams(location.search).get("nonce");
const fixture = document.getElementById("fixture")!;
let root = createRoot(fixture);
let details: InstanceDetails;
let moduleDetails: ModuleDetails | null;
let coordinator: InstanceSettingsSaveCoordinator;
let switchLocale: (locale: LocaleCode) => void;
let readOnly = false;
let checks = 0;
let attempts = 0;
const writes: UpdateInstanceInput[] = [];
let saveFailure: string | null = null;
let waitForSave: Promise<void> | null = null;
let noReadback = false;
const storageKey = `program-policy-fixture-${nonce}`;
function check(value: unknown, message: string): asserts value { if (!value) throw new Error(message); }
function select<T extends Element>(selector: string): T {
  const value = fixture.querySelector<T>(selector); check(value, `Missing ${selector}`); return value;
}
function View() {
  const { t, setLocale } = useI18n();
  switchLocale = setLocale;
  coordinator = useInstanceSettingsSaveCoordinator();
  return <div className="runtime-policies__grid"><ProgramUpdatePolicyEditor details={details} moduleDetails={moduleDetails} t={t} readOnly={readOnly}
    onSaveSettings={async (input, options) => {
      attempts++;
      check(options?.expectedSettingsJson === details.settings_json, "Save lost compare-and-swap baseline");
      check(options?.throwOnError === true, "Save would hide persistence failures");
      if (saveFailure) throw new Error(saveFailure);
      if (waitForSave) await waitForSave;
      if (noReadback) return undefined;
      writes.push(input);
      localStorage.setItem(storageKey, input.settings_json);
      details = { ...details, settings_json: input.settings_json };
      return details;
    }} /></div>;
}
async function render() {
  await act(async () => root.render(<I18nProvider><InstanceSettingsSaveProvider><View /></InstanceSettingsSaveProvider></I18nProvider>));
}
type Scope = "program" | "mod";
function control(scope: Scope) {
  return select<HTMLSelectElement>(`.server-${scope}-policy select`);
}
async function open(scope: Scope) {
  const button = select<HTMLButtonElement>(`.server-${scope}-policy .maintenance-chip__summary`);
  if (button.getAttribute("aria-expanded") === "true") return;
  await act(async () => {
    button.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    button.click();
  });
}
async function change(value: ProgramUpdatePolicy, scope: Scope = "program") {
  await act(async () => {
    const input = control(scope);
    input.value = value;
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
}
async function save(scope: Scope = "program") {
  await act(async () => select<HTMLFormElement>(`.server-${scope}-policy form`).requestSubmit());
}
async function discard(scope: Scope = "program") {
  await act(async () => select<HTMLButtonElement>(`.server-${scope}-policy button.ghost-button`).click());
}
async function waitFor(ready: () => boolean) {
  const deadline = performance.now() + 5000;
  while (!ready()) {
    check(performance.now() < deadline, "Policy editor did not settle");
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); });
  }
}
async function run() {
  await Promise.all([import("../../src/i18n-messages"), import("../../src/i18n-messages-zh-cn")]);
  const bootstrap = await bootstrapApp({ includeSystemSnapshot: false });
  const instance = bootstrap.state.instances.find((item) => item.module_id === "dontstarve");
  check(instance, "Isolated catalog fixture missing");
  const source = await readInstanceDetails(instance.id);
  const supportedModule = await readModuleDetails(instance.module_id);
  moduleDetails = supportedModule;
  details = { ...source, summary: { ...source.summary, status: "Stopped", active_process_count: 0 }, active_run: null,
    settings_json: '{"server_name":"Keep this world","mods":["123"]}' };
  await render(); await waitFor(() => Boolean(fixture.querySelector("select")));
  // The editor is a settings chip; open its popover to reach the controls.
  await act(async () => select<HTMLButtonElement>(".maintenance-chip__summary").click());
  check(control("program").value === "automatic" && control("mod").value === "automatic", "Existing instance did not default both policies to automatic");
  check(select<HTMLButtonElement>("button[type=submit]").disabled, "Unchanged policy can be submitted");
  check(select(".server-program-policy").textContent?.includes("启动前检查服务端版本")
    && select(".server-mod-policy").textContent?.includes("文件大小和修改时间"), "Automatic behavior is unclear"); checks++;

  await change("pinned");
  check(fixture.textContent?.includes("任一实例"), "Shared version protection is not explained");
  const hintId = select("label .maintenance-help").getAttribute("aria-describedby");
  check(hintId && document.getElementById(hintId)?.textContent?.includes("固定服务端版本"), "Policy has no accessible explanation");
  await act(async () => select<HTMLSelectElement>("select").focus());
  await act(async () => {
    const response = await fetch(`/__reliability_key/${nonce}/Tab`, { method: "POST" });
    check(response.ok, "Native Tab dispatch failed");
  });
  check(document.activeElement === select("button.ghost-button"), "Keyboard focus does not reach discard control"); checks++;

  saveFailure = "fixture write rejected";
  await save();
  check(fixture.textContent?.includes("fixture write rejected"), "Save failure was hidden");
  check(select<HTMLSelectElement>("select").value === "pinned" && writes.length === 0, "Failed save lost the draft or fabricated success");
  let failedBarrier = false;
  try { await coordinator.flush(instance.id); } catch { failedBarrier = true; }
  check(failedBarrier, "Startup barrier ignored the failed policy write"); checks++;

  saveFailure = null;
  details = { ...details, settings_json: '{"server_name":"Concurrent name","mods":["123"],"backup":{"retention":9}}' };
  await render(); await save();
  check(writes.length === 1, "Retry did not persist exactly once");
  const saved = JSON.parse(writes[0].settings_json);
  check(saved.program_update.policy === "pinned" && saved.server_name === "Concurrent name"
    && saved.backup.retention === 9 && saved.mods[0] === "123", "Policy overwrote unrelated settings");
  check(JSON.stringify(writes[0].ports) === JSON.stringify(source.ports)
    && writes[0].auto_backup_on_stop === source.auto_backup_on_stop, "Policy changed network or backup fields");
  await coordinator.flush(instance.id); checks++;

  await act(async () => root.unmount());
  root = createRoot(fixture);
  details = { ...details, settings_json: localStorage.getItem(storageKey)! };
  await render(); await waitFor(() => Boolean(fixture.querySelector("select")));
  // The editor is a settings chip; open its popover to reach the controls.
  await act(async () => select<HTMLButtonElement>(".maintenance-chip__summary").click());
  check(select<HTMLSelectElement>("select").value === "pinned", "Remount did not read the saved pin"); checks++;

  await change("automatic");
  saveFailure = "settings changed while this edit was pending";
  await save();
  check(fixture.textContent?.includes("更新策略已被其他操作修改"), "Concurrent write conflict was not explained");
  check(select<HTMLSelectElement>("select").value === "automatic" && writes.length === 1, "Conflict discarded draft or persisted a stale write");
  saveFailure = null; await discard();
  check(select<HTMLSelectElement>("select").value === "pinned", "Discard did not restore saved policy");
  await coordinator.flush(instance.id); checks++;

  await change("automatic");
  let release: (() => void) | undefined;
  waitForSave = new Promise<void>((resolve) => { release = resolve; });
  const priorAttempts = attempts;
  await save(); await save();
  check(attempts === priorAttempts + 1 && control("program").disabled && control("mod").disabled, "Pending save did not exclude competing writes");
  let flushed = false;
  const flush = coordinator.flush(instance.id).then(() => { flushed = true; });
  await Promise.resolve(); check(!flushed, "Start barrier completed before the write");
  await act(async () => { release?.(); await flush; });
  waitForSave = null;
  await waitFor(() => !select<HTMLSelectElement>("select").disabled);
  check(writes.length === 2 && flushed, "Pending save did not settle"); checks++;

  await change("pinned"); noReadback = true; await save();
  check(fixture.textContent?.includes("未能确认更新策略已保存"), "Missing saved result was reported as success");
  noReadback = false; await discard(); checks++;

  details = { ...details, summary: { ...details.summary, status: "Running", active_process_count: 1 } };
  await render();
  check(select<HTMLSelectElement>("select").disabled && fixture.textContent?.includes("先停止实例"), "Running instance policy is editable");
  details = { ...details, summary: { ...details.summary, status: "Starting", active_process_count: 0 } };
  await render(); check(select<HTMLSelectElement>("select").disabled, "Starting instance policy is editable"); checks++;

  details = { ...details, summary: { ...details.summary, status: "Error", active_process_count: 0 }, active_run: null };
  await render();
  check(!select<HTMLSelectElement>("select").disabled, "Idle error state blocks recovery by changing the update policy");
  await change("pinned"); await save();
  check(writes.length === 3 && JSON.parse(writes[2].settings_json).program_update.policy === "pinned",
    "Idle error instance could not persist its recovery policy"); checks++;
  await change("automatic");
  const beforeActiveError = attempts;
  details = { ...details, summary: { ...details.summary, active_process_count: 1 } };
  await render(); await save();
  check(select<HTMLSelectElement>("select").disabled && attempts === beforeActiveError,
    "Error status with an active process allowed a policy write");
  details = { ...details, summary: { ...details.summary, active_process_count: 0 }, active_run: { run_id: 999 } };
  await render(); await save();
  check(select<HTMLSelectElement>("select").disabled && attempts === beforeActiveError,
    "Error status with an active run allowed a policy write");
  await discard(); checks++;

  details = { ...details, summary: { ...details.summary, status: "Stopped", active_process_count: 0 }, active_run: null };
  readOnly = true; await render();
  check(select<HTMLSelectElement>("select").disabled && !fixture.querySelector("button[type=submit]"), "Archived policy is writable");
  readOnly = false; checks++;

  moduleDetails = { ...supportedModule, install: { ...supportedModule.install!, download_url_windows: "https://example.invalid/server.zip" } };
  await render();
  check(!fixture.querySelector(".server-program-policy select") && fixture.textContent?.includes("此安装源需手动维护")
    && !control("mod").disabled, "Unverified server source must expose only its supported Mod policy");
  for (const moduleId of ["rimworld", "terraria"]) {
    moduleDetails = await readModuleDetails(moduleId);
    details = { ...details, summary: { ...details.summary, module_id: moduleId } };
    await render();
    check(moduleDetails.install?.download_integrity_windows && !select<HTMLSelectElement>("select").disabled,
      `${moduleId} official archive cannot change its update policy`);
    check(Boolean(fixture.querySelector(".server-mod-policy")) === (moduleId === "terraria"),
      `${moduleId} Mod policy does not match its server-side Workshop support`);
    const policy = select<HTMLSelectElement>("select").value === "pinned" ? "automatic" : "pinned";
    await change(policy); await save();
    check(JSON.parse(details.settings_json).program_update.policy === policy
      && JSON.parse(details.settings_json).server_name === "Concurrent name",
      `${moduleId} archive policy did not persist or changed game settings`); checks++;
  }
  details = { ...details, summary: { ...details.summary, module_id: source.summary.module_id } };
  moduleDetails = null; await render();
  check(fixture.textContent?.includes("正在读取安装源"), "Loading source is not represented"); checks++;

  moduleDetails = supportedModule;
  await render(); await change("fast");
  check(select(".server-program-policy").textContent?.includes("优先使用已安装的服务端程序"), "Fast startup does not explain which content it reuses");
  await save();
  details = { ...details, settings_json: localStorage.getItem(storageKey)! };
  await render();
  check(JSON.parse(details.settings_json).program_update.policy === "fast" && control("program").value === "fast"
    && JSON.parse(details.settings_json).mod_update.policy === "automatic" && control("mod").value === "automatic",
    "Changing the server to fast startup also changed the Mod policy"); checks++;

  await open("mod"); await change("fast", "mod");
  details = { ...details, settings_json: JSON.stringify({ ...JSON.parse(details.settings_json), program_update: { policy: "automatic" } }) };
  await render(); await save("mod");
  check(control("program").value === "automatic" && control("mod").value === "fast"
    && JSON.parse(details.settings_json).program_update.policy === "automatic"
    && JSON.parse(details.settings_json).mod_update.policy === "fast", "A Mod-only save overwrote a concurrent server setting"); checks++;

  details = { ...details, settings_json: '{"program_update":{"policy":"fast"},"workshop_file_ids":"123"}' };
  await render();
  check(control("program").value === "fast" && control("mod").value === "fast", "Legacy fast startup lost its Mod behavior");
  // The parent still supplies the legacy snapshot during both saves. Each chip must pick up the other's confirmed write.
  await open("program"); await change("automatic"); await save();
  check(control("program").value === "automatic" && control("mod").value === "fast", "Editing a legacy server changed its effective Mod policy");
  await open("mod"); await change("automatic", "mod"); await save("mod");
  const split = JSON.parse(details.settings_json);
  check(split.program_update.policy === "automatic" && split.mod_update.policy === "automatic"
    && split.workshop_file_ids === "123", "Switching editors reused a stale snapshot"); checks++;

  await change("fast", "mod"); saveFailure = "fixture Mod write rejected"; await save("mod"); saveFailure = null;
  await open("program"); await change("pinned"); await save();
  let modFailureRetained = false;
  try { await coordinator.flush(instance.id); } catch { modFailureRetained = true; }
  check(modFailureRetained, "A successful server save cleared a failed Mod write from the startup barrier");
  await open("mod"); await discard("mod"); await coordinator.flush(instance.id); checks++;

  for (const settings_json of ['{"program_update":{"policy":"unrecognized"}}', '{"program_update":{"polciy":"pinned"}}',
    '{"mod_update":{"policy":"pinned"}}', '{"mod_update":null}']) {
    details = { ...details, settings_json };
    await render();
    check(control("program").value === "" && control("program").disabled && control("mod").value === "" && control("mod").disabled,
      "Malformed persisted policy silently enabled updates");
  }
  details = { ...details, settings_json: localStorage.getItem(storageKey)! };
  await render(); checks++;

  for (const locale of ["zh-CN", "en-US"] as const) {
    await act(async () => switchLocale(locale));
    await waitFor(() => Boolean(fixture.querySelector(".server-mod-policy")) && fixture.textContent!.includes(
      locale === "zh-CN" ? "Mod 更新策略" : "Mod update policy"));
    fixture.style.width = "640px"; await render();
    const programChip = select(".server-program-policy .maintenance-chip__summary");
    const modChip = select(".server-mod-policy .maintenance-chip__summary");
    const wideServer = programChip.getBoundingClientRect(), wideMod = modChip.getBoundingClientRect();
    check(Math.abs(wideServer.top - wideMod.top) < 1 && wideServer.right <= wideMod.left, "Update policy controls are not side by side");
    fixture.style.width = "320px"; await render(); await open("mod");
    const narrowServer = programChip.getBoundingClientRect(), narrowMod = modChip.getBoundingClientRect();
    check(narrowServer.bottom <= narrowMod.top && Math.abs(narrowServer.left - narrowMod.left) < 1, "Narrow controls do not stack in reading order");
    const box = control("mod").getBoundingClientRect();
    check(box.width > 100 && box.left >= fixture.getBoundingClientRect().left - 1 && box.right <= fixture.getBoundingClientRect().right + 1
      && fixture.scrollWidth <= fixture.clientWidth + 1, "Narrow Mod editor is clipped");
  }
  fixture.style.width = "640px";
  fixture.dir = "rtl";
  await render();
  const mirroredServer = select(".server-program-policy").getBoundingClientRect();
  const mirroredMod = select(".server-mod-policy").getBoundingClientRect();
  check(mirroredServer.left >= mirroredMod.right && Math.abs(mirroredServer.top - mirroredMod.top) < 1, "Policy chips do not mirror in RTL");
  fixture.dir = "ltr";
  fixture.style.width = "320px";
  fixture.style.zoom = "2";
  await render();
  const enlargedServer = select(".server-program-policy .maintenance-chip__summary").getBoundingClientRect();
  const enlargedMod = select(".server-mod-policy .maintenance-chip__summary").getBoundingClientRect();
  const enlargedBounds = fixture.getBoundingClientRect();
  check(enlargedServer.bottom <= enlargedMod.top && enlargedMod.right <= enlargedBounds.right + 1
    && enlargedServer.left >= enlargedBounds.left - 1, "Scaled policy controls overflow or overlap");
  fixture.style.zoom = "";
  fixture.style.width = "640px"; checks++;
  check(errors.length === 0, `Browser errors: ${errors.join("; ")}`); checks++;
  localStorage.removeItem(storageKey);
  return { status: "passed", checks, browser_errors: errors, saves: writes.length };
}
void run().catch((error) => ({ status: "failed", checks, error: String(error instanceof Error ? error.stack : error), browser_errors: errors }))
  .then((report) => fetch(`/__reliability_result/${nonce}`, { method: "POST", body: JSON.stringify(report) }));
