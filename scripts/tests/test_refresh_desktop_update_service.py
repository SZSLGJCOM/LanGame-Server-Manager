from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from urllib.error import URLError

from scripts import refresh_desktop_update_service as service
from scripts.prepare_desktop_update_service import GITHUB_RELEASES, PLATFORM, gitcode_artifact_url
from scripts.tests.test_desktop_update_service import PUBLIC_KEY, manifest


def release_pointer(version: str = "0.1.0") -> dict:
    value = manifest()
    value["version"] = version
    name = f"LanGame.Server.Manager_{version}_x64-setup.exe"
    value["platforms"][PLATFORM]["url"] = f"{GITHUB_RELEASES}/v{version}/{name}"
    raw = (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode()
    assets = []
    for filename in sorted(service.release_asset_names(version)):
        # The fixtures are not signed binaries. Only metadata structure is tested.
        content = raw if filename == "latest.json" else f"synthetic {filename}".encode()
        assets.append({"name": filename, "size": len(content), "sha256": hashlib.sha256(content).hexdigest(),
                       "url": gitcode_artifact_url(version, filename)})
    return {"schema_version": 1, "github": {"repository": service.GITHUB_REPOSITORY,
            "release_id": 12345, "tag": f"v{version}"}, "version": version,
            "manifest": value, "manifest_text": raw.decode(), "assets": assets,
            "gitcode_url": gitcode_artifact_url(version, name)}


def encoded(pointer: dict) -> bytes:
    return json.dumps(pointer, ensure_ascii=False).encode()


class ReleasePointerTests(unittest.TestCase):
    def test_pointer_roundtrip_preserves_every_saved_revision_byte(self):
        first = service.validate_release_pointer(release_pointer(), PUBLIC_KEY)
        reloaded = service.validate_release_pointer(service.read_json(first.pointer), PUBLIC_KEY)
        self.assertEqual(first, reloaded)
        with tempfile.TemporaryDirectory(prefix="lgsm-pointer-roundtrip-") as temporary:
            directory = Path(temporary)
            for name, data in service.revision_files(first).items():
                (directory / name).write_bytes(data)
            service.verify_revision(directory, reloaded)

    def test_verified_record_preserves_published_manifest_and_only_changes_cn_url(self):
        pointer = release_pointer()
        result = service.validate_release_pointer(pointer, PUBLIC_KEY)
        self.assertEqual(result.global_manifest, pointer["manifest_text"].encode())
        cn = json.loads(result.cn_manifest)
        self.assertEqual(cn["platforms"][PLATFORM]["url"], pointer["gitcode_url"])
        cn["platforms"][PLATFORM]["url"] = pointer["manifest"]["platforms"][PLATFORM]["url"]
        self.assertEqual(cn, pointer["manifest"])
        reordered = deepcopy(pointer)
        reordered["assets"].reverse()
        self.assertEqual(result.identity, service.validate_release_pointer(reordered, PUBLIC_KEY).identity)

    def test_manifest_text_cannot_disagree_with_original_asset_or_object(self):
        bad = []
        item = release_pointer(); item["manifest_text"] += " "; bad.append(item)
        item = release_pointer(); item["manifest"]["notes"] = "changed"; bad.append(item)
        item = release_pointer(); item["manifest_text"] = "\ufeff" + item["manifest_text"]; bad.append(item)
        item = release_pointer(); item["manifest_text"] = '{"version":"0.1.0","version":"0.2.0"}'; bad.append(item)
        for item in bad:
            with self.subTest(item=item), self.assertRaises(ValueError):
                service.validate_release_pointer(item, PUBLIC_KEY)

    def test_strict_identity_fields_reject_missing_extra_wrong_repo_tag_and_version(self):
        edits = [lambda p: p.update(schema_version=True), lambda p: p.update(schema_version=2),
                 lambda p: p.update(extra="not allowed"), lambda p: p.pop("manifest_text"),
                 lambda p: p.update(version="0.1.1"),
                 lambda p: p["github"].update(repository="Other/repo"),
                 lambda p: p["github"].update(tag="latest"),
                 lambda p: p["github"].update(release_id=True),
                 lambda p: p["github"].update(release_id=0)]
        for change in edits:
            item = release_pointer(); change(item)
            with self.subTest(item=item), self.assertRaises(ValueError):
                service.validate_release_pointer(item, PUBLIC_KEY)

    def test_all_seven_assets_are_unique_bounded_and_use_known_permanent_origins(self):
        edits = [lambda p: p["assets"].pop(), lambda p: p["assets"].append(p["assets"][0]),
                 lambda p: p["assets"].__setitem__(1, p["assets"][0]),
                 lambda p: p["assets"][0].update(sha256="0" * 63),
                 lambda p: p["assets"][0].update(sha256="A" * 64),
                 lambda p: p["assets"][0].update(size=True), lambda p: p["assets"][0].update(size=0),
                 lambda p: p["assets"][0].update(size=2 ** 31 + 1),
                 lambda p: p["assets"][0].update(url="https://127.0.0.1/file.exe"),
                 lambda p: p["assets"][0].update(url=p["assets"][0]["url"] + "?signature=x"),
                 lambda p: p["assets"][0].update(name="unexpected.exe")]
        for change in edits:
            item = release_pointer(); change(item)
            with self.subTest(item=item), self.assertRaises(ValueError):
                service.validate_release_pointer(item, PUBLIC_KEY)

    def test_same_version_content_has_distinct_identity(self):
        pointer = release_pointer()
        first = service.validate_release_pointer(pointer, PUBLIC_KEY)
        pointer["assets"][0]["sha256"] = "0" * 64
        self.assertNotEqual(first.identity, service.validate_release_pointer(pointer, PUBLIC_KEY).identity)

    def test_exact_web_attachment_urls_are_accepted_but_small_url_must_match_record(self):
        pointer = release_pointer()
        for asset in pointer["assets"]:
            asset["url"] = ("https://gitcode.com/SZSLGJCOM/LanGame-Server-Manager-Releases"
                            f"/releases/download/v0.1.0/{asset['name']}")
        with self.assertRaisesRegex(ValueError, "small installer"):
            service.validate_release_pointer(pointer, PUBLIC_KEY)
        pointer["gitcode_url"] = next(asset["url"] for asset in pointer["assets"]
                                      if asset["name"] == "LanGame.Server.Manager_0.1.0_x64-setup.exe")
        self.assertEqual(service.validate_release_pointer(pointer, PUBLIC_KEY).version, "0.1.0")


HEAD = b"8" * 40
MAIN = HEAD + b"\trefs/heads/main\n"


def git_results(*outputs: bytes):
    return patch.object(service.subprocess, "run", side_effect=[
        subprocess.CompletedProcess(["git"], 0, stdout=value) for value in outputs
    ])


def git_pointer(raw: bytes):
    return git_results(MAIN, b"", HEAD + b"\n", str(len(raw)).encode(), raw)


class MetadataFetchTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_anonymous_git_reads_only_the_published_blob_at_the_checked_commit(self):
        raw = encoded(release_pointer())
        repo = "https://gitcode.com/SZSLGJCOM/LanGame-Server-Manager-Releases.git"
        environment = dict(os.environ, HTTPS_PROXY="http://localhost", GIT_CONFIG_COUNT="1")
        with patch.object(os, "environ", environment), git_pointer(raw) as run:
            self.assertEqual(service.fetch_pointer(self.root, None), (HEAD.decode(), raw))
        commands = [call.args[0] for call in run.call_args_list]
        self.assertIn(repo, commands[0])
        self.assertIn("refs/heads/main", commands[0])
        self.assertIn(repo, commands[1])
        self.assertIn("--filter=blob:none", commands[1])
        self.assertIn("--bare", commands[1])
        self.assertEqual(commands[-1][-1], HEAD.decode() + ":updates/server-manager/release.json")
        for call in run.call_args_list:
            env = call.kwargs["env"]
            self.assertEqual(env["GIT_ALLOW_PROTOCOL"], "https")
            self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
            self.assertEqual(env["GIT_CONFIG_GLOBAL"], os.devnull)
            self.assertNotIn("HTTPS_PROXY", env)
            self.assertNotIn("GIT_CONFIG_COUNT", env)
            self.assertIn("http.followRedirects=false", call.args[0])
        self.assertFalse(Path(run.call_args.kwargs["cwd"]).exists())

    def test_rejects_wrong_ref_moved_head_and_invalid_blob_size(self):
        for responses, error in (
            ([MAIN.replace(b"main", b"other")], "main commit"),
            ([MAIN, b"", b"9" * 40], "moved"),
            ([MAIN, b"", HEAD, b"262145"], "256 KiB"),
            ([MAIN, b"", HEAD, b"12", b"short"], "incomplete"),
        ):
            with self.subTest(error=error), git_results(*responses), self.assertRaisesRegex(ValueError, error):
                service.fetch_pointer(self.root, None)

    def test_all_git_operations_share_one_deadline(self):
        with git_results(MAIN) as run, patch.object(service.time, "monotonic", side_effect=[0, 1, 61]):
            with self.assertRaises(TimeoutError):
                service.fetch_pointer(self.root, None)
        self.assertEqual(run.call_count, 1)


@unittest.skipUnless(os.name == "posix", "Linux deployment test requires native symlink/rename semantics")
class LinuxPublicationTests(unittest.TestCase):
    def test_cache_failure_cannot_fail_a_release_or_suppress_the_next_verification(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            marker = root / service.COMMIT_CACHE
            marker.mkdir()
            raw = encoded(release_pointer())
            with git_pointer(raw), self.assertLogs(level="WARNING"):
                result = service.refresh_once(root, PUBLIC_KEY)
            self.assertEqual(result["status"], "published")
            target = os.readlink(root / "current")
            marker.rmdir()
            marker.write_bytes(b"corrupted" * 20)
            with git_pointer(raw):
                self.assertEqual(service.refresh_once(root, PUBLIC_KEY)["status"], "unchanged")
            self.assertEqual(os.readlink(root / "current"), target)
            with git_results(MAIN):
                self.assertEqual(service.refresh_once(root, PUBLIC_KEY)["identity"], result["identity"])

    def test_unchanged_head_requires_a_verified_current_and_validated_commit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with git_pointer(encoded(release_pointer())):
                self.assertEqual(service.refresh_once(root, PUBLIC_KEY)["status"], "published")
            with git_results(MAIN) as poll:
                self.assertEqual(service.refresh_once(root, PUBLIC_KEY)["status"], "unchanged")
                self.assertEqual(poll.call_count, 1)
            (root / "current/latest-global.json").write_bytes(b"changed")
            with git_results(MAIN), self.assertRaisesRegex(ValueError, "differs"):
                service.refresh_once(root, PUBLIC_KEY)

    def test_failed_publication_retries_same_commit_and_retained_cache_cannot_hide_rollback(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            old = encoded(release_pointer())
            new = encoded(release_pointer("0.2.0"))
            service.refresh_once(root, PUBLIC_KEY, lambda: old)
            previous = os.readlink(root / "current")
            with git_pointer(new), patch.object(service.os, "replace", side_effect=OSError("switch failed")):
                with self.assertRaisesRegex(OSError, "switch failed"):
                    service.refresh_once(root, PUBLIC_KEY)
            self.assertEqual(os.readlink(root / "current"), previous)
            with git_pointer(new):
                self.assertEqual(service.refresh_once(root, PUBLIC_KEY)["status"], "published")
            (root / "current").unlink()
            (root / "current").symlink_to(previous)
            with git_pointer(new):
                self.assertEqual(service.refresh_once(root, PUBLIC_KEY)["version"], "0.2.0")
            self.assertEqual(service.current_release(root, PUBLIC_KEY).version, "0.2.0")

    def test_initial_missing_current_upgrade_and_idempotent_recheck(self):
        with tempfile.TemporaryDirectory(prefix="lgsm-refresh-") as temporary:
            root = Path(temporary)
            self.assertIsNone(service.current_release(root, PUBLIC_KEY))
            first = release_pointer()
            result = service.refresh_once(root, PUBLIC_KEY, lambda: encoded(first))
            self.assertEqual(result["status"], "published")
            self.assertTrue((root / "current").is_symlink())
            previous = (root / "current").resolve()
            self.assertEqual((root / "current/latest-global.json").read_bytes(), first["manifest_text"].encode())
            same = service.refresh_once(root, PUBLIC_KEY, lambda: encoded(first))
            self.assertEqual(same["status"], "unchanged")
            self.assertEqual((root / "current").resolve(), previous)
            service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer("0.2.0")))
            self.assertNotEqual((root / "current").resolve(), previous)
            self.assertTrue(previous.is_dir())
            self.assertEqual(service.current_release(root, PUBLIC_KEY).version, "0.2.0")
            self.assertFalse(list(root.glob(".current-*")))
            self.assertFalse(list((root / "revisions").glob(".prepare-*")))

    def test_downgrade_same_version_conflict_bad_metadata_and_network_failure_preserve_current(self):
        with tempfile.TemporaryDirectory(prefix="lgsm-refresh-") as temporary:
            root = Path(temporary)
            original = release_pointer("0.2.0")
            service.refresh_once(root, PUBLIC_KEY, lambda: encoded(original))
            target = os.readlink(root / "current")
            conflict = deepcopy(original); conflict["assets"][0]["sha256"] = "0" * 64
            cases = [encoded(release_pointer("0.1.0")), encoded(conflict), b"invalid JSON",
                     b"x" * (service.MAX_POINTER_BYTES + 1)]
            for raw in cases:
                with self.subTest(raw=raw[:32]), self.assertRaises(ValueError):
                    service.refresh_once(root, PUBLIC_KEY, lambda: raw)
                self.assertEqual(os.readlink(root / "current"), target)
            def unavailable():
                raise URLError("network unavailable")
            with self.assertRaises(URLError):
                service.refresh_once(root, PUBLIC_KEY, unavailable)
            self.assertEqual(os.readlink(root / "current"), target)

    def test_atomic_switch_failure_retains_previous_and_next_run_recovers_prepared_revision(self):
        with tempfile.TemporaryDirectory(prefix="lgsm-refresh-") as temporary:
            root = Path(temporary)
            service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer()))
            target = os.readlink(root / "current")
            with patch.object(service.os, "replace", side_effect=OSError("injected switch failure")):
                with self.assertRaisesRegex(OSError, "switch failure"):
                    service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer("0.2.0")))
            self.assertEqual(os.readlink(root / "current"), target)
            self.assertFalse(list(root.glob(".current-*")))
            self.assertEqual(service.refresh_once(root, PUBLIC_KEY,
                            lambda: encoded(release_pointer("0.2.0")))["status"], "published")

    def test_rejects_unowned_current_path_and_changed_saved_bytes(self):
        with tempfile.TemporaryDirectory(prefix="lgsm-refresh-") as temporary:
            root = Path(temporary)
            (root / "current").symlink_to("../outside", target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "outside"):
                service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer()))
            (root / "current").unlink()
            service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer()))
            (root / "current/latest-cn.json").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "differs"):
                service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer()))

    def test_failed_first_fetch_keeps_current_missing_and_lock_excludes_other_writer(self):
        with tempfile.TemporaryDirectory(prefix="lgsm-refresh-") as temporary:
            root = Path(temporary)
            with self.assertRaises(ValueError):
                service.refresh_once(root, PUBLIC_KEY, lambda: b"bad JSON")
            self.assertFalse((root / "current").exists())
            with service.refresh_lock(root), self.assertRaises(BlockingIOError):
                service.refresh_once(root, PUBLIC_KEY, lambda: encoded(release_pointer()))


if __name__ == "__main__":
    unittest.main()
