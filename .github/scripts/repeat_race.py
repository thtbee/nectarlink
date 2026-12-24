# SPDX-License-Identifier: GPL-3.0-or-later
"""Temporary: runs one test many times on a machine that has too much to do."""
import concurrent.futures, os, subprocess, sys, time

EXE = sys.argv[1]
TEST = "unlock_iphone::a_lock_screen_that_waits_asks_an_iphone_once_its_app_is_open"
MINUTES = float(sys.argv[2]) if len(sys.argv) > 2 else 12
env = dict(os.environ, RUST_LOG="nectarlink_core=debug", RUST_BACKTRACE="0")


def once(_):
    done = subprocess.run([EXE, "--exact", TEST, "--nocapture"], env=env, capture_output=True, text=True, errors="replace")
    return done.returncode, done.stdout + done.stderr


end = time.time() + MINUTES * 60
runs, failed = 0, []
# Far more at once than there are cores.
with concurrent.futures.ThreadPoolExecutor((os.cpu_count() or 4) * 12) as pool:
    waiting = {pool.submit(once, i) for i in range(pool._max_workers)}
    while waiting:
        done, waiting = concurrent.futures.wait(waiting, return_when=concurrent.futures.FIRST_COMPLETED)
        for one in done:
            code, out = one.result()
            runs += 1
            if code:
                failed.append(out)
            if time.time() < end and len(failed) < 40:
                waiting.add(pool.submit(once, 0))
print(f"{len(failed)} of {runs} failed")
KEEP = ("RACE", "nlock", "session", "suspend", "resum", "panicked", "Err(", "left:", "right:", "timed out", "path")
for i, out in enumerate(failed[:8]):
    print(f"::group::failure {i}")
    lines = [l for l in out.splitlines() if any(k in l for k in KEEP)]
    print("\n".join(l[:330] for l in lines[-70:]))
    print("::endgroup::")
for out in failed:
    why = [l for l in out.splitlines() if "panicked" in l or "called `" in l or "timed out" in l]
    print(" | ".join(w[:200] for w in why))
sys.exit(bool(failed))
