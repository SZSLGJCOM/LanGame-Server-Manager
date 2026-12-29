#![cfg(test)]

use super::*;
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Instant;

#[tokio::test]
async fn thunderstore_download_cancellation_settles_active_writer_and_removes_partial_file() {
    // Even a failed assertion must reap this fixture's bounded server thread.
    struct ReapedServer {
        thread: Option<thread::JoinHandle<()>>,
        cancellation: app_steamcmd::InstallCancellation,
    }
    impl Drop for ReapedServer {
        fn drop(&mut self) {
            self.cancellation.cancel();
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    let root = download_test_root("thunderstore-cancel-body");
    let client = download_test_client();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/fixture.zip", listener.local_addr().unwrap());
    let cancellation = app_steamcmd::InstallCancellation::new();
    let worker_cancellation = cancellation.clone();
    let worker_root = root.clone();
    let server = thread::spawn(move || {
        let deadline = Instant::now() + HTTP_TEST_TIMEOUT;
        let mut stream = loop {
            assert!(
                !worker_cancellation.is_cancelled(),
                "download ended before the fixture received its request"
            );
            assert!(
                Instant::now() < deadline,
                "download fixture received no request"
            );
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("download fixture accept failed: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_write_timeout(Some(HTTP_TEST_TIMEOUT)).unwrap();
        stream.set_read_timeout(Some(HTTP_TEST_TIMEOUT)).unwrap();
        read_request_headers(&mut stream);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n")
            .unwrap();
        stream.write_all(&[b'z'; 4096]).unwrap();
        stream.flush().unwrap();
        let deadline = Instant::now() + HTTP_TEST_TIMEOUT;
        // Cancel after the real owned writer has written the first chunk;
        // this proves more than dropping an unstarted request future.
        loop {
            // Windows directory entries can retain length zero while the
            // writer is open. Observe its bytes through a fresh file handle.
            let wrote = fs::read_dir(&worker_root).unwrap().any(|entry| {
                let mut file = fs::File::open(entry.unwrap().path()).unwrap();
                let mut byte = [0u8; 1];
                file.read(&mut byte).unwrap() == 1 && byte[0] == b'z'
            });
            if wrote {
                break;
            }
            assert!(
                !worker_cancellation.is_cancelled(),
                "download ended before its writer consumed the fixture body"
            );
            assert!(
                Instant::now() < deadline,
                "download writer never consumed fixture body"
            );
            thread::sleep(Duration::from_millis(5));
        }
        worker_cancellation.cancel();
        let mut byte = [0u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 0);
    });
    let mut server = ReapedServer {
        thread: Some(server),
        cancellation: cancellation.clone(),
    };
    let result = {
        let download = download_mod_site_file_with_limit_and_cancellation(
            &client,
            ModDownloadRequest {
                download_url: &url,
                package_name: "Author-Plugin",
                version: "1.0.0",
                preferred_filename: None,
                fallback_extension: "zip",
                integrity: None,
                max_bytes: None,
                download_root: &root,
            },
            &cancellation,
        );
        tokio::pin!(download);
        match tokio::time::timeout(HTTP_TEST_TIMEOUT, &mut download).await {
            Ok(result) => Some(result),
            Err(_) => {
                // Drain the cooperative downloader instead of abandoning a
                // future that still owns its file writer.
                cancellation.cancel();
                let _ = download.await;
                None
            }
        }
    };
    cancellation.cancel();
    drop(client);
    // #[tokio::test] runs on one reactor thread by default. A synchronous
    // join here prevents Hyper from driving the cancelled connection's EOF.
    let server_result =
        tokio::task::spawn_blocking(move || server.thread.take().unwrap().join()).await;
    assert!(
        server_result.unwrap().is_ok(),
        "download fixture failed; download result: {result:?}"
    );
    let result = result.expect("download did not settle within its fixture budget");
    assert!(
        matches!(result, Err(ModDownloadFailure::Cancelled)),
        "cancellation must end the active writer without publication: {result:?}"
    );
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        0,
        "cancelled writer retained a partial package"
    );
    fs::remove_dir(root).unwrap();
}

const HTTP_TEST_TIMEOUT: Duration = Duration::from_secs(5);

#[test]
fn mod_download_progress_budget_scales_with_bytes_instead_of_package_size() {
    assert_eq!(
        download_read_budget(Duration::from_secs(60), 0).unwrap(),
        Duration::from_secs(30)
    );
    assert!(download_read_budget(Duration::from_secs(121), 0).is_err());
    assert_eq!(
        download_read_budget(Duration::from_secs(3600), 8 * 1024 * 1024 * 1024).unwrap(),
        Duration::from_secs(30)
    );
    assert!(download_read_budget(Duration::from_secs(140), 64 * 1024).is_err());
}

#[test]
fn slow_download_budget_accepts_steady_nexus_speed_but_still_bounds_idle_time() {
    let started = Instant::now();
    let now = started + Duration::from_secs(500);
    let received = 20 * 1024 * 500;
    let budget = TransferBudget::Slow {
        deadline: started + SLOW_MOD_DOWNLOAD_TOTAL_TIMEOUT,
    };
    assert!(
        TransferBudget::Standard
            .read_budget(now, started, now - Duration::from_secs(1), received)
            .is_err()
    );
    assert_eq!(
        budget
            .read_budget(now, started, now - Duration::from_secs(1), received)
            .unwrap(),
        Duration::from_secs(29)
    );
    assert!(matches!(
        budget.read_budget(now, started, now - Duration::from_secs(30), received),
        Err(ModDownloadFailure::Interrupted(_))
    ));
}

#[test]
fn slow_download_deadline_is_shared_across_source_retries() {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(100);
    let budget = TransferBudget::Slow { deadline };
    let retry_started = started + Duration::from_secs(90);
    let progress = started + Duration::from_secs(98);
    assert_eq!(
        budget
            .read_budget(
                deadline - Duration::from_secs(1),
                retry_started,
                progress,
                1
            )
            .unwrap(),
        Duration::from_secs(1)
    );
    assert!(matches!(
        budget.read_budget(deadline, retry_started, progress, 1),
        Err(ModDownloadFailure::TimeLimit)
    ));
}

#[tokio::test]
async fn expired_slow_download_does_not_retry_or_create_a_partial_file() {
    let root = download_test_root("expired-slow-budget");
    let result = download_mod_site_file_with_limit_inner(
        &download_test_client(),
        ModDownloadRequest {
            download_url: "http://127.0.0.1:9/fixture.zip",
            package_name: "fixture",
            version: "1",
            preferred_filename: None,
            fallback_extension: "zip",
            integrity: None,
            max_bytes: Some(1024),
            download_root: &root,
        },
        None,
        TransferBudget::Slow {
            deadline: Instant::now() - Duration::from_secs(1),
        },
        None,
    )
    .await;
    assert!(matches!(result, Err(ModDownloadFailure::TimeLimit)));
    assert_download_root_empty(&root);
    fs::remove_dir(root).unwrap();
}

#[cfg(windows)]
#[path = "commands_mod_large_archive_tests.rs"]
mod large_archives;

fn download_test_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(HTTP_TEST_TIMEOUT)
        .build()
        .expect("build direct local download test client")
}

fn download_test_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "langame-mod-download-test-{}-{}",
        label,
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&root).unwrap();
    root
}

fn serve_single_response(response_parts: Vec<Vec<u8>>) -> (String, thread::JoinHandle<()>) {
    serve_responses(vec![response_parts])
}

fn serve_repeated_status(
    status: u16,
) -> (
    String,
    std::sync::mpsc::Sender<()>,
    thread::JoinHandle<usize>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/package", listener.local_addr().unwrap());
    let (stop, stopped) = std::sync::mpsc::channel();
    let task = thread::spawn(move || {
        let deadline = Instant::now() + HTTP_TEST_TIMEOUT;
        let mut count = 0;
        while stopped.try_recv().is_err() {
            assert!(Instant::now() < deadline, "status fixture was not stopped");
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_write_timeout(Some(HTTP_TEST_TIMEOUT)).unwrap();
                    read_request_headers(&mut stream);
                    count += 1;
                    write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(error) => panic!("status fixture failed: {error}"),
            }
        }
        count
    });
    (url, stop, task)
}

#[tokio::test]
async fn header_failures_do_not_multiply_the_shared_retry_limit() {
    for (status, expected_requests) in [(204, 1), (404, 1), (429, 1), (503, 2)] {
        let client = download_test_client();
        let root = download_test_root("header-retry-limit");
        let (url, stop, server) = serve_repeated_status(status);
        let result = download_mod_site_file_with_limit(
            &client,
            ModDownloadRequest {
                download_url: &url,
                package_name: "package",
                version: "1.0",
                preferred_filename: None,
                fallback_extension: "zip",
                integrity: None,
                max_bytes: Some(20),
                download_root: &root,
            },
        )
        .await;
        stop.send(()).unwrap();
        assert_eq!(server.join().unwrap(), expected_requests, "HTTP {status}");
        assert!(result.unwrap_err().contains(&status.to_string()));
        assert_download_root_empty(&root);
        fs::remove_dir_all(root).unwrap();
    }
}

fn serve_responses(responses: Vec<Vec<Vec<u8>>>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener
        .set_nonblocking(true)
        .expect("make download test listener nonblocking");
    let handle = thread::spawn(move || {
        for response_parts in responses {
            let deadline = Instant::now() + HTTP_TEST_TIMEOUT;
            let mut stream = loop {
                assert!(
                    Instant::now() < deadline,
                    "download test server at {address} received no connection within {HTTP_TEST_TIMEOUT:?}"
                );
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => {
                        panic!("download test server at {address} failed to accept: {error}")
                    }
                }
            };
            stream
                .set_nonblocking(false)
                .expect("make download test connection blocking");
            stream
                .set_write_timeout(Some(HTTP_TEST_TIMEOUT))
                .expect("bound download test response writes");
            read_request_headers(&mut stream);
            for part in response_parts {
                if stream.write_all(&part).is_err() || stream.flush().is_err() {
                    break;
                }
            }
        }
    });
    (format!("http://{address}/package"), handle)
}

#[tokio::test]
async fn interrupted_download_restarts_with_a_clean_file() {
    let client = download_test_client();
    let root = download_test_root("restart-stream");
    let (url, server) = serve_responses(vec![
        vec![b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nab".to_vec()],
        vec![b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngood".to_vec()],
    ]);
    let path = download_mod_site_file_with_limit(
        &client,
        ModDownloadRequest {
            download_url: &url,
            package_name: "package",
            version: "1.0",
            preferred_filename: None,
            fallback_extension: "zip",
            integrity: None,
            max_bytes: Some(20),
            download_root: &root,
        },
    )
    .await
    .unwrap();
    server.join().unwrap();
    assert_eq!(fs::read(path).unwrap(), b"good");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn nexus_download_progress_reports_real_bytes_with_or_without_content_length() {
    for (response, total_bytes) in [
        (b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngood".to_vec(), Some(4)),
        (b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\ngood\r\n0\r\n\r\n".to_vec(), None),
    ] {
        let root = download_test_root("observed-bytes");
        let (url, server) = serve_single_response(vec![response]);
        let updates = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = updates.clone();
        let (disconnected, receiver) = std::sync::mpsc::channel();
        drop(receiver);
        let failed_observations = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let failures = failed_observations.clone();
        let observer: ModDownloadObserver = Arc::new(move |progress| {
            observed.lock().unwrap().push(progress);
            if disconnected.send(progress).is_err() {
                failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        });
        let path = download_mod_site_file_with_slow_transfer_budget(
            &download_test_client(),
            ModDownloadRequest { download_url: &url, package_name: "fixture", version: "1",
                preferred_filename: None, fallback_extension: "zip", integrity: None,
                max_bytes: Some(20), download_root: &root },
            &app_steamcmd::InstallCancellation::new(), Some(observer),
        ).await.unwrap();
        server.join().unwrap();
        assert_eq!(fs::read(path).unwrap(), b"good");
        let updates = updates.lock().unwrap();
        assert_eq!(updates.first().unwrap(), &ModDownloadProgress { attempt: 1, received_bytes: 0, total_bytes: None });
        assert_eq!(updates.last().unwrap(), &ModDownloadProgress { attempt: 1, received_bytes: 4, total_bytes });
        assert!(updates.iter().all(|update| update.attempt == 1 && update.received_bytes <= 4));
        assert_eq!(failed_observations.load(std::sync::atomic::Ordering::Relaxed), updates.len());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}

#[tokio::test]
async fn nexus_download_progress_restarts_attempt_and_byte_counters_after_interruption() {
    let root = download_test_root("observed-retry");
    let (url, server) = serve_responses(vec![
        vec![b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nab".to_vec()],
        vec![b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngood".to_vec()],
    ]);
    let updates = Arc::new(std::sync::Mutex::new(Vec::new()));
    let observed = updates.clone();
    let path = download_mod_site_file_with_slow_transfer_budget(
        &download_test_client(),
        ModDownloadRequest {
            download_url: &url,
            package_name: "fixture",
            version: "1",
            preferred_filename: None,
            fallback_extension: "zip",
            integrity: None,
            max_bytes: Some(20),
            download_root: &root,
        },
        &app_steamcmd::InstallCancellation::new(),
        Some(Arc::new(move |progress| {
            observed.lock().unwrap().push(progress)
        })),
    )
    .await
    .unwrap();
    server.join().unwrap();
    assert_eq!(fs::read(path).unwrap(), b"good");
    let updates = updates.lock().unwrap();
    assert!(
        updates
            .iter()
            .any(|update| update.attempt == 1 && update.total_bytes == Some(10))
    );
    assert_eq!(
        updates.iter().find(|update| update.attempt == 2).unwrap(),
        &ModDownloadProgress {
            attempt: 2,
            received_bytes: 0,
            total_bytes: None
        }
    );
    assert_eq!(
        updates.last().unwrap(),
        &ModDownloadProgress {
            attempt: 2,
            received_bytes: 4,
            total_bytes: Some(4)
        }
    );
    assert!(
        updates
            .windows(2)
            .all(|pair| pair[0].attempt <= pair[1].attempt)
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn whole_package_download_rejects_partial_and_empty_success_responses() {
    let client = download_test_client();
    let root = download_test_root("incomplete-package");
    for (response, reason) in [
        (
            "206 Partial Content\r\nContent-Length: 2\r\nContent-Range: bytes 0-1/4\r\n\r\nab",
            "206",
        ),
        (
            "200 OK\r\nContent-Length: 2\r\nContent-Range: bytes 0-1/4\r\n\r\nab",
            "complete",
        ),
        (
            "200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "empty",
        ),
    ] {
        let (url, server) =
            serve_single_response(vec![format!("HTTP/1.1 {response}").into_bytes()]);
        let error = download_mod_site_file_with_limit_and_cancellation(
            &client,
            ModDownloadRequest {
                download_url: &url,
                package_name: "package",
                version: "1.0",
                preferred_filename: None,
                fallback_extension: "zip",
                integrity: None,
                max_bytes: None,
                download_root: &root,
            },
            &app_steamcmd::InstallCancellation::new(),
        )
        .await
        .unwrap_err();
        server.join().unwrap();
        assert!(
            matches!(error, ModDownloadFailure::Http(ref message) if message.contains(reason)),
            "{error:?}"
        );
        assert_download_root_empty(&root);
    }
    fs::remove_dir(root).unwrap();
}

fn read_request_headers(stream: &mut TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let count = stream.read(&mut buffer).unwrap();
        if count == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..count]);
    }
}

fn assert_download_root_empty(root: &Path) {
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[tokio::test]
async fn chunked_download_is_stopped_at_the_streaming_limit() {
    let client = download_test_client();
    let root = download_test_root("chunk-limit");
    let (url, server) = serve_single_response(vec![
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec(),
        b"4\r\nABCD\r\n".to_vec(),
        b"5\r\nEFGHI\r\n0\r\n\r\n".to_vec(),
    ]);
    let result = download_mod_site_file_with_limit(
        &client,
        ModDownloadRequest {
            download_url: &url,
            package_name: "package",
            version: "1.0",
            preferred_filename: None,
            fallback_extension: "zip",
            integrity: None,
            max_bytes: Some(8),
            download_root: &root,
        },
    )
    .await;

    server.join().expect("local download test server failed");
    let error = result.expect_err("chunked body must be bounded while it is read");
    assert!(error.contains("too large"), "{error}");
    assert_download_root_empty(&root);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn false_oversize_content_length_is_rejected_without_a_partial_file() {
    let client = download_test_client();
    let root = download_test_root("content-length-limit");
    let (url, server) = serve_single_response(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nx".to_vec(),
    ]);
    let result = download_mod_site_file_with_limit(
        &client,
        ModDownloadRequest {
            download_url: &url,
            package_name: "package",
            version: "1.0",
            preferred_filename: None,
            fallback_extension: "zip",
            integrity: None,
            max_bytes: Some(8),
            download_root: &root,
        },
    )
    .await;

    server.join().expect("local download test server failed");
    let error = result.expect_err("declared length must be rejected before creating a file");
    assert!(error.contains("too large"), "{error}");
    assert_download_root_empty(&root);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn cancelled_download_writer_removes_its_unique_file() {
    let root = download_test_root("writer-cancel");
    let path = root.join("package.zip");
    let (messages, receiver) = tokio::sync::mpsc::channel(1);
    let (ready_sender, ready_receiver) = tokio::sync::oneshot::channel();
    let writer_path = path.clone();
    let writer = tokio::task::spawn_blocking(move || {
        write_downloaded_mod_file(writer_path, receiver, ready_sender, None, None)
    });
    ready_receiver.await.unwrap();
    messages
        .send(ModDownloadWriteMessage::Chunk(b"partial".to_vec()))
        .await
        .unwrap();

    drop(messages);
    assert_eq!(
        wait_for_mod_download_writer(writer).await.unwrap(),
        DownloadWriteCompletion::Cancelled
    );
    assert!(!path.exists());
    assert_download_root_empty(&root);
    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[tokio::test]
async fn interrupted_download_preserves_a_real_writer_cleanup_failure() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = download_test_root("writer-cleanup-denied");
    let path = root.join("partial.zip");
    let (messages, receiver) = tokio::sync::mpsc::channel(1);
    let (ready_sender, ready_receiver) = tokio::sync::oneshot::channel();
    let writer_path = path.clone();
    let writer = tokio::task::spawn_blocking(move || {
        write_downloaded_mod_file(writer_path, receiver, ready_sender, None, None)
    });
    ready_receiver.await.unwrap();
    // A real Windows reader allows writes but denies deletion. A network
    // interruption must not hide the writer's inability to remove this file.
    let held = OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(&path)
        .unwrap();
    messages
        .send(ModDownloadWriteMessage::Chunk(b"partial".to_vec()))
        .await
        .unwrap();
    drop(messages);
    let failure = settle_aborted_mod_download(
        writer,
        ModDownloadFailure::Interrupted("fixture transfer interrupted".into()),
    )
    .await;
    let ModDownloadFailure::Terminal(message) = failure else {
        panic!("cleanup failure must prevent optional fallback: {failure:?}");
    };
    assert!(
        message.contains("fixture transfer interrupted"),
        "{message}"
    );
    assert!(
        message.contains("failed to remove cancelled mod package"),
        "{message}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"partial");
    drop(held);
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
}

#[path = "commands_mod_integrity_tests.rs"]
mod integrity;
