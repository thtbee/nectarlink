#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Copies a published version to the second place, https://downloads.nectarlink.org,
which the apps ask first, with GitHub behind it, and up to 0.1.8 when GitHub doesn't give
a feed or a file (desktop/update/src/own_place.rs, AppUpdater.kt):

    v<version>/<file name>          every file the signed feed names
    v<version>/SHA256SUMS.txt       the release's own list, for people and install.sh
    channels/<channel>.sig.json     the signed feed, once all of them are there
    install.sh                      the newest release's, at an address that stays

It's a Cloudflare R2 bucket, written over its S3 API with `aws`.

    second-place.py <feed.sig.json> [--files <folder>]

The feed says which version and files; each is checked against its SHA-256 before it
goes up. Files that aren't in the folder come from the release on GitHub (`gh`, with
GH_TOKEN and GITHUB_REPOSITORY). One that's there already isn't sent again, so
running it twice costs little.

Afterwards the versions nobody needs any more go: what stays are the newest two
releases, the newest two nightlies and whatever a feed there names. Only folders named
exactly like our versions are ever looked at.

R2_ENDPOINT, R2_KEY_ID and R2_SECRET come from the feed-signing environment. With none
of them set it says so and does nothing; with only some it fails.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

BUCKET = "nectarlink-downloads"
SUMS = "SHA256SUMS.txt"
INSTALLER = "install.sh"
SECRETS = ("R2_ENDPOINT", "R2_KEY_ID", "R2_SECRET")
VERSION = re.compile(r"([0-9]+)\.([0-9]+)\.([0-9]+)(?:-nightly\.([0-9]+))?")
NAME = re.compile(r"[A-Za-z0-9._-]{1,128}")
KEEP = 2  # of each: releases and nightlies

# A version's files never change. A feed does, and GitHub's is cached for as long.
FILE_CACHE = "public, max-age=31536000, immutable"
FEED_CACHE = "public, max-age=300"
TYPES = {
    ".exe": "application/vnd.microsoft.portable-executable",
    ".apk": "application/vnd.android.package-archive",
    ".dmg": "application/x-apple-diskimage",
    ".deb": "application/vnd.debian.binary-package",
    ".rpm": "application/x-rpm",
    ".gz": "application/gzip",
    ".xz": "application/x-xz",
    ".sh": "text/x-shellscript",
    ".txt": "text/plain; charset=utf-8",
}


class Failed(Exception):
    pass


def parts(version: str) -> tuple[int, int, int, int] | None:
    """What a published version sorts by among its kind; None for anything else."""
    match = VERSION.fullmatch(version)
    return tuple(int(n or 0) for n in match.groups()) if match else None


def read_feed(text: str) -> dict:
    """The feed inside a signed one, as far as it's used here."""
    feed = json.loads(json.loads(text)["feed"])
    channel, version = feed["channel"], feed["version"]
    if channel not in ("stable", "nightly") or not parts(version) or ("-nightly." in version) != (channel == "nightly"):
        raise Failed(f"{version!r} isn't a build for the channel {channel!r}")
    if not feed["files"]:
        raise Failed("the feed names no files")
    for file in feed["files"]:
        if not NAME.fullmatch(file["name"]) or ".." in file["name"] or not re.fullmatch(r"[0-9a-f]{64}", file["sha256"]):
            raise Failed(f"the feed names a file that isn't one of ours: {file['name']!r}")
    return feed


def check_sums(text: str, files: list[dict]) -> None:
    """Stops when the release's list of SHA-256 sums isn't the feed's."""
    listed = {}
    for line in text.splitlines():
        digest, _, name = line.partition(" ")
        listed[name.strip().removeprefix("*")] = digest
    for file in files:
        if listed.get(file["name"]) != file["sha256"]:
            raise Failed(f"{SUMS} doesn't say what the feed does about {file['name']}")


def outdated(there: list[str], named: set[str]) -> list[str]:
    """Which of the versions there may go: not the newest of each kind, nor one a feed names."""
    versions = [v for v in there if parts(v)]
    stay = set(named)
    for nightly in (False, True):
        kind = sorted((v for v in versions if ("-nightly." in v) == nightly), key=parts, reverse=True)
        stay.update(kind[:KEEP])
    return [v for v in versions if v not in stay]


class Bucket:
    def __init__(self, endpoint: str, key: str, secret: str) -> None:
        if not endpoint.startswith("https://"):
            raise Failed("R2_ENDPOINT isn't an https:// address")
        self.endpoint = endpoint
        # Nothing of the runner's own settings, and the checksums newer versions of
        # `aws` add by themselves, which R2 doesn't know all of.
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("AWS_") and k not in SECRETS} | {
            "AWS_ACCESS_KEY_ID": key,
            "AWS_SECRET_ACCESS_KEY": secret,
            "AWS_DEFAULT_REGION": "auto",
            "AWS_EC2_METADATA_DISABLED": "true",
            "AWS_REQUEST_CHECKSUM_CALCULATION": "WHEN_REQUIRED",
            "AWS_RESPONSE_CHECKSUM_VALIDATION": "WHEN_REQUIRED",
        }

    def aws(self, *args: str) -> subprocess.CompletedProcess:
        return subprocess.run(
            ["aws", "--endpoint-url", self.endpoint, *args], env=self.env, capture_output=True, text=True, encoding="utf-8"
        )

    def run(self, *args: str) -> str:
        done = self.aws(*args)
        if done.returncode:
            raise Failed(f"aws {' '.join(args[:2])}: {done.stderr.strip()}")
        return done.stdout

    def head(self, key: str) -> dict | None:
        """What's there under `key`, None when nothing is."""
        done = self.aws("s3api", "head-object", "--bucket", BUCKET, "--key", key)
        if done.returncode == 0:
            return json.loads(done.stdout)
        if "(404)" in done.stderr:
            return None
        raise Failed(f"aws s3api head-object {key}: {done.stderr.strip()}")

    def put(self, file: Path, key: str, kind: str, cache: str, sha256: str) -> None:
        self.run(
            "s3", "cp", "--only-show-errors", str(file), f"s3://{BUCKET}/{key}",
            "--content-type", kind, "--cache-control", cache, "--metadata", f"sha256={sha256}",
        )  # fmt: skip

    def copy(self, key: str, to: str, kind: str, cache: str, sha256: str) -> None:
        self.run(
            "s3", "cp", "--only-show-errors", f"s3://{BUCKET}/{key}", f"s3://{BUCKET}/{to}", "--metadata-directive", "REPLACE",
            "--content-type", kind, "--cache-control", cache, "--metadata", f"sha256={sha256}",
        )  # fmt: skip

    def text(self, key: str) -> str:
        with tempfile.TemporaryDirectory() as folder:
            to = Path(folder) / "file"
            self.run("s3", "cp", "--only-show-errors", f"s3://{BUCKET}/{key}", str(to))
            return to.read_text(encoding="utf-8")

    def versions(self) -> list[str]:
        """The versions there: folders named exactly `v<version>/`."""
        out = self.run("s3api", "list-objects-v2", "--bucket", BUCKET, "--prefix", "v", "--delimiter", "/")
        prefixes = [entry["Prefix"] for entry in (json.loads(out or "{}").get("CommonPrefixes") or [])]
        return [p[1:-1] for p in prefixes if p.startswith("v") and p.endswith("/") and parts(p[1:-1])]

    def remove(self, version: str) -> None:
        assert parts(version)
        self.run("s3", "rm", "--only-show-errors", "--recursive", f"s3://{BUCKET}/v{version}/")


def sha256(file: Path) -> str:
    with file.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def from_github(version: str, name: str, folder: Path) -> Path:
    done = subprocess.run(
        ["gh", "release", "download", f"v{version}", "--repo", os.environ["GITHUB_REPOSITORY"],
         "--pattern", name, "--dir", str(folder), "--clobber"],
        capture_output=True, text=True,
    )  # fmt: skip
    if done.returncode:
        raise Failed(f"can't get {name} from the release: {done.stderr.strip()}")
    return folder / name


def publish(bucket: Bucket, signed: Path, files: Path | None) -> None:
    feed = read_feed(signed.read_text(encoding="utf-8"))
    version, channel = feed["version"], feed["channel"]
    with tempfile.TemporaryDirectory() as folder:
        for file in feed["files"]:
            name, expected = file["name"], file["sha256"]
            key = f"v{version}/{name}"
            there = bucket.head(key)
            if there:
                if there.get("Metadata", {}).get("sha256") != expected:
                    raise Failed(f"{key} is there already, and isn't the file the feed names")
                print(f"{key} is there already")
                continue
            local = files / name if files and (files / name).is_file() else from_github(version, name, Path(folder))
            if sha256(local) != expected:
                raise Failed(f"{name} isn't the file the feed names (SHA-256)")
            size = local.stat().st_size
            bucket.put(local, key, TYPES.get(local.suffix, "application/octet-stream"), FILE_CACHE, expected)
            if (bucket.head(key) or {}).get("ContentLength") != size:
                raise Failed(f"{key} didn't arrive whole")
            print(f"{key}: {size} bytes")
            if local.parent == Path(folder):
                local.unlink()
        # One that's there was checked when it went up, and the files it lists never change.
        key = f"v{version}/{SUMS}"
        if not bucket.head(key):
            local = files / SUMS if files and (files / SUMS).is_file() else from_github(version, SUMS, Path(folder))
            check_sums(local.read_text(encoding="utf-8"), feed["files"])
            bucket.put(local, key, TYPES[".txt"], FILE_CACHE, sha256(local))
            print(key)
    for file in feed["files"]:
        if channel == "stable" and file["name"] == INSTALLER:
            bucket.copy(f"v{version}/{INSTALLER}", INSTALLER, TYPES[".sh"], FEED_CACHE, file["sha256"])
            print(f"{INSTALLER} there is the one of {version}")
    # Last: an app that reads it finds every file it names.
    bucket.put(signed, f"channels/{channel}.sig.json", "application/json", FEED_CACHE, sha256(signed))
    print(f"the {channel} feed there says {version}")

    # A feed that can't be read stops it here, with nothing removed.
    named = {version}
    for other in ("stable", "nightly"):
        key = f"channels/{other}.sig.json"
        if bucket.head(key):
            named.add(read_feed(bucket.text(key))["version"])
    for old in outdated(bucket.versions(), named):
        bucket.remove(old)
        print(f"removed v{old}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("feed", type=Path)
    parser.add_argument("--files", type=Path)
    args = parser.parse_args()
    missing = [name for name in SECRETS if not os.environ.get(name)]
    if len(missing) == len(SECRETS):
        print("::notice::R2_ENDPOINT, R2_KEY_ID and R2_SECRET aren't set, so nothing goes to downloads.nectarlink.org.")
        return 0
    try:
        if missing:
            raise Failed(f"{' and '.join(missing)} not set in the feed-signing environment")
        publish(Bucket(*(os.environ[name] for name in SECRETS)), args.feed, args.files)
    except (Failed, OSError, ValueError, KeyError, TypeError) as e:
        text = str(e).replace("%", "%25").replace("\r", "").replace("\n", "%0A")
        print(f"::error::downloads.nectarlink.org isn't up to date: {text}. What's on GitHub isn't affected.")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
