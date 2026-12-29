use serde_json::Value;

/// Each line becomes one argument. Invalid persisted settings leave the token
/// unresolved, so a malformed visibility flag can never expose a public table.
pub(super) fn launch_args(settings: &Value) -> Option<String> {
    let mut args = Vec::new();
    if settings
        .get("private_server")
        .map_or(Some(true), Value::as_bool)?
    {
        args.push("-ttsServerPrivate");
    }
    let ids = settings
        .get("admin_steam_ids")
        .map_or(Some(""), Value::as_str)?;
    let admins = app_core::tabletop_simulator::admin_argument(ids)?;
    if !admins.is_empty() {
        args.extend(["-ttsServerAdmins", &admins]);
    }
    let country = settings
        .get("server_country")
        .map_or(Some(""), Value::as_str)?;
    if !country.is_empty() {
        if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return None;
        }
        args.extend(["-ttsServerCountry", country]);
    }
    let workshop = settings
        .get("workshop_item_id")
        .map_or(Some(""), Value::as_str)?;
    if !workshop.is_empty() {
        if !app_core::workshop_ids::is_canonical_id(workshop) {
            return None;
        }
        args.extend(["-ttsServerWorkshopMod", workshop]);
    }
    Some(args.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tabletop_is_private_unless_explicitly_public_and_uses_one_admin_argument() {
        assert_eq!(launch_args(&json!({})).unwrap(), "-ttsServerPrivate");
        assert_eq!(launch_args(&json!({"private_server":false})).unwrap(), "");
        let settings = json!({
            "admin_steam_ids": "76561197960265729\n76561197960265730",
            "server_country": "ca",
            "workshop_item_id": "4294967296",
            "TTS_SERVER_AUTH_TOKEN": "fixture-generated-valid-value",
        });
        assert_eq!(
            launch_args(&settings).unwrap().lines().collect::<Vec<_>>(),
            [
                "-ttsServerPrivate",
                "-ttsServerAdmins",
                "76561197960265729,76561197960265730",
                "-ttsServerCountry",
                "ca",
                "-ttsServerWorkshopMod",
                "4294967296"
            ]
        );
    }

    #[test]
    fn tabletop_rejects_a_malformed_flag_or_extra_arguments() {
        for invalid in [
            json!({"private_server":"false"}),
            json!({"admin_steam_ids":42}),
            json!({"admin_steam_ids":"76561197960265729\n-ttsServerLoginToken"}),
            json!({"server_country":"FR\r\n-logFile"}),
            json!({"server_country":"-x"}),
            json!({"server_country":null}),
            json!({"workshop_item_id":123456}),
            json!({"workshop_item_id":"123456\n-logFile"}),
            json!({"workshop_item_id":"18446744073709551616"}),
        ] {
            assert_eq!(launch_args(&invalid), None);
        }
    }
}
