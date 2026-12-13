use super::*;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

async fn fetch(
    size: usize,
    reply: impl Fn(&str) -> (&'static str, Vec<u8>),
) -> (Result<Vec<u8>, DownloadFailure>, usize) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!(
        "http://{}/asset?sig=private",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    let mut calls = 0;
    let serve = async {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut socket).lines();
            let mut range = None;
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: ") {
                    range = Some(value.to_owned());
                }
            }
            calls += 1;
            let (status, body) = reply(&range.unwrap());
            let headers = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
            socket.write_all(headers.as_bytes()).await.unwrap();
            let _ = socket.write_all(&body).await;
        }
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let result = tokio::select! {
        result = download_archive(&client, url, size, deadline) => result,
        _ = serve => unreachable!(),
    };
    (result, calls)
}

#[tokio::test]
async fn assembles_exact_ranges_including_the_last_byte() {
    let (result, calls) = fetch(1_048_577, |range| match range {
        "bytes=0-524287" => (
            "206 Partial Content\r\nContent-Range: bytes 0-524287/1048577",
            vec![1; 524_288],
        ),
        "bytes=524288-1048575" => (
            "206 Partial Content\r\nContent-Range: bytes 524288-1048575/1048577",
            vec![2; 524_288],
        ),
        "bytes=1048576-1048576" => (
            "206 Partial Content\r\nContent-Range: bytes 1048576-1048576/1048577",
            vec![3],
        ),
        _ => panic!("unexpected range {range}"),
    })
    .await;
    assert!(result.unwrap() == [vec![1; 524_288], vec![2; 524_288], vec![3]].concat());
    assert_eq!(calls, 3);
}

#[tokio::test]
async fn uses_the_first_full_response_without_restarting() {
    let (result, calls) = fetch(524_289, |range| {
        assert_eq!(range, "bytes=0-524287");
        ("200 OK", vec![7; 524_289])
    })
    .await;
    assert!(result.unwrap() == vec![7; 524_289]);
    assert_eq!(calls, 1);
}

#[tokio::test]
async fn rejects_mismatched_ranges_lengths_and_throttling_without_a_fallback() {
    for (headers, bytes, reason) in [
        (
            "206 Partial Content\r\nContent-Range: bytes 1-2/3",
            3,
            "unexpected byte range",
        ),
        (
            "206 Partial Content\r\nContent-Range: bytes 0-2/4",
            3,
            "unexpected byte range",
        ),
        (
            "206 Partial Content\r\nContent-Range: bytes 0-2/3",
            2,
            "response length",
        ),
        (
            "206 Partial Content\r\nContent-Range: bytes 0-2/3",
            4,
            "response length",
        ),
        ("429 Too Many Requests", 0, "429"),
    ] {
        let (result, calls) = fetch(3, |_| (headers, vec![0; bytes])).await;
        let Err(DownloadFailure::Remote(error)) = result else {
            panic!("unexpected result {result:?}");
        };
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains("sig=private"));
        assert_eq!(calls, 1);
    }
}
