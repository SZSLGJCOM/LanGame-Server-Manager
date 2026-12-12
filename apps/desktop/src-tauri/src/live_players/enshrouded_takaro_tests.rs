use super::*;
use app_core::ProcessIdentity;

fn fixture() -> Value {
    json!({"gameId":"76561197960265729","steamId":"76561197960265729","online":true,
        "name":"Synthetic player","peerId":"0(1)","connectedAt":"2026-12-11T11:01:01.100Z",
        "group":"Friends","permissions":["CanEditBase"]})
}

#[test]
fn takaro_selection_requires_same_process_session_and_unprotected_player() {
    let context = Context {
        pid: 51,
        identity: ProcessIdentity {
            creation_time: 1111,
            image_path: "enshrouded_server.exe".into(),
        },
        root: std::path::PathBuf::new(),
    };
    let rows = players(json!([fixture()])).unwrap();
    let binding = format!(
        "tk:51:1111:23500:{}:{}",
        rows[0].steam_id,
        rows[0].session()
    );
    assert_eq!(
        selected_session(&context, &binding, &rows, 23501).unwrap(),
        rows[0].steam_id
    );
    assert!(selected_session(&context, &binding, &[], 23501).is_err());
    assert!(selected_session(&context, &binding, &rows, 40000).is_err());
    assert!(selected_session(&context, &binding.replace("1111", "1112"), &rows, 23501).is_err());
    for (field, value) in [
        ("peerId", json!("0(2)")),
        ("group", json!("unknown")),
        ("permissions", json!(["CanKickBan"])),
    ] {
        let mut changed = fixture();
        changed[field] = value;
        assert!(
            selected_session(
                &context,
                &binding,
                &players(json!([changed])).unwrap(),
                23501
            )
            .is_err()
        );
    }
    assert!(players(json!([fixture(), fixture()])).is_err());
}

#[test]
fn takaro_roster_keeps_native_account_ids_distinct_from_steam_ids() {
    let entry = json!({"gameId":"76561197960265729","steamId":"76561197960265729","accountId":"18446744073709551615"});
    let rows = bans(json!([entry.clone()])).unwrap();
    assert_eq!(response::decimal(&rows[0].account_id).unwrap(), u64::MAX);
    assert_ne!(rows[0].account_id, rows[0].steam_id);
    assert!(bans(json!([entry.clone(), entry])).is_err());
    assert!(bearer(&json!({"token":"a\r\nInjected: true"})).is_err());
}
