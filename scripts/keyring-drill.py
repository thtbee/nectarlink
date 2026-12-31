#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
kwallet6 (libkf5wallet-bin on 24.04), xdotool and libsecret-tools.

It turns the switch by writing keyring.json, as the app does, so it needs no clicks.
NECTARLINK_KILL_AT and NECTARLINK_BOOT_ID exist only in debug builds.
"""

import argparse
import contextlib
import json
import os
import re
import shutil
import signal
import socket
import sqlite3
import stat
import struct
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

PASSWORD = "drill"
NAME = "org.freedesktop.secrets"
SEALED = b"NLSS\x01\0\0\0"
KEY_FILES = ["clipboard_history.key", "send_queue.key", "localsend.enc", "notifications.key",
             "conversations.key", "agents/activity.key"]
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


def copy(source, target):
    """A folder as it was left when the power went. A killed app leaves its sockets, which
    can't be copied."""

    def special(folder, names):
        modes = {name: os.lstat(os.path.join(folder, name)).st_mode for name in names}
        return [n for n, m in modes.items() if not (stat.S_ISREG(m) or stat.S_ISDIR(m) or stat.S_ISLNK(m))]

    shutil.copytree(source, target, symlinks=True, ignore=special)


class Gnome:
    can_lock = True
    # It writes a change to the disk before it answers.
    saves_after = 0
    daemon = None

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
        """As its PAM module does it, through the running daemon's control socket: a byte
        for the sender's credentials, then the length, "unlock" (1) and the password.
        `gnome-keyring-daemon --unlock` would start another daemon."""
        password = PASSWORD.encode()
        with socket.socket(socket.AF_UNIX) as control:
            control.settimeout(20)
            control.connect(str(session.runtime / "keyring/control"))
            control.sendall(b"\0")
            control.sendall(struct.pack(">III", 12 + len(password), 1, len(password)) + password)
            answer = control.recv(8, socket.MSG_WAITALL)
        check(answer == struct.pack(">II", 8, 0), f"the keyring wasn't unlocked: {answer.hex()}")

    def stop(self):
        kill(self.daemon)


class KWallet:
    """Opened as a Plasma login does it: PAM starts the daemon with a hash of the
    password, and that makes the wallet or opens it without a window. Locking it would
    bring up KWallet's own password window, so that part is left out."""

    can_lock = False
    # It saves 5 seconds after a change.
    saves_after = 7
    daemon = None
    HASH = b"drill".ljust(56, b".")

    def start(self, session, unlocked=True):
        # Plasma 6 has the wallet in ksecretd, and kwalletd6 only passes calls on to it.
        name = next((n for n in ("ksecretd", "kwalletd6", "kwalletd5") if shutil.which(n)), None)
        check(name, "no KWallet here (ksecretd, kwalletd6 or kwalletd5)")
        config = session.home / ".config" / "kwalletrc"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text(
            "[Wallet]\nEnabled=true\nFirst Use=false\nUse One Wallet=true\nDefault Wallet=kdewallet\n"
            "Prompt on Open=false\nLeave Open=true\n[org.freedesktop.secrets]\napiEnabled=true\n"
        )
        # What pam_kwallet does: the hash through a pipe, then the session's environment
        # through a socket. The daemon has that already, so nothing is sent there.
        path = session.runtime / "pam.sock"
        hash_out, hash_in = os.pipe()
        with socket.socket(socket.AF_UNIX) as listener, socket.socket(socket.AF_UNIX) as sender:
            listener.bind(str(path))
            listener.listen(1)
            sender.connect(str(path))
            os.write(hash_in, self.HASH)
            os.close(hash_in)
            self.daemon = session.run(
                [name, "--pam-login", str(hash_out), str(listener.fileno())],
                pass_fds=(hash_out, listener.fileno()), more_env={"PAM_KWALLET5_LOGIN": "1"},
            )
            os.close(hash_out)
        session.wait_for_keyring()
        # The wallet is open, but its Secret Service side counts as locked until someone
        # asks for it.
        wallet = "/org/freedesktop/secrets/collection/kdewallet"
        asked = session.secrets("Unlock", f"['{wallet}']")
        prompt = re.search(r"/org/freedesktop/secrets/prompt/\w+", asked)
        if prompt:
            session.call(NAME, prompt.group(), "org.freedesktop.Secret.Prompt.Prompt", "")
        wait_for(f"{name} to open its wallet", 20, lambda: not session.locked(wallet))

    def stop(self):
        kill(self.daemon)


class Session:
    """A login: a bus, a keyring and an app. Its home folder outlives it."""

    boots = 0

    def __init__(self, home, kind, app, display):
        self.home, self.keyring, self.app_path = home, kind(), app
        self.app = self.bus = self.log = None
        self.runtime, self.logs = home / "run", home / "logs"
        self.env = {
            "PATH": os.environ["PATH"],
            "LANG": "C.UTF-8",
            "HOME": str(home),
            # Said outright: the bus takes the home folder from the user's account, not HOME.
            "XDG_DATA_HOME": str(home / ".local/share"),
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

    def new_log(self, name):
        self.logs.mkdir(exist_ok=True)
        return self.logs / f"{len(list(self.logs.iterdir())) + 1:02}-{name}.log"

    def run(self, command, stdin=subprocess.DEVNULL, pass_fds=(), more_env=None):
        self.log = self.new_log(command[0])
        with open(self.log, "wb") as out:
            return subprocess.Popen(
                command, env=self.env | (more_env or {}), stdin=stdin, stdout=out, stderr=out, pass_fds=pass_fds
            )

    def windows(self):
        """Their titles, for when something waits for a person."""
        search = ["xdotool", "search", "--onlyvisible", "--name", ".", "getwindowname", "%@"]
        with contextlib.suppress(OSError, subprocess.SubprocessError):
            done = subprocess.run(search, env=self.env, capture_output=True, text=True, timeout=10)
            return ", ".join(repr(title) for title in done.stdout.splitlines()) or "none"
        return "can't tell"

    def log_in(self, unlocked=True):
        """The PC started again: another boot, and nothing kept in memory."""
        Session.boots += 1
        self.env["NECTARLINK_BOOT_ID"] = f"boot-{Session.boots}"
        shutil.rmtree(self.runtime, ignore_errors=True)
        self.runtime.mkdir(mode=0o700)
        # GNOME Keyring's own window isn't shown: as if the user closed it at once, so a
        # locked keyring stays locked until the drill unlocks it.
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

    def restart(self, unlocked=True, saved=True):
        """`saved`: the keyring had the time to write what was put in it."""
        if saved:
            time.sleep(self.keyring.saves_after)
        self.cut_power()
        self.log_in(unlocked)

    def call(self, name, path, method, *args):
        return subprocess.run(
            ["gdbus", "call", "--session", "--dest", name, "--object-path", path, "--method", method, *args],
            env=self.env, capture_output=True, text=True, timeout=20,
        )

    def secrets(self, method, *args):
        done = self.call(NAME, "/org/freedesktop/secrets", f"org.freedesktop.Secret.Service.{method}", *args)
        check(done.returncode == 0, f"{method}: {done.stderr.strip()}")
        return done.stdout

    def locked(self, collection):
        get = "org.freedesktop.DBus.Properties.Get"
        return "false" not in self.call(NAME, collection, get, "org.freedesktop.Secret.Collection", "Locked").stdout

    def wait_for_keyring(self):
        bus = "org.freedesktop.DBus"

        def owned():
            daemon = self.keyring.daemon
            check(daemon.poll() is None, f"the keyring ended (exit {daemon.returncode})")
            done = self.call(bus, "/org/freedesktop/DBus", f"{bus}.NameHasOwner", NAME)
            return "true" in done.stdout

        wait_for("the keyring to start", 20, owned)

    def entries(self):
        """How many wrapping keys the keyring has, for every data folder."""
        found = self.secrets("SearchItems", "{'application': 'nectarlink'}")
        return len(re.findall(r"/org/freedesktop/secrets/collection/", found))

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
        self.log = self.new_log("app")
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
        place = self.said(r'where the device key is kept.*place="?(\w+)')
        check(place, "the app didn't say where the device key is kept")
        kill(self.app)
        return place.group(1)

    def run_until_killed(self, step):
        self.launch(kill_at=step)
        wait_for(f"the app to be killed at {step}", 60, lambda: self.app.poll() is not None or self.said("node started"))
        ended = self.app.poll()
        check(ended == -signal.SIGKILL, f"it wasn't killed at {step} (exit {ended}; below 0 it's a signal)")

    # What's in the data folder.

    def read(self, name):
        return (self.data / name).read_bytes()

    def method(self):
        return self.read("identity.key")[4]

    def backup_key(self):
        with contextlib.closing(sqlite3.connect(self.data / BACKUP)) as db:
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
    (data / "agents").mkdir()
    for name in ("clipboard_history.key", "send_queue.key", "notifications.key", "conversations.key",
                 "agents/activity.key"):
        (data / name).write_bytes(os.urandom(32))
    with contextlib.closing(sqlite3.connect(data / BACKUP)) as db, db:
        db.execute("CREATE TABLE meta (k TEXT PRIMARY KEY, v BLOB NOT NULL)")
        db.execute("INSERT INTO meta (k, v) VALUES ('version', ?)", [(1).to_bytes(8, "little")])
        db.execute("INSERT INTO meta (k, v) VALUES ('key', ?)", [os.urandom(32)])
    session.log_in()
    place = session.run_app()
    check(place == "file", f"with the switch off: {place}")
    check(session.method() == 0 and session.entries() == 0, "with the switch off the keyring was used")
    plain = session.everything()
    session.cut_power()
    # The parts start from a copy of this folder.
    shutil.rmtree(session.runtime)
    shutil.rmtree(session.logs)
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
        # It looks again every 15 seconds.
        session.wait_said("node started", 40)
        print("  locked: it waited, and went on once unlocked")

    before = session.everything()
    session.cut_power()
    kept = session.home.with_name(session.home.name + "-copy")
    copy(session.home / ".local", kept)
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
    copy(kept, session.home / ".local")
    shutil.rmtree(kept)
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
        session.restart(saved=False)
        session.finish_into(plain)
    else:
        session.seal(plain)
        session.wish(False)
        session.run_until_killed(step)
        session.restart(saved=False)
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


def attempt(part, session, work):
    """Whether `work` went through. Whatever goes wrong in it is a failure of the part."""
    print(part, flush=True)
    try:
        work()
        print("  ok", flush=True)
        return True
    except Exception as error:
        print(f"  FAILED: {error or type(error).__name__}")
        if getattr(error, "stderr", None):
            print(f"    {error.stderr.decode(errors='replace').strip()}")
        if not isinstance(error, (Failed, subprocess.SubprocessError)):
            print(traceback.format_exc())
        if shutil.which("xdotool"):
            print(f"  windows on the screen: {session.windows()}")
        if session.log and session.log.exists():
            print(f"  {session.log.name}:")
            for line in session.log.read_text(errors="replace").splitlines()[-30:]:
                print(f"    {line}")
        sys.stdout.flush()
        return False
    finally:
        session.cut_power()


def drill(root, parts, new_session):
    """Goes through the parts and returns the ones that failed."""
    base = root / "base"
    base.mkdir()
    session = new_session(base)
    plain = {}
    if not attempt("seed", session, lambda: plain.update(seed(session))):
        print("the rest needs it, so nothing else was tried")
        return ["seed"]
    failed = []
    for part in parts:
        home = root / part
        session = new_session(home)

        def work():
            copy(base, home)
            if part == "through":
                through(session, plain)
            else:
                cut_at(session, plain, part)

        if attempt(part, session, work):
            shutil.rmtree(home, ignore_errors=True)
        else:
            failed.append(part)
    return failed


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
    all_of_it = False
    try:
        time.sleep(1)
        check(screen.poll() is None, "Xvfb didn't start")
        parts = [options.only] if options.only else ["through", *STEPS]
        failed = drill(root, parts, lambda home: Session(home, kind, app, display))
        all_of_it = not failed
    finally:
        kill(screen)
        if options.keep and not all_of_it:
            print(f"\nkept in {root}")
        else:
            shutil.rmtree(root, ignore_errors=True)
    if failed:
        print(f"\nfailed: {', '.join(failed)}")
        return 1
    print("\nall of it holds")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Failed as error:
        sys.exit(f"keyring-drill: {error}")
