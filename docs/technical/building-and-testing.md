# Building and Testing

This document covers the pinned toolchain versions, environment variables, build commands, and test suites required to build and verify NectarLink on Windows, Linux and Android.

## Pinned Toolchains

| Component | Required Version | Configuration File / Default Path |
|---|---|---|
| **Rust Toolchain** | `1.100.0` (pinned in [`rust-toolchain.toml`](../../rust-toolchain.toml)) | [`rust-toolchain.toml`](../../rust-toolchain.toml) |
| **Rust Targets** | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`, `aarch64-unknown-linux-gnu`, `aarch64-linux-android`, `x86_64-linux-android` | Installed via `rustup target add` |
| **MSVC Build Tools** | Visual Studio 2022 Build Tools (C++, `x64` and `ARM64/ARM64EC`) | Windows 11 SDK |
| **Qt 6** | `Qt 6.12` (`msvc2022_64` and `msvc2022_arm64`, QtQuick, QtQuickControls2, QtShaderTools, QtMultimedia) | `C:\Qt\6.12.0\msvc2022_64` / `msvc2022_arm64` |
| **JDK** | JDK `17` or newer (`21` supported) | `JAVA_HOME` |
| **Android SDK** | Platform `37.1` (`compileSdk = 37.1`, `targetSdk = 37`, `minSdk = 26` / Android 8.0) | `%LOCALAPPDATA%\Android\Sdk` |
| **Android NDK** | `30.0.16248370` (or side-by-side NDK configured in `android/app/build.gradle.kts`) | `%LOCALAPPDATA%\Android\Sdk\ndk` |
| **`cargo-ndk`** | `>= 3.5` | Used by Gradle (`buildRustAndroid`) to cross-compile `libnectarlink_ffi.so` |
| **NSIS** | NSIS `3.x` (`makensis.exe`) | Used by `scripts/package.ps1` (`desktop/installer/nectarlink.nsi`) to build the Windows setup installer |

## Environment Variables

When building the Windows desktop client (`nectarlink-desktop`) or running workspace-wide `cargo` commands that compile `desktop/app`, ensure Qt's `bin` folder is on `PATH` or point `QMAKE` to its `qmake.exe`:

```powershell
$env:QMAKE = "C:\Qt\6.12.0\msvc2022_64\bin\qmake.exe"
$env:PATH  = "C:\Qt\6.12.0\msvc2022_64\bin;$env:PATH"
```

When building the Android native library or APK:

```powershell
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
```

Note: [`scripts/check.ps1`](../../scripts/check.ps1) and [`scripts/package.ps1`](../../scripts/package.ps1) automatically locate the installed Qt and Android SDK paths on Windows if the environment variables are not already set.

## Building Individual Components

### 1. Core Rust Crates and Headless CLI

The core crates (`nectarlink-protocol`, `nectarlink-core`, `nectarlink-ffi`, `nectarlink-cli`) do not depend on Qt and can be built on any machine with the Rust toolchain:

```powershell
cargo build -p nectarlink-protocol -p nectarlink-core -p nectarlink-ffi -p nectarlink-cli
```

To run the headless CLI (`core/nectarlink-cli/`):

```powershell
cargo run -p nectarlink-cli -- --help
```

On 64-bit ARM Linux, the CLI can be built natively with:

```sh
cargo build --locked --release -p nectarlink-cli
```

The release archive is built on Ubuntu 24.04 ARM and needs glibc 2.39 or newer.

### 2. Windows Desktop Application (`nectarlink-desktop`)

```powershell
# Debug build
cargo build -p nectarlink-desktop

# Release build (LTO = thin, codegen-units = 1, opt-level = 3)
cargo build --release -p nectarlink-desktop
```

The compiled executable is placed at `target/release/nectarlink-desktop.exe`.

#### QML from disk (debug builds only)

A change to a `.qml` file normally needs a build, because the QML is compiled
into the executable. A debug build can load it from a folder instead, so a QML
edit needs only a relaunch of the same executable:

```powershell
# Use a data folder of its own, so the instance doesn't meet the installed app.
target\debug\nectarlink-desktop.exe --qml-from desktop\app\qml --data-dir $env:TEMP\nl-qml
# The same with the environment variable (handy for scripts/ui-check.ps1):
$env:NECTARLINK_QML_FROM = "$PWD\desktop\app\qml"
```

`--qml-from=<dir>` works too. When both are given, the flag wins. The app
prints `nectarlink: loading QML from <dir> (debug build)` when it uses one.

- The folder must have `App.qml` in it. A missing folder or `App.qml` stops the
  app with a message; a file that would resolve outside the folder, or is
  missing from it, is reported as a `dev-qml:` warning and its compiled copy
  is used.
- Edit, close the app, start it again. There is no live reload.
- New component files work without a build, but add them to `QML` in
  `desktop/app/build.rs` before the change lands. A new singleton still needs
  a build.
- QML's disk cache is off while it is used, and startup is a little slower
  because every file is compiled at launch.
- It is off unless asked for, so normal debug runs still test the compiled
  QML. A release build has none of it, which
  `python3 scripts/check-no-dev-qml.py target/release/nectarlink-desktop` checks (CI runs it after every release build).

#### Stop the core on purpose (debug builds only)

When Windows runs out of resources, tokio's I/O driver panics and the core stops for good; `core_stop.rs` then saves, opens a new
copy and quits (#1698). A debug build can stop its core the same way, some seconds after it starts:

```powershell
target\debug\nectarlink-desktop.exe --stop-core-after 20 --data-dir $env:TEMP\nl-stop
```

- The new copy starts without the flag, so its core keeps running. With `--minimized`, it opens in the tray.
- Run it again within 30 minutes to see **NectarLink stopped** and **Reopen** instead. Delete `diag\core-stop.json` in the data
  folder to make it the first time again.
- Rename the `.exe` while it runs to see what happens when the new copy can't start.

### 3. Windows Virtual Camera DLL (`nectarlink-vcam`)

```powershell
cargo build --release -p nectarlink-vcam
```

Produces `target/release/nectarlink_vcam.dll`. The desktop app registers its COM classes and the Frame Server source on Windows 11 or the DirectShow capture filter on Windows 10. Build the desktop app (section 2), then run in an elevated PowerShell prompt:

```powershell
target\release\nectarlink-desktop.exe --register-vcam
```

`--unregister-vcam` removes the registration again.

> **Debug builds and Frame Server.** The virtual camera is loaded by the Windows
> Frame Server service, which runs as `NT AUTHORITY\LocalService` and cannot
> read files under your user profile. Registering
> `target\debug\nectarlink_vcam.dll` therefore succeeds, but starting the camera
> fails with `0x80070005` (access denied). Test with the installed build, which
> keeps the DLL in its install folder (under `C:\Program Files\Nectarlink` by
> default); to test a local DLL, stop the `FrameServer` service
> (`Stop-Service FrameServer`), copy it over the installed DLL, and run the
> installed `nectarlink-desktop.exe --register-vcam` elevated.

### 4. Generated Files and Third-Party Notices (`cargo xtask`)

[`tools/xtask`](../../tools/xtask/src/main.rs) generates platform design-system files from [`docs/design/tokens.json`](../../docs/design/tokens.json), the capability ID constants from [`docs/protocol/capabilities.json`](../../docs/protocol/capabilities.json), and the third-party license attribution bundle:

```powershell
# Regenerate desktop/app/qml/Tokens.qml and android/.../ui/theme/Tokens.kt
cargo xtask tokens

# Verify generated token files are up to date without modifying disk
cargo xtask tokens --check

# Regenerate the capability ID constants for the core and the Android app
# (core/nectarlink-protocol/src/capabilities.rs and
# android/.../core/CapabilityIds.kt) after editing capabilities.json
cargo xtask capabilities

# Check the list against the IDs each app is pinned to announce, and that both
# generated files are up to date, without writing anything (CI runs this)
cargo xtask capabilities --check

# Write the third-party notices a desktop package ships (Windows by default;
# the packaging scripts pass --target for Linux and macOS). A package that
# bundles Qt also passes the Qt install and the folder it ships, so the notices
# list the third-party code inside Qt's libraries, from Qt's own bill of
# materials (<Qt>/sbom, Qt 6.8 and later)
cargo xtask notices THIRD-PARTY-NOTICES.txt --target x86_64-unknown-linux-gnu \
  --qt ~/Qt/6.12.0/gcc_64 --shipped path/to/package/usr/lib/nectarlink

# Write the phone app's part of the same: our licenses, the fonts, the icons and the
# core's crates. Gradle runs this and adds the libraries on the build's classpath
cargo xtask notices --android notices.json
```

### 5. Android Native Library, Kotlin Bindings, and APK

[`android/app/build.gradle.kts`](../../android/app/build.gradle.kts) registers `buildRustAndroid` and `generateUniffiBindings` tasks that automatically invoke `cargo ndk` (`arm64-v8a` and `x86_64`) and `uniffi-bindgen` before compiling Kotlin sources:

```powershell
Push-Location android
# Debug APK (builds arm64-v8a + x86_64 JNI libs and regenerates UniFFI Kotlin bindings):
.\gradlew.bat assembleGithubDebug

# Fast single-ABI build for an attached arm64 phone:
.\gradlew.bat assembleGithubDebug -Pnectarlink.abis=arm64-v8a

# Release APK (the GitHub build):
.\gradlew.bat assembleGithubRelease

# The Google Play bundle and the F-Droid APK, unsigned (see app-stores.md):
.\gradlew.bat bundlePlayRelease assembleFdroidRelease -Pnectarlink.abis=arm64-v8a,armeabi-v7a,x86_64
Pop-Location
```

The app comes in three builds (`github`, `play`, `fdroid`); [app-stores.md](app-stores.md)
says what each leaves out and how CI checks them.

### 6. Full Release Packaging (`scripts/package.ps1`)

To stage the release desktop binary, `nectarlink_vcam.dll`, `windeployqt` Qt runtime DLLs and QML modules, `THIRD-PARTY-NOTICES.txt`, and Sparse Package manifest (`AppxManifest.xml`), and build the NSIS setup installer (`desktop/installer/nectarlink.nsi`):

```powershell
# Full release build + staging + NSIS installer (default x64):
powershell -ExecutionPolicy Bypass -File scripts\package.ps1

# Full release build + staging + NSIS installer for Windows 11 ARM64:
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -Arch arm64

# Stage files into target\package\Nectarlink\ without running makensis:
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -StageOnly
```

Artifacts are written to `target/package/`:
- `target/package/Nectarlink/` (staged portable directory)
- `target/package/Nectarlink-<version>-x64-setup.exe` or `Nectarlink-<version>-arm64-setup.exe` (NSIS installer when `makensis.exe` is installed)

### Paths of the Build Machine

A panic's place in the code, a C assert and the debug info name source files, by default with the build machine's own folders. Every release job runs `scripts/build-paths.py` once Rust is installed and before its cargo cache is restored. It sets `RUSTFLAGS` (`--remap-path-prefix`), on Linux and macOS `CFLAGS` and `CXXFLAGS` (`-ffile-prefix-map`), and on Windows a `CARGO_HOME` outside the user's folder, since some C libraries there are compiled by paths no flag rewrites. Cargo's `trim-paths` isn't stable in our toolchain.

| Folder | In the program |
| :--- | :--- |
| Cargo's home | `/.cargo` |
| The repository | `/nectarlink-src` (paths inside one crate stay relative, as before) |
| The standard library's sources | `/rustc/<commit>`, as Rust ships them |

`diag/crash.rs` and `diag/redact.rs` in the core know all three, so a crash keeps its signature. `scripts/check-build-paths.py` then fails the job if a user's folder is left in a program or in an APK's libraries; its `EXCEPTIONS` list has what may stay, with the reason (nothing so far). Local builds don't set any of this, so they don't compile everything again.

## Running the Test Suites

### Full Pre-Commit Verification (`scripts/check.ps1`)

The canonical one-command verification script runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, the QML tests, `scripts/check-headers.ps1`, the generated-file checks (`cargo xtask tokens --check`, `strings --check`, `icons --check` and `capabilities --check`), and `cargo deny`:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# Also verify Android NDK cross-compilation and Gradle assembleGithubDebug:
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -Android -Arm64
```

Clippy doesn't need the desktop app's C++, so `desktop/app/build.rs` leaves it out there. For a quick `cargo check` of the desktop crate, set `NECTARLINK_LINT_ONLY=1` to do the same. Unset it for a build: nothing links with it.

### Targeted Rust Test Suites

```powershell
# Protocol framing, pairing SAS/QR proofs, and video packetization tests
cargo test -p nectarlink-protocol

# Core unit tests (SQLite store and its migrations, send_queue FIFO/TTL/replacement, ADB/USB tunnel, OKLab palette, clipboard vault)
cargo test -p nectarlink-core --lib

# End-to-end two-device QUIC integration tests (pairing, capabilities, transfers, pause/resume)
cargo test -p nectarlink-core --test two_devices

# Scale benchmarks, opt-in (4 GiB transfer, 10,000 notifications, 5,000 timeline entries, encrypted clipboard history)
cargo test -p nectarlink-core --release --features perf-tests --test scale_tests -- --ignored

# The weekly workflow (.github/workflows/weekly.yml) runs these, the transfer
# benchmarks and the real relay tests on GitHub every Monday, or by hand

# UniFFI binding round-trip tests
cargo test -p nectarlink-ffi

# The desktop app's Qt-free logic (Home layout, list row edits, search,
# EXIF rotation, versions and the rest): needs no Qt installed
cargo test -p nectarlink-desktop-logic

# Desktop notification store, localhost HTTP API auth/CORS guards, and vcam shared memory tests
cargo test -p nectarlink-desktop -p nectarlink-vcam
```

Test builds keep their nodes on `127.0.0.1` and leave mDNS off, so Windows Firewall
never asks about a new test program. The few tests that need a real network are marked
`#[ignore = "needs the real network"]`; CI runs them by name with
`NECTARLINK_LOOPBACK_ONLY=0`. To keep a debug build of the whole app or the CLI on this
computer too, start it with `NECTARLINK_LOOPBACK_ONLY=1`. Another device can't reach it
then, but a second instance on the same computer can, with a pairing link. Release builds
don't read the variable.

### This PC's Key in a Linux Keyring

`scripts/keyring-drill.py` moves the device key into a real keyring and out again, and cuts the power (`kill -9` for the app, the keyring and the bus) at each step in between. It checks that the PC keeps its identity, and that every file is byte for byte what it was once it's out. It needs no desktop: everything runs in folders, a D-Bus and a virtual screen of its own.

```bash
sudo apt-get install -y dbus-daemon xvfb gnome-keyring libsecret-tools
cargo build -p nectarlink-desktop
python3 scripts/keyring-drill.py                                  # all of it
python3 scripts/keyring-drill.py --only out-device-key --keep     # one step, keeping its folders
cargo test -p nectarlink-desktop keyring                          # the same steps with a made-up keyring
```

For KWallet, install `xdotool` and `kwallet6` (Ubuntu 24.04: `libkf5wallet-bin`) and add `--keyring kwallet`. The wallet is opened the way a Plasma login opens it, without a window. The part with a locked keyring is left out, since it would need someone to type in KWallet's own window. With `--keep` a failed part keeps its folder, with a log of each start of the app and the keyring.

### Performance Benches

The benches are tests marked `#[ignore]`, so the normal runs skip them. Run
them on a release build, with `--nocapture` to see what they print. To compare
two commits, build each as its own test binary and run them alternately (see
[`scripts/perf/README.md`](../../scripts/perf/README.md) for the rules).

```powershell
# Core probes: how the buffer for a received clipboard image grows
# (bench=clip_rx), allocations per packet on the mirror receive path
# (bench=mirror_rx) and the store under 1 to 8 threads (bench=store_contended);
# every result is one [PERF] line
cargo test --release -p nectarlink-core --features perf-tests --test perf_benches -- --ignored --nocapture --test-threads 1

# Transfer benchmarks (the weekly workflow runs these and scale_tests)
cargo test --locked --release -p nectarlink-core --features perf-tests --test transfer_bench -- --ignored --nocapture --test-threads 1

# Reconnect time after a path change, a drop and return, and a restart, over
# loopback (NECTARLINK_RECONNECT_CYCLES sets the cycles per case, 5 by default)
cargo test -p nectarlink-core --test two_devices reconnect_times -- --ignored --nocapture
```

On Android, `PcMirrorDecoderTest` counts the PC mirror's output drainer
wake-ups on a fake codec and a virtual clock, and runs with the unit tests:

```powershell
Push-Location android
.\gradlew.bat testGithubDebugUnitTest --tests "app.nectarlink.android.ui.remote.PcMirrorDecoderTest"
Pop-Location
```

### Media Sessions Under Page Heap

Windows swaps what a media session says without a lock, so NectarLink reads it only from the
session's own events ([#1510](https://github.com/offhive/nectarlink/issues/1510)). To check it on a
PC, run the stress test on a copy of the test program with page heap on, which ends the program at
the first use of freed memory. The registry steps need an administrator PowerShell, and only touch
the name of the copy:

```powershell
cargo test -p nectarlink-desktop --no-run    # prints the test program's path
Copy-Item <that path> target\debug\deps\nl-media-stress.exe
$key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\nl-media-stress.exe'
New-Item $key -Force | Out-Null
Set-ItemProperty $key GlobalFlag 0x02000000 -Type DWord
Set-ItemProperty $key PageHeapFlags 3 -Type DWord

# How 0.1.7 read it: expected to end with an access violation (0xC0000005)
$env:NECTARLINK_MEDIA_OLD_READ = '1'
target\debug\deps\nl-media-stress.exe --ignored --nocapture a_player_that_updates_all_the_time; '{0:X8}' -f $LASTEXITCODE
# How it's read now: passes (NECTARLINK_MEDIA_STRESS_SECS sets how long, 60 by default)
Remove-Item Env:NECTARLINK_MEDIA_OLD_READ
target\debug\deps\nl-media-stress.exe --ignored --nocapture a_player_that_updates_all_the_time

Remove-Item $key    # page heap off again
```

### Closing a window over another one, on Windows (#1653)

`win/closing_click.rs` clicks the X of a window with Windows' own title bar 90 times, right over the X
of the app's kind of window, and counts what the lower one gets. It moves the mouse, so run it where
nobody uses the desktop, on Windows 11 22H2 or later (GitHub's `windows-latest` will do). It takes
about two minutes:

```powershell
cargo test -p nectarlink-desktop -- --ignored --exact --nocapture platform::closing_click::one_click_closes_one_window
```

### Performance Runners (`scripts/perf/`)

These measure from outside the app, need no secrets and write their results to
a folder you give them. Each one takes `--help` (for the PowerShell one,
`Get-Help .\scripts\perf\desktop-startup-memory.ps1 -Full` works too). Point `--out`
(or `-OutDir`) outside the repo. [`scripts/perf/README.md`](../../scripts/perf/README.md) has
the full procedures; use a test instance and a test phone only.

```powershell
# Desktop startup, idle CPU and memory on every page (H9, H9b); a debug build
# opens every page by itself, a release build only Timeline, Guide and Settings
.\scripts\perf\desktop-startup-memory.ps1 -Exe target\debug\nectarlink-desktop.exe -OutDir $env:TEMP\nl-h9-debug
.\scripts\perf\desktop-startup-memory.ps1 -Exe target\package\Nectarlink\nectarlink-desktop.exe -OutDir $env:TEMP\nl-h9-tray -Minimized

# Phone battery while connected and idle (H12), off USB for the hour
python scripts\perf\phone-battery-idle.py start --serial <serial> --out C:\perf\h12
python scripts\perf\phone-battery-idle.py collect --serial <serial> --out C:\perf\h12

# Reconnect time after real events (H13): mark each event, then read the log
python scripts\perf\reconnect-times.py mark --markers C:\perf\h13\markers.txt --event wifi-change
python scripts\perf\reconnect-times.py analyze --markers C:\perf\h13\markers.txt --log "C:\perf\h13-data\logs\nectarlink*.log" --out C:\perf\h13 --windows-resume

# Crash classes over the last 30 days (H14) and flaky CI jobs (H15); need gh
python scripts\perf\crash-classes.py --out C:\perf\h14 --days 30
python scripts\perf\ci-flakes.py --out C:\perf\h15 --limit 50
```

The results so far are in [`docs/PERFORMANCE.md`](../PERFORMANCE.md) and
[Performance Budgets](performance-budgets.md).

### Frame Times

To measure how smoothly the desktop app draws before and after a change, see
[Measuring Smoothness](measuring-smoothness.md).

### Android Lint and Unit Tests

```powershell
Push-Location android
.\gradlew.bat compileGithubDebugKotlin testGithubDebugUnitTest
Pop-Location
```

### The Phone App on an Emulator

The `Android emulator` workflow (`.github/workflows/android-emulator.yml`) runs on main and by hand (`gh workflow run android-emulator.yml --ref <branch>`). On an Android 12 emulator, `.github/scripts/android_emulator.py` starts the minified app, updates it from 0.1.7, pairs it with `nectarlink daemon`, passes a file each way, ends its process to see it come back by itself, and runs the device tests. The app is an x86_64 build signed with a key made for the run, and 0.1.7 is signed again with that key, so it says nothing about the ARM libraries or the signature of the APK that's published. The `emulator-logs` artifact has the logs, and a screenshot and Android's log for each step that failed.
