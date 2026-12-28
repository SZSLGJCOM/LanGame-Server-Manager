import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import mock_open, patch

from scripts.track_enshrouded_build import FEED, MATCHING_REFS, ensure_issue, main, published_manifest, steam_public_build


def metadata(build="25988414"):
    return f'''Steam Console Client (c) Valve Corporation
Connecting anonymously to Steam Public...OK
"2278520"
{{
  "common" {{ "name" "Enshrouded Dedicated Server" }}
  "depots" {{
    "2278521" {{ "manifests" {{ "public" {{ "gid" "123" }} }} }}
    "branches" {{ "public" {{ "buildid" "{build}" "timeupdated" "1792195200" }} }}
  }}
}}
Unloading Steam API...OK
'''


class SteamMetadataTests(unittest.TestCase):
    def test_unpublished_feed_skips_assets_and_issues_and_reports_unknown_support(self):
        for tags in [b"[]", b'[{"ref":"refs/tags/enshrouded-control-v1.0.0"}]']:
            with self.subTest(tags=tags), \
                    patch("sys.argv", ["tracker", "--steamcmd", "steamcmd.exe", "--issue", "--github-output", "output"]), \
                    patch("scripts.track_enshrouded_build.subprocess.run",
                          return_value=subprocess.CompletedProcess([], 0, metadata(), "")) as run, \
                    patch("scripts.track_enshrouded_build.request_bytes", return_value=tags) as request, \
                    patch("scripts.track_enshrouded_build.ensure_issue") as issue, \
                    patch.object(Path, "open", mock_open()) as output, patch("builtins.print") as printed:
                main()
                request.assert_called_once_with(MATCHING_REFS, limit=256 * 1024)
                run.assert_called_once()
                issue.assert_not_called()
                report = json.loads(printed.call_args.args[0])
                self.assertEqual(report["feed_status"], "unpublished")
                self.assertIsNone(report["supported"])
                self.assertNotIn("extension_revision", report)
                output().write.assert_called_once_with("build_id=25988414\nfeed_status=unpublished\nsupported=unknown\n")

    def test_invalid_tag_lookup_cannot_report_an_unpublished_feed(self):
        for status, body in [(206, b"[]"), (200, b"{}"), (200, b"[{}]"),
                             (200, b'[{"ref":"refs/heads/enshrouded-control"}]')]:
            with self.subTest(status=status, body=body), patch("urllib.request.urlopen") as fetch:
                response = fetch.return_value.__enter__.return_value
                response.status = status
                response.geturl.return_value = MATCHING_REFS
                response.headers = {}
                response.read.return_value = body
                with self.assertRaises(ValueError):
                    published_manifest("node")
                fetch.assert_called_once()

    def test_published_pointer_requires_both_manifest_and_signature(self):
        tags = b'[{"ref":"refs/tags/enshrouded-control-v1.0.0"},{"ref":"refs/tags/enshrouded-control"}]'
        for prior, missing in [([tags], FEED), ([tags, b"{}"], FEED + ".minisig")]:
            with self.subTest(missing=missing), patch(
                "scripts.track_enshrouded_build.request_bytes", side_effect=[*prior, RuntimeError("HTTP 404")]
            ) as request:
                with self.assertRaisesRegex(RuntimeError, "HTTP 404"):
                    published_manifest("node")
                self.assertEqual(request.call_args.args[0], missing)

    def test_live_query_selects_cm_appinfo_before_anonymous_login(self):
        manifest = {"version": "1.0.0", "revision": 1,
                    "profiles": [{"game_build_id": "25988414"}]}
        with patch("sys.argv", ["track_enshrouded_build.py", "--steamcmd", "steamcmd.exe", "--issue"]), \
                patch("scripts.track_enshrouded_build.subprocess.run",
                      return_value=subprocess.CompletedProcess([], 0, metadata(), "")) as run, \
                patch("scripts.track_enshrouded_build.published_manifest", return_value=manifest) as feed, \
                patch("scripts.track_enshrouded_build.ensure_issue") as issue, patch("builtins.print"):
            main()
        run.assert_called_once_with(
            [str(Path("steamcmd.exe").resolve()),
             "+@ShutdownOnFailedCommand", "1", "+@NoPromptForPassword", "1",
             "+app_info_http_min", "1000000000", "+login", "anonymous",
             "+app_info_update", "1", "+app_info_print", "2278520", "+quit"],
            capture_output=True, encoding="utf-8", errors="replace", timeout=240, check=False)
        feed.assert_called_once_with("node")
        issue.assert_not_called()

    def test_failed_live_refresh_stops_before_feed_or_issue_even_with_cached_metadata(self):
        cases = [
            (subprocess.CompletedProcess([], 5, metadata(), "HTTP 502"), ValueError),
            (subprocess.TimeoutExpired("steamcmd.exe", 240, output=metadata()), subprocess.TimeoutExpired),
            (subprocess.CompletedProcess([], 0, metadata().replace('"2278520"', '"1203620"'), ""), ValueError),
        ]
        for result, error in cases:
            with self.subTest(result=result), \
                    patch("sys.argv", ["track_enshrouded_build.py", "--steamcmd", "steamcmd.exe", "--issue"]), \
                    patch("scripts.track_enshrouded_build.subprocess.run", side_effect=[result]), \
                    patch("scripts.track_enshrouded_build.published_manifest") as feed, \
                    patch("scripts.track_enshrouded_build.ensure_issue") as issue:
                with self.assertRaises(error):
                    main()
                feed.assert_not_called()
                issue.assert_not_called()

    def test_reads_only_public_dedicated_server_branch(self):
        self.assertEqual(steam_public_build(metadata())["game_build_id"], "25988414")
        self.assertEqual(steam_public_build(metadata())["steam_app_id"], "2278520")

    def test_stale_login_or_unexpected_metadata_cannot_claim_compatibility(self):
        for text in ["Steam login failed", metadata().replace('"2278520"', '"1203620"'),
                     metadata(""), metadata("025988414"), metadata().replace('"public" { "buildid"', '"preview" { "buildid"'),
                     metadata()[:metadata().rfind("}")]]:
            with self.subTest(text=text[:60]), self.assertRaises(ValueError):
                steam_public_build(text)

    def test_rejects_duplicate_build_and_oversized_metadata(self):
        with self.assertRaises(ValueError):
            steam_public_build(metadata().replace('"buildid" "25988414"', '"buildid" "25988414" "buildid" "25967645"'))
        with self.assertRaises(ValueError):
            steam_public_build(metadata() + "x" * (4 * 1024 * 1024))

    def test_closed_compatibility_issue_is_deduplicated(self):
        build = steam_public_build(metadata())
        issue = {"body": "<!-- langame-enshrouded-build:25988414 -->", "html_url": "https://github.com/example/issues/1", "state": "closed"}
        with patch("scripts.track_enshrouded_build.request_bytes", return_value=json.dumps([issue]).encode()) as request:
            result = ensure_issue(build, {"revision": 1, "version": "1.0.0"}, "fixture-generated-valid-value")
        self.assertFalse(result["created"])
        self.assertEqual(request.call_count, 1)

    def test_new_build_issue_is_explicitly_a_validation_request(self):
        build = steam_public_build(metadata())
        with patch("scripts.track_enshrouded_build.request_bytes", side_effect=[b"[]", b'{"html_url":"https://github.com/example/issues/2"}']) as request:
            result = ensure_issue(build, {"revision": 1, "version": "1.0.0"}, "fixture-generated-valid-value")
        self.assertTrue(result["created"])
        body = request.call_args.kwargs["data"]["body"]
        self.assertIn("has not enabled this binary", body)
        self.assertIn("kick, ban and unban", body)


if __name__ == "__main__":
    unittest.main()
