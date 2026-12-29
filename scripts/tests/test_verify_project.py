import argparse
import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts.verify_project import Runner, main, rust_test_matrix, validate_frontend_output
from scripts.verify_runtime_reliability import grouped_stages
from scripts.verify_scope import (DESKTOP, ROOT, QUICK_BROWSER_FILES, browser_repository_files,
                                  frontend_selection, parse_browser_files, rust_workspace, verification_scope)


class VerificationSelectionTests(unittest.TestCase):
    def ci_scope(self, *arguments):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()):
            output = Path(directory) / "scope"
            self.assertEqual(main(["--component", "scope", "--github-output", str(output), *arguments]), 0)
            return {name: json.loads(value) for name, value in
                    (line.split("=", 1) for line in output.read_text().splitlines())}

    def frontend_test_files(self, component, *arguments):
        with patch.object(Runner, "node") as node, contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(main(["--component", component, *arguments]), 0)
        files = []
        for call in node.call_args_list:
            self.assertEqual(call.kwargs["cwd"], DESKTOP)
            self.assertIn("--test", call.args)
            self.assertIn("--test-concurrency=1" if component == "frontend-browser" else "--test-concurrency=4", call.args)
            batch = [path for path in call.args if not path.startswith("--")]
            self.assertTrue(batch, "Empty shards must not launch unfiltered test discovery")
            files.extend(f"apps/desktop/{Path(path).as_posix()}" for path in batch)
        return files

    def test_workbenches_reused_by_archives_keep_read_only_acceptance(self):
        for component in ("ModWorkbench", "PlayerCenterWorkbench", "RuntimeSurfaceWorkbench"):
            with self.subTest(component=component):
                selected = frontend_selection([f"apps/desktop/src/views/servers/{component}.tsx"])
                self.assertIn("apps/desktop/tests/server-archives-browser.test.cjs", selected)
        selected = frontend_selection(["apps/desktop/src/views/servers/RuntimeSurfaceWorkbench.tsx"])
        for name in ("ark-cluster-maps", "dst-four-shards", "instance-retirement", "desktop-layout"):
            self.assertIn(f"apps/desktop/tests/{name}-browser.test.cjs", selected)
        for component in ("ModWorkbench", "RuntimeSurfaceWorkbench"):
            selected = frontend_selection([f"apps/desktop/src/views/servers/{component}.tsx"])
            self.assertIn("apps/desktop/tests/steam-workshop-account-browser.test.cjs", selected)
        for component in ("BackupTable", "ProgramUpdatePolicyEditor"):
            selected = frontend_selection([f"apps/desktop/src/views/servers/{component}.tsx"])
            self.assertIn("apps/desktop/tests/steam-server-install-account-browser.test.cjs", selected)

    def test_browser_test_and_private_fixture_select_the_same_feature(self):
        expected = frontend_selection(["apps/desktop/tests/app-update-browser.test.cjs"])
        for suffix in ("html", "tsx"):
            self.assertEqual(frontend_selection([f"apps/desktop/tests/helpers/app-update-browser.{suffix}"]), expected)
        self.assertTrue(set(QUICK_BROWSER_FILES) <= set(expected))
        self.assertIn("apps/desktop/tests/program-update-policy-browser.test.cjs", expected)
        self.assertNotIn("apps/desktop/tests/asa-mod-controls-browser.test.cjs", expected)

    def test_changes_select_only_the_checks_that_consume_them(self):
        cases = {
            ("none", False, False): (
                "README.md", "docs/development.md", "apps/desktop/tests/runtime-browser-process.test.cjs",
                "apps/desktop/tests/settings-page-routing.test.cjs", "scripts/tests/test_verify_game_knowledge.py",
                "apps/desktop/tests/knowledge-settings.test.cjs", ".github/ISSUE_TEMPLATE/bug_report.yml"),
            ("partial", False, False): (
                "apps/desktop/src/views/system/SystemCoreDial.tsx", "apps/desktop/src/views/servers/BackupTable.tsx",
                "apps/desktop/tests/runtime-reliability-browser.test.cjs", "apps/desktop/tests/knowledge-settings-browser.test.cjs"),
            ("all", False, False): (
                "apps/desktop/src/views/library/LibraryServerActions.tsx", "apps/desktop/src/views/LibraryView.tsx",
                "apps/desktop/src/views/settings/modules/dontstarve-shards.ts",
                "apps/desktop/src/views/new-feature/Page.tsx", "apps/desktop/src/App.tsx", "apps/desktop/src/app.css",
                "apps/desktop/index.html", "apps/desktop/public/new-font.woff2", "apps/desktop/new-bundler.config.ts",
                "apps/desktop/src/components/InlineConfirmAction.tsx",
                "apps/desktop/src/styles/shell.css", "apps/desktop/src/desktop-exit-lifecycle.ts",
                "apps/desktop/src/runtime-log-stream.ts", "apps/desktop/src/storage-management-requests.ts",
                "apps/desktop/src/hooks/useInstanceArchives.ts", "apps/desktop/tsconfig.json",
                "apps/desktop/tests/helpers/runtime-browser-process.cjs", "apps/desktop/tests/fixtures/dontstarve-world-lua.json"),
            ("none", True, False): (
                "crates/app-knowledge/src/lib.rs", "crates/app-modules/src/lib.rs", "crates/app-network/src/lib.rs",
                "crates/app-steamcmd/src/lib.rs", "crates/app-new-component/src/lib.rs", "scripts/build_scum_save_control.ps1"),
            ("none", True, True): ("crates/app-storage/src/backups.rs", "crates/app-storage/src/lib.rs",
                                   "crates/app-runtime/src/lib.rs", "crates/app-platform-win/src/lib.rs",
                                   "scripts/build_ark_tools.ps1", "scripts/build_control_output.ps1"),
            ("all", True, True): (
                "scripts/verify_project.py", "Cargo.lock", "apps/desktop/package-lock.json", ".github/actions/setup-frontend/action.yml",
                "crates/app-core/src/lib.rs", "apps/desktop/src-tauri/src/commands.rs", "crates/app-knowledge/Cargo.toml",
                "crates/app-modules/Cargo.toml", "crates/app-new-component/Cargo.toml", "crates/app-knowledge/build.rs",
                "crates/app-knowledge/runtime_build.rs", "modules/ark-tools/tests/proxy_host_tests.cpp"),
            ("all", True, False): ("apps/desktop/src/api-transport.ts", "modules/palworld/schema.json", "migrations/0001.sql"),
            ("all", False, True): ("apps/desktop/tests/helpers/desktop-reliability.tsx",),
            ("none", False, True): (
                "scripts/test_asa_version_proxy.ps1",
                "scripts/tests/test_desktop_installer_guard.ps1", "scripts/tests/test_desktop_installer_language.ps1",
                "scripts/tests/test_desktop_installer_resources.ps1", "scripts/prepare_desktop_installer_tools.ps1",
                "scripts/tests/fixtures/retired-package-resources/enshrouded.json"),
        }
        complete = browser_repository_files()
        self.assertEqual(frontend_selection(list(cases["none", False, False])), [])
        for (browsers, rust, native), paths in cases.items():
            for path in paths:
                with self.subTest(path=path):
                    selected = verification_scope([path])
                    self.assertEqual(selected.frontend_full, browsers == "all")
                    if browsers == "all":
                        self.assertEqual(selected.frontend_files, complete)
                    self.assertEqual(bool(selected.frontend_files), browsers != "none")
                    self.assertEqual(bool(selected.rust_packages), rust)
                    self.assertEqual(selected.native_full, native)

    def test_ci_runs_each_frontend_file_once_across_unit_and_browser_jobs(self):
        quick = self.frontend_test_files("frontend-tests", "--tier", "quick")
        selection = self.ci_scope("--tier", "full")["frontend_files"]
        shards = [
            self.frontend_test_files("frontend-browser", "--tier", "full", "--browser-files-json", json.dumps(selection),
                                     "--shard-index", str(index), "--shard-count", "4")
            for index in range(1, 5)
        ]
        sizes = [len(shard) for shard in shards]
        self.assertLessEqual(max(sizes) - min(sizes), 1)
        browser = [path for shard in shards for path in shard]
        actual = [path.relative_to(ROOT).as_posix() for path in (DESKTOP / "tests").glob("*.test.cjs")]
        self.assertCountEqual(quick + browser, actual)
        self.assertCountEqual(browser, [path for path in actual if path.endswith("-browser.test.cjs")])
        for name in ("desktop-main-pages", "knowledge-settings", "runtime-navigation"):
            self.assertIn(f"apps/desktop/tests/{name}-browser.test.cjs", browser)
        for name in ("knowledge-settings", "runtime-browser-process", "browser-fixture-preparation", "api-transport"):
            self.assertIn(f"apps/desktop/tests/{name}.test.cjs", quick)

    def test_full_schedule_and_missing_baselines_select_every_job(self):
        for args in ([], ["--base", "0" * 40], ["--base", "unknown"], ["--tier", "full"],
                     ["--event", "schedule"], ["--event", "workflow_dispatch", "--tier", "full"]):
            with self.subTest(args=args), patch("scripts.verify_project.changed_paths", return_value=None):
                values = self.ci_scope(*args)
                self.assertTrue(values["frontend_full"])
                self.assertTrue(values["frontend_changed"])
                self.assertTrue(values["native_full"])
                self.assertTrue(values["policy_full"])
                self.assertEqual(values["frontend_files"], browser_repository_files())
                self.assertEqual(values["rust_packages"], sorted(rust_workspace()))

    def test_manual_quick_is_explicit_without_a_diff_base(self):
        values = self.ci_scope("--event", "workflow_dispatch", "--tier", "quick")
        self.assertFalse(any(values[name] for name in ("frontend_full", "frontend_changed", "native_full", "policy_full")))
        self.assertEqual(values["frontend_files"], [])
        self.assertEqual(values["rust_packages"], [])
        self.assertEqual(values["rust_matrix"], rust_test_matrix([]))

    def test_rust_matrix_preserves_baseline_and_isolates_all_selected_packages(self):
        quick = rust_test_matrix([])["include"]
        self.assertEqual([row["group"] for row in quick], ["core", "storage"])
        self.assertEqual(sum(row["cache_writer"] for row in quick), 0)
        with patch.object(Runner, "cargo") as cargo:
            self.assertEqual(main(["--component", "rust-tests", "--tier", "quick"]), 0)
        ci_commands = [stage.command for row in quick for stage in grouped_stages(row["group"], [])]
        self.assertEqual([(*call.args, "--show-output") for call in cargo.call_args_list], ci_commands)
        full = rust_test_matrix(["app-core", "app-storage", "app-runtime", "langame-desktop"])["include"]
        self.assertEqual([row["group"] for row in full[:3]], ["core", "storage", "services"])
        self.assertEqual([row["shard"] for row in full[3:]], [1, 2, 3, 4])
        self.assertTrue(all(row["count"] == 4 for row in full[3:]))
        self.assertEqual([row["group"] for row in full if row["cache_writer"]], ["desktop"])

    def test_full_behavior_scope_does_not_force_publication_history(self):
        with patch("scripts.verify_project.changed_paths", return_value=["apps/desktop/src-tauri/src/commands.rs"]):
            values = self.ci_scope("--base", "base")
        self.assertEqual(values["rust_packages"], ["langame-desktop"])
        self.assertTrue(values["native_full"])
        self.assertFalse(values["policy_full"])

    def test_rust_group_forwards_selection_and_shard_to_shared_runner(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(Runner, "python") as python:
            self.assertEqual(main(["--component", "rust-tests", "--rust-group", "desktop",
                                   "--rust-packages-json", '["langame-desktop"]',
                                   "--shard-index", "2", "--shard-count", "4", "--output", directory]), 0)
            arguments = python.call_args.args
            self.assertEqual(arguments[arguments.index("--group") + 1], "desktop")
            self.assertEqual(arguments[arguments.index("--shard-index") + 1], "2")
            self.assertEqual(arguments[arguments.index("--shard-count") + 1], "4")
            self.assertEqual(json.loads(arguments[arguments.index("--rust-packages-json") + 1]), ["langame-desktop"])

    def test_changed_paths_keep_unicode_and_embedded_newlines(self):
        changed = "apps/desktop/src/测试\nview.tsx\0README.md\0"
        with patch("scripts.verify_scope.subprocess.run", return_value=subprocess.CompletedProcess([], 0, changed, "")) as run:
            values = self.ci_scope("--base", "base")
        self.assertIn("-z", run.call_args.args[0])
        self.assertTrue(values["frontend_full"])
        self.assertTrue(values["frontend_changed"])
        self.assertEqual(values["frontend_files"], browser_repository_files())
        self.assertFalse(values["native_full"])
        self.assertEqual(values["rust_packages"], [])

    def test_scope_emits_a_data_only_selection_for_local_ui_changes(self):
        changed = "apps/desktop/src/views/system/SystemCoreDial.tsx"
        with patch("scripts.verify_project.changed_paths", return_value=[changed]):
            values = self.ci_scope("--base", "base")
        self.assertFalse(values["frontend_full"])
        self.assertTrue(values["frontend_changed"])
        self.assertEqual(values["frontend_files"], frontend_selection([changed]))
        selected = set(values["frontend_files"])
        self.assertTrue(set(QUICK_BROWSER_FILES) <= selected)
        self.assertIn("apps/desktop/tests/system-resources-browser.test.cjs", selected)
        self.assertIn("apps/desktop/tests/instance-retirement-browser.test.cjs", selected)
        self.assertIn("apps/desktop/tests/app-update-browser.test.cjs", selected)
        self.assertNotIn("apps/desktop/tests/asa-mod-controls-browser.test.cjs", selected)

    def test_browser_json_rejects_invalid_empty_duplicate_and_non_suite_paths(self):
        valid = QUICK_BROWSER_FILES[0]
        for value in ("not json", "null", "{}", "[]", '[1]', json.dumps([valid, valid]),
                      json.dumps(["apps/desktop/tests/missing-browser.test.cjs"]),
                      json.dumps(["apps/desktop/tests/runtime-browser-process.test.cjs"]),
                      json.dumps(["../tests/instance-create-browser.test.cjs"]),
                      json.dumps(["C:/external.test.cjs"]), json.dumps(["$(Write-Output injected)"])):
            with self.subTest(value=value), self.assertRaises(ValueError):
                parse_browser_files(value, full=False)
        with self.assertRaisesRegex(ValueError, "complete browser suite"):
            parse_browser_files(json.dumps([valid]), full=True)
        self.assertEqual(parse_browser_files(json.dumps(list(reversed(browser_repository_files()))), full=True),
                         browser_repository_files())

    def test_selected_browser_shards_execute_each_selected_file_exactly_once(self):
        selected = frontend_selection(["apps/desktop/src/views/system/SystemCoreDial.tsx"])
        seen = []
        for index in range(1, 4):
            seen.extend(self.frontend_test_files("frontend-browser", "--browser-files-json", json.dumps(selected),
                                                 "--shard-index", str(index), "--shard-count", "3"))
        self.assertCountEqual(seen, set(selected))
        self.assertEqual(self.frontend_test_files("frontend-browser", "--browser-files-json", json.dumps([selected[0]]),
                                                  "--shard-index", "2", "--shard-count", "2"), [])

    def test_local_browser_base_uses_the_scope_selection_and_safe_fallback(self):
        for changed, code, expected in (("apps/desktop/src/views/system/SystemCoreDial.tsx", 0,
                                        frontend_selection(["apps/desktop/src/views/system/SystemCoreDial.tsx"])),
                                       ("README.md", 0, []), ("", 128, browser_repository_files())):
            result = subprocess.CompletedProcess([], code, changed + "\0", "")
            with self.subTest(changed=changed, code=code), patch("scripts.verify_scope.subprocess.run", return_value=result):
                self.assertEqual(self.frontend_test_files("frontend-browser", "--base", "base"), expected)

    def test_default_and_full_browser_runs_include_the_complete_suite(self):
        for arguments in ([], ["--tier", "full", "--base", "base"]):
            with self.subTest(arguments=arguments), patch("scripts.verify_scope.subprocess.run") as diff:
                self.assertEqual(self.frontend_test_files("frontend-browser", *arguments), browser_repository_files())
                diff.assert_not_called()
        for arguments in (["--base", "base"], ["--tier", "full"]):
            with self.subTest(arguments=arguments), self.assertRaises(SystemExit), \
                    contextlib.redirect_stderr(io.StringIO()):
                main(["--component", "frontend-browser", "--browser-files-json", json.dumps([QUICK_BROWSER_FILES[0]]), *arguments])

    def test_local_frontend_entry_preserves_publication_checks_without_python_suite(self):
        for tier in ("quick", "full"):
            with self.subTest(tier=tier), patch.object(Runner, "python") as python, \
                    patch.object(Runner, "frontend_build"), patch.object(Runner, "frontend_suite"):
                self.assertEqual(main(["--component", "frontend", "--tier", tier]), 0)
                expected = [("scripts/verify_no_tracked_secrets.py",), ("scripts/verify_open_source_boundary.py",)]
                if tier == "full":
                    expected.append(("scripts/verify_open_source_history.py",))
                self.assertEqual([call.args for call in python.call_args_list], expected)

    def test_ci_frontend_components_do_not_repeat_the_policy_job(self):
        for component in ("frontend-build", "frontend-tests", "frontend-browser"):
            with self.subTest(component=component), patch.object(Runner, "publication") as publication, \
                    patch.object(Runner, "frontend_build"), patch.object(Runner, "frontend_suite"):
                self.assertEqual(main(["--component", component, "--tier", "full"]), 0)
                publication.assert_not_called()

    def test_all_checks_run_publication_rules_and_extension_suites_once(self):
        with patch.object(Runner, "publication") as publication, patch.object(Runner, "python"), \
                patch.object(Runner, "frontend_build"), patch.object(Runner, "frontend_suite") as suite, \
                patch.object(Runner, "rust"), patch.object(Runner, "node") as node:
            self.assertEqual(main(["--tier", "quick"]), 0)
            publication.assert_called_once_with()
            suite.assert_called_once_with(False)
            node.assert_called_once_with(
                "--test",
                "scripts/tests/enshrouded_control_package.test.cjs",
                "scripts/tests/enshrouded_native_profiles.test.cjs",
            )

    def test_failed_check_stops_the_runner(self):
        runner = Runner(argparse.Namespace(plan=False, frontend_dist=None))
        with patch("scripts.verify_project.subprocess.run", return_value=subprocess.CompletedProcess([], 7)), \
                contextlib.redirect_stdout(io.StringIO()):
            with self.assertRaises(subprocess.CalledProcessError) as raised:
                runner.run(["test-command"])
        self.assertEqual(raised.exception.returncode, 7)

    def test_managed_cargo_arguments_are_data_and_use_snapshots(self):
        runner = Runner(argparse.Namespace(plan=False, frontend_dist=None, cargo_wrapper=Path("wrapper path.ps1")))
        with patch.object(runner, "run") as run:
            runner.cargo("clippy", "--locked", "--", "-D", "warnings")
        self.assertIn("-SourceSnapshot", run.call_args.args[0][-1])
        self.assertNotIn("wrapper path.ps1", run.call_args.args[0][-1])
        self.assertEqual(runner.environment["LGSM_VERIFY_CARGO_COMMAND"], "clippy")

    def test_managed_formatting_uses_the_live_worktree_without_a_snapshot(self):
        runner = Runner(argparse.Namespace(plan=False, frontend_dist=None, cargo_wrapper=Path("wrapper.ps1")))
        with patch.object(runner, "run") as run:
            runner.cargo("fmt", "--all", "--", "--check")
        self.assertNotIn("-SourceSnapshot", run.call_args.args[0][-1])
        self.assertEqual(runner.environment["LGSM_VERIFY_CARGO_COMMAND"], "fmt")

    def test_frontend_output_never_empties_existing_data_or_repository_ancestors(self):
        with tempfile.TemporaryDirectory() as directory:
            retained = Path(directory) / "saved-data.txt"
            retained.write_text("retained", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "new directory"):
                validate_frontend_output(Path(directory))
            self.assertEqual(retained.read_text(), "retained")
            new = Path(directory) / "new-build"
            self.assertEqual(validate_frontend_output(new), new.resolve())
            self.assertFalse(new.exists())
        for path in (ROOT, ROOT / "dist", ROOT.parent, Path(ROOT.anchor)):
            with self.subTest(path=path), self.assertRaises(ValueError):
                validate_frontend_output(path)

    def test_portable_license_verification_fetches_locked_sources_before_offline_read(self):
        runner = Runner(argparse.Namespace(frontend_dist=None, cargo_wrapper=None, tier="quick"))
        calls = []
        with patch.object(runner, "cargo", side_effect=lambda *args: calls.append(("cargo", *args))), \
                patch.object(runner, "python", side_effect=lambda *args: calls.append(("python", *args))):
            runner.rust()
        fetch = calls.index(("cargo", "fetch", "--locked"))
        license_check = calls.index(("python", "scripts/generate_rust_third_party_licenses.py", "--check", "--offline"))
        self.assertLess(fetch, license_check)

    def test_managed_license_verification_does_not_request_an_unsupported_fetch(self):
        runner = Runner(argparse.Namespace(frontend_dist=None, cargo_wrapper=Path("wrapper.ps1"), tier="quick"))
        with patch.object(runner, "cargo") as cargo, patch.object(runner, "python") as python:
            runner.rust()
        self.assertFalse(any(call.args[0] == "fetch" for call in cargo.call_args_list))
        python.assert_called_once_with("scripts/generate_rust_third_party_licenses.py", "--check")

    def test_managed_native_check_needs_a_receipted_executable(self):
        runner = Runner(argparse.Namespace(frontend_dist=None, native_executable=None, cargo_wrapper=Path("wrapper.ps1")))
        with self.assertRaisesRegex(ValueError, "build receipt"):
            runner.native()

    def test_native_runs_the_binary_reported_by_this_cargo_build(self):
        runner = Runner(argparse.Namespace(frontend_dist=None, native_executable=None, plan=False,
                                          cargo_wrapper=None, output=Path("evidence"), nsis_root=None))
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "custom target" / "langame-desktop.exe"
            executable.parent.mkdir()
            executable.touch()
            artifact = {"reason": "compiler-artifact", "package_id": "path+file:///src-tauri#langame-desktop@1.0.0",
                        "target": {"name": "langame-desktop", "kind": ["bin"]}, "profile": {"test": False},
                        "executable": str(executable), "features": ["desktop-reliability"]}
            catalog = {**artifact, "target": {"name": "install_catalog", "kind": ["bin"]},
                       "executable": str(executable.with_name("install_catalog.exe"))}
            finished = {"reason": "build-finished", "success": True}
            with patch("scripts.verify_project.subprocess.run") as run, patch.object(runner, "node") as node:
                run.return_value = subprocess.CompletedProcess([], 0, "\n".join(map(json.dumps, (artifact, catalog, finished))))
                runner.native()
                self.assertEqual(node.call_args.args[2], str(executable))
                node.reset_mock()
                for wrong in (catalog, dict(artifact, features=[]), dict(artifact, profile={"test": True})):
                    run.return_value = subprocess.CompletedProcess([], 0, "\n".join(map(json.dumps, (wrong, finished))))
                    with self.assertRaisesRegex(ValueError, "desktop-reliability"):
                        runner.native()
                node.assert_not_called()

    def test_native_checks_include_isolated_asa_proxy_and_keep_desktop_and_installer_coverage(self):
        runner = Runner(argparse.Namespace(frontend_dist=None, native_executable=Path("desktop.exe"),
                                          cargo_wrapper=None, output=Path("evidence"), nsis_root=Path("nsis")))
        with patch.object(runner, "run") as run, patch.object(runner, "node") as node:
            runner.native()
        self.assertEqual(run.call_args_list[0].args[0][-3:],
                         ["scripts/test_asa_version_proxy.ps1", "-OutDir", str(Path("evidence/asa-proxy"))])
        self.assertEqual(node.call_args.args[0], "apps/desktop/scripts/verify_desktop_reliability.cjs")
        self.assertEqual(run.call_args_list[1].args[0][-3:],
                         ["scripts/tests/test_desktop_installer_guard.ps1", "-NsisRoot", "nsis"])

    def test_frontend_build_runs_i18n_catalog_verifier_without_redundant_surface_audit(self):
        runner = Runner(argparse.Namespace(frontend_dist=None, frontend_output=None, plan=True, node_wrapper=None))
        with patch.object(runner, "node") as node, patch.object(runner, "python"), patch.object(runner, "npm"):
            runner.frontend_build()
        node_calls = [call.args for call in node.call_args_list]
        self.assertEqual(
            node_calls,
            [
                ("apps/desktop/scripts/generate_npm_third_party_licenses.mjs", "--check"),
                ("apps/desktop/scripts/verify_i18n_catalogs.cjs",),
                ("--test", "scripts/tests/verify_desktop_update_signature.test.cjs"),
            ],
        )


if __name__ == "__main__":
    unittest.main()
