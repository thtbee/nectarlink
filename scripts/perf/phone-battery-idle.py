# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Phone battery while connected and idle (H12): resets the phone's battery
stats, leaves it screen-off for N minutes while NectarLink stays connected,
then saves what woke it and what went over Wi-Fi.

Use a test phone or an emulator, never someone's daily phone: resetting
batterystats wipes the phone's own battery history. --serial is required so
the script can't pick a phone by itself. Emulator numbers say nothing about
radio power (SPEC §7.1, Tier C); the script says so when it sees one.

    # One step, the phone stays on USB (it is told it's unplugged meanwhile):
    python scripts/perf/phone-battery-idle.py run --serial <serial> --minutes 60 --out <dir>

    # Two steps, the phone off USB for the whole wait (the honest way):
    python scripts/perf/phone-battery-idle.py start --serial <serial> --out <dir>
    #   ...unplug, wait N minutes with the screen off, plug back in...
    python scripts/perf/phone-battery-idle.py collect --serial <serial> --out <dir>

Saved in --out: the full `dumpsys batterystats` text and `--checkin` output,
`dumpsys wifi` and /proc/net/dev before and after, device facts, and
`summary.json` with the numbers this run is for: radio and Wi-Fi active
times, kernel wakeup reasons, the app's wakeup alarms and wake locks, and Wi-Fi
packets (the whole phone's from /proc/net/dev, the app's from batterystats).
Parsing is best effort across Android versions; the raw files are the record.
Needs only adb on PATH; no secrets.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import subprocess
import sys
import time
from pathlib import Path

PACKAGE = "app.nectarlink"


def adb(serial: str, *args: str, check: bool = True) -> str:
    proc = subprocess.run(
        ["adb", "-s", serial, *args], capture_output=True, text=True, encoding="utf-8", errors="replace"
    )
    if check and proc.returncode != 0:
        raise SystemExit(f"adb {' '.join(args)} failed: {proc.stderr.strip()}")
    return proc.stdout


def shell(serial: str, command: str, check: bool = True) -> str:
    return adb(serial, "shell", command, check=check)


def connected_serials() -> list[str]:
    proc = subprocess.run(["adb", "devices"], capture_output=True, text=True)
    if proc.returncode != 0:
        raise SystemExit("adb isn't working: is it on PATH?")
    return [line.split()[0] for line in proc.stdout.splitlines()[1:] if line.strip().endswith("device")]


def device_facts(serial: str, package: str) -> dict:
    prop = lambda name: shell(serial, f"getprop {name}", check=False).strip()  # noqa: E731
    pkg = shell(serial, f"dumpsys package {package}", check=False)
    uid = re.search(r"userId=(\d+)", pkg)
    version = re.search(r"versionName=(\S+)", pkg)
    facts = {
        "serial": serial,
        "model": prop("ro.product.model"),
        "manufacturer": prop("ro.product.manufacturer"),
        "android": prop("ro.build.version.release"),
        "sdk": prop("ro.build.version.sdk"),
        "build": prop("ro.build.fingerprint"),
        "emulator": prop("ro.kernel.qemu") == "1" or prop("ro.boot.qemu") == "1" or "generic" in prop("ro.product.device"),
        "package": package,
        "package_uid": int(uid.group(1)) if uid else None,
        "package_version": version.group(1) if version else None,
    }
    return facts


def check_device(serial: str) -> None:
    serials = connected_serials()
    if serial not in serials:
        raise SystemExit(f"{serial} isn't connected (adb sees: {', '.join(serials) or 'nothing'})")


def snapshot(serial: str, out: Path, tag: str) -> None:
    (out / f"net-dev-{tag}.txt").write_text(shell(serial, "cat /proc/net/dev", check=False), encoding="utf-8")
    (out / f"dumpsys-wifi-{tag}.txt").write_text(shell(serial, "dumpsys wifi", check=False), encoding="utf-8")


def wlan_packets(text: str) -> dict | None:
    """rx/tx bytes and packets of the Wi-Fi interface in /proc/net/dev."""
    for line in text.splitlines():
        name, _, rest = line.partition(":")
        if name.strip() in ("wlan0", "wlan1") and rest:
            f = rest.split()
            return {"iface": name.strip(), "rx_bytes": int(f[0]), "rx_packets": int(f[1]),
                    "tx_bytes": int(f[8]), "tx_packets": int(f[9])}
    return None


DURATION = re.compile(r"(?:(\d+)d\s*)?(?:(\d+)h\s*)?(?:(\d+)m\s*)?(?:(\d+)s\s*)?(?:(\d+)ms)?")


def duration_ms(text: str) -> int | None:
    m = DURATION.match(text.strip())
    if not m or not any(m.groups()):
        return None
    d, h, mi, s, ms = (int(g) if g else 0 for g in m.groups())
    return (((d * 24 + h) * 60 + mi) * 60 + s) * 1000 + ms


# Whole-phone lines in "Statistics since last charge".
GLOBAL_KEYS = [
    "Time on battery", "Screen on", "Screen off discharge", "Mobile radio active", "Wifi on", "Wifi running",
    "WiFi Rx time", "WiFi Tx time", "WiFi Idle time", "WiFi Sleep time", "Wifi Rx time", "Wifi Tx time",
    "Wifi Idle time", "Device light idling", "Device full idling", "Idle mode light time", "Idle mode full time",
    "Connectivity changes", "Total full wakelock time", "Total partial wakelock time",
]


def parse_batterystats(text: str, uid: int | None) -> dict:
    out: dict = {"global": {}, "app": {}}
    for line in text.splitlines():
        stripped = line.strip()
        for key in GLOBAL_KEYS:
            if stripped.startswith(key + ":") and key not in out["global"]:
                value = stripped[len(key) + 1 :].strip()
                out["global"][key] = {"text": value, "ms": duration_ms(value)}
    if uid is not None:
        # The app's section: "  u0a123:" up to the next uid header.
        name = f"u0a{uid - 10000}" if uid >= 10000 else str(uid)
        m = re.search(rf"^\s+{re.escape(name)}:\s*$(.*?)(?=^\s+u\d+a\d+:\s*$|^\s+\d+:\s*$|\Z)", text, re.M | re.S)
        if m:
            section = m.group(1)
            keep = [
                l.strip() for l in section.splitlines()
                if re.search(r"Wi-?Fi|Wifi|Wake lock|Wakeup alarm|wakeup|Mobile network|Foreground|Cpu times|Network", l)
            ]
            out["app"]["lines"] = keep[:80]
            net = re.search(r"Wi-Fi network: (.+?) received, (.+?) sent \(packets (\d+) received, (\d+) sent\)", section)
            if net:
                out["app"]["wifi_packets_rx"] = int(net.group(3))
                out["app"]["wifi_packets_tx"] = int(net.group(4))
            alarms = [int(n) for n in re.findall(r"Wakeup alarm .*?: (\d+) times", section)]
            out["app"]["wakeup_alarms"] = sum(alarms)
    return out


def parse_checkin(text: str, uid: int | None) -> dict:
    """Kernel wakeup reasons ("wr"), the app's wakeup alarms ("wua") and network ("nt")."""
    wakeups = 0
    reasons: dict[str, int] = {}
    app_alarms = 0
    app_net = None
    for line in text.splitlines():
        f = line.split(",")
        if len(f) < 5 or f[2] != "l":
            continue
        kind = f[3]
        if kind == "wr" and len(f) >= 7:
            count = int(f[-1]) if f[-1].isdigit() else 0
            wakeups += count
            reasons[f[4].strip('"')] = reasons.get(f[4].strip('"'), 0) + count
        if uid is not None and f[1] == str(uid):
            if kind == "wua" and f[-1].isdigit():
                app_alarms += int(f[-1])
            if kind == "nt":
                nums = [int(x) if x.lstrip("-").isdigit() else 0 for x in f[4:]]
                if len(nums) >= 8:
                    app_net = {
                        "mobile_rx_bytes": nums[0], "mobile_tx_bytes": nums[1],
                        "wifi_rx_bytes": nums[2], "wifi_tx_bytes": nums[3],
                        "mobile_rx_packets": nums[4], "mobile_tx_packets": nums[5],
                        "wifi_rx_packets": nums[6], "wifi_tx_packets": nums[7],
                    }
    top = dict(sorted(reasons.items(), key=lambda kv: -kv[1])[:15])
    return {"kernel_wakeups": wakeups, "top_wakeup_reasons": top, "app_wakeup_alarms": app_alarms, "app_network": app_net}


def plug_back_in(serial: str) -> None:
    """Undoes `dumpsys battery unplug`, or says how to when the phone can't be reached."""
    try:
        shell(serial, "dumpsys battery reset")
    except (SystemExit, OSError, subprocess.SubprocessError) as err:
        print(f"warning: the phone may still show the wrong battery state ({err}). Connect it and run:\n"
              f"  adb -s {serial} shell dumpsys battery reset", file=sys.stderr)


def begin(serial: str, out: Path, package: str, keep_power: bool) -> dict:
    check_device(serial)
    out.mkdir(parents=True, exist_ok=True)
    facts = device_facts(serial, package)
    if facts["emulator"]:
        print("warning: this is an emulator; its battery and radio numbers are not real (Tier C needs a phone)")
    if facts["package_uid"] is None:
        print(f"warning: {package} isn't installed on {serial}; only whole-phone numbers will be saved")
    print(f"phone: {facts['manufacturer']} {facts['model']}, Android {facts['android']} ({serial})")
    if not keep_power:
        shell(serial, "dumpsys battery unplug")
    shell(serial, "dumpsys batterystats --reset")
    snapshot(serial, out, "before")
    state = {"started_at": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"), "facts": facts,
             "simulated_unplug": not keep_power}
    (out / "state.json").write_text(json.dumps(state, indent=2), encoding="utf-8")
    # Screen off: the run is about a phone in a pocket.
    shell(serial, "input keyevent KEYCODE_SLEEP", check=False)
    return state


def finish(serial: str, out: Path) -> dict:
    check_device(serial)
    state_path = out / "state.json"
    if not state_path.exists():
        raise SystemExit(f"{state_path} is missing: run `start` (or `run`) with the same --out first")
    state = json.loads(state_path.read_text(encoding="utf-8"))
    facts = state["facts"]
    snapshot(serial, out, "after")
    stats = shell(serial, "dumpsys batterystats")
    checkin = shell(serial, "dumpsys batterystats --checkin", check=False)
    (out / "batterystats.txt").write_text(stats, encoding="utf-8")
    (out / "batterystats-checkin.txt").write_text(checkin, encoding="utf-8")
    if state.get("simulated_unplug"):
        plug_back_in(serial)

    before = wlan_packets((out / "net-dev-before.txt").read_text(encoding="utf-8"))
    after = wlan_packets((out / "net-dev-after.txt").read_text(encoding="utf-8"))
    wifi = None
    if before and after:
        wifi = {k: after[k] - before[k] for k in ("rx_bytes", "rx_packets", "tx_bytes", "tx_packets")}
        wifi["iface"] = after["iface"]
    ended = dt.datetime.now(dt.timezone.utc)
    minutes = (ended - dt.datetime.fromisoformat(state["started_at"])).total_seconds() / 60
    summary = {
        "started_at": state["started_at"],
        "ended_at": ended.isoformat(timespec="seconds"),
        "minutes": round(minutes, 1),
        "device": facts,
        "simulated_unplug": state.get("simulated_unplug"),
        "phone_wifi_interface_delta": wifi,
        "batterystats": parse_batterystats(stats, facts.get("package_uid")),
        "checkin": parse_checkin(checkin, facts.get("package_uid")),
    }
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    g = summary["batterystats"]["global"]
    c = summary["checkin"]
    print(f"{summary['minutes']} min on {facts['model']} ({'emulator' if facts['emulator'] else 'phone'})")
    for key in ("Time on battery", "Screen on", "Mobile radio active", "Wifi on", "Wifi running", "WiFi Rx time", "WiFi Tx time"):
        if key in g:
            print(f"  {key}: {g[key]['text']}")
    print(f"  kernel wakeups: {c['kernel_wakeups']}, app wakeup alarms: {c['app_wakeup_alarms']}")
    if wifi:
        print(f"  phone Wi-Fi packets: {wifi['rx_packets']} in, {wifi['tx_packets']} out")
    if c["app_network"]:
        n = c["app_network"]
        print(f"  {facts['package']} Wi-Fi packets: {n['wifi_rx_packets']} in, {n['wifi_tx_packets']} out")
    print(f"saved to {out}")
    return summary


def main() -> int:
    ap = argparse.ArgumentParser(description="Phone battery while connected and idle (H12), over adb.")
    sub = ap.add_subparsers(dest="cmd", required=True)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--serial", required=True, help="the test phone or emulator (adb devices); never guessed")
    common.add_argument("--out", required=True, help="directory for this run's files")
    common.add_argument("--package", default=PACKAGE, help=f"app package (default {PACKAGE})")

    run = sub.add_parser("run", parents=[common], help="reset, wait --minutes on USB, collect")
    run.add_argument("--minutes", type=float, default=60, help="how long to wait (default 60)")
    run.add_argument("--keep-usb-power", action="store_true",
                     help="don't tell the phone it's unplugged (then batterystats may not count the time)")
    start = sub.add_parser("start", parents=[common], help="reset and turn the screen off; then unplug")
    sub.add_parser("collect", parents=[common], help="after plugging back in: save and summarize")

    args = ap.parse_args()
    out = Path(args.out)
    if args.cmd == "run":
        try:
            begin(args.serial, out, args.package, args.keep_usb_power)
            print(f"waiting {args.minutes} min; leave the phone alone with NectarLink connected")
            end = time.monotonic() + args.minutes * 60
            while (left := end - time.monotonic()) > 0:
                time.sleep(min(60, left))
                print(f"  {max(0, left - 60) / 60:.0f} min left", flush=True)
            finish(args.serial, out)
        finally:
            # Also after Ctrl+C or a failed command: until this, the phone says it's unplugged.
            if not args.keep_usb_power:
                plug_back_in(args.serial)
    elif args.cmd == "start":
        # Unplugged for real: the phone counts it as on battery by itself.
        begin(args.serial, out, args.package, keep_power=True)
        print("now unplug the phone, leave it screen-off and connected, then plug it back in and run `collect`")
    else:
        finish(args.serial, out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
