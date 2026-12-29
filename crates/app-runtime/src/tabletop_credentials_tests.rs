use super::*;
use app_core::{InstallState, InstanceStatus, InstanceSummary};

struct Fixture {
    root: PathBuf,
    program: PathBuf,
    instance: InstanceDetails,
    plan: LaunchPlan,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::unique_test_root();
        fs::create_dir(&root).unwrap();
        let program = root.join("server files");
        fs::create_dir(&program).unwrap();
        fs::create_dir(root.join("config")).unwrap();
        fs::write(program.join(TabletopLaunch::EXECUTABLE), b"never executed").unwrap();
        let descriptor = app_modules::discover_module(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules"),
            TabletopLaunch::MODULE_ID,
        )
        .unwrap()
        .unwrap();
        let mut module = ModuleDetails {
            summary: descriptor.summary,
            schema_json: descriptor.schema_json,
            default_ports: descriptor.default_ports,
            install: descriptor.install,
            process: descriptor.process,
            workshop: descriptor.workshop,
            mods: None,
            runtime: descriptor.runtime,
        };
        module.summary.install_state = InstallState::Installed;
        let instance = InstanceDetails {
            summary: InstanceSummary {
                id: "tabletop-1".into(),
                name: "Tabletop fixture".into(),
                module_id: TabletopLaunch::MODULE_ID.into(),
                status: InstanceStatus::Stopped,
                active_process_count: 0,
                bind_ip: "127.0.0.1".into(),
                port_count: 0,
                autostart: false,
            },
            config_file_path: root
                .join("config/settings.json")
                .to_string_lossy()
                .into_owned(),
            saves_path: root.join("saves").to_string_lossy().into_owned(),
            backup_uses_declared_saves_path: false,
            auto_backup_on_stop: false,
            backup_retention_count: 1,
            settings_json: r#"{"private_server":true,"server_country":"CA"}"#.into(),
            ports: vec![],
            active_run: None,
        };
        let plan = build_launch_plan_with_override(
            &AppSettings::default(),
            &module,
            &instance,
            program.to_str(),
        )
        .unwrap();
        assert!(plan.ready_to_launch, "{:?}", plan.validation_issues);
        Self {
            root,
            program,
            instance,
            plan,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.root.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn tabletop_cannot_bypass_host_credentials_or_change_the_managed_command() {
    let f = Fixture::new();
    validate_plan(&f.plan, &f.instance, &f.program).unwrap();
    let log = f.root.join("never-created.log");
    let error = spawn_launch_plan(&f.plan, &log).err().unwrap();
    assert!(error.to_string().contains("both instance credentials"));
    assert!(!log.exists());
    for change in [
        (|plan: &mut LaunchPlan| plan.requires_admin = true) as fn(&mut LaunchPlan),
        |plan| {
            plan.environment.insert("PATH".into(), "other".into());
        },
        |plan| plan.working_directory.push_str("/different"),
        |plan| plan.executable_path.push_str(".cmd"),
        |plan| plan.module_id = "minecraft".into(),
        |plan| plan.instance_id = "tabletop-2".into(),
        |plan| plan.install_state = InstallState::Incomplete,
        |plan| plan.ready_to_launch = false,
        |plan| {
            plan.args.retain(|argument| argument != "-ttsServerPrivate");
            plan.command_line = build_command_line(Path::new(&plan.executable_path), &plan.args);
        },
    ] {
        let mut plan = f.plan.clone();
        change(&mut plan);
        assert!(validate_plan(&plan, &f.instance, &f.program).is_err());
        assert!(
            TabletopLaunch::prepare(plan, &f.instance, &f.program, || {
                panic!("invalid plan reached credential retrieval")
            })
            .is_err()
        );
    }
}

#[cfg(windows)]
#[test]
fn tabletop_private_environment_is_not_part_of_launch_history_or_errors() {
    let f = Fixture::new();
    let bind = |login: &str, auth: &str| {
        TabletopLaunch::prepare(f.plan.clone(), &f.instance, &f.program, || {
            Ok([login.into(), auth.into()])
        })
    };
    let login = "synthetic-login-test";
    let auth = "synthetic-auth-test";
    for invalid in ["", "  ", "bad\nvalue", "bad\0input", auth] {
        let error = bind(invalid, auth).err().unwrap();
        assert!(!error.contains(auth));
    }
    let launch = bind(login, auth).unwrap();
    assert_eq!(launch.environment.len(), 2);
    assert_eq!(launch.environment[TabletopLaunch::LOGIN], login);
    assert_eq!(launch.environment[TabletopLaunch::AUTH], auth);
    assert!(launch.plan.environment.is_empty());
    let public = serde_json::to_string(&launch.plan).unwrap();
    assert!(!public.contains(login) && !public.contains(auth));
    let image = &f.plan.executable_path;
    assert!(File::options().write(true).open(image).is_err());
    drop(launch);
    fs::remove_file(image).unwrap();
    assert!(
        TabletopLaunch::prepare(f.plan.clone(), &f.instance, &f.program, || {
            panic!("missing executable reached credential retrieval")
        })
        .is_err()
    );
}
