# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Keeps what the C++ compiler made of the desktop app's own C++ between CI runs.

    python cpp_cache.py start    before the build: gets sccache and starts it
    python cpp_cache.py finish   after it: says what was reused, and drops the rest

Called by .github/actions/cpp-cache and its save action, which restore and save
the folder CPP_CACHE_DIR names. desktop/app/build.rs has its C++ compiled through
the program NECTARLINK_CXX_CACHE names; nothing else uses it.

It only saves time: whatever goes wrong here is a warning, and the build then
compiles everything itself.
"""

import hashlib
import json
import os
import platform
import subprocess
import sys
import tarfile
from pathlib import Path

VERSION = "0.23.0"
# The SHA-256 of each archive on sccache's release page.
ARCHIVES = {
    ("Windows", "x64"): ("x86_64-pc-windows-msvc", "46af930d69ee37e5a2153813d726b77597517c77a01d0744c56e2d19a4e7bc9d"),
    ("Linux", "x64"): ("x86_64-unknown-linux-musl", "14a7dbbc66390341a5107c442d01e2c79b384d9730eaa5e480c7fbb75133fecb"),
    ("Linux", "arm64"): ("aarch64-unknown-linux-musl", "1fbb6f1e11cd2ffff123b448c45d4b436f79f308a7134a9f1bfb3f1138109007"),
    ("Darwin", "arm64"): ("aarch64-apple-darwin", "7fb58b9f629842d2922912ba81ef27b06c41f32e2b5b44db389b4a98da55753b"),
}
# Well over what one build needs: finish() keeps only what this one used.
LIMIT = "500M"


def archive(system, machine):
    """The release archive for this machine: its name and SHA-256."""
    arch = "arm64" if machine.lower() in ("arm64", "aarch64") else "x64"
    target, sha256 = ARCHIVES[system, arch]
    return f"sccache-v{VERSION}-{target}", sha256


def unpack(path, sha256, name, folder):
    """Takes the program out of a downloaded archive that matches `sha256`."""
    found = hashlib.sha256(path.read_bytes()).hexdigest()
    if found != sha256:
        raise RuntimeError(f"{path.name} has the SHA-256 {found}, not {sha256}")
    # cc only knows a compiler cache by its file name.
    program = "sccache.exe" if "windows" in name else "sccache"
    with tarfile.open(path) as tar:
        content = tar.extractfile(f"{name}/{program}").read()
    out = folder / program
    out.write_bytes(content)
    out.chmod(0o755)
    return out


def quietly(*command, env=None):
    # The server outlives this script: it mustn't hold on to the step's output.
    subprocess.run(command, check=True, timeout=60, env=env, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def start(folder, cache):
    folder.mkdir(parents=True, exist_ok=True)
    cache.mkdir(parents=True, exist_ok=True)
    name, sha256 = archive(platform.system(), platform.machine())
    download = folder / f"{name}.tar.gz"
    url = f"https://github.com/mozilla/sccache/releases/download/v{VERSION}/{name}.tar.gz"
    subprocess.run(["curl", "-fsSL", "--retry", "3", "--max-time", "60", "-o", str(download), url], check=True)
    program = unpack(download, sha256, name, folder)
    settings = {
        "SCCACHE_DIR": str(cache),
        "SCCACHE_CACHE_SIZE": LIMIT,
        # By default it stops after ten quiet minutes, as while Rust compiles,
        # and its counts with it.
        "SCCACHE_IDLE_TIMEOUT": "0",
        # Compile without it when it stops answering.
        "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
    }
    # What finish() tells this build's files from older ones by.
    (folder / "started").touch()
    quietly(str(program), "--start-server", env={**os.environ, **settings})
    # Last: build.rs uses it once this is set.
    settings["NECTARLINK_CXX_CACHE"] = str(program)
    with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as file:
        file.writelines(f"{key}={value}\n" for key, value in settings.items())


def total(counts):
    return sum(counts["counts"].values())


def drop_unused(cache, since):
    """Deletes what this build didn't read or write; sccache dates what it reads.
    Returns the size of the rest."""
    size = 0
    for path in [p for p in cache.rglob("*") if p.is_file()]:
        stat = path.stat()
        if stat.st_mtime < since:
            path.unlink()
        else:
            size += stat.st_size
    return size


def finish(folder, cache):
    """Whether there's something new to save."""
    program = os.environ["NECTARLINK_CXX_CACHE"]
    answer = subprocess.run([program, "--show-stats", "--stats-format", "json"], check=True, timeout=60,
                            capture_output=True, text=True)
    stats = json.loads(answer.stdout)["stats"]
    # Its files are complete, and free to delete, once it has stopped.
    quietly(program, "--stop-server")
    size = drop_unused(cache, (folder / "started").stat().st_mtime)
    hits, direct, misses, errors = (
        total(stats[name]) for name in ("cache_hits", "direct_cache_hits", "cache_misses", "cache_errors")
    )
    line = (f"C++ cache: {hits} of {hits + misses} files reused ({direct} without preprocessing), "
            f"{errors} errors, {size / 1e6:.0f} MB")
    print(line)
    if stats["not_cached"]:
        print("Not cached, and why:", json.dumps(stats["not_cached"]))
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as file:
        file.write(line + "\n")
    return misses > 0


def main(argv):
    if len(argv) != 2 or argv[1] not in ("start", "finish"):
        print(f"usage: {argv[0]} start|finish", file=sys.stderr)
        return 2
    folder = Path(os.environ["RUNNER_TEMP"]) / "sccache"
    cache = Path(os.environ["CPP_CACHE_DIR"])
    new = False
    try:
        if argv[1] == "start":
            start(folder, cache)
        elif os.environ.get("NECTARLINK_CXX_CACHE"):
            new = finish(folder, cache)
    except (OSError, RuntimeError, KeyError, ValueError, subprocess.SubprocessError, tarfile.TarError) as err:
        print(f"::warning::no C++ cache: {type(err).__name__}: {err}")
    if argv[1] == "finish":
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
            file.write(f"new={str(new).lower()}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
