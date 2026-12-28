#![cfg(test)]

use super::*;

async fn partial_body(
    prefix: &'static [u8],
    finish: Option<(tokio::time::Instant, &'static [u8])>,
) -> Fixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/artifact", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicU64::new(0));
    let observed = requests.clone();
    let task = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        observed.fetch_add(1, Ordering::Relaxed);
        let mut request = [0; 4096];
        let _ = stream.read(&mut request).await.unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\n\r\n")
            .await
            .unwrap();
        stream.write_all(prefix).await.unwrap();
        if let Some((release, suffix)) = finish {
            tokio::time::sleep_until(release).await;
            stream.write_all(suffix).await.unwrap();
        } else {
            // The body stays open, so only the caller's own budget can advance it.
            std::future::pending::<()>().await;
        }
    });
    Fixture {
        url,
        task,
        requests,
    }
}

async fn stalled_body() -> Fixture {
    partial_body(b"x", None).await
}

#[tokio::test]
async fn verified_download_past_half_can_finish_before_switching_sources() {
    let path = destination();
    let checksum = sha1(b"verified archive");
    let alternate = fixture(vec![reply(200, b"verified archive")]).await;
    let client = fixture_client();
    let owner = deadline();
    // Two sources share five seconds. Finish between the equal share (2.5s)
    // and the extended limit (3.75s), even if the first request takes time.
    let release = owner.expires_at() - Duration::from_secs(2);
    let primary = partial_body(b"verified ", Some((release, b"archive"))).await;
    let result = download_file_from_candidates(
        &client,
        &[primary.url.clone(), alternate.url.clone()],
        &path,
        DownloadIntegrity {
            sha1: Some(&checksum),
            size: Some(16),
            ..Default::default()
        },
        owner,
    )
    .await;
    let source = result.as_ref().ok().map(|file| file.source.clone());
    drop(result);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    assert_eq!(source.as_deref(), Some(primary.url.as_str()));
    assert_eq!(alternate.requests.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn stalled_metadata_leaves_time_for_the_alternate() {
    let primary = stalled_body().await;
    let alternate = fixture(vec![reply(200, b"version=42")]).await;
    let result = fetch_text_from_candidates(
        &fixture_client(),
        &[primary.url.clone(), alternate.url.clone()],
        deadline(),
        1024,
        |text| {
            text.strip_prefix("version=")
                .ok_or_else(|| "invalid manifest".to_owned())
                .and_then(|value| value.parse::<u32>().map_err(|error| error.to_string()))
        },
    )
    .await;
    assert_eq!(
        result.expect("a stalled primary must leave time for an alternate"),
        ("version=42".into(), 42)
    );
    assert_eq!(primary.requests.load(Ordering::Relaxed), 1);
    assert_eq!(alternate.requests.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn stalled_download_leaves_time_for_verified_alternate_without_mixing_bytes() {
    let primary = stalled_body().await;
    let alternate = fixture(vec![reply(200, b"verified archive")]).await;
    let path = destination();
    std::fs::write(&path, b"retained installation").unwrap();
    let checksum = sha1(b"verified archive");
    let result = download_file_from_candidates(
        &fixture_client(),
        &[primary.url.clone(), alternate.url.clone()],
        &path,
        DownloadIntegrity {
            sha1: Some(&checksum),
            size: Some(16),
            ..Default::default()
        },
        deadline(),
    )
    .await;
    // Keep the disposable fixture clean even when demonstrating the regression.
    let actual = result
        .as_ref()
        .ok()
        .map(|file| std::fs::read(file.path()).unwrap());
    let source = result.as_ref().ok().map(|file| file.source.clone());
    let retained = std::fs::read(&path).unwrap();
    drop(result);
    let entries = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    assert_eq!(actual.as_deref(), Some(b"verified archive".as_slice()));
    assert_eq!(source.as_deref(), Some(alternate.url.as_str()));
    assert_eq!(retained, b"retained installation");
    assert_eq!(
        entries, 1,
        "only the retained installation survives dropping the download"
    );
    assert_eq!(alternate.requests.load(Ordering::Relaxed), 1);
}

async fn mirrored_archive(
    primary: &Fixture,
    alternate: &Fixture,
    integrity: DownloadIntegrity<'_>,
) -> Result<Vec<u8>, SteamCmdError> {
    let path = destination();
    std::fs::write(&path, b"retained").unwrap();
    let result = download_file_from_candidates(
        &fixture_client(),
        &[primary.url.clone(), alternate.url.clone()],
        &path,
        DownloadIntegrity {
            resume_across_mirrors: true,
            ..integrity
        },
        deadline(),
    )
    .await;
    let actual = result.map(|file| std::fs::read(file.path()).unwrap());
    let retained = std::fs::read(&path).unwrap();
    let entries = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    assert_eq!(retained, b"retained");
    assert_eq!(entries, 1);
    actual
}

#[tokio::test]
async fn pinned_archive_keeps_committed_bytes_when_the_primary_budget_expires() {
    let primary = partial_body(b"verified", None).await;
    let (alternate, mut requests) =
        fixture_with_requests(vec![archive_reply(Some("bytes 8-15/16"), 8, " archive")]).await;
    let actual = mirrored_archive(
        &primary,
        &alternate,
        DownloadIntegrity {
            sha256: Some("040a1170825ade3ff37b189dd280153ecfafb99ee929d1cbebb40fe135afdf26"),
            size: Some(16),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(actual.unwrap(), b"verified archive");
    assert!(
        requests
            .try_recv()
            .unwrap()
            .contains("\r\nrange: bytes=8-\r\n")
    );
    assert_eq!(alternate.requests.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn pinned_archive_can_outlast_sixteen_disconnects_while_making_progress() {
    let chunk = "x".repeat(16 * 1024);
    let total = 18 * chunk.len();
    let responses = (0..total)
        .step_by(chunk.len())
        .map(|start| {
            let range = format!("bytes {start}-{}/{total}", total - 1);
            archive_reply((start > 0).then_some(range.as_str()), total - start, &chunk)
        })
        .collect();
    let primary = fixture(responses).await;
    let alternate = fixture(vec![reply(403, b"unused")]).await;
    let actual = mirrored_archive(
        &primary,
        &alternate,
        DownloadIntegrity {
            sha256: Some("970337b9f80439ddc2a1582205867c5c05593aa2c43bbff8be91fc5415187ad0"),
            size: Some(total as u64),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(actual.unwrap(), chunk.repeat(18).as_bytes());
    assert_eq!(primary.requests.load(Ordering::Relaxed), 18);
    assert_eq!(alternate.requests.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn a_bad_prefix_or_changed_validator_gives_the_mirror_one_clean_attempt() {
    for (prefix, range, replacement) in [
        ("bad", "bytes 3-6/7", "payload"),
        ("pay", "bytes 3-6/7\r\nETag: \"changed\"", "payload"),
        ("bad", "bytes 3-6/7", "corrupt"),
    ] {
        let primary = fixture(vec![
            archive_reply(None, 7, prefix),
            archive_reply(Some("bytes 3-6/7"), 4, ""),
        ])
        .await;
        let (alternate, mut requests) = fixture_with_requests(vec![
            archive_reply(Some(range), 4, "load"),
            reply(200, replacement.as_bytes()),
        ])
        .await;
        let actual = mirrored_archive(&primary, &alternate, pinned_payload()).await;
        if replacement == "payload" {
            assert_eq!(actual.unwrap(), b"payload");
        } else {
            assert!(matches!(
                actual,
                Err(SteamCmdError::HttpDownload {
                    source_unavailable: false,
                    ..
                })
            ));
        }
        assert!(
            requests
                .try_recv()
                .unwrap()
                .contains("\r\nrange: bytes=3-\r\n")
        );
        assert!(!requests.try_recv().unwrap().contains("\r\nrange:"));
        assert_eq!(alternate.requests.load(Ordering::Relaxed), 2);
    }
}

#[tokio::test]
async fn unlisted_release_redirects_can_deliver_a_full_archive_but_cannot_share_a_prefix() {
    for complete in [true, false] {
        let cdn = fixture(vec![archive_reply(
            None,
            7,
            if complete { "payload" } else { "pay" },
        )])
        .await;
        let redirect = format!(
            "HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            cdn.url
        );
        let primary = fixture(vec![redirect.into_bytes()]).await;
        let (alternate, mut requests) = fixture_with_requests(vec![reply(200, b"payload")]).await;
        let actual = mirrored_archive(&primary, &alternate, pinned_payload()).await;
        assert_eq!(actual.unwrap(), b"payload");
        assert_eq!(cdn.requests.load(Ordering::Relaxed), 1);
        if complete {
            assert_eq!(alternate.requests.load(Ordering::Relaxed), 0);
        } else {
            assert!(!requests.try_recv().unwrap().contains("\r\nrange:"));
        }
    }
}
