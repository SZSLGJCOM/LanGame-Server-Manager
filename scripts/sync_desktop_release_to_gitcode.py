"""Mirror one immutable GitHub desktop release, then publish its verified pointer.

Only --execute writes GitCode. No deletion, asset replacement or mutation retry.
An interrupted run re-reads remote assets and verifies bytes before proceeding.
GitCode has public pre/latest releases, not documented draft releases. Clients
must consume the final main-branch pointer, never an incomplete pre-release.

API contracts: https://docs.gitcode.com/docs/apis/ (header authentication),
get-api-v-5-repos-owner-repo-releases-tag-upload-url (GET then signed PUT),
put-api-v-5-repos-owner-repo-contents-path (blob SHA compare-and-swap).
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import re
import socket
import ssl
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

if __package__:
    from .refresh_desktop_update_service import validate_release_pointer
else:
    from refresh_desktop_update_service import validate_release_pointer

ROOT = Path(__file__).resolve().parents[1]
GITHUB_REPO = "SZSLGJCOM/LanGame-Server-Manager"
GITCODE_REPO = "SZSLGJCOM/LanGame-Server-Manager-Releases"
GH_API = "https://api.github.com/repos/" + GITHUB_REPO
GC_API = "https://api.gitcode.com/api/v5/repos/" + GITCODE_REPO
POINTER = "updates/server-manager/release.json"
MAX_ASSET = 1024 * 1024 * 1024
MAX_SMALL_INSTALLER = 256 * 1024 * 1024
UPLOAD_WRITE_TIMEOUT = 60
CURL_TIMINGS = ("time_namelookup", "time_connect", "time_appconnect", "time_pretransfer", "time_starttransfer", "time_total")
CURL_WRITE_OUT = ('{"http_code":"%{http_code}","size_upload":%{size_upload},"speed_upload":%{speed_upload},'
                  + ",".join(f'"{name}":%{{{name}}}' for name in CURL_TIMINGS) + "}")


class UploadBody:
    """Bound one stream and report reads, not server acknowledgements."""

    def __init__(self, stream, size):
        self.stream, self.size = stream, size
        self.started = time.monotonic()
        self.read_bytes = 0
        self.last_report = None

    def read(self, size=-1):
        elapsed = time.monotonic() - self.started
        require(elapsed < 1800, "Upload body exceeded 30 minutes; remote outcome must be inspected")
        data = self.stream.read(size)
        self.read_bytes += len(data)
        require(self.read_bytes <= self.size, "Upload source grew during transmission")
        if (self.last_report is None or elapsed - self.last_report >= 5
                or self.read_bytes == self.size and data):
            print(json.dumps({"stage": "gitcode_upload_body_read", "bytes": self.read_bytes,
                              "total_bytes": self.size, "elapsed_seconds": round(elapsed, 2)}), flush=True)
            self.last_report = elapsed
        return data


class SyncError(Exception):
    """Sanitized operational failure; never include server bodies or URLs."""


def require(value, message):
    if not value:
        raise SyncError(message)


def _curl_quote(value):
    require(isinstance(value, str) and all(ord(c) >= 32 and ord(c) != 127 or c == "\t" for c in value),
            "Invalid curl configuration value")
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t") + '"'


def _curl_command(source, tls_max=None, proxy=None):
    # -q must be first: a runner/user curlrc must not add redirects, retries,
    # tracing, credential headers or a second transfer. HTTPS is not configurable.
    return ["curl", "-q", "--config", "-", "--proto", "=https", "--proto-redir", "=https",
            "--http1.1", "--globoff", "--noproxy", "" if proxy else "*", "--request", "PUT", "--upload-file", str(source.resolve()),
            "--retry", "0", "--max-redirs", "0", "--connect-timeout", "15", "--max-time", "1800",
            "--speed-limit", "32768", "--speed-time", "60", "--silent", "--show-error",
            "--output", os.devnull, "--write-out", CURL_WRITE_OUT] + (["--tls-max", tls_max] if tls_max else []) + (["--proxy", proxy] if proxy else [])


def _curl_statistics(raw):
    try:
        require(isinstance(raw, bytes) and len(raw) <= 4096, "Invalid curl statistics")
        value = parse_json(raw)
        require(isinstance(value, dict) and set(value) == {"http_code", "size_upload", "speed_upload", *CURL_TIMINGS},
                "Invalid curl statistics")
        require(isinstance(value["http_code"], str) and re.fullmatch(r"[0-9]{3}", value["http_code"]),
                "Invalid curl statistics")
        value["http_code"] = int(value["http_code"])
        require(value["http_code"] == 0 or 100 <= value["http_code"] <= 599, "Invalid curl statistics")
        require(type(value["size_upload"]) is int and 0 <= value["size_upload"] <= MAX_ASSET, "Invalid curl statistics")
        for name in ("speed_upload", *CURL_TIMINGS):
            require(type(value[name]) in (int, float) and math.isfinite(value[name]) and value[name] >= 0,
                    "Invalid curl statistics")
        return value
    except (ValueError, TypeError, OverflowError, SyncError):
        raise SyncError("Invalid curl statistics; upload outcome unknown, inspect remote state") from None


def _curl_upload(url, headers, source, size, tls_max=None, proxy=None):
    # Called only after upload() has admitted the official HTTPS ticket. Tests
    # replace only _curl_command's protocol with loopback HTTP; production has
    # no HTTP flag. Sensitive URL/headers travel only through stdin, never argv.
    config = "url = " + _curl_quote(url) + "\n"
    for name, value in {**headers, "Content-Length": str(size)}.items():
        config += "header = " + _curl_quote(f"{name}: {value}" if value else f"{name};") + "\n"
    try:
        completed = subprocess.run(_curl_command(source, tls_max, proxy), input=config.encode("utf-8"),
                                   capture_output=True, timeout=1815, check=False)
    except (OSError, subprocess.SubprocessError):
        raise SyncError("curl upload outcome unknown; inspect remote state, do not replay blindly") from None
    stats = _curl_statistics(completed.stdout)
    # Discard all stderr and any non-whitelisted stdout, including curl's URL,
    # peer IP, response body, signed query and callback header error details.
    print(json.dumps({"stage": "gitcode_upload_transport", "transport": "curl",
                      "upload_host": urllib.parse.urlsplit(url).hostname,
                      "exit_code": completed.returncode, **stats}), flush=True)
    require(completed.returncode == 0 and 200 <= stats["http_code"] < 300 and stats["size_upload"] == size,
            "curl upload outcome unknown; inspect remote state, do not replay blindly")


def version_from_tag(tag):
    require(isinstance(tag, str) and re.fullmatch(r"v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", tag), "Expected stable vMAJOR.MINOR.PATCH tag")
    return tag[1:]


def asset_names(version):
    small = f"LanGame.Server.Manager_{version}_x64-setup.exe"
    offline = f"LanGame.Server.Manager_{version}_x64-offline-setup.exe"
    return (small, small + ".sig", offline, offline + ".sig", "SHA256SUMS", "SHA256SUMS.offline", "latest.json")


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "Duplicate JSON key")
        result[key] = value
    return result


def parse_json(raw):
    return json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique_object)


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def public_key():
    return parse_json((ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_bytes())["plugins"]["updater"]["pubkey"]


def https_url(url):
    p = urllib.parse.urlsplit(url)
    require(p.scheme == "https" and p.hostname and not p.username and not p.password
            and p.port in (None, 443) and not p.fragment and "\\" not in url
            and not any(c.isspace() for c in url), "Invalid HTTPS address")
    return p


def public_url(url, provider):
    p = https_url(url)
    hosts = {"github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"}
    allowed = p.hostname in hosts if provider == "github" else (
        p.hostname in {"gitcode.com", "api.gitcode.com", "raw.gitcode.com"}
        or p.hostname.endswith((".gitcode.com", ".myhuaweicloud.com")))
    require(allowed, "Unexpected public download origin")
    return url


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise SyncError("Authenticated API or upload redirected; request not repeated")


class PublicRedirect(urllib.request.HTTPRedirectHandler):
    def __init__(self, provider):
        self.provider = provider

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        public_url(newurl, self.provider)
        require(not req.has_header("Authorization") and not req.has_header("Private-token"), "Credential on public download")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def provider_opener(provider, redirect, tls_max=None, proxy=None):
    # GitCode uses direct connections unless an explicit local relay is selected.
    # Preserve the existing GitHub route: direct mainland downloads can stall.
    handlers = [urllib.request.ProxyHandler({"https": proxy} if proxy else {})] if provider == "gitcode" else []
    if provider == "gitcode" and tls_max == "1.2":
        context = ssl.create_default_context()
        context.maximum_version = ssl.TLSVersion.TLSv1_2
        handlers.append(urllib.request.HTTPSHandler(context=context))
    return urllib.request.build_opener(*handlers, redirect)


def _transient_read_error(error):
    if isinstance(error, urllib.error.HTTPError):
        return error.code in (408, 500, 502, 503, 504) and not (error.headers or {}).get("Retry-After")
    if isinstance(error, urllib.error.URLError):
        error = error.reason
    if isinstance(error, socket.gaierror):
        return error.errno == socket.EAI_AGAIN
    return isinstance(error, (TimeoutError, ConnectionError, ssl.SSLEOFError, http.client.IncompleteRead))


def _retry_read(read, deadline):
    """Retry a transport interruption within the original GET budget."""
    delays = iter((1, 3))
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("Read deadline expired")
        try:
            return read(remaining)
        except (OSError, http.client.IncompleteRead) as error:
            delay = next(delays, None)
            if not _transient_read_error(error) or delay is None or time.monotonic() + delay >= deadline:
                raise
            if isinstance(error, urllib.error.HTTPError):
                error.close()
            time.sleep(delay)


class Transport:
    def __init__(self, github_token="", gitcode_token=""):
        self.tokens = {"github": github_token, "gitcode": gitcode_token}
        self.gitcode_tls_max = os.environ.get("LGSM_GITCODE_TLS_MAX")
        require(self.gitcode_tls_max in (None, "1.2"), "LGSM_GITCODE_TLS_MAX must be unset or 1.2")
        self.gitcode_proxy = os.environ.get("LGSM_GITCODE_PROXY")
        if self.gitcode_proxy is not None:
            match = re.fullmatch(r"http://127\.0\.0\.1:([0-9]{1,5})", self.gitcode_proxy)
            require(match is not None and 1 <= int(match[1]) <= 65535,
                    "LGSM_GITCODE_PROXY must be an explicit http://127.0.0.1:PORT address")
        # Keep urllib as the baseline until the explicit runner comparison is
        # complete; selecting curl changes no global/user proxy configuration.
        self.upload_transport = os.environ.get("LGSM_GITCODE_UPLOAD_TRANSPORT", "urllib")
        require(self.upload_transport in ("urllib", "curl"), "Upload transport must be urllib or curl")

    def api(self, provider, method, suffix, payload=None, missing_ok=False, timeout=60):
        base = GH_API if provider == "github" else GC_API
        require(suffix.startswith("/") and not suffix.startswith("//"), "Invalid API path")
        headers = {"Accept": "application/json", "User-Agent": "LGSM-release-mirror"}
        token = self.tokens[provider]
        if token:
            headers["Authorization"] = "Bearer " + token
        data = None if payload is None else json.dumps(payload).encode()
        if data is not None:
            headers["Content-Type"] = "application/json"

        def request_once(seconds):
            req = urllib.request.Request(base + suffix, data=data, headers=headers, method=method)
            opener = provider_opener(provider, NoRedirect(), self.gitcode_tls_max, self.gitcode_proxy)
            with opener.open(req, timeout=seconds) as response:
                limit = 2 * 1024 * 1024
                length = response.headers.get("Content-Length")
                expected = int(length) if isinstance(length, str) else None
                require(expected is None or 0 <= expected <= limit, "Invalid API response size")
                raw = response.read(limit + 1)
                require(len(raw) <= limit, "API response exceeds limit")
                if expected is not None and len(raw) < expected:
                    raise http.client.IncompleteRead(b"", expected - len(raw))
                return raw

        try:
            if method == "GET":
                raw = _retry_read(request_once, time.monotonic() + timeout)
            else:
                raw = request_once(timeout)
            return parse_json(raw)
        except urllib.error.HTTPError as error:
            error.close()
            if missing_ok and error.code == 404:
                return None
            raise SyncError(f"{provider} {method} API returned HTTP {error.code}; inspect before repeating writes") from None
        except (OSError, http.client.IncompleteRead, ValueError):
            if method == "GET":
                raise SyncError(f"{provider} GET API failed") from None
            raise SyncError(f"{provider} {method} API failed; write outcome may be unknown") from None

    def download(self, url, destination, size, digest, provider):
        public_url(url, provider)
        require(0 < size <= MAX_ASSET and re.fullmatch(r"[a-f0-9]{64}", digest), "Invalid download identity")
        if destination.exists():
            require(destination.is_file() and destination.stat().st_size == size and file_hash(destination) == digest,
                    "Existing local artifact conflicts with frozen release")
            return
        partial = destination.with_name(destination.name + ".partial")
        require(not partial.exists(), "Unfinished local download exists; inspect it first")
        deadline = time.monotonic() + 1800

        def fetch(seconds):
            output.seek(0)
            output.truncate()
            req = urllib.request.Request(url, headers={"User-Agent": "LGSM-release-mirror"})
            opener = provider_opener(provider, PublicRedirect(provider), self.gitcode_tls_max, self.gitcode_proxy)
            with opener.open(req, timeout=min(60, seconds)) as response:
                require(response.status == 200, "Expected complete public artifact response")
                received = 0
                while chunk := response.read(1024 * 1024):
                    received += len(chunk)
                    require(received <= size and time.monotonic() < deadline, "Download exceeded size or time budget")
                    output.write(chunk)
                if received < size:
                    raise http.client.IncompleteRead(b"", size - received)

        output = partial.open("xb")
        try:
            with output:
                _retry_read(fetch, deadline)
            require(file_hash(partial) == digest, "Public artifact SHA-256 mismatch")
            partial.rename(destination)
        except BaseException:
            partial.unlink(missing_ok=True)
            raise

    def upload(self, ticket, source):
        p = https_url(ticket.get("url", ""))
        require(p.hostname.endswith((".myhuaweicloud.com", ".gitcode.com")), "Unexpected signed upload origin")
        headers = ticket.get("headers")
        require(isinstance(headers, dict) and headers and all(isinstance(k, str) and isinstance(v, str)
                and re.fullmatch(r"[!#$%&'*+.^_`|~0-9A-Za-z-]+", k)
                and all(ord(c) >= 32 and ord(c) != 127 or c == "\t" for c in v)
                for k, v in headers.items()), "Invalid upload headers")
        require(len({k.lower() for k in headers}) == len(headers), "Duplicate upload header")
        require(not any(k.lower() in {"authorization", "private-token", "proxy-authorization", "cookie",
                                     "host", "content-length", "transfer-encoding"} for k in headers),
                "Unexpected credential, routing or framing upload header")
        # Signed URL/OBS callback headers are never logged or persisted. This is
        # the documented large-file PUT, not the 20 MB repository upload API.
        with source.open("rb") as stream:
            size = os.fstat(stream.fileno()).st_size
            require(0 < size <= MAX_ASSET, "Invalid upload file size")
            if self.upload_transport == "curl":
                _curl_upload(ticket["url"], headers, source, size, self.gitcode_tls_max, self.gitcode_proxy)
                return
            body = UploadBody(stream, size)
            # Fixed Content-Length still sends an ordinary PUT, without chunked
            # transfer framing. Large bounded reads avoid http.client's default
            # 8 KiB file writes on the high-latency cross-region upload path.
            chunks = iter(lambda: body.read(1024 * 1024), b"")
            request = urllib.request.Request(ticket["url"], data=chunks, method="PUT",
                headers={**headers, "Content-Length": str(size)})
            try:
                # urllib's timeout bounds a blocked socket operation, not the
                # entire upload. SSL sendall may use all 60 seconds for one
                # write even while bytes progress; this is not an idle timer.
                with provider_opener("gitcode", NoRedirect(), self.gitcode_tls_max, self.gitcode_proxy).open(request, timeout=UPLOAD_WRITE_TIMEOUT) as response:
                    require(response.status in (200, 201, 204), "Upload returned an unexpected status")
            except (urllib.error.URLError, TimeoutError, OSError):
                raise SyncError("GitCode upload outcome unknown; next run must inspect the release, not replay blindly") from None


def freeze_release(release, tag, release_id):
    version = version_from_tag(tag)
    require(release.get("id") == release_id and release.get("tag_name") == tag
            and release.get("draft") is False and release.get("prerelease") is False,
            "GitHub release identity/state mismatch")
    assets = release.get("assets", [])
    expected = asset_names(version)
    require(len(assets) == 7 and {a.get("name") for a in assets} == set(expected), "Expected exactly seven canonical release assets")
    frozen = {}
    for asset in assets:
        name = asset["name"]
        require(type(asset.get("id")) is int and asset["id"] > 0 and type(asset.get("size")) is int
                and 0 < asset["size"] <= MAX_ASSET and asset.get("state") == "uploaded", "Invalid GitHub asset identity")
        digest = asset.get("digest", "")
        require(isinstance(digest, str) and re.fullmatch(r"sha256:[a-f0-9]{64}", digest), "GitHub asset must supply SHA-256 digest")
        if not name.endswith(".exe"):
            require(asset["size"] <= (256 * 1024 if name == "latest.json" else 16 * 1024), "Release metadata exceeds size limit")
        elif name == expected[0]:
            require(asset["size"] <= MAX_SMALL_INSTALLER, "Online installer exceeds the client 256 MiB limit")
        url = f"https://github.com/{GITHUB_REPO}/releases/download/{tag}/{name}"
        require(asset.get("browser_download_url") == url, "Unexpected GitHub release asset URL")
        frozen[name] = {"id": asset["id"], "size": asset["size"], "sha256": digest[7:], "url": url}
    require(len({a["id"] for a in frozen.values()}) == 7, "Duplicate GitHub asset ID")
    return frozen


def checksums(path, expected, assets):
    found = {}
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        match = re.fullmatch(r"([a-f0-9]{64})  ([A-Za-z0-9._-]+)", line)
        require(match is not None and match[2] not in found, "Invalid or duplicated checksum entry")
        found[match[2]] = match[1]
    require(set(found) == set(expected), "Checksum inventory does not match canonical artifacts")
    require(all(found[n] == assets[n]["sha256"] for n in found), "Checksum differs from frozen GitHub digest")


def verify_signature(directory, name, version, node_command):
    result = subprocess.run([*node_command, str(ROOT / "scripts/verify_desktop_update_signature.cjs"),
        "--config", str(ROOT / "apps/desktop/src-tauri/tauri.conf.json"), "--installer", str(directory / name),
        "--signature", str(directory / (name + ".sig")), "--version", version], capture_output=True, text=True, timeout=180)
    require(result.returncode == 0, "Cryptographic installer/signature/trusted-version verification failed")
    reports = [parse_json(line.encode()) for line in result.stdout.splitlines() if line.startswith("{")]
    require(len(reports) == 1 and reports[0].get("verified") is True
            and reports[0].get("signedVersionVerified") is True and reports[0].get("version") == version
            and reports[0].get("installerSHA256") == file_hash(directory / name), "Signature verifier receipt does not bind this artifact/version")


def verify_payloads(directory, version, assets, node_command):
    names = asset_names(version)
    checksums(directory / "SHA256SUMS", (names[0], names[1], "latest.json"), assets)
    checksums(directory / "SHA256SUMS.offline", names[2:4], assets)
    manifest = parse_json((directory / "latest.json").read_bytes())
    require(manifest.get("version") == version and set(manifest.get("platforms", {})) == {"windows-x86_64"}, "Manifest version/platform mismatch")
    platform = manifest["platforms"]["windows-x86_64"]
    require(set(platform) == {"url", "signature"} and platform["url"] == assets[names[0]]["url"]
            and platform["signature"] == (directory / names[1]).read_text(encoding="utf-8-sig").strip(), "Manifest download or signature mismatch")
    for name in (names[0], names[2]):
        verify_signature(directory, name, version, node_command)
    return manifest


def gitcode_assets(release, tag):
    require(release.get("tag_name") == tag and release.get("release_status") in ("pre", "latest"), "Unexpected GitCode release identity/state")
    result = {}
    for asset in release.get("assets", []):
        name = asset.get("name")
        # GitCode also includes generated source archives; they are not uploaded
        # desktop assets and are never advertised by our pointer.
        if name not in asset_names(version_from_tag(tag)):
            require(isinstance(name, str) and name.endswith((".zip", ".tar", ".tar.gz", ".tar.bz2")), "Unexpected GitCode attachment")
            continue
        require(name not in result, "Duplicate GitCode attachment")
        # Presence comes from the authenticated release response. The documented
        # attachment-download API is our stable anonymous validation entry; do
        # not advertise an unverified browser URL or an expiring OBS address.
        result[name] = f"{GC_API}/releases/{tag}/attach_files/{name}/download"
    return result


def pointer_content(response):
    if response is None:
        return None
    require(response.get("type") == "file" and response.get("encoding") == "base64"
            and response.get("path") == POINTER and re.fullmatch(r"[a-f0-9]{40}", response.get("sha", "")), "Invalid existing pointer identity")
    raw = base64.b64decode(response["content"].replace("\n", ""), validate=True)
    require(len(raw) <= 256 * 1024, "Pointer exceeds limit")
    return parse_json(raw)


def wait_for_attachment(client, path, tag, name):
    """OBS callback registration may lag a successful PUT. Only GET is repeated."""
    deadline = time.monotonic() + 30
    for delay in (0, 2, 4, 8, 8, 8):
        if delay:
            time.sleep(min(delay, max(0, deadline - time.monotonic())))
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        release = client.api("gitcode", "GET", path, timeout=min(8, remaining))
        if name in gitcode_assets(release, tag):
            return release
    raise SyncError("Uploaded attachment registration did not appear within 30 seconds; PUT was not repeated")


def publish_pointer(client, pointer):
    path = "/contents/" + POINTER
    previous = client.api("gitcode", "GET", path + "?ref=main", missing_ok=True)
    old = pointer_content(previous)
    if old == pointer:
        return "unchanged"
    if old:
        require(old.get("schema_version") == 1 and old.get("github", {}).get("repository") == GITHUB_REPO, "Unrecognized existing publication pointer")
        old_version = tuple(map(int, version_from_tag("v" + old["version"]).split(".")))
        new_version = tuple(map(int, pointer["version"].split(".")))
        require(old_version < new_version, "Refusing pointer downgrade or conflicting same-version publication")
    payload = {"branch": "main", "content": base64.b64encode((json.dumps(pointer, ensure_ascii=False, indent=2) + "\n").encode()).decode(),
               "message": "Publish verified desktop release " + pointer["github"]["tag"]}
    if previous:
        payload["sha"] = previous["sha"]
    client.api("gitcode", "PUT" if previous else "POST", path, payload)
    require(pointer_content(client.api("gitcode", "GET", path + "?ref=main")) == pointer, "Published pointer readback differs; do not overwrite")
    return "published"


def synchronize(client, tag, release_id, directory, node_command, execute=False):
    version = version_from_tag(tag)
    if release_id is None:
        release_id = client.api("github", "GET", "/releases/tags/" + tag)["id"]
    require(type(release_id) is int and release_id > 0, "Expected positive GitHub release ID")
    release = client.api("github", "GET", f"/releases/{release_id}")
    frozen = freeze_release(release, tag, release_id)
    directory.mkdir(parents=True, exist_ok=True)
    for name, asset in frozen.items():
        client.download(asset["url"], directory / name, asset["size"], asset["sha256"], "github")
    manifest = verify_payloads(directory, version, frozen, node_command)
    require(freeze_release(client.api("github", "GET", f"/releases/{release_id}"), tag, release_id) == frozen, "GitHub release assets changed during verification")
    print(json.dumps({"stage": "github_verified", "release_id": release_id, "tag": tag, "assets": 7}), flush=True)
    if not execute:
        return {"version": version, "release_id": release_id, "verified_assets": 7, "published": False}
    remote_path = "/releases/tags/" + tag
    remote = client.api("gitcode", "GET", remote_path, missing_ok=True)
    marker = f"GitHub source: https://github.com/{GITHUB_REPO}/releases/tag/{tag}\nGitHub release ID: {release_id}"
    if remote is None:
        remote = client.api("gitcode", "POST", "/releases", {"tag_name": tag, "name": tag,
            "body": marker, "target_commitish": "main", "release_status": "pre"})
    require(marker in remote.get("body", ""), "GitCode release belongs to a different source identity")
    print(json.dumps({"stage": "gitcode_release_ready", "tag": tag}), flush=True)
    verified = directory / "gitcode-verified"
    verified.mkdir(exist_ok=True)
    verified_urls = {}
    # Exercise callback registration and anonymous verification with the tiny
    # signed metadata first. Pointer contents keep their canonical order below.
    for name in sorted(asset_names(version), key=lambda name: (frozen[name]["size"], name)):
        remote = client.api("gitcode", "GET", remote_path)
        existing = gitcode_assets(remote, tag)
        if name not in existing:
            require(remote["release_status"] == "pre", "Published GitCode release is incomplete; refuse mutation")
            print(json.dumps({"stage": "gitcode_upload_ticket", "name": name}), flush=True)
            ticket = client.api("gitcode", "GET", f"/releases/{tag}/upload_url?" + urllib.parse.urlencode({"file_name": name}))
            started = time.monotonic()
            print(json.dumps({"stage": "gitcode_upload_started", "name": name, "bytes": frozen[name]["size"]}), flush=True)
            client.upload(ticket, directory / name)
            print(json.dumps({"stage": "gitcode_upload_completed", "name": name, "elapsed_seconds": round(time.monotonic() - started, 2)}), flush=True)
            # Successful PUT is not proof that the callback attached the asset.
            remote = wait_for_attachment(client, remote_path, tag, name)
            existing = gitcode_assets(remote, tag)
        asset = frozen[name]
        # Always read remote bytes, even when this run directory was reused.
        destination = verified / name
        require(not destination.exists(), "Use a new work directory to reverify remote assets")
        print(json.dumps({"stage": "gitcode_download_verification_started", "name": name}), flush=True)
        client.download(existing[name], destination, asset["size"], asset["sha256"], "gitcode")
        verified_urls[name] = existing[name]
        print(json.dumps({"stage": "gitcode_asset_verified", "name": name}), flush=True)
    verify_payloads(verified, version, frozen, node_command)
    require(freeze_release(client.api("github", "GET", f"/releases/{release_id}"), tag, release_id) == frozen, "GitHub source changed before publication")
    urls = gitcode_assets(client.api("gitcode", "GET", remote_path), tag)
    require(urls == verified_urls, "GitCode asset URLs changed after verification")
    pointer = {"schema_version": 1, "github": {"repository": GITHUB_REPO, "release_id": release_id, "tag": tag},
        "version": version, "manifest": manifest,
        "manifest_text": (directory / "latest.json").read_bytes().decode("utf-8"),
        "gitcode_url": urls[asset_names(version)[0]],
        "assets": [{"name": name, "size": frozen[name]["size"], "sha256": frozen[name]["sha256"], "url": urls[name]} for name in asset_names(version)]}
    validate_release_pointer(pointer, public_key())
    # Only this CAS write can move the domestic feed. A later status failure
    # leaves a complete verified feed and is safely resumable on a new run.
    state = publish_pointer(client, pointer)
    if remote.get("release_status") != "latest":
        client.api("gitcode", "PATCH", "/releases/" + tag, {"name": tag, "body": marker, "release_status": "latest"})
    return {"version": version, "release_id": release_id, "verified_assets": 7, "published": True, "pointer": state}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--release-id", type=int)
    parser.add_argument("--work-dir", type=Path, required=True)
    parser.add_argument("--node-command-json", default='["node"]', help="Explicit Node command prefix; use the managed guard on managed Windows hosts")
    parser.add_argument("--execute", action="store_true")
    args = parser.parse_args()
    directory = args.work_dir.resolve()
    require(not directory.is_relative_to(ROOT), "Artifact work directory must be outside the repository")
    node_command = json.loads(args.node_command_json)
    require(isinstance(node_command, list) and node_command and all(isinstance(x, str) and x for x in node_command), "Invalid Node command prefix")
    token = os.environ.get("GITCODE_RELEASE_TOKEN", "")
    require(not args.execute or token, "GITCODE_RELEASE_TOKEN is required to mirror/publish")
    require(not directory.exists(), "Each execution requires a new artifact work directory; prior evidence is preserved")
    directory.mkdir(parents=True, exist_ok=False)
    result = synchronize(Transport(os.environ.get("GITHUB_TOKEN", ""), token), args.tag, args.release_id, directory, node_command, args.execute)
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except SyncError as error:
        print("Release sync failed: " + str(error), file=sys.stderr)
        raise SystemExit(1) from None
    except (ValueError, TypeError, KeyError, OSError, http.client.IncompleteRead, subprocess.SubprocessError):
        # URLs can include signed OBS queries; never print arbitrary exceptions.
        print("Release sync failed; inspect the last completed stage and remote state before a new run.", file=sys.stderr)
        raise SystemExit(1) from None
