use super::super::*;
use crate::commands::commands_program_extensions::ManagedExtensionSync;
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a marked external copy of an older official Steam package, a real test world and isolated SteamCMD"]
async fn stopped_program_update_preserves_world_and_synchronizes_extensions()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = command_smoke_lock().lock().await;
    let module = std::env::var("LANGAME_NATIVE_MODULE_ID")?;
    let expected_build = std::env::var("LANGAME_NATIVE_EXPECTED_STEAM_BUILD")?;
    let (world, mods, plugin, expected) = match module.as_str() {
        "enshrouded" => (
            "world0.ksd",
            "mods",
            "dbghelp.dll",
            ManagedExtensionSync::Unavailable,
        ),
        "barotrauma" => (
            "maintenance.save",
            "LocalMods",
            ".langame-world-save/LanGame.Barotrauma.Save.dll",
            ManagedExtensionSync::Prepared,
        ),
        _ => return Err("supply an Enshrouded or Barotrauma native maintenance fixture".into()),
    };
    let root = PathBuf::from(
        std::env::var_os("LANGAME_NATIVE_STOPPED_UPDATE_ROOT").ok_or("missing marked fixture")?,
    );
    let source = workspace_root().canonicalize()?;
    let canonical = root.canonicalize()?;
    if !root.is_absolute() || canonical.starts_with(&source) || source.starts_with(&canonical) {
        return Err("the stopped-update fixture must be outside the repository".into());
    }
    let checked = |path: &Path, directory| seed_probe::checked_path(&root, path, directory);
    checked(&root, true)?;
    let marker = checked(&root.join(".lgsm-stopped-program-update-fixture"), false)?;
    assert_eq!(fs::read_to_string(marker)?.trim(), module);
    let staged = root.join("games").join(&module);
    checked(&staged, true)?;
    checked(&root.join("steamcmd/steamcmd.exe"), false)?;
    let original = fs::read(checked(&root.join("origin-world").join(world), false)?)?;
    assert!(
        original.len() > 4096,
        "supply the native world from a previous server run"
    );
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(".lgsm-stopped-program-update-started"))?;
    let _environment = environment::NativeEnvironment::set(&root)?;
    let (storage, desktop) = storage_fixture::prepare(AppSettings {
        archives_root: root.join("archives").to_string_lossy().into_owned(),
        servers_root: root.join("instances").to_string_lossy().into_owned(),
        games_root: root.join("games").to_string_lossy().into_owned(),
        modules_root: source.join("modules").to_string_lossy().into_owned(),
        steamcmd_root: root.join("steamcmd").to_string_lossy().into_owned(),
    })?;
    initialize_database(&storage.paths).await?;
    checked(&storage.paths.database_path, false)?;
    let tool =
        app_steamcmd::ensure_steamcmd_installed(&desktop.install_locks, &storage.settings).await?;
    assert!(tool.ready && tool.executable_exists);
    let descriptors = discover_modules(&storage.paths.modules_root)?;
    sync_modules(&storage.paths, &descriptors).await?;
    let descriptor = find_descriptor(&descriptors, &module)?;
    let probe = |path: &Path| {
        build_game_install_sync_record(&storage.settings, descriptor, true, path.to_str())
    };
    let initial = probe(&staged);
    assert_eq!(initial.install_state, InstallState::Installed);
    let old_build = initial
        .current_version
        .clone()
        .ok_or("old build missing from Steam manifest")?;
    assert_ne!(
        old_build, expected_build,
        "stage the genuine previous Steam build"
    );
    app_storage::record_library_program_baseline(&staged, descriptor, true, None)?;
    app_storage::sync_game_installs(&storage.paths, &[initial]).await?;
    let created = app_storage::create_instance_with_options(
        &storage.paths,
        descriptor,
        CreateInstanceInput {
            name: format!("maintenance-{module}"),
            module_id: module.clone(),
        },
        app_storage::InstanceCreationOptions {
            program_mode: Some(app_core::InstanceProgramMode::Independent),
            program_install_root: Some(staged),
            require_clean_program: true,
            ..Default::default()
        },
    )
    .await?;
    let id = &created.provisioning.summary.id;
    let details = read_instance_details(&storage.paths, id).await?;
    let runtime = checked(&creation::program_root(&details)?, true)?;
    let before = app_storage::read_instance_program_install(&storage.paths, id)
        .await?
        .ok_or("missing program ownership")?;
    assert_eq!(before.runtime_mode, "independent");
    assert_eq!(
        before.install.owner_instance_id.as_deref(),
        Some(id.as_str())
    );
    assert_eq!(
        before.install.scope,
        app_storage::ProgramInstallScope::Instance
    );
    assert_eq!(probe(&runtime).current_version.as_ref(), Some(&old_build));
    assert!(matches!(
        details.summary.status,
        app_core::InstanceStatus::Stopped
    ));
    assert!(
        app_storage::read_active_instance_run(&storage.paths, id)
            .await?
            .is_none()
    );
    let config = checked(Path::new(&details.config_file_path), false)?;
    let config_before = fs::read(&config)?;
    let saves = Path::new(&details.saves_path);
    fs::create_dir_all(saves)?;
    let save = checked(saves, true)?.join(world);
    assert!(!save.try_exists()?);
    fs::write(&save, &original)?;
    let mod_dir = runtime.join(mods);
    fs::create_dir_all(&mod_dir)?;
    let third_party = checked(&mod_dir, true)?.join("maintenance-operator-file.txt");
    assert!(!third_party.try_exists()?);
    fs::write(&third_party, b"unchanged operator-owned test file")?;
    assert!(!runtime.join(plugin).try_exists()?);
    let app = tauri::test::mock_builder()
        .manage(desktop)
        .build(tauri::test::mock_context(tauri::test::noop_assets()))?;
    let updated = update_instance_program(app.handle().clone(), id.clone(), false).await?;
    let after = app_storage::read_instance_program_install(&storage.paths, id)
        .await?
        .ok_or("update lost program ownership")?;
    assert_eq!(before.install.id, after.install.id);
    assert_eq!(before.install.scope, after.install.scope);
    assert_eq!(
        before.install.owner_instance_id,
        after.install.owner_instance_id
    );
    assert_eq!(after.install.install_root.canonicalize()?, runtime);
    assert_eq!(after.install.install_state, InstallState::Installed);
    assert_eq!(
        after.install.current_version.as_ref(),
        Some(&expected_build)
    );
    assert_eq!(
        after.install.current_version,
        probe(&runtime).current_version
    );
    assert_eq!(updated.program.operation, "update");
    assert!(updated.program.executable_exists);
    assert_eq!(
        updated.program.current_version,
        after.install.current_version
    );
    assert_eq!(updated.managed_extensions, Some(expected));
    assert!(matches!(
        read_instance_details(&storage.paths, id)
            .await?
            .summary
            .status,
        app_core::InstanceStatus::Stopped
    ));
    assert!(
        app_storage::read_active_instance_run(&storage.paths, id)
            .await?
            .is_none()
    );
    assert_eq!(fs::read(config)?, config_before);
    assert_eq!(fs::read(save)?, original);
    assert_eq!(
        fs::read(third_party)?,
        b"unchanged operator-owned test file"
    );
    let plugin_sha = if expected == ManagedExtensionSync::Prepared {
        let plugin_bytes = fs::read(checked(&runtime.join(plugin), false)?)?;
        assert!(plugin_bytes.starts_with(b"MZ") && plugin_bytes.len() > 4096);
        let hash = sha256_hex(&plugin_bytes);
        let owner: serde_json::Value =
            serde_json::from_slice(&fs::read(runtime.join(".langame-world-save.json"))?)?;
        assert_eq!(owner["module_id"].as_str(), Some(module.as_str()));
        assert_eq!(owner["files"][plugin].as_str(), Some(hash.as_str()));
        Some(hash)
    } else {
        assert!(!runtime.join(plugin).try_exists()?);
        None
    };
    let job = read_background_jobs(app.state::<DesktopState>())?
        .into_iter()
        .find(|job| job.target_id.as_deref() == Some(id.as_str()))
        .ok_or("missing stopped update job")?;
    assert!(matches!(job.status, JobStatus::Completed));
    assert_eq!(job.detail.as_deref(), Some(expected.job_detail()));
    let evidence = serde_json::json!({
        "instance_id": id,
        "module_id": module,
        "program_root": runtime,
        "previous_build": old_build,
        "updated_build": after.install.current_version,
        "install_id": after.install.id,
        "extension": expected,
        "plugin_sha256": plugin_sha,
        "world_bytes": original.len(),
        "world_sha256": sha256_hex(&original),
        "config_sha256": sha256_hex(&config_before),
        "job_id": job.id,
        "job_detail": job.detail,
    });
    fs::write(
        root.join("maintenance-result.json"),
        serde_json::to_vec_pretty(&evidence)?,
    )?;
    println!("NATIVE_STOPPED_PROGRAM_UPDATE {evidence}");
    Ok(())
}
