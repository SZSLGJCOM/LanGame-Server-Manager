#![cfg(test)]

use super::*;

const MISSING_PREFAB: &str =
    "[00:00:10]: PANIC: missing required prefab [sculpture_bishop]! Expected 1, got 0\t";
const RETRY: &str =
    "[00:00:10]: An error occured during world gen we will retry! [was \t1\t of \t5\t]\t";
const COMPLETE: &str = "[00:00:12]: Generation complete, injecting world entities.\t";
const READY: &str = "[00:00:23]: [LGSM-DST-READY:0123456789abcdef0123456789abcdef]\t";

fn classify(module_id: &str, lines: &[&str]) -> Vec<String> {
    runtime_fatal_log_lines(
        module_id,
        &lines
            .iter()
            .map(|line| String::from(*line))
            .collect::<Vec<_>>(),
    )
}

#[test]
fn core_keeper_requires_a_reloaded_world_after_mono_reports_an_unknown_signal() {
    let report = "a fatal error in the mono runtime or one of the native libraries";
    let reload = [
        "Native Crash Reporting",
        "=================================================================",
        "Got a UNKNOWN while executing native code. This usually indicates",
        report,
        "used by your application.",
        "ECSManager: ServerWorld conversion complete.",
        "ConvertAuthoringDataRoutine complete. Process was successful.",
        "successfully loaded world file into SerializeWorld",
        "timescale = 0",
    ];
    let mut readiness = crate::StartupLogReadiness::new("corekeeper").unwrap();
    for (i, line) in reload.iter().enumerate() {
        readiness.observe(line);
        let failures = classify("corekeeper", &reload[..=i]);
        assert_eq!(readiness.has_failed(), !failures.is_empty());
        assert_eq!(readiness.is_ready(), i + 1 == reload.len());
        if (3..reload.len() - 1).contains(&i) {
            assert_eq!(failures, [report]);
        }
    }
    assert_eq!(classify("vrising", &reload), [report]);
    for missing in 5..reload.len() {
        let mut incomplete = reload.to_vec();
        incomplete.remove(missing);
        assert_eq!(classify("corekeeper", &incomplete), [report]);
    }
    for issue in ["Got a SIGSEGV", "Unhandled exception", "fatal: disk full"] {
        let mut failed = reload;
        failed[if issue == "Got a SIGSEGV" { 2 } else { 4 }] = issue;
        readiness.reset();
        for line in failed {
            readiness.observe(line);
        }
        assert!(readiness.has_failed());
        assert!(!classify("corekeeper", &failed).is_empty());
    }
    assert_eq!(classify("corekeeper", &[report, "timescale = 0"]), [report]);
}

#[test]
fn runtime_fatal_log_recognizes_completed_dst_world_generation_retry() {
    assert!(classify("dontstarve", &[MISSING_PREFAB, RETRY, COMPLETE, READY]).is_empty());
    assert!(
        classify(
            " DontStarve ",
            &[
                "PANIC: missing required prefab [sculpture_bishop]! Expected 1, got 0",
                "An error occured during world gen we will retry! [was 1 of 5]",
                "Generation complete, injecting world entities.",
            ],
        )
        .is_empty()
    );
}

#[test]
fn runtime_fatal_log_recovery_preserves_other_fatal_diagnostics_and_order() {
    let first = "[00:00:09]: FATAL: unrelated subsystem failed";
    let last = "[00:00:24]: unhandled exception in server";
    assert_eq!(
        classify(
            "dontstarve",
            &[first, MISSING_PREFAB, RETRY, COMPLETE, READY, last],
        ),
        [first, last]
    );
}

#[test]
fn runtime_fatal_log_requires_retry_then_generation_completion() {
    for lines in [
        vec![MISSING_PREFAB],
        vec![MISSING_PREFAB, RETRY],
        vec![MISSING_PREFAB, COMPLETE],
        vec![MISSING_PREFAB, READY],
        vec![MISSING_PREFAB, RETRY, READY],
        vec![COMPLETE, MISSING_PREFAB, RETRY],
        vec![RETRY, MISSING_PREFAB, COMPLETE],
        vec![MISSING_PREFAB, COMPLETE, RETRY],
    ] {
        assert_eq!(
            classify("dontstarve", &lines),
            [MISSING_PREFAB],
            "{lines:?}"
        );
    }
}

#[test]
fn runtime_fatal_log_world_generation_recovery_is_dst_only() {
    for module_id in ["minecraft", "test", "projectzomboid"] {
        assert_eq!(
            classify(module_id, &[MISSING_PREFAB, RETRY, COMPLETE, READY]),
            [MISSING_PREFAB]
        );
    }
}

#[test]
fn runtime_fatal_log_recovery_rejects_console_echoes_and_non_native_markers() {
    for (retry, complete) in [
        (
            "[00:00:11]: RemoteCommandInput: print('An error occured during world gen we will retry!')",
            COMPLETE,
        ),
        (
            RETRY,
            "[00:00:12]: RemoteCommandInput: print('Generation complete, injecting world entities.')",
        ),
        (
            RETRY,
            "[player]: Generation complete, injecting world entities.",
        ),
        (
            RETRY,
            "[00:00:12]: Generation complete, injecting world entities. failed",
        ),
    ] {
        assert_eq!(
            classify("dontstarve", &[MISSING_PREFAB, retry, complete, READY]),
            [MISSING_PREFAB]
        );
    }
}

#[test]
fn runtime_fatal_log_only_recognizes_the_native_missing_prefab_diagnostic() {
    for panic in [
        "[00:00:10]: PANIC: actual Lua failure",
        "[00:00:10]: PANIC: missing required prefab [bishop]! Expected one, got zero",
        "[00:00:10]: PANIC: missing required prefab [bishop]! Expected 1, got 0 after crash",
        "[00:00:10]: RemoteCommandInput: print('PANIC: missing required prefab [bishop]! Expected 1, got 0')",
    ] {
        assert_eq!(
            classify("dontstarve", &[panic, RETRY, COMPLETE, READY]),
            [panic]
        );
    }
}

#[test]
fn runtime_fatal_log_resolves_retried_attempts_but_preserves_new_failures() {
    let second = "[00:00:11]: PANIC: missing required prefab [sculpture_rook]! Expected 2, got 1";
    let later = "[00:00:25]: PANIC: missing required prefab [sculpture_knight]! Expected 1, got 0";
    assert_eq!(
        classify(
            "dontstarve",
            &[MISSING_PREFAB, RETRY, second, RETRY, COMPLETE, READY, later],
        ),
        [later]
    );
}

#[test]
fn runtime_fatal_log_preserves_existing_generic_matching() {
    let lines = [
        "FATAL: failure",
        "Unhandled Exception",
        "segmentation fault",
        "Access Violation",
        "Assertion Failed",
        "PANIC: failure",
    ];
    assert_eq!(classify("test", &lines), lines);
    assert!(classify("dontstarve", &[RETRY, COMPLETE, READY]).is_empty());
}

#[test]
fn enshrouded_online_session_survives_the_steam_network_lock_delay_warning() {
    let delay = concat!(
        r"src\steamnetworkingsockets\clientlib\steamnetworkingsockets_socketthread.cpp (2696) : ",
        "Assertion Failed: SteamnetworkingSockets service thread waited 136ms for lock!  ",
        "This directly adds to network latency!  It could be a bug, but it's usually caused by ",
        "general performance problem such as thread starvation or a debug output handler taking too long.",
    );
    let online =
        "[Session] finished transition from 'Lobby' to 'Host_Online' (current='Host_Online')!";
    let mut readiness = crate::StartupLogReadiness::new("enshrouded").unwrap();
    readiness.observe(delay);
    assert!(!readiness.has_failed() && !readiness.is_ready());
    readiness.observe(online);
    assert!(readiness.is_ready());

    readiness.reset();
    let merged_start = format!("{delay}[app] start creation step Init_Session");
    readiness.observe(&merged_start);
    assert!(!readiness.has_failed() && !readiness.is_ready());
    readiness.observe(&format!("{delay}{online}"));
    assert!(readiness.is_ready());
    let merged_fatal = format!("{delay}Unhandled exception");
    assert_eq!(classify("enshrouded", &[&merged_fatal]), [merged_fatal]);

    let other_assertion = delay.replace("waited 136ms for lock!", "received an invalid packet!");
    readiness.observe(&other_assertion);
    readiness.observe(online);
    assert!(readiness.has_failed() && !readiness.is_ready());
    assert_eq!(
        classify("enshrouded", &[delay, &other_assertion]),
        [other_assertion]
    );
    assert_eq!(classify("sonsoftheforest", &[delay]), [delay]);
}
