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
SETS = {
    "review": ("c22d0b24f", [
        ("log line, session door", "bf03451ad", TWO, "a_stranger_leaves_no_line_in_the_log"),
        ("B1", "3ce9eae1e", TWO, "leaving_the_app_is_no_try_and_a_pc_that_gives_up_is"),
        ("B3", "475b671d6", TWO, "only_a_phone_that_may_unlock_hears_that_a_lock_screen_waits"),
        ("C2", [("third_party/swarm-discovery/src/heard.rs", "MAX_DNS_SD_PER_PACKET: usize = 8", "MAX_DNS_SD_PER_PACKET: usize = 9999")], LIB, "only_a_few_entries_of_one_packet_are_taken"),
        ("link-local", "8b4d2bbf0", LIB, "an_iphone_that_gives_only_a_link_local_address_is_found"),
        ("swarm's end", [("third_party/swarm-discovery/src/heard.rs", "self.swarm.len() >= MAX_SWARM", "false")], LIB, "the_swarm_has_only_so_many_members"),
        ("PAM waiting line", [("desktop/pam-unlock/src/relay.rs", "WAITING_WITHIN: Duration = Duration::from_secs(2)", "WAITING_WITHIN: Duration = Duration::from_secs(20)")], PAM, "a_relay_that_says_nothing_holds_no_line"),
    ]),
    "w46a": ("d6aa30b2e8ab7806c1d464b419d15605807a1231", [
        ("A1", [(HELPER, "ANSWER_WITHIN: Duration = Duration::from_secs(2)", "ANSWER_WITHIN: Duration = Duration::from_secs(3600)")], TWO, "a_sender_that_takes_no_answers_holds_nothing_up"),
        ("A2, text", [(HELPER, "    if !still_may() {", "    if false {")], TWO, "what_waits_its_turn_ends_with_the_key_and_the_pairing"),
        ("A2, link's pace", [("core/nectarlink-core/src/actions.rs", "} else if !still_may() {", "} else if false && !still_may() {")], TWO, "a_link_that_waits_for_its_pace_ends_with_the_pairing"),
        ("A3", [(HELPER, "lock(&shared.send_helpers.turns).entry(peer)", "lock(&shared.send_helpers.turns).entry(DeviceId([0; 32]))")], TWO, "devices_dont_wait_for_each_other"),
        ("A4", [(HELPER, "            grants.retain(|_, grant| self.store.is_paired(&grant.peer).unwrap_or(true));\n", "")], LIB, "a_device_that_is_gone_keeps_no_key_from_another"),
    ]),
    "w46b": ("d6aa30b2e8ab7806c1d464b419d15605807a1231", [
        ("A5, share door", "3f5e28bd7", TWO, "a_flood_of_strangers_changes_nothing"),
        ("neon A-4, the lock", [(HELPER, "lock(&self.send_helpers.telling).entry(pc).or_default().clone()", "Arc::new(tokio::sync::Mutex::new(()))")], TWO, "the_last_word_about_a_key_counts"),
        ("neon A-4, the row", [("core/nectarlink-core/src/store/peers.rs", " AND value = 'none'", "")], TWO, "the_last_word_about_a_key_counts"),
        ("neon A-1", "df697b353", TWO, "a_key_claimed_before_its_device_was_paired_opens_nothing"),
        ("neon A-3", "a341e37f3", TWO, "the_pcs_switches_end_a_share_sheets_connection"),
    ]),
    "w61": ("d015895e2", [
        ("log line, visit door", "21523a85c", TWO, "a_flood_of_strangers_holds_up_no_visit"),
        ("one question", "7b865f22b", TWO, "a_visit_is_good_for_nothing_else"),
        ("network again", [("core/nectarlink-core/src/node/visit.rs", "                || !shared.is_connection_allowed(&visit.conn)\n", ""), ("core/nectarlink-core/src/node/api/lifecycle.rs", "            self.shared.recheck_visits();\n", "")], TWO, "a_visit_ends_with_what_allows_it"),
        ("at once", "956f6f82c", TWO, "the_pcs_switches_close_a_visit_at_once"),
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
