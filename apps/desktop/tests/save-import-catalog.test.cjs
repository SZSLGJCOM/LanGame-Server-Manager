const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const root = path.resolve(__dirname, "../../..");
const guides = JSON.parse(fs.readFileSync(path.join(__dirname, "../src/save-import/guides.json"), "utf8"));

test("save migration guidance covers every current game module exactly once", () => {
  const modules = fs.readdirSync(path.join(root, "modules"), { withFileTypes: true })
    .filter(entry => entry.isDirectory() && fs.existsSync(path.join(root, "modules", entry.name, "module.toml")))
    .map(entry => entry.name).sort();
  assert.deepEqual(modules, require("../../../scripts/game-module-ids.json"));
  assert.deepEqual(guides.map(guide => guide.moduleId).sort(), modules);
  for (const guide of guides) {
    for (const kind of ["server", "singlePlayer"]) {
      assert.ok(["direct", "conditional", "unsupported", "unverified", "not_applicable"].includes(guide[kind].status), guide.moduleId);
      assert.ok(guide[kind].zh.trim() && guide[kind].en.trim(), guide.moduleId);
    }
    assert.ok(guide.source.zh.trim() && guide.source.en.trim(), guide.moduleId);
    assert.ok(guide.references.length > 0, `${guide.moduleId} must retain its evidence`);
    for (const reference of guide.references) {
      const url = new URL(reference.url);
      assert.equal(url.protocol, "https:");
      assert.equal(url.username + url.password, "");
      assert.ok(reference.label.trim());
    }
  }
});

test("Bedrock imports name the selected world, distinguish Java and keep complete LevelDB data", () => {
  const bedrock = guides.find(item => item.moduleId === "minecraftbedrock");
  const java = guides.find(item => item.moduleId === "minecraft");
  for (const language of ["zh", "en"]) {
    assert.match(bedrock.source[language], /level\.dat/);
    assert.match(bedrock.source[language], /\bdb\b/);
    assert.match(bedrock.source[language], /level_name/);
    assert.ok(bedrock.cautions.some(note => note[language].includes("Java")));
    assert.match(java.source[language], /region/);
  }
});

test("save guidance distinguishes selected worlds and prop pages from shared or transient data", () => {
  const find = id => guides.find(item => item.moduleId === id);
  const props = find("garrysmod");
  const space = find("spaceengineers");
  const tables = find("tabletopsimulator");
  assert.equal(props.server.status, "conditional");
  assert.equal(tables.server.status, "unsupported");
  assert.equal(find("left4dead2").server.status, "not_applicable");
  for (const language of ["zh", "en"]) {
    assert.match(props.source[language], /sbox_persist/);
    assert.match(props.source[language], /garrysmod\/data\/persist/);
    assert.match(props.source[language], /1 MiB/);
    assert.match(space.source[language], /Sandbox\.sbc/);
    assert.match(space.source[language], /SANDBOX_0_0_0_\.sbs\b/);
    assert.match(space.source[language], /world_name/);
    assert.match(tables.server[language], /Windows/);
    assert.match(tables.source[language], /DEDICATED-SERVER-COMMANDS\.txt/);
  }
});

test("Evrima guidance distinguishes whole-player migration from live journals and legacy saves", () => {
  const guide = guides.find(item => item.moduleId === "theisle");
  assert.equal(guide.server.status, "conditional");
  assert.equal(guide.singlePlayer.status, "unsupported");
  for (const language of ["zh", "en"]) {
    assert.match(guide.source[language], /Saved\/PlayerData/);
    assert.match(guide.source[language], /TheIslePersistence\.db\b/);
    assert.match(guide.source[language], /TheIslePersistence\.counter\b/);
    const cautions = guide.cautions.map(note => note[language]).join(" ");
    assert.match(cautions, /PlayerBans\.json/);
    assert.match(cautions, /-wal/);
    assert.match(cautions, /\.sav/);
  }
});

test("ICARUS lobby guidance covers both prospect startup settings in each language", () => {
  const guide = guides.find(item => item.moduleId === "icarus");
  for (const language of ["zh", "en"]) {
    assert.match(guide.server[language], /LoadProspect/);
    assert.match(guide.server[language], /ResumeProspect/);
  }
});

test("file import stays in maintenance and preserves the existing creation flow", () => {
  const maintenance = fs.readFileSync(path.join(__dirname, "../src/views/servers/ServerMaintenanceWorkspace.tsx"), "utf8");
  assert.match(maintenance, /id: "saves"[^\n]*preserveAfterVisit: true/);
  assert.equal((maintenance.match(/<SaveImportPanel\b/g) ?? []).length, 1);
  for (const file of fs.readdirSync(path.join(__dirname, "../src/views"))) {
    if (!/Create.*\.tsx$/.test(file)) continue;
    assert.doesNotMatch(fs.readFileSync(path.join(__dirname, "../src/views", file), "utf8"), /SaveImportPanel/);
  }
});
