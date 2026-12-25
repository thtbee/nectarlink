#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Tries "This PC's key" (Linux) with a real keyring, and with the power cut between
its steps.

Runs a debug build of the app in a session of its own: a D-Bus, a keyring, a home
folder and a virtual screen that all go away afterwards. Nothing of the user's is
touched. It then

- turns the switch on, restarts the session (a new boot, as the app sees it), and
  checks that the device key and every other file are sealed;
- starts with a locked keyring, unlocks it, and checks that the app goes on;
- deletes the keyring's entry, checks that nothing on the disk changes and no new
  entry or key is made, and brings the entry back;
- turns it off and checks that every file is byte for byte what it was, and that the
  entry is gone;
- does all of that again for each step, with `kill -9` at that step for the app, the
  keyring and the bus.

    cargo build -p nectarlink-desktop
    python3 scripts/keyring-drill.py                     # GNOME Keyring
    python3 scripts/keyring-drill.py --keyring kwallet   # KWallet, without the locked part
    python3 scripts/keyring-drill.py --only out-device-key --keep

On Ubuntu it needs dbus-daemon, xvfb, gnome-keyring and libsecret-tools; for KWallet
libkf6wallet-bin (or libkf5wallet-bin), xdotool and libsecret-tools.

It turns the switch by writing keyring.json, as the app does, so it needs no clicks.
NECTARLINK_KILL_AT and NECTARLINK_BOOT_ID exist only in debug builds.
"""

import argparse
import json
import os
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

PASSWORD = "drill"
SEALED = b"NLSS\x01\0\0\0"
KEY_FILES = ["clipboard_history.key", "send_queue.key", "localsend.enc", "notifications.key"]
BACKUP = "texts-backup/drill.db"
INTO = ["entry", "noted", "device-key", *KEY_FILES, "backups", "settings"]
OUT = ["noted", *KEY_FILES, "backups", "settings", "device-key", "entry"]
STEPS = [f"in-{s}" for s in INTO] + [f"out-{s}" for s in OUT]


class Failed(Exception):
    pass


def check(ok, what):
    if not ok:
        raise Failed(what)


def wait_for(what, seconds, ready):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        if ready():
            return
        time.sleep(0.1)
    raise Failed(f"waited {seconds} s for {what}")


def kill(process):
    """As a power cut ends it."""
    if process and process.poll() is None:
        process.kill()
    if process:
        process.wait()


class Gnome:
    can_lock = True

    def start(self, session, unlocked=True):
        command = ["gnome-keyring-daemon", "--foreground", "--components=secrets"]
        if unlocked:
            command.append("--unlock")
        self.daemon = session.run(command, stdin=subprocess.PIPE)
        if unlocked:
            self.daemon.stdin.write(PASSWORD.encode())
        self.daemon.stdin.close()
        session.wait_for_keyring()
        if unlocked:
            # Its own default is none until someone sets one.
            session.secrets("SetAlias", "default", "/org/freedesktop/secrets/collection/login")

    def unlock(self, session):
        subprocess.run(
            ["gnome-keyring-daemon", "--unlock", "--components=secrets"],
            input=PASSWORD.encode(), env=session.env, check=True, capture_output=True, timeout=20,
        )

    def stop(self):
        kill(self.daemon)


class KWallet:
    """One wallet with an empty password, made by answering its questions with Return.
    Such a wallet is never locked, so that part is left out."""

    can_lock = False

    def start(self, session, unlocked=True):
        name = next((n for n in ("ksecretd", "kwalletd6", "kwalletd5") if shutil.which(n)), None)
        check(name, "no KWallet here (ksecretd, kwalletd6 or kwalletd5)")
        config = session.home / ".config" / "kwalletrc"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text(
            "[Wallet]\nEnabled=true\nFirst Use=false\nUse One Wallet=true\nDefault Wallet=kdewallet\n"
            "Prompt on Open=false\nLeave Open=true\n[org.freedesktop.secrets]\napiEnabled=true\n"
        )
        self.daemon = session.run([name])
        self.answering = True
        threading.Thread(target=self.answer, args=(session,), daemon=True).start()
        session.wait_for_keyring()
        # Anything put in opens the wallet, or makes it.
        subprocess.run(
            ["secret-tool", "store", "--label=drill", "drill", "yes"],
            input=b"x", env=session.env, check=True, capture_output=True, timeout=90,
        )
        # It saves to the disk a moment after a change.
        time.sleep(1)

    def answer(self, session):
        while self.answering:
            windows = ["xdotool", "search", "--onlyvisible", "--name", "(?i)wallet"]
            found = subprocess.run(windows, env=session.env, capture_output=True, text=True).stdout.split()
            for window in found:
                keys = ["xdotool", "windowfocus", window, "key", "Return"]
                subprocess.run(keys, env=session.env, capture_output=True)
            time.sleep(1)

    def stop(self):
        self.answering = False
        kill(self.daemon)


class Session:
    """A login: a bus, a keyring and an app. Its home folder outlives it."""

    boots = 0

    def __init__(self, home, kind, app, display):
        self.home, self.keyring, self.app_path = home, kind(), app
        self.app = self.bus = self.started = None
        self.runtime = home / "run"
        self.env = {
            "PATH": os.environ["PATH"],
            "LANG": "C.UTF-8",
            "HOME": str(home),
            "DISPLAY": display,
            "XDG_RUNTIME_DIR": str(self.runtime),
            "NO_COLOR": "1",
            "NECTARLINK_NO_ADB": "1",
            "QT_QPA_PLATFORM": "xcb",
            "QT_QUICK_BACKEND": "software",
        }
        for name in ("LD_LIBRARY_PATH", "QT_PLUGIN_PATH", "QML_IMPORT_PATH", "QML2_IMPORT_PATH"):
            if name in os.environ:
                self.env[name] = os.environ[name]

    @property
    def data(self):
        return self.home / "nectarlink"

    def run(self, command, stdin=subprocess.DEVNULL):
        return subprocess.Popen(
            command, env=self.env, stdin=stdin, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )

    def log_in(self, unlocked=True):
        """The PC started again: another boot, and nothing kept in memory."""
        Session.boots += 1
        self.env["NECTARLINK_BOOT_ID"] = f"boot-{Session.boots}"
        shutil.rmtree(self.runtime, ignore_errors=True)
        self.runtime.mkdir(mode=0o700)
        # GNOME Keyring's own question can't be shown: as if the user closed it at once,
        # so a locked keyring stays locked until the drill unlocks it.
        services = self.home / ".local/share/dbus-1/services"
        services.mkdir(parents=True, exist_ok=True)
        (services / "org.gnome.keyring.SystemPrompter.service").write_text(
            "[D-BUS Service]\nName=org.gnome.keyring.SystemPrompter\nExec=/bin/false\n"
        )
        self.bus = subprocess.Popen(
            ["dbus-daemon", "--session", "--nofork", "--nopidfile", "--print-address=1"],
            env=self.env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
        )
        self.env["DBUS_SESSION_BUS_ADDRESS"] = self.bus.stdout.readline().strip()
        self.keyring.start(self, unlocked)

    def cut_power(self):
        kill(self.app)
        self.app = None
        if self.bus:
            self.keyring.stop()
            kill(self.bus)
            self.bus = None

    def restart(self, unlocked=True):
        self.cut_power()
        self.log_in(unlocked)

    def call(self, name, method, *args):
        return subprocess.run(
            ["gdbus", "call", "--session", "--dest", name, "--object-path", "/" + name.replace(".", "/"),
             "--method", method, *args],
            env=self.env, capture_output=True, text=True, timeout=20,
        )

    def secrets(self, method, *args):
        path = "/org/freedesktop/secrets"
        done = subprocess.run(
            ["gdbus", "call", "--session", "--dest", "org.freedesktop.secrets", "--object-path", path,
             "--method", f"org.freedesktop.Secret.Service.{method}", *args],
            env=self.env, capture_output=True, text=True, timeout=20,
        )
        check(done.returncode == 0, f"{method}: {done.stderr.strip()}")

    def wait_for_keyring(self):
        def owned():
            done = self.call("org.freedesktop.DBus", "org.freedesktop.DBus.NameHasOwner", "org.freedesktop.secrets")
            return "true" in done.stdout

        wait_for("the keyring to start", 20, owned)

    def entries(self):
        """How many wrapping keys the keyring has, for every data folder."""
        done = subprocess.run(
            ["secret-tool", "search", "--all", "application", "nectarlink"],
            env=self.env, capture_output=True, text=True, timeout=20,
        )
        return len(re.findall(r"^\[", done.stdout, re.M))

    def forget_entries(self):
        subprocess.run(
            ["secret-tool", "clear", "application", "nectarlink", "kind", "device-key-wrap"],
            env=self.env, check=True, capture_output=True, timeout=20,
        )

    def launch(self, kill_at=None):
        kill(self.app)
        env = dict(self.env)
        if kill_at:
            env["NECTARLINK_KILL_AT"] = kill_at
        self.log = self.home / "app.log"
        with open(self.log, "wb") as out:
            self.app = subprocess.Popen(
                [str(self.app_path), "--data-dir", str(self.data), "--minimized"],
                env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=out,
            )

    def said(self, pattern):
        return re.search(pattern, self.log.read_text(errors="replace"))

    def wait_said(self, pattern, seconds=60):
        def ready():
            if self.said(pattern):
                return True
            check(self.app.poll() is None, f"the app ended (exit {self.app.returncode}) before: {pattern}")
            return False

        wait_for(f"the app to say {pattern!r}", seconds, ready)

    def run_app(self):
        """Starts it, waits until its core runs, ends it as a power cut would, and
        says where the device key was."""
        self.launch()
        self.wait_said("node started")
        place = self.said(r'where the device key is kept.*place="?(\w+)').group(1)
        kill(self.app)
        return place

    def run_until_killed(self, step):
        self.launch(kill_at=step)
        wait_for(f"the app to be killed at {step}", 60, lambda: self.app.poll() is not None or self.said("node started"))
        check(self.app.poll() == -signal.SIGKILL, f"it wasn't killed at {step}")

    # What's in the data folder.

    def read(self, name):
        return (self.data / name).read_bytes()

    def method(self):
        return self.read("identity.key")[4]

    def backup_key(self):
        with sqlite3.connect(self.data / BACKUP) as db:
            return db.execute("SELECT v FROM meta WHERE k = 'key'").fetchone()[0]

    def everything(self):
        return {name: self.read(name) for name in ["identity.key", *KEY_FILES]} | {BACKUP: self.backup_key()}

    def wish(self, into):
        (self.data / "keyring.json").write_text(json.dumps({"into": into}))

    def check_sealed(self, plain):
        check(self.method() == 3, "the device key isn't sealed")
        for name, content in self.everything().items():
            check(name == "identity.key" or content.startswith(SEALED), f"{name} isn't sealed")
            key = plain[name][5:] if name == "identity.key" else plain[name]
            check(key not in content, f"{name} still has what it had in plain")
        check(self.entries() == 1, f"{self.entries()} entries in the keyring, not 1")
        check(not (self.data / "keyring.json").exists(), "keyring.json is still there")

    def check_plain(self, plain):
        for name, content in self.everything().items():
            check(content == plain[name], f"{name} isn't what it was")
        check(self.entries() == 0, f"{self.entries()} entries left in the keyring")
        left = [f.name for f in self.data.iterdir() if f.name.startswith("keyring.json") or f.name.endswith(".new")]
        check(not left, f"left over: {left}")

    # The ways through it.

    def seal(self, plain):
        self.wish(True)
        place = self.run_app()
        check(place == "afterRestart", f"after the first start: {place}")
        check(self.everything() == plain, "something changed before the restart")
        self.restart()
        place = self.run_app()
        check(place == "keyring", f"after the restart: {place}")
        self.check_sealed(plain)

    def unseal(self, plain):
        self.wish(False)
        place = self.run_app()
        check(place == "file", f"after it was turned off: {place}")
        self.check_plain(plain)

    def finish_into(self, plain):
        """After a cut on the way in: at most a few more boots, and it's sealed."""
        for _ in range(3):
            if self.run_app() == "keyring":
                return self.check_entry_and_seal(plain)
            check(self.everything() == plain, "not sealed, and not what it was")
            self.restart()
        raise Failed("it never got into the keyring")

    def check_entry_and_seal(self, plain):
        check(self.method() == 3, "the device key isn't sealed")
        for name in KEY_FILES:
            check(self.read(name).startswith(SEALED), f"{name} isn't sealed")
        check(self.backup_key().startswith(SEALED), "the backup's key isn't sealed")


def seed(session):
    """A data folder as a PC without the switch has it."""
    data = session.data
    (data / "texts-backup").mkdir(parents=True)
    for name in ("clipboard_history.key", "send_queue.key", "notifications.key"):
        (data / name).write_bytes(os.urandom(32))
    with sqlite3.connect(data / BACKUP) as db:
        db.execute("CREATE TABLE meta (k TEXT PRIMARY KEY, v BLOB NOT NULL)")
        db.execute("INSERT INTO meta (k, v) VALUES ('version', ?)", [(1).to_bytes(8, "little")])
        db.execute("INSERT INTO meta (k, v) VALUES ('key', ?)", [os.urandom(32)])
    session.log_in()
    place = session.run_app()
    check(place == "file", f"with the switch off: {place}")
    check(session.method() == 0 and session.entries() == 0, "with the switch off the keyring was used")
    plain = session.everything()
    session.cut_power()
    return plain


def through(session, plain):
    """On, a locked keyring, a deleted entry, off."""
    session.log_in()
    session.seal(plain)
    print("  on: sealed after the restart")

    if session.keyring.can_lock:
        before = session.everything()
        session.restart(unlocked=False)
        session.launch()
        session.wait_said(r"waiting for the keyring.*problem=Locked")
        time.sleep(3)
        check(not session.said("node started"), "it started with a locked keyring")
        check(session.everything() == before, "something changed while the keyring was locked")
        session.keyring.unlock(session)
        session.wait_said("node started", 40)
        print("  locked: it waited, and went on once unlocked")

    before = session.everything()
    session.cut_power()
    copy = session.home.with_name(session.home.name + "-copy")
    shutil.copytree(session.home / ".local", copy)
    session.log_in()
    session.forget_entries()
    session.launch()
    session.wait_said(r"waiting for the keyring.*problem=Missing")
    time.sleep(3)
    check(not session.said("node started"), "it started without its entry")
    check(session.everything() == before, "something changed while the entry was gone")
    check(session.entries() == 0, "it made a new entry")
    session.cut_power()
    shutil.rmtree(session.home / ".local")
    shutil.copytree(copy, session.home / ".local")
    shutil.rmtree(copy)
    session.log_in()
    check(session.run_app() == "keyring", "the entry is back, and it doesn't use it")
    session.check_sealed(plain)
    print("  deleted entry: nothing changed, and it went on once it was back")

    session.unseal(plain)
    print("  off: every file is what it was, and the entry is gone")


def cut_at(session, plain, step):
    """The power goes at `step`. The PC starts again, and everything comes right."""
    session.log_in()
    if step.startswith("in-"):
        session.wish(True)
        if step not in ("in-entry", "in-noted"):
            check(session.run_app() == "afterRestart", "the entry wasn't put in")
            session.restart()
        session.run_until_killed(step)
        session.restart()
        session.finish_into(plain)
    else:
        session.seal(plain)
        session.wish(False)
        session.run_until_killed(step)
        session.restart()
        place = session.run_app()
        check(place == "file", f"after the restart: {place}")
        session.check_plain(plain)
        return
    # The same device all along: out again, it's byte for byte what it was. A cut before
    # the entry was noted leaves one nothing uses.
    session.wish(False)
    check(session.run_app() == "file", "it didn't come out")
    for name, content in session.everything().items():
        check(content == plain[name], f"{name} isn't what it was")
    spare = 1 if step == "in-entry" else 0
    check(session.entries() <= spare, f"{session.entries()} entries left in the keyring")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--app", type=Path, default=Path("target/debug/nectarlink-desktop"))
    parser.add_argument("--keyring", choices=["gnome", "kwallet"], default="gnome")
    parser.add_argument("--only", choices=["through", *STEPS], help="one part")
    parser.add_argument("--keep", action="store_true", help="leave the folders of what failed")
    options = parser.parse_args()
    app = options.app.resolve()
    check(app.is_file(), f"no app at {app}: cargo build -p nectarlink-desktop")
    needed = ["dbus-daemon", "Xvfb", "gdbus", "secret-tool", "kill"]
    needed += ["gnome-keyring-daemon"] if options.keyring == "gnome" else ["xdotool"]
    missing = [name for name in needed if not shutil.which(name)]
    check(not missing, f"not installed: {', '.join(missing)}")

    # Short: a socket's path can't be longer than 107 characters.
    root = Path(tempfile.mkdtemp(prefix="nlk-", dir="/tmp"))
    kind = {"gnome": Gnome, "kwallet": KWallet}[options.keyring]
    display = f":{90 + os.getpid() % 900}"
    screen = subprocess.Popen(
        ["Xvfb", display, "-screen", "0", "1280x800x24", "-nolisten", "tcp"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    failed = []
    try:
        time.sleep(1)
        check(screen.poll() is None, "Xvfb didn't start")
        base = root / "base"
        base.mkdir()
        plain = seed(Session(base, kind, app, display))
        for part in [options.only] if options.only else ["through", *STEPS]:
            print(part, flush=True)
            home = root / part
            shutil.copytree(base, home, ignore=shutil.ignore_patterns("run"))
            session = Session(home, kind, app, display)
            try:
                if part == "through":
                    through(session, plain)
                else:
                    cut_at(session, plain, part)
                print("  ok", flush=True)
                gone = True
            except (Failed, subprocess.SubprocessError, OSError) as error:
                failed.append(part)
                gone = False
                print(f"  FAILED: {error}", flush=True)
                log = home / "app.log"
                if log.exists():
                    for line in log.read_text(errors="replace").splitlines()[-15:]:
                        print(f"    {line}")
            finally:
                session.cut_power()
            if gone:
                shutil.rmtree(home, ignore_errors=True)
    finally:
        kill(screen)
        if not (failed and options.keep):
            shutil.rmtree(root, ignore_errors=True)
    if failed:
        print(f"\nfailed: {', '.join(failed)}" + (f"\nkept in {root}" if options.keep else ""))
        return 1
    print("\nall of it holds")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Failed as error:
        sys.exit(f"keyring-drill: {error}")
