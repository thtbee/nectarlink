# SPDX-License-Identifier: GPL-3.0-or-later
"""Temporary: takes each reviewed fix of the app out again and expects its own test to fail."""
import subprocess
import sys

BELL = "ios/App/App/Doorbell/Doorbell.swift"
RECORDS = "ios/App/App/Doorbell/DoorbellRecords.swift"
MUTANTS = [
    ("D1, unread", BELL, "guard !isActive, records.isReadable else { return }", "guard !isActive else { return }", "aListThatCantBeReadIsReadLater"),
    ("D1, no key", BELL, "        records.sweep()\n", "", "whatHasNoKeyLeftIsTakenOut"),
    ("D2, proof", BELL, "if now.tookHello, now.rang {", "if now.tookHello {", "aDeviceThatOnlyTakesTheHelloIsntThePC"),
    ("D2, again", BELL, "            sayHello(to: chosen)\n", "", "aRingThatWasLostIsAskedForAgain"),
    ("D2, no visit", BELL, "guard state(record.pc) == .on else { return note(radio) { $0.rang = true } }", "if state(record.pc) != .on { note(radio) { $0.rang = true } }", "setUpKeepsTheKeyAndSaysHello"),
    ("D6", BELL, "            await surroundings.end(pc)\n            states[pc] = nil\n", "            states[pc] = nil\n", "aDeviceThatOnlyTakesTheHelloIsntThePC"),
]
bad = []
for what, path, old, new, test in MUTANTS:
    text = open(path, encoding="utf-8").read()
    assert text.count(old) == 1, (what, text.count(old))
    open(path, "w", encoding="utf-8").write(text.replace(old, new))
    run = subprocess.run(["bash", ".github/ios-doorbell-check/run.sh", "target/debug/gen"], text=True, capture_output=True)
    open(path, "w", encoding="utf-8").write(text)
    out = run.stdout + run.stderr
    failed = [l for l in out.splitlines() if test in l and ("recorded an issue" in l or "failed after" in l)]
    print(f"{'fails, as it should' if failed else 'DOES NOT FAIL'}: {what}: {test}", flush=True)
    print("\n".join(failed[:2] if failed else out.splitlines()[-40:]), flush=True)
    if not failed:
        bad.append(what)
sys.exit(f"these tests don't show their fix: {bad}" if bad else 0)
