import { act, useState } from "react";
import { createRoot } from "react-dom/client";
import { createInstance, readInstanceDetails, readModuleDetails } from "../../src/api";
import { buildMockSettingsForModule } from "../../src/api-mock/module-settings";
import { I18nProvider, useI18n } from "../../src/i18n";
import type { InstanceDetails, ModuleDetails, UpdateInstanceInput } from "../../src/types";
import { ConfigurationWorkspace } from "../../src/views/settings/ConfigurationWorkspace";
import { InstanceSettingsSaveProvider } from "../../src/views/settings/InstanceSettingsSaveContext";
import { buildConfigurationWorkspaceModel } from "../../src/views/settings/configuration-workspace-model";
import { parseGuidedSettingsSchema, serializeSettingsObject } from "../../src/views/settings/guided-settings";
import { listConfigurationSpecializedRenderers, resolveSettingsModuleDefinition } from "../../src/views/settings/module-registry";
import { initializeDontStarveWorldSettings } from "../../src/views/settings/modules/dontstarve-world-lua";
import type { GuidedSettingsSchema } from "../../src/views/settings/settings-schema";
import { CANONICAL_GAME_CONFIG_ACCEPTANCE_MODULE_IDS } from "./configuration-module-acceptance";
import { ConfigurationActivityHost } from "./configuration-activity-host";
import "../../src/app.css";

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
localStorage.setItem("langame.locale", "zh-CN");
document.documentElement.dataset.theme = "dark";
const nonce = new URLSearchParams(location.search).get("nonce");
const fixture = document.getElementById("fixture")!;
const root = createRoot(fixture);
const errors: string[] = [];
const originalError = console.error;
console.error = (...args) => { errors.push(args.map(String).join(" ")); originalError(...args); };
addEventListener("error", (event) => errors.push(event.message));
addEventListener("unhandledrejection", (event) => errors.push(String(event.reason)));
window.alert = window.confirm = window.prompt = () => { throw new Error("Unexpected native dialog"); };

const persisted = new Map<string, InstanceDetails>();
const nativeInstances = new Map<string, InstanceDetails>();
const nativeModuleIds = new Set(["runescapedragonwilds", "valheim", "astroneer", "satisfactory", "scum"]);
const saves: UpdateInstanceInput[] = [];
const modules: Array<{ id: string; sections: number; configuration_fields: number; specialized_editors: number }> = [];
let activeSchema: GuidedSettingsSchema | null = null;
let activeModule = "";
const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
function check(condition: unknown, description: string): asserts condition {
  if (!condition) throw new Error(description);
}

function Workspace({ descriptor, initial }: { descriptor: ModuleDetails; initial: InstanceDetails }) {
  const { locale, t } = useI18n();
  const [details, setDetails] = useState(initial);
  activeSchema = parseGuidedSettingsSchema(descriptor, locale, t);
  activeModule = descriptor.summary.id;
  return <ConfigurationWorkspace details={details} moduleDetails={descriptor} moduleDetailsError={null}
    onRetryModuleDetails={() => { throw new Error("Unexpected descriptor retry"); }} bindAddressCandidates={[]}
    launchPlanError={null}
    onSave={async (input) => {
      saves.push(structuredClone(input));
      const saved = { ...details, settings_json: input.settings_json, ports: input.ports ?? details.ports,
        summary: { ...details.summary, bind_ip: input.bind_ip } };
      persisted.set(descriptor.summary.id, saved);
      setDetails(saved);
      return saved;
    }} />;
}

async function mount(moduleId: string, settingsOverrides: Record<string, unknown> = {}) {
  let descriptor!: ModuleDetails;
  // The previous workspace can finish a pending save while the next descriptor loads.
  await act(async () => { descriptor = await readModuleDetails(moduleId); });
  let registered = nativeInstances.get(moduleId);
  if (nativeModuleIds.has(moduleId) && !registered) {
    // Native readers resolve a registered instance's module and selected world.
    // Exercise the public development API rather than inventing an unowned ID.
    let createdDetails!: InstanceDetails;
    await act(async () => {
      const created = await createInstance({ module_id: moduleId, name: "Config review" });
      createdDetails = await readInstanceDetails(created.summary.id);
    });
    check(createdDetails.summary.module_id === moduleId && createdDetails.summary.status === "Stopped",
      `${moduleId}: public mock creation did not register the expected stopped instance`);
    registered = createdDetails;
    nativeInstances.set(moduleId, registered);
  }
  const id = registered?.summary.id ?? `configuration-catalog-${moduleId}`;
  const initial: InstanceDetails = persisted.get(moduleId) ?? (registered ? {
    ...registered, settings_json: JSON.stringify({ ...JSON.parse(registered.settings_json), ...settingsOverrides })
  } : {
    summary: { id, module_id: moduleId, name: "Configuration review", status: "Stopped", active_process_count: 0,
      autostart: false, bind_ip: "0.0.0.0" },
    settings_json: JSON.stringify({ ...buildMockSettingsForModule(moduleId, "Configuration review", id), ...settingsOverrides }),
    ports: descriptor.default_ports, config_file_path: "C:/synthetic/configuration/settings.json",
    saves_path: "C:/synthetic/configuration/saves", backup_uses_declared_saves_path: true,
    auto_backup_on_stop: false, backup_retention_count: 5, active_run: null
  });
  // Seed a stored DST snapshot, including raw-Lua projection and canonical formatting.
  // Otherwise the development mock's compact, unprojected JSON itself queues a save.
  if (moduleId === "dontstarve" && !persisted.has(moduleId)) {
    initial.settings_json = serializeSettingsObject(initializeDontStarveWorldSettings(JSON.parse(initial.settings_json)));
  }
  activeSchema = null;
  await act(async () => {
    root.render(<I18nProvider><InstanceSettingsSaveProvider key={moduleId}>
      <ConfigurationActivityHost><main className="server-detail-panel" style={{ height: "calc(100% - 32px)", margin: 16 }}>
        <Workspace key={`${moduleId}-${saves.length}`} descriptor={descriptor} initial={initial} />
      </main></ConfigurationActivityHost>
    </InstanceSettingsSaveProvider></I18nProvider>);
    await frame();
  });
  const deadline = performance.now() + 5000;
  while (activeModule !== moduleId || !activeSchema || !fixture.querySelector(".configuration-workspace")) {
    check(performance.now() < deadline, `${moduleId}: workspace did not mount: ${fixture.textContent}`);
    await act(async () => { await frame(); });
  }
  await act(async () => { await document.fonts.ready; await frame(); });
  check(!fixture.querySelector("[data-configuration-state]"), `${moduleId}: workspace has a local loading/error state`);
  const schema = activeSchema as GuidedSettingsSchema;
  check(!schema.parseError, `${moduleId}: ${schema.parseError}`);
  return { descriptor, schema, model: buildConfigurationWorkspaceModel(schema) };
}

async function selectSection(sectionId: string) {
  const toggle = fixture.querySelector<HTMLButtonElement>(".configuration-workspace__navigation-toggle");
  if (toggle?.getClientRects().length && toggle.getAttribute("aria-expanded") !== "true") {
    await act(async () => { toggle.click(); });
  }
  for (let depth = 0; depth < 10; depth++) {
    const collapsed = [...fixture.querySelectorAll<HTMLButtonElement>(
      '.configuration-section-navigation button[aria-expanded="false"]')];
    if (collapsed.length === 0) break;
    await act(async () => { collapsed.forEach((button) => button.click()); });
  }
  const target = fixture.querySelector<HTMLButtonElement>(
    `[data-configuration-section-id="${CSS.escape(sectionId)}"] > .configuration-section-navigation__button`);
  check(target, `${activeModule}.${sectionId}: missing actionable navigation`);
  await act(async () => { target.click(); });
  const deadline = performance.now() + 5000;
  while (fixture.querySelector('.configuration-workspace [aria-busy="true"]') ||
    activeModule === "valheim" && sectionId === "world" && fixture.querySelector('[data-valheim-rule-group="preset"] [role="status"]')) {
    check(performance.now() < deadline, `${activeModule}.${sectionId}: native mock reader did not settle: ${fixture.textContent}`);
    await act(async () => { await frame(); });
  }
  check(target.getAttribute("aria-current") === "page", `${activeModule}.${sectionId}: category did not activate`);
}

function verifySection(moduleId: string, sectionId: string, schema: GuidedSettingsSchema) {
  const expected = (schema.presentationFields ?? schema.fields).filter((field) =>
    field.sectionId === sectionId && field.presentation.owner === "configuration" &&
    ["editable", "specialized"].includes(field.presentation.state)).map((field) => field.key).sort();
  const renderers = listConfigurationSpecializedRenderers(resolveSettingsModuleDefinition(moduleId), sectionId);
  // Retained editors preserve unsaved native drafts while their section is hidden.
  const cards = [...fixture.querySelectorAll<HTMLElement>(".configuration-workspace__main [data-field-key]")]
    .filter((card) => card.getClientRects().length > 0);
  const actual = cards.map((card) => card.dataset.fieldKey!).sort();
  const networkFields = moduleId === "astroneer" && sectionId === "network" ? ["public_ip"] : [];
  check(new Set(actual).size === actual.length && actual.every((key) => expected.includes(key) || networkFields.includes(key)),
    `${moduleId}.${sectionId}: controls contain duplicate or unexpected fields: ${actual}`);
  for (const key of networkFields) {
    const field = schema.presentationFields?.find((candidate) => candidate.key === key);
    const card = cards.find((candidate) => candidate.dataset.fieldKey === key);
    check(field?.presentation.owner === "instance_network" && field.presentation.state === "derived"
      && field.sectionId === sectionId && card?.closest(".instance-connection-settings"),
      `${moduleId}.${sectionId}.${key}: the shared network editor must own the join address control`);
  }
  for (const key of expected) {
    if (actual.includes(key)) continue;
    const registration = renderers.find((renderer) => renderer.fieldKey === key);
    const inputId = `configuration-${moduleId}-${key.replace(/[^a-z0-9]+/gi, "-").toLowerCase()}-input`;
    check(registration && fixture.querySelectorAll(`#${CSS.escape(inputId)}.configuration-workspace__addon`).length === 1,
      `${moduleId}.${sectionId}.${key}: missing field control or registered structured editor`);
  }
  const foreign = new Set((schema.presentationFields ?? []).filter((field) =>
    field.presentation.owner !== "configuration" && !networkFields.includes(field.key))
    .map((field) => field.key));
  check(actual.every((key) => !foreign.has(key)), `${moduleId}.${sectionId}: another workspace owns a rendered control`);
  for (const card of cards) {
    const labelledBy = card.getAttribute("aria-labelledby")?.split(/\s+/)
      .map((id) => document.getElementById(id)?.textContent?.trim()).filter(Boolean).join(" ");
    const label = labelledBy || card.getAttribute("aria-label")?.trim()
      || card.querySelector<HTMLElement>(".settings-field-label,.settings-field-title,.detail-label")?.textContent?.trim();
    check(label && !/^settings\.[\w.]+$/.test(label), `${moduleId}.${card.dataset.fieldKey}: missing translated title`);
    check(card.querySelector("input,select,textarea,button"), `${moduleId}.${card.dataset.fieldKey}: missing operable control`);
  }
  check(fixture.querySelectorAll(".configuration-workspace__addon").length === renderers.length,
    `${moduleId}.${sectionId}: specialized editors must render exactly once`);
  check(document.documentElement.scrollWidth <= innerWidth + 1,
    `${moduleId}.${sectionId}: configuration overflows the viewport horizontally`);
  check(!fixture.querySelector(".configuration-workspace__main .shell-activity-notice"),
    `${moduleId}.${sectionId}: dynamic feedback still occupies configuration space`);
  return { fields: expected.length, specialized: renderers.length };
}

async function verifySaveReadback(moduleId: string, fieldKey: string, value: number | string,
  settingsOverrides: Record<string, unknown> = {}, invalidValue?: string) {
  const { schema } = await mount(moduleId, settingsOverrides);
  const field = schema.fields.find((entry) => entry.key === fieldKey);
  check(field, `${moduleId}.${fieldKey}: field is missing`);
  await selectSection(field.sectionId);
  const selector = `[data-field-key="${field.key}"] input, [data-field-key="${field.key}"] select, [data-field-key="${field.key}"] textarea`;
  const input = fixture.querySelector<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(selector);
  check(input && !input.disabled, `${moduleId}.${fieldKey}: input must be editable`);
  const controlValue = input instanceof HTMLSelectElement
    ? String(field.enumOptions?.findIndex((option) => option.value === value)) : String(value);
  check(controlValue !== "-1" && controlValue !== "undefined", `${moduleId}.${fieldKey}: option is missing`);
  const before = saves.length;
  const edit = (text: string) => act(async () => {
    const prototype = input instanceof HTMLSelectElement ? HTMLSelectElement.prototype
      : input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(prototype, "value")!.set!.call(input, text);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
  if (invalidValue !== undefined) {
    await edit(invalidValue);
    check(input.validity.patternMismatch, `${moduleId}.${fieldKey}: malformed value passed the native input pattern`);
    check(input.getAttribute("aria-invalid") === "true", `${moduleId}.${fieldKey}: missing accessible validation error`);
  }
  await edit(controlValue);
  check(input.validity.valid, `${moduleId}.${fieldKey}: native input rejects ${value}`);
  const deadline = performance.now() + 5000;
  while (saves.length === before) {
    check(performance.now() < deadline, `${moduleId}.${fieldKey}: edit did not reach mock save boundary: ${fixture.textContent}`);
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 25)); });
  }
  check(saves.length === before + 1, "One edit must produce one debounced save");
  check(JSON.parse(saves.at(-1)!.settings_json)[field.key] === value, `${moduleId}.${fieldKey}: saved value changed`);
  await mount(moduleId);
  await selectSection(field.sectionId);
  check(fixture.querySelector<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(selector)?.value === controlValue,
    `${moduleId}.${fieldKey}: remount must display the persisted mock response`);
}

async function verifyModuleCatalog(moduleId: string) {
  const { schema, model } = await mount(moduleId);
  check(model.actionableSectionIds[0] === "room", `${moduleId}: room configuration must open first`);
  let guidedFields = 0;
  let specialized = 0;
  for (const sectionId of model.actionableSectionIds) {
    await selectSection(sectionId);
    const result = verifySection(moduleId, sectionId, schema);
    guidedFields += result.fields;
    specialized += result.specialized;
  }
  const configurable = (schema.presentationFields ?? schema.fields).filter((field) =>
    field.presentation.owner === "configuration" && ["editable", "specialized"].includes(field.presentation.state));
  check(guidedFields === configurable.length, `${moduleId}: each configuration setting must appear in one category`);
  modules.push({ id: moduleId, sections: model.actionableSectionIds.length,
    configuration_fields: guidedFields, specialized_editors: specialized });
}

async function run() {
  check(!Object.hasOwn(window, "__TAURI_INTERNALS__"), "Catalogue acceptance must not access a native backend");
  await Promise.all([import("../../src/i18n-messages"), import("../../src/i18n-messages-zh-cn")]);
  const { mode, locale } = await fetch("/__configuration_review_mode").then((response) => response.json()) as {
    mode: string; locale?: string;
  };
  check(["catalog", "world-selection", "theisle-evrima", "corekeeper-password", "conan-semantics", "barotrauma-campaign", "barotrauma-network", "enshrouded-1-0", "enshrouded-sections", "dontstarve-cursed-confrontation", "configuration-status-notices"].includes(mode), "Unknown configuration review mode");
  if (mode === "theisle-evrima") {
    check(locale === "zh-CN" || locale === "en-US", "The Isle review requires an explicit locale");
    localStorage.setItem("langame.locale", locale);
    const customSpawnSettings = { ai_spawn_interval: 65, ai_density: 1.5, plant_spawn_multiplier: 1.75 };
    await verifySaveReadback("theisle", "server_name", "Fern Valley",
      { spawn_ai: true, spawn_plants: true, ...customSpawnSettings });
    const initial = JSON.parse(saves.at(-1)!.settings_json);
    for (const [key, expected] of Object.entries(customSpawnSettings)) {
      check(initial[key] === expected, `Evrima must start with the custom ${key} in the stored settings`);
    }
    await verifyModuleCatalog("theisle");
    await selectSection("room");
    const guide = fixture.querySelector<HTMLElement>("[data-theisle-first-start]");
    check(guide?.textContent?.includes("Legacy") && guide.textContent.includes("evrima")
      && guide.textContent.includes("[EpicOnlineServices]") && guide.textContent.includes("UTF-8")
      && guide.querySelector("code")?.textContent === "data/Engine.ini"
      && guide.textContent.includes(locale === "zh-CN" ? "服务器列表" : "server browser")
      && guide.scrollWidth <= guide.clientWidth + 1, "Missing or clipped Evrima setup instructions");
    check(fixture.querySelector('[data-field-key="server_password"] input[type="password"]'),
      "The Isle join password must be masked");
    await selectSection("network");
    const listener = fixture.querySelector(".instance-connection-settings__listener-row");
    check(listener?.querySelector("select:enabled") &&
      listener.querySelector<HTMLInputElement>(".instance-port-fields__input:enabled")?.value === "7777",
      "Evrima must expose its saved UDP port and strict bind address");
    check(fixture.querySelector(".player-join-address__instructions")?.textContent?.includes("Evrima") &&
      !fixture.querySelector(".player-join-address__select, .player-join-address__copy"),
      "Evrima server browser instructions must never offer a direct IP address");
    await selectSection("world");
    const control = (key: string) => fixture.querySelector<HTMLInputElement>(`[data-field-key="${key}"] input`)!;
    for (const enabled of [false, true]) {
      const before = saves.length;
      await act(async () => { control("spawn_ai").click(); control("spawn_plants").click(); });
      const deadline = performance.now() + 5000;
      while (saves.length === before) {
        check(performance.now() < deadline, "Evrima spawn toggles never reached the save boundary");
        await act(async () => { await new Promise(resolve => setTimeout(resolve, 25)); });
      }
      const next = JSON.parse(saves.at(-1)!.settings_json);
      check(next.spawn_ai === enabled && next.spawn_plants === enabled, "Both spawn flags must persist");
      await mount("theisle");
      await selectSection("world");
      for (const [key, expected] of Object.entries(customSpawnSettings)) {
        check(control(key).disabled === !enabled && next[key] === expected && Number(control(key).value) === expected,
          `Evrima must retain ${key} while changing spawn flags`);
      }
    }
    await selectSection("room");
    return { status: "passed", locale, modules, setting_save_readbacks: saves.length, browser_errors: errors };
  }
  if (mode === "world-selection") {
    localStorage.setItem("langame.locale", "en-US");
    const edits = [
      ["armareforger", "scenario_id", "{C41618FD18E9D714}Missions/23_Campaign_Arland.conf", "Missions/invalid.conf"],
      ["bellwright", "world_save_name", "Village 1", "village|1"],
      ["garrysmod", "map", "gm_flatgrass", "maps/gm_flatgrass.bsp"],
      ["garrysmod", "sbox_persist", "friends_1", "friends/1"],
      ["icarus", "load_prospect", "Olympus", "old/prospect"],
      ["left4dead2", "map", "c2m1_highway", "c2m1_highway.bsp"],
      ["minecraftbedrock", "level_name", "Bedrock 2", "level;two"],
      ["spaceengineers", "world_name", "Lunar Station", "folder/world"],
      ["starrupture", "session_name", "Base 2", "invalid|session"],
      ["starrupture", "save_game_name", "AutoSave2.sav", "folder/AutoSave2.sav"],
      ["tabletopsimulator", "server_country", "US", "1A"]
    ] as const;
    for (const id of new Set(edits.map(([id]) => id))) await verifyModuleCatalog(id);
    for (const [id, key, valid, invalid] of edits) await verifySaveReadback(id, key, valid, {}, invalid);
    check(fixture.querySelector(".player-join-address__instructions")?.textContent?.includes("Steam ID")
      && !fixture.querySelector(".instance-connection-settings__listener-row, .player-join-address__select"),
      "Steam relay tables must show joining instructions without a pending address");
    await verifySaveReadback("left4dead2", "difficulty", "Impossible");
    await verifySaveReadback("spaceengineers", "scenario", "Empty World");
    return { status: "passed", modules, setting_save_readbacks: saves.length, browser_errors: errors };
  }
  if (mode === "configuration-status-notices") {
    const activity = () => fixture.querySelector<HTMLElement>(".shell-activity-bar")!;
    async function clickNoticeAction(label: string) {
      await act(async () => {
        if (!fixture.querySelector(".shell-activity-panel")) fixture.querySelector<HTMLButtonElement>(".shell-activity-expand")!.click();
      });
      const action = [...activity().querySelectorAll<HTMLButtonElement>(".shell-activity-panel .shell-activity-notice-actions button")]
        .find((button) => button.textContent?.trim() === label);
      check(action && !action.disabled, `Missing enabled activity action: ${label}`);
      await act(async () => { action.focus(); action.click(); await frame(); });
    }
    await mount("dontstarve", { enable_caves: false });
    await selectSection("cavessettings");
    check(!fixture.querySelector(".configuration-workspace__main .shell-activity-notice"), "Caves notice occupies the form");
    await clickNoticeAction("启用洞穴");
    const deadline = performance.now() + 5000;
    while (!saves.some((input) => JSON.parse(input.settings_json).enable_caves === true)) {
      check(performance.now() < deadline, "Enabling Caves from activity did not save");
      await act(async () => { await frame(); });
    }
    check(!activity().textContent?.includes("启用洞穴"), "Enabled Caves retained its stale notice");
    persisted.delete("dontstarve");
    const script = "local size='huge'; return {overrides={world_size=size}}";
    await mount("dontstarve", { master_worldgenoverride_lua: script });
    await selectSection("mastersettings");
    await clickNoticeAction("编辑 Lua");
    const lua = fixture.querySelector<HTMLTextAreaElement>("#configuration-dontstarve-master-worldgenoverride-lua-input");
    check(lua && document.activeElement === lua && lua.value === script,
      "Lua notice did not navigate to the exact retained script");
    check(!fixture.querySelector(".shell-activity-panel"), "Lua action left activity details over the editor");
    await mount("windrose", { world_island_id: "" });
    await selectSection("world");
    const state = fixture.querySelector('[data-windrose-world-state="selection-required"]');
    check(state && !state.querySelector(".configuration-workspace__notice,.shell-activity-notice"),
      "World selection notice occupies the form");
    const title = (activeSchema as GuidedSettingsSchema | null)?.fields.find((field) => field.key === "world_island_id")?.title;
    check(title, "World navigation target has no label");
    await clickNoticeAction(title);
    const world = fixture.querySelector<HTMLElement>("#configuration-windrose-world-island-id-input");
    check(world && document.activeElement === world, "World notice did not navigate to Room settings");
    check(!fixture.querySelector(".shell-activity-panel"), "World action left activity details over the target");
    await act(async () => { world.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", notice_actions: 3, browser_errors: errors };
  }
  if (mode === "dontstarve-cursed-confrontation") {
    const fields = [["caves_bat_boss", "猎犬蝙蝠"], ["caves_rocky_boss", "岩石大师"]] as const;
    const values = ["never", "rare", "default", "often", "always"];
    const labels = ["从不", "稀少", "默认", "经常", "始终"];
    const { schema } = await mount("dontstarve", { enable_caves: true });
    await selectSection("cavessettings");
    verifySection("dontstarve", "cavessettings", schema);
    for (const [key, title] of fields) {
      const card = fixture.querySelector<HTMLElement>(`[data-field-key="${key}"]`);
      const input = card?.querySelector("select");
      check(card?.querySelector(".settings-field-label")?.textContent === title,
        `${key}: Caves must render the official Chinese title`);
      check(input && !input.disabled && input.getClientRects().length > 0 && input.value === "2",
        `${key}: the five-level select must be visible, editable and initially Default`);
      check(JSON.stringify([...input.options].map((option) => option.textContent)) === JSON.stringify(labels),
        `${key}: all five native frequency choices must have translated labels`);
      check(card.closest(".dst-guided-group--dst-cavessettings-monsters"),
        `${key}: the setting belongs to the Caves hostile-creature group`);
    }
    check(saves.length === 0, "Opening Caves settings must not save without an edit");
    const readbacks: Record<string, string[]> = {};
    for (const [key] of fields) {
      readbacks[key] = [];
      for (const value of values) {
        await verifySaveReadback("dontstarve", key, value);
        readbacks[key].push(JSON.parse(saves.at(-1)!.settings_json)[key]);
      }
    }
    for (const section of ["mastersettings", "mastergen"]) {
      await selectSection(section);
      check(fields.every(([key]) => !fixture.querySelector(`[data-field-key="${key}"]`)),
        `${section}: Caves-only bosses must not appear on Master`);
    }
    const saved = JSON.parse(persisted.get("dontstarve")!.settings_json);
    check(fields.every(([key]) => saved[key] === "always")
      && !("master_bat_boss" in saved) && !("master_rocky_boss" in saved),
      "Both Caves values must survive independent saves without creating Master overrides");
    check(saves.length === 10, `Five choices for each boss must produce ten debounced saves, got ${saves.length}`);
    await selectSection("cavessettings");
    const cards = fields.map(([key]) => fixture.querySelector<HTMLElement>(`[data-field-key="${key}"]`)!);
    const scrollOwner = fixture.querySelector<HTMLElement>("[data-configuration-scroll-owner]")!;
    const bounds = cards.map((card) => card.getBoundingClientRect());
    const container = scrollOwner.getBoundingClientRect();
    scrollOwner.scrollTop += (Math.min(...bounds.map((box) => box.top)) + Math.max(...bounds.map((box) => box.bottom))
      - container.top - container.bottom) / 2;
    await act(async () => { await document.fonts.ready; await frame(); });
    check(document.documentElement.scrollWidth <= innerWidth + 1, "Caves settings must not overflow horizontally");
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", caves_boss_titles: fields.map(([, title]) => title), boss_value_readbacks: readbacks,
      master_boss_controls: 0, setting_save_readbacks: saves.length,
      save_boundary: "synthetic onSave; no server files written", browser_errors: errors };
  }
  if (mode === "enshrouded-sections") {
    const retainedBans = "00042\n18446744073709551615";
    const { descriptor, schema, model } = await mount("enshrouded", {
      game_settings_preset: "Default", banned_player_ids: retainedBans
    });
    const rolePasswords = ["admin_password", "friend_password", "guest_password", "visitor_password"];
    for (const key of rolePasswords) {
      check(schema.fields.find((field) => field.key === key)?.sectionId === "room",
        `${key}: join password belongs to Room Settings`);
      check(fixture.querySelector<HTMLInputElement>(`[data-field-key="${key}"] input`)?.type === "password",
        `${key}: the initial room form must show a concealed password editor`);
    }
    for (const query of ["房间密码", "服务器密码", "加入密码"]) {
      const toggle = fixture.querySelector<HTMLButtonElement>(".configuration-workspace__navigation-toggle");
      if (toggle?.getClientRects().length && toggle.getAttribute("aria-expanded") !== "true") {
        await act(async () => { toggle.click(); });
      }
      const search = fixture.querySelector<HTMLInputElement>('.configuration-search input[type="search"]');
      check(search, "Configuration search must be available");
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(search, query);
        search.dispatchEvent(new Event("input", { bubbles: true }));
      });
      const results = [...fixture.querySelectorAll<HTMLButtonElement>(".configuration-search-results button")];
      check(results.length === 4 && results.every((button) => button.textContent?.includes("房间配置")),
        `${query}: search must locate all four role passwords in Room Settings`);
      const friend = results.find((button) => button.textContent?.includes("userGroups.Friend.password"));
      check(friend, "Search must expose the native Friend role password");
      await act(async () => { friend.click(); });
      check(fixture.querySelector('[data-configuration-section-id="room"] > button')?.getAttribute("aria-current") === "page",
        "Selecting a password search result must open Room Settings");
    }
    check(!schema.fields.some((field) => field.key === "fishing_difficulty"),
      "The server removed fishingDifficulty in 1.0.2.0");
    check(schema.presentationFields?.find((field) => field.key === "banned_player_ids")?.presentation.owner === "player_access",
      "Concrete bans belong to Player Access");
    check(!model.actionableSectionIds.includes("moderation") && !schema.fields.some((field) => field.key === "banned_player_ids"),
      "Configuration must not duplicate the player ban editor");
    check(schema.fields.find((field) => field.key === "takaro_local_management")?.sectionId === "access",
      "The optional player management connector belongs with access settings");
    check(descriptor.mods?.source?.provider === "nexus" && descriptor.mods?.manual_staging?.target_label === "mods",
      "Enshrouded Mod staging belongs to the separate Mod workspace");
    let configurationFields = 0;
    for (const sectionId of model.actionableSectionIds) {
      await selectSection(sectionId);
      configurationFields += verifySection("enshrouded", sectionId, schema).fields;
      if (sectionId === "access" || sectionId.endsWith("_role")) {
        check(rolePasswords.every((key) => !fixture.querySelector(`[data-field-key="${key}"]`)),
          `${sectionId}: permission groups must not duplicate room password editors`);
      }
    }
    check(configurationFields === schema.fields.length, "Every configuration editor must appear once");
    const gameplaySections = ["players", "survival", "world", "progression", "combat"];
    for (const sectionId of gameplaySections) {
      await selectSection(sectionId);
      const toggle = fixture.querySelector<HTMLButtonElement>(".configuration-workspace__navigation-toggle");
      if (toggle?.getClientRects().length && toggle.getAttribute("aria-expanded") !== "true") {
        await act(async () => { toggle.click(); });
      }
      const button = fixture.querySelector<HTMLButtonElement>(
        `[data-configuration-section-id="${sectionId}"] > .configuration-section-navigation__button`);
      check(button, `${sectionId}: category help must have a keyboard target`);
      await act(async () => { button.focus(); });
      const deadline = performance.now() + 5000;
      while (![...document.querySelectorAll('[role="tooltip"]')].some((help) =>
        help.textContent?.includes("难度预设") && help.textContent.includes("自定义"))) {
        check(performance.now() < deadline, `${sectionId}: visible category help must explain the Custom preset requirement`);
        await act(async () => { await frame(); });
      }
      await act(async () => { button.blur(); });
    }
    check(saves.length === 0, "Browsing configuration must not change the selected preset or stored data");
    await verifySaveReadback("enshrouded", "game_settings_preset", "Custom");
    for (const [key, value] of [["hunger_to_starving_minutes", 15], ["day_time_minutes", 45], ["night_time_minutes", 18]] as const) {
      await verifySaveReadback("enshrouded", key, value);
      check(fixture.querySelector(`[data-field-key="${key}"]`)?.textContent?.includes("分钟"),
        `${key}: time editor must state minutes`);
    }
    for (const key of rolePasswords) {
      await verifySaveReadback("enshrouded", key, `Enshrouded UI review ${key}`);
      check(fixture.querySelector<HTMLInputElement>(`[data-field-key="${key}"] input`)?.type === "password",
        "Role passwords must remain concealed in Room Settings");
    }
    const stored = JSON.parse(persisted.get("enshrouded")!.settings_json);
    check(stored.game_settings_preset === "Custom" && stored.banned_player_ids === retainedBans,
      "Configuration saves must retain the explicit preset choice and exact player ban entries");
    check(saves.length === 8, "Eight edits must produce eight debounced saves");
    await selectSection("room");
    const toggle = fixture.querySelector<HTMLButtonElement>(".configuration-workspace__navigation-toggle");
    if (toggle?.getClientRects().length && toggle.getAttribute("aria-expanded") === "true") {
      await act(async () => { toggle.click(); });
    }
    fixture.querySelector('[data-field-key="admin_password"]')?.scrollIntoView({ block: "center" });
    await act(async () => { await frame(); });
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", configuration_fields: schema.fields.map((field) => field.key).sort(),
      gameplay_fields: schema.fields.filter((field) => field.sourceKey?.startsWith("gameSettings.")).map((field) => field.sourceKey).sort(),
      custom_requirement_sections: gameplaySections, preset_requires_explicit_edit: true,
      minute_value_readbacks: { hunger: 15, day: 45, night: 18 }, role_password_save_readback: true,
      room_password_editors: rolePasswords, password_search_queries: ["房间密码", "服务器密码", "加入密码"],
      exact_bans_preserved: true, setting_save_readbacks: saves.length,
      save_boundary: "synthetic onSave; no server files written", browser_errors: errors };
  }
  if (mode === "enshrouded-1-0") {
    const { schema } = await mount("enshrouded", { game_settings_preset: "Custom", random_spawner_amount: "Normal" });
    const flame = schema.fields.find((field) => field.key === "flame_level_fog_removal");
    const amount = schema.fields.find((field) => field.key === "random_spawner_amount");
    check(flame && amount, "Enshrouded 1.0 controls must be present");
    await selectSection(flame.sectionId);
    verifySection("enshrouded", flame.sectionId, schema);
    const input = fixture.querySelector<HTMLInputElement>('[data-field-key="flame_level_fog_removal"] input');
    check(input && !input.disabled && input.inputMode === "numeric", "Flame level must have an editable integer control");
    check(input.value === "11" && flame.minimum === 1 && flame.maximum === 11,
      "Flame level must initially display 11 with the native 1–11 bounds");
    check(amount.defaultValue === "Automatic", "New configurations must use the server's Automatic enemy amount");
    await verifySaveReadback("enshrouded", "flame_level_fog_removal", 1);
    await verifySaveReadback("enshrouded", "flame_level_fog_removal", 11);
    check(JSON.parse(persisted.get("enshrouded")!.settings_json).random_spawner_amount === "Normal",
      "Saving a different setting must preserve an existing Normal enemy amount");
    await verifySaveReadback("enshrouded", "random_spawner_amount", "Automatic");
    verifySection("enshrouded", amount.sectionId, schema);
    const savedSettings = JSON.parse(persisted.get("enshrouded")!.settings_json);
    check(savedSettings.flame_level_fog_removal === 11 && savedSettings.random_spawner_amount === "Automatic",
      "Separate edits must preserve both Enshrouded 1.0 settings");
    await selectSection(flame.sectionId);
    fixture.querySelector('[data-field-key="flame_level_fog_removal"]')?.scrollIntoView({ block: "center" });
    await act(async () => { await frame(); });
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", default_flame_level: 11, mock_flame_level_readbacks: [1, 11],
      mock_enemy_amount_readback: "Automatic", setting_save_readbacks: 3,
      save_boundary: "synthetic onSave; no server files written", browser_errors: errors };
  }
  if (mode === "corekeeper-password") {
    const generated = buildMockSettingsForModule("corekeeper", "Configuration review", "corekeeper-generated-default");
    check(typeof generated.join_password === "string" && generated.join_password.length === 28,
      "Generated Core Keeper password must use the configured default length");
    // Keep the synthetic seed and hash mutually exclusive while exercising password saves.
    const existingPassword = "a".repeat(32);
    const settingsOverrides = { world_seed: "", join_password: existingPassword };
    const { schema } = await mount("corekeeper", settingsOverrides);
    const field = schema.fields.find((entry) => entry.key === "join_password");
    check(field, "Core Keeper join password must be configurable");
    await selectSection(field.sectionId);
    const input = fixture.querySelector<HTMLInputElement>('[data-field-key="join_password"] input');
    check(input && input.maxLength === -1, "Generated password length must not impose an input maximum");
    check(input.value === existingPassword, "Existing Core Keeper password must load without truncation");
    await verifySaveReadback("corekeeper", "join_password", "b".repeat(32), settingsOverrides);
    fixture.querySelector('[data-field-key="join_password"]')?.scrollIntoView({ block: "center" });
    await act(async () => { await frame(); });
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", generated_password_length: generated.join_password.length,
      password_length: 32, mock_save_readback: true,
      save_boundary: "synthetic onSave; no server files written", browser_errors: errors };
  }
  if (mode === "conan-semantics") {
    await verifyModuleCatalog("conanexiles");
    const edits: Array<[string, number | string]> = [
      ["action_stamina_cost_multiplier", 0.75], ["player_offline_hunger_multiplier", 1.25],
      ["player_water_multiplier", 0.75], ["shield_durability_multiplier", 2],
      ["disabled_knowledge_ids", '("1","2")'], ["storm_time_weekday_start", 1830],
      ["unconscious_time_seconds", 600], ["client_catch_up_time", 14],
      ["max_nudity", 2], ["drop_equipment_on_death", 0]
    ];
    for (const [field, value] of edits) await verifySaveReadback("conanexiles", field, value);
    const { schema } = await mount("conanexiles");
    for (const key of ["player_stamina_cost_multiplier", "validate_phys_nav_walk_with_raycast", "player_building_damage_multiplier"]) {
      check(!schema.fields.some((field) => field.key === key), `${key}: unsupported control must stay excluded`);
    }
    const action = schema.fields.find((field) => field.key === "action_stamina_cost_multiplier")!;
    await selectSection(action.sectionId);
    fixture.querySelector('[data-field-key="action_stamina_cost_multiplier"]')?.scrollIntoView({ block: "center" });
    await act(async () => { await frame(); });
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", modules, setting_save_readbacks: edits.length,
      save_boundary: "synthetic onSave; no server files written", browser_errors: errors };
  }
  if (mode !== "catalog") {
    await verifySaveReadback("barotrauma", "respawn_interval", 2.5);
    const { schema } = await mount("barotrauma");
    const section = mode.slice("barotrauma-".length);
    await selectSection(section);
    const coverage = verifySection("barotrauma", section, schema);
    const scrollOwner = fixture.querySelector<HTMLElement>("[data-configuration-scroll-owner]");
    if (scrollOwner) scrollOwner.scrollTop = 0;
    await act(async () => { await frame(); });
    check(errors.length === 0, "Browser and React must report no errors");
    return { status: "passed", section, coverage, mock_respawn_interval: 2.5,
      save_boundary: "synthetic onSave; no server files written", browser_errors: errors };
  }
  for (const moduleId of CANONICAL_GAME_CONFIG_ACCEPTANCE_MODULE_IDS) {
    await verifyModuleCatalog(moduleId);
  }
  await verifySaveReadback("abioticfactor", "enemy_deployable_damage_multiplier", 0);
  await verifySaveReadback("satisfactory", "weather_preset", 6);
  for (const field of ["war_event_interval", "war_event_major_duration", "war_event_minor_duration"]) {
    await verifySaveReadback("vrising", field, 7);
  }
  await verifySaveReadback("palworld", "death_penalty", "All");
  const { schema } = await mount("palworld");
  const building = schema.fields.filter((field) => ["max_building_limit_num", "max_building_limit_num_per_player"].includes(field.key));
  check(building.length === 2 && building[0].title !== building[1].title, "Palworld native building limits require distinct labels");
  for (const field of building) {
    await selectSection(field.sectionId);
    verifySection("palworld", field.sectionId, schema);
    check(fixture.querySelector(`[data-field-key="${field.key}"]`), `Palworld ${field.key} must remain reachable`);
  }
  await mount("satisfactory");
  await selectSection("world");
  fixture.querySelector('[data-field-key="weather_preset"]')?.scrollIntoView({ block: "center" });
  await act(async () => { await frame(); });
  check(errors.length === 0, "Browser and React must report no errors");
  return { status: "passed", modules, mock_save_readback: true, native_enum_save_readbacks: 5, save_boundary: "synthetic onSave; no server files written",
    browser_errors: errors };
}

Object.assign(window, { __reliabilityFixtureCleanup: async () => {
  await act(async () => { root.unmount(); });
  console.error = originalError;
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: false });
  return { browser_errors: errors, native_dialogs: 0 };
} });
void run().catch((error: unknown) => ({ status: "failed", modules, error: String(error instanceof Error ? error.stack : error),
  browser_errors: errors }))
  .then((report) => fetch(`/__reliability_result/${nonce}`, { method: "POST", body: JSON.stringify(report) }));
