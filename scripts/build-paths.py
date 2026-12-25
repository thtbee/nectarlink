#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Keeps the build machine's folders out of a release build (CI).

A panic's place in the code, a C assert and the debug info all name source files,
by default with the whole path on the machine that built them. This writes what
cargo and the C compilers need to name them without it to $GITHUB_ENV, for every
step after it:

    python3 scripts/build-paths.py

- Cargo's folder becomes /.cargo, the repository /nectarlink-src, and the standard
  library's sources /rustc/<commit>, as Rust itself ships them. Crash reports know
  all three (core/nectarlink-core/src/diag/crash.rs and redact.rs), so a crash has
  the same signature as before. Qt's folder, whose headers C++ names, becomes /qt.
- On Windows cargo's folder also moves to the drive the repository is on. Some C
  libraries are compiled by paths rustc has no part in, a few of them shortened
  (C:\\Users\\RUNNER~1\\...), and MSVC has no documented way to rewrite those.

Run it once Rust is installed and before the step that restores a cargo cache: the
cache's key has these variables in it, and what it holds was compiled with them.
Cargo's own trim-paths does the Rust half of this, but isn't stable yet (1.100).

It's for CI. A local build with these flags would compile everything again each
time it takes turns with one without them.
"""

import ntpath
import os
import posixpath
import subprocess
import sys

CARGO = "/.cargo"
SOURCE = "/nectarlink-src"
QT = "/qt"


def variables(workspace: str, cargo_home: str, sysroot: str, commit: str, windows: bool, env: dict, qt: str = "") -> dict:
    """The environment variables a build needs."""
    out = {}
    path = ntpath if windows else posixpath
    if windows:
        cargo_home = path.join(path.splitdrive(workspace)[0] + "\\", "cargo")
        out["CARGO_HOME"] = cargo_home
    std = path.join(sysroot, "lib", "rustlib", "src", "rust")
    moved = [(cargo_home, CARGO), (workspace, SOURCE), (std, f"/rustc/{commit}")]
    for folder, _ in moved:
        # RUSTFLAGS and CFLAGS are split at spaces.
        if any(c.isspace() for c in folder) or "=" in folder:
            raise SystemExit(f"can't rewrite {folder!r}: it has a space or an = in it")
    rust = [f"--remap-path-prefix={folder}={name}" for folder, name in moved]
    out["RUSTFLAGS"] = " ".join(filter(None, [env.get("RUSTFLAGS"), *rust]))
    if not windows:
        c = [f"-ffile-prefix-map={folder}={name}" for folder, name in moved[:2]]
        if qt:
            c.append(f"-ffile-prefix-map={qt}={QT}")
        for name in ("CFLAGS", "CXXFLAGS"):
            out[name] = " ".join(filter(None, [env.get(name), *c]))
    return out


def rustc(*args: str) -> str:
    return subprocess.run(["rustc", *args], check=True, capture_output=True, text=True).stdout.strip()


def main() -> int:
    target = os.environ.get("GITHUB_ENV")
    if not target:
        print(__doc__, file=sys.stderr)
        return 2
    version = dict(line.split(": ", 1) for line in rustc("-vV").splitlines() if ": " in line)
    found = variables(
        workspace=os.environ.get("GITHUB_WORKSPACE") or os.getcwd(),
        cargo_home=os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo"),
        sysroot=rustc("--print", "sysroot"),
        commit=version["commit-hash"],
        windows=os.name == "nt",
        env=dict(os.environ),
        # Beside the repository's folder, where .github/actions/install-qt puts it later.
        qt=os.path.join(os.environ["RUNNER_WORKSPACE"], "Qt") if os.environ.get("RUNNER_WORKSPACE") else "",
    )
    with open(target, "a", encoding="utf-8") as file:
        for name, value in found.items():
            print(f"{name}={value}")
            file.write(f"{name}={value}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
