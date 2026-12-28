use super::*;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

const BLOCK: usize = 256 * 1024;
const TAG: &str = "ETag: W/\"v1\"\r\n";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    OutOfOrder,
    NoAdvertisement,
    RangeIgnored,
    VersionChanged,
    BadPrimary,
    BadAlternate,
    PrimaryUnavailable,
    Throttled,
    Cancelled,
}

async fn accept(listener: &TcpListener) -> (String, TcpStream) {
    let (mut stream, _) = listener.accept().await.unwrap();
    (request_headers(&mut stream).await, stream)
}

fn partial(start: usize, end: usize, total: usize) -> String {
    format!(
        "HTTP/1.1 206 Partial Content\r\n{TAG}Content-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        end - 1,
        end - start
    )
}

async fn send_range(mut stream: TcpStream, bytes: &[u8], start: usize, end: usize) {
    stream
        .write_all(partial(start, end, bytes.len()).as_bytes())
        .await
        .unwrap();
    stream.write_all(&bytes[start..end]).await.unwrap();
}

async fn serve(
    listener: &TcpListener,
    bytes: &[u8],
    case: Case,
    resumed: &Notify,
    cancel: &crate::InstallCancellation,
) {
    let total = bytes.len();
    let (request, mut first) = accept(listener).await;
    assert!(!request.contains("\r\nrange:"));
    if case == Case::PrimaryUnavailable {
        // A temporary outage must not disable acceleration on the final mirror.
        for source in ["primary", "alternate"] {
            first.write_all(&reply(503, b"busy")).await.unwrap();
            drop(first);
            let (request, stream) = accept(listener).await;
            assert!(request.starts_with(&format!("get /{source} ")));
            first = stream;
        }
    }
    let support = if case == Case::NoAdvertisement {
        ""
    } else {
        "Accept-Ranges: bytes\r\n"
    };
    let full = format!(
        "HTTP/1.1 200 OK\r\n{TAG}{support}Content-Length: {total}\r\nConnection: close\r\n\r\n"
    );
    first.write_all(full.as_bytes()).await.unwrap();
    if case == Case::BadPrimary {
        // Both mirrors announce the same version. The first full body fails
        // its digest, so no part of it may enter the slower mirror's download.
        first.write_all(b"X").await.unwrap();
        first.write_all(&bytes[1..]).await.unwrap();
        drop(first);
        let (request, mut next) = accept(listener).await;
        assert!(request.starts_with("get /alternate "));
        assert!(!request.contains("\r\nrange:"));
        next.write_all(full.as_bytes()).await.unwrap();
        resumed.notified().await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        next.write_all(&bytes[..1]).await.unwrap();
        tokio::select! {
            _ = resumed.notified() => {},
            _ = listener.accept() => panic!("a failed digest must isolate the next mirror"),
        }
        next.write_all(&bytes[1..]).await.unwrap();
        return;
    }
    first.write_all(&bytes[..1]).await.unwrap();
    if case == Case::NoAdvertisement {
        first.write_all(&bytes[1..]).await.unwrap();
        return;
    }

    let prefix = if case == Case::OutOfOrder {
        drop(first);
        let (request, mut next) = accept(listener).await;
        assert!(request.contains("\r\nrange: bytes=1-\r\n"));
        // This 206 deliberately omits Accept-Ranges. Start measuring only
        // after the downloader observes the response headers.
        next.write_all(partial(1, total, total).as_bytes())
            .await
            .unwrap();
        resumed.notified().await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        next.write_all(&bytes[1..2]).await.unwrap();
        2
    } else {
        1
    };

    let mut sockets = std::collections::BTreeMap::new();
    for _ in 0..8 {
        let (headers, stream) = accept(listener).await;
        let range = headers
            .split("\r\nrange: bytes=")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap();
        let (start, end) = range.split_once('-').unwrap();
        let start = start.parse::<usize>().unwrap();
        if case == Case::BadAlternate && start == prefix + BLOCK {
            assert!(headers.starts_with("get /alternate "));
        }
        assert_eq!(end.parse::<usize>().unwrap(), start + BLOCK - 1);
        assert!(headers.contains("\r\naccept-encoding: identity\r\n"));
        assert!(sockets.insert(start, stream).is_none());
    }
    let mut first_block = sockets.remove(&prefix).unwrap();
    match case {
        Case::BadAlternate => {
            // Only the alternate's second block is corrupt. A clean full GET
            // from the primary must succeed without involving the alternate.
            let mut mixed = bytes.to_vec();
            mixed[prefix + BLOCK] ^= 1;
            sockets.insert(prefix, first_block);
            for (start, stream) in sockets {
                send_range(stream, &mixed, start, start + BLOCK).await;
            }
            let tail = prefix + 8 * BLOCK;
            let (request, stream) = accept(listener).await;
            assert!(request.contains(&format!("\r\nrange: bytes={tail}-\r\n")));
            send_range(stream, bytes, tail, total).await;
            let (request, mut clean) = accept(listener).await;
            assert!(request.starts_with("get /primary "));
            assert!(!request.contains("\r\nrange:"));
            clean.write_all(full.as_bytes()).await.unwrap();
            clean.write_all(bytes).await.unwrap();
        }
        Case::OutOfOrder | Case::PrimaryUnavailable => {
            // Complete the eighth block while the first seven are still held.
            // The ninth must start without waiting for the first block.
            let tail = prefix + 8 * BLOCK;
            send_range(
                sockets.remove(&(tail - BLOCK)).unwrap(),
                bytes,
                tail - BLOCK,
                tail,
            )
            .await;
            let (request, stream) = accept(listener).await;
            assert!(request.contains(&format!("\r\nrange: bytes={tail}-\r\n")));
            send_range(stream, bytes, tail, total).await;
            let end = prefix + BLOCK;
            let mut offset = prefix;
            for source in ["alternate", "primary"].into_iter().cycle().take(6) {
                first_block
                    .write_all(partial(offset, end, total).as_bytes())
                    .await
                    .unwrap();
                first_block
                    .write_all(&bytes[offset..offset + 37])
                    .await
                    .unwrap();
                drop(first_block);
                offset += 37;
                let (request, stream) = accept(listener).await;
                assert!(request.starts_with(&format!("get /{source} ")));
                assert!(request.contains(&format!("\r\nrange: bytes={offset}-{}\r\n", end - 1)));
                first_block = stream;
            }
            send_range(first_block, bytes, offset, end).await;
            for (start, stream) in sockets.into_iter().rev() {
                send_range(stream, bytes, start, start + BLOCK).await;
            }
        }
        Case::RangeIgnored | Case::VersionChanged => {
            let response = if case == Case::RangeIgnored {
                full
            } else {
                partial(prefix, prefix + BLOCK, total).replace("v1", "v2")
            };
            first_block.write_all(response.as_bytes()).await.unwrap();
            let (request, stream) = accept(listener).await;
            assert!(request.contains("\r\nrange: bytes=1-\r\n"));
            send_range(stream, bytes, prefix, total).await;
        }
        Case::Throttled => {
            first_block
                .write_all(b"HTTP/1.1 429 Busy\r\nRetry-After: 60\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        }
        Case::Cancelled => cancel.cancel(),
        Case::BadPrimary | Case::NoAdvertisement => unreachable!(),
    }
}

#[tokio::test]
async fn archive_ranges_refill_slots_repair_only_missing_bytes_and_obey_terminal_errors() {
    let mut bytes = b"pr".to_vec();
    for value in b"abcdefgh" {
        bytes.extend(std::iter::repeat_n(*value, BLOCK));
    }
    bytes.extend_from_slice(b"tail");
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    for case in [
        Case::OutOfOrder,
        Case::NoAdvertisement,
        Case::RangeIgnored,
        Case::VersionChanged,
        Case::BadPrimary,
        Case::BadAlternate,
        Case::PrimaryUnavailable,
        Case::Throttled,
        Case::Cancelled,
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let urls = ["primary", "alternate"]
            .map(|path| format!("http://{}/{path}", listener.local_addr().unwrap()));
        let path = destination();
        let client = fixture_client();
        let cancel = crate::InstallCancellation::new();
        let resumed = Notify::new();
        let mut starts = 0;
        let mut progress = |size, _| {
            if size == 0 {
                starts += 1;
            }
            if (case == Case::OutOfOrder && size == 1)
                || (case == Case::BadPrimary && starts == 2 && size <= 1)
            {
                resumed.notify_one();
            }
        };
        let download = download_file_from_candidates_with_request(
            DownloadRequest {
                client: &client,
                header_budget: REQUEST_BUDGET,
                slow_window: if matches!(case, Case::OutOfOrder | Case::BadPrimary) {
                    Duration::from_millis(500)
                } else {
                    Duration::ZERO
                },
            },
            &urls,
            &path,
            DownloadIntegrity {
                sha256: Some(&digest),
                size: Some(bytes.len() as u64),
                resume_across_mirrors: true,
                ..Default::default()
            },
            InstallDeadline::new("archive ranges fixture", Duration::from_secs(12)),
            &mut progress,
        );
        let result = tokio::time::timeout(Duration::from_secs(13), async {
            let (result, ()) = tokio::join!(
                cancel.scope(download),
                serve(&listener, &bytes, case, &resumed, &cancel)
            );
            result.map(|file| std::fs::read(file.path()).unwrap())
        })
        .await;
        std::fs::remove_dir(path.parent().unwrap()).expect("the staging file should be gone");
        let result = result.unwrap_or_else(|_| panic!("range fixture timed out: {case:?}"));
        match case {
            Case::Throttled => assert!(matches!(
                result,
                Err(SteamCmdError::HttpDownload {
                    permits_source_fallback: false,
                    ..
                })
            )),
            Case::Cancelled => assert!(matches!(
                result,
                Err(SteamCmdError::InstallCancelled { .. })
            )),
            _ => assert_eq!(result.unwrap(), bytes, "{case:?}"),
        }
    }
}
