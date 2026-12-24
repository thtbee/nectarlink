# SPDX-License-Identifier: GPL-3.0-or-later
"""Temporary: takes each reviewed fix out again and expects its own test to fail."""
import subprocess
import sys

HELPER = "core/nectarlink-core/src/send_helper/mod.rs"
PATHS = ["core/nectarlink-core/src", "third_party", ":!core/nectarlink-core/src/node/tests"]
TWO = ["-p", "nectarlink-core", "--test", "two_devices", "--"]
LIB = ["-p", "nectarlink-core", "--lib", "--"]
PAM = ["-p", "nectarlink-pam-unlock", "--"]

# (what, where, a commit to undo or edits (file, old, new), which tests, the test)
FFI = ["-p", "nectarlink-ffi", "--lib", "--"]
BELL = "core/nectarlink-core/src/doorbell.rs"
SETS = {
    "late": ("de6ccb604", [
        ("noted at setup", [(BELL, "            pace.is_here(here, now);\n            pace.new_since", "            let _ = here;\n            pace.new_since")], TWO, "an_iphone_that_leaves_right_after_its_setup_isnt_rung_at_once"),
    ]),
    "bell2": ("168d551e6", [
        ("neon D-3", [("core/nectarlink-core/src/node/shared/sessions.rs", "self.sleeps_here() || self.doorbell_is_set(&peer)", "self.doorbell_is_set(&peer)")], TWO, "it_ends_on_the_iphone_when_the_pc_unpaired_it"),
        ("neon D-5", [("core/nectarlink-core/src/node/visit.rs", "let _ = tokio::time::timeout_at(until, visit.conn.closed()).await;", "tokio::time::timeout_at(until, visit.conn.closed()).await.map_err(|_| Error::Timeout)?;")], TWO, "what_the_pc_said_counts_when_time_is_up"),
        ("neon D-2", "cb656c30f", TWO, "a_flood_of_setups_takes_only_so_much"),
        ("neon D-10", "caa3e0402", TWO, "it_isnt_rung_for_an_unlock_thats_switched_off"),
    ]),
    "bell": ("168d551e6", [
        ("D2, the PC", [(BELL, "if proves && !self.ring_once(phone)", "if false && proves && !self.ring_once(phone)")], TWO, "a_new_doorbell_proves_which_pc_it_is"),
        ("D4", [("core/nectarlink-core/src/node/visit.rs", "if (ended || !visit.is_alive()) &&", "if false && (ended || !visit.is_alive()) &&")], TWO, "a_visit_that_was_cut_off_is_rung_for_again"),
        ("D8", [("core/nectarlink-core/src/transfer/send.rs", "        Reply::Envelope(env) if is_for_later(&env) => return Attempt::Later,\n", "")], TWO, "too_much_for_a_visit_waits_for_the_app"),
        ("D5", [(BELL, "        if self.reached {", "        if false {")], LIB, "an_iphone_that_comes_and_goes_isnt_rung_each_time"),
    ]),
    "round2": ("dc742ac48", [
        ("F1", [("third_party/swarm-discovery/src/heard.rs", """            callback(&id, &peer);
            if self.swarm.len() < MAX_SWARM || self.swarm.contains_key(&id) {
""", """            if self.swarm.len() < MAX_SWARM || self.swarm.contains_key(&id) {
                callback(&id, &peer);
""")], LIB, "the_swarm_has_only_so_many_members"),
        ("F2", [("core/nectarlink-ffi/src/report.rs", 'format!("{QUIET},{asked}")', "asked")], FFI, "a_stranger_cant_fill_the_log"),
    ]),
}


def git(*args, **kw):
    return subprocess.run(["git", *args], check=True, text=True, capture_output=True, **kw).stdout


commit, mutants = SETS[sys.argv[1]]
git("checkout", "-q", "--detach", commit)
bad = []
for what, change, where, test in mutants:
    git("reset", "-q", "--hard")
    if isinstance(change, str):
        patch = git("diff", change, change + "~1", "--", *PATHS)
        git("apply", "--3way", input=patch)
    else:
        for path, old, new in change:
            text = open(path, encoding="utf-8").read()
            assert text.count(old) == 1, (what, path, text.count(old))
            open(path, "w", encoding="utf-8").write(text.replace(old, new))
    run = subprocess.run(["cargo", "test", "--locked", *where, test], text=True, capture_output=True)
    out = run.stdout + run.stderr
    failed = [l for l in out.splitlines() if l.startswith("test ") and test in l and l.endswith("FAILED")]
    why = [l for l in out.splitlines() if "panicked at" in l or l.startswith("error")]
    print(f"{'fails, as it should' if failed else 'DOESN’T FAIL'}: {what}: {test}", flush=True)
    if not failed:
        bad.append(what)
        print("\n".join(out.splitlines()[-40:]), flush=True)
    else:
        after = out.splitlines()[out.splitlines().index(why[0]) + 1] if why else ""
        print("    " + (why[0] if why else "")[:160] + "\n    " + after[:160], flush=True)
sys.exit(f"these tests don't show their fix: {bad}" if bad else 0)
