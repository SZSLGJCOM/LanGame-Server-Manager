const assert = require("node:assert/strict");
const test = require("node:test");

require("./helpers/register-mock-imports.cjs");
require.extensions[".css"] = (module) => module._compile("", module.filename);

const { invokeMock } = require("../src/api-mock.ts");
test.before(async () => {
  const status = await invokeMock("ensure_steamcmd_ready", { operationId: "fixture-steamcmd-ready" });
  assert.equal(status.ready, true);
});
const preview = (instanceId) => invokeMock("preview_dontstarve_world_start", { instanceId });

test("DST preview fixtures distinguish each shard and retain saved settings", async () => {
  for (const [fixture, expected] of [
    ["new", ["new", "new"]],
    ["existing", ["existing", "existing"]],
    ["mixed", ["existing", "new"]],
    ["unrecognized", ["unrecognized", "unrecognized"]]
  ]) {
    global.window = { location: { search: `?dstWorld=${fixture}` } };
    const result = await preview("srv-dst-terminal-error");
    const details = await invokeMock("read_instance_details_from_storage", { instanceId: "srv-dst-terminal-error" });
    assert.deepEqual(result.shards.map((shard) => shard.state), expected);
    assert.deepEqual(result.shards.map((shard) => shard.shard), ["Master", "Caves"]);
    assert.equal(result.settings_json, details.settings_json);
    assert.equal(result.instance_id, details.summary.id);
  }
  delete global.window;
});

test("fresh DST mock instances are new and acquire saves after a successful start", async () => {
  const created = await invokeMock("create_instance_record", { input: { module_id: "dontstarve", name: "Preview test" } });
  const instanceId = created.summary.id;
  assert.ok((await preview(instanceId)).shards.every((shard) => shard.state === "new"));
  await invokeMock("install_module_game", { moduleId: "dontstarve" });
  await invokeMock("start_instance_process", { instanceId });
  assert.ok((await preview(instanceId)).shards.every((shard) => !shard.enabled || shard.state === "existing"));
  await invokeMock("delete_instance_record", { instanceId });
});

test("world preview rejects other game instances", async () => {
  await assert.rejects(preview("srv-minecraft-1"), /not a Don't Starve Together server/);
});

test("disabled cave worlds remain new after a master-only mock start", async () => {
  const { MockDstWorldStateStore } = require("../src/api-mock/dst-world-state.ts");
  const store = new MockDstWorldStateStore();
  const details = await invokeMock("read_instance_details_from_storage", { instanceId: "srv-dst-terminal-error" });
  details.settings_json = JSON.stringify({ ...JSON.parse(details.settings_json), enable_caves: false });
  store.create(details.summary.id);
  store.start(details);
  assert.deepEqual(store.preview(details).shards, [
    { shard: "Master", state: "existing", enabled: true },
    { shard: "Caves", state: "new", enabled: false }
  ]);
});

test("Island Adventures mock preview carries all four shards through new-world generation", async () => {
  const { MockDstWorldStateStore } = require("../src/api-mock/dst-world-state.ts");
  const store = new MockDstWorldStateStore();
  const details = await invokeMock("read_instance_details_from_storage", { instanceId: "srv-dst-terminal-error" });
  details.settings_json = JSON.stringify({ shard_layout: "island_adventures", enable_caves: false });
  store.create(details.summary.id);
  assert.deepEqual(store.preview(details).shards.map((shard) => [shard.shard, shard.state, shard.enabled]),
    ["Master", "Caves", "Islands", "Volcano"].map((shard) => [shard, "new", true]));
  store.start(details);
  assert.ok(store.preview(details).shards.every((shard) => shard.state === "existing" && shard.enabled));
});

test("mock start rejects confirmed settings or world state that changed after review", async () => {
  const created = await invokeMock("create_instance_record", { input: { module_id: "dontstarve", name: "Atomic confirmation" } });
  const instanceId = created.summary.id;
  const expectedWorldStart = await preview(instanceId);
  const incorrectSettings = { ...expectedWorldStart, settings_json: "{}" };
  await assert.rejects(invokeMock("start_instance_process", { instanceId, expectedWorldStart: incorrectSettings }), /dst_world_start_changed/);
  const stopped = await invokeMock("read_instance_details_from_storage", { instanceId });
  assert.equal(stopped.summary.status, "Stopped");
  assert.deepEqual(await preview(instanceId), expectedWorldStart, "rejected settings must not generate any shard");
  await invokeMock("start_instance_process", { instanceId, expectedWorldStart });
  await invokeMock("stop_instance_process", { instanceId });
  const generatedWorld = await preview(instanceId);
  assert.notDeepEqual(generatedWorld.shards, expectedWorldStart.shards);
  await assert.rejects(invokeMock("start_instance_process", { instanceId, expectedWorldStart }), /dst_world_start_changed/);
  assert.deepEqual(await preview(instanceId), generatedWorld, "a stale preview must leave existing shards intact");
  await invokeMock("delete_instance_record", { instanceId });
});
