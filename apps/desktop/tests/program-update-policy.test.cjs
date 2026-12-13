const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const { transpileTypeScript } = require("../scripts/typescript_source_tools.cjs");
require.extensions[".ts"] = (module, filename) => module._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
const { readProgramUpdatePolicy, readStartupUpdatePolicies, mergeStartupUpdatePolicy, supportsProgramUpdates,
  supportsModUpdates } = require("../src/views/servers/program-update-policy.ts");

test("existing instances default to automatic and accept each supported maintenance policy", () => {
  assert.equal(readProgramUpdatePolicy({}), "automatic");
  assert.equal(readProgramUpdatePolicy({ program_update: {} }), "automatic");
  for (const policy of ["automatic", "fast", "pinned"]) assert.equal(readProgramUpdatePolicy({ program_update: { policy } }), policy);
  for (const program_update of [null, false, [], "pinned", { policy: null }, { policy: "latest" }, { policy: true }]) {
    assert.throws(() => readProgramUpdatePolicy({ program_update }), /program_update_invalid/);
  }
});

test("program policy changes preserve concurrent game, network, backup and mod settings", () => {
  const baseline = { server_name: "Original", program_update: { policy: "automatic" } };
  const latest = { ...baseline, server_name: "Updated elsewhere", network: { bind_ip: "127.0.0.2" },
    mods: ["123"], backup: { retention: 7 }, program_update: { policy: "automatic" } };
  const merged = mergeStartupUpdatePolicy(latest, baseline, "program", "pinned");
  assert.deepEqual(merged, { ...latest, program_update: { policy: "pinned" } });
  assert.equal(latest.program_update.policy, "automatic", "Merging must not mutate the received snapshot");
});

test("unknown program policy fields are rejected rather than silently enabling updates", () => {
  for (const program_update of [{ polciy: "pinned" }, { policy: "pinned", retained: true }, { policy: "automatic", unknown: null }]) {
    const settings = { program_update };
    assert.throws(() => readProgramUpdatePolicy(settings), /program_update_invalid/);
    assert.throws(() => mergeStartupUpdatePolicy(settings, {}, "program", "automatic"), /program_update_invalid/);
  }
});

test("stale policy writes cannot remove a concurrent version pin, while identical writes are idempotent", () => {
  const before = { server_name: "Keep", program_update: { policy: "automatic" } };
  const pinned = { ...before, program_update: { policy: "pinned" } };
  assert.throws(() => mergeStartupUpdatePolicy(pinned, before, "program", "automatic"), /update_policy_conflict/);
  assert.deepEqual(mergeStartupUpdatePolicy(pinned, before, "program", "pinned"), pinned);
});

test("legacy fast startup keeps both scopes local until either one is edited", () => {
  const legacy = { program_update: { policy: "fast" } };
  assert.deepEqual(readStartupUpdatePolicies(legacy), { program: "fast", mods: "fast" });
  assert.deepEqual(readStartupUpdatePolicies({ ...legacy, mod_update: {} }), { program: "fast", mods: "automatic" });
  for (const program of ["automatic", "pinned"]) {
    const original = { program_update: { policy: program } };
    assert.equal(readStartupUpdatePolicies(original).mods, "automatic");
    assert.deepEqual(mergeStartupUpdatePolicy(original, original, "program", "fast"),
      { program_update: { policy: "fast" }, mod_update: { policy: "automatic" } });
    assert.deepEqual(mergeStartupUpdatePolicy(legacy, legacy, "program", program),
      { program_update: { policy: program }, mod_update: { policy: "fast" } });
  }
  assert.deepEqual(mergeStartupUpdatePolicy(legacy, legacy, "mods", "automatic"),
    { ...legacy, mod_update: { policy: "automatic" } });
});

test("saving one scope preserves concurrent changes to the other and conflicts only on the edited value", () => {
  const baseline = { program_update: { policy: "automatic" }, mod_update: { policy: "automatic" } };
  const localMods = { ...baseline, mod_update: { policy: "fast" }, map: "California 2" };
  assert.deepEqual(mergeStartupUpdatePolicy(localMods, baseline, "program", "pinned"),
    { ...localMods, program_update: { policy: "pinned" } });
  const pinnedProgram = { ...baseline, program_update: { policy: "pinned" } };
  assert.deepEqual(mergeStartupUpdatePolicy(pinnedProgram, baseline, "mods", "fast"),
    { ...pinnedProgram, mod_update: { policy: "fast" } });
  assert.throws(() => mergeStartupUpdatePolicy(localMods, baseline, "mods", "automatic"), /update_policy_conflict/);
  assert.deepEqual(mergeStartupUpdatePolicy(localMods, baseline, "mods", "fast"), localMods);
});

test("invalid stored Mod update settings cannot silently enable updates or be overwritten by a server policy save", () => {
  for (const mod_update of [null, false, [], "fast", { policy: null }, { policy: "pinned" }, { policiy: "fast" },
    { policy: "fast", unknown: true }]) {
    const settings = { mod_update };
    assert.throws(() => readStartupUpdatePolicies(settings), /mod_update_invalid/);
    assert.throws(() => mergeStartupUpdatePolicy(settings, {}, "program", "pinned"), /mod_update_invalid/);
  }
});

test("automatic updates support Steam, Minecraft and verified archives but reject unverified sources", () => {
  const steam = { summary: { steam_app_id: 343050 }, install: { source: "steamcmd" } };
  assert.equal(supportsProgramUpdates(steam), true);
  assert.equal(supportsProgramUpdates({ summary: {}, install: { source: "minecraft_java" } }), true);
  assert.equal(supportsProgramUpdates({ ...steam, install: null }), false);
  assert.equal(supportsProgramUpdates({ summary: {}, install: {} }), false);
  for (const download_url_windows of ["https://example.invalid/server.zip", ""]) {
    assert.equal(supportsProgramUpdates({ ...steam, install: { ...steam.install, download_url_windows } }), false);
  }
  assert.equal(supportsProgramUpdates({ summary: {}, install: { download_url_windows: "https://example.invalid/server.zip",
    download_integrity_windows: { sha256: "a".repeat(64), size: 100 } } }), true);
});

test("a Mod startup policy is available only for manager-updated Workshop and Thunderstore sources", () => {
  const workshop = { provider: "steam", consumer_app_id: 322330 };
  assert.equal(supportsModUpdates({ summary: { id: "dontstarve" }, workshop }), true);
  assert.equal(supportsModUpdates({ summary: { id: "dontstarve" } }), false);
  assert.equal(supportsModUpdates({ summary: { id: "dontstarve" }, workshop: { ...workshop, consumer_app_id: 0 } }), false);
  assert.equal(supportsModUpdates({ summary: { id: "unturned" }, workshop: { ...workshop, consumer_app_id: 304930 } }), false);
  assert.equal(supportsModUpdates({ summary: { id: "rimworld" }, workshop }), false);
  assert.equal(supportsModUpdates({ summary: { id: "valheim" }, mods: { source: { provider: "thunderstore" } } }), true);
  assert.equal(supportsModUpdates({ summary: { id: "minecraft" }, mods: { source: { provider: "modrinth" } } }), false);
  assert.equal(supportsModUpdates({ summary: { id: "scum" }, mods: { manual_staging: {} } }), false);
});
