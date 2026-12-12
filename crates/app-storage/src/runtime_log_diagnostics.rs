/// Returns unresolved fatal diagnostics in their original log order.
pub fn runtime_fatal_log_lines(module_id: &str, lines: &[String]) -> Vec<String> {
    let module_id = module_id.trim();
    let is_dst = module_id.eq_ignore_ascii_case("dontstarve");
    let is_enshrouded = module_id.eq_ignore_ascii_case("enshrouded");
    let mut generation_completed = false;
    let mut completed_retry = false;
    let mut failures = Vec::new();
    for line in lines.iter().rev() {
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
        let diagnostic = if is_enshrouded {
            enshrouded_after_steam_lock_delay(line).unwrap_or(line)
        } else {
            line
        };
        let normalized = diagnostic.to_ascii_lowercase();
        if [
            "fatal",
            "unhandled exception",
            "segmentation fault",
            "access violation",
            "assertion failed",
            "panic:",
        ]
        .iter()
        .any(|pattern| normalized.contains(pattern))
        {
            failures.push(line.clone());
        }
    }
    failures.reverse();
    failures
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
