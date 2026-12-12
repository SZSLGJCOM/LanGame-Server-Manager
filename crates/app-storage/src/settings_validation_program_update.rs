use app_core::{InstanceModUpdatePolicy, InstanceProgramUpdatePolicy, InstanceUpdatePolicies};
use serde_json::{Map, Value};

use crate::StorageError;

pub(super) fn validate(module_id: &str, settings: &Map<String, Value>) -> Result<(), StorageError> {
    read_policies(module_id, settings).map(|_| ())
}

fn read_policies(
    module_id: &str,
    settings: &Map<String, Value>,
) -> Result<InstanceUpdatePolicies, StorageError> {
    let invalid = |field: &str, message| StorageError::InvalidModuleSetting {
        module_id: module_id.to_owned(),
        field: field.to_owned(),
        message,
    };
    let program = InstanceProgramUpdatePolicy::from_settings(settings)
        .map_err(|error| invalid("program_update", error))?;
    let mods = InstanceModUpdatePolicy::from_settings(settings, program)
        .map_err(|error| invalid("mod_update", error))?;
    Ok(InstanceUpdatePolicies { program, mods })
}

pub(crate) fn validate_update_policy_change(
    module_id: &str,
    persisted: &Map<String, Value>,
    incoming: &Map<String, Value>,
    active: bool,
) -> Result<(), StorageError> {
    let previous = read_policies(module_id, persisted)?;
    let next = read_policies(module_id, incoming)?;
    if active && previous != next {
        let field = if previous.program != next.program {
            "program_update.policy"
        } else {
            "mod_update.policy"
        };
        return Err(StorageError::InvalidModuleSetting {
            module_id: module_id.to_owned(),
            field: field.to_owned(),
            message: "请先停止实例并取消待启动操作，再更改启动更新策略。".to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_validation::{SettingsValidationPhase, validate_settings_against_schema};
    use serde_json::json;

    #[test]
    fn program_update_validation_does_not_depend_on_a_module_schema() {
        for phase in [
            SettingsValidationPhase::Creation,
            SettingsValidationPhase::Complete,
        ] {
            validate_settings_against_schema(None, &Map::new(), phase).unwrap();
            for policy in ["automatic", "fast", "pinned"] {
                let settings =
                    Map::from_iter([("program_update".into(), json!({"policy": policy}))]);
                validate_settings_against_schema(None, &settings, phase).unwrap();
            }
            for value in [
                json!(null),
                json!("pinned"),
                json!({"policy": false}),
                json!({"policy": "latest"}),
                json!({"polciy": "pinned"}),
            ] {
                let settings = Map::from_iter([("program_update".into(), value)]);
                let error = validate_settings_against_schema(None, &settings, phase).unwrap_err();
                assert!(
                    matches!(error, StorageError::InvalidModuleSetting { field, .. }
                    if field == "program_update")
                );
            }
            for value in [
                json!(null),
                json!({"policy": "pinned"}),
                json!({"polciy": "fast"}),
            ] {
                let settings = Map::from_iter([("mod_update".into(), value)]);
                let error = validate_settings_against_schema(None, &settings, phase).unwrap_err();
                assert!(
                    matches!(error, StorageError::InvalidModuleSetting { field, .. }
                    if field == "mod_update")
                );
            }
        }
    }
}
