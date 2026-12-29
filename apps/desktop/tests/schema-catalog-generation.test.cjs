const assert = require("node:assert/strict");
const test = require("node:test");
const {
  addGeneratedSettingsEntry, mergeModuleCatalog, parseGeneratedChunk, collectCatalogOverrides, omitOverriddenMessages
} = require("../scripts/generate_i18n_schema_catalogs.cjs");

test("generated fallbacks omit only keys overridden later in the runtime locale", () => {
  const earlier = { shared: "Earlier catalog", earlierOnly: "Earlier help" };
  const generated = { shared: "Schema help", authored: "Generated help", missing: "Fallback", blank: "Fallback" };
  const authored = { authored: "Authored help", blank: "" };
  const source = `
    import { EARLIER } from "./earlier";
    import { GENERATED } from "./generated";
    import { COPY as AUTHORED } from "./authored";
    export const MESSAGES = { ...EARLIER, ...GENERATED, ...AUTHORED };
  `;
  const overrides = collectCatalogOverrides(source, "GENERATED", (file, name) => {
    assert.equal(file, "./authored");
    assert.equal(name, "COPY");
    return authored;
  });
  assert.deepEqual(Object.fromEntries(overrides), authored);
  const fallback = omitOverriddenMessages(generated, overrides);
  assert.deepEqual(fallback, { shared: "Schema help", missing: "Fallback" });
  assert.deepEqual({ ...earlier, ...fallback, ...authored }, { ...earlier, ...generated, ...authored });
  assert.throws(() => collectCatalogOverrides("export const MESSAGES = {};", "GENERATED", () => authored),
    /Missing generated catalog spread/);
});

test("scoped schema generation removes withdrawn help and preserves other modules", () => {
  const catalog = mergeModuleCatalog({
    "settings.schema.arksurvivalevolved.option.title": "Option",
    "settings.schema.arksurvivalevolved.option.description": "Withdrawn source prose",
    "settings.schema.minecraft.option.description": "Independent project help",
    "ark.settings.shared.title": "Shared title"
  }, {
    "settings.schema.arksurvivalevolved.option.title": "Current option"
  }, ["arksurvivalevolved"]);
  assert.equal(catalog["settings.schema.arksurvivalevolved.option.title"], "Current option");
  assert.equal(catalog["settings.schema.arksurvivalevolved.option.description"], undefined);
  assert.equal(catalog["settings.schema.minecraft.option.description"], "Independent project help");
  assert.equal(catalog["ark.settings.shared.title"], "Shared title");
});

test("scoped DST generation retires obsolete workspace labels under its dst prefix", () => {
  const existing = {
    "dst.settings.fieldGroups.advanced.rawmods.description": "Old settings entry",
    "dst.settings.fieldGroups.advanced.rawworld.title": "World files",
    "terraria.settings.groups.runtimeMode": "Startup preferences"
  };
  assert.deepEqual(mergeModuleCatalog(existing, {
    "dst.settings.fieldGroups.advanced.rawworld.title": "Raw world files"
  }, ["dontstarve"]), {
    "dst.settings.fieldGroups.advanced.rawworld.title": "Raw world files",
    "terraria.settings.groups.runtimeMode": "Startup preferences"
  });
  assert.equal(mergeModuleCatalog(existing, {}, ["terraria"])["dst.settings.fieldGroups.advanced.rawmods.description"], "Old settings entry");
});

test("missing field help does not invent a group description or discard existing authored help", () => {
  const key = "settings.schema.arksurvivalevolved.option.description";
  for (const authored of ["Project-authored explanation.", "项目自行编写的说明。"]) {
    const catalog = {};
    addGeneratedSettingsEntry(catalog, key, "");
    assert.equal(catalog[key], undefined);
    catalog[key] = authored;
    addGeneratedSettingsEntry(catalog, key, "");
    addGeneratedSettingsEntry(catalog, key, "Fallback");
    assert.equal(catalog[key], authored);
  }
});

test("scoped generation rejects malformed records instead of silently dropping unrelated messages", () => {
  const chunk = (body) => `export const MESSAGES: MessageCatalog = {\n${body}\n};\n`;
  assert.deepEqual(parseGeneratedChunk(chunk('  "help": "Text with a \\"quote\\"",')), { help: 'Text with a "quote"' });
  assert.throws(() => parseGeneratedChunk(chunk('  "help": unknown,')), /Invalid generated message entry/);
  assert.throws(() => parseGeneratedChunk(chunk('  "help": "one",\n  "help": "two"')), /Duplicate generated message/);
});
