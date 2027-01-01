# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Drives the phone app on an Android emulator, for android-emulator.yml.

    android_emulator.py <step>

The steps, each a step of the workflow, on one emulator that stays on between them:

    boot          makes and starts the emulator
    start         the minified app starts, stays up and starts again
    update        0.1.7 pairs, is updated, comes back by itself and has its data
    pair          the app pairs with the command-line node by comparing codes, and
                  finds it again after either side restarts
    files         a file each way, between the two that `pair` left connected
    killed        Android closes the app in the background: it comes back by itself and
                  the same PC reaches it again
    device-tests  the tests in android/app/src/androidTest

EMULATOR_FILES is a folder with new.apk, old.apk (0.1.7, signed again with the key
new.apk has), debug.apk, tests.apk and nectarlink (the command line). EMULATOR_WORK
gets the data of the command-line nodes and, in `logs`, what to look at after a
failure. It installs and removes the app on emulator-5554, never on another device.
"""

import hashlib
import io
import os
import re
import sqlite3
import subprocess
import sys
import tarfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

APP = "app.nectarlink"
MAIN = f"{APP}/.android.ui.MainActivity"
SEND = f"{APP}/.android.clipboard.SendActivity"
CORE = f"/data/data/{APP}/no_backup/core"
RECEIVED = "/sdcard/Download/Nectarlink"

PORT = 5554
SERIAL = f"emulator-{PORT}"
IMAGE = "system-images;android-31;google_apis;x86_64"
# The computer the emulator runs on, as the emulator sees it.
HOST = "10.0.2.2"

FILES = Path(os.environ.get("EMULATOR_FILES", "emulator-files")).absolute()
WORK = Path(os.environ.get("EMULATOR_WORK", "emulator-work")).absolute()
LOGS = WORK / "logs"
CLI = FILES / "nectarlink"

# Skipped on an emulator without a fingerprint set up; any other skipped test fails the step.
MAY_SKIP = {"timedOutEnrollmentDiscardsItsUnconfirmedKey"}


class Failed(Exception):
    """A check that didn't hold."""


def check(ok, what):
    if not ok:
        raise Failed(what)
    print(f"ok: {what}", flush=True)


# ---- What adb, the app and the command line print ----


def nodes(xml):
    """What's on the screen in uiautomator's `xml`: (text or description, x, y) of each."""
    start = xml.find("<?xml")
    if start < 0:
        return []
    try:
        root = ET.fromstring(xml[start:].strip().encode())
    except ET.ParseError:
        return []
    found = []
    for node in root.iter("node"):
        label = node.get("text") or node.get("content-desc") or ""
        bounds = [int(n) for n in re.findall(r"-?\d+", node.get("bounds", ""))]
        if label and len(bounds) == 4:
            found.append((label, (bounds[0] + bounds[2]) // 2, (bounds[1] + bounds[3]) // 2))
    return found


def code_on(labels):
    """The six digits to compare, among a screen's texts."""
    for label in labels:
        if re.fullmatch(r"\d( \d){5}", label):
            return label.replace(" ", "")
    digits = "".join(label for label in labels if re.fullmatch(r"\d", label))
    return digits if len(digits) == 6 else None


def with_host_address(link, port):
    """`link` with the address the emulator has for this computer added to its own."""
    address = f"{HOST}%3A{port}"
    if "&a=" in link:
        return re.sub(r"(&a=[^&]*)", lambda m: f"{m[1]}%2C{address}", link, count=1)
    return f"{link}&a={address}"


def devices_in(text):
    """The paired devices `nectarlink devices` lists: (name, whether it's online, ID)."""
    row = re.compile(r"^(.+?)\s+(?:phone|tablet)\s+(online \(.*\)|connecting|offline)\s+(\S+)$", re.MULTILINE)
    return [(name, link.startswith("online"), device) for name, link, device in row.findall(text)]


def crash_in(log):
    """The first line of the app's own crash in Android's crash log, or None."""
    lines = log.splitlines()
    for line in lines:
        if re.search(rf"Process: {re.escape(APP)},|>>> {re.escape(APP)} <<<", line):
            return line.strip()
    return None


def results_in(output):
    """Each test's end in `am instrument -r`'s output: {name: status code}."""
    results, name = {}, None
    for line in output.splitlines():
        if line.startswith("INSTRUMENTATION_STATUS: test="):
            name = line.split("=", 1)[1].strip()
        elif line.startswith("INSTRUMENTATION_STATUS_CODE: "):
            code = int(line.split(":", 1)[1])
            if code != 1 and name:  # 1: it started
                results[name] = code
    return results


# ---- The emulator ----


def adb(*args, ok=True, timeout=120, raw=False):
    done = subprocess.run(["adb", "-s", SERIAL, *args], capture_output=True, timeout=timeout, check=False)
    out = done.stdout if raw else done.stdout.decode("utf-8", "replace")
    if ok and done.returncode != 0:
        raise Failed(f"adb {' '.join(args)[:200]}: {done.returncode}\n{done.stdout[-2000:]}\n{done.stderr[-2000:]}")
    return out


def shell(command, **how):
    return adb("shell", command, **how)


def screen():
    ui = "/data/local/tmp/ui.xml"
    # It gives up on a screen that never stops moving; the next try may not.
    return nodes(shell(f"rm -f {ui}; uiautomator dump {ui} >/dev/null 2>&1; cat {ui} 2>/dev/null", ok=False))


def labels():
    return [label for label, _, _ in screen()]


def app_pid():
    return shell(f"pidof {APP}", ok=False).strip()


def no_crash():
    line = crash_in(adb("logcat", "-b", "crash", "-d", ok=False))
    if line:
        raise Failed(f"the app crashed: {line}")


def wait_for(what, seconds, ready, every=1.0, app=True):
    """Polls `ready` until it gives something, which it returns."""
    began = time.monotonic()
    while True:
        value = ready()
        if value:
            print(f"ok: {what} ({time.monotonic() - began:.0f} s)", flush=True)
            return value
        if app:
            no_crash()
        if time.monotonic() - began > seconds:
            raise Failed(f"{what}: not within {seconds} s")
        time.sleep(every)


def tap_until(label, what, seconds, done):
    """Taps the last thing on the screen that says `label` until `done(texts)` is true."""

    def step():
        shown = screen()
        if shown and done([text for text, _, _ in shown]):
            return True
        there = [(x, y) for text, x, y in shown if text == label]
        if there:
            shell(f"input tap {there[-1][0]} {there[-1][1]}")
        return False

    wait_for(what, seconds, step, every=1.5)


def install(apk, *options):
    out = adb("install", *options, str(FILES / apk), ok=False, timeout=300)
    check("Success" in out, f"{apk} installs{'' if 'Success' in out else ': ' + out.strip()[-400:]}")


def fresh(apk, *options):
    adb("uninstall", APP, ok=False)
    # Each by itself: where one can't be cleared, the other still is.
    for buffer in ("crash", "all"):
        adb("logcat", "-b", buffer, "-c", ok=False)
    install(apk, *options)


def open_app():
    shell(f"am start -W -n {MAIN}")


def stays_up(seconds):
    pid = app_pid()
    check(pid, "the app runs")
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        time.sleep(3)
        no_crash()
        now = app_pid()
        if now != pid:
            raise Failed(f"the app stopped or started again within {seconds} s (process {pid}, now {now or 'none'})")
    print(f"ok: it stays up for {seconds} s", flush=True)


def through_setup():
    # Setup only shows once the Rust core is running, so this covers its start too.
    wait_for("the core is ready and setup shows", 240, lambda: "Skip setup" in labels())
    tap_until("Skip setup", "setup is over", 60, lambda texts: "Skip setup" not in texts)


def installed_abi():
    found = re.search(r"primaryCpuAbi=(\S+)", shell(f"dumpsys package {APP}"))
    return found[1] if found else None


def database():
    """The app's own list of PCs, and how much its history has."""
    copy = WORK / "phone-database"
    copy.mkdir(parents=True, exist_ok=True)
    for old in copy.iterdir():
        old.unlink()
    packed = adb("exec-out", f"su 0 sh -c 'cd {CORE} && tar -cf - nectarlink.db nectarlink.db-wal 2>/dev/null'", raw=True)
    with tarfile.open(fileobj=io.BytesIO(packed)) as archive:
        for name in archive.getnames():
            (copy / Path(name).name).write_bytes(archive.extractfile(name).read())
    connection = sqlite3.connect(copy / "nectarlink.db")
    try:
        pcs = connection.execute("SELECT hex(id), name FROM peers ORDER BY id").fetchall()
        history = connection.execute("SELECT count(*) FROM timeline").fetchone()[0]
    finally:
        connection.close()
    return pcs, history


# ---- The command-line node ----


class Pc:
    """A `nectarlink daemon` with a data folder and a port of its own."""

    def __init__(self, folder, name, port):
        self.name, self.port = name, port
        self.data = WORK / folder / "data"
        self.received = WORK / folder / "received"
        self.log = LOGS / f"{folder}.log"
        self.process = None

    def start(self):
        for folder in (self.data, self.received):
            folder.mkdir(parents=True, exist_ok=True)
        self.data.chmod(0o700)
        config = self.data.parent / "node.toml"
        config.write_text(
            f'name = "{self.name}"\nport = {self.port}\nlan = false\n[files]\nfolder = "{self.received}"\n',
            encoding="utf-8",
        )
        since = self.log.stat().st_size if self.log.exists() else 0
        with self.log.open("ab") as log:
            # Its own session and files: it goes on after this step ends.
            self.process = subprocess.Popen(
                [CLI, "--data-dir", self.data, "--log", "info", "daemon", "--config", config],
                stdin=subprocess.DEVNULL,
                stdout=log,
                stderr=log,
                start_new_session=True,
            )
        wait_for(f"{self.name} is on", 60, lambda: b"NectarLink is running as" in self.log.read_bytes()[since:], app=False)

    def run(self, *args, timeout=60):
        """The command's exit code and what it said."""
        try:
            done = subprocess.run(
                [CLI, "--data-dir", self.data, *args],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired as late:
            return None, (late.stdout or b"").decode("utf-8", "replace")
        return done.returncode, done.stdout.decode("utf-8", "replace")

    def stop(self):
        self.run("stop")
        wait_for(f"{self.name} is off", 30, lambda: self.run("status")[0] == 1, app=False)
        # It answers no more a moment before it lets go of its data folder, and one
        # started in between ends at once.
        if self.process:
            self.process.wait(timeout=30)

    def phones(self):
        return devices_in(self.run("devices")[1])

    def online(self):
        """The ID of its only phone, if that's connected."""
        phones = self.phones()
        return phones[0][2] if len(phones) == 1 and phones[0][1] else None

    def send(self, phone, file, seconds):
        """Sends `file` until it's on the phone, as sent."""
        said = ""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            code, said = self.run("send", phone, str(file), timeout=max(5, end - time.monotonic()))
            no_crash()
            if code == 0:
                there = f"sha256sum '{RECEIVED}/{file.name}'"
                wait_for(
                    f"{file.name} is on the phone, with its name and contents",
                    20,
                    lambda: shell(there, ok=False).split(" ")[0] == sha256(file),
                )
                return
            time.sleep(2)
        raise Failed(f"{file.name} didn't reach the phone within {seconds} s: {said.strip()[-300:]}")


def sha256(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def new_file(name, size):
    file = WORK / name
    file.write_bytes(os.urandom(size))
    return file


def pair(pc, compare):
    """Pairs through a link opened on the phone. 0.1.7 has no code to `compare` then."""
    log = LOGS / f"{pc.name.replace(' ', '-')}-pair.log"
    with log.open("wb") as out:
        pairing = subprocess.Popen(
            [CLI, "--data-dir", pc.data, "pair"], stdin=subprocess.PIPE, stdout=out, stderr=out
        )

    def said():
        return log.read_text(encoding="utf-8", errors="replace")

    try:
        link = wait_for(
            "the PC shows a pairing link", 30, lambda: re.search(r'join "(nectarlink://pair\?[^"\s\']+)"', said()), app=False
        )[1]
        shell(f"am start -W -a android.intent.action.VIEW -d '{with_host_address(link, pc.port)}' {APP}")
        asks = re.compile(r"Pair from a link\?|Pair with .+\?")
        wait_for("the app asks about the link", 60, lambda: any(asks.fullmatch(text) for text in labels()))
        tap_until("Pair", "the question is answered", 30, lambda texts: not any(asks.fullmatch(text) for text in texts))
        if compare:
            shown = wait_for("the PC shows a code", 60, lambda: re.search(r"show (\d{3}) (\d{3})\?", said()))
            code = shown[1] + shown[2]
            on_phone = wait_for("the phone shows a code", 30, lambda: code_on(labels()))
            check(on_phone == code, "it's the same code")
            pairing.stdin.write(b"y\n")
            pairing.stdin.flush()
            tap_until("Codes match", "the phone's code is confirmed", 30, lambda texts: "Codes match" not in texts)
        wait_for("the PC says it's paired", 60, lambda: pairing.poll() is not None)
        check(pairing.returncode == 0 and "Paired with" in said(), "pairing went well on the PC")
    finally:
        if pairing.poll() is None:
            pairing.kill()
        pairing.stdin.close()
    return wait_for("the PC lists the phone as connected", 60, pc.online)


# ---- The steps ----


def boot():
    check(os.access("/dev/kvm", os.R_OK | os.W_OK), "this machine can run the emulator in hardware (/dev/kvm)")
    subprocess.run(
        ["avdmanager", "create", "avd", "--force", "--name", "nectarlink", "--package", IMAGE, "--device", "pixel_5"],
        input=b"no\n",
        check=True,
    )
    options = "-no-window -gpu swiftshader_indirect -no-snapshot -no-audio -no-boot-anim -camera-back none -camera-front none"
    log = LOGS / "emulator.log"
    with log.open("wb") as out:
        emulator = subprocess.Popen(
            [
                Path(os.environ["ANDROID_HOME"]) / "emulator" / "emulator",
                *("-avd", "nectarlink", "-port", str(PORT), "-cores", "4", "-memory", "4096"),
                *options.split(),
            ],
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=out,
            start_new_session=True,
        )

    def booted():
        if emulator.poll() is not None:
            raise Failed(f"the emulator ended: {log.read_text(errors='replace')[-1500:]}")
        return shell("getprop sys.boot_completed", ok=False).strip() == "1"

    wait_for("Android is up", 420, booted, every=3, app=False)

    def quiet():
        load = shell("cat /proc/loadavg", ok=False).split(" ")[0]
        return bool(load) and float(load) < 6

    # A slow start after this isn't the app's: Android still sets itself up.
    try:
        wait_for("Android has settled", 180, quiet, every=5, app=False)
    except Failed as busy:
        print(f"::notice::{busy}, going on", flush=True)
    for scale in ("window_animation_scale", "transition_animation_scale", "animator_duration_scale"):
        shell(f"settings put global {scale} 0")
    # Another app's "isn't responding" would cover ours. Our crashes are read from the log.
    shell("settings put global hide_error_dialogs 1")
    shell("svc power stayon true")
    shell("locksettings set-disabled true", ok=False)
    shell("wm dismiss-keyguard", ok=False)
    check(shell("getprop ro.build.version.sdk").strip() == "31", "it's Android 12")
    check(shell("su 0 id -u").strip() == "0", "the app's own files can be read")
    print(f"It runs apps for {shell('getprop ro.product.cpu.abilist').strip()}", flush=True)


def start():
    fresh("new.apk")
    open_app()
    wait_for("the core is ready and setup shows", 240, lambda: "Skip setup" in labels())
    check(shell(f"su 0 ls {CORE}/identity.key", ok=False).strip(), "the phone has its key")
    stays_up(30)
    through_setup()
    shell(f"am force-stop {APP}")
    wait_for("the app is closed", 15, lambda: not app_pid())
    open_app()
    wait_for("it opens again, past setup", 120, lambda: (now := labels()) and "Skip setup" not in now)
    stays_up(15)


def update():
    abis = shell("getprop ro.product.cpu.abilist").strip()
    check("arm64-v8a" in abis.split(","), f"this Android runs the published APK's ARM libraries ({abis})")
    fresh("old.apk", "--abi", "arm64-v8a")
    open_app()
    through_setup()
    pc = Pc("upgrade-pc", "Upgrade PC", 47731)
    pc.start()
    phone = pair(pc, compare=False)
    pc.send(phone, new_file("before-update.pdf", 300_000), 120)
    pcs, history = wait_for("0.1.7 has the PC and the file in its database", 30, lambda: (d := database())[0] and d[1] and d)
    before = app_pid()

    install("new.apk", "-r")
    check(installed_abi() == "x86_64", "the new build is the one installed")
    # Nothing opens the app here: Android tells it that it was updated, and it goes on from there.
    trouble = None
    try:
        pc.send(phone, new_file("after-update.pdf", 300_000), 150)
        check(app_pid() != before, "the updated app came back by itself and took a file")
    except Failed as why:
        no_crash()
        trouble = f"it didn't come back by itself after the update ({why})"
        print(f"::warning::{trouble}; opening it", flush=True)
    open_app()
    wait_for("it opens past setup", 120, lambda: (now := labels()) and "Skip setup" not in now)
    wait_for("the PC has the same phone, connected", 120, lambda: pc.online() == phone)
    pcs_now, history_now = database()
    check(pcs_now == pcs, f"its paired PC is the same ({len(pcs)})")
    check(history_now >= history, f"its history is still there ({history} before, {history_now} now)")
    stays_up(15)
    pc.stop()
    if trouble:
        raise Failed(trouble)


def pairing():
    fresh("new.apk")
    open_app()
    through_setup()
    pc = test_pc()
    pc.start()
    phone = pair(pc, compare=True)
    shell(f"am force-stop {APP}")
    wait_for("the PC notices the phone is gone", 120, lambda: not pc.online())
    open_app()
    wait_for("the phone connects again after its restart", 120, lambda: pc.online() == phone)
    pc.stop()
    pc.start()
    wait_for("and after the PC's", 180, lambda: pc.online() == phone)


def test_pc():
    return Pc("test-pc", "Test PC", 47732)


def files():
    pc = test_pc()
    phone = wait_for("the phone is connected", 60, pc.online)
    pc.send(phone, new_file("from-pc.mkv", 5_000_000), 120)

    file = new_file("from-phone.pdf", 5_000_000)
    there = f"/sdcard/Download/{file.name}"
    adb("push", str(file), there)
    shell(f"am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://{there}", ok=False)
    query = f"content query --uri content://media/external/file --projection _id --where \"_display_name='{file.name}'\""
    number = wait_for("Android lists the file", 60, lambda: re.search(r"_id=(\d+)", shell(query, ok=False)))[1]
    uri = f"content://media/external/file/{number}"
    # As the share sheet starts it, with the right to read this one file.
    shell(
        f"am start -W -n {SEND} -a android.intent.action.SEND -t application/pdf -d {uri} "
        f"--eu android.intent.extra.STREAM {uri} --grant-read-uri-permission"
    )
    arrived = wait_for(
        "the shared file is on the PC", 120, lambda: next((f for f in pc.received.rglob(file.name) if sha256(f) == sha256(file)), None)
    )
    check(arrived.name == file.name, "with its name and contents")
    stays_up(5)


def killed():
    pc = test_pc()
    phone = wait_for("the phone is connected", 60, pc.online)
    shell("input keyevent HOME")
    time.sleep(5)
    before = app_pid()
    check(before, "the app runs in the background")
    shell(f"am kill {APP}")
    time.sleep(3)
    if app_pid() == before:
        # `am kill` leaves an app with a foreground service alone. Short of memory, Android
        # doesn't, and ends it like this.
        print("`am kill` left it running, as it has a foreground service: ending its process", flush=True)
        shell(f"su 0 kill -9 {before}")
    # Nothing opens the app here.
    wait_for("Android starts it again by itself", 120, lambda: (now := app_pid()) and now != before)
    # The PC may not have noticed that it was gone, so being listed as connected says nothing yet.
    pc.send(phone, new_file("after-kill.pdf", 300_000), 180)
    wait_for("the PC sees the same phone again", 60, lambda: pc.online() == phone)
    stays_up(15)


def device_tests():
    sources = Path(__file__).resolve().parents[2] / "android" / "app" / "src" / "androidTest"
    expected = sum(len(re.findall(r"^\s*@Test\b", f.read_text(encoding="utf-8"), re.MULTILINE)) for f in sources.rglob("*.kt"))
    fresh("debug.apk", "-t")
    install("tests.apk", "-t")
    output = shell(f"am instrument -w -r {APP}.test/androidx.test.runner.AndroidJUnitRunner", ok=False, timeout=600)
    (LOGS / "device-tests.txt").write_text(output, encoding="utf-8")
    results = results_in(output)
    for name, code in results.items():
        print(f"  {name}: { {0: 'passed', -3: 'ignored', -4: 'skipped'}.get(code, 'failed')}", flush=True)
    failed = [name for name, code in results.items() if code not in (0, -3, -4)]
    if failed or "INSTRUMENTATION_CODE: -1" not in output:
        print(output[-6000:], flush=True)
        raise Failed(f"device tests failed: {', '.join(failed) or 'the app or the run ended early'}")
    check(len(results) == expected, f"all {expected} device tests were run ({len(results)})")
    skipped = {name for name, code in results.items() if code != 0}
    for name in sorted(skipped):
        print(f"::notice::device test skipped, this emulator lacks what it needs: {name}", flush=True)
    check(skipped <= MAY_SKIP, "none was skipped that can run here")


STEPS = {
    "boot": boot,
    "start": start,
    "update": update,
    "pair": pairing,
    "files": files,
    "killed": killed,
    "device-tests": device_tests,
}


def keep_evidence(step):
    """What the screen and Android's log had when `step` failed."""
    try:
        print("On the screen: " + " | ".join(labels())[:1500], flush=True)
        (LOGS / f"{step}.png").write_bytes(adb("exec-out", "screencap", "-p", ok=False, raw=True))
        (LOGS / f"{step}-logcat.txt").write_bytes(adb("logcat", "-b", "all", "-d", ok=False, raw=True))
        for line in adb("logcat", "-b", "crash", "-d", ok=False).splitlines()[-60:]:
            print(f"  {line}", flush=True)
    except (OSError, Failed, subprocess.SubprocessError) as e:
        print(f"Couldn't keep all of it: {e}", flush=True)


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in STEPS:
        raise SystemExit(__doc__)
    step = sys.argv[1]
    LOGS.mkdir(parents=True, exist_ok=True)
    os.environ["PATH"] += f"{os.pathsep}{os.environ['ANDROID_HOME']}/platform-tools"
    try:
        STEPS[step]()
    except (Failed, OSError, subprocess.SubprocessError, sqlite3.Error, tarfile.TarError) as e:
        first, *more = str(e).splitlines() or [repr(e)]
        print(f"::error::{step}: {first}", flush=True)
        print("\n".join(more), flush=True)
        keep_evidence(step)
        raise SystemExit(1) from None
    print(f"PASS: {step}", flush=True)


if __name__ == "__main__":
    main()
