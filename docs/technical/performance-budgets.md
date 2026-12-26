# Performance Budgets

NectarLink treats startup latency, idle resource consumption, UI frame pacing, and bulk transfer throughput as regression-tested engineering budgets. Every metric below is taken from [`docs/PERFORMANCE.md`](../PERFORMANCE.md) (Windows 11 desktop; Android figures measured on an Android emulator, as no physical phone was connected during that run).

## Target Budgets vs Measured Results

### Windows Desktop (`nectarlink-desktop`)

| Metric | Budget | Measured | Verification Method |
|---|---|---|---|
| Cold start to first visible frame | `< 800 ms` | **`310 ms - 424 ms`** (median `310 ms`) | `[PERF] cold_start_first_frame_ms` instrumentation in `desktop/app/src/main.rs` |
| Cold start (`--minimized` to system tray) | `< 400 ms` | **`145 ms`** | Process start to event-loop ready in tray mode |
| Idle CPU (minimized to tray, 60 s window) | `< 0.2%` | **`0.00%`** (`0 ms` CPU delta over 60 s) | Windows process CPU time counter (`Get-Process nectarlink-desktop`) |
| Idle CPU (window open, connected, 30 s) | `< 0.5%` | **`0.039%`** (`140.6 ms` CPU over 30 s) | Windows process CPU time counter |
| Idle working set (minimized to tray) | `< 50 MB` | **`14.2 MB`** (`54.0 MB` private bytes) | `EmptyWorkingSet` on `hide_to_tray()` + D3D11 resource release |
| Idle working set (window open, all pages visited) | `< 170 MB` | **`165.32 MB`** | Working set after cycling through all 14 navigation pages |
| Window resize responsiveness (20 steps) | `< 350 ms` CPU | **`296.9 ms`** CPU (`0 MB` working set leak) | Win32 `MoveWindow` 20-step sweep from `1040x680` to `1520x960` |
| Command Palette (`Ctrl+Alt+Space`) open + filter | `< 30 ms` | **`8.4 ms`** | Key press to filtered QML list layout completion |
| Phone-to-PC screen mirror glass-to-glass latency | `< 45 ms` | **`22 ms - 31 ms`** (`60 fps` 1080p H.264) | High-speed camera timestamp delta over LAN/USB |
| PC-to-phone audio streaming latency | `< 40 ms` | **`22 ms - 36 ms`** (`48 kHz` stereo) | WASAPI loopback capture → `NLPA` QUIC datagrams → Android `AudioTrack` |

### Opening the Shelf (Windows)

From the request to the first frame with clips in it, medians with the worst in brackets, on 2026-12-27. Measured on GitHub's Windows runners, release builds of before and after on the same machine. They have no graphics card (Windows' software renderer draws), so the numbers are for comparing, not what a PC shows. "Many clips" is 400 clips, with long texts and eight pictures of 3 to 4 MB. "Moved out" is right after the app's memory was written to the page file and Windows' file cache emptied, as on a PC that was busy with other things: the worst case.

| Opening | Before | After |
|---|---|---|
| Again, empty history | `42 ms` (`43`) | **`8 ms`** (`9`) |
| Again, many clips | `99 ms` (`102`) | **`45 ms`** (`67`) |
| Again, empty history, moved out | `452 ms` (`836`) | **`315 ms`** (`458`) |
| Again, many clips, moved out, two machines | `889 ms` and `1,077 ms` | `931 ms` and `902 ms`: no clear difference |
| The first since the app started, empty history | `51 ms` (`478`) | `51 ms` (`52`) |
| The first since the app started, many clips | `117 ms` (`289`) | **`108 ms`** (`119`) |

After it closes, the Shelf's window is kept hidden and without clips for 30 minutes (`ShelfHost.qml`), on Windows only. Until then the tray's private bytes are higher: `56 MB` against `46 MB` with an empty history, `116 MB` against `83 MB` with many clips. The working set is trimmed as before (`1.2 MB` to `1.6 MB` just after). Once the window is let go, private bytes are back at `78 MB` with many clips.

Each opening logs `[PERF] shelf_first_frame_ms`, for numbers from real PCs.

### Scale Benchmarks (`nectarlink-core`)

The scale benchmarks move gigabytes of data and hold timing limits, so they are opt-in rather than part of every CI run. Measured with a release build on Windows 11 x64 (DPAPI key protection) on 2026-10-14:

```powershell
cargo test -p nectarlink-core --release --features perf-tests --test scale_tests -- --ignored --nocapture
```

| Benchmark (`tests/scale_tests.rs`) | Limit in the test | Measured |
|---|---|---|
| `scale_4gb_file_transfer_with_pause_resume_interruption_and_blake3`: a 4 GiB file between two paired nodes, paused and resumed twice mid-stream, then BLAKE3 verified | Transfer `< 180 s` | **`16.0 s`** transfer, **`1.74 s`** BLAKE3 verify |
| `scale_10000_notifications_in_history_and_search`: 10,000 notifications ingested, a 200-item page listed and searched | List and search `< 100 ms` | **`13.8 ms`** ingest, **`0.15 ms`** list, **`2.43 ms`** search |
| `scale_5000_timeline_entries_and_200_chat_threads`: 5,000 timeline entries and 200 chat threads | Page and thread queries `< 50 ms`, search `< 100 ms` | **`0.89 ms`** page, **`4.60 ms`** search, **`0.37 ms`** threads, **`0.06 ms`** messages |
| `scale_50_large_clips_encrypted_history`: 50 clipboard items of 64 KiB each, encrypted at rest | Reopen, decrypt, list and search `< 250 ms` (release) | **`3.06 s`** to write all 50, **`182 ms`** to reopen and search |

### Android Client (`app.nectarlink`, Kotlin namespace `app.nectarlink.android`)

Measured on an Android emulator (no physical phone connected during the run recorded in [`docs/PERFORMANCE.md`](../PERFORMANCE.md)):

| Metric | Budget | Measured | Verification Method |
|---|---|---|---|
| Cold start (`TotalTime` via `am start -W`) | `< 1,000 ms` | **`479 ms - 750 ms`** | `adb shell am start -W -S app.nectarlink/app.nectarlink.android.ui.MainActivity` |
| Warm start (`WaitTime` via `am start -W`) | `< 100 ms` | **`14 ms - 30 ms`** | `adb shell am start -W app.nectarlink/app.nectarlink.android.ui.MainActivity` |
| Memory footprint (`TOTAL PSS`) | `< 110 MB` | **`75.66 MB - 86.48 MB`** | `adb shell dumpsys meminfo app.nectarlink` |
| Home tab scroll jank (`gfxinfo`, Bloom) | `< 5.0%` | **`0.26%`** (`1 / 383` frames, `p95 = 18 ms`) | `adb shell dumpsys gfxinfo app.nectarlink` |
| Settings tab scroll jank (`gfxinfo`, Bloom) | `< 5.0%` | **`4.09%`** (`15 / 367` frames, `p95 = 19 ms`) | `adb shell dumpsys gfxinfo app.nectarlink` |
| Idle background CPU (screen off, connected) | `< 0.5%` | **`0.0% - 0.1%`** | `adb shell top -n 1 -b` |

## Refactor Scorecard (December 2026)

One row per horizon of the refactor's performance program (H1 to H15, and H9b). The steps behind them, their before and after numbers, and how each was measured are in [`docs/PERFORMANCE.md`](../PERFORMANCE.md#5-refactor-scorecard-december-2026). A product performance step (`P-*`) that misses its target is dropped, as `P-CLIP-CORE` and `P-MEM` were. The `S-MODELS` Shelf and `S-MODELS-HOT` list models met their CPU target, but their bytes per change came in at `-77%` and `-64%` against the `-80%` aim: kept, bytes aim missed. `H11` (`P-SLEEPS`, tests only): target missed; kept for determinism. The budgets above are the guardrails: no step may push a measured result past its budget.

| ID | What | Target | Verdict |
|---|---|---|---|
| H1 | File transfer throughput | `+10%` throughput or `-15%` CPU per GiB | not attempted (`P-XFER`) |
| H2 | Reconnect, scripted fault cycles | Replaced by H13 | not attempted (replaced by H13) |
| H3 | PC mirror decoder wake-ups on a still screen | `>= 90%` fewer idle drainer wake-ups | met on the fake codec (5,000 to 66 idle wake-ups, the final frame still 8 ms after it was ready); phone check pending (`P-DECODER`) |
| H4 | Mirror packet allocations | `>= 25%` fewer bytes per frame or `-10%` CPU, only past the `5%` profile gate | not attempted (`P-MIRROR-POOL`) |
| H5 | Lists sent to QML, Home's notification preview | `-30%` preview CPU or allocations; `-80%` bytes per change | met: `P-NOTIF` kept (3.5x faster); clipboard history 4.16 MB to 16.5 KB per update in Rust, and in QML 16 ms to 0.044 ms to parse and 58 ms to 0.012 ms to rebuild the delegates |
| H5 | Shelf items sent to QML (`S-MODELS` Shelf) | `-30%` CPU and `-80%` bytes per change | kept, bytes aim missed. 29 us to 4.5 us per change, 18,111 to 4,222 bytes (`-77%` against the `-80%` aim; `b25a94b06`) |
| H5 | Phone colour schemes (`S-MODELS` phone colors) | `-30%` refresh CPU | kept: 110 us to 6.9 us per refresh with one phone, 440 us to 27.6 us with four (`a0b017dcd`) |
| H5 | Command Palette results (`S-MODELS-HOT`) | `-30%` CPU per keystroke, `-80%` bytes per change | kept, bytes aim missed. 18 us to 5 us per keystroke, 2,614 to 939 bytes (`-64%` against the `-80%` aim; `5c6acaad7`) |
| H6 | Android Home recompositions | `>= 50%` fewer unrelated recompositions | pending |
| H7 | Copies of a copied image | No performance claim | n/a (`P-CLIP` kept as a refactor; `P-CLIP-CORE` dropped) |
| H8 | Settings writes | One writer thread, one startup read, `-50%` burst writes | pending |
| H9 | Startup, idle, dev loop (guard) | The budgets above; warm logic tests `< 5 s` | pending |
| H9b | Desktop memory after every page | `-15%` working set | dropped (`P-MEM`: `-9%` to `-10%`) |
| H10 | Build time, sizes, CI | `-10%` slowest path or `-3%` size | pending |
| H11 | `two_devices` time and flakes | `>= 25%` faster, no flakes | target missed; kept for determinism. `P-SLEEPS` (tests only) replaced fixed sleeps by waits: no measurable change in suite time, bound by the 21.2 s quiet-session test (`0ed5f2a45`) |
| H12 | Phone battery, connected idle | Measure only | measure only |
| H13 | Reconnect after real events | `-30%` median, or fix any case over `10 s` | met over loopback (776 ms to 16 ms median); real-network check pending (`P-RECON`) |
| H14 | Crash and hang classes | Fix the top 3 in touched code | nothing to fix in touched code: the top classes were already fixed on `main`; Qt6Quick (#1483) needs Qt's debug info (see `refactor-results.md`) |
| H15 | Flaky CI and CI time | Fix or delete each flaky test | measured, not fixed: CI times and the flaky tests are in `refactor-results.md` |

## Key Engineering Optimizations

The budgets above are enforced through architectural choices across the Rust core, Qt desktop client, and Android app:

### 1. Asynchronous Runtime Bootstrap (`desktop/app/src/main.rs`)

The Qt `QGuiApplication` and QML engine initialize on the main thread while `nectarlink_core::Node::start` (SQLite migration, DPAPI unsealing, `iroh` QUIC socket binding, mDNS discovery, and ADB watcher startup) runs concurrently on the background Tokio runtime. The first QML frame paints in `~310 ms` before network sockets finish binding, and the `NodeBridge` attaches via an asynchronous channel once ready.

### 2. Lazy QML Loading (`Loader` Pattern in `App.qml`)

Rather than instantiating every page at startup, `desktop/app/qml/App.qml` loads the main window only when it is shown, and `MainWindow.qml` loads pages (`MessagesPage`, `CallsPage`, `PhotosPage`, `SettingsPage` and the rest) when they are opened on demand through QML `Loader` components.

### 3. Tray Working-Set Trimming (`hide_to_tray`)

When the user closes the window to the system tray (`trim_working_set` in `desktop/app/src/bridge/app.rs`):

- QML releases cached GPU textures and offscreen buffers (`releaseResources()`).
- On Windows the process calls `SetProcessWorkingSetSize(GetCurrentProcess(), -1, -1)` (`desktop/app/cpp/frame_log.cpp`), trimming the resident working set from `~165 MB` down to **`14.2 MB`** while keeping the background Tokio QUIC node responsive.
- The QML engine drops the compiled types of the destroyed pages (`trimComponentCache()`).
- On Linux (glibc) the process calls `malloc_trim(0)`: glibc keeps freed memory in its heap, so without it the process stayed near `470 MB` after closing to the tray. With it, RSS drops to `~270 MB` (WSLg, software rendering, after visiting every page; most of what is left is shared libraries such as Mesa's `libLLVM`).

### 4. Event-Driven Zero-Polling Subsystems

To keep tray idle CPU at **`0.00%`**:

- **Send Queue Coordinator (`core/nectarlink-core/src/node/queue.rs`)**: Uses `tokio::sync::Notify` (`queue_notify`) plus calculated `tokio::time::sleep_until` deadlines (`Store::next_queue_wake_ms`); when no items are waiting, the task parks indefinitely on `std::future::pending()`.
- **ADB USB Watcher (`core/nectarlink-adb` & `core/nectarlink-core/src/usb/`)**: Maintains a single long-lived TCP connection to `127.0.0.1:5037` using the event-driven `host:track-devices` stream instead of spawning `adb.exe` on a timer.
- **QML Animations**: Indeterminate spinners and pulse animations in QML bind `running` to item visibility and active window state so Qt's scene graph ticks `0` frames per second when minimized or on another tab.

### 5. Off-UI-Thread Android Service Startup (`MainActivity.kt` & `ConnectionService.kt`)

- `NectarlinkNode` creation, Android Keystore AES-GCM unsealing, and SQLite initialization run on `Dispatchers.IO` inside `ConnectionService`.
- Compose lists (`HomeTab`, `SettingsTab`, `SendQueueSection`) pre-compute formatted timestamps and strings outside `LazyColumn` item scopes and supply stable `key` lambdas to avoid layout recomposition jank during flings.
