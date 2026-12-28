use app_core::InstanceDetails;
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
pub(super) struct ProcessExitIssue {
    pub run_id: i64,
    pub process_key: String,
    pub exit_code: Option<i32>,
    pub reason: &'static str,
}

#[derive(Debug)]
pub(super) enum RecoveryBackup {
    Deferred(Box<InstanceDetails>),
    Created,
    Failed,
}

/// Automatic maintenance, application exit and stop-dependent operations must
/// still reject a crash. An interactive caller also needs the final liveness
/// evidence to distinguish a crashed game from one that refused to stop.
#[derive(Debug)]
pub(super) enum StopRunError {
    Failed(String),
    AbnormalExit {
        issues: Vec<ProcessExitIssue>,
        active_process_count: usize,
        refresh_error: Option<String>,
        recovery: Option<RecoveryBackup>,
    },
}

impl std::error::Error for StopRunError {}

impl From<String> for StopRunError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl std::fmt::Display for StopRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(error) => f.write_str(error),
            Self::AbnormalExit {
                issues,
                refresh_error,
                ..
            } => {
                f.write_str(stop_error_fields(issues).0)?;
                for issue in issues {
                    write!(f, ": {}: {}", issue.process_key, issue.reason)?;
                    if let Some(code) = issue.exit_code {
                        write!(f, " (0x{:08X}, {})", code as u32, code)?;
                    }
                }
                if let Some(error) = refresh_error {
                    write!(f, "; failed to refresh finalized state: {error}")?;
                }
                Ok(())
            }
        }
    }
}

fn stop_error_fields(issues: &[ProcessExitIssue]) -> (&'static str, &'static str) {
    if issues.iter().any(|issue| issue.exit_code.is_none()) {
        ("shutdown_exit_unknown", "exits")
    } else {
        ("native_shutdown_crash", "crashes")
    }
}

impl StopRunError {
    pub(super) fn log_event(&self) -> &'static str {
        match self {
            Self::Failed(_) => "instance.stop.failed",
            Self::AbnormalExit { issues, .. }
                if issues.iter().any(|issue| issue.exit_code.is_none()) =>
            {
                "instance.stop.exit_unknown"
            }
            Self::AbnormalExit { .. } => "instance.stop.native_crash",
        }
    }

    pub(super) fn into_command_error(self, details: &InstanceDetails) -> String {
        match &self {
            Self::AbnormalExit {
                issues,
                active_process_count: 0,
                recovery,
                ..
            } => {
                let (code, field) = stop_error_fields(issues);
                json!({
                    "code": code,
                    "message": self.to_string(),
                    "instance_id": details.summary.id,
                    "module_id": details.summary.module_id,
                    "active_process_count": 0,
                    "auto_backup_skipped": details.auto_backup_on_stop,
                    "recovery_backup_created": match recovery {
                        Some(RecoveryBackup::Created) => Some(true),
                        Some(RecoveryBackup::Failed) => Some(false),
                        _ => None,
                    },
                    (field): issues,
                })
                .to_string()
            }
            _ => self.to_string(),
        }
    }
}

pub(super) fn stop_exit_issue(module_id: &str, exit_code: Option<i32>) -> Option<&'static str> {
    native_crash_exit_reason(module_id, exit_code).or(match (module_id, exit_code) {
        // Conan can close its log before a teardown fault reaches Windows.
        ("conanexiles", None) => Some("Conan server exit code unavailable"),
        ("conanexiles", Some(code)) if code != 0 => Some("Conan server did not exit normally"),
        // Each DST shard must confirm its save and then exit successfully.
        ("dontstarve", None) => Some("DST shard exit code unavailable after saving"),
        ("dontstarve", Some(code)) if code != 0 => {
            Some("DST shard did not exit normally after saving")
        }
        _ => None,
    })
}

const UE_CRASH_REPORTER_CRASHED: u32 = 777_003;
const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;

// The stock server can expose the teardown fault directly or fail inside
// Unreal's crash reporter. Neither outcome confirms a completed world save.
pub(super) fn conan_recovery_exit(exit_code: Option<i32>) -> bool {
    matches!(
        exit_code.map(|code| code as u32),
        Some(UE_CRASH_REPORTER_CRASHED | STATUS_ACCESS_VIOLATION)
    )
}

/// Windows preserves exception codes as unsigned bits. Application-defined
/// exit codes use the reporting game's own namespace.
pub(super) fn native_crash_exit_reason(
    module_id: &str,
    exit_code: Option<i32>,
) -> Option<&'static str> {
    match exit_code? as u32 {
        // ECrashExitCodes in UE 5.8. The original exception requires a crash trace.
        UE_CRASH_REPORTER_CRASHED if matches!(module_id, "arksurvivalascended" | "conanexiles") => {
            Some("Unreal Engine CrashReporterCrashed")
        }
        0x8000_0001 => Some("STATUS_GUARD_PAGE_VIOLATION"),
        0x8000_0002 => Some("STATUS_DATATYPE_MISALIGNMENT"),
        0x8000_0003 => Some("STATUS_BREAKPOINT"),
        0x8000_0004 => Some("STATUS_SINGLE_STEP"),
        STATUS_ACCESS_VIOLATION => Some("STATUS_ACCESS_VIOLATION"),
        0xC000_0006 => Some("STATUS_IN_PAGE_ERROR"),
        0xC000_001D => Some("STATUS_ILLEGAL_INSTRUCTION"),
        0xC000_0025 => Some("STATUS_NONCONTINUABLE_EXCEPTION"),
        0xC000_0026 => Some("STATUS_INVALID_DISPOSITION"),
        0xC000_008C => Some("STATUS_ARRAY_BOUNDS_EXCEEDED"),
        0xC000_008D => Some("STATUS_FLOAT_DENORMAL_OPERAND"),
        0xC000_008E => Some("STATUS_FLOAT_DIVIDE_BY_ZERO"),
        0xC000_008F => Some("STATUS_FLOAT_INEXACT_RESULT"),
        0xC000_0090 => Some("STATUS_FLOAT_INVALID_OPERATION"),
        0xC000_0091 => Some("STATUS_FLOAT_OVERFLOW"),
        0xC000_0092 => Some("STATUS_FLOAT_STACK_CHECK"),
        0xC000_0093 => Some("STATUS_FLOAT_UNDERFLOW"),
        0xC000_0094 => Some("STATUS_INTEGER_DIVIDE_BY_ZERO"),
        0xC000_0095 => Some("STATUS_INTEGER_OVERFLOW"),
        0xC000_0096 => Some("STATUS_PRIVILEGED_INSTRUCTION"),
        0xC000_00FD => Some("STATUS_STACK_OVERFLOW"),
        0xC000_0374 => Some("STATUS_HEAP_CORRUPTION"),
        0xC000_0409 => Some("STATUS_STACK_BUFFER_OVERRUN"),
        0xC000_0417 => Some("STATUS_INVALID_CRUNTIME_PARAMETER"),
        0xC000_0420 => Some("STATUS_ASSERTION_FAILURE"),
        0xC000_0602 => Some("STATUS_FAIL_FAST_EXCEPTION"),
        0xE043_4352 => Some("CLR_EXCEPTION"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{conan_recovery_exit, native_crash_exit_reason, stop_exit_issue};

    #[test]
    fn conan_stop_requires_an_observed_zero_exit() {
        assert_eq!(stop_exit_issue("conanexiles", Some(0)), None);
        for code in [None, Some(1), Some(0xC000_013A_u32 as i32)] {
            assert!(stop_exit_issue("conanexiles", code).is_some());
            assert!(!conan_recovery_exit(code));
            assert_eq!(stop_exit_issue("fixture", code), None);
        }
    }

    #[test]
    fn crash_reporter_exit_is_scoped_to_confirmed_unreal_servers() {
        for module_id in ["arksurvivalascended", "conanexiles"] {
            assert_eq!(
                native_crash_exit_reason(module_id, Some(777_003)),
                Some("Unreal Engine CrashReporterCrashed")
            );
            assert_eq!(native_crash_exit_reason(module_id, Some(0)), None);
        }
        assert_eq!(native_crash_exit_reason("rust", Some(777_003)), None);
        for code in [777_003, -1_073_741_819] {
            assert!(conan_recovery_exit(Some(code)));
            assert!(native_crash_exit_reason("conanexiles", Some(code)).is_some());
        }
        for code in [None, Some(0), Some(1), Some(0xC000_00FD_u32 as i32)] {
            assert!(!conan_recovery_exit(code));
        }
    }

    #[test]
    fn native_exit_classification_rejects_windows_crash_statuses() {
        assert_eq!(
            native_crash_exit_reason("fixture", Some(-2147483645)),
            Some("STATUS_BREAKPOINT")
        );
        assert_eq!(
            native_crash_exit_reason("fixture", Some(-532462766)),
            Some("CLR_EXCEPTION")
        );
        for code in [
            0xC000_0005_u32,
            0xC000_00FD,
            0xC000_0374,
            0xC000_0409,
            0xC000_0602,
        ] {
            assert!(
                native_crash_exit_reason("fixture", Some(code as i32)).is_some(),
                "0x{code:08X}"
            );
        }
    }

    #[test]
    fn native_exit_classification_does_not_treat_every_nonzero_code_as_a_crash() {
        for code in [
            None,
            Some(0),
            Some(1),
            Some(-1),
            Some(-1073741510),
            Some(0x8000_0005_u32 as i32),
        ] {
            assert_eq!(native_crash_exit_reason("fixture", code), None, "{code:?}");
        }
    }
}
