import type { InstanceDetails, InstanceSummary, ModuleDetails } from "../types";
import { tabletopAdminArgument } from "../domain/player-access";
import { isWorkshopId } from "../domain/workshop-id";
import { parseMockStorageFromModuleToml } from "./module-manifest";

// Only these public settings may be interpolated into displayed arguments.
// Credentials belong to native config files or the private process environment.
const publicLaunchSettings = new Map<string, readonly string[]>([
  ["armareforger", ["max_fps"]],
  ["bellwright", ["server_name", "world_save_name", "max_players", "server_fps_cap"]],
  ["garrysmod", ["max_players", "game_mode", "sbox_persist", "map", "workshop_collection_id", "workshop_auto_update"]],
  ["icarus", ["server_name"]],
  ["left4dead2", ["game_mode", "map"]],
  ["minecraftbedrock", []],
  ["spaceengineers", ["max_players"]],
  ["starrupture", []],
  ["tabletopsimulator", ["private_server", "admin_steam_ids", "server_country", "workshop_item_id"]],
  ["theisle", []]
]);

export function mockInstancePaths(instanceId: string) {
  const instanceRoot = `D:/LanGame/instances/${instanceId}`;
  return {
    instance_root: instanceRoot,
    install_root: `${instanceRoot}/runtime`,
    config_dir: `${instanceRoot}/config`,
    data_dir: `${instanceRoot}/data`,
    logs_dir: `${instanceRoot}/logs`
  };
}

function pathTokens(paths: ReturnType<typeof mockInstancePaths>) {
  return new Map<string, unknown>(Object.entries(paths).map(([name, value]) => [`paths.${name}`, value]));
}

function render(template: string, values: Map<string, unknown>): string {
  return template.replace(/\{\{([^{}]+)\}\}/g, (_, token: string) => {
    const value = values.get(token.trim());
    if (typeof value !== "string" && typeof value !== "number") {
      throw new Error(`Unsupported or missing mock preview value: ${token}`);
    }
    return String(value);
  });
}

export function mockManifestSavesPath(summary: Pick<InstanceSummary, "id" | "module_id">) {
  if (!publicLaunchSettings.has(summary.module_id) || summary.module_id === "tabletopsimulator") return undefined;
  const template = parseMockStorageFromModuleToml(summary.module_id)?.saves_path_template;
  if (!template) throw new Error(`Missing save path template for ${summary.module_id}`);
  return render(template, pathTokens(mockInstancePaths(summary.id)));
}

function garrysModWorkshopArgs(values: Map<string, unknown>): string[] {
  const update = values.get("settings.workshop_auto_update");
  const collection = values.get("settings.workshop_collection_id");
  if ((update !== undefined && typeof update !== "boolean") ||
      (collection !== undefined && collection !== "" && !isWorkshopId(collection))) {
    throw new Error("Invalid Garry's Mod Workshop settings");
  }
  return [
    ...(update === false ? ["+host_workshop_autoupdate", "0"] : []),
    ...(collection ? ["+host_workshop_collection", collection] : [])
  ];
}

function tabletopLaunchArgs(values: Map<string, unknown>): string[] {
  const privateServer = values.get("settings.private_server");
  const roster = values.get("settings.admin_steam_ids");
  const admins = typeof roster === "string" ? tabletopAdminArgument(roster) : roster === undefined ? "" : null;
  const country = values.get("settings.server_country");
  const workshop = values.get("settings.workshop_item_id");
  if ((privateServer !== undefined && typeof privateServer !== "boolean") || admins === null ||
      (workshop !== undefined && workshop !== "" && !isWorkshopId(workshop)) ||
      (country !== undefined && (typeof country !== "string" || !/^(?:[A-Za-z]{2})?$/.test(country)))) {
    throw new Error("Invalid Tabletop Simulator launch settings");
  }
  return [
    ...(privateServer !== false ? ["-ttsServerPrivate"] : []),
    ...(admins ? ["-ttsServerAdmins", admins] : []),
    ...(country ? ["-ttsServerCountry", country] : []),
    ...(workshop ? ["-ttsServerWorkshopMod", workshop] : [])
  ];
}

function quoteArgument(argument: string): string {
  // Preserve the same literal quotes as app-runtime's Unreal argv handling.
  const option = /^(-(?:ServerName|SteamServerName|SaveFile|UserDir|ModsDir))=(.*)$/i.exec(argument);
  if (option && /[,)]/.test(option[2]) && !option[2].includes(" ")) {
    argument = `${option[1]}="${option[2]}"`;
  }
  if (argument && !/[\s"]/.test(argument)) return argument;
  return `"${argument.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, "$1$1")}"`;
}

export function mockManifestLaunch(
  module: ModuleDetails,
  details: InstanceDetails,
  settings: Record<string, unknown>,
  paths: ReturnType<typeof mockInstancePaths>,
  executable: string
) {
  const keys = publicLaunchSettings.get(module.summary.id);
  if (!keys) return undefined;
  const process = module.process;
  // Bedrock reads its configuration entirely from the instance directory.
  if (!process?.working_directory_template || !process.args_template ||
      (!process.args_template.length && module.summary.id !== "minecraftbedrock")) {
    throw new Error(`Missing launch template for ${module.summary.id}`);
  }
  const values = pathTokens(paths);
  values.set("instance.bind_ip", details.summary.bind_ip);
  for (const { name, port } of details.ports) values.set(`ports.${name}.port`, port);
  for (const key of keys) values.set(`settings.${key}`, settings[key]);
  const args = process.args_template.flatMap(template => {
    if (module.summary.id === "garrysmod" && template === "{{garrysmod.workshop_args}}") {
      return garrysModWorkshopArgs(values);
    }
    if (module.summary.id === "tabletopsimulator" && template === "{{tabletopsimulator.launch_args}}") {
      return tabletopLaunchArgs(values);
    }
    return [render(template, values)];
  });
  return {
    args,
    working_directory: render(process.working_directory_template, values),
    command_line: [executable, ...args].map(quoteArgument).join(" ")
  };
}
