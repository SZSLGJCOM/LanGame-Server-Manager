import type {
  BindAddressCandidate,
  InstanceDetails,
  InstanceRuntimeOverview,
  InstanceSummary,
  ModuleSummary,
  PortBinding
} from "./types";
import { instanceHasRunningProcess } from "./runtime-action-state";
import { astroneerRadminCandidates, readAstroneerAdvertisedAddress, readAstroneerConnectionMode } from "./astroneer-network-settings";
import { normalizeInstanceStatus } from "./instance-status";
import {
  formatCoreKeeperAllowedPlatform,
  formatCoreKeeperJoinMode,
  isCoreKeeperDirectConnectionEnabled,
  parseCoreKeeperSettingsJson,
  resolveCoreKeeperAllowedPlatformCode,
  resolveCoreKeeperEffectiveGameId,
  resolveCoreKeeperJoinPassword
} from "./corekeeper-model";
import {
  NECESSE_PASSWORD_PLACEHOLDER,
  parseNecesseSettingsJson,
  resolveNecesseMaxSlots,
  resolveNecesseMotd,
  resolveNecessePassword,
  resolveNecesseWorldName
} from "./necesse-model";
import { formatDateTime, selectLocaleText, type LocaleCode, type TranslateFn } from "./i18n";
import {
  inferBindAddressCandidate,
  isWildcardBindAddress,
  normalizeBindAddressCandidates
} from "./bind-addresses";

export interface ShareEndpoint {
  address: string;
  endpoint: string;
  kind: string;
  label: string;
}

function joinSetting(settingsJson: string, key: "crossplay_enabled" | "server_name"): unknown {
  try {
    const settings: unknown = JSON.parse(settingsJson);
    return typeof settings === "object" && settings !== null && Object.prototype.hasOwnProperty.call(settings, key)
      ? (settings as Record<string, unknown>)[key] : undefined;
  } catch {
    return undefined;
  }
}

type JoinDetails = Pick<InstanceDetails, "summary" | "ports" | "settings_json">;

export function usesTabletopSteamRelay(details: JoinDetails | null | undefined): boolean {
  return details?.summary.module_id === "tabletopsimulator" && details.ports.length === 0;
}

function joinWithoutAddress(details: JoinDetails | null | undefined) {
  if (details?.summary.module_id === "theisle") return "theisle";
  if (usesTabletopSteamRelay(details)) return "tabletopsimulator";
  if (details?.summary.module_id === "valheim" && joinSetting(details.settings_json, "crossplay_enabled") === true) return "valheim";
  return null;
}

export function relayJoinGuidance(
  details: JoinDetails | null | undefined,
  t: TranslateFn
): { summary: string; instructions: string } | null {
  const mode = joinWithoutAddress(details);
  if (mode === "theisle") {
    return {
      summary: t("servers.theisle.browserSummary", undefined, "Server browser"),
      instructions: t("servers.theisle.browserInstructions", undefined,
        "Use The Isle’s Evrima branch and search for the server name in the in-game server browser. Legacy clients cannot join.")
    };
  }
  if (mode === "tabletopsimulator") {
    return {
      summary: t("servers.tabletopsimulator.relaySummary", undefined, "Steam relay"),
      instructions: t(
        "servers.tabletopsimulator.relayInstructions",
        undefined,
        "Use the same game version as the server. Find public tables in the in-game server browser. For a private table, ask the host privately for the server Steam ID and current six-digit passcode. If there is no extra password, press the backtick key at the main menu to open System Console and enter connect SERVER_ID \"\" PASSCODE."
      )
    };
  }
  if (!mode) return null;
  return {
    summary: t("servers.valheim.crossplayJoinSummary", undefined, "Crossplay: join code or server list"),
    instructions: t(
      "servers.valheim.crossplayJoinInstructions",
      undefined,
      "Use the join code from this server's current startup log, or join through the in-game crossplay server list. LAN and Radmin IP addresses cannot be used in crossplay mode."
    )
  };
}

export function formatInstanceStatus(status: string | null | undefined, t: TranslateFn): string {
  switch (normalizeInstanceStatus(status)) {
    case "running":
      return t("status.instance.running");
    case "stopped":
      return t("status.instance.stopped");
    case "starting":
      return t("status.instance.starting");
    case "stopping":
      return t("status.instance.stopping");
    case "error":
      return t("status.instance.error");
    default:
      return status || t("status.instance.unknown");
  }
}

export function isRunningStatus(status: string | null | undefined): boolean {
  return normalizeInstanceStatus(status) === "running";
}

export function countRunningInstances(instances: InstanceSummary[]): number {
  return instances.filter((instance) => instanceHasRunningProcess(instance)).length;
}

export function primaryPort(details: Pick<InstanceDetails, "ports"> | null | undefined): PortBinding | null {
  const ports = details?.ports ?? [];
  if (!ports.length) return null;

  const preferredNames = ["master", "game", "main", "query", "game_udp", "game_tcp"];
  for (const name of preferredNames) {
    const match = ports.find((port) => port.name === name);
    if (match) return match;
  }

  return ports[0] ?? null;
}

function portBindingByName(details: InstanceDetails, name: string, protocol?: string): PortBinding | null {
  const expectedName = name.toLowerCase();
  const expectedProtocol = protocol?.toLowerCase();
  return details.ports.find((port) => (
    port.name.toLowerCase() === expectedName
    && (!expectedProtocol || String(port.protocol).toLowerCase() === expectedProtocol)
  )) ?? null;
}

function formatInvitePort(port: PortBinding | null): string {
  return port ? `${String(port.protocol).toUpperCase()} ${port.port}` : "not declared";
}

function buildVrisingInviteNotes(details: InstanceDetails, locale: LocaleCode): string[] {
  const gamePort = portBindingByName(details, "game", "udp");
  const queryPort = portBindingByName(details, "query", "udp");
  return [
    selectLocaleText(
      locale,
      `V Rising \u5217\u8868\u53d1\u73b0\u8d70 Query ${formatInvitePort(queryPort)}\uff1b\u771f\u6b63\u5165\u670d\u8d70 Game ${formatInvitePort(gamePort)}\u3002`,
      `V Rising browser discovery uses Query ${formatInvitePort(queryPort)}; actual joining uses Game ${formatInvitePort(gamePort)}.`
    ),
    selectLocaleText(
      locale,
      `\u5982\u679c\u76f4\u8fde\u80fd\u8fdb\u3001\u5217\u8868\u5165\u53e3\u4e0d\u80fd\u8fdb\uff0c\u8bf7\u4f18\u5148\u53d1\u8fd9\u4e2a\u76f4\u8fde\u5730\u5740\uff1b\u670d\u52a1\u5668\u5217\u8868\u53ea\u662f\u53d1\u73b0\u5165\u53e3\uff0c\u4e0d\u4fdd\u8bc1\u4f1a\u6cbf\u540c\u4e00\u6761\u5c40\u57df\u7f51/\u8fdc\u7a0b\u5c40\u57df\u7f51\u8def\u5f84\u8fde\u63a5\u3002`,
      "If direct join works but browser entry does not, share this direct endpoint first; the server browser is only a discovery entry and does not guarantee the same LAN/remote-LAN route."
    )
  ];
}

export function moduleNameFromId(moduleId: string, modules: ModuleSummary[]): string {
  return modules.find((module) => module.id === moduleId)?.name ?? moduleId;
}

function shareEndpointPriority(candidate: BindAddressCandidate): number {
  switch (String(candidate.kind ?? "").toLowerCase()) {
    case "public":
      return 0;
    case "overlay":
      return 1;
    case "lan":
      return 2;
    case "configured":
      return 3;
    case "all":
      return 4;
    case "proxy":
      return 9;
    default:
      return 5;
  }
}

function formatShareLabel(candidate: BindAddressCandidate, locale: LocaleCode): string {
  const adapterName = String(candidate.adapter_name ?? "").trim();
  const familyName = String(candidate.family_name ?? "").trim();

  switch (String(candidate.kind ?? "").toLowerCase()) {
    case "overlay":
      return familyName || adapterName || selectLocaleText(locale, "\u8054\u673a\u7f51\u7edc", "Overlay network");
    case "public":
      return selectLocaleText(locale, "\u516c\u7f51 IPv4", "Public IPv4");
    case "proxy":
      return selectLocaleText(locale, "\u4ee3\u7406/TUN \u865a\u62df\u7f51\u5361", "Proxy/TUN virtual adapter");
    case "lan":
      if (adapterName) {
        return `${selectLocaleText(locale, "\u5c40\u57df\u7f51", "LAN")} / ${adapterName}`;
      }
      return selectLocaleText(locale, "\u5c40\u57df\u7f51", "LAN");
    case "configured":
      return selectLocaleText(locale, "\u5df2\u4fdd\u5b58\u5730\u5740", "Saved address");
    case "all":
      return selectLocaleText(locale, "\u76d1\u542c\u5168\u90e8\u7f51\u5361", "All adapters");
    default:
      return candidate.address;
  }
}

function resolveShareCandidates(
  details: Pick<InstanceDetails, "summary"> | null | undefined,
  bindAddressCandidates: BindAddressCandidate[]
): BindAddressCandidate[] {
  if (!details) {
    return [];
  }

  const configuredBindIp = String(details.summary.bind_ip ?? "").trim();
  const normalizedCandidates = normalizeBindAddressCandidates(bindAddressCandidates);

  if (!isWildcardBindAddress(configuredBindIp)) {
    const exact = normalizedCandidates.find((candidate) => candidate.address === configuredBindIp);
    return [exact ?? inferBindAddressCandidate(configuredBindIp)];
  }

  const visibleCandidates = normalizedCandidates.filter((candidate) => !isWildcardBindAddress(candidate.address));
  const shareableCandidates = visibleCandidates.filter((candidate) => (
    String(candidate.kind ?? "").trim().toLowerCase() !== "proxy"
  ));
  if (shareableCandidates.length > 0) {
    return shareableCandidates;
  }

  return [inferBindAddressCandidate(configuredBindIp || "0.0.0.0")];
}

export function buildShareEndpoints(
  details: JoinDetails | null | undefined,
  bindAddressCandidates: BindAddressCandidate[],
  locale: LocaleCode,
  t: TranslateFn
): ShareEndpoint[] {
  if (joinWithoutAddress(details)) return [];

  if (details?.summary.module_id === "astroneer") {
    const address = readAstroneerAdvertisedAddress(details.settings_json);
    const port = details.ports.find((binding) => binding.name === "game" && binding.protocol === "udp");
    if (!address || !port || !Number.isInteger(port.port) || port.port <= 0 || port.port > 65535) return [];
    const candidate = normalizeBindAddressCandidates(bindAddressCandidates).find((item) => item.address === address);
    return [{
      address,
      endpoint: `${address}:${port.port}`,
      kind: candidate?.kind ?? "configured",
      label: readAstroneerConnectionMode(details.settings_json) === "radmin" ? "Radmin VPN"
        : candidate?.kind === "overlay" ? formatShareLabel(candidate, locale)
          : t("astroneer.network.share.advertised", undefined, "Advertised address")
    }];
  }

  if (details?.summary.module_id === "corekeeper") {
    const settings = parseCoreKeeperSettingsJson(details.settings_json);
    if (!isCoreKeeperDirectConnectionEnabled(settings)) {
      const effectiveGameId = resolveCoreKeeperEffectiveGameId(settings, details.summary.id);
      return [
        {
          address: effectiveGameId,
          endpoint: effectiveGameId,
          kind: "relay",
          label: t("servers.corekeeper.share.relay", undefined, "Steam relay Game ID")
        }
      ];
    }
  }

  const port = primaryPort(details);
  const pendingPort = t("messages.pendingPort");

  return resolveShareCandidates(details, bindAddressCandidates)
    .sort((left, right) => shareEndpointPriority(left) - shareEndpointPriority(right))
    .map((candidate) => ({
      address: candidate.address,
      endpoint: `${candidate.address.includes(":") && !candidate.address.startsWith("[") ? `[${candidate.address}]` : candidate.address}:${port ? port.port : pendingPort}`,
      kind: String(candidate.kind ?? "").trim().toLowerCase() || "configured",
      label: formatShareLabel(candidate, locale)
    }));
}

function resolveCoreKeeperRoomName(details: InstanceDetails): string {
  const settings = parseCoreKeeperSettingsJson(details.settings_json);
  const configuredName = String(settings.server_name ?? "").trim();
  return configuredName || details.summary.name;
}

export function buildCoreKeeperInviteText(
  details: InstanceDetails,
  bindAddressCandidates: BindAddressCandidate[],
  locale: LocaleCode,
  t: TranslateFn
): string {
  const settings = parseCoreKeeperSettingsJson(details.settings_json);
  const directConnectionEnabled = isCoreKeeperDirectConnectionEnabled(settings);
  const roomName = resolveCoreKeeperRoomName(details);
  const shareEndpoints = buildShareEndpoints(details, bindAddressCandidates, locale, t);
  const primaryEndpoint = shareEndpoints[0]?.endpoint ?? buildJoinEndpoint(details, bindAddressCandidates, locale, t);
  const additionalEndpoints = directConnectionEnabled ? shareEndpoints.slice(1) : [];
  const joinPassword = resolveCoreKeeperJoinPassword(settings);

  return [
    t("servers.corekeeper.invite.header", { name: roomName }, `Core Keeper: ${roomName}`),
    `${t("servers.corekeeper.invite.joinMode", undefined, "Join mode")}: ${formatCoreKeeperJoinMode(directConnectionEnabled, t)}`,
    directConnectionEnabled
      ? `${t("servers.corekeeper.invite.primaryJoin", undefined, "Primary join")}: ${primaryEndpoint}`
      : `${t("servers.corekeeper.invite.gameId", undefined, "Steam relay Game ID")}: ${resolveCoreKeeperEffectiveGameId(settings, details.summary.id)}`,
    ...additionalEndpoints.map((endpoint) => `${endpoint.label}: ${endpoint.endpoint}`),
    directConnectionEnabled
      ? `${t("servers.corekeeper.invite.password", undefined, "Join password")}: ${joinPassword || t("servers.corekeeper.invite.passwordMissing", undefined, "Not set")}`
      : null,
    directConnectionEnabled
      ? `${t("servers.corekeeper.invite.allowedPlatform", undefined, "Allowed platform")}: ${formatCoreKeeperAllowedPlatform(
          resolveCoreKeeperAllowedPlatformCode(settings),
          t
        )}`
      : null,
    `${t("servers.corekeeper.invite.howToJoin", undefined, "How to join")}: ${t(
      directConnectionEnabled
        ? "servers.corekeeper.invite.instructionsDirect"
        : "servers.corekeeper.invite.instructionsRelay",
      undefined,
      directConnectionEnabled
        ? "Open Multiplayer, choose Direct IP, then enter the endpoint and password above."
        : "Open Multiplayer, choose Join Game ID, then enter the Game ID above."
    )}`
  ]
    .filter((line): line is string => Boolean(line))
    .join("\n");
}

export function buildNecesseInviteText(
  details: InstanceDetails,
  bindAddressCandidates: BindAddressCandidate[],
  locale: LocaleCode,
  t: TranslateFn
): string {
  const settings = parseNecesseSettingsJson(details.settings_json);
  const shareEndpoints = buildShareEndpoints(details, bindAddressCandidates, locale, t);
  const primaryEndpoint = shareEndpoints[0]?.endpoint ?? buildJoinEndpoint(details, bindAddressCandidates, locale, t);
  const password = resolveNecessePassword(settings);
  const worldName = resolveNecesseWorldName(settings, details.summary.name);
  const maxSlots = resolveNecesseMaxSlots(settings);
  const motd = resolveNecesseMotd(settings);

  return [
    t("servers.necesse.invite.header", { name: worldName }, `Necesse: ${worldName}`),
    `${t("servers.necesse.invite.address", undefined, "Address")}: ${primaryEndpoint}`,
    ...shareEndpoints.slice(1).map((endpoint) => `${endpoint.label}: ${endpoint.endpoint}`),
    `${t("servers.necesse.invite.password", undefined, "Join password")}: ${password || t("servers.necesse.valueOpen", undefined, "Open")}`,
    `${t("servers.necesse.invite.slots", undefined, "Player slots")}: ${maxSlots ?? "-"}`,
    password === NECESSE_PASSWORD_PLACEHOLDER
      ? t(
          "servers.necesse.invite.passwordPlaceholderWarning",
          undefined,
          "This room is still using the placeholder password. Replace it before daily use."
        )
      : null,
    motd
      ? `${t("servers.necesse.invite.motd", undefined, "Message of the day")}: ${motd}`
      : null
  ]
    .filter((line): line is string => Boolean(line))
    .join("\n");
}

export function buildInviteText(
  details: InstanceDetails,
  modules: ModuleSummary[],
  locale: LocaleCode,
  t: TranslateFn,
  bindAddressCandidates: BindAddressCandidate[]
): string {
  const port = primaryPort(details);
  const shareEndpoints = buildShareEndpoints(details, bindAddressCandidates, locale, t);
  const game = moduleNameFromId(details.summary.module_id, modules);
  const guidance = relayJoinGuidance(details, t);
  if (guidance) {
    const configuredName = details.summary.module_id === "theisle" ? joinSetting(details.settings_json, "server_name") : null;
    const name = typeof configuredName === "string" && configuredName.trim() && !/[\r\n]/.test(configuredName)
      ? configuredName.trim() : details.summary.name;
    return [`${game}: ${name}`, guidance.instructions].join("\n");
  }

  if (details.summary.module_id === "astroneer" && shareEndpoints.length === 0) {
    return [`${game}: ${details.summary.name}`, t("astroneer.network.share.pending", undefined,
      "Select the player join address in Network settings, or start the server to select one automatically.")].join("\n");
  }

  const moduleNotes = details.summary.module_id === "vrising"
    ? buildVrisingInviteNotes(details, locale)
    : details.summary.module_id === "astroneer"
      && (readAstroneerConnectionMode(details.settings_json) === "radmin"
        || astroneerRadminCandidates(bindAddressCandidates).some((candidate) => candidate.address === shareEndpoints[0]?.address))
      ? [t("astroneer.network.share.radmin", undefined,
        "Join the same Radmin VPN network, then add this address in the game's dedicated server list.")]
      : [];

  if (details.summary.module_id === "corekeeper") {
    return buildCoreKeeperInviteText(details, bindAddressCandidates, locale, t);
  }

  if (details.summary.module_id === "necesse") {
    return buildNecesseInviteText(details, bindAddressCandidates, locale, t);
  }

  return [
    `${game}: ${details.summary.name}`,
    `${t("messages.addressLabel")}: ${shareEndpoints[0]?.endpoint ?? buildJoinEndpoint(details, bindAddressCandidates, locale, t)}`,
    ...shareEndpoints.slice(1).map((endpoint) => `${endpoint.label}: ${endpoint.endpoint}`),
    `${t("messages.portLabel")}: ${port ? `${String(port.protocol).toUpperCase()} ${port.port}` : "-"}`,
    ...moduleNotes,
    t("messages.inviteShareTip")
  ].join("\n");
}

export function buildJoinEndpoint(
  details: InstanceDetails | null | undefined,
  bindAddressCandidates: BindAddressCandidate[],
  locale: LocaleCode,
  t: TranslateFn
): string {
  if (joinWithoutAddress(details)) return "";

  const primaryEndpoint = buildShareEndpoints(details, bindAddressCandidates, locale, t)[0];
  if (primaryEndpoint) {
    return primaryEndpoint.endpoint;
  }
  if (details?.summary.module_id === "astroneer") return "";

  const port = primaryPort(details);
  const fallbackAddress = String(details?.summary.bind_ip ?? "").trim()
    || normalizeBindAddressCandidates(bindAddressCandidates)[0]?.address
    || "0.0.0.0";
  if (!port) return `${fallbackAddress}:${t("messages.pendingPort")}`;
  return `${fallbackAddress}:${port.port}`;
}

export function formatTime(locale: LocaleCode, value: string | number | Date | null | undefined): string {
  return formatDateTime(locale, value, {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit"
  });
}

const RELATIVE_UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["year", 31_536_000_000], ["month", 2_592_000_000], ["day", 86_400_000], ["hour", 3_600_000], ["minute", 60_000]
];

/** Short "3 hours ago" style time for dense rows; the absolute time belongs in the row's help bubble. */
export function formatRelativeTime(locale: LocaleCode, valueMs: number, nowMs = Date.now()): string {
  const delta = valueMs - nowMs;
  const format = new Intl.RelativeTimeFormat(locale, { numeric: "auto", style: "short" });
  for (const [unit, size] of RELATIVE_UNITS) {
    if (Math.abs(delta) >= size) return format.format(Math.round(delta / size), unit);
  }
  return format.format(0, "minute");
}

export function latestRun(runtime: InstanceRuntimeOverview | null | undefined) {
  return runtime?.recent_runs[0] ?? null;
}

export function processCount(
  details: InstanceDetails | null | undefined,
  runtime: InstanceRuntimeOverview | null | undefined
): number {
  return latestRun(runtime)?.process_count ?? details?.active_run?.process_count ?? 0;
}
