const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
require("./helpers/register-configuration-imports.cjs");

const { validateUnturnedLobbyLinks, applyUnturnedSettingsPatch } = require("../src/views/settings/modules/unturned-native-settings.ts");
const { parseGuidedSettingsSchema, isOptionalBooleanOverride, readGuidedFieldValue } = require("../src/views/settings/guided-settings.ts");
const { buildConfigurationWorkspaceModel } = require("../src/views/settings/configuration-workspace-model.ts");
const { unturnedSettingsDefinition } = require("../src/views/settings/modules/unturned.ts");
const moduleRoot = path.resolve(__dirname, "../../../modules/unturned");
const schemaJson = fs.readFileSync(path.join(moduleRoot, "schema.json"), "utf8");
const schema = JSON.parse(schemaJson);
const t = (_key, _parameters, fallback) => fallback;

test("native overrides appear once in Configuration and inherit game settings until edited", () => {
  const parsed = parseGuidedSettingsSchema({ summary: { id: "unturned", name: "Unturned" }, schema_json: schemaJson });
  assert.equal(parsed.parseError, null);
  const model = buildConfigurationWorkspaceModel(parsed);
  const fieldsByKey = new Map(parsed.fields.map((field) => [field.key, field]));
  const owners = new Map(model.items.map((item) => [item.fieldKey, item.owner]));
  const overrides = Object.entries(schema.properties).filter(([, property]) => property["x-lsgm-default-source"] === "native_mode_and_level");
  const fixtureDir = path.join(moduleRoot, "config-fixtures");
  const expected = fs.readdirSync(fixtureDir).filter((name) => name.endsWith(".json"))
    .flatMap((name) => JSON.parse(fs.readFileSync(path.join(fixtureDir, name), "utf8")).classifications.editable)
    .filter((name) => name.startsWith("native_config_"));
  assert.deepEqual(overrides.map(([, p]) => `${p["x-lsgm-source"]}.${p["x-lsgm-source-key"]}`).sort(), expected.sort());
  for (const [key, property] of overrides) {
    const field = fieldsByKey.get(key);
    assert.ok(field, key);
    assert.equal(property.default, undefined, key);
    assert.equal(owners.get(key), "configuration", key);
    assert.equal(field.sectionId, property["x-lsgm-section"], key);
    if (field.type === "boolean") {
      assert.equal(isOptionalBooleanOverride(field), true, key);
      assert.equal(readGuidedFieldValue(field, {}), undefined, key);
    }
  }
  const ice = fieldsByKey.get("native_server_disable_ice");
  assert.equal(ice?.sectionId, "network");
  assert.equal(ice.type, "boolean");
  for (const [section, fields] of Object.entries(Object.groupBy(parsed.fields, (field) => field.sectionId))) {
    if (section === "room") continue;
    const groups = unturnedSettingsDefinition.buildFieldGroups(section, fields, "en", t);
    const keys = groups.flatMap((group) => group.fields.map((field) => field.key));
    assert.equal(new Set(keys).size, keys.length, section);
    assert.deepEqual([...keys].sort(), fields.map((field) => field.key).sort(), section);
  }
});

test("clearing optional overrides deletes the manager setting while false and zero remain explicit", () => {
  const before = { native_browser_thumbnail: "https://example.test/x", browser_links_json: "[]", native_browser_monetization: "Any", native_items_spawn_chance: 2, native_items_has_durability: true, password: "" };
  const next = applyUnturnedSettingsPatch(before, { native_browser_thumbnail: "", browser_links_json: undefined, native_browser_monetization: "", native_items_spawn_chance: undefined, native_items_has_durability: false });
  assert.deepEqual(next, { native_items_has_durability: false, password: "" });
  assert.equal(before.native_items_spawn_chance, 2);
  assert.equal(applyUnturnedSettingsPatch(next, { native_items_spawn_chance: 0 }).native_items_spawn_chance, 0);
  assert.equal(schema.properties.native_browser_monetization.enum[0], "");
});

test("lobby links validate exact shape, UTF-8 bounds, protocol and control characters", () => {
  const validate = (value) => validateUnturnedLobbyLinks(value, t);
  assert.equal(validate(undefined), undefined);
  assert.equal(validate(""), undefined);
  assert.equal(validate(JSON.stringify([{ Message: "规则\n引号\"", URL: "https://example.test/rules" }])), undefined);
  assert.equal(validate("[]"), undefined);
  for (const value of ["{}", "[null]", " ", JSON.stringify([{ Message: "x", URL: "file:///x" }]), JSON.stringify([{ Message: "x", URL: "https://x\ny" }]), JSON.stringify([{ Message: "界".repeat(342), URL: "https://example.test" }]), JSON.stringify([{ Message: "x", URL: "https://example.test", Extra: true }]), JSON.stringify(Array.from({ length: 33 }, () => ({ Message: "x", URL: "https://example.test" })))]) {
    assert.equal(typeof validate(value), "string", value.slice(0, 50));
  }
});

test("an untouched optional links field passes the real empty-form read and module validation chain", () => {
  const parsed = parseGuidedSettingsSchema({ summary: { id: "unturned", name: "Unturned" }, schema_json: schemaJson });
  const field = parsed.fields.find((field) => field.key === "browser_links_json");
  const settings = { internet_server: false };
  const value = readGuidedFieldValue(field, settings);
  assert.equal(value, "");
  assert.equal(unturnedSettingsDefinition.getFieldValidationMessage({ field, value, settings, locale: "en", t }), undefined);
  assert.equal(applyUnturnedSettingsPatch(settings, { browser_links_json: value }).browser_links_json, undefined);
});
