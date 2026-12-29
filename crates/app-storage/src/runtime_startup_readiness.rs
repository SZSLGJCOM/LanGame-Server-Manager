use super::{
    ark_readiness, dragonwilds_health, nightingale_health, sonsoftheforest_health, soulmask_health,
    squad_health, theforest_health, unturned_health, windrose_health,
};
use crate::runtime_log_diagnostics::{CoreKeeperStartup, MonoEvent};

const MAX_LINE_BYTES: usize = 64 * 1024;

/// Reused native files can replay earlier output after rotation or replacement.
/// Timestamped Unreal records must belong to the captured OS generation; an
/// undated line still relies on the caller's pre-spawn byte cursor.
pub fn startup_log_line_is_current(identity: &app_core::ProcessIdentity, line: &str) -> bool {
    let Some(observed) = ark_readiness::native_line_timestamp(line.trim()) else {
        return true;
    };
    const WINDOWS_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
    identity
        .creation_time
        .checked_sub(WINDOWS_UNIX_EPOCH_TICKS)
        // Preserve the existing millisecond precision of native Unreal output.
        .is_some_and(|ticks| observed >= ticks / 10_000)
}

/// Incremental readiness of one startup's native log. The caller owns process
/// identity, log cursors, complete-line framing, liveness and cancellation.
/// No retained run, database row or historical log is consulted here.
pub struct StartupLogReadiness {
    module_id: &'static str,
    ready: bool,
    failure: Option<StartupFailure>,
    corekeeper: CoreKeeperStartup,
    source: SourceStartup,
    squad: squad_health::Readiness,
    soulmask: soulmask_health::Readiness,
    unturned: unturned_health::Readiness,
    valheim: ValheimReadiness,
}

enum StartupFailure {
    Diagnostic,
    CoreKeeperMono,
    SpaceEngineersAddress,
    StarRuptureLoad,
    TabletopHost,
    TheIslePlatform,
    VrisingSteamTimeout,
}

impl StartupLogReadiness {
    pub fn new(module_id: &str) -> Result<Self, String> {
        let module_id = match module_id.trim().to_ascii_lowercase().as_str() {
            "abioticfactor" => "abioticfactor",
            "arksurvivalascended" => "arksurvivalascended",
            "arksurvivalevolved" => "arksurvivalevolved",
            "bellwright" => "bellwright",
            "armareforger" => "armareforger",
            "barotrauma" => "barotrauma",
            "conanexiles" => "conanexiles",
            "corekeeper" => "corekeeper",
            "enshrouded" => "enshrouded",
            "garrysmod" => "garrysmod",
            "humanitz" => "humanitz",
            "icarus" => "icarus",
            "left4dead2" => "left4dead2",
            "minecraft" => "minecraft",
            "minecraftbedrock" => "minecraftbedrock",
            "necesse" => "necesse",
            "nightingale" => "nightingale",
            "palworld" => "palworld",
            "projectzomboid" => "projectzomboid",
            "rimworld" => "rimworld",
            "romestead" => "romestead",
            "runescapedragonwilds" => "runescapedragonwilds",
            "rust" => "rust",
            "satisfactory" => "satisfactory",
            "scum" => "scum",
            "sevendaystodie" => "sevendaystodie",
            "sonsoftheforest" => "sonsoftheforest",
            "soulmask" => "soulmask",
            "spaceengineers" => "spaceengineers",
            "squad" => "squad",
            "starrupture" => "starrupture",
            "tabletopsimulator" => "tabletopsimulator",
            "terraria" => "terraria",
            "theforest" => "theforest",
            "theisle" => "theisle",
            "unturned" => "unturned",
            "valheim" => "valheim",
            "vrising" => "vrising",
            "windrose" => "windrose",
            _ => {
                return Err(format!(
                    "Module {module_id} has no startup log readiness contract"
                ));
            }
        };
        Ok(Self {
            module_id,
            ready: false,
            failure: None,
            corekeeper: Default::default(),
            source: Default::default(),
            squad: Default::default(),
            soulmask: Default::default(),
            unturned: Default::default(),
            valheim: Default::default(),
        })
    }

    pub fn observe(&mut self, line: &str) {
        if line.len() > MAX_LINE_BYTES {
            return;
        }
        let line = line.trim();
        if line.contains(['\n', '\r', '\0'])
            // JSON formats require a verified message/category envelope. Never
            // search arbitrary property values (such as a configured name).
            || line.starts_with('{')
            || (self.module_id != "theforest"
                && (line.starts_with("[LanGame ") || line.starts_with("[LanGame]")))
        {
            return;
        }
        let check_diagnostics = matches!(
            self.failure,
            None | Some(StartupFailure::VrisingSteamTimeout | StartupFailure::CoreKeeperMono)
        );
        if self.module_id == "corekeeper" && check_diagnostics {
            match self.corekeeper.observe(line) {
                Some(MonoEvent::Report) => {
                    self.failure = Some(StartupFailure::CoreKeeperMono);
                    return;
                }
                Some(MonoEvent::Recovered) => self.failure = None,
                None => {}
            }
        }
        if self.module_id == "vrising"
            && check_diagnostics
            && let Some(connected) = crate::runtime_log_diagnostics::vrising_steam_connection(line)
        {
            self.failure = (!connected).then_some(StartupFailure::VrisingSteamTimeout);
            return;
        }
        if self.module_id == "theisle"
            && matches!(
                unreal_message(line),
                Some(
                    "LogRedpointEOS: Error: [LogEOS] Invalid input platform options. EOS_EResult: EOS_NotConfigured"
                        | "LogRedpointEOSCore: Error: Unable to initialize EOS platform."
                        | "LogRedpointEOS: Error: Unable to initialize EOS platform."
                )
            )
        {
            // The dedicated process can exit with status zero on this failure.
            // Unrelated overlay warnings also contain EOS_NotConfigured.
            self.failure = Some(StartupFailure::TheIslePlatform);
        } else if self.module_id == "starrupture"
            && unreal_message(line).is_some_and(|message| {
                message.starts_with(
                    "LogTemp: Error: UCrDedicatedServerSettingsComp::LoadSavedGameLocal()",
                )
            })
        {
            self.failure = Some(StartupFailure::StarRuptureLoad);
        } else if self.module_id == "spaceengineers"
            && line
                .strip_suffix(" - Thread:   1 ->     Error: No IP assigned.")
                .is_some_and(|stamp| local_timestamp_millis(stamp, '.'))
        {
            self.failure = Some(StartupFailure::SpaceEngineersAddress);
        } else if check_diagnostics
            && !matches!(self.module_id, "sonsoftheforest" | "runescapedragonwilds")
            && crate::runtime_log_diagnostics::fatal_log_line(self.module_id, line)
        {
            self.failure = Some(StartupFailure::Diagnostic);
        }
        // ASA's shared native filename can retain prior runs. Unlike the
        // legacy health fixtures, startup requires its native timestamp and
        // the caller must check that timestamp against the process identity.
        if self.module_id == "arksurvivalascended"
            && ark_readiness::ark_native_log_message(line).is_none()
        {
            return;
        }
        match self.module_id {
            "garrysmod" | "left4dead2" => {
                self.source.observe(line);
                self.ready = self.source == SourceStartup::Ready;
            }
            "tabletopsimulator" => {
                if line.starts_with("Dedicated server could not start: ")
                    || line.starts_with("Dedicated startup failed: ")
                    || line.starts_with("System.ArgumentException: Dedicated servers require a Steam game server login token")
                    || line.starts_with("System.ArgumentException: The dedicated server login token is malformed")
                    || line == "Dedicated server stopped (exit code 1)."
                {
                    self.failure = Some(StartupFailure::TabletopHost);
                } else if line.strip_prefix("Hosting on server ").is_some_and(|id| {
                    id.len() == 17 && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit())
                }) {
                    self.ready = true;
                }
            }
            "enshrouded" => {
                if let Some(ready) = super::enshrouded_session_state(line) {
                    self.ready = ready;
                }
            }
            "runescapedragonwilds" => match dragonwilds_health::event(line) {
                Some(dragonwilds_health::Event::Ready(ready)) => self.ready = ready,
                Some(
                    dragonwilds_health::Event::Fatal | dragonwilds_health::Event::OwnerInvalid,
                ) => {
                    self.failure = Some(StartupFailure::Diagnostic);
                }
                None => {}
            },
            "squad" => {
                if let Some(event) = squad_health::event(line) {
                    self.squad.observe(event);
                }
                self.ready = self.squad.is_ready();
            }
            "soulmask" => {
                if let Some(event) = soulmask_health::event(line) {
                    self.soulmask.observe(event);
                }
                self.ready = self.soulmask.is_ready();
            }
            "unturned" => {
                if let Some(event) = unturned_health::event(line) {
                    self.unturned.observe(event);
                }
                self.ready = self.unturned.is_ready();
            }
            "sonsoftheforest" => match sonsoftheforest_health::event(line) {
                Some(sonsoftheforest_health::Event::Ready) => self.ready = true,
                Some(sonsoftheforest_health::Event::Starting) => self.ready = false,
                Some(sonsoftheforest_health::Event::Fatal) => {
                    self.failure = Some(StartupFailure::Diagnostic)
                }
                None => {}
            },
            "theforest" => {
                if let Some(event) = theforest_health::event(line) {
                    self.ready = matches!(event, theforest_health::Event::Ready);
                }
            }
            "nightingale" => {
                if let Some(event) = nightingale_health::event(line) {
                    self.ready = matches!(event, nightingale_health::Event::Ready);
                }
            }
            "windrose" => {
                if let Some(stage) = windrose_health::windrose_native_stage(line) {
                    self.ready = matches!(stage, windrose_health::WindroseNativeStage::HostReady);
                }
            }
            "valheim" => {
                self.valheim.observe_line(line);
                self.ready = self.valheim.is_ready();
            }
            _ => {
                if simple_ready_signal(self.module_id, line) {
                    self.ready = true;
                }
                if self.module_id == "abioticfactor"
                    && super::analyze_abiotic_factor_runtime_health(&[line.to_owned()])
                        .is_some_and(|health| health.status == "error")
                {
                    self.failure = Some(StartupFailure::Diagnostic);
                }
                if self.module_id == "projectzomboid"
                    && line
                        .contains("WorldDictionary: Cannot load world due to WorldDictionary error")
                {
                    self.failure = Some(StartupFailure::Diagnostic);
                }
            }
        }
    }

    /// The Tabletop host writes its private join code after the hosting marker.
    /// Do not hand that file to either startup or live console readers.
    pub fn allows_native_preview(&self) -> bool {
        self.module_id != "tabletopsimulator"
    }

    pub fn is_ready(&self) -> bool {
        self.ready && !self.has_failed()
    }

    pub(super) fn valheim_state(&self) -> Option<ValheimReadiness> {
        (self.module_id == "valheim").then(|| self.valheim.clone())
    }

    pub fn has_failed(&self) -> bool {
        self.failure.is_some()
    }

    /// Only a confirmed native failure can end the barrier early. Generic
    /// diagnostics may still be superseded by a new log generation.
    pub fn terminal_error(&self) -> Option<&'static str> {
        match self.failure {
            Some(StartupFailure::SpaceEngineersAddress) => Some(
                "Space Engineers reported No IP assigned. Check the instance IPv4 address and Steam connectivity, then retry.",
            ),
            Some(StartupFailure::TabletopHost) => Some(
                "Tabletop Simulator could not host the table. Check both dedicated server credentials and the launch settings.",
            ),
            Some(StartupFailure::TheIslePlatform) => Some(
                "The Isle could not initialize Epic Online Services. Check [EpicOnlineServices] in this instance's data/Engine.ini.",
            ),
            Some(StartupFailure::StarRuptureLoad) => Some(
                "StarRupture could not load the selected save. Check the session name and the matching .sav and .met files.",
            ),
            _ => None,
        }
    }

    /// Begin a new log generation; no readiness survives rotation/replacement.
    pub fn reset(&mut self) {
        self.ready = false;
        self.failure = None;
        self.corekeeper = Default::default();
        self.source = Default::default();
        self.squad = Default::default();
        self.soulmask = Default::default();
        self.unturned = Default::default();
        self.valheim = Default::default();
    }
}

pub(super) fn simple_ready_signal(module_id: &str, line: &str) -> bool {
    let line = line.trim();
    match module_id {
        "arksurvivalascended" => ark_readiness::has_asa_ready_marker(&line.to_ascii_lowercase()),
        "arksurvivalevolved" => unreal_message(line).is_some_and(ase_full_startup),
        "conanexiles" => matches!(
            unreal_record_message(line),
            Some(
                "Entered application state 'WorldPersistenceDone'"
                    | "Entered application state 'WorldPersistenceDone'."
            )
        ),
        "rust" => line == "Server startup complete",
        "abioticfactor" => unreal_message(line)
            .map(|message| message.strip_prefix("LogAbiotic: Warning: ").unwrap_or(message))
            .and_then(|message| message.strip_prefix("Session short code:"))
            .is_some_and(|code| !code.trim().is_empty()),
        "corekeeper" => line == "timescale = 0",
        "armareforger" => line.strip_suffix(" DEFAULT      : Entered online game state.").is_some_and(|time| {
            time.len() == 12 && time.bytes().enumerate().all(|(index, byte)| match index {
                2 | 5 => byte == b':',
                8 => byte == b'.',
                _ => byte.is_ascii_digit(),
            }) && &time[..2] < "24" && &time[3..5] < "60" && &time[6..8] < "60"
        }),
        "barotrauma" => line == "Server started",
        // Terraria starts its input thread before printing readiness. Its
        // native Console.Write(": ") prompt can share that completed row.
        "terraria" => matches!(line, "Server started" | ": Server started"),
        "romestead" => matches!(line, "Server ready" | "Server ready..."),
        "bellwright" => unreal_message(line) == Some("LogGameState: Match State Changed from WaitingToStart to InProgress"),
        // TitleMap also opens the game port and starts a network driver.
        "theisle" => unreal_message(line) == Some("LogGlobalStatus: UEngine::LoadMap Load map complete /Game/TheIsle/Maps/Game/Gateway/Gateway"),
        "starrupture" => unreal_message(line) == Some("LogCrOnlineSessionSubsystem: Display: UCrSessionSubsystem::OnUpdateSessionComplete GameSession bWasSuccessful: 1"),
        "icarus" => unreal_message(line)
            == Some("LogIcarusGameInstance: HandlePostLoadMap - WorldMapName: DedicatedServerEntry"),
        "minecraft" => super::clock_log_message(line)
            .and_then(|message| message.strip_prefix(" [Server thread/INFO]: Done ("))
            .and_then(|message| message.strip_suffix("s)! For help, type \"help\""))
            .and_then(|elapsed| elapsed.parse::<f64>().ok())
            .is_some_and(|elapsed| elapsed.is_finite() && elapsed >= 0.0),
        "minecraftbedrock" => line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(" INFO] Server started."))
            .is_some_and(|stamp| local_timestamp_millis(stamp, ':')),
        "necesse" => necesse_ready(line),
        "humanitz" => unreal_message(line)
            == Some("LogHZSuccess: Display: Success => Session created!"),
        // Palworld build 25247047 (runtime-fixtures/2026-10-01-stdout-device.json)
        // prints this line directly with vfwprintf(stdout), independently of
        // LogFormatType / -logformat=Json: ready RVA 0x02dfbccd -> 0x032823c0
        // -> 0x00b2b250. It remains plain text within the managed JSON stream.
        "palworld" => unreal_message(line)
            .and_then(|message| message.strip_prefix("Running Palworld dedicated server on "))
            .is_some_and(palworld_endpoint),
        "projectzomboid" => zomboid_message(line) == Some("*** SERVER STARTED ****"),
        "rimworld" => super::clock_log_message(line)
            .and_then(|message| message.strip_prefix(" | Listening for users at "))
            .and_then(|endpoint| endpoint.parse::<std::net::SocketAddr>().ok())
            .is_some_and(|endpoint| endpoint.port() != 0),
        "satisfactory" => unreal_message(line).is_some_and(|message| {
            message
                .strip_prefix("LogServer: Display: Server startup time elapsed and saving/level loading is done")
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with(", "))
        }),
        "scum" => unreal_message(line)
            .and_then(|message| message.strip_prefix("LogSCUM: Global Stats:"))
            .is_some_and(|stats| !stats.trim().is_empty()),
        "sevendaystodie" => seven_days_message(line) == Some("INF StartGame done"),
        "spaceengineers" => line
            .strip_suffix(" - Thread:   1 ->  Game ready...")
            .is_some_and(|stamp| local_timestamp_millis(stamp, '.')),
        "valheim" => valheim_message(line) == Some("Opened Steam server"),
        "vrising" => line == "[Server] Startup Completed - Disabling Scene Loading Systems",
        _ => false,
    }
}

/// Both Source servers execute status at the end of the managed server cfg.
/// A listening socket or the cfg echo alone precedes a usable map.
#[derive(Default, PartialEq, Eq)]
enum SourceStartup {
    #[default]
    Waiting,
    Configured,
    MapLoaded,
    Ready,
}

impl SourceStartup {
    fn observe(&mut self, line: &str) {
        if line == "LGSM_SERVER_CONFIGURED" {
            *self = Self::Configured;
            return;
        }
        let Some((field, value)) = line.split_once(':') else {
            return;
        };
        let value = value.trim();
        match (&*self, field.trim_end()) {
            (Self::Configured, "map")
                if value.split_ascii_whitespace().next().is_some_and(|map| {
                    map.bytes().any(|b| b.is_ascii_alphanumeric())
                        && map
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
                }) =>
            {
                *self = Self::MapLoaded
            }
            (Self::MapLoaded, "players") if source_player_status(value) => *self = Self::Ready,
            _ => {}
        }
    }
}

fn source_player_status(value: &str) -> bool {
    let Some((humans, rest)) = value.split_once(" humans, ") else {
        return false;
    };
    let Some((bots, rest)) = rest.split_once(" bots (") else {
        return false;
    };
    let Some((limit, state)) = rest.split_once(" max)") else {
        return false;
    };
    let count = |text: &str| text.parse::<u16>().ok().filter(|_| !text.starts_with('+'));
    count(humans).is_some()
        && count(bots).is_some()
        && count(limit).is_some_and(|n| n > 0)
        && (state.is_empty() || (state.starts_with(" (") && state.ends_with(')')))
}

fn local_timestamp_millis(stamp: &str, separator: char) -> bool {
    stamp.rsplit_once(separator).is_some_and(|(time, ms)| {
        time.len() == 19
            && crate::settings_value_formats::is_date_or_local_datetime(time)
            && ms.len() == 3
            && ms.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|port| port != 0)
}

fn necesse_ready(line: &str) -> bool {
    let original = line;
    let line = line.strip_prefix("\x1b[39m").unwrap_or(line);
    let message = if let Some(timestamped) = line.strip_prefix('[') {
        let Some((stamp, message)) = timestamped.split_once("] ") else {
            return false;
        };
        if stamp.len() != 19 || !crate::settings_value_formats::is_date_or_local_datetime(stamp) {
            return false;
        }
        message
    } else {
        line
    };
    let Some((port, rest)) = message
        .strip_prefix("Started server using port ")
        .and_then(|rest| rest.split_once(" with "))
    else {
        return false;
    };
    let Some((slots, detail)) = rest.split_once(" slots") else {
        return false;
    };
    if !valid_port(port)
        || !slots.bytes().all(|byte| byte.is_ascii_digit())
        || !slots.parse::<u32>().is_ok_and(|count| count > 0)
    {
        return false;
    }
    if detail.is_empty() {
        // Retain the legacy short row. A timestamped native row is complete
        // only when its world and game version are also present.
        return original == message;
    }
    // DesktopNetworkManager.startServer prints the world name and, for
    // protected worlds, a quoted password before the release version.
    let Some((world_and_password, version)) = detail
        .strip_prefix(" on world \"")
        .and_then(|rest| rest.strip_suffix('.'))
        .and_then(|rest| rest.rsplit_once("\", game version "))
    else {
        return false;
    };
    let world = world_and_password
        .split_once("\" with password \"")
        .map_or(world_and_password, |(world, _)| world);
    !world.is_empty()
        && !world.contains('"')
        && !detail.chars().any(char::is_control)
        && version.contains('.')
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn ase_full_startup(message: &str) -> bool {
    let Some(elapsed) = message.strip_prefix("Full Startup: ") else {
        return false;
    };
    let Some((elapsed, suffix)) = elapsed.split_once(" seconds") else {
        return false;
    };
    let duration = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
            && value
                .parse::<f64>()
                .is_ok_and(|value| value.is_finite() && value >= 0.0)
    };
    duration(elapsed)
        && (suffix.is_empty()
            || suffix
                .strip_prefix(" (BP compile: ")
                .and_then(|value| value.strip_suffix(" seconds)"))
                .is_some_and(duration))
}

fn unreal_record_message(line: &str) -> Option<&str> {
    let message = unreal_message(line)?;
    let Some((category, rest)) = message.split_once(':') else {
        return Some(message);
    };
    // Accept an Unreal category, optionally followed by its native verbosity.
    // A configured name, arbitrary property or surrounding sentence is not a
    // log envelope. In particular, never search inside JSON values.
    if category.is_empty()
        || !category
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || !category.as_bytes()[0].is_ascii_alphabetic()
    {
        return None;
    }
    let rest = rest.trim_start();
    if let Some((level, body)) = rest.split_once(':')
        && matches!(
            level,
            "Fatal" | "Error" | "Warning" | "Display" | "Log" | "Verbose" | "VeryVerbose"
        )
    {
        return Some(body.trim_start());
    }
    category.starts_with("Log").then_some(rest)
}

fn palworld_endpoint(endpoint: &str) -> bool {
    // The native format is "%s:%d". An unspecified host is empty; configured
    // IPv4/IPv6 bindings must not be mistaken for a different log message.
    if let Ok(endpoint) = endpoint.parse::<std::net::SocketAddr>() {
        return endpoint.port() != 0;
    }
    endpoint.rsplit_once(':').is_some_and(|(host, port)| {
        valid_port(port) && (host.is_empty() || host.parse::<std::net::IpAddr>().is_ok())
    })
}

pub(crate) fn unreal_message(line: &str) -> Option<&str> {
    if line.starts_with('[') {
        ark_readiness::ark_native_log_message(line).map(|(_, message)| message)
    } else {
        Some(line)
    }
}

fn seven_days_message(line: &str) -> Option<&str> {
    if line.starts_with("INF ") {
        return Some(line);
    }
    let (timestamp, rest) = line.split_once(' ')?;
    if timestamp.len() != 19
        || !timestamp
            .bytes()
            .enumerate()
            .all(|(index, byte)| match index {
                4 | 7 => byte == b'-',
                10 => byte == b'T',
                13 | 16 => byte == b':',
                _ => byte.is_ascii_digit(),
            })
    {
        return None;
    }
    let (elapsed, message) = rest.trim_start().split_once(' ')?;
    elapsed
        .parse::<f64>()
        .ok()
        .filter(|elapsed| elapsed.is_finite() && *elapsed >= 0.0)
        .map(|_| message.trim_start())
}

fn valheim_message(line: &str) -> Option<&str> {
    if !line.bytes().next()?.is_ascii_digit() {
        return Some(line);
    }
    let (timestamp, message) = line.split_once(": ")?;
    timestamp
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'/' | b':' | b' '))
        .then_some(message)
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ValheimReadiness {
    steam: bool,
    playfab_world: bool,
    playfab_active: bool,
}

impl ValheimReadiness {
    pub(super) fn observe_line(&mut self, line: &str) {
        if line.len() <= MAX_LINE_BYTES
            && !line.contains(['\r', '\n', '\0'])
            && let Some(message) = valheim_message(line.trim())
        {
            self.observe(message);
        }
    }

    fn observe(&mut self, message: &str) {
        // The native assembly and ZNet::OnGenerationFinished/OpenServer IL are bound by
        // modules/valheim/reference-fixtures/2026-10-30-native_build_26266951.json.
        // PlayFab StartHost only sets a listen object. ZPlayFabMatchmaking's
        // OnActivateLobbySuccess sets State::Active (3); OnSessionUpdated then
        // emits the exact active-session message at IL_0077.
        match message {
            "Opened Steam server" => {
                self.steam = true;
                self.playfab_world = false;
                self.playfab_active = false;
            }
            "Opened PlayFab server" => {
                self.steam = false;
                if self.playfab_world {
                    self.playfab_active = false;
                }
                self.playfab_world = true;
            }
            _ if playfab_session_is_active(message) => self.playfab_active = true,
            // Actual failure/reconnect records, not arbitrary text containing a
            // name or token. Tokens are inspected transiently and never retained.
            // https://github.com/ptitSeb/box64/issues/4403
            // https://www.reddit.com/r/valheim/comments/1vi91a6/deactivated_playfab_lobby/
            _ if message.starts_with("PlayFab reconnect server '")
                || message.starts_with(
                    "ZPlayFabMatchmaking::UnregisterServer - unregistering server now.",
                )
                || message.starts_with("Unregister PlayFab server \"")
                || message.starts_with("Deactivated PlayFab lobby ")
                || message.starts_with("Left PlayFab lobby ") =>
            {
                self.playfab_active = false;
            }
            _ => {}
        }
    }

    pub(super) fn is_ready(&self) -> bool {
        self.steam || (self.playfab_world && self.playfab_active)
    }
}

fn playfab_session_is_active(message: &str) -> bool {
    let Some((name, status)) = message
        .strip_prefix("Session \"")
        .and_then(|rest| rest.rsplit_once("\" with join code "))
    else {
        return false;
    };
    let Some((code, status)) = status.split_once(" and IP ") else {
        return false;
    };
    let Some((endpoint, players)) = status.split_once(" is active with ") else {
        return false;
    };
    !name.is_empty()
        && code.len() == 6
        && code.bytes().all(|byte| byte.is_ascii_digit())
        // OnSessionUpdated IL_00b8 substitutes this exact sentinel when public
        // IP discovery has not completed. The lobby is already Active, and a
        // later RefreshLobby IP update does not emit another active message.
        && (endpoint == "<RESOLVING>"
            || endpoint
                .parse::<std::net::SocketAddr>()
                .is_ok_and(|endpoint| endpoint.port() != 0))
        && players.strip_suffix(" player(s)").is_some_and(|players| {
            !players.is_empty()
                && players.bytes().all(|byte| byte.is_ascii_digit())
                && players.parse::<u32>().is_ok()
        })
}

fn zomboid_message(line: &str) -> Option<&str> {
    if line == "*** SERVER STARTED ****" {
        return Some(line);
    }
    let (prefix, message) = line.split_once('>')?;
    let prefix = prefix
        .strip_prefix("LOG")?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let (category, metadata) = prefix.split_once(char::is_whitespace)?;
    (matches!(category, "Network" | "General")
        && metadata
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, ' ' | ',' | '.' | ':' | 'f' | 's' | 't')))
    .then_some(message.trim())
}

#[cfg(test)]
#[path = "runtime_startup_readiness_tests.rs"]
mod tests;
