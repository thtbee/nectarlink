# Architecture

NectarLink is built around a shared Rust core library (`nectarlink-core`) that implements peer discovery, cryptographic identity, QUIC session management, capability negotiation, persistent storage, and media/file framing. Native apps on Windows, Linux and macOS (`desktop/app`) and on Android (`android/app`) bind directly to this core and provide OS integration and UI rendering.

## System Topology

```text
+-------------------------------------------------------------------------------+
| Windows, Linux or macOS PC                                                    |
|                                                                               |
|  +-------------------------------------------------------------------------+  |
|  | desktop/app (nectarlink-desktop)                                        |  |
|  |  +---------------------------+   +-----------------------------------+  |  |
|  |  | Qt 6.12 QML UI            |   | Windows OS Integrations           |  |  |
|  |  | (desktop/app/qml/*.qml)   |   | WASAPI, Media Foundation, WinRT,  |  |  |
|  |  +-------------+-------------+   | DXGI Desktop Duplication, SendInput|  |  |
|  |                | cxx-qt 0.10     +-----------------+-----------------+  |  |
|  |  +-------------v-----------------------------------v-----------------+  |  |
|  |  | Rust Bridge & Services (desktop/app/src/bridge/, services)        |  |  |
|  |  +-------------+-----------------------------------+-----------------+  |  |
|  |                |                                   | Shared Memory      |  |
|  |                |                                   | NLVC v2            |  |
|  |                |                     +-------------v-----------------+  |  |
|  |                |                     | desktop/vcam                  |  |  |
|  |                |                     | (nectarlink_vcam.dll IMFMedia)|  |  |
|  |                |                     +-------------------------------+  |  |
|  |  +-------------v-----------------------------------------------------+  |  |
|  |  | core/nectarlink-core (incl. usb/adb.rs) + nectarlink-protocol     |  |  |
|  |  +-------------+-------------------+-------------------+-------------+  |  |
|  +----------------|-------------------|-------------------|----------------+  |
+-------------------|-------------------|-------------------|-------------------+
                    | LAN QUIC          | USB ADB TCP       | Relay QUIC
                    | (UDP + mDNS)      | (127.0.0.1:53319) | (away_mode)
+-------------------v-------------------v-------------------v-------------------+
| Android Device                                                                |
|                                                                               |
|  +-------------------------------------------------------------------------+  |
|  | android/app (app.nectarlink; namespace app.nectarlink.android)            |  |
|  |  +-------------------------------------------------------------------+  |  |
|  |  | core/nectarlink-ffi (UniFFI 0.33 → libnectarlink_ffi.so)          |  |  |
|  |  | embeds core/nectarlink-core + core/nectarlink-protocol            |  |  |
|  |  +-------------+-----------------------------------+-----------------+  |  |
|  |                | Kotlin Callbacks / Events         | Loopback TCP      |  |
|  |  +-------------v-----------------+   +-------------v-----------------+  |  |
|  |  | Jetpack Compose UI &          |   | Elevated Helper (app_process) |  |  |
|  |  | ConnectionService (Foreground)|   | InputServer / AppDisplay      |  |  |
|  |  | NotificationListener, Camera2 |   | (UID 2000 shell via ADB TLS)  |  |  |
|  |  +-------------------------------+   +-------------------------------+  |  |
|  +-------------------------------------------------------------------------+  |
+-------------------------------------------------------------------------------+
```

## Workspace Crates and Components

### 1. `core/nectarlink-protocol`

Pure wire-protocol crate with no runtime IO or platform dependencies beyond `tokio::io::{AsyncRead, AsyncWrite}` for stream framing.

- **Envelope and Framing (`src/frame.rs`, `src/envelope.rs`, `src/messages/`)**: Implements unsigned LEB128 length-prefixed CBOR `Envelope` encoding (`ciborium`), with a 1 MiB frame ceiling (`MAX_FRAME_LEN = 1,048,576` bytes).
- **Capabilities (`src/capabilities.rs`, `src/messages/`)**: Each service's capability names (`files.transfer`, `sms.read`, `mirror.capture` and so on) still sit with its message types, in that service's file in `src/messages/` (`file_bodies.rs`, `sms_bodies.rs`, `mirror_bodies.rs` and so on). `src/capabilities.rs` has one constant for every ID, generated from [`docs/protocol/capabilities.json`](../protocol/capabilities.json); see [The capability list](#the-capability-list) below. [`docs/protocol/capabilities.md`](../protocol/capabilities.md) says what each one does.
- **Pairing Primitives (`src/pairing.rs`)**: Defines the `nectarlink://pair` URI parser/serializer, `ALPN_PAIR` (`"nectarlink-pair/0"`), `ALPN_SESSION` (`"nectarlink/0"`), QR HMAC proof calculation, and 6-digit Short Authentication String (SAS) derivation.
- **Video Packetizer (`src/video.rs`)**: Encodes and decodes real-time video packets (`VideoKind::Config`, `VideoKind::Frame`, `VideoKind::Keyframe`) with microsecond timestamps and an 8 MiB packet limit (`MAX_VIDEO_PACKET`).

### 2. `core/nectarlink-core`

The central networking, USB/ADB transport, persistence, and feature runtime.

- **Node and Session Engine (`src/node/`, `src/session.rs` and `src/session/`)**: Manages the `iroh::Endpoint`, accepts incoming `ALPN_PAIR` and `ALPN_SESSION` connections (and `ALPN_SEND`, for an iPhone's share sheet, and `ALPN_VISIT`, for a woken iPhone), runs the `hello` / `hello.update` capability handshake, maintains per-peer connection state, and multiplexes control messages, bulk streams, and QUIC datagrams.
- **Zero-Shell-Out ADB & USB Tunnel (`core/nectarlink-adb`, `src/usb/`)**: Speaks the ADB host protocol directly over TCP (`127.0.0.1:5037`, or the port in `ANDROID_ADB_SERVER_PORT`) to track attached USB Android devices via `host:track-devices` without spawning `adb.exe` subprocesses per poll, configures port forwards (`host-serial:<serial>:forward:tcp:0;tcp:53319`), and opens a TCP-carried UDP tunnel (`NLQU` header) so `iroh` QUIC datagrams traverse the USB cable with full TLS 1.3 encryption and congestion control. When nothing answers on the port (a phone set to USB only stops while idle), the PC wakes the app with `am broadcast` to its `UsbWakeReceiver`, and starts its service with `am start-foreground-service` once a phone that says `usb_only` in its hello is connected; both components ask for `android.permission.DUMP`, which keeps ordinary apps out, though a user can grant it to an app, so they only start things. Before it opens a tunnel to a phone it isn't paired with, the PC checks with `dumpsys package` that the app owns the `AdbProbeProvider` authority, asks the provider through `content query` to keep a one-time nonce for this PC, and repeats the nonce in its hello; the provider answers only the shell or root, by the caller's UID, and names the phone. A listener the provider doesn't name gets a tunnel but no pairing without pairing mode, from either side. The phone pairs without pairing mode only over a tunnel whose hello carried a nonce kept for the PC it names, since any app on the phone can reach the loopback port (protocol §9.3).
- **Persistence (`src/store/`)**: Embedded SQLite database (`nectarlink.db`, schema version 18, 12 tables; the migrations are in `store/schema.rs`) storing paired devices, per-device capability toggles, key-value settings, unified timeline entries, `MessagingStyle` chat threads/messages, the persistent FIFO send queue (`send_queue`), PC unlock vault/pending-forget records (`unlock_vault`, `unlock_forget_pending`), the transfer IDs either side cancelled (`cancelled_transfers`) or finished receiving (`finished_transfers`), and senders' pictures (`chat_pictures`).
- **Resumable Transfers (`src/transfer/`)**: Implements `files.v0` multi-file transfers with BLAKE3 integrity verification (`blake3`), `.part` byte-offset resume, pause/resume/cancel semantics, and automatic queueing when a peer is offline or mid-disconnect.
- **Perceptual Color Engine (`src/palette.rs`)**: Extracts Material You HCT + OKLab 15-role light and dark color palettes (`ThemeScheme`) from album cover art.
- **Encrypted Clipboard Vault (`src/clipboard_history/`)**: Stores recent text and image clips in encrypted files (`clipboard_history.enc` with `NLCB\x01` header and `clipboard_images/<id>.enc` with `NLCI\x01` header) sealed with a random AES-256-GCM key, kept in `clipboard_history.key` and itself sealed by the platform `KeyProtector` (Windows DPAPI or Android Keystore AES-256-GCM; see `src/data_key.rs`).
- **Interoperability (`src/localsend/`, `src/handoff.rs`)**: Implements LocalSend v2 HTTP/HTTPS discovery and file transfer compatibility (`UDP/TCP 53317`) and cross-device reading/document continuation (`handoff`).
- **Capability Matrix (`src/features/`)**: For every feature and paired device, whether it works, works in part, needs something the user can do, or can't work. `features/registry.rs` holds the table of what each feature needs; `features/mod.rs` holds the types and the pure rules.

The largest files are directories now. Each keeps its old module path, so `crate::store::Store` and the rest are where they were; the parent file or `mod.rs` holds the module's public face and the children hold the parts:

```text
core/nectarlink-core/src/
  node/                   mod.rs (Shared, the constants, the protocol handlers),
                          api/ (impl Node, one file per area), shared/ (impl
                          Shared by area), dial.rs (the reconnect loop; each
                          step is decided by a pure function, dial_step from a
                          DialView, and tested alone), endpoint.rs, lan.rs
                          (mDNS), queue.rs (send queue coordinator), tests/
  session.rs              one live session to a peer
  session/                handshake.rs (hello), dispatch.rs (reading and routing
                          messages), streams.rs (control and media streams),
                          paths.rs (which addresses may be dialled), tests.rs
  store/                  mod.rs (the Store, its one connection and lock_conn),
                          schema.rs (migrations), peers.rs, chat.rs, timeline.rs,
                          queue.rs (send queue), relays.rs, unlock.rs, rows.rs
                          (row readers), types.rs, tests/ (one file per area)
  transfer/               mod.rs, send.rs, recv.rs, staging.rs, tests/
  usb/                    mod.rs, adb.rs (probing the phone through adb),
                          phone.rs (which adb device is a paired phone),
                          signature.rs (the phone's signature on that),
                          tunnel.rs (the NLQU tunnel), workers.rs (one worker per
                          plugged-in phone), tests.rs
  mirror/                 mod.rs, phone.rs, pc.rs, stream.rs, audio.rs, tests.rs
  clipboard_history/      mod.rs, index.rs (the encrypted index), images.rs, tests.rs
  localsend/              mod.rs, client.rs, server.rs, http.rs, tls.rs, dto.rs,
                          state.rs, tests.rs
  storage/                mod.rs, client.rs, folder.rs (the phone's served root), tests.rs
  proximity/              mod.rs, judge.rs, tuning.rs, state.rs, phone.rs, pc.rs,
                          wire_words.rs, tests.rs
  deck/                   mod.rs, layout.rs, validate.rs, tests.rs
  features/               mod.rs, registry.rs, tests.rs
  web_share.rs            with web_share/serve.rs, zip.rs, page.html, tests.rs
```

With the `perf-tests` feature, every place that takes the store's database lock goes through `Store::lock_conn`, which also times the wait for the lock and how long it was held (`nectarlink_core::lock_timing`). Without the feature it is the plain lock.

### 3. `core/nectarlink-ffi`

UniFFI `0.33` bridge (`src/lib.rs`) compiled via `cargo-ndk` into `libnectarlink_ffi.so` for `arm64-v8a` and `x86_64`.

- Wraps `nectarlink_core::Node` in an FFI-safe `NectarlinkNode` handle.
- Marshals async Rust events into Kotlin `EventCallback` interfaces (`NodeEvent`) and exposes synchronous/asynchronous methods for pairing, messaging, file transfers, send queue inspection, media sessions, and stream creation.
- Accepts a Kotlin-implemented `ForeignKeyProtector` so Android's `KeystoreKeyProtector` (AES-256-GCM inside `AndroidKeyStore`, hardware-backed when supported by the device) seals `identity.key` and `clipboard_history.enc` inside Rust.

### 4. `core/nectarlink-cli` (`nectarlink-cli`)

Command-line binary (`nectarlink`) in `core/nectarlink-cli/` for headless operation, scripted integration testing, `notify-when` task completion alerts, and diagnostic commands (`id`, `pair`, `qr-host`, `send`, `status`).

`main.rs` parses the arguments (`args.rs`) and starts the node; `run.rs` sends each command to its handler. The handlers live in `commands/`, one file per area (`devices.rs`, `files.rs`, `comms.rs`, `phone.rs`, `storage.rs`, `mirror_media.rs`, `diagnostics.rs`). Shared helpers are in `helpers/` (`output.rs`, `parsers.rs`, `recording.rs`, `watch.rs`), and `platform.rs` holds `TerminalPlatform`, the CLI's `Platform` implementation for a terminal. The code that differs by OS (watching for `notify-when` on Windows and Linux) is in `helpers/watch.rs`. `tests/cli_contract.rs` pins every help page, bad input, exit code and JSON error; `tests/cli_dispatch.rs` pins what each command does once `run()` sends it.

### 5. `desktop/app` (`nectarlink-desktop`)

The desktop client for Windows, Linux and macOS, combining a Rust service host with a Qt 6.12 Quick/QML user interface bridged via `cxx-qt` `0.10`.

- **Qt Bridges (`desktop/app/src/bridge/`)**: One bridge per area (`app.rs`, `devices.rs`, `messages.rs`, `calls.rs`, `photos.rs`, `media.rs`, `mirror.rs`, `transfers.rs`, `prefs.rs` and others) exposes state and actions to QML. Design tokens come from `qml/Tokens.qml` and `qml/Theme.qml`. Every `#[cxx_qt::bridge]` file sits directly in `bridge/`, never in a folder of its own: two tests in `bridge/mod.rs` read that folder (not its subfolders) to check the names QML sees. What `AppController` used to hold is split between 7 singletons, each owning one area: `AppController` (`app.rs`: core status, this PC, capabilities, the main window's page and device, the devices' switches and the Command Palette), `Updater` (`updater.rs`: updates and What's new), `Appearance` (`appearance.rs`: the system's look and the phones' colors), `Diagnostics` (`diagnostics.rs`: the Connection Doctor, relays, Wake-on-LAN and the logs), `Prompts` (`prompts.rs`: what asks the user to act now), `HomeDiscovery` (`home_discovery.rs`: Home's card summary and the rail's badges) and `ClipboardOverlays` (`clipboard_overlays.rs`: the clipboard, the Shelf, the Now playing flyout and the other small windows over other apps).
- **List models (`bridge/clipboard_history.rs`, `bridge/palette_results.rs`)**: The clipboard history (`ClipboardHistory`) and the Command Palette's results (`PaletteResults`) reach QML as `QAbstractListModel` singletons, not as a JSON string QML parses. On a change the model works out the row edits (`diff` in the logic crate's `rows.rs`) and applies them as inserts, removals and changes, with only the roles that differ. A new clip or a pin sends QML one row, not the whole history; typing in the palette keeps the rows that still match, and their delegates. The model is never reset. Home's clipboard sheet, the Shelf, Settings and the Shelf's Clear sheet read `ClipboardHistory`; `CommandPalette.qml` reads `PaletteResults`. What else the Shelf shows (the device it sends to, the paired devices, the latest photo and screenshot, the current clip) comes from `ShelfItems` (`bridge/shelf_items.rs`) as one property per part, each changing only when its part does, and the recent received files are its rows.
- **UI state (`desktop/app/src/state/`)**: What the UI shows, kept in plain Rust. The core's events and the UI's own commands fold into `AppState` (`app.rs`, `events.rs`, `history.rs`, `notifications.rs`, `transfers.rs`, `views.rs`), and `hub.rs` tells the Qt objects which parts changed. Nothing here touches Qt, so it is unit-tested.
- **Settings (`desktop/app/src/settings/`)**: One `SettingsStore` (`store.rs`) holds the settings the process runs with and the settings file as last read or written. The file is read once at startup, by the first reader, and that read is shared by everything else that starts up. Changes handed to the store (`save_changes` from the Settings page; `save_value_in_background` for the single values the rest of the app remembers, such as whether pop-ups are paused and the phone sound volume) go to one writer thread (`save-settings`), in the order they were handed over. `save_value_in_background` saves its key even when the value is the one already planned, so it replaces a value edited into the file by hand; it and `save_in_background` (kept for a change that may leave the settings as planned, and used only by tests now) both go through `queue_change`. It saves changes, not whole settings: it reads the file, applies the changed keys and writes it whole (temp file, flush, rename), so an edit made by hand meanwhile is kept. A value there that doesn't fit its setting is what it was before (`settings/rescue.rs`; at the start it's reset, or goes to its quieter side), and every save is written a second time to `desktop-settings.last.json`, which is what a broken or missing file gives way to. A burst of changes becomes one save, a failed save is tried again (500 ms, doubling to 30 s), and the thread ends after 10 s with nothing to do. `Settings::update` still saves on the caller's thread. Every save, there or on the writer thread, takes the same save lock, so saves happen one at a time and in order.
- **Startup (`desktop/app/src/main.rs`, `desktop/app/src/bootstrap/`)**: `main.rs` declares the modules and runs startup. Its helpers sit in `bootstrap/`: `options.rs` (command-line options), `startup.rs` and `ui_check.rs` (`--ui-check`). In debug builds, `dev_qml.rs` can load the QML from a folder instead of the compiled module (see [QML from disk](building-and-testing.md#qml-from-disk-debug-builds-only)).
- **When the core stops (`desktop/app/src/core_stop.rs`)**: tokio's I/O driver panics when Windows has no resources left for a poll, and the runtime never handles a connection again. The panic hook (`nectarlink-core`, `diag::crash::on_io_driver_panic`) sets a flag for a plain thread that `main.rs` started before the core. It saves the settings, starts a new copy that waits for this one to end, and quits, or shows **NectarLink stopped** when that happened less than 30 minutes before.
- **Platform Modules (`desktop/app/src/win/`, `desktop/app/src/linux/`)**: The same interface on each system: audio, clipboard, input, tray, video, storage integration and so on. `crate::win` resolves to the module for the system being built.
- **Shared Desktop Modules (`desktop/app/src/`)**:
  - `mirror/`: Phone screen mirroring and app windows, with hardware video decoding.
  - `pc_audio_stream/`, `phone_sound.rs` and `phone_mic.rs`: PC sound to the phone, the phone's sound on the PC, and the phone as a microphone.
  - `pc_mirror/` and `remote.rs`: Sharing the PC's screen with a phone (DXGI Desktop Duplication on Windows, the screen capture portal or X11 on Linux), and input from a phone (`SendInput` on Windows; `/dev/uinput`, the portal or XTest on Linux).
  - `media.rs`, `win/smtc.rs` and `win/media_sessions.rs`: Now Playing metadata and transport controls, in both directions (SMTC on Windows, MPRIS on Linux).
  - `win/ble_beacon.rs`: Bluetooth LE beacon for waking the phone's connection.
  - `local_api/`: Opt-in localhost HTTP server (`127.0.0.1:53320`) for CLI, PowerToys, Raycast, and Stream Deck integrations.
  - `win/share_target.rs` and `send_to.rs`: Windows Share Target activation, and files sent from File Explorer's or a Linux file manager's **Send to**.
  - `setup.rs` (with `bridge/setup.rs` and `qml/setup/`): The installer's and uninstaller's window. The NSIS installer (`desktop/installer/nectarlink.nsi`) unpacks the app and starts it with `--setup`; the uninstall entry starts the installed app with `--remove`. The window runs the NSIS installer or uninstaller silently with administrator rights and shows its progress. **Only for me** runs it with the user's own rights and `/ONLYME`; whose an installation is, and where its notes are, is in `desktop/update/src/win/scope.rs`.
  - `updater/` and `feed.rs`: Update checks against the channel feed (see the [security model](security-model.md#automatic-updates-and-release-verification)), SHA-256 verified downloads, and the installer or package for the kind of install.

The largest files are directories now. Each `mod.rs` keeps the old module path, and the tests sit beside the parts:

```text
desktop/app/src/
  mirror/          window, state, decode, audio, adaptive, input, record, apps, pc (another PC's screen)
  pc_mirror/       mod.rs, imp/ (mod.rs, win.rs, linux.rs)
  pc_audio_stream/ mixer.rs, imp/ (mod.rs, win.rs, linux.rs, mac.rs)
  storage/         mod.rs, imp/ (mod.rs, win.rs, unix.rs)
  messages/        state, view, json, threads, actions, attachments, events
  photos/          state, gallery, viewer, cache, thumbs, deliver, share, actions
  phone_files/     state, browse, kind, sort, names, paths, thumbs, jobs, edit,
                   drag, transfer
  folder_sync/     rules, patterns, plan, baseline, pcfs, phonefs, runner
  updater/         schedule, lookup, channel, install_kind, install, paths,
                   download, prompt, service
  settings/        types, model, tray, clipboard, store, runtime, persistence
  command_palette/ candidates (one provider per kind of result, in order),
                   rank, execute
  webcam/          state, stream, decode, preview, auto_start
  calls/           state, page, media
  local_api/       server, http, routes, token
  mirror_drag/     state, view, jobs, tray
  recordings/      audio, names
  hdc/             worker, commands, input, saved, ui
  state/           see UI state above
  bootstrap/       see Startup above
  win/             clipboard/, media_sessions/, tray/, unlock/ (each a folder of parts)
  linux/           clipboard/, input/, storage/, tray/, mp4/
  mac/             storage/
```

`main.rs`, `bridge/app.rs` and `bridge/prefs.rs` keep their paths. The two bridge files keep the cxx-qt bridge, its struct and its impls; their free helpers and tests are in `bridge/app/` (handle, toasts, errors, tray events, Jump List tasks, device switches and maps, the guide) and `bridge/prefs/` (codecs, folders, saving, `init.rs`). `win/clipboard.rs`, `win/unlock.rs`, `win/media_sessions.rs`, `win/tray.rs`, `linux/tray.rs` and `linux/mp4.rs` also keep theirs (some are named by path elsewhere) and declare their parts as child modules.

- **C++ helpers (`desktop/app/cpp/`)**: `app_helpers.h` is the one header the Rust side calls (`bridge/native.rs`); its code is split by concern. `app_helpers.cpp` keeps engine setup and shared glue, and `app_helpers_internal.h` shares what the other files need from it. `frame_log.cpp` holds Qt's message handler and `NECTARLINK_FRAME_LOG`; `drag_guard.cpp` the one-drag-at-a-time guard; `i18n_helpers.cpp` the translators; `title_bar.cpp` the title bars' colours on Windows; `window_motion.cpp` turns off the animation Windows and macOS give a window as it opens and closes, while Reduce motion is on; `quit_watch.cpp` session end and quitting; `closing_click.cpp` keeps the second press of a double click that closed a window from the one underneath (Windows); `unix_event_loop.cpp` the Linux and macOS event loop glue; `mac_helpers.cpp` the macOS Dock and menu bar helpers; `linux_layer_shell.cpp` the Wayland layer shell for overlay windows, through LayerShellQt, which it loads only on a desktop with layer-shell (`desktop/packaging/linux/build-layer-shell-qt.sh` builds the packages' copy); `linux_media_tray.cpp` the Linux media tray icon.
- **QML (`desktop/app/qml/`)**: Windows at the top (`App.qml`, `MainWindow.qml`, `IslandWindow.qml`, `ShelfWindow.qml`, `MirrorWindow.qml` and others), pages in `pages/`, and parts in `components/`. Sections of the largest pages and windows are components of their own, named after their page (`MessagesComposer.qml`, `PhotosViewerStage.qml`, `DeckTileGrid.qml`, `NowPlayingTrack.qml`, `MainTopBar.qml`, `MainTopBarActions.qml`, `IslandCompactView.qml`, `ShelfEditSheet.qml`, `WalkthroughPairStep.qml` and so on). They sit directly in `components/`, which the QML tests pick up without a list, and take what they need from the page as `required` properties. Each file is listed in `desktop/app/build.rs`.

### `desktop/update` (`nectarlink-update`, `nectarlink-updater.exe`)

What updates the Windows app: the signed feed, the checked installer, the swap of the files by renaming, the scheduled tasks and reopening the app. A library the app shares and a small program without Qt, which the update task runs as SYSTEM. It has its own version number, so it only changes when its code does.

### 6. `desktop/logic` (`nectarlink-desktop-logic`)

The desktop app's logic that needs no Qt, in a crate of its own so its tests build and run without Qt (`cargo test -p nectarlink-desktop-logic`). It has no `cxx`, no `cxx-qt` and no `build.rs`. It is GPL-3.0-or-later like the app, and only the app depends on it. CI tests it in the Qt-free core job (`CORE_CRATES` in `.github/workflows/ci.yml`).

- `home_layout.rs` and `home_layout/` (`catalog.rs`, `grid.rs`, `history.rs`): Home's cards, their order, columns and sizes, and the rules that change them.
- `rows.rs`: the row edits that turn one list into another, for the list models.
- `search.rs`: folding search text, and pinyin for Chinese names.
- `photo_exif.rs`: lossless JPEG rotation through the EXIF orientation tag.
- `fonts.rs`, `icons.rs`, `menu_bar_island.rs`, `new_settings.rs`, `qr.rs`, `quit_watchdog.rs` and `version.rs`.
- `pointer_flow/` (`motion.rs`, `watch.rs`, `zone.rs`, `places.rs`, `owner.rs`, `positions.rs`): the PC's mouse crossing an edge of a monitor onto a phone or PC there, which edges are free, whose mouse is where, and its keys by where they are on the keyboard. In the app, `pointer_out/` decides, and `win/pointer_hooks.rs` takes the mouse.
- `mac_input.rs`: the pure part of macOS input injection: key codes, modifiers, clicks, scrolling and text chunks.
- `link_change.rs`: what a core `LinkChanged` means to the app.
- `section_status.rs`: the Settings section chips for a switch a paired device can't use yet, or uses with a limit.
- `switch_worker.rs`: one background thread for the slow part of flipping a switch, so the GUI thread never waits on the disk.
- `palette.rs`: the colour extraction and Bloom scheme, re-exported from `nectarlink_core::palette`.

The app takes each module under its old name (`pub(crate) use nectarlink_desktop_logic::search;` in `main.rs`), so `crate::search::...` still works inside the app. Being Qt-free doesn't mean free of I/O: `photo_exif.rs` and `icons.rs` write files, and `quit_watchdog.rs` and `switch_worker.rs` start threads.

### 7. `desktop/vcam` (`nectarlink-vcam`)

A standalone Windows virtual camera COM DLL (`nectarlink_vcam.dll`). On Windows 11 it's a Media Foundation media source started through `IMFVirtualCamera` and run by the Frame Server. On Windows 10, which has no virtual cameras, the same DLL holds a DirectShow capture filter (`directshow.rs` and `directshow.cpp`, built on the MIT-licensed DirectShow Base Classes in `third_party/directshow-baseclasses`). The filter is registered in the video input category and runs inside each camera app's own process, reading the app's `Local\NectarlinkVcamFrame_v2` mapping in the same session.

- Communicates with `nectarlink-desktop` across a lock-free sequence-numbered shared memory region. On Windows 11 each camera has its own channel (`desktop/vcam/src/channel.rs`): the media source creates `Global\NectarlinkVcamFrame_v3_<id>` and `Global\NectarlinkVcamGpu_v2_<id>`, open only to the account that started the camera, LocalService and SYSTEM. The DirectShow camera on Windows 10 reads the app's `Local\NectarlinkVcamFrame_v2`, and Linux and macOS use `NectarlinkVcamFrame_v2` (`desktop/vcam/src/shm.rs`).
- Supports `RGB32` (`PIXEL_FORMAT_RGB32 = 0`) and `NV12` (`PIXEL_FORMAT_NV12 = 1`) frames up to `3840x2160` (`MAX_WIDTH = 3840`, `MAX_HEIGHT = 2160`, `MAX_FRAME_BYTES = 33,177,600`) with a 64-byte `SharedHeader` (signature `0x4E4C5643` / `"NLVC"`, `VERSION = 1`).
- Tells the app that a camera app is using it (`in_use.rs`, #1665): the app creates the event `Global\NectarlinkVcamInUse_v1_<id>` (`Local\NectarlinkVcamInUse_v1` for DirectShow) and sleeps on it, and the camera sets it about once a second while frames are taken. A camera app that crashes just stops setting it, and an older DLL or app goes without. When to start and stop the phone's camera is decided in `desktop/logic/src/camera_demand.rs`.
- Writers update payload bytes between odd and even sequence numbers (`seq`), allowing camera consumers (Zoom, Teams, Meet, OBS) to read frames without cross-process mutexes.

### 8. `android/app` (`app.nectarlink`, Kotlin namespace `app.nectarlink.android`)

The Android application written in Kotlin with Jetpack Compose (`applicationId = "app.nectarlink"`, `namespace = "app.nectarlink.android"`, `compileSdk = 37.1`, `targetSdk = 37`, `minSdk = 26`).

- **Foreground Service (`service/ConnectionService.kt`)**: Hosts the `NectarlinkNode` singleton, maintains wake/Wi-Fi locks as needed (`service/NetworkAwake.kt`: held while a stream or a file transfer over Wi-Fi runs), and coordinates the feature handlers, one package per area (`sms`, `calls`, `contacts`, `media`, `photos`, `storage`, `recorder`, `toggles`, `webcam`, `mirror`).
- **Notification Listener (`notifications/NotificationListener.kt`)**: Implements `NotificationListenerService` to stream active notifications, `MessagingStyle` conversation threads, inline replies, and action invocations.
- **Elevated Helper (`elevated/Elevated.kt`, `elevated/InputServer.kt` and the `elevated/Helper*.kt` files beside it, `elevated/AppDisplay.kt`, `elevated/LoopbackAdb.kt`, `elevated/ShizukuShell.kt`)**: An optional privileged helper process launched via `app_process` (`app.nectarlink.android.elevated.InputServer <token>`) under `shell` (`UID 2000` via on-device Wireless Debugging TLS pairing or USB ADB). It listens on loopback only (`::1`, else `127.0.0.1`, on an ephemeral port). On every connection the helper and the app show each other that they know the token made when the helper started, without sending it (`elevated/HelperProof.kt`; see the [security model](security-model.md)). It injects touch/key/scroll events through `android.hardware.input.IInputManager` and `/dev/uhid`, and creates virtual displays (`DisplayManager.createVirtualDisplay` in `AppDisplay.kt`) for per-app window streaming (`mirror.apps.v0`).
- **App shell (`ui/`)**: `MainActivity.kt` holds the activity and hands over to `App` (`ui/App.kt`). `AppNav` (`AppNav.kt`) is where the app is: the tab, the screen over it and what each screen opened with, each its own saveable state, so a screen reads only what it shows. `AppShell` (`AppShell.kt`) picks the screen for the route and animates between them. The routes are composables of their own: `MainRoute` (Home and Settings over the floating dock, or beside a rail on a wide or low screen, `FloatingDock.kt`), `HomeRoute`, and `ScreenRoutes.kt` for everything over them: the walkthrough, the features guide, reports, chat, the Timeline and Clipboard history (`ui/history/`) and a PC's tools. `NavPlace` (`AppRoutes.kt`) says which of the open screens is on top and which one Back leads to; `BackContent` (`ui/kit/`) shows that one under a back swipe. What every screen is built from (cards, buttons, labels, tiles) is in `ui/kit/`.
- **Home (`ui/home/`)**: `HomeScreen` takes a `HomeUiState` and a `HomeActions` (`HomeContract.kt`), not the core's whole state. `HomeRoute` picks each slice of `CoreState` that Home shows (devices, access, requests, clipboard, timeline, LocalSend, the send queue's summary) with pure selectors, collected through `distinctUntilChanged`, so a change Home doesn't show recomposes nothing on it. What changes many times a second (transfer progress, a queued file's bytes, the recording clock) is kept out of `HomeUiState`; `HomeLiveState` hands it only to the card that shows it. `HomeActions` groups what Home can do by purpose. The cards live in files of their own (`HomeBanners.kt`, `HomePermissions.kt`, `HomeTransfers.kt`, `HomeSendQueue.kt`, `HomeTimeline.kt`, `HomePcFiles.kt`, `HomePcAudio.kt`, `PcDeviceCard.kt`). `HomeLook.kt` gives Home its own tones and text sizes.
- **PC screen viewer (`ui/remote/`)**: `PcMirrorView.kt` shows a PC's screen. One `DecoderSession` (`DecoderSession.kt`) owns the decoder for one surface and one stream: it queues the PC's packets, drains output onto the surface and asks for keyframes. It reaches the codec through a small `VideoCodec` interface, so JVM tests run it on a fake codec and a virtual clock. The output drainer runs every 12 ms while packets come or the decoder still owes a frame, then backs off to once a second on a still screen. Controls, gestures, pickers and the math are in `PcMirrorControls.kt`, `PcMirrorGestures.kt`, `PcMirrorPickers.kt` and `PcMirrorMath.kt`; the remote's touchpad, air mouse, presentation, voice typing and window picker have files of their own too.
- **Capability IDs (`core/CapabilityIds.kt`)**: Generated from the capability list, like the core's constants. The phone names the capabilities it announces through it.

## The capability list

[`docs/protocol/capabilities.json`](../protocol/capabilities.json) is the one list of capability IDs a device may announce in `hello.caps` and `hello.update`. For each ID it gives a line of what it means, which kinds of device send it (`phone/android`, `pc/windows`, `pc/linux`, `pc/macos`, `server`), which features of the capability matrix need it and of which side, and the Android permission it comes with.

`cargo xtask capabilities` (`tools/xtask/src/capabilities.rs`) writes one constant per ID from it, for the core (`core/nectarlink-protocol/src/capabilities.rs`) and for the Android app (`core/CapabilityIds.kt`). Both files say they are generated; don't edit them. Before writing, it holds the list against the IDs each app is pinned to announce: the core's (`features/tests.rs`), the desktop app's (`core_host.rs`), the Android app's (`CapabilityListPinTest.kt`) and the server's (`nectarlink daemon`). An ID one of them sends that the list doesn't give that kind of device, or the other way round, fails. The core's own tests check which features need each ID and the permissions.

`cargo xtask capabilities --check` fails when either generated file is out of date. CI and `scripts/check.ps1` run it.

## Discovery and Transport Architecture

NectarLink uses `iroh` (`1.3`) to run a single QUIC + TLS 1.3 endpoint per device. Every paired connection is classified into one of these `ConnectionPath` variants (`core/nectarlink-core/src/events.rs`; `Session::path` in `session.rs` picks one):

| Path | Discovery Mechanism | Transport Path | Latency & Bandwidth Profile |
|---|---|---|---|
| `ConnectionPath::Lan` | mDNS (`iroh-mdns-address-lookup`, service name `"nectarlink"`; on PCs on every LAN interface, through a patched copy in `third_party/`) + cached direct socket addresses from `peers.last_addrs` | Direct UDP QUIC between LAN IPv4/IPv6 sockets | Lowest latency, full Wi-Fi / Ethernet throughput |
| `ConnectionPath::Usb` | `core/nectarlink-adb` device tracker (`127.0.0.1:5037`) forwarding to `127.0.0.1:53319` (`DEFAULT_USB_PORT`) | QUIC UDP datagrams framed over TCP (`NLQU` header, `src/usb/`) via `adb forward` | Zero Wi-Fi dependency, deterministic wired latency |
| `ConnectionPath::UsbNetwork` | The phone's USB tethering (RNDIS or NCM): the PC sees one more network and finds the phone there like on any LAN. A direct path is labelled this way when its remote address falls in the subnet of a USB network adapter (`src/usb_net.rs`: the adapter's description on Windows, the `rndis_host` / `cdc_ncm` driver on Linux, `rndis*` / `ncm*` / `usb*` on Android) | Direct UDP QUIC over the tethering link; with the adb tunnel up too, the label follows the path QUIC selected | Same cable as adb, without adb's TCP framing; shares the phone's mobile data unless the tethering has no upstream |
| `ConnectionPath::Relay` | Opt-in **Connect over mobile data** (`away_mode = true`) enabling `n0_dns` Pkarr lookup and `RelayMode::Default` | End-to-end TLS 1.3 encrypted QUIC relayed via `iroh` DERP/relay servers | Works across cellular and different networks; subject to relay capability guards |

### QUIC Transport Parameters

Configured in `core/nectarlink-core/src/node/endpoint.rs` (the two timeouts are constants in `node/mod.rs`, the windows come from `TransportTuning` in `config.rs`):

- `KEEP_ALIVE_INTERVAL`: `5 s` for each path. While a phone's screen is off and nothing runs over the link, `REST_KEEP_ALIVE`: `50 s` (`session/rest.rs`)
- `IDLE_TIMEOUT`: `180 s` (`REST_IDLE`), so a link to a sleeping phone can rest. The session's heartbeat finds an offline device sooner: within ~18 s, or ~70 s while the link rests. Pairing connections keep `15 s`
- `stream_window`: `16 MiB` per stream
- `connection_window`: `32 MiB` per connection (`NECTARLINK_WINDOW_MB` changes both windows)

### Automatic Path Failover and Deduping

When both USB and Wi-Fi are available, or when a phone transitions between Wi-Fi and a **Connect over mobile data** (`away_mode`) relay path, both peers may attempt simultaneous connections. `Node` resolves concurrent dials deterministically and updates the active session handle in place so upper-layer features (`Timeline`, `SendQueue`, `Media`, `Notifications`) continue operating against the peer's `DeviceId`.

## Perceptual OKLab Color Engine

Implemented in `core/nectarlink-core/src/palette.rs`, the color engine derives cohesive light and dark UI palettes (`ThemeScheme`) from album artwork (`extract_theme_from_encoded_image`, `extract_theme_from_rgba`).

```text
Encoded Image / RGBA Buffer
  │
  ├─► 1. Border Trim (trim_borders: strips up to 22% uniform/black/white letterbox bars)
  │
  ├─► 2. Area-Box Downsample (downsample_rgba: max 112x112 = 12,544 pixels)
  │
  ├─► 3. Alpha & Near-Black Filter (ignores alpha < 128 and CIE L* < 1.5)
  │
  ├─► 4. Celebi Quantization in CIE L*a*b* (QuantizerCelebi, up to 128 clusters)
  │
  ├─► 5. Achromatic Check & 360-deg Hue Neighborhood Scoring
  │      (weights population^0.38 * chroma * mid-tone lightness; penalizes skin-tone bands)
  │
  ├─► 6. OKLab Centroid Seed Calculation (sRGB → linear RGB → LMS → OKLab mean)
  │
  └─► 7. HCT TonalPalette Generation + WCAG AA/AAA Contrast Enforcement
         Produces 15-role dark & light RolePalette (cached in 64-entry LRU)
```

### Pipeline Stages

1. **Letterbox and Border Trimming (`trim_borders`)**: Scans inward from all four edges (up to 22% of width/height) and removes rows/columns that are near-black, near-white, or low-variance solid frames so letterboxed video thumbnails do not skew the dominant color.
2. **Area-Box Downsampling (`downsample_rgba` / `downsample_rgb`)**: Averages pixel blocks into at most `112x112` (`MAX_SAMPLE_SIDE = 112`) pixels, suppressing compression noise while preserving proportional color area.
3. **Celebi Clustering (`QuantizerCelebi`)**: Quantizes filtered pixels in CIE L\*a\*b\* space into at most 128 clusters (`QUANTIZE_COLORS = 128`).
4. **Monochrome Detection (`is_mostly_achromatic`)**: If at least 92% of non-dark pixels have HCT chroma `< 8.0` and no vibrant accent exists, the engine selects the neutral zinc seed (`ACHROMATIC_SEED_RGB = 0x5E5E62`) to avoid inventing false color casts on black-and-white covers.
5. **Hue Family Scoring (`select_perceptual_seed`)**: Evaluates each candidate cluster across a 15-degree Gaussian hue neighborhood, weighting `population_ratio^0.38`, HCT chroma peak (`48.0`), mid-tone lightness preference, and a skin-tone de-bias factor (`35..52` deg hue with moderate chroma) so background/graphic art beats portrait skin tones.
6. **OKLab Centroid (`oklab_centroid_rgb`)**: Computes the population-weighted mean of all clusters within 25 degrees of the winning hue in perceptual OKLab space (`srgb_to_oklab` → `oklab_to_srgb`), preventing muddy RGB averaging.
7. **Tonal Palette and Contrast Enforcement (`scheme_from_seed`, `enforce_contrast`)**: Builds six HCT `TonalPalette` ramps (`primary`, `secondary`, `tertiary`, `neutral`, `neutral_variant`, `error`) and derives 15 semantic tokens (`surface`, `surface_container`, `surface_bright`, `primary`, `on_primary`, `primary_container`, `on_primary_container`, `secondary`, `on_secondary`, `secondary_container`, `tertiary`, `on_tertiary`, `on_surface`, `on_surface_variant`, `outline`) with guaranteed WCAG contrast ratios (`>= 4.5:1` for primary/surface text, `>= 3.0:1` for muted text) and a 64-entry FNV-1a hashed LRU cache (`CACHE_CAPACITY = 64`).
