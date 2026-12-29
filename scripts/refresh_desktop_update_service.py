"""Refresh small static update manifests from one public GitCode release pointer.

No credentials, installer downloads, Nginx reloads, or signature verification are
performed here. The publishing pipeline verifies the signed installers before it
publishes the pointer; clients still verify the installer signature themselves.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
from dataclasses import dataclass
import hashlib
import json
import logging
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
from typing import Callable, Iterator
import uuid

if __package__:
    from .prepare_desktop_update_service import (
        bounded_read, gitcode_artifact_urls, json_bytes, read_json, regional_manifest,
    )
else:
    from prepare_desktop_update_service import (
        bounded_read, gitcode_artifact_urls, json_bytes, read_json, regional_manifest,
    )


GITCODE_REPOSITORY = "https://gitcode.com/SZSLGJCOM/LanGame-Server-Manager-Releases.git"
POINTER_PATH = "updates/server-manager/release.json"
COMMIT_CACHE = ".gitcode-main"
GITHUB_REPOSITORY = "SZSLGJCOM/LanGame-Server-Manager"
MAX_POINTER_BYTES = 256 * 1024
HEX_SHA256 = re.compile(r"[0-9a-f]{64}\Z")


@dataclass(frozen=True)
class ValidatedRelease:
    version: str
    identity: str
    pointer: bytes
    global_manifest: bytes
    cn_manifest: bytes


def release_asset_names(version: str) -> set[str]:
    small = f"LanGame.Server.Manager_{version}_x64-setup.exe"
    offline = f"LanGame.Server.Manager_{version}_x64-offline-setup.exe"
    return {small, small + ".sig", offline, offline + ".sig",
            "latest.json", "SHA256SUMS", "SHA256SUMS.offline"}


def validate_release_pointer(pointer: dict, public_key: str) -> ValidatedRelease:
    """Shared producer/consumer schema. Checks records, not remote installer bytes.

    Call this in the mirror publisher immediately before committing release.json.
    All assets must already have passed download/hash/Minisign verification there.
    """
    fields = {"schema_version", "github", "version", "manifest", "manifest_text", "gitcode_url", "assets"}
    if not isinstance(pointer, dict) or set(pointer) != fields or type(pointer["schema_version"]) is not int:
        raise ValueError("release pointer must contain exactly the schema-version-1 fields")
    if pointer["schema_version"] != 1:
        raise ValueError("unsupported release pointer schema")
    version = pointer["version"]
    if not isinstance(version, str) or len(version) > 32:
        raise ValueError("release pointer version must be a bounded stable version")
    manifest = pointer["manifest"]
    if not isinstance(manifest, dict) or manifest.get("version") != version:
        raise ValueError("release pointer and manifest versions must match")
    # Reuses the exact HTTPS origin/repository/version/name allowlist and the
    # public-key-ID/Minisign-format validation from offline preparation.
    cn = regional_manifest(manifest, pointer["gitcode_url"], public_key)
    github = pointer["github"]
    if (not isinstance(github, dict) or set(github) != {"repository", "release_id", "tag"}
            or github["repository"] != GITHUB_REPOSITORY or github["tag"] != f"v{version}"
            or type(github["release_id"]) is not int or github["release_id"] <= 0):
        raise ValueError("release pointer GitHub repository, release ID and tag must match")
    text = pointer["manifest_text"]
    if not isinstance(text, str) or text.startswith("\ufeff"):
        raise ValueError("manifest_text must be the original UTF-8 JSON without BOM")
    raw_manifest = text.encode("utf-8")
    if len(raw_manifest) > MAX_POINTER_BYTES or read_json(raw_manifest) != manifest:
        raise ValueError("manifest_text must decode to exactly the manifest object")
    assets = pointer["assets"]
    expected_names = release_asset_names(version)
    if not isinstance(assets, list) or len(assets) != len(expected_names):
        raise ValueError("release pointer must describe all seven release assets")
    indexed = {}
    for asset in assets:
        if not isinstance(asset, dict) or set(asset) != {"name", "size", "sha256", "url"}:
            raise ValueError("asset records require exactly name, size, sha256 and url")
        name, size, sha256 = asset["name"], asset["size"], asset["sha256"]
        if not isinstance(name, str) or name not in expected_names or name in indexed:
            raise ValueError("asset names must be unique members of the seven-file release")
        if type(size) is not int or not 0 < size <= 2 * 1024 * 1024 * 1024:
            raise ValueError("asset size must be a positive GitHub release asset byte count")
        if not isinstance(sha256, str) or not HEX_SHA256.fullmatch(sha256):
            raise ValueError("asset sha256 must be lowercase hexadecimal")
        if asset["url"] not in gitcode_artifact_urls(version, name):
            raise ValueError("asset URL must use the official fixed-version GitCode release path")
        indexed[name] = asset
    latest = indexed["latest.json"]
    if latest["size"] != len(raw_manifest) or latest["sha256"] != hashlib.sha256(raw_manifest).hexdigest():
        raise ValueError("manifest_text must match the latest.json asset size and SHA-256")
    small = indexed[f"LanGame.Server.Manager_{version}_x64-setup.exe"]
    if pointer["gitcode_url"] != small["url"]:
        raise ValueError("gitcode_url must identify the verified small installer asset")
    canonical = dict(pointer)
    canonical["assets"] = [indexed[name] for name in sorted(indexed)]
    encoded = json.dumps(canonical, sort_keys=True, ensure_ascii=False, separators=(",", ":"),
                         allow_nan=False).encode("utf-8")
    if len(encoded) > MAX_POINTER_BYTES:
        raise ValueError("release pointer exceeds 256 KiB")
    return ValidatedRelease(version, hashlib.sha256(encoded).hexdigest(), encoded + b"\n",
                            raw_manifest, json_bytes(cn))


def commit_record(commit: str, release: ValidatedRelease) -> bytes:
    return f"{commit} {release.identity}\n".encode("ascii")


def cached_commit(root: Path, commit: str, current: ValidatedRelease) -> bool:
    path = root / COMMIT_CACHE
    expected = commit_record(commit, current)
    try:
        if path.is_file() and not path.is_symlink():
            return bounded_read(path, len(expected)) == expected
    except (OSError, ValueError):
        pass  # An unavailable or malformed cache just costs one fetch.
    return False


def remember_commit(root: Path, commit: str, release: ValidatedRelease) -> None:
    try:
        with tempfile.TemporaryDirectory(dir=root) as stage:
            marker = Path(stage) / COMMIT_CACHE
            marker.write_bytes(commit_record(commit, release))
            marker.replace(root / COMMIT_CACHE)
    except OSError as error:
        logging.warning("Release %s is active, but caching the GitCode commit failed: %s", release.version, error)


def fetch_pointer(state_root: Path, current: ValidatedRelease | None) -> tuple[str, bytes | None]:
    """Read the published blob over HTTPS Git, independent of the shared anonymous REST quota."""
    deadline = time.monotonic() + 40
    with tempfile.TemporaryDirectory(prefix="lgsm-metadata-") as work:
        env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT") if key in os.environ}
        env.update(HOME=work, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                   GIT_TERMINAL_PROMPT="0", GIT_ALLOW_PROTOCOL="https")

        def git(*args: str) -> bytes:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("GitCode metadata deadline exceeded")
            return subprocess.run(
                ["git", "-c", "http.followRedirects=false", *args], cwd=work, env=env,
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                check=True, timeout=remaining,
            ).stdout

        head = git("ls-remote", "--exit-code", GITCODE_REPOSITORY, "refs/heads/main")
        match = re.fullmatch(rb"([0-9a-f]{40})\trefs/heads/main\n", head)
        if not match:
            raise ValueError("expected exactly one GitCode main commit")
        commit = match[1].decode("ascii")
        if current and cached_commit(state_root, commit, current):
            return commit, None

        # The same repository hosts large game artwork. Fetch only trees and
        # materialize the release blob on demand, without a working tree.
        git("clone", "--quiet", "--bare", "--template=", "--no-tags", "--single-branch",
            "--branch=main", "--depth=1", "--filter=blob:none", GITCODE_REPOSITORY, "mirror")
        if git("-C", "mirror", "rev-parse", "refs/heads/main").strip() != match[1]:
            raise ValueError("GitCode main moved during refresh")
        obj = f"{commit}:{POINTER_PATH}"
        size = int(git("-C", "mirror", "cat-file", "-s", obj))
        if not 0 < size <= MAX_POINTER_BYTES:
            raise ValueError("GitCode release pointer must be 1..256 KiB")
        raw = git("-C", "mirror", "cat-file", "blob", obj)
        if len(raw) != size:
            raise ValueError("incomplete GitCode release pointer")
        return commit, raw


@contextmanager
def refresh_lock(root: Path) -> Iterator[None]:
    lock_path = root / ".refresh.lock"
    if lock_path.is_symlink():
        raise ValueError("refresh lock cannot be a symlink")
    flags = os.O_RDWR | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0)
    with os.fdopen(os.open(lock_path, flags, 0o644), "r+b") as lock:
        if os.name == "nt":  # Enables the same filesystem tests on Windows.
            import msvcrt
            if os.fstat(lock.fileno()).st_size == 0:
                lock.write(b"0"); lock.flush()
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def revision_files(release: ValidatedRelease) -> dict[str, bytes]:
    return {"release.json": release.pointer, "latest-global.json": release.global_manifest,
            "latest-cn.json": release.cn_manifest}


def verify_revision(directory: Path, release: ValidatedRelease) -> None:
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("revision must be a real directory")
    for name, expected in revision_files(release).items():
        path = directory / name
        if path.is_symlink() or bounded_read(path, MAX_POINTER_BYTES + 1) != expected:
            raise ValueError("existing revision differs from its verified release pointer")


def current_release(root: Path, public_key: str) -> ValidatedRelease | None:
    current = root / "current"
    if not current.is_symlink():
        if current.exists():
            raise ValueError("current must be an owned relative symlink, not a directory/file")
        return None
    target = os.readlink(current).replace("\\", "/")
    if not re.fullmatch(r"revisions/[0-9]+\.[0-9]+\.[0-9]+-[0-9a-f]{64}", target):
        raise ValueError("current symlink points outside the immutable release layout")
    directory = root / target
    if directory.is_symlink() or not directory.resolve().is_relative_to(root / "revisions"):
        raise ValueError("current revision escapes the state directory")
    pointer_path = directory / "release.json"
    if pointer_path.is_symlink():
        raise ValueError("saved release pointer cannot be a symlink")
    release = validate_release_pointer(read_json(bounded_read(pointer_path, MAX_POINTER_BYTES + 1)), public_key)
    if directory.name != f"{release.version}-{release.identity}":
        raise ValueError("current directory identity does not match its saved pointer")
    verify_revision(directory, release)
    return release


def publish_release(root: Path, release: ValidatedRelease) -> None:
    revisions = root / "revisions"
    if revisions.is_symlink():
        raise ValueError("revisions directory cannot be a symlink")
    revisions.mkdir(exist_ok=True)
    name = f"{release.version}-{release.identity}"
    destination = revisions / name
    stage = revisions / (".prepare-" + uuid.uuid4().hex)
    link = root / (".current-" + uuid.uuid4().hex)
    created: list[Path] = []
    try:
        if destination.exists():
            verify_revision(destination, release)
        else:
            stage.mkdir()
            for filename, data in revision_files(release).items():
                path = stage / filename
                with path.open("xb") as output:
                    created.append(path)
                    output.write(data)
                    output.flush()
                    os.fsync(output.fileno())
            stage.rename(destination)
            created.clear()
        os.symlink(f"revisions/{name}", link, target_is_directory=True)
        os.replace(link, root / "current")
    finally:
        if link.is_symlink():
            link.unlink()
        for path in reversed(created):
            path.unlink(missing_ok=True)
        if stage.exists():
            stage.rmdir()


def refresh_once(state_root: Path, public_key: str,
                 fetch: Callable[[], bytes] | None = None) -> dict:
    if state_root.is_symlink():
        raise ValueError("state directory cannot be a symlink")
    root = state_root.resolve()
    root.mkdir(parents=True, exist_ok=True)
    with refresh_lock(root):
        current = current_release(root, public_key)
        if fetch is None:
            commit, raw = fetch_pointer(root, current)
            if raw is None:
                return {"status": "unchanged", "version": current.version, "identity": current.identity}
        else:
            commit, raw = None, fetch()
        if len(raw) > MAX_POINTER_BYTES:
            raise ValueError("release pointer exceeds 256 KiB")
        release = validate_release_pointer(read_json(raw), public_key)
        if current is not None:
            old = tuple(int(part) for part in current.version.split("."))
            new = tuple(int(part) for part in release.version.split("."))
            if new < old:
                raise ValueError("refusing a release version downgrade")
            if new == old and current.identity != release.identity:
                raise ValueError("same version has a different release identity")
        changed = current is None or current.identity != release.identity
        if changed:
            publish_release(root, release)
        if commit:
            # Only a fully verified, active revision may satisfy a future poll.
            remember_commit(root, commit, release)
        return {"status": "published" if changed else "unchanged",
                "version": release.version, "identity": release.identity}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state-dir", type=Path, default=Path("/var/lib/langame/desktop-updates"))
    parser.add_argument("--public-key-file", type=Path, required=True,
                        help="root-owned copy of the application's public updater key (never a private key)")
    args = parser.parse_args()
    try:
        public_key = bounded_read(args.public_key_file, 16384).decode("utf-8-sig").strip()
        result = refresh_once(args.state_dir, public_key)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        parser.exit(1, f"update metadata refresh failed; current retained: {error}\n")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
