# Measuring Smoothness

How to get frame-time numbers out of the desktop app before and after a change: its own frame log,
Qt's render timings, PresentMon and the QML profiler. Everything here is off unless you turn it on,
and the app ships with all of it off. The variables work the same on Linux and macOS; the paths
below are Windows'.

Measure on a test instance with its own data folder, so the installed app and its phone keep
working. A second `--data-dir` runs beside the installed app:

```powershell
$test = "$env:TEMP\nl-perf"
.\target\release\nectarlink-desktop.exe --data-dir $test
```

Logs go to `<data-dir>\logs`. Under `--ui-check` (which also needs `--data-dir`) they go to stderr
instead.

## Environment variables

| Variable | What it does |
|---|---|
| `NECTARLINK_FRAME_LOG=1` | Writes each window's frame times to `logs\frames.log` every 5 seconds and at exit. See [The frame log](#the-frame-log). |
| `NECTARLINK_FRAME_LOG_IDLE_MS` | A gap between frames longer than this (default `250`, from `50` to `2000`) counts as a pause, not a frame. |
| `QSG_RENDER_TIMING=1` | Qt logs how long each frame's polish, sync, render and swap took, to `logs\qml.log`. |
| `NECTARLINK_QT_DEBUG=1` | Keeps Qt's debug messages from `qt.scenegraph.*` and `qt.qpa.*` in `logs\qml.log`. Pick the categories with `QT_LOGGING_RULES`, for example `qt.qpa.window.debug=true`. |
| `QSG_INFO=1` | Qt logs the render loop and graphics API in use (`d3d11`, `basic`), to `logs\qml.log`. |
| `QSG_RENDER_LOOP` | The render loop. The app uses `basic` unless this is set, so `threaded` can be tried without a build. |
| `NECTARLINK_ANIMATION_PACER` | `0` steps animations on Qt's own 16 ms timer, `1` once per frame of the leading window (`cpp/animation_pacer.cpp`). Without it, **Settings › Appearance › Match the screen's refresh rate** decides. Only the `basic` loop uses it: `threaded` has a driver of its own. |
| `QT_D3D_MAX_FRAME_LATENCY` | The swap chain's frame latency on Windows. The app uses `0` unless this is set; Qt's own default is `2`. |

Without `QSG_RENDER_TIMING`, `QSG_INFO` or `NECTARLINK_QT_DEBUG`, the app drops every debug
message, as it always has. With any of them, `qml.log` stays open while the app runs, so writing a
line every frame doesn't skew the timings it records.

`QSG_RENDER_LOOP=threaded` is for measuring only, on a test instance. The app's D3D trim when a
window closes to the tray still runs on the GUI thread, which the threaded loop doesn't expect.

## The frame log

```powershell
$env:NECTARLINK_FRAME_LOG = "1"
.\target\release\nectarlink-desktop.exe --data-dir $test
Remove-Item Env:NECTARLINK_FRAME_LOG
```

Every Qt Quick window gets a log when it first shows. Each line covers the last 5 seconds of one
window, and windows that drew nothing are left out:

```text
# 2026-12-08T10:00:00Z frame log: Qt 6.12.0, render loop basic, long = over 1.5 refresh intervals, pause = over 250 ms (ms, every 5 s)
2026-12-08T10:00:05Z MainWindow 144Hz frames n=612 p50=6.9 p95=7.4 p99=13.8 max=21.0 long=3 pauses=1 | ticks n=610 p50=6.9 p95=7.5 p99=14.0 max=21.2 long=3 pauses=1
2026-12-08T10:01:40Z MainWindow 144Hz session frames n=9120 p50=7.0 p95=7.5 p99=12.1 max=48.3 long=41 pauses=17 | ticks ...
```

- **frames** are the intervals between frames the window presented (`frameSwapped`). This is what
  you see.
- **ticks** are the intervals between the window's animation steps on the GUI thread
  (`afterAnimating`). With the basic loop they match the frames. With the threaded loop, ticks that
  stall while frames keep coming mean the GUI thread is busy (JavaScript, bindings, a Rust call).
- **p50, p95, p99, max** are in milliseconds. At 144 Hz a smooth window sits near 6.9.
- **long** counts intervals over 1.5 refresh intervals of the window's screen: at least one vsync
  went by without a new frame (over 10.4 ms at 144 Hz, 25 ms at 60 Hz).
- **pauses** are gaps over the idle limit, while the window had nothing to draw. They aren't
  frames and aren't in the numbers. Time a window spends hidden isn't counted at all. A freeze longer than the limit shows up here, so
  raise `NECTARLINK_FRAME_LOG_IDLE_MS` when that's what you're looking for.
- **dropped** appears if more than 2048 frames came in 5 seconds; the numbers then cover the newest.
- The **session** line at exit covers the whole run, with percentiles to 0.1 ms.

Windows are named by their QML type, with `#2` and so on for a second one of the same type, never
by their title. The file is only appended to; delete it between runs if you want one run per file.
It isn't part of a problem report. Each window costs about 50 KB while the log is on.

### Switching pages

With the log on, each switch between the main window's pages gets a line too, in ms from the click:

```text
2026-12-29T10:00:07Z switch home>settings kept rail=6.9 build=0.0 new=27.4 move n=48 max=7.3 long=0 gap=19.6 work=1.4 heavy=9.8 settled=481.0
2026-12-29T10:00:08Z rest steps=0 for=462
```

- **kept** or **built**: the page was there already, or had to be built (**build**).
- **rail**: the first frame after the click. **new**: the first one with something of the new page.
- **move**: the frames from the movement's first step to the one that puts the old page away, the
  longest time between two of them, and how many were long.
- **work**: the most time the app itself took for a frame that moves (layout, sync, recording),
  without waiting for the screen. **heavy**: the same for the frames beside them, where nothing moves:
  the one before the first step, which takes the pages' pictures, and the one after the end.
- **gap**: the longest time without a new frame between the click and the end. No pauses are left out
  here, so a build that holds everything up shows.
- **settled**: the movement is over and nothing has started for 100 ms, so what waited for that starts now.

A **rest** line follows when the next switch begins: how many steps the animation pacer made between
250 ms after the last one had settled and then, over how many ms. It has to be 0: something animated
at rest keeps the app drawing. Plain timers, such as Hive's comb's, don't count.

`scripts\perf\page-switch.ps1` goes through the pages by itself and sums the lines up.

## Opening the main window

Each time the main window opens, from the tray or at the start, the app writes one line to
`logs\nectarlink.log`, in release builds too:

```text
[PERF] main_open_built_ms=95 main_open_shown_ms=121 main_open_frame_ms=210 main_open_visible_ms=217 main_open_bare_ms=0 main_open_still_ms=640 cold=false forced=false
```

(The numbers are made up.) All of them count from when the app's own thread takes the click, or from the
start of `main` with `cold=true`:

- **built**: the window and its first page are made. **shown**: Windows was told to show it.
- **frame**: its first frame is out. **visible**: it can be seen. On Windows it's cloaked until then
  (`holdUntilDrawn` in `cpp/native_window.cpp`).
- **bare**: how long it could be seen with nothing in it. It should be 0 on Windows.
- **still**: nothing has moved since then. Left out if that didn't happen in 5 seconds.
- **forced**: something else than a finished frame put it on screen: the time limit, minimizing it, or the
  thread that watches over it. It should be `false` on a working PC.
- **parts**, **fonts**: only when it took 5 seconds or more. The steps that took a quarter of a second or more by
  themselves, in ms, the longest first, and how many font families are installed. Their names are in `main.rs`,
  `cpp/native_window.cpp` and the bridge's objects (`open_steps.rs`). **the rest** is what has no name, such as
  the time between two events.

`scripts\ui-check.ps1 -Passes reopen, reopen-no-frame` opens and closes a test instance and fails when the
window was on screen before its first frame, or stayed hidden.

## PresentMon

[PresentMon](https://github.com/GameTechDev/PresentMon) records every present from the system's
point of view, including what the compositor did with it. Run its console build (the
`PresentMon-<version>-x64.exe` file from its releases) from an elevated terminal:

```powershell
.\PresentMon.exe --process_name nectarlink-desktop.exe --output_file s4.csv --timed 30 --terminate_after_timed
```

Columns worth reading:

- `MsBetweenPresents`: the app's frame interval.
- `MsBetweenDisplayChange`: what reached the screen, the truest number for smoothness.
- `MsUntilDisplayed`: how long a frame waited to be shown.
- `PresentMode`: expect `Composed: Flip`.
- `SwapChainAddress`: one per window presenting at the same time.

The installed app is also called `nectarlink-desktop.exe`; close it or use `--process_id` with the
test instance's PID.

## Qt's render timings

```powershell
$env:QSG_RENDER_TIMING = "1"
$env:QSG_INFO = "1"
.\target\release\nectarlink-desktop.exe --data-dir $test
```

`logs\qml.log` then has one line per frame from `qt.scenegraph.time.renderloop`, and the render loop
and backend from `qt.scenegraph.general` at the start. Timings are per frame, so keep runs short.

## QML profiler

A release build can't be profiled: QML debugging is off in it. Build a profiling copy with it on,
then attach Qt's `qmlprofiler`:

```powershell
$env:CXXFLAGS = "-DNECTARLINK_QML_DEBUG"
cargo build --release -p nectarlink-desktop
Remove-Item Env:CXXFLAGS

.\target\release\nectarlink-desktop.exe --data-dir $test -qmljsdebugger=port:3768,block
# In a second terminal:
C:\Qt\6.12.0\msvc2022_64\bin\qmlprofiler.exe --attach localhost --port 3768 -o settings.qtd
```

`block` holds the app until the profiler connects. Do the scenario, quit the app, and open the
`.qtd` file in Qt Creator's QML Profiler (Load QML Trace). It shows the bindings, JavaScript
and components created per frame, for example everything built when Settings opens.

The debugging plugins load from Qt's own `plugins\qmltooling` folder, so run the profiling build
with Qt's `bin` folder on `PATH` as for any development build. Don't hand a profiling build to
anyone: with `-qmljsdebugger`, a local program can run JavaScript inside the app.
