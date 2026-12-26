use super::*;
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

const STEAM: &str = "76561197960265729";
const ACCOUNT: u64 = 9_007_199_254_740_993;

fn online() -> Value {
    json!({"gameId":STEAM, "steamId":STEAM, "name":"Synthetic player", "peerId":"0(1)",
        "connectedAt":"2026-12-11T11:01:01.100Z", "online":true, "group":"Friends", "permissions":["CanEditBase"]})
}

struct Fixture {
    dir: PathBuf,
    token: String,
    posted: Vec<String>,
    persist_ban: bool,
    game_build: &'static str,
    version: &'static str,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.dir.join("enshrouded_server.json"));
        let _ = fs::remove_dir(&self.dir);
    }
}

impl Fixture {
    async fn serve(&mut self, mut stream: TcpStream) {
        let mut reader = BufReader::new(&mut stream);
        let mut first = String::new();
        reader.read_line(&mut first).await.unwrap();
        let mut length = None;
        let mut authenticated = false;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            if line == "\r\n" {
                break;
            }
            let (name, value) = line.trim_end().split_once(": ").unwrap();
            if name == "Content-Length" {
                length = Some(value.parse::<usize>().unwrap());
            }
            if name == "Authorization" {
                authenticated = value == format!("Bearer {}", self.token);
            }
        }
        assert!(authenticated);
        let mut body = vec![0; length.unwrap()];
        reader.read_exact(&mut body).await.unwrap();
        let output = match first.trim_end() {
            "GET /health HTTP/1.1" => json!({"gameBuild":self.game_build,"version":self.version,"status":"ok",
                "capabilities":{"gameThread":"ok","players":"ok","kick":"ok","ban":"ok","listBans":"ok"}}),
            "GET /players HTTP/1.1" if self.posted.is_empty() => json!([online()]),
            "GET /players HTTP/1.1" => json!([]),
            "GET /bans HTTP/1.1" if self.posted.iter().any(|v| v == "ban") => {
                json!([{"gameId":STEAM, "steamId":STEAM, "accountId":ACCOUNT.to_string()}])
            }
            "GET /bans HTTP/1.1" => json!([]),
            "POST /kick HTTP/1.1" | "POST /ban HTTP/1.1" => {
                assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({"gameId":STEAM}));
                let action = if first.starts_with("POST /ban ") { "ban" } else { "kick" };
                self.posted.push(action.into());
                if action == "ban" && self.persist_ban {
                    fs::write(self.dir.join("enshrouded_server.json"),
                        json!({"bannedAccounts":[{"accountId":ACCOUNT}]}).to_string()).unwrap();
                }
                json!({"success":true})
            }
            other => panic!("unexpected fixture request {other}"),
        }.to_string();
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            output.len()
        );
        stream.write_all(headers.as_bytes()).await.unwrap();
        stream.write_all(output.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn takaro_dispatch_requires_disconnect_and_persisted_ban_and_never_reposts() {
    for (action, persist_ban) in [("kick", false), ("ban", true), ("ban", false)] {
        let root =
            std::env::temp_dir().join(format!("lgsm-takaro-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("enshrouded_server.json"),
            r#"{"bannedAccounts":[]}"#,
        )
        .unwrap();
        let pid = std::process::id();
        let context = Context {
            pid,
            identity: app_runtime::inspect_process_identity(pid).unwrap().unwrap(),
            root: root.clone(),
        };
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let port = listener.local_addr().unwrap().port();
        let (build, game_build, version) = if action == "kick" {
            (takaro_package::GAME_1321983, "1321983", "0.12.1")
        } else {
            (takaro_package::GAME_1326332, "1326332", "0.15.1")
        };
        let api = http::LocalApi::test_listener(port, token.clone(), build, version);
        let wrong_game = http::LocalApi::test_listener(
            port,
            token.clone(),
            takaro_package::GAME_1321983,
            version,
        );
        let (finish, mut finished) = oneshot::channel();
        let server = tokio::spawn(async move {
            let mut fixture = Fixture {
                dir: root,
                token,
                posted: Vec::new(),
                persist_ban,
                game_build,
                version,
            };
            loop {
                tokio::select! {
                    _ = &mut finished => break,
                    connection = listener.accept() => fixture.serve(connection.unwrap().0).await,
                }
            }
            fixture.posted.clone()
        });
        let row: Player = serde_json::from_value(online()).unwrap();
        let binding = format!(
            "tk:{}:{}:{}:{}:{}",
            pid,
            context.identity.creation_time,
            transport::tick().unwrap(),
            STEAM,
            row.session()
        );
        if action == "ban" {
            assert!(
                dispatch(&wrong_game, &context, action, &binding)
                    .await
                    .is_err()
            );
        }
        let result = dispatch(&api, &context, action, &binding).await;
        if action == "kick" {
            assert_eq!(result.unwrap().banned, None);
        } else if persist_ban {
            let receipt = result.unwrap();
            assert_eq!((receipt.account_id, receipt.banned), (ACCOUNT, Some(true)));
        } else {
            let error = result
                .err()
                .expect("An accepted POST alone cannot confirm the native ban.");
            assert!(error.contains("outcome is unknown"), "{error}");
        }
        finish.send(()).unwrap();
        assert_eq!(server.await.unwrap(), [action]);
    }
}
