# Performance and reliability runners

Repeatable measurements for the refactor's performance program (SPEC §7). They run from the
outside: none of them changes app code, and the app needs nothing turned on for them beyond what
it already logs. Each one takes `--help`, needs no
secrets, and writes its results under a folder you give it.

| Horizon | What | Runner | Where it runs |
| :-- | :-- | :-- | :-- |
| H4 | Allocations per packet on the mirror receive path | `core/nectarlink-core/tests/perf_benches.rs` (`mirror_receive_allocations`) | any PC, release build |
| W0 | Contended store workload | `perf_benches.rs` (`contended_store_workload`) | any PC, release build |
| H9, H9b | Desktop startup time, idle CPU, memory on every page | `desktop-startup-memory.ps1` | Windows, a built app |
| H12 | Phone battery while connected and idle | `phone-battery-idle.py` | a test phone over adb |
| H13 | Reconnect time after real events | `reconnect-times.py` | the PC's log, plus you |
| H14 | Crash and hang classes, last 30 days | `crash-classes.py` | anywhere with `gh` |
| H15 | Flaky CI jobs and tests, CI time | `ci-flakes.py` | anywhere with `gh` |

## Ground rules

- **Test instances only.** The desktop runner always uses its own data folder. The phone runner
  needs an explicit `--serial` and resets that phone's battery stats: use a test phone or the
  emulator, never someone's daily phone.
- **Tiers (SPEC §7.1).** Emulator battery and radio numbers, and loopback timings, never stand in
  for a physical phone or a real network. The phone runner warns when it sees an emulator.
- **Paired runs.** Measure the base and the candidate alternately with matched builds, on mains
  power, with no build running. One warm-up, then at least 5 runs (3 for hour-long battery runs).
  Report median and range; p95 only from 100 or more events.
- **Record the setup:** both SHAs, the command, the build profile, the machine and, for a phone,
  its model, Android version and network. The desktop runner and the phone runner save most of
  this themselves.
- **Raw output stays out of Git.** Point `--out` outside the repo, or under `target\`.

## Core probes (`perf_benches.rs`)

```powershell
cargo test --release -p nectarlink-core --features perf-tests --test perf_benches -- --ignored --nocapture --test-threads 1
```

Both tests take a few seconds and use fixed seeds. Every result is one line,
`[PERF] bench=<name> key=value ...`, so `Select-String '\[PERF\]'` or `grep` picks them out.

**`bench=mirror_rx`**, one line per stream profile and read size. The profiles are 1080p60
(8 Mbit/s), 1080p120 (12 Mbit/s), both with a keyframe every 2 s, and 10 ms PCM sound. The read
sizes are 1,200 bytes (a QUIC packet) and 16 KiB. Packets go through `read_video_packet` behind
the same `BufReader` capacity the core uses.

| Key | Meaning |
| :-- | :-- |
| `allocs_per_packet`, `reallocs_per_packet`, `alloc_bytes_per_packet` | What the receive path allocates. Exact, not timed. |
| `ns_per_packet_median` (`_min`, `_max`) | Time to read one packet, over 5 passes. |
| `alloc_time_pct` | Share of that time spent inside the allocator, less the clock's own cost (`clock_ns`). |
| `reused_ns_per_packet_median`, `reuse_saving_pct` | The same stream read into one reused buffer, a stand-in for a pool. The saving includes page faults on fresh memory, which `alloc_time_pct` can't see. |
| `reused_allocs` | Allocations of that reused reader: the end-of-stream error only. |

These numbers cover parsing only. The receive thread also decrypts, reassembles and hands frames
to the decoder, so they bound the allocation share from above. H4 starts only if a WPR or
`perf` profile of the real receive or sender thread shows allocation at 5% or more of its CPU.

**`bench=store_contended`** and **`bench=store_contended_op`**: the same 2,400 store-backed
`Node` calls run from 1, 2, 4 and 8 threads. The calls are timeline pages, searches and inserts,
device toggle reads and writes, and the send queue. Each phase starts a fresh node with 2,000
timeline rows. The output gives the phase's wall time and calls per second, then per call kind
the median, p95 (from 100 calls up) and worst latency. If calls per second stay flat as threads
are added while p95 grows, the calls are queuing on the store's one connection.
Time spent waiting for the lock versus holding it comes from the Core lane's lock probe inside
`store.rs` (same `perf-tests` feature), not from here. Core-only numbers are never reported as
app results.

## Desktop startup and memory (H9, H9b)

```powershell
# A debug build can open every page from outside:
.\scripts\perf\desktop-startup-memory.ps1 -Exe target\debug\nectarlink-desktop.exe -OutDir $env:TEMP\nl-h9-debug

# A release build (what ships, so the one to quote) can open Timeline, Guide and Settings only:
.\scripts\perf\desktop-startup-memory.ps1 -Exe target\package\Nectarlink\nectarlink-desktop.exe -OutDir $env:TEMP\nl-h9

# Every page on a release build: you click, it measures.
.\scripts\perf\desktop-startup-memory.ps1 -Exe target\package\Nectarlink\nectarlink-desktop.exe -OutDir $env:TEMP\nl-h9b -Navigation manual

# Tray start:
.\scripts\perf\desktop-startup-memory.ps1 -OutDir $env:TEMP\nl-h9-tray -Minimized
```

Startup is measured two ways. `window_ms` runs from process creation to the main window
existing, which needs nothing from the app. `cold_start_first_frame_ms` comes from the app's own
`[PERF] cold_start_first_frame_ms=<ms>` log line, which counts from the start of `main` to the
first frame. That line arrives with `W0-TOOLS`; before then, its column is empty. Any other
`[PERF] name=<number>` line the app writes becomes a column too.

Memory is sampled on Home after `-SettleSeconds`, after each page, and after the last page
(`all_pages_ws_mb`, `all_pages_private_mb`: the H9b numbers). Idle CPU is the app's CPU time over
`-IdleSeconds` on Home, as a percent of one core.

The app opens pages from outside through `--task`: `page:<name>` in debug builds, and
`open-timeline`, `open-guide` and `open-settings` in release builds. To visit every page on a
release build, use `-Navigation manual` and open each page when asked. The page list is
`pageKeys` in `desktop/app/qml/MainWindow.qml`: Home, Notifications, Timeline, Chat, Messages,
Calls, Photos, Apps, Deck, Guide and Settings (11, not the 14 `performance-budgets.md`
mentions). Pages that need a paired phone show their empty state on a fresh data folder. To
measure them filled, pair a test phone with the instance first and reuse its folder.

## Phone battery while connected (H12)

Pair a test phone with a test PC instance and let it connect over Wi-Fi. Then do one of these:

```powershell
# On USB the whole time (the phone is told it's unplugged meanwhile). Quick, less honest.
python scripts\perf\phone-battery-idle.py run --serial <serial> --minutes 60 --out C:\perf\h12-awake

# Off USB the whole time (the result to quote):
python scripts\perf\phone-battery-idle.py start --serial <serial> --out C:\perf\h12-asleep
#   unplug, leave it screen-off for an hour, plug back in
python scripts\perf\phone-battery-idle.py collect --serial <serial> --out C:\perf\h12-asleep
```

Run it twice: once with the PC awake, and once with the PC asleep for the hour. `summary.json`
holds:

- time on battery and screen-on time;
- mobile radio and Wi-Fi active, Rx and Tx times;
- kernel wakeup reasons and their counts;
- the app's wakeup alarms and its own Wi-Fi packets (from batterystats);
- the whole phone's Wi-Fi packets (from `/proc/net/dev`).

The full `dumpsys` outputs sit beside it. With a 5 s QUIC keepalive, expect roughly 720 or more
packets each way per hour from the keepalive alone.

## Reconnect time (H13)

The end point is the core's `connected` log line (`nectarlink_core::node: connected peer=...`).
The core writes it once the peer has authenticated (the Hello exchange), before any request
travels over the new session. The start point is a marker you drop at the moment of the event,
with the PC's clock:

```powershell
python scripts\perf\reconnect-times.py mark --markers C:\perf\h13\markers.txt --event wifi-change
```

Then, once the cycles are done:

```powershell
python scripts\perf\reconnect-times.py analyze --markers C:\perf\h13\markers.txt `
    --log "C:\perf\h13-data\logs\nectarlink*.log" --out C:\perf\h13 --windows-resume
```

Each marker is paired with the first `connected` line after it, before the next marker or
`--timeout`. If the session never dropped, the marker counts as `kept`, with no time. If it
dropped and never came back, it counts as `not-reconnected`. When the test PC has more than one
device, pass `--peer <short id>`. If the desktop log uses `RUST_LOG` or a detailed log, the line
format is the same.

The procedure, 20 cycles of each, on a physical phone and a real LAN, with the PC instance
running on its own `--data-dir`. Wait until the device shows as connected before each cycle.

1. **Wi-Fi change (`wifi-change`).** Switch the phone to another Wi-Fi network on the same LAN,
   or the PC (`netsh wlan connect name=<other>`), and mark at the moment you switch. Switch back
   for the next cycle.
2. **PC sleep and resume (`pc-resume`).** Put the PC to sleep (Start, Power, Sleep), wait at
   least a minute, and wake it. `--windows-resume` reads each wake time from the System log
   (Power-Troubleshooter event 1), so no marker is needed. That time is when Windows logged the
   wake, slightly after the hardware woke.
3. **Phone Doze exit (`doze-exit`).** Leave the phone unplugged and screen-off until it dozes
   (`adb shell dumpsys deviceidle get deep` says `IDLE`; on a test phone, `adb shell dumpsys
   deviceidle force-idle` gets there sooner but is not the real thing, so label those runs).
   Mark, then wake the phone with the power button.
4. **USB unplug and replug (`usb-replug`).** With the phone connected over USB only (Wi-Fi
   off), unplug the cable for 10 s, then mark and plug it back in.

The 100 scripted fault cycles that guard H13 in CI are separate (SPEC §7.3).

## Crash classes (H14)

```powershell
python scripts\perf\crash-classes.py --out C:\perf\h14 --days 30
```

This reads the issues the report worker files for crashes: label `crash`, titled
`[<Area>] Crash <sig>`. The worker opens a new issue for a signature whose old one was closed,
so the summary groups by signature across issues. It ranks signatures by their all-time report
tally, which the worker keeps in an edited comment. Some issues carry a "Same crash as #N" note,
and those signatures are merged into one class. Where a top frame names a Kotlin class or a
source path in this repo, the `File` column maps it, so you can check it against the files this
PR touches. The count of reports inside the window is a lower bound: plain repeats only raise
the all-time tally.

## Flaky CI (H15)

```powershell
python scripts\perf\ci-flakes.py --out C:\perf\h15 --limit 50
```

This looks at the last 50 runs of the `CI` workflow on `main` (`--workflow` changes that; most
`main` runs are the comment guard and Canary). It finds jobs that failed and then passed on the
same commit, either in a re-run (every attempt's jobs are read) or in another run. For each
failed job it reads the log for failed test names (libtest, nextest, Gradle, Qt Quick Test) and
the first `##[error]` line. A failed job with an error but no failed test usually failed on
infrastructure. The summary also gives the wall time of green runs and each job's median
duration, for the critical path.
