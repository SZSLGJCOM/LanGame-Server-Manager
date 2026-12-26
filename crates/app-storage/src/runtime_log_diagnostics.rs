/// Returns unresolved fatal diagnostics in their original log order.
pub fn runtime_fatal_log_lines(module_id: &str, lines: &[String]) -> Vec<String> {
    let module_id = module_id.trim();
    let is_dst = module_id.eq_ignore_ascii_case("dontstarve");
    let is_enshrouded = module_id.eq_ignore_ascii_case("enshrouded");
    let is_vrising = module_id.eq_ignore_ascii_case("vrising");
    let recovered_mono = if module_id.eq_ignore_ascii_case("corekeeper") && lines.len() > 1 {
        CoreKeeperStartup::recovered_line(lines)
    } else {
        None
    };
    let unreal = ["bellwright", "icarus", "starrupture"]
        .iter()
        .any(|id| module_id.eq_ignore_ascii_case(id));
    let mut generation_completed = false;
    let mut completed_retry = false;
    let mut steam_connected_later = false;
    let mut failures = Vec::new();
    for (index, line) in lines.iter().enumerate().rev() {
        if recovered_mono == Some(index) {
            continue;
        }
        if is_vrising && let Some(connected) = vrising_steam_connection(line) {
            if connected {
                steam_connected_later = true;
            } else if !steam_connected_later {
                failures.push(line.clone());
            }
            continue;
        }
        if is_dst {
            match dst_generation_event(line) {
                Some(DstGenerationEvent::Complete) => {
                    generation_completed = true;
                    completed_retry = false;
                }
                Some(DstGenerationEvent::Retry) => completed_retry = generation_completed,
                Some(DstGenerationEvent::MissingPrefab) if completed_retry => {
                    // DST returns nil for this failed generation attempt, then tries
                    // a new map. Only a later retry and completed map clear it;
                    // listener output and readiness acknowledgements do not.
                    continue;
                }
                _ => {}
            }
        }
        // A failed StarRupture load can still advertise the online session.
        if module_id.eq_ignore_ascii_case("starrupture")
            && crate::runtime::unreal_message(line.trim()).is_some_and(|message| {
                message.starts_with("LogTemp: Error: UCrDedicatedServerSettingsComp::")
            })
        {
            failures.push(line.clone());
            continue;
        }
        let diagnostic = if unreal {
            // The UE command line, bootstrap and map travel logs repeat user
            // input (including server names and save paths) as normal text.
            let message = crate::runtime::unreal_message(line.trim()).unwrap_or(line);
            if let Some((category, body)) = message.split_once(": ")
                && category.starts_with("Log")
                && category
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                let body = body.trim_start();
                if !body.starts_with("Error:") && !unreal_crash_prefix(body) {
                    continue;
                }
                body
            } else {
                message
            }
        } else if is_enshrouded {
            enshrouded_after_steam_lock_delay(line).unwrap_or(line)
        } else {
            line
        };
        let normalized = diagnostic.to_ascii_lowercase();
        if FATAL_PATTERNS
            .iter()
            .any(|pattern| normalized.contains(pattern))
        {
            failures.push(line.clone());
        }
    }
    failures.reverse();
    failures
}

// Core Keeper 1.3.1.3 can print Mono's UNKNOWN report during ECS registration
// and still reload the world. A listening socket alone does not prove recovery.
#[derive(Default, Clone, Copy)]
pub(crate) enum CoreKeeperStartup {
    #[default]
    Initial,
    Banner,
    Unknown,
    Reported,
    Initializing,
    Converted,
    Loaded,
    Recovered,
}

pub(crate) enum MonoEvent {
    Report,
    Recovered,
}

impl CoreKeeperStartup {
    pub(crate) fn observe(&mut self, line: &str) -> Option<MonoEvent> {
        use CoreKeeperStartup::*;
        let previous = *self;
        *self = match (previous, line.trim()) {
            (Initial, "Native Crash Reporting") => Banner,
            (Banner, "Got a UNKNOWN while executing native code. This usually indicates") => {
                Unknown
            }
            (Unknown, "a fatal error in the mono runtime or one of the native libraries") => {
                Reported
            }
            (Banner | Unknown, "") => *self,
            (Banner, separator) if separator.bytes().all(|b| b == b'=') => Banner,
            (Banner | Unknown, _) => Initial,
            (Reported, frame)
                if frame.starts_with(
                    "at Unity.Entities.AttachToEntityClonerInjection:Initialize <",
                ) =>
            {
                Initializing
            }
            (Initializing, "ConvertAuthoringDataRoutine complete. Process was successful.") => {
                Converted
            }
            (Converted, "successfully loaded world file into SerializeWorld") => Loaded,
            (Loaded, "timescale = 0") => Recovered,
            _ => *self,
        };
        match (previous, *self) {
            (Unknown, Reported) => Some(MonoEvent::Report),
            (Loaded, Recovered) => Some(MonoEvent::Recovered),
            _ => None,
        }
    }

    fn recovered_line(lines: &[String]) -> Option<usize> {
        let mut state = Self::Initial;
        let mut report = None;
        for (index, line) in lines.iter().enumerate() {
            match state.observe(line) {
                Some(MonoEvent::Report) => report = Some(index),
                Some(MonoEvent::Recovered) => return report,
                None => {}
            }
        }
        None
    }
}

/// Unity logs the 30-second timeout as fatal even when Steam later accepts
/// the same server. BepInEx can echo both records on the managed console.
pub(crate) fn vrising_steam_connection(line: &str) -> Option<bool> {
    let line = line.trim();
    if line.strip_prefix("[Error  :     Unity] ").unwrap_or(line)
        == "Waited for GameServer LogOn for over 30 seconds. Fatal error."
    {
        Some(false)
    } else if line.strip_prefix("[Message:     Unity] ").unwrap_or(line)
        == "PlatformSystemBase - Server connected to Steam successfully!"
    {
        Some(true)
    } else {
        None
    }
}

const FATAL_PATTERNS: &[&str] = &[
    "fatal",
    "unhandled exception",
    "segmentation fault",
    "access violation",
    "assertion failed",
    "panic:",
];

fn unreal_crash_prefix(body: &str) -> bool {
    FATAL_PATTERNS
        .iter()
        .copied()
        .chain(["lowlevelfatalerror", "apperror called:"])
        .any(|prefix| {
            body.get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        })
}

// SteamNetworkingSockets emits this timing warning through its assertion logger.
// Its output can run directly into the next game message on a shared stream.
pub(crate) fn enshrouded_after_steam_lock_delay(line: &str) -> Option<&str> {
    let detail = line.trim_start().strip_prefix(
        r"src\steamnetworkingsockets\clientlib\steamnetworkingsockets_socketthread.cpp (",
    )?;
    let (source_line, wait) =
        detail.split_once(") : Assertion Failed: SteamnetworkingSockets service thread waited ")?;
    let (milliseconds, trailing) = wait.split_once(concat!(
        "ms for lock!  This directly adds to network latency!  ",
        "It could be a bug, but it's usually caused by general performance problem such as ",
        "thread starvation or a debug output handler taking too long.",
    ))?;
    source_line.parse::<u32>().ok()?;
    milliseconds.parse::<u32>().ok()?;
    Some(trailing)
}

#[derive(Clone, Copy)]
pub(crate) enum DstGenerationEvent {
    MissingPrefab,
    Retry,
    Complete,
}

pub(crate) fn dst_generation_event(line: &str) -> Option<DstGenerationEvent> {
    let body = native_dst_log_body(line)?;
    if body == "Generation complete, injecting world entities." {
        Some(DstGenerationEvent::Complete)
    } else if body.starts_with("An error occured during world gen we will retry!") {
        Some(DstGenerationEvent::Retry)
    } else if is_missing_required_prefab(body) {
        Some(DstGenerationEvent::MissingPrefab)
    } else {
        None
    }
}

/// DST writes world-generation progress without a newline. Console messages
/// can split that sequence, leaving a fragment before the next timestamp.
pub fn native_dst_log_body(line: &str) -> Option<&str> {
    const PROGRESS: &str = ".....10....20....30....40....50....60....70....80....90....100";
    let line = line.trim();
    let Some((prefix, timestamped)) = line.split_once('[') else {
        return Some(line);
    };
    if !(prefix.is_empty() || prefix.starts_with('.') && PROGRESS.contains(prefix)) {
        return Some(line);
    }
    let (timestamp, body) = timestamped.split_once("]: ")?;
    let mut parts = timestamp.split(':');
    let hours = parts.next()?;
    let minutes = parts.next()?;
    let seconds = parts.next()?;
    if parts.next().is_some()
        || hours.len() < 2
        || !hours.bytes().all(|byte| byte.is_ascii_digit())
        || ![minutes, seconds].iter().all(|part| {
            part.len() == 2
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && part.parse::<u8>().is_ok_and(|value| value < 60)
        })
    {
        return None;
    }
    Some(body.trim())
}

fn is_missing_required_prefab(body: &str) -> bool {
    let Some(rest) = body.strip_prefix("PANIC: missing required prefab [") else {
        return false;
    };
    let Some((prefab, counts)) = rest.split_once("]! Expected ") else {
        return false;
    };
    let Some((expected, actual)) = counts.split_once(", got ") else {
        return false;
    };
    !prefab.is_empty()
        && !prefab.contains(['[', ']'])
        && expected
            .parse::<u64>()
            .ok()
            .zip(actual.parse::<u64>().ok())
            .is_some_and(|(expected, actual)| actual < expected)
}

#[cfg(test)]
#[path = "runtime_log_diagnostics_tests.rs"]
mod tests;
