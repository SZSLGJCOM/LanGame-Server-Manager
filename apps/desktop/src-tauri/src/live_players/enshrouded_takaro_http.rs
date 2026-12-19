use std::net::Ipv4Addr;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::{
    Context, PORT, UNSUPPORTED_BUILD, bearer, capable, io, takaro_package, transport,
    verify_installed,
};

pub(super) struct LocalApi {
    token: String,
    port: u16,
    build: takaro_package::Build,
    version: &'static str,
}

impl LocalApi {
    pub(super) async fn open(context: &Context) -> Result<Self, String> {
        let context = context.clone();
        tokio::task::spawn_blocking(move || {
            transport::verify_process(&context)?;
            let _root = io::pin_directory(&context.root)?;
            let exe = io::executable_digest(&context.root.join("enshrouded_server.exe"))?;
            let build = takaro_package::Build::for_executable(&exe).ok_or(UNSUPPORTED_BUILD)?;
            let version = verify_installed(&context.root, build)?;
            let dir = context.root.join("takaro");
            let _directory = io::pin_directory(&dir)?;
            let config =
                serde_json::from_slice(&io::read_regular(&dir.join("plugin.json"), 64 * 1024)?)
                    .map_err(|_| "Cannot read the local Takaro settings.")?;
            Ok(Self {
                token: bearer(&config)?.to_owned(),
                port: PORT,
                build,
                version,
            })
        })
        .await
        .map_err(|_| "Cannot verify the selected Takaro installation.")?
    }

    #[cfg(all(test, windows))]
    pub(super) fn test_listener(
        port: u16,
        token: String,
        build: takaro_package::Build,
        version: &'static str,
    ) -> Self {
        Self {
            token,
            port,
            build,
            version,
        }
    }

    pub(super) async fn health(&self, context: &Context) -> Result<Value, String> {
        let info = self.call(context, "/health", None).await?;
        if info["gameBuild"] != self.build.version
            || info["version"] != self.version
            || info["status"] != "ok"
            || !capable(&info, "gameThread")
            || !capable(&info, "players")
        {
            return Err("The selected local connector has not verified the running game and its player list.".into());
        }
        Ok(info)
    }

    pub(super) async fn call(
        &self,
        context: &Context,
        path: &'static str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        const LIMIT: usize = 256 * 1024;
        let request = async {
            let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
                .await
                .map_err(|_| "The local Takaro connector is unavailable on port 18890.")?;
            // Verify the connected peer before sending either the instance secret or a mutation.
            crate::local_game_socket::verify_peer(&socket, context.pid, &context.identity)?;
            let method = if body.is_some() { "POST" } else { "GET" };
            let body = body.map(|value| value.to_string()).unwrap_or_default();
            let headers = format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                self.port,
                self.token,
                body.len()
            );
            socket
                .write_all(headers.as_bytes())
                .await
                .map_err(|_| "The local connector request was interrupted.")?;
            socket
                .write_all(body.as_bytes())
                .await
                .map_err(|_| "The local connector request was interrupted.")?;
            let mut bytes = Vec::new();
            socket
                .take((LIMIT + 1) as u64)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| "The local connector closed without a complete response.")?;
            if bytes.len() > LIMIT {
                return Err("The local connector exceeded the response limit.".into());
            }
            decode(&bytes)
        };
        tokio::time::timeout(Duration::from_secs(4), request).await
            .map_err(|_| "Timed out waiting for the local connector. Refresh the roster before retrying an action.")?
    }
}

fn decode(bytes: &[u8]) -> Result<Value, String> {
    let split = bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .filter(|n| *n <= 8192)
        .ok_or("The local connector returned malformed HTTP headers.")?;
    let head =
        std::str::from_utf8(&bytes[..split]).map_err(|_| "Invalid local connector headers.")?;
    let body = &bytes[split + 4..];
    let mut lines = head.split("\r\n");
    let mut status = lines.next().unwrap_or_default().split_ascii_whitespace();
    if status.next() != Some("HTTP/1.1") {
        return Err("The local connector returned an unsupported HTTP response.".into());
    }
    let code: u16 = status
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or("Invalid local connector HTTP status.")?;
    let mut length = None;
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or("Invalid local connector header.")?;
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err("The local connector returned unsupported HTTP framing.".into());
        }
        if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() {
                return Err("The local connector returned conflicting HTTP framing.".into());
            }
            length = Some(
                value
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| "Invalid local connector content length.")?,
            );
        }
    }
    if length != Some(body.len()) {
        return Err("The local connector response is incomplete.".into());
    }
    match code {
        200 => serde_json::from_slice(body)
            .map_err(|_| "The local connector returned invalid JSON.".into()),
        401 | 403 => Err("The local connector rejected this instance's credentials.".into()),
        404 => {
            let detail: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            let message = match detail["error"].as_str().unwrap_or_default() {
                "player not online" => {
                    "The selected player is offline. Refresh the current roster."
                }
                error if error.starts_with("account hash for this SteamID is unknown") => {
                    "The local connector has not observed this player's native account."
                }
                error if error.starts_with("not served over HTTP") => {
                    "This connector has not enabled its local management routes."
                }
                _ => "The selected player or route is unavailable on the local connector.",
            };
            Err(message.into())
        }
        409 | 503 => Err(
            "The local connector declined the action or is not ready. Refresh the current roster."
                .into(),
        ),
        _ => Err(format!(
            "The local connector returned HTTP {code}. Verify the current state before retrying."
        )),
    }
}
