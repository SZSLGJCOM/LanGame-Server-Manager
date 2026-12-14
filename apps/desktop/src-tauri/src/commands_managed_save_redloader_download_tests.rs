use super::*;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

async fn fetch(
    expected: &[u8],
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
    let archive = Archive {
        name: "Unity library",
        size: expected.len(),
    };
    let sha256 = io::digest(expected);
    let result = tokio::select! {
        result = download_archive(&client, url, archive, &sha256, deadline) => result,
        _ = serve => unreachable!(),
    };
    (result, calls)
}

#[tokio::test]
async fn resumes_an_interrupted_worker_without_crossing_the_next_range() {
    let expected = [vec![1; 524_288], vec![2; 4096], vec![3; 520_192], vec![4]].concat();
    let (result, calls) = fetch(&expected, |range| match range {
        "bytes=0-524287" => (
            "206 Partial Content\r\nContent-Range: bytes 0-524287/1048577",
            vec![1; 524_288],
        ),
        "bytes=524288-1048575" => (
            "206 Partial Content\r\nContent-Range: bytes 524288-1048575/1048577\r\nContent-Length: 524288",
            vec![2; 4096],
        ),
        "bytes=528384-1048575" => (
            "206 Partial Content\r\nContent-Range: bytes 528384-1048575/1048577",
            vec![3; 520_192],
        ),
        "bytes=1048576-1048576" => (
            "206 Partial Content\r\nContent-Range: bytes 1048576-1048576/1048577",
            vec![4],
        ),
        _ => panic!("unexpected range {range}"),
    })
    .await;
    assert!(result.unwrap() == expected);
    assert_eq!(calls, 4);
}

#[tokio::test]
async fn interrupted_range_never_appends_a_full_response_or_retries_a_stalled_offset() {
    for (status, body, reason) in [
        ("200 OK", vec![1, 2], "unexpected byte range"),
        (
            "206 Partial Content\r\nContent-Range: bytes 0-1/3",
            vec![1, 2],
            "unexpected byte range",
        ),
        (
            "206 Partial Content\r\nContent-Range: bytes 1-2/3\r\nContent-Length: 2",
            vec![],
            "interrupted",
        ),
        ("429 Too Many Requests", vec![], "429"),
    ] {
        let (result, calls) = fetch(b"abc", |range| match range {
            "bytes=0-2" => (
                "206 Partial Content\r\nContent-Range: bytes 0-2/3\r\nContent-Length: 3",
                vec![0],
            ),
            "bytes=1-2" => (status, body.clone()),
            _ => panic!("unexpected range {range}"),
        })
        .await;
        let Err(DownloadFailure::Remote(error)) = result else {
            panic!("unexpected result {result:?}");
        };
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains("sig=private") && !error.contains("http://"));
        assert_eq!(calls, 2);
    }
}

#[tokio::test]
async fn uses_the_first_full_response_without_restarting() {
    let expected = vec![7; 524_289];
    let (result, calls) = fetch(&expected, |range| {
        assert_eq!(range, "bytes=0-524287");
        ("200 OK", vec![7; 524_289])
    })
    .await;
    assert!(result.unwrap() == expected);
    assert_eq!(calls, 1);
}

#[tokio::test]
async fn rejects_mismatched_ranges_lengths_hashes_and_throttling_without_a_fallback() {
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
        ("200 OK", 3, "does not match the reviewed release"),
        ("429 Too Many Requests", 0, "429"),
    ] {
        let (result, calls) = fetch(b"abc", |_| (headers, vec![0; bytes])).await;
        let Err(DownloadFailure::Remote(error)) = result else {
            panic!("unexpected result {result:?}");
        };
        assert!(error.contains(reason), "{error}");
        assert!(error.contains("Unity library") && !error.contains("RedLoader"));
        assert!(!error.contains("sig=private") && !error.contains("http://"));
        assert_eq!(calls, 1);
    }
}
