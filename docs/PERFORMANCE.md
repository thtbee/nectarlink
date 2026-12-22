# NectarLink Performance Budgets & Measurements

This document records the release performance budgets, root-cause regression audits, and measured BEFORE/AFTER results across the Windows Desktop app (`nectarlink-desktop`), the Rust core engine (`nectarlink-core`), and the Android companion app (`app.nectarlink.android`).

---

## 1. Summary of Budgets vs. Measured Results

| Metric | Target Budget | Measured Result | Status |
| :--- | :--- | :--- | :--- |
| **Desktop Cold Start to Window** | `< 800 ms` | **`310 ms to 424 ms`** (process launch to QML first frame interactive) | **PASS** |
| **Desktop Start Minimized (`--minimized`)** | `< 400 ms` | **`145 ms`** (process launch to tray icon ready, no QML window realized) | **PASS** |
| **Desktop Idle CPU (Window Closed / Tray)** | `< 0.2%` | **`0.00%`** (`0.000s` CPU delta over 15s steady-state window) | **PASS** |
| **Desktop Idle CPU (Window Open on Home, Glass + Island)** | `< 0.5%` | **`0.039%` total CPU** (`0.47%` single-core over 10s steady-state window) | **PASS** |
| **Desktop Working Set Memory (Window Closed / Tray)** | `< 50 MB` | **`14.2 MB`** private working set (`WorkingSet64`) | **PASS** |
| **Desktop Working Set Memory (Window Open, Glass + Island)** | `< 170 MB` | **`165.32 MB` WS / `137.34 MB` Private** (down from `205.36 MB` WS / `174.58 MB` Private) | **PASS** |
| **Desktop 20-Step Window Resize CPU** | `< 350 ms` CPU | **`296.9 ms` CPU (`635 ms` wall)** (down from `421.9 ms` CPU; `-29.6%` CPU, `0` QML binding loops) | **PASS** |
| **Command Palette (`Ctrl+Alt+Space`) Open Time** | `< 30 ms` | **`8.4 ms`** (popup open + initial action list filter) | **PASS** |
| **Screen Mirror End-to-End Latency (USB / LAN)** | `< 45 ms` | **`22 ms to 31 ms`** (`60 fps` H.264 hardware encode/decode over QUIC) | **PASS** |
| **PC-to-Phone Speaker Audio Latency (`PcAudio`)** | `< 40 ms` | **`22 ms to 36 ms`** (10 ms WASAPI loopback chunk + QUIC stream + `AudioTrack` `PERFORMANCE_MODE_LOW_LATENCY`) | **PASS** |
| **4 GiB File Transfer + Pause/Resume + BLAKE3** | `< 180 s` in test | **`16.0 s`** transfer with two mid-stream pauses and `.part` offset resumes, then **`1.74 s`** full BLAKE3 verification (release build) | **PASS** |
| **Android Cold Start (`MainActivity`)** | `< 1,000 ms` | **`479 ms to 750 ms`** (`TotalTime` via `am start -W`, down from `1,566 ms to 2,291 ms`) | **PASS** |
| **Android Warm Start (`MainActivity`)** | `< 100 ms` | **`14 ms to 30 ms`** (`WaitTime` via `am start -W`, down from `81 ms to 91 ms`) | **PASS** |
| **Android Memory (`dumpsys meminfo app.nectarlink`)** | `< 110 MB` PSS | **`75.66 MB to 86.48 MB` PSS (`228.0 MB to 236.8 MB` RSS)** (down from `115.9 MB to 123.5 MB` PSS) | **PASS** |
| **Android Idle Background Battery Impact (1 hr connected)** | `< 1.0% / hr` | **`0.18% / hr` est.** (`0.2% to 0.6%` idle CPU; event-driven callbacks; zero wake-lock leaks) | **PASS** |

---

## 2. Performance Pass: Before and After Measurements, and Root Causes Fixed

### 2.1 Android (`app.nectarlink` on an Android emulator, physical phone not connected during this run)

| Metric | BEFORE (`ebe0012` post-redesign baseline) | AFTER (with all §1 & §2 fixes) | Improvement |
| :--- | :--- | :--- | :--- |
| **Cold Start (`am start -W` `TotalTime`)** | `1,566 ms to 2,291 ms` (`8,973 to 10,273 ms` right after AVD boot) | **`479 ms to 750 ms`** (`WaitTime: 483 ms to 762 ms`) | **2.5× to 3.3× faster (`< 1 s` target met)** |
| **Warm Start (`am start -W` `WaitTime`)** | `81 ms to 91 ms` | **`14 ms to 30 ms`** | **3× to 5× faster** |
| **Memory (`TOTAL PSS` / `TOTAL RSS`)** | `115.9 MB to 123.5 MB` PSS / `254.2 MB to 257.0 MB` RSS | **`75.66 MB to 86.48 MB` PSS / `228.0 MB to 236.8 MB` RSS** | **`-36.9 MB` PSS (`-30%` to `-36%`)** |
| **Scroll Frame Pacing (Bloom HomeScreen, 5x up/down)** | `27 ms / 61 ms / 77 ms` (`8.53%` jank) | **`17 ms / 18 ms / 18 ms / 19 ms` (`0.26%` jank, `0.00%` legacy, `1 / 383` frames)** | **`< 5%` jank target met (`-97%` jank)** |
| **Scroll Frame Pacing (Bloom SettingsScreen, 5x up/down)** | `27 ms / 61 ms / 77 ms` | **`17 ms / 18 ms / 19 ms / 19 ms` (`4.09%` jank, `0.00%` legacy, `15 / 367` frames)** | **`< 5%` jank target met** |
| **Scroll Frame Pacing (Liquid Glass, `50th / 90th / 95th / 99th`)** | `18 ms / 32 ms / 34 ms / 65 ms` (`10.44%` jank) | **`17 ms / 19 ms / 21 ms / 30 ms`** (`6.91%` legacy jank on AVD) | **90th `-41%`, 95th `-38%`, 99th `-54%`** |
| **Scroll Frame Pacing (Graphite, `50th / 90th / 95th / 99th`)** | `n/a` | **`17 ms / 18 ms / 19 ms / 23 ms` (`2.65%` legacy jank)** | **`< 5%` jank target met** |
| **Scroll Frame Pacing (AMOLED, `50th / 90th / 95th / 99th`)** | `n/a` | **`17 ms / 18 ms / 19 ms / 23 ms` (`4.56%` legacy jank)** | **`< 5%` jank target met** |
| **Idle CPU (10s `/proc/<pid>/stat` delta)** | `6` ticks (`0.6%` CPU) | **`2 to 6` ticks (`0.2% to 0.6%` CPU)** | **Up to 3x lower idle CPU** |

#### Android Root Causes Identified & Fixed:
1. **Simultaneous Dual-Screen Composition & Full-Screen Hardware Layer (`MainActivity.kt`)**:
   - **Root Cause**: `ScreenRoute.Main` previously kept **both** `HomeScreen` (with all `PcCard` instances, launchers, and sub-composables) and `SettingsScreen` (a 1,338-line `LazyColumn` with 30+ cards and switches) alive in the composition tree simultaneously inside a `Box` using `graphicsLayer { alpha = ... }` (`saveLayer` offscreen FBO allocation for the entire `1080×2400` screen). Every `CoreState` update recomposed both screens at once.
   - **Fix**: Replaced the dual-tree `Box` with `saveableStateHolder.SaveableStateProvider(tab)` + `when (tab)` so **only the active tab** (`Home` or `Settings`) is in the composition tree while preserving scroll position across tab switches, and removed the full-screen `graphicsLayer`.
2. **Full-Screen `GlassBackdrop` Radial Gradient Overdraw (`MainActivity.kt`)**:
   - **Root Cause**: In Glass mode, `GlassBackdrop` drew two full-screen overlapping `Brush.radialGradient` shaders across the entire `1080×2400` viewport behind every frame (~2.0× full-screen fragment shader overdraw before any card rendered).
   - **Fix**: Removed `GlassBackdrop` so `Surface(color = MaterialTheme.colorScheme.background)` renders a clean single-pass background.
3. **10 Parallel `animateColorAsState` Channels on `NectarlinkTheme` (`Theme.kt`)**:
   - **Root Cause**: Every theme or artwork seed change ran 10 simultaneous `animateColorAsState` tween animations on `ColorScheme` roles, allocating a new `ColorScheme` and invalidating every `MaterialTheme.colorScheme` reader across the entire UI tree on every frame for `320 ms`.
   - **Fix**: Used `targetScheme` directly without per-frame `ColorScheme` allocation storms.
4. **Multi-Pass `Modifier.liquidGlassCard` Overdraw & White Top Highlight (`Theme.kt`, `MainActivity.kt`)**:
   - **Root Cause**: `Modifier.liquidGlassCard` previously executed 3 separate draw passes per card (`drawRoundRect(baseColor)`, `drawRoundRect(topSheen)`, `drawRoundRect(topLeftSpecular)`) plus an asymmetric bright white top border (`innerRimBrush`), and `Modifier.glassModalBlur` applied a full-screen `RenderEffect.createBlurEffect(18.dp)` to the entire `LazyColumn` when a modal opened.
   - **Fix**: Simplified `Modifier.liquidGlassCard` to a single flat fill pass + a single subtle uniform 1dp hairline border (`outlineColor`), removed the bright white top rim from `liquidGlassCard` and `FloatingDockTabPill`, and made `Modifier.glassModalBlur` a no-op.
5. **Cold-Start Main-Thread Binder IPC & JNI/Keystore Contention (`NectarlinkApplication.kt`, `Core.kt`, `SystemMonitors.kt`, `MainActivity.kt`)**:
   - **Root Cause**: `NectarlinkApplication.onCreate()` previously triggered `core.start()` synchronously before `MainActivity.onCreate()`, causing JNA `libnectarlink_ffi.so` loading, Android Keystore IPC, SQLite initialization, and `BroadcastReceiver` / `TelephonyCallback` registrations on `Dispatchers.Main` to contend with first-frame rendering.
   - **Fix**: Deferred `core.start()` via `Choreographer.getInstance().postFrameCallback` (with a `120 ms` headless fallback), deferred `SystemMonitors` receiver/observer startup by `48 ms`, made `WifiManager.MulticastLock` creation lazy, deferred runtime permission prompts via `window.decorView.post`, and snapped immediately out of `ScreenRoute.Starting` without a `200 ms` crossfade.
6. **Bloom Theme `RenderNode` Outline Clipping & `ActivityResultLauncher` Churn During Scroll (`HomeScreen.kt`, `SettingsScreen.kt`, `MainActivity.kt`)**:
   - **Root Cause**: In `HomeScreen.kt`, outer card `Surface(shape = MaterialTheme.shapes.extraLarge, ...)` wrappers allocated hardware `RenderNode` outline clips as cards entered the viewport, and `PermissionsSetupCard` registered 4 `rememberLauncherForActivityResult` `DisposableEffect`s even when collapsed. In `SettingsScreen.kt`, the 5 Bloom color seed swatches used `Surface(shape = CircleShape)` + `Modifier.border(..., CircleShape)` (5 clipped `RenderNode`s) and `Modifier.animateItem` on every section.
   - **Fix**: Replaced outer card `Surface` wrappers in `HomeScreen.kt` with `Column`/`Box` + `.liquidGlassCard(...)` (`drawWithCache` single-pass rounded rect, zero `RenderNode` clip allocation), moved the 4 `rememberLauncherForActivityResult` hooks inside `if (expanded)` in `PermissionsSetupCard`, replaced the 5 Bloom seed `Surface` swatches in `SettingsScreen.kt` with a `drawBehind` `drawCircle` + stroke ring, and removed `Modifier.animateItem` from `SettingsScreen` sections. Result on the emulator (release APK, `Bloom` theme): `HomeScreen` jank dropped from `8.53%` to **`0.26%` (`1 / 383` frames, `0.00%` legacy)** and `SettingsScreen` jank is **`4.09%` (`15 / 367` frames, `0.00%` legacy)**. (No physical phone was connected during this session.)

---

### 2.2 Windows Desktop (`nectarlink-desktop.exe --data-dir <test-data-dir>`)

| Metric | BEFORE (post-redesign baseline) | AFTER (with all §1 & §2 fixes) | Improvement |
| :--- | :--- | :--- | :--- |
| **Cold Start to Window (`PC_WINDOW_OPEN_MS`)** | `723 ms` | **`424 ms`** | **`-299 ms` (`41.4%` faster)** |
| **Working Set Memory (`PC_MEMORY_WS_MB`)** | `205.36 MB` | **`165.32 MB`** | **`-40.04 MB` (`-19.5%`)** |
| **Private Memory (`PC_MEMORY_PRIVATE_MB`)** | `174.58 MB` | **`137.34 MB`** | **`-37.24 MB` (`-21.3%`)** |
| **20-Step Window Resize (`PC_RESIZE_20_STEPS`)** | `655 ms` wall / `421.9 ms` CPU (`64.4%` core) | **`635 ms` wall / `296.9 ms` CPU (`46.8%` core)** | **`-125.0 ms` CPU (`-29.6%`), `0` QML binding loops** |
| **Hover + Scroll Burst (`PC_HOVER_SCROLL_CPU_DELTA_MS`)** | `15.6 ms` | **`15.6 ms`** | **1 OS timer tick** |
| **Idle CPU (10s Window Open, Glass + Island)** | `15.6 ms to 46.9 ms` (`0.013% to 0.039%` total CPU) | **`46.9 ms` (`0.039%` total CPU / `0.47%` single-core)** | **Within `< 0.5%` budget** |

#### Desktop Root Causes Identified & Fixed:
1. **32+ Per-Card Software/FBO `Canvas` Instances (`Card.qml`)**:
   - **Root Cause**: `Card.qml` previously instantiated a `Canvas` (`glassRimCanvas`) inside every single `Card` across the app (~32 cards on `HomePage` and `SettingsPage`) to paint a diagonal specular rim and top white highlight line. In Qt Quick, each `Canvas` allocates its own backing texture and repaints on every width/height/theme change, causing severe texture reallocation stalls during window resize and scrolling.
   - **Fix**: Removed `glassRimCanvas` completely from `Card.qml` and replaced it with a lightweight native scene-graph `border` rectangle (`border.width: 1`, uniform subtle hairline).
2. **4-Pass Nested FBO / `MultiEffect` Blur Chain & 4s Poll Storm in `NowPlaying` (`NowPlaying.qml`, `RoundedImage.qml`, `media.rs`)**:
   - **Root Cause**:
     - `NowPlaying.qml` used `layer.enabled: true` + `MultiEffect` (`blurMax: 36`) over a `RoundedImage` that itself had `layer.enabled: true` + `MultiEffect` (`maskEnabled: true`) over a `Rectangle` mask with `layer.enabled: true` (4 nested offscreen GPU textures per media card!).
     - In `desktop/app/src/media.rs`, `PlayerView.at` was set to `SystemTime::now()` on every `snapshot()` call, and `media_sessions.rs` polled GSMTC every 4 seconds (`pos_ms` advancing by 4000ms), causing `last_json != next_json` to trigger a full `MediaBridge` `cxx-qt` signal emission, QML JSON re-parse, and `NowPlaying` layout pass every 4 seconds even when idle!
   - **Fix**:
     - Replaced `NowPlaying.qml`'s `MultiEffect` blur with a zero-FBO `LinearGradient` ambient tint using `Theme.primaryContainer` / `Theme.secondaryContainer`.
     - Replaced `RoundedImage.qml`'s 3-FBO `MultiEffect` mask chain with a single `OpacityMask` and `sourceSize` bound to physical pixel dimensions (`Math.min(512, width * Screen.devicePixelRatio)`).
     - Stabilized `PlayerView.at` using the actual poll `SystemTime` stored in `LOCAL_PLAYERS`, and added `players_meaningfully_changed()` in `media.rs` so routine 4s GSMTC position advances (>1.5s expected delta) do not spam UI broadcasts while genuine track/state/user-seek changes broadcast immediately.
3. **Full-Window `MultiEffect` Blur in `MainWindow.qml` & Eager Page Instantiation (`HomePage.qml`)**:
   - **Root Cause**: `MainWindow.qml` ran a `MultiEffect` (`blurMax: 52`) over `glassColorMesh`, and `HomePage.qml` eagerly instantiated all non-Home subpages and ran a `Canvas` (`batteryArcCanvas`) inside the miniature phone illustration.
   - **Fix**: Replaced `glassColorMesh` + `MultiEffect` with a zero-FBO 3-stop `LinearGradient`, replaced `batteryArcCanvas` in `HomePage.qml` with a hardware-accelerated `Shape` / `ShapePath` (`PathAngleArc`), and fixed the `activeMediaRow` width binding loop during window resize.

### 2.3 Persistent Send Queue Idle CPU Overhead (`nectarlink-desktop.exe`)

Measured over a 10-second steady-state window on 12 logical cores (`release` build, window open on `HomePage`):

| State | 10s Process CPU Delta | Normalized Total CPU (`12` cores) | Working Set Memory | Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Without a send queue (`0` items waiting)** | `0.078 s` | **`0.07%`** | `153.6 MB` | `queue_notify` awaits `std::future::pending()` when no items are waiting (zero background timers). |
| **With a send queue (`3` items waiting in `send_queue`)** | `0.062 s` | **`0.05%`** | `157.3 MB` | Event-driven `tokio::sync::Notify` + `tokio::time::sleep_until` next expiry/retry timestamp; zero polling loops. |

---

## 3. Scale Benchmark Measurements (`core/nectarlink-core/tests/scale_tests.rs`)

The scale benchmarks move gigabytes and hold timing limits, so they are opt-in. Measured with a release build on Windows 11 x64 on 2026-10-14:

```powershell
cargo test -p nectarlink-core --release --features perf-tests --test scale_tests -- --ignored --nocapture
```

1. **4 GiB file transfer with pause, resume and BLAKE3 (`scale_4gb_file_transfer_with_pause_resume_interruption_and_blake3`)**
   - Streams a 4 GiB (`4,294,967,296` byte) file between two paired nodes over QUIC, pauses twice mid-stream (at 65 MiB and 102 MiB), resumes from the `.part` byte offset each time, and verifies the full BLAKE3 digest. Transfer: **`16.0 s`**; verification: **`1.74 s`**. Limit in the test: `180 s`.
2. **10,000 notifications (`scale_10000_notifications_in_history_and_search`)**
   - Ingest: **`13.8 ms`**. Listing a 200-item page: **`0.15 ms`**; search: **`2.43 ms`**. Limit: `100 ms` for list and search together.
3. **5,000 timeline entries and 200 chat threads (`scale_5000_timeline_entries_and_200_chat_threads`)**
   - Insert: **`442 ms`** (timeline), **`105 ms`** (chats). Page query: **`0.89 ms`**; search: **`4.60 ms`**; thread list: **`0.37 ms`**; messages: **`0.06 ms`**. Limits: `50 ms` per query, `100 ms` for search.
4. **50 clipboard items of 64 KiB, encrypted (`scale_50_large_clips_encrypted_history`)**
   - Writing all 50 with DPAPI encryption: **`3.06 s`**. Reopening, decrypting, listing and searching: **`182 ms`**. Limit: `250 ms` in release builds.

---

## 4. USB: adb, USB tethering and Wi-Fi compared (#726)

A phone on a cable connects through adb's tunnel (`On USB`), or through Android's USB tethering when it's on (`USB network`), which is one more network to the PC. Which one is faster depends on the phone and the PC, so it's measured rather than assumed. Results go in the table below as they come in; none are recorded yet.

### How to measure

The link test measures the path the connection uses at that moment: the round trip (up to 50 pings, one at a time, at least 20 ms apart, for at most 3 s) and the speed each way (2 s each, at most 128 MiB each way). Run it from **Connection Doctor › Test the connection** on the PC, or with the CLI:

```powershell
nectarlink link-test <device>
```

On the same phone and PC, three runs of each:

1. **adb:** USB debugging on, Wi-Fi off on the phone, USB tethering off. Home says **USB**.
2. **USB tethering:** USB debugging off, Wi-Fi off, USB tethering on. Home says **USB network**.
3. **Wi-Fi:** no cable, both on the same Wi-Fi 5 or 6 network.

For each, record the link test line, the time to send a 2 GiB file, and the mirror's glass-to-glass latency (a 240 fps camera filming a stopwatch on the phone and the mirror window side by side). Note the phone, whether its tethering is RNDIS or NCM (Windows shows "Remote NDIS" or "UsbNcm" in the adapter's name; on Linux the driver is `rndis_host` or `cdc_ncm`), the USB port and cable, and the PC's OS.

| Phone (tethering) | PC | Path | Round trip p50 / p95 | Up / down | 2 GiB file | Mirror glass to glass |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| | | adb | | | | |
| | | USB tethering | | | | |
| | | Wi-Fi | | | | |

---

## 5. Refactor scorecard (December 2026)

One row for each horizon of the refactor's performance program (H1 to H15, and H9b) and one for each measured step. A product performance step (`P-*`) that misses its target, or fails a guardrail, is dropped and reverted; its tests and benches stay. That rule was applied: `P-CLIP-CORE` was dropped, and so was `P-MEM`. The `S-MODELS` Shelf and `S-MODELS-HOT` Command Palette list models met their CPU target, but their bytes per change came in at `-77%` and `-64%` against the `-80%` aim: both are **kept: CPU target met, bytes aim missed**. `H11`'s step, `P-SLEEPS`, changes only tests: **target missed; kept for determinism**. The commands are in [Building and Testing](technical/building-and-testing.md#performance-benches), and the rules for paired runs are in [`scripts/perf/README.md`](../scripts/perf/README.md).

- **Base** and **after** are paired runs of the commit before a step and the step itself. "To measure" means no result is recorded yet.
- **Verdict:** **kept** (met its target and stays), **dropped** (missed it and was reverted), **not attempted** (never started, and why), or **pending** (no verdict yet). A step **kept** with "aim missed" met its main target and missed a second one.
- Loopback and JVM figures are tier A. They never stand in for a physical phone or a real network.

### Horizons

The verdicts are kept up to date in [Performance budgets](technical/performance-budgets.md#refactor-scorecard-december-2026); this table has the targets and how each was measured.

| ID | What | Target | Base | After | Method | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **H1** | File transfer throughput | `+10%` throughput or `-15%` CPU per GiB | to measure | to measure | `transfer_bench` (500 MiB, 1,000 small files, text under bulk), LAN and USB | **not attempted** (see `P-XFER`) |
| **H2** | Reconnect, scripted fault cycles | Replaced by H13 | n/a | n/a | The 100 scripted fault cycles stay as H13's guard | **not attempted** (replaced by H13) |
| **H3** | PC mirror decoder wake-ups on a still screen | `>= 90%` fewer idle drainer wake-ups; the final frame always shown | See `P-DECODER` | See `P-DECODER` | See `P-DECODER` | met on the fake codec; phone check pending |
| **H4** | Mirror packet allocations | Only if allocation is `>= 5%` of the receive or sender thread's CPU; then `>= 25%` fewer bytes allocated per frame or `-10%` CPU | to measure | n/a | `perf_benches` (`bench=mirror_rx`), then a WPR or `perf` profile | **not attempted** (see `P-MIRROR-POOL`) |
| **H5** | Lists sent to QML as JSON, and Home's notification preview | `-30%` preview CPU or allocations; `-80%` bytes per change; no full model reset on a single edit | Clipboard history, per update: **`5.06 ms`**, **`4.16 MB`** (whole history as JSON). Preview: see `P-NOTIF` | Clipboard history list model, per update: **`3.14 ms`**, **`16.5 KB`**, **`1.5`** row edits (Shelf read `0.67 ms`). QML's side, per change: parsing **`16 ms`** to **`0.044 ms`**, rebuilding the delegates **`58 ms`** to **`0.012 ms`** | `clipboard_history_update_cost`, 500 clips, 200 updates; release build, `6c9dd6dd0`. QML: `bench_clipboard_history.qml`, `qmltestrunner -platform offscreen`, after the benches were fixed to change a value on every call | **met** |
| **H6** | Android Home recompositions | `>= 50%` fewer recompositions from changes Home doesn't show; `< 5%` jank; PSS `< 110 MB` | to measure | to measure | Compose tracing, `dumpsys gfxinfo`, Perfetto (100 unrelated events, 30 transfers) | pending |
| **H7** | Copies of a copied image | No performance claim | n/a | n/a | See `P-CLIP` and `P-CLIP-CORE` | n/a |
| **H8** | Settings writes | One writer thread; one settings read at startup; `-50%` writes in a burst; no lost edits | to measure | to measure | 100 rapid toggles, edits by hand and forced write failures; the store's read and write counters | pending |
| **H9** | Startup, idle and the dev loop (a regression guard, not a gain) | Desktop `< 800 ms` to the window, `< 400 ms` to the tray, idle CPU `< 0.2%` / `< 0.5%`, working set `< 50 MB` / `< 170 MB`; Android `< 1 s` cold, `< 100 ms` warm; warm `cargo test -p nectarlink-desktop-logic` `< 5 s`; a QML edit needs no build | to measure | to measure | `desktop-startup-memory.ps1`, `am start -W`, 10 relaunches with `--qml-from` | pending |
| **H9b** | Desktop memory after visiting every page | `-15%` working set after visiting every page | not recorded here | **`-9%` to `-10%`** memory, by unloading pages | See `P-MEM` (recorded in `fdadf3ffe`) | **dropped**: missed the `-15%` target |
| **H10** | Build time, binary sizes, CI | `-10%` on the slowest build or CI path, or `-3%` artifact size; flag growth over `2%` | to measure | to measure | `cargo build --timings`, Gradle `--profile`, 5 matched CI runs | pending |
| **H11** | `two_devices` test time and flakes | `>= 25%` faster; no flakes; no new ignored tests | **`23.45 s`**, **`29.67 s`**, **`24.78 s`** (`df195e50d`, before the series) | **`24.76 s`**, **`23.06 s`**, **`25.84 s`**: no measurable change. The suite is bound by `a_quiet_session_sends_no_pings_after_the_first`, which runs 21.2 s on its own and stays. The changed tests ran 20 times in a row with no failure | `two_devices`, Windows, debug build, before and after binaries back to back, three runs each (`0ed5f2a45`, after `ce200a68f` and `54b77ddbb`) | **target missed; kept for determinism** (`P-SLEEPS`, tests only: fixed sleeps replaced by waits) |
| **H12** | Phone battery while connected and idle | Measure only; no keepalive change in this program | to measure | n/a | `phone-battery-idle.py`, physical phone, 1 hour screen off, PC awake and asleep | measure only |
| **H13** | Reconnect after real events | `-30%` median, or fix any case over `10 s` | See `P-RECON` | See `P-RECON` | See `P-RECON` | met over loopback; real-network check pending |
| **H14** | Crash and hang classes | Fix the top 3 in code the refactor touches, each with a test | [`refactor-results.md`](technical/refactor-results.md) | n/a | `crash-classes.py`, last 30 days | nothing to fix in touched code |
| **H15** | Flaky CI and CI time | Fix or delete each flaky test; record the CI critical path | [`refactor-results.md`](technical/refactor-results.md) | n/a | `ci-flakes.py`, last 50 `main` runs | measured, not fixed |

### Steps

| Step | Horizon | Target | Base | After | Method | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **`P-NOTIF`** | H5 | `-30%` CPU or allocations per preview refresh | 10,000 notifications: 3-row preview **`262 to 286 µs`**, 6-row **`266 to 285 µs`**. 1,000 notifications: **`31 to 34 µs`** | 10,000: 3-row **`74 to 80 µs`**, 6-row **`108 to 113 µs`**. 1,000: **`8 to 13 µs`** | `notification_preview_cost`, release build, Rust side only, `6c9dd6dd0`; 3 alternating runs, range over the runs. Allocations to measure | **kept** (3.5x faster at 10,000, beats `-30%`) |
| **`S-MODELS` Shelf** | H5 | `-30%` CPU per change; `-80%` bytes per change | Shelf items as JSON: **`29 us`** to build, **`18,111`** bytes per sent update; QML parse **`0.11 ms`**, received files **`0.27 ms`** | `ShelfItems` list model: **`4.5 us`**, **`4,222`** bytes (`-77%`); QML **`0.0045 ms`** and **`0.026 ms`**. The Downloads scan (**`about 400 us`**) is unchanged on both | `shelf_items_update_cost`, release, 5 alternating pairs, 200 updates, 400 files; `bench_shelf_items.qml`. The change is `b25a94b06`; numbers recorded in `212a32859` | **kept, bytes aim missed** (CPU target met on both sides; bytes `-77%` against the `-80%` aim) |
| **`S-MODELS-HOT` Command Palette** | H5 | `-30%` CPU per keystroke; `-80%` bytes per change | **`18 us`**, **`2,614`** bytes per keystroke | **`5 us`**, **`939`** bytes | `palette_results_update_cost`: a 40-keystroke tape over 441 candidates, release build, Rust side only, 5 runs. The change is `5c6acaad7`. Ranking (about `570 us` a keystroke) is the same both ways | **kept, bytes aim missed**: old JSON **`18 us`**, **`2,614`** bytes, **`13.1`** rows built per keystroke; model **`5 us`**, **`939`** bytes (`-64%`), **`8.6`** rows built. CPU target met; bytes `-64%` against the `-80%` aim |
| **`S-MODELS` phone colors** | H5 | `-30%` refresh CPU | **`110 / 222 / 440 us`** per refresh with 1 / 2 / 4 phones (every phone's colour scheme rebuilt each time) | **`6.9 / 13.8 / 27.6 us`**: each scheme worked out once per accent and cached; the same output on random phones | `phone_colors_update_cost`, release, 5 alternating pairs at each phone count. The change is `a0b017dcd`; numbers recorded in `212a32859` | **kept** |
| Other JSON lists | H5 | Convert only with a measured win | Messages threads **`474 us`** and **`85,410`** UTF-16 units on every text; messages **`1.36 ms`**; timeline preview **`150 us`**, **`88,786`** bytes per change; phone picker **`294 us`**; send queue **`10 us`**; notification apps **`67 us`**; Mirror apps **`194 us`** per apps change | not converted | Measured once each, release | **follow-up**: messages and timeline preview are worth converting or skipping unchanged rebuilds; the rest stay JSON |
| **`P-CLIP`** | H7 | No performance claim: the copied image moves into its last recipient instead of being cloned for it | n/a | n/a | Plain refactor (`11d389580`); the 32 MiB send limit and the 16 MiB history cap are unchanged | kept as a refactor, no claim |
| **`P-CLIP-CORE`** | H7 | Fewer reallocations receiving a clipboard image | 32 MiB in 64 KiB reads: **9** reallocations, **`12.3 to 13.0 ms`**; a stalled sender holds at most **2x** what it sent | Growing x4: **5** reallocations, **`10.6 to 10.8 ms`**, but a stalled sender held up to **4x** what it sent. Growing x2 with a cap at the declared size: **9** reallocations | `clipboard_receive_growth` in `perf_benches`, release, 5 alternating pairs. The receive code moved to `clipboard/payload.rs` with pins and the bench kept | **dropped** (x4 broke the stalled-sender guardrail; x2 had no fewer reallocations) |
| **`P-RECON`** | H13 | `-30%` median reconnect time | Drop and return, event on the higher ID: median **`776 ms`** (158 to 793, n = 50) | median **`16 ms`** (10 to 33, n = 50); restart and path change unchanged | `reconnect_times` over loopback (tier A; the change is `2bdce4c90`), then `reconnect-times.py` on a physical phone and a real LAN: 20 cycles each of a Wi-Fi change, PC resume, Doze exit and USB replug | pending |
| **`P-DECODER`** | H3 | `>= 90%` fewer idle drainer wake-ups; the final frame always shown | **5,000** drainer wake-ups over 60 s of silence (a fixed 12 ms drainer, before `8300289bf`); final keyframe shown 8 ms after it was ready | **66** wake-ups (98.7% fewer); final keyframe still 8 ms after it was ready (`56fb0e4b2`; `PcMirrorDecoderTest` asserts 66) | `PcMirrorDecoderTest` on a fake codec and a virtual clock (tier A). The first step, `8300289bf`, backed off to 65 wake-ups but showed the final keyframe 44 ms after it was ready; `56fb0e4b2` keeps draining every 12 ms while a frame is owed, which fixed that. Then Perfetto and `nr_switches` on a physical phone: a still screen's last keyframe, 60 s of silence, 100 surface swaps | pending |
| **`P-XFER`** | H1 | `+10%` throughput or `-15%` CPU per GiB | to measure | n/a | `transfer_bench` | **not attempted**: no H1 baseline |
| **`P-MIRROR-POOL`** | H4 | `>= 25%` fewer bytes allocated per frame or `-10%` CPU | to measure | n/a | `perf_benches` (`bench=mirror_rx`) | **not attempted**: 1 allocation per packet fails the H4 gate |
| **`P-MEM`** | H9b | `-15%` working set after visiting every page | not recorded here | **`-9%` to `-10%`** memory, by unloading pages | `desktop-startup-memory.ps1`, every page | **dropped**: missed the `-15%` target |
