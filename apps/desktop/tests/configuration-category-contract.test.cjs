const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const React = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
require("./helpers/register-configuration-imports.cjs");
require.extensions[".png"] = (module, filename) => { module.exports = filename; };

const { parseGuidedSettingsSchema } = require("../src/views/settings/guided-settings.ts");
const { buildConfigurationWorkspaceModel, configurationNavigationRoots, resolveConfigurationSectionId } =
  require("../src/views/settings/configuration-workspace-model.ts");
const { ConfigurationSectionNavigation } = require("../src/views/settings/ConfigurationSectionNavigation.tsx");
const { resolveSettingsModuleDefinition, listSettingsModuleIds } = require("../src/views/settings/module-registry.ts");
const { EN_US_MESSAGES } = require("../src/i18n-messages.ts");
const { ZH_CN_MESSAGES } = require("../src/i18n-messages-zh-cn.ts");
const modulesRoot = path.resolve(__dirname, "../../../modules");

// Room controls include native aliases and SCUM's nested properties.
const roomControls = {
  abioticfactor: ["server_name", "world_save_name", "max_server_players", "server_password"],
  arksurvivalascended: ["server_name", "max_players", "map_name", "server_password"],
  arksurvivalevolved: ["server_name", "max_players", "map_name", "server_password"],
  armareforger: ["server_name", "max_players", "server_password", "scenario_id", "visible", "cross_platform"],
  bellwright: ["server_name", "world_save_name", "max_players", "server_password"],
  icarus: ["server_name", "max_players", "server_password", "load_prospect", "resume_prospect"],
  starrupture: ["session_name", "save_game_name"],
  astroneer: ["server_name", "max_players", "server_password"],
  barotrauma: ["server_name", "max_players", "server_password", "public_server"],
  conanexiles: ["server_name", "max_players", "server_password", "public_server"],
  corekeeper: ["server_name", "max_players", "join_password"],
  dontstarve: ["cluster_name", "cluster_description", "max_players", "cluster_password"],
  enshrouded: ["server_name", "max_players", "server_tags"],
  garrysmod: ["server_name", "max_players", "server_password", "map"],
  humanitz: ["server_name", "max_players", "server_password", "save_name"],
  left4dead2: ["server_name", "server_password", "map"],
  minecraft: ["motd", "max_players", "level_name"],
  minecraftbedrock: ["server_name", "max_players", "level_name"],
  necesse: ["world_name", "max_slots", "password"],
  nightingale: ["max_players", "server_password"],
  palworld: ["server_name", "max_players", "server_password", "community_server"],
  projectzomboid: ["server_name", "max_players", "server_password"],
  returntomoria: ["server_name", "server_password", "world_file_name"],
  rimworld: ["server_name", "server_description", "max_players"],
  romestead: ["max_players", "password", "auto_start_world_name"],
  runescapedragonwilds: ["server_name", "world_password", "default_world_name"],
  rust: ["server_name", "server_description", "max_players"],
  satisfactory: ["max_players"],
  scum: ["server_general.server_name", "server_general.server_description", "server_general.max_players", "server_general.server_password"],
  sevendaystodie: ["server_name", "max_players", "server_password", "game_world", "world_name"],
  sonsoftheforest: ["server_name", "max_players", "server_password"],
  soulmask: ["server_name", "max_players", "server_password"],
  spaceengineers: ["server_name", "max_players", "world_name", "scenario"],
  squad: ["server_name", "max_players", "server_message"],
  tabletopsimulator: ["private_server"],
  terraria: ["world_name", "world_file", "max_players", "password"],
  theforest: ["server_name", "max_players", "server_password"],
  theisle: ["server_name", "max_players", "server_password"],
  unturned: ["server_name", "max_players", "password", "map"],
  valheim: ["server_name", "world_name", "server_password", "public_server"],
  vrising: ["server_name", "server_description", "max_players", "server_password", "save_name"],
  windrose: ["server_name", "max_players", "server_password", "world_name"]
};

const misplacedControls = {
  arksurvivalascended: ["active_event", "admin_password"],
  arksurvivalevolved: ["active_event", "admin_password"],
  barotrauma: ["tick_rate", "randomize_seed", "karma_enabled"],
  dontstarve: ["game_mode", "pvp", "vote_enabled", "pause_when_empty", "cluster_token"],
  enshrouded: ["game_settings_preset", "enable_voice_chat", "enable_text_chat"],
  garrysmod: ["game_mode", "sbox_persist", "sbox_maxprops", "sbox_noclip"],
  humanitz: ["pvp_enabled"],
  left4dead2: ["game_mode", "difficulty", "lobby_only"],
  minecraftbedrock: ["gamemode", "level_seed", "allow_list", "online_mode"],
  projectzomboid: ["pause_empty", "global_chat", "chat_streams"],
  rust: ["server_gamemode"],
  sonsoftheforest: ["game_mode"],
  soulmask: ["pvp_mode_arg"],
  spaceengineers: ["game_mode", "weapons_enabled", "pause_when_empty"],
  squad: ["allow_team_changes", "enforce_team_balance", "tk_auto_kick_enabled"],
  tabletopsimulator: ["admin_steam_ids", "server_country", "workshop_item_id"],
  theisle: ["enable_global_chat", "enable_diets", "day_length_minutes", "spawn_ai", "enable_migration"],
  vrising: ["server_fps", "max_admins"]
};

function assertRoomControls(moduleId, model, schema, locale) {
  assert.equal(resolveConfigurationSectionId(model), "room");
  assert.equal(model.roots[0].id, "room");
  assert.equal(model.roots[0].title, locale === "zh-CN" ? "房间配置" : "Room Settings");
  const itemsByKey = Map.groupBy(model.items, (item) => item.fieldKey);
  for (const key of roomControls[moduleId]) {
    const items = itemsByKey.get(key) ?? [];
    assert.equal(items.length, 1, key);
    assert.equal(items[0].sectionId, "room", key);
    assert.equal(items[0].owner, "configuration", key);
  }
  for (const key of misplacedControls[moduleId] ?? []) {
    const field = schema.presentationFields.find((entry) => entry.key === key);
    assert.ok(field, key);
    assert.notEqual(field.sectionId, "room", key);
  }
}

function assertSections(schema, locale) {
  const sections = new Map(schema.sections.map((section) => [section.id, section]));
  assert.equal(sections.get("access")?.title, locale === "zh-CN" ? "管理权限" : "Administration & Permissions");
  assert.equal(sections.get("runtime")?.title, locale === "zh-CN" ? "运行与高级" : "Runtime & Advanced");
  for (const id of ["admin", "join", "admin_role", "friend_role", "guest_role", "visitor_role"]) {
    if (sections.has(id)) assert.equal(sections.get(id).parentId, "access", id);
  }
  for (const id of ["advanced", "performance", "host", "raw", "services"]) {
    if (sections.has(id)) assert.equal(sections.get(id).parentId, "runtime", id);
  }
}

function assertFieldGroups(definition, schema, locale, t) {
  for (const [sectionId, fields] of Map.groupBy(schema.fields, (field) => field.sectionId)) {
    const groups = definition.buildFieldGroups(sectionId, fields, locale, t);
    const rendered = groups.flatMap((group) => group.fields.map((field) => field.key));
    const keys = fields.map((field) => field.key);
    if (sectionId === "room") {
      assert.equal(groups.length, 1, "Room settings share one form");
      assert.ok(!groups[0].title, "The room form should not repeat the section heading");
      assert.deepEqual(rendered, keys);
    } else {
      assert.deepEqual(rendered.toSorted(), keys.toSorted(), sectionId);
    }
    for (const group of groups) {
      assert.doesNotMatch([group.title, group.description].join(" "),
        /workflow group yet|without a dedicated|do not have a dedicated|暂时还没有|尚未.*分组/, sectionId);
    }
  }
}

function escapeHtml(text) {
  return text.replace(/[&<>"']/g, (character) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#x27;"
  })[character]);
}

function assertNavigationHelp(nodes) {
  for (const node of nodes) {
    assert.ok(node.description?.trim(), node.id);
    assert.notEqual(node.description.trim(), node.title.trim(), node.id);
    const html = renderToStaticMarkup(React.createElement(ConfigurationSectionNavigation, {
      roots: [node], selectedSectionId: node.id, ariaLabel: "Configuration categories", onSelectSection() {}
    }));
    const descriptionId = html.match(/aria-describedby="([^"]+)"/)?.[1];
    assert.ok(descriptionId, node.id);
    const text = escapeHtml(node.description.trim());
    assert.ok(html.includes(
      `<span id="${descriptionId}" class="configuration-field-help-a11y" role="tooltip">${text}</span>`
    ), node.id);
    assert.doesNotMatch(html, / title="/, node.id);
    assertNavigationHelp(node.children);
  }
}

const moduleIds = listSettingsModuleIds();
test("room control expectations cover every registered game", () => {
  assert.deepEqual(Object.keys(roomControls).sort(), moduleIds);
  for (const moduleId of Object.keys(misplacedControls)) assert.ok(moduleIds.includes(moduleId), moduleId);
});

for (const moduleId of moduleIds) {
  const details = { summary: { id: moduleId, name: moduleId },
    schema_json: fs.readFileSync(path.join(modulesRoot, moduleId, "schema.json"), "utf8") };
  for (const [locale, catalog] of [["zh-CN", ZH_CN_MESSAGES], ["en-US", EN_US_MESSAGES]]) {
    test(`${moduleId} ${locale}: room controls, category hierarchy, field groups and accessible help`, () => {
      const t = (key, params, fallback) => String(catalog[key] ?? fallback ?? key)
        .replace(/\{\s*([\w.]+)\s*\}/g, (match, name) => params?.[name] ?? match);
      const schema = parseGuidedSettingsSchema(details, locale, t);
      assert.equal(schema.parseError, null);
      const model = buildConfigurationWorkspaceModel(schema);
      assertRoomControls(moduleId, model, schema, locale);
      assertSections(schema, locale);
      assertFieldGroups(resolveSettingsModuleDefinition(moduleId), schema, locale, t);
      const navigation = configurationNavigationRoots(model.roots);
      assert.ok(navigation.length > 0);
      assertNavigationHelp(navigation);
    });
  }
}
