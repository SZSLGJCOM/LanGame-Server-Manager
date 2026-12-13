use super::*;
use crate::startup_sessions::{self, NativeStartupSource};
use std::io::Write;
use std::net::Ipv4Addr;
use tokio::net::UdpSocket;

struct Fixture {
    root: PathBuf,
    paths: StoragePaths,
}

impl Fixture {
    async fn new() -> Self {
        let root = std::env::temp_dir().join(format!("lg-native-health-{}", uuid::Uuid::new_v4()));
        // Exercise an alias even on volumes with Windows short names disabled.
        let mut paths = StoragePaths::from_data_roots(root.join("app"), root.join("./runtime"));
        paths.modules_root =
            fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules")).unwrap();
        fs::create_dir_all(paths.database_path.parent().unwrap()).unwrap();
        crate::initialize_database(&paths).await.unwrap();
        Self { root, paths }
    }

    async fn create(&self, module: &str) -> InstanceDetails {
        let descriptor = load_module_descriptor(&self.paths, module)
            .unwrap()
            .unwrap();
        crate::sync_modules(&self.paths, std::slice::from_ref(&descriptor))
            .await
            .unwrap();
        let install = self
            .paths
            .games_root
            .join(&descriptor.install.as_ref().unwrap().shared_game_dir);
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("fixture"), "package").unwrap();
        crate::sync_game_installs(
            &self.paths,
            &[crate::GameInstallSyncRecord {
                module_id: module.into(),
                install_root: install.to_string_lossy().into_owned(),
                install_state: app_core::InstallState::Installed,
                current_version: Some("fixture".into()),
                mark_verified: true,
            }],
        )
        .await
        .unwrap();
        let created = crate::create_instance(
            &self.paths,
            &descriptor,
            app_core::CreateInstanceInput {
                name: module.into(),
                module_id: module.into(),
            },
        )
        .await
        .unwrap();
        crate::read_instance_details(&self.paths, &created.summary.id)
            .await
            .unwrap()
    }

    async fn health(&self, id: &str) -> RuntimeHealth {
        read_instance_details_and_runtime_health(&self.paths, id)
            .await
            .unwrap()
            .1
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

// The real query runs on the blocking pool after database and log reads.
// Fail if health returns without probing, regardless of how long those reads take.
async fn health_with_reply(
    fixture: &Fixture,
    id: &str,
    socket: &UdpSocket,
    complete: bool,
) -> RuntimeHealth {
    let health = fixture.health(id);
    tokio::pin!(health);
    let mut request = [0; 128];
    let (count, addr) = tokio::select! {
        result = &mut health => panic!("No A2S query for {id}: {}", result.summary),
        received = socket.recv_from(&mut request) => received.unwrap(),
    };
    assert_eq!(&request[..count], b"\xff\xff\xff\xffTSource Engine Query\0");
    let reply =
        b"\xff\xff\xff\xffI\x11Fixture\0Map\0Folder\0Game\0\x01\x02\x00\x08\x00dw\x00\x011.0.0\0";
    let length = reply.len() - usize::from(!complete);
    assert_eq!(
        socket.send_to(&reply[..length], addr).await.unwrap(),
        length
    );
    health.await
}

async fn check_run_ownership(fixture: &Fixture, id: &str) {
    let data = read_instance_runtime_data(&fixture.paths, id)
        .await
        .unwrap();
    let observer = NativeRun::for_instance(&fixture.paths, &data.record)
        .unwrap()
        .unwrap();
    let module = &data.record.summary.module_id;
    let descriptor = load_module_descriptor(&fixture.paths, module)
        .unwrap()
        .unwrap();
    let spec = descriptor.runtime.startup_readiness.as_ref();
    let mut run = data.active_run.unwrap();
    let console = read_log_snapshot(run.log_path.clone(), 32);

    // PID reuse while reading the native file invalidates even a correct
    // receipt. It must also be impossible to use this receipt for a restart.
    let mut alive = true;
    let result = observer
        .observe(module, spec, Some(&run), &console, |_, _| {
            Ok(std::mem::replace(&mut alive, false))
        })
        .unwrap();
    assert!(result.is_none());
    run.run_id += 1;
    run.processes[0].run_id = run.run_id;
    let stale = observer
        .observe(module, spec, Some(&run), &console, |_, _| {
            panic!("the previous run's receipt must be rejected before observation")
        })
        .unwrap();
    assert!(stale.is_none());
}

#[tokio::test]
async fn native_run_health_requires_this_launch_and_live_protocol_after_registration() {
    for (module, relative, signal) in [
        (
            "armareforger",
            "data/native-logs/console.log",
            "16:56:55.873 DEFAULT      : Entered online game state.",
        ),
        (
            "icarus",
            "data/Saved/Logs/Icarus.log",
            "[2026.12.13-08.49.10:161][  0]LogIcarusGameInstance: HandlePostLoadMap - WorldMapName: DedicatedServerEntry",
        ),
        (
            "bellwright",
            "data/Saved/Logs/Bellwright.log",
            "[2026.12.13-09.05.58:839][  1]LogGameState: Match State Changed from WaitingToStart to InProgress",
        ),
        (
            "starrupture",
            "StarRupture/Saved/Logs/StarRupture.log",
            "[2026.12.13-08.57.53:618][264]LogCrOnlineSessionSubsystem: Display: UCrSessionSubsystem::OnUpdateSessionComplete GameSession bWasSuccessful: 1",
        ),
    ] {
        let fixture = Fixture::new().await;
        let details = fixture.create(module).await;
        let id = &details.summary.id;
        let root = Path::new(&details.config_file_path)
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let path = if module == "starrupture" {
            crate::resolve_instance_runtime_root(root)
                .unwrap()
                .join(relative)
        } else {
            root.join(relative)
        };
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{signal}\n")).unwrap();
        let mut ready = StartupLogReadiness::new(module).unwrap();
        ready.observe(signal);
        assert!(ready.is_ready(), "{module}");

        let query = if matches!(module, "armareforger" | "icarus") {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let pool = connect_pool(&fixture.paths).await.unwrap();
            sqlx::query(
                "UPDATE instance_ports SET port = ?1 WHERE instance_id = ?2 AND name = 'query'",
            )
            .bind(i64::from(socket.local_addr().unwrap().port()))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
            pool.close().await;
            Some(socket)
        } else {
            None
        };
        let pid = std::process::id();
        let identity = app_runtime::inspect_process_identity(pid).unwrap().unwrap();
        let (receipt, _writer) = startup_sessions::begin(root, id, "attempt", 111).unwrap();
        let mut native = fs::File::open(&path).unwrap();
        // A limited preview can bind the file at offset zero.
        let boundary = if module == "starrupture" {
            0
        } else {
            native.metadata().unwrap().len()
        };
        let source = NativeStartupSource::capture(
            "main".into(),
            &path,
            identity.creation_time,
            &mut native,
            boundary,
        )
        .unwrap();
        startup_sessions::record_native_source(Path::new(&receipt.source_path), &source).unwrap();
        drop(native);
        let console = root.join("logs/managed-console/run-111-main.log");
        let output = if module == "bellwright" {
            "LogGameMode: Display: Match State Changed from WaitingToStart to InProgress"
        } else {
            signal
        };
        let mut writer = crate::managed_console_log::ManagedConsoleLog::open(&console).unwrap();
        writeln!(writer, "{output}").unwrap();
        let run = mark_instance_process_started_with_identity(
            &fixture.paths,
            &StartedInstanceProcess {
                instance_id: id,
                session_id: Some("current"),
                process_key: "main",
                display_name: "Server",
                pid,
                log_path: &console.to_string_lossy(),
                is_primary: true,
            },
            Some(&identity),
        )
        .await
        .unwrap();
        assert_eq!(
            fixture.health(id).await.status,
            "starting",
            "{module} still registering"
        );
        startup_sessions::finish(
            root,
            "attempt",
            StartupSessionStatus::Succeeded,
            vec![run.run_id],
            vec![],
            None,
        )
        .unwrap();
        // The native marker can be outside every health/log tail and absent
        // from stdout. An incomplete INFO reply must still revoke readiness.
        let mut log = fs::OpenOptions::new().append(true).open(&path).unwrap();
        log.write_all("ordinary server tick\n".repeat(55_000).as_bytes())
            .unwrap();
        let health = if let Some(socket) = query.as_ref() {
            let incomplete = health_with_reply(&fixture, id, socket, false).await;
            assert_eq!(incomplete.status, "starting", "{module} missing A2S phase");
            health_with_reply(&fixture, id, socket, true).await
        } else {
            fixture.health(id).await
        };
        assert_eq!(health.status, "ready", "{module}: {}", health.summary);
        check_run_ownership(&fixture, id).await;
        if module == "bellwright" {
            writeln!(log, "Fatal error: world failed").unwrap();
            assert_eq!(fixture.health(id).await.status, "error");
        }
        drop(log);
        fs::rename(&path, path.with_extension("previous")).unwrap();
        fs::write(&path, format!("{signal}\n")).unwrap();
        assert_eq!(
            fixture.health(id).await.status,
            "starting",
            "{module} replaced file"
        );
        writeln!(writer, "Fatal error: process failed").unwrap();
        assert_eq!(
            fixture.health(id).await.status,
            "error",
            "{module} console fault"
        );
    }
}
