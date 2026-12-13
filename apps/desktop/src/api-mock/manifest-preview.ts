import type { InstanceDetails, InstanceSummary, ModuleDetails } from "../types";
import { parseMockStorageFromModuleToml } from "./module-manifest";

// Only these public settings may be interpolated into displayed arguments.
// Credentials belong to native config files or the private process environment.
const publicLaunchSettings = new Map<string, readonly string[]>([
  ["armareforger", ["max_fps"]],
  ["bellwright", ["server_name", "world_save_name", "max_players", "server_fps_cap"]],
  ["icarus", ["server_name"]],
  ["starrupture", []]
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
  if (!publicLaunchSettings.has(summary.module_id)) return undefined;
  const template = parseMockStorageFromModuleToml(summary.module_id)?.saves_path_template;
  if (!template) throw new Error(`Missing save path template for ${summary.module_id}`);
  return render(template, pathTokens(mockInstancePaths(summary.id)));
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
  if (!process?.args_template?.length || !process.working_directory_template) {
    throw new Error(`Missing launch template for ${module.summary.id}`);
  }
  const values = pathTokens(paths);
  values.set("instance.bind_ip", details.summary.bind_ip);
  for (const { name, port } of details.ports) values.set(`ports.${name}.port`, port);
  for (const key of keys) values.set(`settings.${key}`, settings[key]);
  const args = process.args_template.map(template => render(template, values));
  return {
    args,
    working_directory: render(process.working_directory_template, values),
    command_line: [executable, ...args].map(quoteArgument).join(" ")
  };
}
