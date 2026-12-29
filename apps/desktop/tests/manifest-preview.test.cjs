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

async function preview(moduleId, saveSuffix, changes, { declaredSavesPath = true } = {}) {
  const details = await create(moduleId);
  const instanceId = details.summary.id;
  const root = `D:/LanGame/instances/${instanceId}`;
  assert.equal(details.saves_path, `${root}/${saveSuffix}`);
  const settings = { ...JSON.parse(details.settings_json), ...changes };
  const ports = { game: 31000, transport: 31000, rcon: 31000, query: 31001, ping: 31002 };
  const updated = await invokeMock("update_instance_record_if_current", {
    input: {
      id: instanceId, bind_ip: "192.0.2.14", auto_backup_on_stop: details.auto_backup_on_stop, backup_retention_count: 5,
      ports: details.ports.map(port => ({ ...port, port: ports[port.name] })).reverse(),
      settings_json: JSON.stringify(settings)
    },
    expectedSettingsJson: details.settings_json
  });
  assert.equal(updated.saves_path, details.saves_path);
  assert.equal(updated.backup_uses_declared_saves_path, declaredSavesPath);
  const plan = await invokeMock("preview_instance_launch", { instanceId });
  assert.equal(plan.install_root, `${root}/runtime`);
  assert.deepEqual(plan.environment, {});
  assert.doesNotMatch(plan.command_line, /--instance=|--bind=|--port=|\{\{/);
  for (const secret of [settings.server_password, settings.admin_password, settings.rcon_password]) {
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

test("Garry's Mod selects the Sandbox persistence page before loading the chosen map", async () => {
  const plan = await preview("garrysmod", "runtime/garrysmod/data", {
    map: "gm_flatgrass", game_mode: "sandbox", sbox_persist: "friends_1",
    max_players: 10, server_password: "fixture-server-password"
  });
  assert.equal(plan.working_directory, plan.install_root);
  assert.equal(plan.executable_path, `${plan.install_root}/srcds_console_win64.exe`);
  assert.deepEqual(plan.args, [
    "-console", "-game", "garrysmod", "-nohltv", "-nomaster", "-strictportbind",
    "-ip", "192.0.2.14", "-port", "31000", "+sv_lan", "1", "-noconclr",
    "+servercfgfile", "langame.cfg", "+maxplayers", "10", "+gamemode", "sandbox",
    "+sbox_persist", "friends_1", "+map", "gm_flatgrass"
  ]);
});

test("Garry's Mod sets Workshop policy and collection before selecting a mode or map", async () => {
  const plan = await preview("garrysmod", "runtime/garrysmod/data", {
    workshop_collection_id: "157384458", workshop_auto_update: false, workshop_item_ids: "123277559\n111412589"
  });
  const at = plan.args.indexOf("+host_workshop_autoupdate");
  assert.ok(at > 0 && at < plan.args.indexOf("+gamemode"));
  assert.deepEqual(plan.args.slice(at, at + 4), ["+host_workshop_autoupdate", "0", "+host_workshop_collection", "157384458"]);
  assert.doesNotMatch(plan.command_line, /123277559|111412589/);
  await assert.rejects(preview("garrysmod", "runtime/garrysmod/data", {
    workshop_collection_id: "157384458\n+map another"
  }));
});

test("Left 4 Dead 2 selects a LAN mode before the map and keeps both passwords out of the preview", async () => {
  const plan = await preview("left4dead2", "saves", {
    map: "c2m1_highway", game_mode: "realism", server_password: "fixture-server-password"
  });
  assert.equal(plan.working_directory, plan.install_root);
  assert.equal(plan.executable_path, `${plan.install_root}/srcds.exe`);
  assert.deepEqual(plan.args, [
    "-console", "-game", "left4dead2", "-nohltv", "-nomaster", "-condebug", "-strictportbind",
    "-ip", "192.0.2.14", "-port", "31000", "+sv_lan", "1", "+servercfgfile", "langame.cfg",
    "+mp_gamemode", "realism", "+map", "c2m1_highway"
  ]);
});

test("Bedrock loads server.properties and worlds from its instance without Java or placeholder arguments", async () => {
  const plan = await preview("minecraftbedrock", "runtime/worlds", { level_name: "Bedrock 2" });
  assert.equal(plan.working_directory, plan.install_root);
  assert.equal(plan.executable_path, `${plan.install_root}/bedrock_server.exe`);
  assert.deepEqual(plan.args, []);
  assert.equal(plan.command_line, plan.executable_path);
});

test("Space Engineers launches its 64-bit server with the selected instance, address, port and player limit", async () => {
  const plan = await preview("spaceengineers", "data/Saves", { max_players: 12, world_name: "Lunar Station" });
  assert.equal(plan.working_directory, `${plan.install_root}/DedicatedServer64`);
  assert.equal(plan.executable_path, `${plan.working_directory}/SpaceEngineersDedicated.exe`);
  assert.deepEqual(plan.args, [
    "-console", "-path", `${plan.root}/data`, "-ignorelastsession", "-ip", "192.0.2.14",
    "-port", "31000", "-maxPlayers", "12"
  ]);
});

test("The Isle uses the Evrima shipping binary with an isolated user directory and no credentials in launch arguments", async () => {
  const details = await create("theisle");
  assert.deepEqual(details.ports.map(({ name, protocol, port }) => [name, protocol, port]), [["game", "udp", 7777]]);
  const plan = await preview("theisle", "data/Saved/PlayerData", {
    server_name: "Fern Valley", server_password: "fixture-server-password", max_players: 42
  });
  assert.equal(plan.working_directory, `${plan.install_root}/TheIsle/Binaries/Win64`);
  assert.equal(plan.executable_path, `${plan.working_directory}/TheIsleServer-Win64-Shipping.exe`);
  assert.deepEqual(plan.args, [
    "-log", "-unattended", "-NoCrashDialog", "-FORCELOGFLUSH", "-NewConsole", "-stdout", "-FullStdOutLogOutput", "-Port=31000",
    "-MULTIHOME=192.0.2.14", `-UserDir=${plan.root}/data`
  ]);
});

test("Tabletop Simulator keeps relay ports empty and expands only the selected hosting options", async () => {
  const details = await create("tabletopsimulator");
  assert.deepEqual(details.ports, []);
  const options = { declaredSavesPath: false };
  const defaults = await preview("tabletopsimulator", "saves", {}, options);
  assert.equal(defaults.working_directory, defaults.install_root);
  assert.equal(defaults.executable_path, `${defaults.install_root}/Tabletop Simulator.exe`);
  assert.deepEqual(defaults.args, [
    "-batchmode", "-nographics", "-ttsServerPrivate", "-ttsApiConfig", `${defaults.root}/data/tts-api.json`,
    "-logFile", `${defaults.root}/logs/TabletopSimulator.log`
  ]);
  assert.ok(defaults.command_line.startsWith(`"${defaults.executable_path}" `));
  const plan = await preview("tabletopsimulator", "saves", {
    private_server: false, admin_steam_ids: "76561197960265729\r\n76561197960265730,76561197960265729", server_country: "gb",
    workshop_item_id: "4294967296"
  }, options);
  assert.deepEqual(plan.args, [
    "-batchmode", "-nographics", "-ttsServerAdmins", "76561197960265729,76561197960265730,76561197960265729",
    "-ttsServerCountry", "gb", "-ttsServerWorkshopMod", "4294967296", "-ttsApiConfig", `${plan.root}/data/tts-api.json`,
    "-logFile", `${plan.root}/logs/TabletopSimulator.log`
  ]);
});

test("Tabletop Simulator preview defaults to private and rejects malformed saved options", async () => {
  const { mockInstancePaths, mockManifestLaunch } = require("../src/api-mock/manifest-preview.ts");
  const module = await invokeMock("read_module_details", { moduleId: "tabletopsimulator" });
  const details = await create("tabletopsimulator");
  const paths = mockInstancePaths(details.summary.id);
  const render = settings => mockManifestLaunch(module, details, settings, paths, module.process.executable);
  assert.ok(render({}).args.includes("-ttsServerPrivate"));
  assert.ok(!render({ private_server: false }).args.includes("-ttsServerPrivate"));
  for (const invalid of [
    { private_server: "false" }, { server_country: "USA" }, { server_country: null },
    { workshop_item_id: "123456\n-logFile" }, { workshop_item_id: "18446744073709551616" },
    { admin_steam_ids: "76561197960265728" }, { admin_steam_ids: Array(25).fill("76561197960265729").join("\n") }
  ]) assert.throws(() => render(invalid), /Invalid Tabletop Simulator launch settings/);
});

test("the mock command API rejects Unreal shutdown transport before logging and preserves dedicated actions", async () => {
  await invokeMock("ensure_steamcmd_ready", { operationId: "preview-steamcmd" });
  for (const moduleId of ["starrupture", "windrose", "runescapedragonwilds", "theisle"]) {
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
      if (moduleId === "theisle") {
        for (const transport of [undefined, "stdin", "source_rcon"]) {
          await assert.rejects(invokeMock(api, {
            input: { instanceId, command: "status", transport }
          }), /The Isle reserves its console for shutdown/);
        }
      }
    }
    assert.deepEqual((await readLog()).lines, initial.lines);
    if (moduleId === "windrose" || moduleId === "runescapedragonwilds") {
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
