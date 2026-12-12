use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

/// Pinned instances keep their current program bytes until this policy changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceProgramUpdatePolicy {
    #[default]
    Automatic,
    Fast,
    Pinned,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceModUpdatePolicy {
    #[default]
    Automatic,
    Fast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceUpdatePolicies {
    pub program: InstanceProgramUpdatePolicy,
    pub mods: InstanceModUpdatePolicy,
}

/// Cheap evidence for reusing files at startup after their contents were verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupFileStamp {
    pub size: u64,
    modified: (i64, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupFileChange {
    Unchanged,
    TimestampChanged,
    SizeChanged,
}

impl StartupFileStamp {
    pub fn from_metadata(metadata: &std::fs::Metadata) -> std::io::Result<Self> {
        let modified_ns = match metadata.modified()?.duration_since(std::time::UNIX_EPOCH) {
            Ok(duration) => duration.as_nanos() as i128,
            Err(before_epoch) => -(before_epoch.duration().as_nanos() as i128),
        };
        Self::from_unix_nanos(metadata.len(), modified_ns)
    }

    pub fn from_unix_nanos(size: u64, modified_ns: i128) -> std::io::Result<Self> {
        Ok(Self {
            size,
            modified: (
                i64::try_from(modified_ns.div_euclid(1_000_000_000))
                    .map_err(std::io::Error::other)?,
                modified_ns.rem_euclid(1_000_000_000) as u32,
            ),
        })
    }

    /// Compare the current metadata with this verified stamp. A timestamp-only
    /// change can reuse the baseline after hashing this file.
    pub fn compare(self, current: Self) -> StartupFileChange {
        if self.size != current.size {
            StartupFileChange::SizeChanged
        } else if self.modified != current.modified {
            StartupFileChange::TimestampChanged
        } else {
            StartupFileChange::Unchanged
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateSettings<P> {
    #[serde(default)]
    policy: P,
}

fn read_policy<P: DeserializeOwned + Default>(
    settings: &Map<String, Value>,
    section: &str,
) -> Result<Option<P>, String> {
    let Some(value) = settings.get(section) else {
        return Ok(None);
    };
    if !value.is_object() {
        return Err(format!("invalid {section}: must be a JSON object"));
    }
    serde_json::from_value::<UpdateSettings<P>>(value.clone())
        .map(|settings| Some(settings.policy))
        .map_err(|error| format!("invalid {section}: {error}"))
}

fn parse_settings(settings_json: &str) -> Result<Map<String, Value>, String> {
    serde_json::from_str(settings_json)
        .map_err(|error| format!("invalid instance settings: {error}"))
}

impl InstanceProgramUpdatePolicy {
    pub fn from_settings(settings: &Map<String, Value>) -> Result<Self, String> {
        Ok(read_policy(settings, "program_update")?.unwrap_or_default())
    }

    pub fn from_settings_json(settings_json: &str) -> Result<Self, String> {
        Self::from_settings(&parse_settings(settings_json)?)
    }
}

impl InstanceModUpdatePolicy {
    pub fn from_settings(
        settings: &Map<String, Value>,
        program: InstanceProgramUpdatePolicy,
    ) -> Result<Self, String> {
        // A saved Fast policy from before the split covered both the server and its mods.
        match read_policy(settings, "mod_update")? {
            Some(policy) => Ok(policy),
            None if program == InstanceProgramUpdatePolicy::Fast => Ok(Self::Fast),
            None => Ok(Self::Automatic),
        }
    }
}

impl InstanceUpdatePolicies {
    pub fn from_settings_json(settings_json: &str) -> Result<Self, String> {
        let settings = parse_settings(settings_json)?;
        let program = InstanceProgramUpdatePolicy::from_settings(&settings)?;
        let mods = InstanceModUpdatePolicy::from_settings(&settings, program)?;
        Ok(Self { program, mods })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn program_update_defaults_to_automatic_and_accepts_explicit_policies() {
        for value in [
            json!({}),
            json!({"program_update": {}}),
            json!({"program_update": {"policy": "automatic"}}),
        ] {
            assert_eq!(
                InstanceProgramUpdatePolicy::from_settings_json(&value.to_string()).unwrap(),
                InstanceProgramUpdatePolicy::Automatic
            );
        }
        for (name, policy) in [
            ("fast", InstanceProgramUpdatePolicy::Fast),
            ("pinned", InstanceProgramUpdatePolicy::Pinned),
        ] {
            let settings = json!({"program_update":{"policy":name}});
            assert_eq!(
                InstanceProgramUpdatePolicy::from_settings_json(&settings.to_string()).unwrap(),
                policy
            );
        }
    }

    #[test]
    fn program_update_rejects_invalid_or_ambiguous_settings() {
        for value in [
            json!(null),
            json!([]),
            json!(false),
            json!("pinned"),
            json!({"policy": null}),
            json!({"policy": true}),
            json!({"policy": "latest"}),
            json!({"polciy": "pinned"}),
        ] {
            let settings = json!({"program_update": value});
            assert!(
                InstanceProgramUpdatePolicy::from_settings_json(&settings.to_string()).is_err()
            );
        }
        assert!(InstanceProgramUpdatePolicy::from_settings_json("[]").is_err());
    }

    #[test]
    fn explicit_mod_policy_overrides_the_legacy_fast_start_default() {
        use InstanceModUpdatePolicy as Mods;
        use InstanceProgramUpdatePolicy as Program;

        for (settings, program, mods) in [
            (json!({}), Program::Automatic, Mods::Automatic),
            (
                json!({"program_update":{"policy":"pinned"}}),
                Program::Pinned,
                Mods::Automatic,
            ),
            (
                json!({"program_update":{"policy":"fast"}}),
                Program::Fast,
                Mods::Fast,
            ),
            (
                json!({"mod_update":{"policy":"fast"}}),
                Program::Automatic,
                Mods::Fast,
            ),
            (
                json!({"program_update":{"policy":"fast"},"mod_update":{}}),
                Program::Fast,
                Mods::Automatic,
            ),
            (
                json!({"program_update":{"policy":"fast"},"mod_update":{"policy":"automatic"}}),
                Program::Fast,
                Mods::Automatic,
            ),
            (
                json!({"program_update":{"policy":"pinned"},"mod_update":{"policy":"fast"}}),
                Program::Pinned,
                Mods::Fast,
            ),
        ] {
            assert_eq!(
                InstanceUpdatePolicies::from_settings_json(&settings.to_string()).unwrap(),
                InstanceUpdatePolicies { program, mods }
            );
        }
    }
}
