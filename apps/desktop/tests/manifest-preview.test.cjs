const assert = require("node:assert/strict");
const test = require("node:test");
require("./helpers/register-mock-imports.cjs");
const { invokeMock } = require("../src/api-mock.ts");

async function create(moduleId) {
  const { summary } = await invokeMock("create_instance_record", {
    input: { module_id: moduleId, name: "Preview Room" }
  });
  return invokeMock("read_instance_details_from_storage", { instanceId: summary.id });
}

async function preview(moduleId, saveSuffix, changes) {
  const details = await create(moduleId);
  const instanceId = details.summary.id;
  const root = `D:/LanGame/instances/${instanceId}`;
  assert.equal(details.saves_path, `${root}/${saveSuffix}`);
  const settings = { ...JSON.parse(details.settings_json), ...changes };
  const ports = { game: 31000, query: 31001, ping: 31002 };
  const updated = await invokeMock("update_instance_record_if_current", {
    input: {
      id: instanceId, bind_ip: "192.0.2.14", auto_backup_on_stop: true, backup_retention_count: 5,
      ports: details.ports.map(port => ({ ...port, port: ports[port.name] })).reverse(),
      settings_json: JSON.stringify(settings)
    },
    expectedSettingsJson: details.settings_json
  });
  assert.equal(updated.saves_path, details.saves_path);
  assert.equal(updated.backup_uses_declared_saves_path, true);
  const plan = await invokeMock("preview_instance_launch", { instanceId });
  assert.equal(plan.install_root, `${root}/runtime`);
  assert.deepEqual(plan.environment, {});
  assert.doesNotMatch(plan.command_line, /--instance=|--bind=|--port=|\{\{/);
  for (const secret of [settings.server_password, settings.admin_password]) {
    if (secret) assert.equal(JSON.stringify(plan).includes(secret), false, "preview must omit credentials");
  }
  return { root, ...plan };
}

test("Bellwright mirrors native ports, settings and Unreal quoting without the private password environment", async () => {
  const plan = await preview("bellwright", "data/Saved/SaveGames", {
    server_name: "Co-op room", world_save_name: "Village,01", max_players: 9,
    server_fps_cap: 45, server_password: "fixture-server-password"
  });
  assert.equal(plan.working_directory, `${plan.install_root}/Bellwright/Binaries/Win64`);
  assert.equal(plan.executable_path, `${plan.working_directory}/BellwrightServer-Win64-Shipping.exe`);
  assert.deepEqual(plan.args, [
    "Karvenia_08?listen", "-log", "-FORCELOGFLUSH", "-PlatformMode=Steam", "-SteamServer=1",
    "-SteamGSGameDir=", "-SteamGSProductName=Bellwright", "-SteamGSGameDesc=Bellwright",
    "-ServerName=Co-op room", "-SaveFile=Village,01", `-UserDir=${plan.root}/data`,
    `-ModsDir=${plan.root}/data/Mods`, "MaxSessionPlayers=9", "-Port=31000",
    "-QueryPort=31001", "-PingPort=31002", "-ServerFpsCap=45"
  ]);
  assert.ok(plan.command_line.includes(String.raw`"-ServerName=Co-op room" "-SaveFile=\"Village,01\""`));
});

test("StarRupture keeps saves under the instance runtime and the private console in its launch options", async () => {
  const plan = await preview("starrupture", "runtime/StarRupture/Saved/SaveGames", {});
  assert.equal(plan.working_directory, plan.install_root);
  assert.deepEqual(plan.args, [
    "-Log", "-unattended", "-stdout", "-FullStdOutLogOutput", "-port=31000",
    "-MULTIHOME=192.0.2.14", "-RCWebControlDisable", "-NewConsole"
  ]);
});

test("Arma Reforger keeps the profile, log directory and server.json in the instance", async () => {
  const plan = await preview("armareforger", "data/profile/.save/game", {
    server_password: "fixture-server-password", max_fps: 48
  });
  assert.equal(plan.working_directory, plan.install_root);
  assert.deepEqual(plan.args, [
    "-config", `${plan.root}/config/server.json`, "-profile", `${plan.root}/data`,
    "-logsDir", `${plan.root}/data/native-logs`, "-maxFPS", "48", "-noThrow", "-autoshutdown"
  ]);
});

test("ICARUS uses the Prospects folder and forwards only the public Steam name and network options", async () => {
  const plan = await preview("icarus", "data/Saved/PlayerData/DedicatedServer/Prospects", {
    server_name: "Co-op)01", server_password: "fixture-server-password"
  });
  assert.equal(plan.working_directory, `${plan.install_root}/Icarus/Binaries/Win64`);
  assert.deepEqual(plan.args, [
    "-log", "-FORCELOGFLUSH", `-UserDir=${plan.root}/data`, "-SteamServerName=Co-op)01",
    "-PORT=31000", "-QueryPort=31001", "-MULTIHOME=192.0.2.14"
  ]);
  assert.ok(plan.command_line.includes(String.raw`"-SteamServerName=\"Co-op)01\""`));
});

test("the mock command API rejects Unreal shutdown transport before logging and preserves dedicated actions", async () => {
  await invokeMock("ensure_steamcmd_ready", { operationId: "preview-steamcmd" });
  for (const moduleId of ["starrupture", "windrose", "runescapedragonwilds"]) {
    await invokeMock("install_module_game", { moduleId });
    const { summary: { id: instanceId } } = await create(moduleId);
    await invokeMock("start_instance_process", { instanceId });
    const readLog = () => invokeMock("read_instance_log_document_from_storage", { instanceId });
    const initial = await readLog();
    for (const api of ["send_instance_runtime_command", "send_instance_gm_command"]) {
      for (const command of ["status", "quit"]) {
        await assert.rejects(invokeMock(api, {
          input: { instanceId, command, transport: " UNREAL_CONSOLE " }
        }), /unsupported runtime command transport .*unreal_console/);
      }
    }
    assert.deepEqual((await readLog()).lines, initial.lines);
    if (moduleId !== "starrupture") {
      const saved = await invokeMock("send_instance_runtime_command", {
        input: { instanceId, runtimeActionId: "save_world" }
      });
      assert.equal(saved.command, "save");
    }
    const stopped = await invokeMock("stop_instance_process", { instanceId });
    assert.equal(stopped.summary.status, "Stopped");
    assert.equal(stopped.exit_code, 0);
  }
});
