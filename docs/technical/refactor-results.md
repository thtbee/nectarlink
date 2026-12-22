# Refactor results

Where the refactor started. Section numbers (§) refer to the refactor plan.
The execution base section was generated once, by a script that's now only in the
history (`scripts/refactor-baseline.py` at `a64433aa3`). Each measured step's results, with their before and after numbers, are in section 5 of
[`docs/PERFORMANCE.md`](../PERFORMANCE.md#5-refactor-scorecard-december-2026).

## Execution base

Every count below is read from git at the execution base, not from a working tree. Line numbers are hints: briefs name symbols, and where a range and a symbol disagree, the symbol wins.

- **Execution base:** `91ba2844a418f3694b3885ef6fc2a2c5e72462bc` (fix(desktop): give native crashes inside Windows libraries their own crash id (#1449))
- **Committed:** 2026-12-18 23:26 UTC
- **Churn window:** first-parent commits from 2026-11-19 to the base (30 days)

### Codebase facts (§1.2, §7.3)

| Fact | Value at the base | Location |
| :--- | :--- | :--- |
| Rust toolchain / workspace MSRV | `1.100.0` / `1.97` | `rust-toolchain.toml:4`, `Cargo.toml:27` |
| `two_devices.rs` lines / `#[tokio::test]` / `#[test]` / `sleep(` | 14,821 / 207 / 0 / 124 | `core/nectarlink-core/tests/two_devices.rs` |
| `messages.rs` top-level `mod` blocks (not `tests`) / `pub struct` / `pub enum` (anywhere) / `mod tests` | 41 (L59-7082) / 194 / 17 / L7136-10984 | `core/nectarlink-protocol/src/messages.rs` |
| SQLite `MIGRATIONS` entries | **13** (`v1`-`v13`) | `core/nectarlink-core/src/store.rs:647` |
| `node.rs` `impl Shared` / `impl Node` / `PeerDiagnostics` / `away_tests` | L598-3243 / L3670-7984 / L7988 / L9162 | `core/nectarlink-core/src/node.rs` (11,122 lines) |
| QUIC keepalive / idle timeout (declared, applied); app heartbeat | L76, L77; applied L8086, L8087; heartbeat `session.rs:37` | `core/nectarlink-core/src/node.rs`, `core/nectarlink-core/src/session.rs` |
| `ffi/lib.rs` `impl NectarlinkNode` blocks / `ReportDevice` | L4804-4822, L4887-6653 / L7027 | `core/nectarlink-ffi/src/lib.rs` (7,805 lines) |
| `settings.rs` `static` items (column zero / all) | 50 / 52 | `desktop/app/src/settings.rs` |
| `AppController` surface | 93 `#[qproperty]`, 141 `#[qinvokable]`, 21 signals; 666 `AppController.` refs on 636 lines in 46 QML files | `desktop/app/src/bridge/app.rs` |
| `Preferences` / `DeckController` surface (props/invokables/signals) | 180/67/3; 6/16/1 | `desktop/app/src/bridge/prefs.rs` |
| `QAbstractListModel` bridges | 8 (`chat`, `devices`, `history`, `media`, `notifications`, `photos`, `timeline`, `transfers`) | `desktop/app/src/bridge/*.rs` |
| `JSON.parse(` in QML | 125 calls in 44 files | `desktop/app/qml/` |
| `SettingsPage.qml` sections & refs | 22 `SettingsSection`s (L1118-6579); 453 `page.` lines (484 refs), 21 `settingsLogic` lines, 991 `qsTr(` lines (1068 calls) | `desktop/app/qml/pages/SettingsPage.qml` |
| `HomeScreen` parameter count | **87** (from L216) | `android/.../ui/home/HomeScreen.kt` |
| `Core.kt` top-level declarations | 3: `class Core` (L118), `data class PcFolder` (L5072), `internal suspend fun runEventAction` (L5082) | `android/.../core/Core.kt` (5,094 lines) |
| Clipboard image caps (wire / history) | 32 MiB at `messages.rs:4756`; 16 MiB at `clipboard_history.rs:31` | `core/nectarlink-protocol/src/messages.rs`, `core/nectarlink-core/src/clipboard_history.rs` |
| Clipboard receive buffer | `clipboard.rs:216` | `core/nectarlink-core/src/clipboard.rs` |
| `CORE_CRATES` in CI | line 31 | `.github/workflows/ci.yml` |
| Protected Android files | `InputServer.kt` 4,039, `Elevated.kt` 2,801 | `android/.../elevated/` |
| H3: PC-mirror output drainer (`drainJob`, `delay(12L)`) | L1689, delay at L1692 | `android/.../ui/remote/PcMirrorView.kt` |
| H1: transfer constants (top level) | `TOGGLE` L29, `RECORDINGS_TOGGLE` L31, `RETRY_FOR` L34, `REPLY_TIMEOUT` L36, `PROGRESS_EVERY` L38, `QUEUE_PROGRESS_EVERY` L40, `KEEP_PARTIAL` L42, `BLOCK` L45, `READ_AHEAD` L46, `WRITE_BUFFER` L49, `PARALLEL_HASH_MIN` L1976, `MAX_HASH_THREADS` L1978, `HASH_READ` L1980, `INCOMING_STAGING_DIR` L3016, `FILE_ATTRIBUTE_REPARSE_POINT` L3054, `REPARSE_TAG_NAME_SURROGATE_BIT` L3061, `IO_REPARSE_TAG_LX_SYMLINK` L3064, `IO_REPARSE_TAG_APPEXECLINK` L3067, `SPACE_MARGIN` L3618 | `core/nectarlink-core/src/transfer.rs` |
| H4: `read_video_packet` | L83 | `core/nectarlink-protocol/src/video.rs` |

### Split targets (§3.1, §6.3)

| File | Lines | Spec (9f4facbbb) | Drift | Churn 30 d | How | Step |
| :--- | ---: | ---: | ---: | ---: | :--- | :--- |
| `core/nectarlink-core/tests/two_devices.rs` | 14,821 | 14,690 | +131 | 146 | move (window) | `M-TWODEV` |
| `core/nectarlink-protocol/src/messages.rs` | 10,984 | 10,984 | 0 | 93 | move (window) | `M-PROTO` |
| `core/nectarlink-core/src/node.rs` | 11,122 | 10,820 | +302 | 113 | move (window) | `M-NODE` |
| `core/nectarlink-core/src/store.rs` | 7,169 | 6,643 | +526 | 30 | move | `M-STORE` |
| `core/nectarlink-core/src/transfer.rs` | 4,873 | 4,577 | +296 | 23 | move | `M-XFER` |
| `core/nectarlink-core/src/localsend.rs` | 3,590 | 3,590 | 0 | 14 | move | `M-LOCALSEND` |
| `core/nectarlink-core/src/features.rs` | 2,616 | 2,616 | 0 | 30 | move | `M-FEATURES` |
| `core/nectarlink-core/src/mirror.rs` | 2,494 | 2,490 | +4 | 30 | move | `M-CMIRROR` |
| `core/nectarlink-core/src/storage.rs` | 2,397 | 2,397 | 0 | 15 | move | `M-CSTORAGE` |
| `core/nectarlink-core/src/usb.rs` | 2,388 | 2,388 | 0 | 20 | move | `M-USB` |
| `core/nectarlink-core/src/session.rs` | 2,213 | 2,208 | +5 | 47 | move (keeps path) | `M-SESSION` |
| `core/nectarlink-core/src/web_share.rs` | 2,120 | 2,120 | 0 | 4 | move (keeps path) | `M-WEBSHARE` |
| `core/nectarlink-core/src/clipboard_history.rs` | 1,696 | 1,696 | 0 | 9 | move | `M-CLIPHIST` |
| `core/nectarlink-core/src/deck.rs` | 1,673 | 1,673 | 0 | 10 | move | `M-CDECK` |
| `core/nectarlink-core/src/proximity/mod.rs` | 1,655 | 1,655 | 0 | 6 | move | `M-PROX` |
| `core/nectarlink-ffi/src/lib.rs` | 7,805 | 7,805 | 0 | 96 | move + seam + move (window) | `M-FFI1, S-FFI2, M-FFI3` |
| `core/nectarlink-cli/src/main.rs` | 6,875 | 6,875 | 0 | 31 | move | `M-CLI` |
| `desktop/app/src/pc_mirror.rs` | 6,912 | 6,912 | 0 | 43 | move | `M-PCMIRROR` |
| `desktop/app/src/mirror.rs` | 4,834 | 4,834 | 0 | 48 | move | `M-DMIRROR` |
| `desktop/app/src/storage.rs` | 2,860 | 2,860 | 0 | 12 | move | `M-DSTORAGE` |
| `desktop/app/src/linux/storage.rs` | 2,502 | 2,502 | 0 | 8 | move | `M-LSTORAGE` |
| `desktop/app/src/linux/input.rs` | 2,354 | 2,354 | 0 | 13 | move | `M-LINPUT` |
| `desktop/app/src/pc_audio_stream.rs` | 2,138 | 2,138 | 0 | 8 | move | `M-PCAUDIO` |
| `desktop/app/src/linux/tray.rs` | 2,097 | 2,097 | 0 | 15 | move | `M-LTRAY` |
| `desktop/app/src/mac/storage.rs` | 1,917 | 1,917 | 0 | 4 | move | `M-MSTORAGE` |
| `desktop/app/src/linux/clipboard.rs` | 1,721 | 1,721 | 0 | 13 | move | `M-LCLIP` |
| `desktop/app/src/linux/mp4.rs` | 1,509 | 1,509 | 0 | 4 | move (keeps path) | `M-LMP4` |
| `desktop/app/cpp/app_helpers.cpp` | 3,187 | 3,187 | 0 | 39 | move | `M-CPP` |
| `desktop/app/src/bridge/app.rs` | 6,413 | 6,413 | 0 | 98 | move (window) | `M-BAPP` |
| `desktop/app/src/bridge/prefs.rs` | 3,365 | 3,365 | 0 | 85 | move (window) | `M-BPREFS` |
| `desktop/app/src/settings.rs` | 5,350 | 5,350 | 0 | 81 | move (window) | `M-SETTINGS` |
| `desktop/app/src/folder_sync.rs` | 4,206 | 4,206 | 0 | 19 | move | `M-FSYNC` |
| `desktop/app/src/messages.rs` | 3,711 | 3,711 | 0 | 29 | move | `M-DMESSAGES` |
| `desktop/app/src/photos.rs` | 3,681 | 3,681 | 0 | 26 | move | `M-DPHOTOS` |
| `desktop/app/src/phone_files.rs` | 3,116 | 3,116 | 0 | 10 | move | `M-PFILES` |
| `desktop/app/src/updater.rs` | 2,816 | 2,816 | 0 | 30 | move | `M-UPDATER` |
| `desktop/app/src/webcam.rs` | 2,463 | 2,463 | 0 | 24 | move | `M-WEBCAM` |
| `desktop/app/src/state.rs` | 2,404 | 2,404 | 0 | 30 | move | `M-STATE` |
| `desktop/app/src/home_layout.rs` | 2,299 | 2,299 | 0 | 6 | move | `S-LOGIC1, M-HLAYOUT` |
| `desktop/app/src/command_palette.rs` | 1,879 | 1,879 | 0 | 11 | move | `M-PALETTE` |
| `desktop/app/src/win/unlock.rs` | 1,866 | 1,866 | 0 | 26 | move (keeps path) | `M-WUNLOCK` |
| `desktop/app/src/pointer_flow.rs` | 1,836 | 1,813 | +23 | 16 | move (window) | `S-LOGIC2, M-PFLOW` |
| `desktop/app/src/win/tray.rs` | 1,775 | 1,775 | 0 | 19 | move | `M-WTRAY` |
| `desktop/app/src/mirror_drag.rs` | 1,716 | 1,716 | 0 | 2 | move | `M-MDRAG` |
| `desktop/app/src/local_api.rs` | 1,675 | 1,675 | 0 | 14 | move | `M-LOCALAPI` |
| `desktop/app/src/recordings.rs` | 1,654 | 1,654 | 0 | 7 | move | `M-RECORD` |
| `desktop/app/src/calls.rs` | 1,651 | 1,651 | 0 | 18 | move | `M-DCALLS` |
| `desktop/app/src/main.rs` | 1,648 | 1,648 | 0 | 106 | move | `M-DMAIN` |
| `desktop/app/src/win/clipboard.rs` | 1,575 | 1,575 | 0 | 14 | move (keeps path) | `M-WCLIP` |
| `desktop/app/src/win/media_sessions.rs` | 1,586 | 1,562 | +24 | 13 | move | `M-WMEDIA` |
| `desktop/app/src/hdc.rs` | 1,525 | 1,525 | 0 | 4 | move | `M-HDC` |
| `desktop/app/qml/pages/SettingsPage.qml` | 8,189 | 8,189 | 0 | 142 | shell+move (window, last) | `M-QSETTINGS` |
| `desktop/app/qml/pages/HomePage.qml` | 4,041 | 4,041 | 0 | 64 | shell+move (window) | `M-QHOME` |
| `desktop/app/qml/pages/MessagesPage.qml` | 2,799 | 2,799 | 0 | 34 | shell+move | `M-QMSG` |
| `desktop/app/qml/IslandWindow.qml` | 2,866 | 2,710 | +156 | 36 | shell+move | `M-QISLAND` |
| `desktop/app/qml/ShelfWindow.qml` | 2,685 | 2,628 | +57 | 22 | shell+move | `M-QSHELF` |
| `desktop/app/qml/pages/PhotosPage.qml` | 2,431 | 2,431 | 0 | 29 | shell+move | `M-QPHOTOS` |
| `desktop/app/qml/MirrorWindow.qml` | 2,222 | 2,222 | 0 | 33 | shell+move | `M-QMIRROR` |
| `desktop/app/qml/components/PhoneFilesPane.qml` | 2,059 | 2,059 | 0 | 9 | shell+move | `M-QPFILES` |
| `desktop/app/qml/MainWindow.qml` | 1,827 | 1,827 | 0 | 43 | shell+move | `M-QMAIN` |
| `desktop/app/qml/pages/WalkthroughPage.qml` | 1,786 | 1,786 | 0 | 9 | shell+move | `M-QWALK` |
| `desktop/app/qml/components/NowPlaying.qml` | 1,645 | 1,645 | 0 | 19 | shell+move | `M-QNOW` |
| `desktop/app/qml/pages/DeckPage.qml` | 1,537 | 1,537 | 0 | 14 | shell+move | `M-QDECK` |
| `android/.../core/Core.kt` | 5,094 | 5,047 | +47 | 126 | deferred (§3.2) | `S-ACORE (deferred)` |
| `android/.../ui/remote/PcMirrorView.kt` | 3,787 | 3,787 | 0 | 23 | move + seam | `M-APCMIRROR, S-APCVIEW` |
| `android/.../ui/home/HomeScreen.kt` | 3,530 | 3,530 | 0 | 50 | move + seam | `M-AHOME, S-HOME` |
| `android/.../ui/remote/RemoteScreen.kt` | 2,392 | 2,392 | 0 | 17 | move | `M-AREMOTE` |
| `android/.../ui/walkthrough/WalkthroughScreen.kt` | 2,125 | 2,125 | 0 | 8 | move | `M-AWALK` |
| `android/.../ui/MainActivity.kt` | 1,781 | 1,781 | 0 | 52 | move + seam | `M-AMAIN` |
| `android/.../ui/desk/DeskScreen.kt` | 1,497 | 1,497 | 0 | 13 | move | `M-ADESK` |

### Churn ranking (§5.1.1)

First-parent commits on `main` in the 30 days before the base. The median over the 70 targets is 22.

|  | File | Commits |
| ---: | :--- | ---: |
| 1 | `core/nectarlink-core/tests/two_devices.rs` | 146 |
| 2 | `desktop/app/qml/pages/SettingsPage.qml` | 142 |
| 3 | `android/.../core/Core.kt` | 126 |
| 4 | `core/nectarlink-core/src/node.rs` | 113 |
| 5 | `desktop/app/src/main.rs` | 106 |
| 6 | `desktop/app/src/bridge/app.rs` | 98 |
| 7 | `core/nectarlink-ffi/src/lib.rs` | 96 |
| 8 | `core/nectarlink-protocol/src/messages.rs` | 93 |
| 9 | `desktop/app/src/bridge/prefs.rs` | 85 |
| 10 | `desktop/app/src/settings.rs` | 81 |
| 11 | `desktop/app/qml/pages/HomePage.qml` | 64 |
| 12 | `android/.../ui/MainActivity.kt` | 52 |
| 13 | `android/.../ui/home/HomeScreen.kt` | 50 |
| 14 | `desktop/app/src/mirror.rs` | 48 |
| 15 | `core/nectarlink-core/src/session.rs` | 47 |
| 16 | `desktop/app/qml/MainWindow.qml` | 43 |
| 17 | `desktop/app/src/pc_mirror.rs` | 43 |
| 18 | `desktop/app/cpp/app_helpers.cpp` | 39 |
| 19 | `desktop/app/qml/IslandWindow.qml` | 36 |
| 20 | `desktop/app/qml/pages/MessagesPage.qml` | 34 |
| 21 | `desktop/app/qml/MirrorWindow.qml` | 33 |
| 22 | `core/nectarlink-cli/src/main.rs` | 31 |
| 23 | `core/nectarlink-core/src/features.rs` | 30 |
| 24 | `core/nectarlink-core/src/mirror.rs` | 30 |
| 25 | `core/nectarlink-core/src/store.rs` | 30 |
| 26 | `desktop/app/src/state.rs` | 30 |
| 27 | `desktop/app/src/updater.rs` | 30 |
| 28 | `desktop/app/qml/pages/PhotosPage.qml` | 29 |
| 29 | `desktop/app/src/messages.rs` | 29 |
| 30 | `desktop/app/src/photos.rs` | 26 |
| 31 | `desktop/app/src/win/unlock.rs` | 26 |
| 32 | `desktop/app/src/webcam.rs` | 24 |
| 33 | `android/.../ui/remote/PcMirrorView.kt` | 23 |
| 34 | `core/nectarlink-core/src/transfer.rs` | 23 |
| 35 | `desktop/app/qml/ShelfWindow.qml` | 22 |
| 36 | `core/nectarlink-core/src/usb.rs` | 20 |
| 37 | `desktop/app/qml/components/NowPlaying.qml` | 19 |
| 38 | `desktop/app/src/folder_sync.rs` | 19 |
| 39 | `desktop/app/src/win/tray.rs` | 19 |
| 40 | `desktop/app/src/calls.rs` | 18 |
| 41 | `android/.../ui/remote/RemoteScreen.kt` | 17 |
| 42 | `desktop/app/src/pointer_flow.rs` | 16 |
| 43 | `core/nectarlink-core/src/storage.rs` | 15 |
| 44 | `desktop/app/src/linux/tray.rs` | 15 |
| 45 | `core/nectarlink-core/src/localsend.rs` | 14 |
| 46 | `desktop/app/qml/pages/DeckPage.qml` | 14 |
| 47 | `desktop/app/src/local_api.rs` | 14 |
| 48 | `desktop/app/src/win/clipboard.rs` | 14 |
| 49 | `android/.../ui/desk/DeskScreen.kt` | 13 |
| 50 | `desktop/app/src/linux/clipboard.rs` | 13 |
| 51 | `desktop/app/src/linux/input.rs` | 13 |
| 52 | `desktop/app/src/win/media_sessions.rs` | 13 |
| 53 | `desktop/app/src/storage.rs` | 12 |
| 54 | `desktop/app/src/command_palette.rs` | 11 |
| 55 | `core/nectarlink-core/src/deck.rs` | 10 |
| 56 | `desktop/app/src/phone_files.rs` | 10 |
| 57 | `core/nectarlink-core/src/clipboard_history.rs` | 9 |
| 58 | `desktop/app/qml/components/PhoneFilesPane.qml` | 9 |
| 59 | `desktop/app/qml/pages/WalkthroughPage.qml` | 9 |
| 60 | `android/.../ui/walkthrough/WalkthroughScreen.kt` | 8 |
| 61 | `desktop/app/src/linux/storage.rs` | 8 |
| 62 | `desktop/app/src/pc_audio_stream.rs` | 8 |
| 63 | `desktop/app/src/recordings.rs` | 7 |
| 64 | `core/nectarlink-core/src/proximity/mod.rs` | 6 |
| 65 | `desktop/app/src/home_layout.rs` | 6 |
| 66 | `core/nectarlink-core/src/web_share.rs` | 4 |
| 67 | `desktop/app/src/hdc.rs` | 4 |
| 68 | `desktop/app/src/linux/mp4.rs` | 4 |
| 69 | `desktop/app/src/mac/storage.rs` | 4 |
| 70 | `desktop/app/src/mirror_drag.rs` | 2 |

### Exceptions (§3.2)

| File | Lines | Spec | Why |
| :--- | ---: | ---: | :--- |
| `android/.../elevated/InputServer.kt` | 4,039 | 3,993 | protected |
| `android/.../elevated/Elevated.kt` | 2,801 | 2,778 | protected |
| `desktop/app/tests/qml/tst_islandwindow.qml` | 2,465 | 2,269 | cohesive QML test suite |
| `core/nectarlink-protocol/src/wire_compat.rs` | 1,915 | 1,915 | frozen wire oracle |
| `desktop/vcam/src/source.rs` | 1,874 | 1,874 | protected crate |
| `desktop/vcam/src/shm.rs` | 1,492 | 1,492 | protected crate |
| `desktop/vcam/src/gpu.rs` | 1,154 | 1,154 | protected crate |
| `desktop/app/src/linux/vcam.rs` | 1,036 | 1,036 | protected |
| `core/nectarlink-actions/tests/it/two_nodes.rs` | 1,188 | 1,188 | clean crate |
| `core/nectarlink-actions/src/handlers.rs` | 1,015 | 1,015 | clean crate |
| `desktop/app/build.rs` | 1,025 | 1,025 | lead-only build script |
| `android/.../storage/PhoneStorage.kt` | 1,304 | 1,304 | Kotlin class body |
| `android/.../ui/guide/FeaturesGuideData.kt` | 1,216 | 1,216 | data catalogue |
| `android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt` | 1,060 | 1,060 | flavor class |
| `android/.../mirror/MirrorService.kt` | 1,048 | 1,048 | Kotlin class body |
| `android/.../ui/home/HomeCards.kt` | 1,285 | 1,285 | cohesive |
| `android/.../camera/ContinuityCameraActivity.kt` | 1,038 | 1,038 | cohesive |
| `desktop/app/src/bridge/prefs.rs` | 2,194 | 3,365 | the cxx-qt bridge (~750 lines) and the `Preferences` invokables (~1,150) must stay in the bridge file; helpers and tests moved to `bridge/prefs/` |
| `android/.../ui/remote/PcMirrorView.kt` | 1,566 | 3,787 | the route's effects stay together in `PcMirrorView` (~1,430 lines): their `remember` keys depend on `attempt`, and moving them would reorder effects; the surface, gestures, overlay and keys row moved out |
| `android/.../core/SystemMonitors.kt` | 1,143 | 1,027 | cohesive |
| `android/.../ui/settings/SettingsKit.kt` | 1,008 | 1,008 | cohesive |
| `core/nectarlink-core/src/unlock.rs` | 1,277 | 1,277 | sensitive |
| `core/nectarlink-core/src/palette.rs` | 1,271 | 1,271 | include_str! depth |
| `core/nectarlink-core/src/clip_kind.rs` | 1,179 | 1,179 | cohesive |
| `core/nectarlink-core/src/notifications.rs` | 1,135 | 1,135 | cohesive |
| `core/nectarlink-core/src/pairing.rs` | 1,098 | 1,098 | cohesive |
| `core/nectarlink-core/src/otp.rs` | 1,084 | 1,084 | cohesive |
| `core/nectarlink-core/src/config.rs` | 1,040 | 1,040 | cohesive |
| `core/nectarlink-core/src/backup/vault.rs` | 1,000 | 1,000 | sensitive |
| `desktop/app/src/win/edge_drop.rs` | 1,478 | 1,478 | cohesive |
| `desktop/app/src/win/pointer_hooks.rs` | 1,514 | 1,443 | cohesive |
| `desktop/app/src/linux/media_sessions.rs` | 1,410 | 1,410 | cohesive |
| `desktop/app/src/deck.rs` | 1,290 | 1,290 | cohesive |
| `desktop/app/src/win/h264.rs` | 1,284 | 1,284 | include_bytes! |
| `desktop/app/src/core_host.rs` | 1,277 | 1,277 | cohesive |
| `desktop/app/src/win/screen_capture.rs` | 1,267 | 1,267 | cohesive |
| `desktop/app/src/media.rs` | 1,329 | 1,253 | cohesive |
| `desktop/app/src/linux/h264.rs` | 1,248 | 1,248 | cohesive |
| `desktop/app/src/linux/image.rs` | 1,240 | 1,240 | cohesive |
| `desktop/app/src/win/mp4.rs` | 659 | 1,241 | include_bytes! |
| `desktop/app/src/bridge/notifications.rs` | 1,225 | 1,225 | cohesive list model |
| `desktop/app/src/notifications.rs` | 1,223 | 1,223 | cohesive |
| `desktop/app/src/linux/toast.rs` | 1,184 | 1,184 | cohesive |
| `desktop/app/src/agents.rs` | 1,168 | 1,168 | cohesive |
| `desktop/app/src/doctor.rs` | 1,158 | 1,158 | cohesive |
| `desktop/app/src/bridge/mirror.rs` | 1,141 | 1,141 | cohesive |
| `desktop/app/src/photo_backup.rs` | 1,137 | 1,137 | cohesive |
| `desktop/app/src/bridge/timeline.rs` | 1,113 | 1,113 | cohesive |
| `desktop/app/src/linux/shell.rs` | 1,098 | 1,098 | cohesive |
| `desktop/app/src/win/input.rs` | 1,093 | 1,093 | cohesive |
| `desktop/app/src/local_api/pages.rs` | 1,090 | 1,090 | cohesive |
| `desktop/app/src/phone_install.rs` | 1,036 | 1,036 | cohesive |
| `desktop/app/src/call_audio_test.rs` | 1,023 | 1,023 | cohesive |
| `desktop/app/cpp/video_view.cpp` | 1,131 | 1,131 | cohesive |
| `desktop/app/cpp/linux_video_codec.cpp` | 1,109 | 1,109 | cohesive |
| `desktop/app/tests/qml/tst_settingspage.qml` | 1,320 | 1,320 | cohesive QML test |
| `desktop/app/qml/pages/CallsPage.qml` | 1,292 | 1,292 | cohesive |
| `desktop/app/qml/pages/FeaturesGuidePage.qml` | 1,180 | 1,180 | cohesive |
| `desktop/app/qml/pages/AppsPage.qml` | 1,044 | 1,044 | cohesive |
| `desktop/app/tests/qml/tst_shelfwindow.qml` | 1,173 | 1,035 | cohesive QML test |

### Files of 1,500 lines or more

75 hand-written source files (.rs, .kt, .kts, .qml, .cpp, .h, .hpp, .mm, .py, .ps1, .sh, .js, .java; `third_party/` left out) have 1,500 lines or more.

| File | Lines | List |
| :--- | ---: | :--- |
| `core/nectarlink-core/tests/two_devices.rs` | 14,821 | target |
| `core/nectarlink-core/src/node.rs` | 11,122 | target |
| `core/nectarlink-protocol/src/messages.rs` | 10,984 | target |
| `desktop/app/qml/pages/SettingsPage.qml` | 8,189 | target |
| `core/nectarlink-ffi/src/lib.rs` | 7,805 | target |
| `core/nectarlink-core/src/store.rs` | 7,169 | target |
| `desktop/app/src/pc_mirror.rs` | 6,912 | target |
| `core/nectarlink-cli/src/main.rs` | 6,875 | target |
| `desktop/app/src/bridge/app.rs` | 6,413 | target |
| `desktop/app/src/settings.rs` | 5,350 | target |
| `android/.../core/Core.kt` | 5,094 | target |
| `core/nectarlink-core/src/transfer.rs` | 4,873 | target |
| `desktop/app/src/mirror.rs` | 4,834 | target |
| `desktop/app/src/folder_sync.rs` | 4,206 | target |
| `desktop/app/qml/pages/HomePage.qml` | 4,041 | target |
| `android/.../elevated/InputServer.kt` | 4,039 | exception |
| `android/.../ui/remote/PcMirrorView.kt` | 3,787 | target |
| `desktop/app/src/messages.rs` | 3,711 | target |
| `desktop/app/src/photos.rs` | 3,681 | target |
| `core/nectarlink-core/src/localsend.rs` | 3,590 | target |
| `android/.../ui/home/HomeScreen.kt` | 3,530 | target |
| `desktop/app/src/bridge/prefs.rs` | 3,365 | target |
| `desktop/app/cpp/app_helpers.cpp` | 3,187 | target |
| `desktop/app/src/phone_files.rs` | 3,116 | target |
| `desktop/app/qml/IslandWindow.qml` | 2,866 | target |
| `desktop/app/src/storage.rs` | 2,860 | target |
| `desktop/app/src/updater.rs` | 2,816 | target |
| `android/.../elevated/Elevated.kt` | 2,801 | exception |
| `desktop/app/qml/pages/MessagesPage.qml` | 2,799 | target |
| `desktop/app/qml/ShelfWindow.qml` | 2,685 | target |
| `core/nectarlink-core/src/features.rs` | 2,616 | target |
| `desktop/app/src/linux/storage.rs` | 2,502 | target |
| `core/nectarlink-core/src/mirror.rs` | 2,494 | target |
| `desktop/app/tests/qml/tst_islandwindow.qml` | 2,465 | exception |
| `desktop/app/src/webcam.rs` | 2,463 | target |
| `desktop/app/qml/pages/PhotosPage.qml` | 2,431 | target |
| `desktop/app/src/state.rs` | 2,404 | target |
| `core/nectarlink-core/src/storage.rs` | 2,397 | target |
| `android/.../ui/remote/RemoteScreen.kt` | 2,392 | target |
| `core/nectarlink-core/src/usb.rs` | 2,388 | target |
| `desktop/app/src/linux/input.rs` | 2,354 | target |
| `desktop/app/src/home_layout.rs` | 2,299 | target |
| `desktop/app/qml/MirrorWindow.qml` | 2,222 | target |
| `core/nectarlink-core/src/session.rs` | 2,213 | target |
| `desktop/app/src/pc_audio_stream.rs` | 2,138 | target |
| `android/.../ui/walkthrough/WalkthroughScreen.kt` | 2,125 | target |
| `core/nectarlink-core/src/web_share.rs` | 2,120 | target |
| `desktop/app/src/linux/tray.rs` | 2,097 | target |
| `desktop/app/qml/components/PhoneFilesPane.qml` | 2,059 | target |
| `desktop/app/src/mac/storage.rs` | 1,917 | target |
| `core/nectarlink-protocol/src/wire_compat.rs` | 1,915 | exception |
| `desktop/app/src/command_palette.rs` | 1,879 | target |
| `desktop/vcam/src/source.rs` | 1,874 | exception |
| `desktop/app/src/win/unlock.rs` | 1,866 | target |
| `desktop/app/src/pointer_flow.rs` | 1,836 | target |
| `desktop/app/qml/MainWindow.qml` | 1,827 | target |
| `desktop/app/qml/pages/WalkthroughPage.qml` | 1,786 | target |
| `android/.../ui/MainActivity.kt` | 1,781 | target |
| `desktop/app/src/win/tray.rs` | 1,775 | target |
| `desktop/app/src/linux/clipboard.rs` | 1,721 | target |
| `desktop/app/src/mirror_drag.rs` | 1,716 | target |
| `core/nectarlink-core/src/clipboard_history.rs` | 1,696 | target |
| `desktop/app/src/local_api.rs` | 1,675 | target |
| `core/nectarlink-core/src/deck.rs` | 1,673 | target |
| `core/nectarlink-core/src/proximity/mod.rs` | 1,655 | target |
| `desktop/app/src/recordings.rs` | 1,654 | target |
| `desktop/app/src/calls.rs` | 1,651 | target |
| `desktop/app/src/main.rs` | 1,648 | target |
| `desktop/app/qml/components/NowPlaying.qml` | 1,645 | target |
| `desktop/app/src/win/media_sessions.rs` | 1,586 | target |
| `desktop/app/src/win/clipboard.rs` | 1,575 | target |
| `desktop/app/qml/pages/DeckPage.qml` | 1,537 | target |
| `desktop/app/src/hdc.rs` | 1,525 | target |
| `desktop/app/src/win/pointer_hooks.rs` | 1,514 | exception |
| `desktop/app/src/linux/mp4.rs` | 1,509 | target |

### Long functions (§3.1)

| Function | File | Lines | Length | Step |
| :--- | :--- | :--- | ---: | :--- |
| `PcMirrorView` composable | `android/.../ui/remote/PcMirrorView.kt` | L862-3180 | 2,319 | `S-APCVIEW` |
| CLI `run()` | `core/nectarlink-cli/src/main.rs` | L2931-4587 | 1,657 | `S-CLI-RUN` |
| `MainActivity` `App()` | `android/.../ui/MainActivity.kt` | L565-1610 | 1,046 | `S-AMAIN-APP` |
| `Preferences::initialize()` | `desktop/app/src/bridge/prefs.rs` | L981-1993 | 1,013 | `S-PREFS-INIT` |
| `pc_mirror::capture_once()` | `desktop/app/src/pc_mirror.rs` | L4171-5117 | 947 | `S-CAPTURE` |
| `command_palette::build_candidates()` | `desktop/app/src/command_palette.rs` | L535-1315 | 781 | `S-PAL-BUILD` |
| `linux::storage::handle_fuse_request()` | `desktop/app/src/linux/storage.rs` | L1334-1951 | 618 | `S-FUSE` |

### Performance baselines (§7.2)

| Baseline | Result |
| :--- | :--- |
| Test inventories (`cargo test -- --list` per crate) and `two_devices` timing (3 runs) | Workspace tests (`cargo test --workspace --all-targets -- --list`, Windows): 2,943 on `main` (`d5134ef65`), 3,108 on the PR (`67d71dd1e`); core with `test-support`: 906 to 938. Only two test names are gone, `history_items_keep_the_shape_qml_reads` and `history_is_an_empty_list_without_a_node`: they tested the clipboard history JSON that `5c6683fc7` replaced with the `ClipboardHistory` list model, which has 5 tests of its own. `two_devices` timing: pending. |
| Core release benchmarks (`transfer_bench`, `scale_tests`, `W0-PERF` probes) | pending (needs real hardware) |
| `cargo tree -d --target all`, `cargo tree -i ring --target all` | No new duplicate crates (the same 114 lines on `main` and the PR). `ring` gains one path: `nectarlink-desktop-logic` now depends on `nectarlink-core` (`be53300af`), which already used it. |
| Build times and shipped binary sizes | pending (needs real hardware) |
| Windows cold start (`[PERF] cold_start_first_frame_ms`), `--minimized` tray ready, working set, idle CPU, resize, palette | pending (needs real hardware) |
| Android cold/warm start, PSS, gfxinfo, PC-mirror decoder wake-ups | pending (needs real hardware) |
| CI durations (last 5-10 green `main` runs) and failed-then-passed jobs (last 50, `H15`) | The last 50 `CI` runs on `main` (2026-12-15 to 2026-12-19, up to `d5134ef65`): the last 10 green first-attempt runs took 33 to 55 min wall time, median 47 min. Slowest jobs (median): Windows app (x64) 37 min, Windows app (x64) checks 32 min, Windows ARM64 cross build 32 min, macOS release build 27 min, Android store builds 26 min. 4 runs needed a second attempt; the jobs that failed and then passed: Core (windows-latest), Windows app (x64) checks, Licenses and dependencies (1 each). Final failures: Core (windows-latest), Licenses and dependencies, Linux packages and install.sh (1 each). Flaky tests seen: the PC mirror still-screen test, `unplugging_usb_while_on_lan`, `link_state_follows_path_migration` (candidate) and `a_stream_decodes_picture_by_picture` (once in 5); on a busy Windows PC also the touchpad pointer-hook test and the local API port test when tests run in parallel. |
| `H12` phone battery, connected idle (physical phone) | pending (needs real hardware) |
| `H13` reconnect (physical phone, real LAN) | pending (needs real hardware) |
| `H14` crash and hang classes | The top 6 crash classes in the crash reports (2026-12-19): `fb12b5e6490e`, `bluetooth.rs:108`, `PairingNotification` and `WhatsNew` were already fixed on `main` (reports came only from older builds); the Android ANR has no stack, which the report now records; Qt6Quick (#1483) is a scene-graph node freed twice during window teardown, which needs Qt 6.12.0's debug info to confirm. Lower: #1510 heap corruption in MediaControl (no root cause yet), #1449 (likely the same earlier corruption), #1533 AUDIOSES on an Insider build, #1188 mio `is_polling` (its error code is now logged). The refactor changes no crash path; no fix commits. |
| `H9b` desktop memory after visiting every page | pending (needs real hardware) |

### Top-level items of each Rust target

Every top-level item, its first line (doc comments and attributes included) and its last line.

<details><summary><code>core/nectarlink-core/tests/two_devices.rs</code> (298 items)</summary>

```text
    4-9      use std::{
   11-17     use nectarlink_core::{
   18-18     use tempfile::TempDir
   19-19     use tokio::sync::broadcast::Receiver
   21-21     const WAIT
   23-29     fn tiny_jpeg
   31-31     type MmsRecord
   32-33     type DeleteRecord
   34-34     type RichClipboardRecord
   35-35     type LinuxUnlockPause
   36-36     type MirrorStopPause
   38-56     fn wait_for_linux_biometric
   58-160    struct RecordingPlatform
  162-1162   impl Platform for RecordingPlatform
 1164-1236   fn the_phone_sound_sent_as_opus_plays_as_pcm
 1238-1302   fn opus_sound_to_a_pc_that_doesnt_offer_it_ends_as_bad_format
 1304-1307   struct ScreenSink
 1309-1332   impl nectarlink_core::MirrorSink for ScreenSink
 1334-1337   struct TestWebcamSink
 1339-1356   impl nectarlink_core::WebcamSink for TestWebcamSink
 1358-1361   struct TestMicSink
 1363-1373   impl nectarlink_core::MicSink for TestMicSink
 1375-1381   struct TestEchoSink
 1383-1393   impl nectarlink_core::MicSink for TestEchoSink
 1395-1406   enum FakeKeystore
 1408-1409   const FAKE_KEYSTORE_KEY
 1411-1413   fn incoming_staging_roots
 1415-1425   fn incoming_part_dir
 1427-1433   fn no_incoming_partials_left
 1435-1441   struct TestDevice
 1443-1454   fn info
 1456-1462   fn init_logging
 1464-1476   fn start_in
 1478-1480   fn device
 1482-1489   fn device_with
 1491-1507   fn wait_for
 1509-1515   fn wait_online
 1517-1531   fn wait_online_after_start
 1533-1535   fn with_timeout
 1537-1551   fn pair_qr
 1553-1580   fn a_quiet_session_sends_no_pings_after_the_first
 1582-1598   fn qr_pairing_connects_both_devices
 1600-1626   fn update_hints_reach_peers_now_and_on_connect
 1628-1657   fn sent_on_connect_after_online
 1659-1714   fn state_sent_on_connect_comes_after_the_peer_is_online
 1716-1741   fn local_stop_clears_the_initiators_ring_state
 1743-1795   fn ring_and_battery_flow_between_devices
 1797-1830   fn link_test_measures_round_trip_and_both_directions
 1832-1844   fn wrong_pairing_secret_is_rejected
 1846-1861   fn pairing_requires_pairing_mode
 1863-1878   fn too_many_wrong_attempts_end_pairing_mode
 1880-1886   fn sas_code
 1888-1896   fn start_nearby_setup
 1898-1916   fn nearby_pairing_with_matching_codes
 1918-1942   fn nearby_pairing_started_from_the_pc
 1944-1963   fn nearby_pairing_is_refused_by_a_device_not_accepting_it
 1965-1986   fn nearby_pairing_fails_if_either_user_declines
 1988-2012   fn second_nearby_pairing_is_refused_while_one_awaits_confirmation
 2014-2032   fn too_many_failed_nearby_attempts_end_pairing_mode
 2034-2053   fn unpairing_is_mirrored_on_the_other_device
 2055-2092   fn qr_pairing_recovers_after_an_offline_unpair
 2094-2131   fn nearby_pairing_works_again_after_unpairing
 2133-2147   fn nearby_pair
 2149-2190   fn reconnects_after_a_restart
 2192-2267   fn stop_reconnecting_keeps_a_device_disconnected_until_turned_back_on
 2269-2325   fn usb_only_closes_a_lan_session_refuses_new_ones_and_lets_the_pc_back_when_turned_off
 2327-2369   fn a_phone_stopped_and_started_again_in_the_same_process_reconnects
 2371-2412   fn mirror_notices_reach_the_viewer_on_both_platforms
 2414-2484   fn a_video_stream_outlasts_its_reports
 2486-2521   fn mirror_open_waits_for_a_connection_that_is_coming_back
 2523-2536   fn wait_feature
 2538-2597   fn capabilities_follow_power_and_toggles
 2599-2620   fn note
 2622-2625   fn grant_notification_access
 2627-2685   fn notifications_mirror_to_the_pc_and_actions_reach_the_phone
 2687-2738   fn updates_with_the_same_picture_keep_it_on_the_pc
 2740-2768   fn clearing_a_long_list_at_once_dismisses_every_notification_on_the_phone
 2770-2808   fn a_held_pc_gets_no_notifications_and_catches_up_afterwards
 2810-2841   fn a_phone_clears_a_notification_the_pc_forwarded
 2843-2930   fn apps_hidden_on_the_pc_keep_their_notifications_on_the_phone
 2932-2942   fn chat_notes
 2944-2991   fn a_chat_between_two_devices_sends_edits_and_deletes_notes
 2993-3030   fn notification_toggles_are_honored_on_both_devices
 3032-3104   fn a_server_gets_and_keeps_no_phone_notifications
 3106-3185   fn clipboard_text_goes_both_ways_with_consent
 3187-3223   fn a_password_arrives_marked_private_and_leaves_no_record
 3225-3235   fn history_excluded_text_requires_receiver_support
 3237-3288   fn history_excluded_clip_syncs_latest_without_recording_history
 3290-3350   fn clipboard_images_go_both_ways_with_consent
 3352-3423   fn clipboard_history_tracks_text_and_images_and_excludes_otps
 3425-3439   fn player
 3441-3446   fn media_of
 3448-3536   fn media_is_shared_and_controlled_with_consent
 3538-3587   fn pc_playback_reaches_both_phones_with_large_artwork
 3589-3680   fn phones_lock_pcs_and_links_open_on_either_side
 3682-3728   fn two_pcs_open_links_on_each_other
 3730-3741   fn data
 3743-3747   fn outgoing
 3749-3761   fn wait_transfer
 3763-3770   fn saved
 3772-3808   fn files_arrive_intact_under_free_names
 3810-3831   fn files_for_sharing_preserve_the_request_from_queue_to_receiver
 3833-3866   fn folders_arrive_with_their_layout
 3868-3909   fn the_phone_sound_volume_is_shared_both_ways
 3911-4013   fn the_phone_sound_plays_on_the_pc_without_its_screen
 4015-4182   fn the_phone_screen_streams_to_the_pc
 4184-4228   fn a_pcs_mouse_goes_over_to_another_pc_with_remote_input_on
 4230-4270   fn pointer_enter_prompts_without_input_inject_and_reports_accessibility_refusal
 4272-4298   fn phone_cannot_use_pointer_control_on_desktop
 4300-4325   fn pointer_leave_completes_before_following_pointer_enter
 4327-4388   fn slow_pointer_where_does_not_block_pointer_moves
 4390-4472   fn the_pcs_mouse_goes_over_to_a_phone_that_takes_it
 4474-4636   fn a_pc_looks_after_the_phones_apps
 4638-4897   fn phone_apps_open_in_windows_of_their_own
 4899-4965   fn the_pc_backs_up_texts_once_both_allow_it_and_keeps_each_once
 4967-5192   fn the_pc_reads_and_sends_texts_through_the_phone
 5194-5289   fn calls_show_on_the_pc_which_can_answer_them
 5291-5360   fn a_call_whose_end_was_lost_ends_on_the_pc
 5362-5424   fn app_calls_are_answered_without_phone_call_control
 5426-5495   fn new_photos_reach_the_pc_and_come_when_asked
 5497-5536   fn files_need_the_toggle_and_can_be_cancelled
 5538-5571   fn transfers_resume_after_the_receiver_restarts
 5573-5622   fn slow_rpc_does_not_block_control_stream
 5624-5717   fn call_log_and_dial_work_and_respect_permissions_and_toggles
 5719-5772   fn contacts_list_search_page_and_respect_permissions_and_toggles
 5774-5898   fn gallery_albums_paging_thumbs_download_and_toggles
 5900-6030   fn remote_input_needs_toggle_and_delivers_motion_keys_and_slides
 6032-6115   fn gamepad_goes_to_pcs_that_offer_it_reliably_or_by_datagram
 6117-6330   fn linux_unlock_round_trip_binds_the_paired_devices_and_account
 6332-6377   fn linux_unlock_over_a_usb_only_session
 6379-6395   fn unlock_from_phone_when_local
 6397-6426   fn phone_initiated_unlock_requires_both_toggles_and_pc_acceptance
 6428-6457   fn a_phone_hears_why_its_pc_wont_unlock
 6459-6547   fn a_phone_unlocks_its_pc_only_as_enrolled_and_with_its_biometric
 6549-6583   fn declined_unlock_prompts_count_toward_the_lockout
 6585-6619   fn a_prompt_the_phone_closed_by_itself_isnt_counted
 6621-6664   fn a_linux_prompt_the_phone_closed_by_itself_isnt_counted
 6666-6666   const UNLOCK_SID
 6668-6680   fn unlock_enroll
 6682-6693   fn unlock_enrolled
 6695-6709   fn unlock_when_local
 6711-6722   fn part
 6724-6730   fn rejoin
 6732-6739   fn eventually
 6741-6767   fn a_phone_with_unlocking_off_isnt_asked_or_counted
 6769-6801   fn a_resting_phone_isnt_counted
 6803-6825   fn unlocking_turned_off_on_an_away_phone_reaches_the_pc_later
 6827-6856   fn a_user_forgotten_while_the_phone_is_away_is_forgotten_there_later
 6858-6882   fn a_forget_that_wasnt_sent_doesnt_undo_a_new_enrollment
 6884-6932   fn linux_unlock_forgets_reach_an_away_phone_later
 6934-6963   fn unlocking_turned_off_and_straight_back_on_owes_nothing
 6965-7024   fn an_owed_forget_stays_until_delivered_and_isnt_brought_back
 7026-7096   fn voice_recordings_arrive_with_markers_and_respect_capability_and_toggle
 7098-7295   fn phone_toggles_arrive_on_connect_change_and_respect_capabilities_and_toggle
 7297-7333   fn wake_relay_is_only_for_a_paired_pcs_own_address
 7335-7427   fn wake_info_syncs_persists_respects_toggle_and_sends_magic_packet
 7429-7482   fn a_deck_tiles_picture_reaches_the_phone_checked_against_its_id
 7484-7602   fn deck_layout_and_state_arrive_press_runs_action_and_respects_toggles_and_unknown_tile
 7604-7638   fn a_phone_browses_a_pcs_shared_folders
 7640-7665   fn a_folder_too_big_for_one_answer_is_listed_whole
 7667-7693   fn pc_storage_changes_are_not_hidden_by_the_pc_browser_toggle
 7695-7706   fn pc_audio_stops_when_media_is_turned_off
 7708-7948   fn phone_storage_lists_reads_ranges_writes_resumes_mutates_and_enforces_security
 7950-8013   fn storage_thumb_round_trips_and_gates_by_capability_and_toggle
 8015-8072   fn storage_streams_ask_allow_once_when_proximity_is_unknown
 8074-8140   fn storage_streams_share_one_allow_once_and_stay_quiet_after_not_now
 8142-8145   fn the_phone_camera_streams_to_the_pc_as_a_webcam
 8147-8150   fn the_phone_negotiates_hevc_only_with_an_advertising_receiver
 8152-8160   fn screen_mirroring_prefers_hevc_only_when_the_receiver_advertises_it
 8162-8169   fn screen_mirroring_uses_h264_for_receivers_without_hevc_support
 8171-8250   fn webcam_round_trip
 8252-8425   fn pc_audio_volume_mute_output_devices_and_smart_clipboard_context_chips_flow_end_to_end
 8427-8529   fn live_notifications_and_task_notify_flow_end_to_end
 8531-8573   fn material_you_accent_syncs_updates_live_and_persists_offline
 8575-8750   fn timeline_records_files_clips_links_photos_recordings_and_sessions_without_duplicating_clips
 8752-8859   fn messaging_style_notifications_populate_unified_chat_threads_and_reply
 8861-8932   fn mms_image_attachments_send_over_sms_service
 8934-9096   fn continuity_camera_photo_and_scan_flow
 9098-9171   fn continuity_camera_cancel_propagates
 9173-9211   fn continuity_camera_respects_photos_toggle
 9213-9305   fn a_phones_wallpaper_comes_when_asked_again_on_change_and_respects_both_photos_toggles
 9307-9347   fn a_slow_wallpaper_read_holds_up_nothing_else_from_that_pc
 9349-9363   fn a_phone_from_before_wallpapers_isnt_asked
 9365-9392   fn a_capture_the_pc_never_asked_for_isnt_saved
 9394-9483   fn data_retention_counts_and_clear_all_local_data_preserves_pairing_and_settings
 9485-9508   fn start_localsend_in
 9510-9519   fn wait_localsend_receiving
 9521-9546   fn localsend_is_off_by_default_and_persists_setting
 9548-9568   fn localsend_turns_on_from_a_thread_outside_the_runtime
 9570-9588   fn localsend_coexists_when_port_is_already_bound
 9590-9618   fn a_paired_device_is_left_out_of_localsend_nearby
 9620-9717   fn localsend_discovers_peer_requires_accept_and_transfers_files_over_https
 9719-9737   fn localsend_request
 9739-9754   fn localsend_offer
 9756-9767   fn part_files
 9769-9850   fn localsend_refuses_duplicate_ids_and_records_a_cancelled_partial_delivery
 9852-9858   fn start_receiving_localsend
 9860-9902   fn localsend_cancelling_an_accepted_idle_receive_ends_it
 9904-9928   fn localsend_limits_waiting_prompts_per_sender
 9930-9985   fn localsend_declining_transfer_returns_denied_to_sender
 9987-10071  fn transfer_blake3_integrity_verified_and_mismatch_keeps_partial
10073-10154  fn transfer_manual_pause_and_resume_both_sides
10156-10182  fn a_resume_that_overtakes_its_pause_still_resumes
10184-10243  fn an_incoming_row_ends_on_cancel_once_the_sender_is_gone
10245-10299  fn battery_signal_strength_and_peer_diagnostics_flow
10301-10308  fn start_usb_device
10310-10318  fn start_usb_device_in
10320-10330  fn start_pinned_usb_device_in
10332-10355  fn start_usb_node
10357-10361  fn usb_nonce
10363-10372  fn usb_tunnel_from_adb
10374-10468  fn a_usb_tunnel_adb_did_not_open_pairs_only_in_pairing_mode
10470-10493  fn usb_tunnel_pairing_needs_adb_to_be_possible
10495-10545  fn a_usb_listener_adb_did_not_vouch_for_pairs_with_the_pc_only_in_pairing_mode
10547-10591  fn two_profiles_on_one_phone_each_get_their_own_usb_port
10593-10751  fn usb_auto_pair_requires_consent_on_both_sides_and_connects_over_usb
10753-10892  fn usb_transport_carries_features_when_wifi_unavailable
10894-10952  fn a_phone_can_only_list_and_view_windows_from_a_pc_that_shares_its_screen
10954-11052  fn a_phone_views_the_pcs_webcam_only_from_a_pc_that_offers_it
11054-11111  fn a_phone_picks_which_of_the_pcs_screens_it_views
11113-11161  fn a_phone_viewing_a_pc_asks_for_its_sound_only_where_it_is_sent
11163-11166  fn ordered_pc_mirror_control_waits_for_stop_before_restarting
11168-11171  fn default_pc_mirror_control_still_acknowledges_a_stop_without_waiting
11173-11239  fn pc_mirror_stop_with_concurrent_requests
11241-11362  fn reverse_mirror_requires_pc_consent_and_remote_input_toggle
11364-11442  fn phone_stylus_reaches_a_pc_that_takes_its_pen
11444-11486  fn a_pc_takes_no_pen_from_a_phone_it_doesnt_share_its_screen_with
11488-11568  fn queue_offline_fifo_clipboard_replacement_and_drain_on_reconnect
11570-11627  fn queue_survives_node_restart_and_delivers_on_reconnect
11629-11767  fn queue_source_file_deleted_or_modified_fails_cleanly_and_retry_works
11769-11841  fn queue_cancel_waiting_and_mid_transfer_cleans_up_and_unpair_drops_queue
11843-11848  fn database_contains
11850-11893  fn clearing_removes_queued_clips_and_links_but_not_files
11895-12009  fn queue_offline_no_busy_loop_timeline_only_on_delivery_and_clear_history_preserves_queue
12011-12048  fn a_phone_switches_the_pcs_wifi_and_bluetooth
12050-12059  fn a_pc_without_radio_controls_is_not_asked
12061-12087  fn pc_audio_reaches_the_phone_over_both_paths
12089-12151  fn play_on_phone_offers_a_video_file_the_phone_reads_in_ranges
12153-12227  fn play_on_phone_lets_the_phone_watch_only_what_the_pc_offered
12229-12239  fn play_on_phone_needs_a_phone_that_can_watch
12241-12367  fn a_calls_sound_moves_to_the_pc_and_back
12369-12439  fn a_test_sound_goes_to_the_phone_and_comes_back_with_no_call
12441-12503  fn a_call_ringing_on_the_phone_ends_a_sound_test
12505-12560  fn an_older_phone_has_no_test_and_a_test_gives_way_to_a_calls_sound
12562-12614  fn a_phone_streams_its_microphone_when_its_user_agrees
12616-12643  fn a_phone_can_start_its_microphone_for_a_pc_itself
12645-12666  fn a_pc_hears_when_the_phone_declines_its_microphone_request
12668-12683  fn a_pc_without_mic_listen_refuses_a_phones_microphone
12685-12716  fn a_phones_notifications_show_on_a_paired_tablet_that_shows_them
12718-12740  fn a_phone_keeps_its_notifications_from_a_phone_that_doesnt_show_them
12742-12826  fn usb_upgrade_reconnect_and_realtime_pcm_do_not_starve_control_rpcs
12828-12866  fn bench_file_throughput
12868-12883  fn phone_with_install_id
12885-12915  fn a_reinstalled_phone_replaces_its_old_pairing
12917-12920  fn install_id_of
12922-12934  fn pair_nearby_from
12936-12956  fn two_pcs_see_different_install_ids_for_one_phone_and_never_its_secret
12958-13001  fn a_reinstalled_phone_replaces_its_old_pairing_after_nearby_pairing
13003-13047  fn one_time_screen_consent_ends_with_the_pairing
13049-13078  fn notification_history_keeps_the_newest_thousand
13080-13098  fn elevated_over_usb_is_refused_without_a_usb_connection
13100-13106  struct MockAdbServer
13108-13190  impl MockAdbServer
13192-13196  impl Drop for MockAdbServer
13198-13212  fn start_pc_with_adb
13214-13254  fn elevated_starts_over_wireless_adb_without_opening_usb_tunnel
13256-13289  fn elevated_over_wireless_adb_is_refused_when_probe_names_another_device
13291-13376  fn spoofed_usb_hello_is_not_trusted_without_matching_quic_identity
13378-13408  fn pc_active_needs_notifications_on_both_sides
13410-13455  fn report_parts_come_at_once_and_logs_only_when_shared
13457-13528  fn a_bluetooth_link_carries_light_messages_only
13530-13662  fn link_state_follows_path_migration_without_waiting_for_heartbeat
13664-13679  fn a_bluetooth_link_isnt_wanted_while_only_the_cable_is
13681-13687  struct SlowLink
13689-13740  impl SlowLink
13742-13747  struct CutLink
13749-13771  impl CutLink
13773-13831  fn a_dropped_bluetooth_link_ends_the_session_instead_of_calling_it_the_lan
13833-13898  fn a_cable_plugged_in_under_a_bluetooth_link_moves_the_session_onto_it
13900-13976  fn unplugging_usb_while_on_lan_keeps_the_session_and_returns_to_lan
13978-14101  fn quick_settings_work_over_bluetooth_and_a_network_change_keeps_the_link
14103-14114  fn a_bluetooth_link_from_an_unpaired_pc_goes_nowhere
14116-14125  fn until
14127-14164  fn the_beacon_is_for_paired_phones_that_ask_for_it
14166-14235  fn a_pc_sees_what_the_phone_allows_and_can_ask_for_it
14239-14253  fn pc_hears_proximity
14255-14267  fn beacon_frame_heard
14269-14271  fn notify_while_near
14273-14349  fn notifications_are_held_while_the_phone_is_away_and_the_holds_compose
14351-14417  fn the_phone_says_why_it_cant_tell_and_the_pc_says_its_beacon_state
14419-14474  fn the_pc_broadcasts_for_a_local_phone_judging_by_its_beacon_only
14476-14537  fn mirroring_needs_the_phone_near_and_stops_when_it_moves_away
14539-14559  fn pc_audio_pcm_arrives_intact
14561-14616  fn the_magnifier_steps_reach_a_pc_that_offers_it_and_one_that_cannot_says_so
14618-14685  fn a_silenced_ring_reaches_capable_pcs_and_one_that_connects_later
14687-14690  fn link_bytes
14692-14770  fn three_devices_at_rest_send_next_to_nothing
14772-14821  fn the_same_state_sent_over_and_over_is_held_to_a_few_copies
```

</details>

<details><summary><code>core/nectarlink-protocol/src/messages.rs</code> (487 items)</summary>

```text
    4-4      use serde::{Deserialize, Serialize}
    6-6      use crate::{DeviceId, ErrorCode}
    8-52     fn jpeg_dimensions
   54-57     fn valid_jpeg_within
   59-249    mod types
  251-265    enum DeviceKind
  267-279    enum PowerLevel
  281-289    impl PowerLevel
  291-299    mod screen_limits
  301-303    fn approx_eq_f32
  305-307    fn round_norm
  309-316    struct ScreenRect
  318-325    impl PartialEq for ScreenRect
  327-344    impl ScreenRect
  346-353    struct ScreenCorners
  355-362    impl PartialEq for ScreenCorners
  364-376    impl ScreenCorners
  378-394    struct ScreenShape
  396-404    impl PartialEq for ScreenShape
  406-465    impl ScreenShape
  467-490    struct DeviceInfo
  492-493    const MAX_DEVICE_NAME_CHARS
  494-495    const MAX_DEVICE_OS_CHARS
  497-505    fn clean_device_text
  507-519    impl DeviceInfo
  521-522    const INSTALL_ID_LEN
  524-527    fn is_valid_install_id
  529-543    struct Hello
  545-553    impl Hello
  555-568    struct HelloUpdate
  570-574    struct Ping
  576-577    type Pong
  579-607    struct Battery
  609-633    impl Battery
  635-641    struct Ring
  643-646    struct RingStopped
  648-656    struct PermAsk
  658-674    impl PermAsk
  676-681    struct ErrorBody
  683-689    struct StreamHeader
  691-693    struct Empty
  697-702    struct PairRequest
  704-707    struct PairAccept
  709-714    struct PairCommit
  716-721    struct PairNonce
  723-727    struct PairReveal
  729-737    struct PairConfirmed
  739-747    impl PairConfirmed
  751-775    mod notify_limits
  777-779    fn default_live_v
  781-783    fn default_conversation_v
  785-793    struct LiveSegment
  795-803    struct LivePoint
  805-836    struct NotificationLive
  838-852    impl Default for NotificationLive
  854-869    impl std::fmt::Debug for NotificationLive
  871-922    impl NotificationLive
  924-940    struct NotificationChatMessage
  942-951    impl std::fmt::Debug for NotificationChatMessage
  953-970    struct NotificationConversation
  972-982    impl std::fmt::Debug for NotificationConversation
  984-1014   impl NotificationConversation
 1016-1025   struct NotificationAction
 1027-1071   struct Notification
 1073-1085   impl std::fmt::Debug for Notification
 1087-1091   fn truncate_chars
 1093-1097   fn clean_text
 1099-1142   impl Notification
 1144-1147   struct NotifySnapshot
 1149-1165   mod chat
 1167-1172   struct ChatMessage
 1174-1179   impl std::fmt::Debug for ChatMessage
 1181-1185   impl ChatMessage
 1187-1192   struct ChatEdit
 1194-1199   impl std::fmt::Debug for ChatEdit
 1201-1205   impl ChatEdit
 1207-1211   struct ChatDelete
 1213-1217   impl ChatDelete
 1219-1225   struct NotifyHide
 1227-1241   impl NotifyHide
 1243-1247   struct NotifyHold
 1249-1253   struct NotifyKey
 1255-1260   impl std::fmt::Debug for NotifyKey
 1262-1269   struct NotifyAction
 1271-1275   impl std::fmt::Debug for NotifyAction
 1279-1286   mod media_limits
 1288-1297   mod media_actions
 1299-1331   struct MediaPlayer
 1333-1342   impl std::fmt::Debug for MediaPlayer
 1344-1372   impl MediaPlayer
 1374-1378   struct MediaState
 1380-1388   struct MediaCommand
 1390-1402   mod media_watch
 1404-1415   struct WatchFile
 1417-1423   impl WatchFile
 1425-1431   struct MediaFileRead
 1433-1438   struct MediaFileMeta
 1440-1453   struct MediaWatch
 1455-1461   impl MediaWatch
 1465-1472   struct PcPower
 1474-1485   mod pc_power
 1487-1488   const LINK_MAX_BYTES
 1490-1502   mod wake
 1504-1524   fn parse_mac
 1526-1529   fn format_mac
 1531-1540   fn magic_packet
 1542-1559   fn ipv4_broadcast
 1561-1567   fn parse_wake_broadcast
 1569-1580   struct PcWakeInfo
 1582-1590   impl std::fmt::Debug for PcWakeInfo
 1592-1658   impl PcWakeInfo
 1660-1667   struct WakeRelay
 1669-1676   struct AudioPcmFrame
 1680-1834   mod mirror
 1836-1847   mod platform
 1849-1900   mod app_manage
 1902-1911   fn is_package_name
 1913-1922   fn app_key
 1924-1939   fn parse_app_key
 1941-1944   fn is_app_key
 1946-2012   struct MirrorStart
 2014-2036   impl std::fmt::Debug for MirrorStart
 2038-2102   impl MirrorStart
 2104-2112   struct MirrorPower
 2114-2122   struct MirrorRotate
 2124-2129   struct MirrorSound
 2131-2137   struct MirrorVolume
 2139-2143   impl MirrorVolume
 2145-2151   struct MirrorSession
 2153-2162   struct MirrorStop
 2164-2171   impl MirrorStop
 2173-2180   struct MirrorNotice
 2182-2186   impl MirrorNotice
 2188-2203   struct MirrorDisplay
 2205-2213   struct MirrorDisplays
 2215-2226   impl MirrorDisplays
 2228-2235   struct MirrorWindow
 2237-2245   impl std::fmt::Debug for MirrorWindow
 2247-2253   struct MirrorWindows
 2255-2257   fn valid_mirror_window_id
 2259-2268   impl MirrorWindows
 2270-2276   struct MirrorOpenNotification
 2278-2283   impl std::fmt::Debug for MirrorOpenNotification
 2285-2290   impl MirrorOpenNotification
 2292-2302   struct MirrorResize
 2304-2317   impl MirrorResize
 2319-2355   struct PhoneApp
 2357-2370   impl std::fmt::Debug for PhoneApp
 2372-2376   struct AppUninstall
 2378-2382   impl AppUninstall
 2384-2390   struct AppManage
 2392-2402   impl AppManage
 2404-2419   struct AppsQuery
 2421-2425   struct PhoneApps
 2427-2452   enum MirrorInput
 2454-2456   fn is_first_finger
 2458-2464   enum TouchAction
 2466-2513   mod mirror_keys
 2515-2526   fn mirror_input_envelope
 2528-2540   impl std::fmt::Debug for MirrorInput
 2542-2562   impl MirrorInput
 2566-2573   enum PointerEdge
 2575-2581   struct PointerEnter
 2583-2587   impl PointerEnter
 2589-2599   struct PointerScreen
 2601-2608   impl PointerScreen
 2610-2621   struct PointerMove
 2623-2633   impl PointerMove
 2635-2641   struct PointerAt
 2643-2647   impl PointerAt
 2649-2665   struct MirrorConfig
 2667-2684   impl MirrorConfig
 2686-2695   struct MirrorAudioConfig
 2697-2724   impl MirrorAudioConfig
 2728-2741   mod elevated
 2743-2751   struct ElevatedUsbStart
 2753-2761   impl ElevatedUsbStart
 2763-2767   struct ElevatedUsbReady
 2769-2773   fn is_shell_word
 2775-2796   fn is_valid_app_apk
 2798-2803   fn is_own_package
 2805-2823   fn is_valid_grant
 2825-2835   mod mic
 2837-2859   mod webcam
 2861-2863   fn default_webcam_camera
 2865-2867   fn default_webcam_fps
 2869-2871   fn default_webcam_bitrate
 2873-2890   struct WebcamStart
 2892-2902   impl Default for WebcamStart
 2904-2912   impl WebcamStart
 2914-2938   struct WebcamConfig
 2940-2948   struct WebcamPicture
 2950-2958   impl WebcamPicture
 2960-2962   fn default_webcam_max_height
 2964-2983   impl WebcamConfig
 2987-3012   mod continuity_camera
 3014-3022   enum CameraCaptureMode
 3024-3043   impl CameraCaptureMode
 3045-3050   struct CameraCaptureRequest
 3052-3056   struct CameraCaptureOk
 3058-3064   struct CameraCaptureCancel
 3066-3079   struct CameraCaptureResultMeta
 3081-3093   impl std::fmt::Debug for CameraCaptureResultMeta
 3097-3136   mod sms
 3138-3163   struct SmsThread
 3165-3174   impl std::fmt::Debug for SmsThread
 3176-3184   struct SmsPart
 3186-3210   struct SmsMessage
 3212-3222   impl std::fmt::Debug for SmsMessage
 3224-3228   struct SmsThreadsGet
 3230-3234   struct SmsThreads
 3236-3244   struct SmsMessagesGet
 3246-3250   struct SmsMessages
 3252-3259   struct SmsAttachment
 3261-3265   impl std::fmt::Debug for SmsAttachment
 3267-3286   impl SmsAttachment
 3288-3306   struct SmsSend
 3308-3319   impl std::fmt::Debug for SmsSend
 3321-3331   impl SmsSend
 3333-3337   struct SmsPartGet
 3339-3345   struct SmsPartData
 3347-3351   impl std::fmt::Debug for SmsPartData
 3353-3357   struct SmsMarkRead
 3359-3364   impl SmsMarkRead
 3366-3371   fn is_message_id
 3373-3380   struct SmsMarkUnread
 3382-3388   impl SmsMarkUnread
 3390-3403   struct SmsDelete
 3405-3421   impl SmsDelete
 3423-3429   struct SmsChanged
 3433-3453   mod backup
 3455-3462   enum BackupSet
 3464-3474   impl BackupSet
 3476-3478   type BackupColumns
 3480-3487   fn columns_valid
 3489-3497   struct BackupListGet
 3499-3503   impl BackupListGet
 3505-3511   struct BackupPartRow
 3513-3518   impl std::fmt::Debug for BackupPartRow
 3520-3533   struct BackupRow
 3535-3545   impl std::fmt::Debug for BackupRow
 3547-3556   impl BackupRow
 3558-3562   struct BackupList
 3564-3570   struct BackupPartGet
 3572-3576   impl BackupPartGet
 3578-3585   struct BackupPartData
 3587-3591   impl std::fmt::Debug for BackupPartData
 3593-3597   impl BackupPartData
 3601-3682   mod calls
 3684-3696   struct CallControls
 3698-3747   struct CallState
 3749-3751   fn yes
 3753-3764   impl std::fmt::Debug for CallState
 3766-3801   impl CallState
 3803-3811   struct CallAction
 3813-3816   fn is_dtmf_digit
 3818-3838   struct CallLogEntry
 3840-3849   impl std::fmt::Debug for CallLogEntry
 3851-3858   struct CallLogGet
 3860-3864   struct CallLog
 3866-3868   struct CallLogChanged
 3870-3878   struct CallDial
 3880-3885   impl std::fmt::Debug for CallDial
 3887-3894   impl CallDial
 3896-3900   struct CallAudioStart
 3902-3906   impl CallAudioStart
 3908-3921   struct CallAudioStop
 3923-3951   impl CallAudioStop
 3953-3955   fn is_valid_sim_id
 3957-3963   struct CallSim
 3965-3972   struct CallSims
 3974-3984   impl CallSims
 3988-4001   mod contacts
 4003-4010   struct ContactNumber
 4012-4017   impl std::fmt::Debug for ContactNumber
 4019-4031   struct Contact
 4033-4042   impl std::fmt::Debug for Contact
 4044-4052   struct ContactsListGet
 4054-4056   fn is_zero
 4058-4067   impl std::fmt::Debug for ContactsListGet
 4069-4073   struct ContactsList
 4075-4077   struct ContactsChanged
 4081-4117   mod photos
 4119-4134   struct PhotoNew
 4136-4146   impl std::fmt::Debug for PhotoNew
 4148-4169   impl PhotoNew
 4171-4176   fn is_valid_photo_id
 4178-4190   struct PhotoAlbum
 4192-4197   impl std::fmt::Debug for PhotoAlbum
 4199-4201   struct PhotoAlbumsGet
 4203-4208   struct PhotoAlbumsList
 4210-4225   struct PhotoListGet
 4227-4236   impl std::fmt::Debug for PhotoListGet
 4238-4256   struct PhotoItem
 4258-4268   impl std::fmt::Debug for PhotoItem
 4270-4275   struct PhotoItems
 4277-4281   struct PhotoThumbsGet
 4283-4287   struct PhotoDelete
 4289-4293   struct PhotosDeleted
 4295-4301   struct PhotoThumb
 4303-4308   impl std::fmt::Debug for PhotoThumb
 4310-4315   struct PhotoThumbsList
 4317-4330   struct PhotoGet
 4332-4362   impl PhotoGet
 4364-4369   struct PhotoSending
 4371-4373   struct PhotosChanged
 4375-4376   const UPDATE_HINT
 4378-4387   struct UpdateHint
 4389-4399   impl UpdateHint
 4401-4408   struct LinkOpen
 4410-4418   impl std::fmt::Debug for LinkOpen
 4420-4428   mod task_notify
 4430-4446   struct TaskNotify
 4448-4458   impl std::fmt::Debug for TaskNotify
 4460-4512   impl TaskNotify
 4516-4541   mod files
 4543-4551   struct RecordingMarker
 4553-4561   impl std::fmt::Debug for RecordingMarker
 4563-4571   impl RecordingMarker
 4573-4585   struct FileEntry
 4587-4592   impl std::fmt::Debug for FileEntry
 4594-4600   impl FileEntry
 4602-4620   struct FilesOffer
 4622-4634   impl std::fmt::Debug for FilesOffer
 4636-4640   struct FilesAccept
 4642-4646   struct FilesControl
 4648-4652   impl FilesControl
 4654-4662   fn is_valid_file_name
 4664-4670   fn is_valid_folder
 4672-4675   fn is_valid_blake3_hex
 4677-4680   fn is_valid_transfer_id
 4682-4700   impl FilesOffer
 4704-4705   const CLIP_MAX_BYTES
 4707-4723   struct ClipSet
 4725-4735   impl ClipSet
 4737-4747   impl std::fmt::Debug for ClipSet
 4749-4759   mod clip
 4761-4771   struct ClipImage
 4773-4778   impl ClipImage
 4780-4785   struct PeerIdentity
 4787-4808   mod remote
 4810-4835   struct PadState
 4837-4857   impl PadState
 4859-4866   enum MouseButton
 4868-4875   enum ButtonAction
 4877-4885   enum KeyMod
 4887-4896   enum SlideAction
 4898-4970   mod remote_keys
 4972-4997   enum TouchGesture
 4999-5010   enum MagnifyAction
 5012-5053   enum RemoteInput
 5055-5074   impl std::fmt::Debug for RemoteInput
 5076-5155   impl RemoteInput
 5159-5179   mod toggles
 5181-5195   mod toggle_ids
 5197-5202   mod ringer_modes
 5204-5224   struct PhoneToggles
 5226-5243   impl PhoneToggles
 5245-5252   enum PhoneToggleValue
 5254-5259   struct PhoneToggleSet
 5261-5283   impl PhoneToggleSet
 5287-5311   mod deck
 5313-5464   mod deck_kinds
 5466-5527   mod deck_icons
 5529-5541   mod deck_colors
 5543-5547   fn is_valid_deck_id
 5549-5552   fn is_valid_deck_label
 5554-5566   fn sanitize_deck_label
 5568-5585   struct DeckTile
 5587-5597   impl std::fmt::Debug for DeckTile
 5599-5649   impl DeckTile
 5651-5658   struct DeckPage
 5660-5668   impl std::fmt::Debug for DeckPage
 5670-5674   struct DeckLayout
 5676-5766   impl DeckLayout
 5768-5772   impl Default for DeckLayout
 5774-5781   struct AudioOutputDevice
 5783-5788   impl std::fmt::Debug for AudioOutputDevice
 5790-5823   impl AudioOutputDevice
 5825-5850   struct DeckState
 5852-5910   impl DeckState
 5912-5936   mod deck_image
 5938-5942   struct DeckImageGet
 5944-5948   impl DeckImageGet
 5950-5956   struct DeckImage
 5958-5963   impl std::fmt::Debug for DeckImage
 5965-5969   struct DeckPress
 5971-5975   impl DeckPress
 5977-5994   struct PcAudioSet
 5996-6006   impl std::fmt::Debug for PcAudioSet
 6008-6025   impl PcAudioSet
 6027-6035   struct PcRadioSet
 6037-6041   impl PcRadioSet
 6045-6070   mod storage
 6072-6079   fn is_valid_storage_name
 6081-6097   fn is_valid_storage_path
 6099-6103   fn is_valid_storage_dir_path
 6105-6110   fn is_valid_storage_id
 6112-6121   struct StorageList
 6123-6125   fn is_zero_u64
 6127-6131   impl std::fmt::Debug for StorageList
 6133-6137   impl StorageList
 6139-6147   struct StorageEntry
 6149-6158   impl std::fmt::Debug for StorageEntry
 6160-6175   impl StorageEntry
 6177-6185   struct StorageEntries
 6187-6195   struct StorageRead
 6197-6204   impl std::fmt::Debug for StorageRead
 6206-6210   impl StorageRead
 6212-6218   struct StorageReadMeta
 6220-6230   struct StorageWriteOffer
 6232-6239   impl std::fmt::Debug for StorageWriteOffer
 6241-6248   impl StorageWriteOffer
 6250-6254   struct StorageWriteAccept
 6256-6265   struct StorageWriteDone
 6267-6271   struct StorageMkdir
 6273-6277   impl std::fmt::Debug for StorageMkdir
 6279-6283   impl StorageMkdir
 6285-6295   struct StorageRename
 6297-6301   impl std::fmt::Debug for StorageRename
 6303-6307   impl StorageRename
 6309-6315   struct StorageDelete
 6317-6321   impl std::fmt::Debug for StorageDelete
 6323-6327   impl StorageDelete
 6329-6333   struct StorageChanged
 6335-6339   impl std::fmt::Debug for StorageChanged
 6341-6345   impl StorageChanged
 6347-6351   struct StorageThumb
 6353-6357   impl std::fmt::Debug for StorageThumb
 6359-6363   impl StorageThumb
 6365-6370   struct StorageThumbData
 6372-6377   impl std::fmt::Debug for StorageThumbData
 6379-6385   impl StorageThumbData
 6389-6423   mod diag
 6425-6432   struct LinkTestAsk
 6434-6438   impl LinkTestAsk
 6440-6445   struct LinkTestDone
 6447-6459   struct DiagAsk
 6461-6480   struct DiagFacts
 6482-6487   struct DiagDay
 6489-6511   struct DiagCrash
 6513-6527   enum DiagLogState
 6529-6542   struct DiagPart
 6544-6585   impl DiagPart
 6587-6597   struct DiagLog
 6599-6619   impl DiagLog
 6623-6688   mod unlock
 6690-6700   struct UnlockEnroll
 6702-6709   impl UnlockEnroll
 6711-6720   impl std::fmt::Debug for UnlockEnroll
 6722-6727   struct UnlockWrapped
 6729-6733   impl UnlockWrapped
 6735-6739   impl std::fmt::Debug for UnlockWrapped
 6741-6751   struct UnlockRequest
 6753-6762   impl UnlockRequest
 6764-6772   impl std::fmt::Debug for UnlockRequest
 6774-6782   struct UnlockRelease
 6784-6788   impl UnlockRelease
 6790-6794   impl std::fmt::Debug for UnlockRelease
 6796-6802   struct UnlockForget
 6806-6810   mod linux_unlock
 6812-6818   struct LinuxUnlockEnroll
 6820-6824   impl std::fmt::Debug for LinuxUnlockEnroll
 6826-6830   impl LinuxUnlockEnroll
 6832-6836   struct LinuxUnlockEnrolled
 6838-6842   impl std::fmt::Debug for LinuxUnlockEnrolled
 6844-6849   impl LinuxUnlockEnrolled
 6851-6858   struct LinuxUnlockChallenge
 6860-6871   impl LinuxUnlockChallenge
 6873-6877   impl std::fmt::Debug for LinuxUnlockChallenge
 6879-6883   struct LinuxUnlockSigned
 6885-6889   impl std::fmt::Debug for LinuxUnlockSigned
 6891-6897   impl LinuxUnlockSigned
 6899-6904   enum LinuxUnlockForget
 6906-6973   mod proximity
 6975-6987   struct ProximityGates
 6989-7005   struct ProximityState
 7007-7020   impl ProximityState
 7022-7032   struct ProximityWatch
 7034-7039   struct PcBeaconState
 7041-7045   impl PcBeaconState
 7049-7082   mod wallpaper
 7084-7090   struct WallpaperWatch
 7092-7100   struct Wallpaper
 7102-7110   impl std::fmt::Debug for Wallpaper
 7112-7134   impl Wallpaper
 7136-10984  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/node.rs</code> (123 items)</summary>

```text
    5-10     use std::{
   12-21     use iroh::{
   22-22     use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup}
   23-30     use nectarlink_protocol::{
   31-31     use tokio::sync::{Notify, broadcast}
   32-32     use tokio_util::sync::CancellationToken
   34-47     use crate::{
   49-49     const DIAL_TIMEOUT
   50-52     const CANCEL_CONFIRM_TIMEOUT
   53-53     const BACKOFF_MIN
   54-58     const BACKOFF_MAX
   59-61     const RECONNECT_TOGGLE
   62-63     const DEFER_DIAL
   64-66     const USB_DIAL_GRACE
   67-70     const EVENT_CAPACITY
   71-76     const KEEP_ALIVE_INTERVAL
   77-77     const IDLE_TIMEOUT
   78-84     const MDNS_FAST
   85-85     const MDNS_SLOW
   86-86     const MDNS_SCREEN_OFF
   88-97     fn mdns_cadence
   98-100    const STREAM_RECONNECT_WAIT
  102-120    const BASE_CAPABILITIES
  122-131    const HEADLESS_BASE_CAPABILITIES
  133-140    const PHONE_PROXIMITY
  142-156    struct LocalState
  158-204    impl LocalState
  206-209    struct Supervisor
  211-212    type MirrorStop
  214-218    const NOTIFICATION_HISTORY_MAX
  220-483    struct Shared
  485-487    const EARLY_RESUME_WINDOW
  489-494    struct IncomingTarget
  496-500    struct PendingPhotoFetchGuard
  502-516    impl Drop for PendingPhotoFetchGuard<'_>
  518-520    const MAX_REMEMBERED_STAGING_ROOTS
  521-523    const STARTUP_CLEAN_TIMEOUT
  524-526    const REMEMBERED_ROOT_PROBE_TIMEOUT
  527-528    const UNRESPONSIVE_ROOT_COOLDOWN
  530-547    fn load_remembered_staging_roots
  549-555    enum IncomingRegisterError
  557-575    struct TransferControl
  577-586    struct PendingUsbTunnel
  588-592    impl std::fmt::Debug for Shared
  594-596    fn lock
  598-3243   impl Shared
 3245-3272   fn await_dial_with_wake
 3274-3299   fn dial_with_usb_interrupt
 3301-3304   const WAKE_BACKOFF_RESET_COOLDOWN
 3306-3316   fn next_dial_backoff
 3318-3327   fn wake_resets
 3329-3334   const STABLE_SESSION
 3335-3337   const SHORT_SESSION
 3339-3344   fn after_session
 3346-3474   fn maintain
 3476-3486   fn should_restart_mdns
 3488-3544   fn dial_failed
 3546-3554   fn closed_as_reconnect_off
 3556-3557   const RECONNECT_OFF
 3559-3565   struct Handshake
 3567-3577   impl Drop for Handshake<'_>
 3579-3581   struct SessionProtocol
 3583-3622   impl ProtocolHandler for SessionProtocol
 3624-3626   struct PairProtocol
 3628-3643   impl ProtocolHandler for PairProtocol
 3645-3652   struct PeerPermissions
 3654-3662   struct Node
 3664-3668   impl std::fmt::Debug for Node
 3670-7984   impl Node
 7986-8004   struct PeerDiagnostics
 8006-8016   struct DataRetentionCounts
 8018-8018   const PORT_FILE
 8019-8020   const PORT_RETRIES
 8021-8021   const PORT_RETRY_DELAY
 8023-8029   struct Ports
 8031-8056   impl Ports
 8058-8128   fn bind_endpoint
 8130-8141   fn only_added
 8143-8158   fn all_local
 8160-8178   fn apply_relays
 8180-8203   fn watch_relay_scope
 8205-8244   fn apply_internet_services
 8246-8257   fn stop_lan_discovery
 8259-8267   struct SeenOnLan
 8269-8273   impl <T: std::fmt::Debug> std::fmt::Debug for SeenOnLan<T>
 8275-8297   impl <T: iroh::address_lookup::AddressLookup> iroh::address_lookup::AddressLookup for SeenOnLan<T>
 8299-8305   fn record_mdns_sighting
 8307-8310   const MAX_LAN_SIGHTINGS
 8312-8327   fn remember_sighting
 8329-8363   fn retry_lan_discovery
 8365-8374   fn start_lan_discovery
 8376-8383   fn lan_name
 8385-8396   fn apply_mdns_cadence
 8398-8482   fn install_mdns_locked
 8484-8494   fn is_mdns_interface
 8496-8503   fn carries_multicast
 8505-8508   fn carries_multicast
 8510-8518   fn interface_carries_multicast
 8520-8548   mod mdns_interface_tests
 8550-8569   fn add_internet_lookups
 8571-8580   fn restore_internet_lookups
 8582-8609   fn wait_until_notified
 8611-8615   struct ActivePeerQueueGuard
 8617-8628   impl Drop for ActivePeerQueueGuard
 8630-8659   fn run_clipboard_expiry
 8661-8716   fn run_queue_coordinator
 8718-8801   fn run_peer_queue
 8803-8989   fn deliver_queued_rpc
 8991-8991   const QUEUE_PERSIST_RETRY_MS
 8992-8992   const QUEUE_COMPLETE_BG_RETRY_MS
 8994-9003   fn persist_queue_state
 9005-9043   fn persist_queue_state_with_delays
 9045-9086   mod network_change_tests
 9088-9131   mod clipboard_expiry_tests
 9133-9159   mod sighting_tests
 9161-9820   mod away_tests
 9822-10076  mod seen_on_lan_tests
10078-10146  mod wake_tests
10148-10847  mod stuck_incoming_tests
10849-10921  mod clip_edit_tests
10923-10982  mod local_capability_tests
10984-11029  mod queue_persist_tests
11031-11122  mod photo_mark_tests
```

</details>

<details><summary><code>core/nectarlink-core/src/store.rs</code> (95 items)</summary>

```text
   5-10    use std::{
  12-15    use nectarlink_protocol::{
  16-16    use rusqlite::{Connection, OptionalExtension, params}
  18-24    use crate::{
  26-26    const FILE_NAME
  28-29    const MAX_QUEUE_ACTIVE_ITEMS
  30-34    const MAX_QUEUE_ACTIVE_BYTES
  35-36    const MAX_QUEUE_CLIPBOARD_IMAGE_BYTES
  37-40    const CANCELLED_TRANSFER_RETENTION_SECS
  41-42    const MAX_CANCELLED_TRANSFERS
  44-53    enum OfflineClipboardExpiry
  55-97    impl OfflineClipboardExpiry
  99-103   impl Default for OfflineClipboardExpiry
 105-113   fn file_mtime_ms
 115-128   enum QueueKind
 130-218   impl QueueKind
 220-228   enum QueueLane
 230-239   impl QueueLane
 241-267   struct QueuedFileSpec
 269-296   impl QueuedFileSpec
 298-354   enum QueuePayload
 356-519   impl QueuePayload
 521-529   enum QueueStatus
 531-550   struct QueueItem
 552-553   const CHAT_RETENTION_SECS
 554-555   const MAX_CHAT_THREADS_PER_PEER
 556-557   const MAX_CHAT_MESSAGES_PER_THREAD
 559-562   fn chat_thread_id
 564-582   struct ChatThreadRecord
 584-597   impl std::fmt::Debug for ChatThreadRecord
 599-605   impl ChatThreadRecord
 607-618   struct ChatMessageRecord
 620-631   impl std::fmt::Debug for ChatMessageRecord
 633-636   fn notify_hidden_key
 638-641   fn beacon_key_key
 643-644   const OWN_BEACON_KEY
 646-808   const MIGRATIONS
 810-811   const FORGET_UNLOCK
 812-813   const FORGET_LINUX
 815-823   struct OwedForget
 825-833   struct UnlockEntry
 835-848   struct PeerRecord
 850-851   const SEALED_PREFIX
 853-857   struct QueueSeal
 859-863   impl std::fmt::Debug for QueueSeal
 865-895   impl QueueSeal
 897-916   struct Store
 918-941   fn keep_private
 943-949   fn same_path
 951-970   fn private_database
 972-3466  impl Store
3468-3485  fn record_queue_full
3487-3489  fn bytes_from_len
3491-3492  const STAGE_CLEANUP_EVERY
3493-3493  const STAGE_CLEANUP_TRIES
3495-3527  fn cleanup_staged_payload
3529-3534  enum FileIdentityKey
3536-3562  fn file_identity_key
3564-3577  fn same_file_specs
3579-3598  fn same_active_file_payload
3600-3602  const SELECT_SEND_QUEUE
3604-3606  const SELECT_SEND_QUEUE_WITH_BLOB
3608-3627  struct RawQueueRow
3629-3650  fn raw_queue_row
3652-3656  fn raw_queue_row_with_blob
3658-3665  fn lookup_peer_name_conn
3667-3668  type DecodedQueueRow
3670-3724  fn decode_queue_row
3726-3727  const SELECT
3729-3732  fn valid_install_id
3734-3735  const SELECT_TIMELINE
3737-3739  const SELECT_CHAT_THREADS
3741-3745  fn is_chat_notification
3747-3896  fn upsert_chat_notification_tx
3898-3911  fn prune_chat_messages_conn
3913-3916  fn prune_chat_conn
3918-3959  fn prune_chat_threads_conn
3961-3982  fn row_to_chat_thread
3984-3996  fn row_to_chat_message
3998-4015  fn read_retention_conn
4017-4039  fn purge_timeline_conn
4041-4053  fn purge_chat_notes_conn
4055-4064  fn escape_like
4066-4093  fn row_to_timeline
4095-4101  fn encode_screen
4103-4108  fn decode_screen
4110-4142  fn row_to_peer
4144-4151  fn power_to_str
4153-4160  fn power_from_str
4162-4171  fn kind_to_str
4173-4182  fn kind_from_str
4184-4202  fn migrate
4204-4218  fn cleanup_peers
4220-4308  fn cleanup_peers_in_tx
4310-7169  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/transfer.rs</code> (154 items)</summary>

```text
   6-11    use std::{
  13-13    use bytes::Bytes
  14-14    use iroh::endpoint::{ReadError, RecvStream, SendStream, VarInt, WriteError}
  15-15    use nectarlink_protocol::messages::{RecordingMarker, files::RECORDER}
  16-23    use nectarlink_protocol::{
  24-24    use tokio_util::sync::CancellationToken
  26-26    use crate::{Error, Result, events::NodeEvent, node::Shared, session::Session}
  28-29    const TOGGLE
  30-31    const RECORDINGS_TOGGLE
  33-34    const RETRY_FOR
  35-36    const REPLY_TIMEOUT
  37-38    const PROGRESS_EVERY
  39-40    const QUEUE_PROGRESS_EVERY
  41-42    const KEEP_PARTIAL
  43-45    const BLOCK
  46-46    const READ_AHEAD
  47-49    const WRITE_BUFFER
  51-55    enum Direction
  57-73    enum TransferFailure
  75-94    enum TransferState
  96-100   impl TransferState
 102-125   struct Transfer
 127-144   impl std::fmt::Debug for Transfer
 146-155   struct OutgoingFile
 157-177   fn outgoing_paths
 179-203   fn add_folder
 205-224   fn items
 226-246   fn storable_name
 248-258   enum FileSource
 260-269   fn safe_file_name
 271-278   fn saving
 280-291   fn save_received
 293-300   enum EntryState
 302-308   fn probe_entry
 310-330   fn unique_path
 332-335   fn new_id
 337-340   fn cleanup_staging_id
 342-350   struct Reporter
 352-401   impl Reporter
 403-404   static PHOTO_TRANSFERS
 406-424   fn mark_photo_transfer
 426-435   fn catch_late_photo_mark
 437-438   static QUIET_TRANSFERS
 440-456   fn mark_quiet_transfer
 458-466   fn take_quiet_transfer
 468-474   fn take_photo_transfer
 476-482   fn transfer_timeline_title
 484-504   fn transfer_timeline_detail
 508-512   fn send
 514-530   fn send_handoff
 532-539   fn send_share
 541-552   fn send_photos_files
 554-565   fn send_recording
 567-588   fn sanitize_markers
 590-603   fn outgoing_target_path
 605-708   fn prepare_outgoing
 710-715   enum Arrival
 717-869   fn enqueue_outgoing
 871-880   fn failure_reason_string
 882-1293  fn deliver_queued_files
1295-1457  fn send_inner
1459-1463  enum OutgoingDataSource
1465-1469  enum ReadSource
1471-1478  enum Attempt
1480-1576  fn send_until_done
1578-1584  fn wait_paused
1586-1744  fn attempt
1746-1755  fn stopped
1757-1763  fn write_stopped_code
1765-1777  fn refusal
1779-1784  enum Reply
1786-1805  fn read_reply
1807-1812  fn is_cancel
1814-1819  fn is_pause
1821-1842  fn handle_control
1846-1959  fn accept_stream
1961-1964  fn refuse
1966-1973  fn hash_whole_file
1975-1976  const PARALLEL_HASH_MIN
1977-1978  const MAX_HASH_THREADS
1979-1980  const HASH_READ
1982-1984  fn hash_threads
1986-1989  fn hash_path
1991-1995  struct HashStop
1997-2001  impl HashStop
2003-2011  fn hash_file
2013-2042  fn hash_file_with_stop
2044-2073  fn subtree_cv
2075-2095  fn hash_range
2097-2106  fn hash_queued
2108-2166  fn hash_queued_cancellable
2168-2189  fn hash_file_prefix
2191-2214  fn received_lengths
2216-2223  struct IncomingTurn
2225-2234  impl Drop for IncomingTurn
2236-2247  enum AcceptIncomingError
2249-2261  fn cleanup_empty_incoming_staging
2263-2303  fn accept_and_register_incoming
2305-2545  fn receive
2547-2594  fn read_ahead
2596-2618  fn read_exact_at
2620-2630  struct PartWriter
2632-2632  type PieceWritten
2634-2696  impl PartWriter
2698-2708  fn write_failed
2710-2861  fn receive_bytes
2863-2880  fn store
2882-2907  fn place_folder
2909-2960  fn save_files
2962-2965  fn quarantine_value
2967-3012  fn mark_from_elsewhere
3014-3016  const INCOMING_STAGING_DIR
3018-3026  struct IncomingStaging
3028-3050  fn mark_hidden_dir
3052-3054  const FILE_ATTRIBUTE_REPARSE_POINT
3056-3061  const REPARSE_TAG_NAME_SURROGATE_BIT
3062-3064  const IO_REPARSE_TAG_LX_SYMLINK
3065-3067  const IO_REPARSE_TAG_APPEXECLINK
3069-3078  fn is_redirecting_reparse_tag
3080-3099  fn path_reparse_tag
3101-3120  fn file_reparse_tag
3122-3139  fn is_symlink_or_redirect_path
3141-3158  fn is_symlink_or_redirect_file
3160-3209  fn open_safe_part_file
3211-3215  fn is_real_dir
3217-3228  fn is_real_staging_chain
3230-3248  fn is_safe_staging_dir
3250-3263  fn staging_lock_for
3265-3268  fn staging_root_of_transfer_dir
3270-3273  fn staging_root_of_sub_dir
3275-3305  fn ensure_real_dir
3307-3316  fn ensure_real_staging_chain
3318-3340  fn create_web_share_part
3342-3390  fn is_missing_linux_mount_with
3392-3418  fn missing_mount_point
3420-3436  fn is_missing_volume_error
3438-3466  fn dir_is_writable
3468-3523  fn choose_incoming_staging
3525-3548  fn incoming_staging_sub_dir
3550-3562  fn remove_incoming_staging
3564-3571  fn remove_empty_staging_sub_dir
3573-3582  fn remove_empty_staging_sub_dir_locked
3584-3601  fn remove_empty_staging_ancestors_locked
3603-3615  fn has_space_for_incoming
3617-3618  const SPACE_MARGIN
3620-3624  fn existing_ancestor
3626-3658  fn free_space
3660-3673  fn move_file
3675-3699  fn is_stale_incoming
3701-3713  fn remove_stale_entry
3715-3720  fn clean_incoming
3722-3730  fn clean_incoming_then
3732-3798  fn clean_incoming_locked
3800-4873  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/localsend.rs</code> (138 items)</summary>

```text
  13-24    use std::{
  26-29    use nectarlink_protocol::{
  30-33    use ring::{
  34-38    use rustls::{
  39-39    use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime}
  40-40    use serde::{Deserialize, Serialize}
  41-41    use sha2::{Digest, Sha256}
  42-42    use socket2::{Domain, Protocol, Socket, Type}
  43-47    use tokio::{
  48-48    use tokio_rustls::{TlsAcceptor, TlsConnector}
  49-49    use tokio_util::sync::CancellationToken
  51-61    use crate::{
  63-64    const LOCALSEND_DEFAULT_PORT
  66-67    const LOCALSEND_MULTICAST_ADDR
  69-70    const LOCALSEND_PROTOCOL_VERSION
  72-72    const STATE_FILE
  73-73    const APPROVAL_TIMEOUT
  74-74    const CONNECT_TIMEOUT
  75-75    const IO_TIMEOUT
  76-76    const PROGRESS_EVERY
  77-77    const UPLOAD_CHUNK
  78-78    const MAX_HEADER_BYTES
  79-79    const MAX_JSON_BODY_BYTES
  80-81    const SESSION_IDLE
  82-83    const SESSION_IDLE_CHECK
  84-85    const MAX_CONNECTIONS
  86-87    const MAX_CONNECTIONS_PER_SOURCE
  88-90    const REQUEST_DEADLINE
  91-92    const MAX_PENDING_APPROVALS_PER_SOURCE
  93-93    const MAX_PENDING_APPROVALS
  94-96    const MAX_PEERS
  97-97    const MAX_PEERS_PER_SOURCE
  98-99    const MAX_PEER_TEXT
 100-102   const ANNOUNCE_INTERVAL
 103-103   const ANNOUNCE_SCREEN_OFF
 105-107   fn announce_interval
 109-110   const MAX_REGISTER_CALLBACKS
 111-112   const MIN_CALLBACK_PORT
 113-114   const LINK_LOCAL_METADATA_V4
 115-116   const REGISTER_CALLBACK_COOLDOWN
 117-118   const REGISTER_CALLBACK_WINDOW
 119-119   const MAX_REGISTER_CALLBACKS_PER_WINDOW
 120-121   const MAX_CALLBACK_TRACKED
 123-135   struct LocalSendPeer
 137-152   fn peer_device_id
 154-162   struct StoredLocalSendState
 164-169   struct LocalSendIdentity
 171-193   struct MulticastDto
 195-213   struct InfoDto
 215-226   struct FileDto
 228-233   struct PrepareUploadRequestDto
 235-240   struct PrepareUploadResponseDto
 242-244   fn default_version
 246-248   fn default_port
 250-252   fn default_protocol
 254-261   fn device_kind_str
 263-276   struct IncomingFileSpec
 278-293   struct UploadSession
 295-299   enum UploadLookup
 301-309   fn tokens_match
 311-342   impl UploadSession
 344-349   struct KnownPeer
 351-355   struct SourceLimit
 357-369   impl SourceLimit
 371-375   struct SourceSlot
 377-387   impl Drop for SourceSlot
 389-393   enum AnnounceWake
 395-398   struct RunningState
 400-419   struct LocalSendState
 421-425   struct RegisterCallbackLimiter
 427-466   impl RegisterCallbackLimiter
 468-511   fn is_allowed_callback_target
 513-521   impl std::fmt::Debug for LocalSendState
 523-904   impl LocalSendState
 906-921   fn make_room_for_peer
 923-929   fn bounded_text
 931-941   impl LocalSendPeer
 943-947   fn downgrades
 949-963   fn end_session
 965-992   fn watch_session
 994-1015  fn record_partial_delivery
1017-1031  fn build_our_multicast_dto
1033-1046  fn build_our_info_dto
1048-1059  fn send_multicast_announcement
1061-1113  fn handle_udp_packet
1115-1162  fn send_register_callback
1164-1238  fn probe_peer
1242-1245  enum ServerStream
1247-1258  impl AsyncRead for ServerStream
1260-1291  impl AsyncWrite for ServerStream
1293-1369  fn handle_incoming_connection
1371-1595  fn handle_prepare_upload
1597-1777  fn handle_upload
1779-1834  fn finalize_uploaded_file
1836-1860  fn handle_cancel
1864-1868  enum OutgoingLocalSendSource
1870-1876  struct OutgoingLocalSendFile
1878-2023  fn send_files
2025-2209  fn run_outgoing_transfer
2211-2220  fn send_cancel_request
2222-2225  enum ClientStream
2227-2242  impl ClientStream
2244-2247  fn cert_fingerprint
2249-2260  impl AsyncRead for ClientStream
2262-2293  impl AsyncWrite for ClientStream
2295-2330  fn connect_peer_stream
2334-2340  struct HttpHead
2342-2345  struct HttpResponse
2347-2389  fn read_http_head
2391-2414  fn read_http_body
2416-2424  fn read_request_body
2426-2478  fn read_chunked_vec
2480-2482  fn upload_failed
2484-2498  fn sha256_file_hex
2500-2652  fn stream_body_to_file
2654-2673  fn write_http_request
2675-2692  fn write_http_response
2694-2700  fn read_http_response
2702-2704  fn find_header_end
2706-2708  const MAX_CHUNK_LINE
2710-2712  fn find_crlf
2714-2716  fn parse_query
2718-2736  fn split_localsend_file_name
2738-2755  fn guess_mime
2757-2760  fn random_token
2764-2779  fn bind_multicast_socket
2781-2791  fn local_ipv4_addrs
2795-2809  fn decode_stored_identity
2811-2824  fn save_stored_state
2826-2867  fn generate_self_signed_identity
2869-2885  fn der_tlv
2887-2894  fn der_seq
2896-2901  fn der_bit_string
2903-2913  fn build_server_tls_config
2915-2925  fn build_client_tls_config
2927-2930  struct LocalSendCertVerifier
2932-2965  impl ServerCertVerifier for LocalSendCertVerifier
2967-3590  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/features.rs</code> (60 items)</summary>

```text
  11-11    use std::collections::{BTreeMap, BTreeSet, HashMap}
  13-16    use nectarlink_protocol::{
  18-18    use crate::events::ConnectionPath
  20-25    enum Role
  27-40    enum Permission
  42-57    impl Permission
  59-70    enum Unlock
  72-99    enum Requirement
 101-107   struct PartialDef
 109-123   enum FeatureGroup
 125-134   struct FeatureDef
 136-153   enum UpgradeAction
 155-182   impl UpgradeAction
 184-189   enum Effort
 191-195   struct Upgrade
 197-211   impl Upgrade
 213-233   enum UnsupportedReason
 235-248   impl UnsupportedReason
 250-258   impl Effort
 260-275   enum FeatureState
 277-282   struct CapabilityMatrix
 284-288   impl CapabilityMatrix
 290-298   struct DeviceFacts
 300-332   impl DeviceFacts
 334-338   fn role_of
 340-350   fn role_from
 352-355   fn leading_number
 357-358   const MAX_CAPABILITIES
 359-359   const MAX_CAPABILITY_LEN
 361-371   fn sanitize_capabilities
 373-412   const DEVICE_TOGGLES
 414-417   fn toggle_default
 419-431   struct MatrixInputs
 433-482   fn compute
 484-495   const HEADLESS_FEATURES
 497-502   fn headless_allows
 504-512   struct Context
 514-519   enum Check
 521-528   fn power_rank
 530-611   fn check
 613-617   fn local_toggle
 619-623   fn sanitize_allows
 625-638   const PERMISSION_CAPS
 640-648   fn phone_permissions
 650-656   struct Summary
 658-677   fn summarize
 679-705   fn evaluate
 709-709   use Requirement::{AndroidAtLeast, DeviceToggle, Path, PowerAtLeast, WindowsBuildAtLeast}
 711-713   fn phone
 715-717   fn desktop
 719-719   const ELEVATED
 721-723   fn peer
 725-727   fn here
 729-784   const ANDROID_PAIR_FEATURES
 785-816   const DESKTOP_PAIR_FEATURES
 817-817   const ASSIST
 818-818   const UPDATE
 819-824   const LINUX_UNLOCK_REQUIREMENTS
 826-1430  const FEATURES
1432-2616  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/mirror.rs</code> (92 items)</summary>

```text
  17-17    use std::collections::VecDeque
  18-21    use std::sync::{
  22-22    use std::time::{Duration, Instant}
  24-24    use iroh::endpoint::{RecvStream, SendStream, VarInt}
  25-35    use nectarlink_protocol::{
  36-36    use tokio::sync::mpsc
  38-38    use crate::{Error, Result, events::NodeEvent, node::Shared, session::Session}
  40-41    const TOGGLE
  42-43    const PC_MIRROR_TOGGLE
  44-46    const PC_CAMERA_TOGGLE
  48-51    fn is_local_desktop
  53-56    fn pc_mirror_allowed
  58-63    fn pc_camera_allowed
  64-66    const QUEUE
  67-69    const PACED_QUEUE
  70-71    const AUDIO_QUEUE
  72-75    const MAX_LAG
  76-78    const TRIP_MEMORY
  79-81    const ICONS_BUDGET
  82-84    const APPS_FRAME_MARGIN
  85-87    const APP_MANAGE_TIMEOUT
  88-90    const ALL_APPS_TIMEOUT
  92-109   enum AppManageRefusal
 111-123   enum AppManageError
 125-144   impl AppManageError
 146-161   trait MirrorSink
 163-167   impl std::fmt::Debug for dyn MirrorSink
 171-179   fn is_screen_view
 181-188   fn pc_sound_if_offered
 190-195   fn without_unoffered_notification
 197-243   fn start
 245-252   fn notice
 254-262   fn cap_reason
 264-273   fn stop
 275-304   fn input
 306-308   fn input_envelope
 310-314   fn request_keyframe
 316-336   fn open_notification
 338-355   fn resize
 357-363   fn rotate
 365-377   fn power
 379-385   fn sound
 387-401   fn volume
 405-416   fn pointer_allowed
 418-439   fn pointer_enter
 441-448   fn pointer_move
 450-460   fn pointer_where
 462-465   fn pointer_leave
 467-469   const POINTER_ENTER_TIMEOUT
 471-505   fn apps
 507-530   fn all_apps
 532-555   fn displays
 557-569   fn windows
 571-675   fn receive
 677-743   fn receive_audio
 745-754   enum SoundDecoder
 756-765   enum Decoded
 767-775   struct OpusSound
 777-779   const OPUS_MAX_FRAMES
 781-831   impl SoundDecoder
 833-858   impl OpusSound
 862-1325  fn handle
1327-1361  fn pointer_taken
1363-1367  fn we_are_desktop
1369-1390  fn sanitize_apps
1392-1397  fn fit_apps
1399-1411  fn fit_all_apps
1413-1450  fn fit_within
1452-1459  fn answer_size
1461-1472  enum MirrorSend
1474-1495  enum MirrorEndReason
1497-1511  impl MirrorEndReason
1513-1528  enum SendEnd
1530-1543  impl SendEnd
1545-1559  enum ShowEnd
1561-1585  impl ShowEnd
1587-1593  struct StreamLog
1595-1612  struct MirrorStream
1614-1674  impl MirrorStream
1676-1690  struct Pacer
1692-1698  struct Drain
1700-1758  impl Pacer
1760-1799  fn open
1801-1811  fn skip_to_keyframe
1813-1816  fn peer_offers
1818-1822  fn peer_reports
1824-1826  const VIDEO_PRIORITY
1827-1827  const AUDIO_PRIORITY
1829-1934  impl MirrorStream
1936-1938  const WRITE_TIMEOUT
1940-2016  impl Shared
2018-2494  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/storage.rs</code> (72 items)</summary>

```text
   9-15    use std::{
  17-17    use bytes::Bytes
  18-18    use iroh::endpoint::{RecvStream, SendStream}
  19-25    use nectarlink_protocol::messages::{
  26-30    use nectarlink_protocol::{
  31-31    use tokio::io::{AsyncSeekExt, AsyncWriteExt}
  32-32    use tokio_util::sync::CancellationToken
  34-39    use crate::{
  41-42    const TOGGLE
  44-45    const MAX_LISTED
  46-47    const REMOTE_FILES_TOGGLE
  49-49    const STREAM_TIMEOUT
  50-52    const BUSY_RETRY_FOR
  53-53    const BUSY_RETRY_EVERY
  54-54    const CHUNK_SIZE
  55-55    const SAVE_PROGRESS_EVERY
  56-56    const FINISHED_SAVES_KEPT
  57-57    const MAX_OPEN_FOLDERS_PER_PEER
  58-58    const CHANGED_DEBOUNCE
  60-69    enum StorageError
  71-82    impl StorageError
  84-91    struct StorageReadFile
  93-99    struct StorageSaveStarted
 101-116   struct StorageState
 118-122   struct ActiveStream
 124-248   impl StorageState
 250-256   struct ActiveStorage
 258-262   impl Drop for ActiveStorage
 264-271   fn begin_active
 273-275   fn peer_offers
 277-292   fn pc_allows
 294-329   fn check_phone_allowed
 331-337   fn serves_phone_storage
 339-344   fn parent_dir_of
 346-375   fn notify_changed
 377-379   fn notify_parent_changed
 381-388   struct StorageEntriesRef
 390-429   fn build_storage_list_reply
 431-636   fn handle
 638-774   fn serve_read
 776-779   static WRITING
 781-782   struct Writing
 784-793   impl Writing
 795-799   impl Drop for Writing
 801-811   fn staging_id
 813-826   fn staging_file_path
 828-1028  fn serve_write
1032-1035  fn new_upload_id
1037-1065  fn list
1067-1080  fn mkdir
1082-1102  fn rename
1104-1123  fn delete
1125-1147  fn thumb
1149-1187  fn open_read_stream
1189-1194  struct PartFile
1196-1204  impl PartFile
1206-1212  impl Drop for PartFile
1214-1220  struct PartWriter
1222-1237  impl PartWriter
1239-1242  struct SaveTransferGuard
1244-1248  impl Drop for SaveTransferGuard
1250-1260  fn wait_paused
1262-1265  fn emit_save
1267-1350  fn start_save
1352-1566  fn run_save
1568-1708  fn write_with_id
1712-1720  struct FolderStorage
1722-2033  impl FolderStorage
2035-2044  fn remove_symlink
2046-2066  fn is_media_extension
2068-2072  fn system_time_ms
2074-2397  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/usb.rs</code> (101 items)</summary>

```text
  37-45    use std::{
  47-47    use nectarlink_protocol::DeviceId
  48-48    use serde::{Deserialize, Serialize}
  49-52    use tokio::{
  53-53    use tokio_util::sync::CancellationToken
  55-55    use crate::{Error, Result, node::Shared}
  57-58    const DEFAULT_USB_PORT
  59-61    const USB_PORT_COUNT
  63-63    use nectarlink_adb::DEFAULT_ADB_ADDR
  65-65    const MAGIC
  66-66    const MAX_HELLO_BYTES
  67-67    const HELLO_TIMEOUT
  68-68    const ADB_RETRY_DELAY
  69-72    const ADB_RETRY_MAX_DELAY
  73-74    const ADB_START_EVERY
  75-76    const SPARE_PORT_MAX_DELAY
  77-81    const TUNNEL_SILENCE_LIMIT
  82-83    const RELAY_BATCH_BYTES
  84-85    const FRAME_ROOM
  86-86    const _
  88-91    const PHONE_PACKAGE
  92-92    const WAKE_ACTION
  93-93    const WAKE_FOREGROUND_EXTRA
  94-94    const WAKE_RECEIVER
  95-95    const WAKE_SERVICE
  96-97    const WAKE_EVERY
  98-100   const WAKE_AFTER_ERROR
 101-102   const WAKES_BEFORE_SLOWING
 104-112   enum Wake
 114-128   impl Wake
 130-138   fn shown_serial
 140-145   fn nonce_command
 147-148   const NONCE_EXTRA
 149-150   const NONCE_BYTES
 151-152   const NONCE_TTL
 153-154   const MAX_NONCES
 156-160   fn new_nonce
 162-173   fn parse_nonce
 175-180   struct UsbNonces
 182-215   impl UsbNonces
 217-218   const PROBE_AUTHORITY
 219-220   const PROBE_COLUMN
 221-222   const PROBE_OUTPUT_LIMIT
 223-224   const MAX_PROBED_USERS
 225-226   const PROBE_COMMAND_LIMIT
 227-228   const PROBE_LIMIT
 229-232   const REFUSED_RETRY_DELAY
 233-233   const REFUSED_MAX_DELAY
 234-236   const MAX_UNANSWERED_PROBES
 237-240   const PROBE_SINCE_VERSION_CODE
 242-247   fn owner_command
 249-260   enum ProbeOwner
 262-293   fn probe_owner
 295-301   fn probe_command
 303-311   fn probe_answer
 313-326   fn parse_users
 328-340   enum TunnelProof
 342-373   fn prove_tunnel
 375-388   fn send_nonce
 390-393   fn wake_went_through
 395-403   struct WakeGate
 405-422   impl WakeGate
 424-436   fn wake_phone
 438-450   struct UsbHello
 452-459   struct PeerHello
 461-487   fn write_hello
 489-504   fn read_hello
 506-513   fn parse_hello
 515-529   fn exchange_hello
 531-547   fn bind_phone_listener
 549-550   const MAX_PHONE_LISTENER_CONNECTIONS
 552-633   fn start_phone_listener
 635-688   fn connect_usb_tunnel
 690-696   fn wait_retry_or_poke
 698-786   fn start_adb_watcher
 788-803   fn next_port_delay
 805-810   fn next_adb_retry
 812-823   fn clear_wireless_adb
 825-895   fn reconcile_adb_devices
 897-910   fn gone_usb_serials
 912-932   fn run_serial_worker
 934-938   struct SerialProfiles
 940-947   impl SerialProfiles
 949-1038  fn run_port_worker
1040-1055  fn prove_serial
1057-1083  fn pass_for
1085-1096  fn verify_adb_peer
1098-1117  fn pass_after
1119-1130  fn counts_as_adb
1132-1140  struct UsbTarget
1142-1148  fn auto_pairs
1150-1160  enum Tunnel
1162-1174  enum TunnelPass
1176-1194  impl TunnelPass
1196-1275  fn run_forwarded_session
1277-1288  fn relay_tcp_udp
1290-1387  fn relay_until_silent
1389-1398  fn reports_a_closed_port
1400-1407  struct SilenceWatch
1409-1458  impl SilenceWatch
1460-2388  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/session.rs</code> (84 items)</summary>

```text
   5-12    use std::{
  14-14    use iroh::endpoint::{Connection, PathEventStream, RecvStream, SendStream, VarInt}
  15-19    use nectarlink_protocol::{
  20-20    use tokio::sync::{mpsc, oneshot}
  21-21    use tokio_util::sync::CancellationToken
  23-28    use crate::{
  30-31    mod wake
  33-33    const HANDSHAKE_TIMEOUT
  34-34    const REQUEST_TIMEOUT
  35-37    const HEARTBEAT_INTERVAL
  38-47    const EVIDENCE_WINDOW
  48-48    const _
  49-49    const HEARTBEAT_TIMEOUT
  50-50    const HEARTBEAT_RETRY_TIMEOUT
  51-53    const PATH_CHANGE_DEBOUNCE
  54-54    const OUTBOX_CAPACITY
  56-57    const CLOSE_DUPLICATE
  58-59    const CLOSE_NORMAL
  61-79    fn is_lan_ip
  81-105   fn is_on_own_link
 107-113   struct Gateway
 115-119   fn gateway_at
 121-128   fn is_current_gateway
 130-142   fn is_peer_router
 144-157   fn address_kind
 159-166   fn is_lan_peer_ip
 168-181   fn is_tailnet_ip
 183-195   fn is_private_lan_ip
 197-205   fn is_same_subnet
 207-210   fn is_same_ipv6_subnet
 212-225   fn local_hello
 227-240   fn handshake_dialer
 242-255   fn handshake_listener
 257-260   fn read_hello
 262-277   fn check_versions
 279-290   struct SessionEnd
 292-309   impl <F: FnOnce(Arc<Session>)> Drop for SessionEnd<F>
 311-312   static NEXT_EPOCH
 314-361   struct Session
 363-368   struct PendingReply
 370-389   impl Drop for PendingReply<'_>
 391-398   impl std::fmt::Debug for Session
 400-828   impl Session
 830-839   fn pcm_frame_ok
 841-851   fn known_wake_info
 853-856   const CONTROL_PRIORITY
 857-859   const _
 861-864   const FRAME_SCRATCH_SHRINK_CAP
 865-865   const FRAME_SCRATCH_INIT_CAP
 867-892   fn writer
 894-907   fn encode_outgoing_into
 909-916   fn unsent_request_answer
 918-930   fn frame_in_place
 932-940   fn outgoing_frame
 942-950   fn is_tunnel_path
 952-973   fn paths_avoid_tunnel
 975-991   fn paths_use_tunnel
 993-998   fn direct_ip_addr
1000-1085  fn reader
1087-1101  fn dispatch
1103-1120  fn bad_message_reply
1122-1132  fn asks_when_unsure
1134-1189  fn is_background_rpc
1191-1367  fn handle
1369-1370  const MAX_BACKGROUND_RPCS
1372-1375  const MAX_STORAGE_RPCS
1377-1387  fn is_storage_rpc
1389-1395  struct Slots
1397-1401  struct SlotPermit
1403-1424  impl Slots
1426-1427  const MAX_INCOMING_STREAMS
1429-1447  fn streams
1449-1486  fn datagrams
1488-1522  fn probe_after_network_change
1524-1569  fn report_traffic
1571-1612  fn heartbeat
1614-1655  fn probe
1657-1716  fn watch_paths
1718-1727  fn set_rtt
1729-1733  fn path_changed
1735-1739  fn link_news
1741-1750  fn transport_rtt_ms
1752-1756  fn received_bytes
1758-2213  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/web_share.rs</code> (92 items)</summary>

```text
  28-39    use std::{
  41-41    use serde::Serialize
  42-42    use serde_json::json
  43-48    use tokio::{
  49-49    use tokio_util::sync::CancellationToken
  51-54    use crate::transfer::{
  56-56    mod zip
  58-59    const LIFETIME
  61-62    const MAX_CONNECTIONS
  63-64    const MAX_HEAD_BYTES
  65-66    const HEAD_TIMEOUT
  67-68    const STALL_TIMEOUT
  69-70    const PROGRESS_EVERY
  71-72    const MAX_ACTIVITY
  73-73    const CHUNK
  74-76    const MAX_RECEIVED
  77-79    const STALE_PART
  80-81    const MAX_TEXT_BYTES
  82-83    const TEXT_NAME_CHARS
  84-86    const ZIP_PLAN_KEPT
  88-88    const PAGE
  90-116   struct PageText
 118-139   impl Default for PageText
 141-158   struct WebShareConfig
 160-171   enum OfferedKind
 173-185   struct OfferedFile
 187-195   struct Scanned
 197-204   enum NotOffered
 206-207   const MAX_FOLDER_ENTRIES
 209-214   struct Rejected
 216-223   enum Way
 225-230   enum ActivityState
 232-245   struct Activity
 247-252   enum Ended
 254-268   struct WebShareStatus
 270-276   enum StartError
 278-285   impl fmt::Display for StartError
 287-287   impl std::error::Error for StartError
 289-290   type Notify
 292-295   struct WebShare
 297-309   impl fmt::Debug for WebShareStatus
 311-316   impl fmt::Debug for WebShare
 318-334   struct Inner
 336-342   struct ZipCache
 344-357   struct State
 359-373   impl State
 375-492   impl WebShare
 494-498   impl Drop for WebShare
 500-649   impl Inner
 651-664   fn room_for
 666-673   enum Refused
 675-681   struct Reservation
 683-687   impl Reservation<'_>
 689-697   impl Drop for Reservation<'_>
 699-731   fn bind_each
 733-754   fn sweep_staging
 756-789   fn scan
 791-795   fn zip_name
 797-800   fn zip_top
 802-818   fn offer
 820-830   fn add_text
 832-841   fn cut_text
 843-851   fn text_name
 853-859   fn to_system_time
 861-896   fn share_addresses
 898-907   fn default_route_ipv4
 909-923   fn expire_when_due
 925-958   fn accept_loop
 960-968   fn serve_until_stopped
 970-977   struct Head
 979-1008  fn read_head
1010-1021  enum Route
1023-1048  fn route
1050-1054  fn same_token
1056-1109  fn serve
1111-1119  static CSP
1121-1130  fn script_hash
1132-1153  fn list_json
1155-1174  fn respond
1176-1190  fn response_head
1192-1208  fn content_disposition
1210-1244  fn send_file
1246-1282  fn send_folder
1284-1297  fn copy_counted
1299-1331  fn copy_inspected
1333-1341  fn same_origin
1343-1385  fn receive_file
1387-1437  fn receive_into
1439-1444  fn cleanup_partial_blocking
1446-1449  struct Partial
1451-1463  impl Drop for Partial
1465-2120  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/clipboard_history.rs</code> (37 items)</summary>

```text
   9-16    use std::{
  18-18    use nectarlink_protocol::DeviceId
  19-19    use serde::{Deserialize, Serialize}
  21-21    use crate::{Error, identity::KeyProtector, otp}
  23-24    const MAX_CLIPBOARD_HISTORY
  26-27    const MAX_CLIPBOARD_AGE_SECS
  29-31    const MAX_IMAGE_BYTES
  32-32    const MAX_IMAGES_TOTAL
  34-36    const SAME_SEND_SECS
  38-38    const INDEX_FILE
  39-39    const IMAGES_DIR
  41-48    enum ClipboardItemKind
  50-80    struct ClipboardHistoryEntry
  82-97    struct StoredEntry
  99-99    const READ_RETRY
 101-107   enum IndexRead
 109-129   struct StoredState
 131-133   fn default_enabled
 135-137   fn default_max_items
 139-141   fn default_retention_secs
 143-145   fn default_move_to_top
 147-154   impl StoredState
 156-170   impl Default for StoredState
 172-271   fn parse_stored_state
 273-278   struct ClipboardHistoryStore
 280-284   impl std::fmt::Debug for ClipboardHistoryStore
 286-980   impl ClipboardHistoryStore
 982-984   fn is_expired
 986-996   fn sort_items
 998-1002  fn alloc_id
1004-1008  fn alloc_seq
1010-1015  fn normalize_line_endings
1017-1019  fn same_text
1021-1045  fn merged_device_name
1047-1049  fn now_unix
1051-1053  fn fnv1a
1055-1696  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/deck.rs</code> (55 items)</summary>

```text
  15-19    use std::{
  21-29    use nectarlink_protocol::messages::{
  30-33    use nectarlink_protocol::{
  34-34    use serde::{Deserialize, Serialize}
  36-41    use crate::{
  43-44    const INPUT_TOGGLE
  46-47    const COMMANDS_TOGGLE
  49-49    const MAX_URL_BYTES
  50-50    const MAX_PATH_BYTES
  51-51    const MAX_COMMAND_BYTES
  52-53    const MAX_MACRO_STEPS
  54-55    const MAX_MACRO_DELAY_MS
  56-56    const MAX_MACRO_TOTAL_DELAY_MS
  58-64    struct MacroStep
  66-70    impl std::fmt::Debug for MacroStep
  72-124   enum DeckAction
 126-131   impl std::fmt::Debug for DeckAction
 133-262   impl DeckAction
 264-282   fn is_valid_shortcut
 284-301   fn format_shortcut
 303-307   fn is_valid_http_url
 309-314   fn is_valid_snippet
 316-364   fn is_valid_app_path
 366-370   fn is_valid_command
 372-383   struct DeckTileConfig
 385-394   impl std::fmt::Debug for DeckTileConfig
 396-430   impl DeckTileConfig
 432-436   fn image_id
 438-441   fn image_ids
 443-450   struct DeckPageConfig
 452-459   impl std::fmt::Debug for DeckPageConfig
 461-469   impl DeckPageConfig
 471-478   struct DeckConfig
 480-669   impl DeckConfig
 671-718   fn preserve_newer_entries
 720-724   impl Default for DeckConfig
 726-727   type Images
 729-740   struct Current
 742-753   impl Default for Current
 755-843   impl Current
 845-915   impl Shared
 917-932   fn serve_image
 934-964   fn fetch_images
 966-979   fn press
 981-991   fn set_pc_audio
 993-1006  fn set_pc_audio_output
1008-1019  fn send_pc_audio
1021-1039  fn set_pc_radio
1041-1092  fn handle
1094-1096  const PHONE_SPEAKER_ON
1097-1097  const PHONE_SPEAKER_OFF
1099-1169  fn run_pc_audio_set
1171-1202  fn run_pc_radio_set
1204-1240  fn run_press
1242-1673  mod tests
```

</details>

<details><summary><code>core/nectarlink-core/src/proximity/mod.rs</code> (46 items)</summary>

```text
  24-24    mod judge
  25-25    mod tuning
  27-31    use std::{
  33-33    use tokio::sync::watch
  35-35    use judge::{Inputs, Judge, Level, Path, PcBeacon, Radio, Reason, State, Thresholds, Verdict}
  36-36    use nectarlink_protocol::messages::ProximityGates as Gates
  37-40    use nectarlink_protocol::{
  41-41    use serde::{Deserialize, Serialize}
  43-48    use crate::{
  50-52    use wire::{
  54-56    fn now_ms
  60-80    impl State
  82-115   impl Reason
 117-142   impl Level
 144-167   impl PcBeacon
 171-184   struct Settings
 186-200   impl Settings
 202-214   struct StoredSettings
 216-238   impl Settings
 242-259   struct View
 261-267   impl View
 269-277   struct ScanTarget
 279-290   enum Trusted
 292-307   impl Trusted
 311-317   struct Hub
 319-337   struct HubState
 339-369   struct PcEntry
 371-546   impl PcEntry
 548-553   struct Outcome
 555-560   struct Report
 562-585   impl Hub
 587-590   fn settings_key
 594-840   impl Shared
 842-859   fn check
 861-911   fn ask_once
 913-916   fn away
 918-966   fn evaluate
 968-995   fn stop_trusted
 997-1003  struct Timers
1005-1017  impl Timers
1019-1058  fn start
1062-1178  impl Shared
1180-1193  fn view_of
1195-1211  fn walked
1213-1282  fn handle
1284-1655  mod tests
```

</details>

<details><summary><code>core/nectarlink-ffi/src/lib.rs</code> (368 items)</summary>

```text
  10-10    use std::{path::PathBuf, sync::Arc, time::Duration}
  12-12    use nectarlink_core as core
  13-16    use nectarlink_core::{
  17-17    use tokio::{runtime::Runtime, sync::broadcast::error::RecvError}
  19-19    macro uniffi::setup_scaffolding!
  21-21    const SHUTDOWN_TIMEOUT
  25-34    enum ScreenLit
  36-44    impl ScreenLit
  46-55    enum DeviceKind
  57-63    struct ScreenRect
  65-71    struct ScreenCorners
  73-84    struct ScreenShape
  86-104   struct DeviceInfo
 106-113   enum PowerLevel
 115-141   struct Battery
 143-162   enum Link
 164-176   struct PairedDevice
 178-182   struct DiscoveredDevice
 184-195   struct LocalSendPeer
 197-208   enum PairingFailure
 210-220   struct Upgrade
 222-237   enum FeatureStatus
 239-243   struct Feature
 245-252   struct NotificationAction
 254-260   struct LiveSegment
 262-268   struct LivePoint
 270-291   struct NotificationLive
 293-304   impl std::fmt::Debug for NotificationLive
 306-315   struct TaskNotify
 317-326   impl std::fmt::Debug for TaskNotify
 328-344   struct NotificationChatMessage
 346-354   impl std::fmt::Debug for NotificationChatMessage
 356-372   struct NotificationConversation
 374-383   impl std::fmt::Debug for NotificationConversation
 385-421   struct Notification
 423-444   struct MediaPlayer
 446-451   impl std::fmt::Debug for MediaPlayer
 453-460   enum MediaAction
 462-472   impl From<MediaAction> for core::MediaAction
 474-484   impl From<core::MediaAction> for MediaAction
 486-502   impl From<MediaPlayer> for core::MediaPlayer
 504-520   impl From<core::MediaPlayer> for MediaPlayer
 522-527   impl std::fmt::Debug for Notification
 529-533   enum TransferDirection
 535-556   enum TransferStatus
 558-563   struct RecordingMarker
 565-589   struct Transfer
 591-596   impl std::fmt::Debug for Transfer
 598-623   enum FileToSend
 625-629   struct DeviceToggle
 631-904   enum Event
 906-915   struct WatchFileOffer
 917-922   struct WatchFileChunk
 924-932   struct RemoteStorageEntry
 934-947   struct DeckTile
 949-958   impl std::fmt::Debug for DeckTile
 960-972   impl From<core::DeckTile> for DeckTile
 974-980   struct DeckPage
 982-989   impl std::fmt::Debug for DeckPage
 991-995   impl From<core::DeckPage> for DeckPage
 997-1001  struct DeckLayout
1003-1007  impl From<core::DeckLayout> for DeckLayout
1009-1015  struct AudioOutputDevice
1017-1021  impl std::fmt::Debug for AudioOutputDevice
1023-1027  impl From<core::AudioOutputDevice> for AudioOutputDevice
1029-1045  struct DeckState
1047-1061  impl From<core::DeckState> for DeckState
1063-1071  enum ClipKind
1073-1083  impl From<core::ClipKind> for ClipKind
1085-1091  struct ClipSuggestion
1093-1098  impl std::fmt::Debug for ClipSuggestion
1100-1104  impl From<core::ClipSuggestion> for ClipSuggestion
1106-1115  enum ProximityLevel
1117-1125  impl From<core::ProximityLevel> for ProximityLevel
1127-1135  impl From<ProximityLevel> for core::ProximityLevel
1137-1144  enum ProximityRadio
1146-1158  struct ProximitySettings
1160-1170  impl From<core::ProximitySettings> for ProximitySettings
1172-1182  impl From<ProximitySettings> for core::ProximitySettings
1184-1207  struct ProximityView
1209-1225  impl From<core::ProximityView> for ProximityView
1227-1236  struct ProximityScanTarget
1238-1243  fn proximity_desk_enter
1245-1249  fn proximity_calibration_ms
1251-1267  struct PhoneToggles
1269-1282  impl From<core::PhoneToggles> for PhoneToggles
1284-1297  impl From<PhoneToggles> for core::PhoneToggles
1299-1305  enum PhoneToggleValue
1307-1314  enum VideoPacketKind
1316-1354  enum MirrorInputEvent
1356-1356  type MirrorInput
1358-1369  impl std::fmt::Debug for MirrorInputEvent
1371-1385  enum DeviceInput
1387-1398  impl std::fmt::Debug for DeviceInput
1400-1440  impl DeviceInput
1442-1447  enum TouchPhase
1449-1470  impl From<core::MirrorInput> for MirrorInputEvent
1472-1481  enum PenContact
1483-1488  enum PenTool
1490-1511  struct PenSample
1513-1534  impl From<PenSample> for core::PenSample
1536-1557  impl From<MirrorInputEvent> for core::MirrorInput
1559-1570  enum MirrorSendResult
1572-1591  enum MirrorEndReason
1593-1606  impl From<MirrorEndReason> for core::MirrorEndReason
1608-1610  struct MirrorStream
1612-1616  fn bluetooth_service_uuid
1618-1625  fn log_bluetooth_link_state
1627-1633  fn open_signed_feed
1635-1662  impl MirrorStream
1664-1669  fn mirror_config
1671-1675  fn mirror_config_codec
1677-1704  struct MirrorOptions
1706-1714  struct PointerScreen
1716-1721  struct PointerPosition
1723-1750  struct PhoneApp
1752-1764  impl std::fmt::Debug for PhoneApp
1766-1780  enum AppManageResult
1782-1786  fn mirror_audio_config
1788-1794  fn mirror_opus_config
1796-1811  fn webcam_config
1813-1824  fn webcam_config_codec
1826-1850  fn webcam_config_picture
1852-1861  struct WebcamOptions
1863-1881  struct SmsThread
1883-1900  struct SmsMessage
1902-1907  struct SmsPart
1909-1920  struct PhoneWallpaper
1922-1930  impl std::fmt::Debug for PhoneWallpaper
1932-1937  struct SmsPartData
1939-1948  enum BackupSet
1950-1955  struct BackupPartRow
1957-1967  struct BackupRow
1969-1975  struct BackupPage
1977-1983  struct BackupPartChunk
1985-1990  impl std::fmt::Debug for BackupPartRow
1992-2001  impl std::fmt::Debug for BackupRow
2003-2010  impl std::fmt::Debug for BackupPage
2012-2016  impl std::fmt::Debug for BackupPartChunk
2018-2023  struct SmsAttachment
2025-2034  macro_rules! private_debug
2035-2035  macro private_debug!
2037-2047  struct CallSim
2049-2055  struct PcWindow
2057-2067  struct PcDisplay
2069-2085  struct CallLogEntry
2087-2092  struct ContactNumber
2094-2103  struct Contact
2105-2138  struct Call
2140-2146  struct CallControls
2148-2153  impl std::fmt::Debug for Call
2155-2160  enum CallPhase
2162-2190  enum CallCommand
2192-2205  struct Photo
2207-2212  impl std::fmt::Debug for Photo
2214-2222  struct PhotoAlbum
2224-2237  struct PhotoItem
2239-2245  struct PhotoThumb
2247-2255  struct StorageEntry
2257-2264  struct StorageReadFile
2266-2273  struct StorageWriteDone
2275-2280  enum ClipboardItemKind
2282-2289  impl From<core::ClipboardItemKind> for ClipboardItemKind
2291-2302  struct ClipboardHistoryEntry
2304-2317  impl From<core::ClipboardHistoryEntry> for ClipboardHistoryEntry
2319-2329  enum TimelineKind
2331-2343  impl From<core::TimelineKind> for TimelineKind
2345-2357  impl From<TimelineKind> for core::TimelineKind
2359-2376  struct TimelineEntry
2378-2407  impl From<core::TimelineEntry> for TimelineEntry
2409-2415  struct TimelinePage
2417-2425  impl From<core::TimelinePage> for TimelinePage
2427-2432  struct TimelineRetention
2434-2438  impl From<core::TimelineRetention> for TimelineRetention
2440-2450  struct DataRetentionCounts
2452-2464  impl From<core::DataRetentionCounts> for DataRetentionCounts
2466-2478  enum FfiQueueKind
2480-2494  impl From<core::QueueKind> for FfiQueueKind
2496-2503  enum FfiQueueStatus
2505-2514  impl From<core::QueueStatus> for FfiQueueStatus
2516-2526  struct FfiQueueFile
2528-2540  impl From<core::QueuedFileSpec> for FfiQueueFile
2542-2561  struct FfiQueueItem
2563-2584  impl From<core::QueueItem> for FfiQueueItem
2586-2594  macro private_debug!
2596-2636  enum NectarlinkError
2638-2644  enum QueueFullKind
2646-2654  impl From<core::QueueFullKind> for QueueFullKind
2656-2673  enum PcUnlockRefusal
2675-2688  impl From<core::unlock::PcUnlockRefusal> for PcUnlockRefusal
2690-2696  impl From<uniffi::UnexpectedUniFFICallbackError> for NectarlinkError
2698-2731  impl From<core::Error> for NectarlinkError
2733-2733  type Result
2737-2748  impl From<core::DeviceKind> for DeviceKind
2750-2761  impl From<DeviceKind> for core::DeviceKind
2763-2767  impl From<core::ScreenRect> for ScreenRect
2769-2773  impl From<ScreenRect> for core::ScreenRect
2775-2779  impl From<core::ScreenCorners> for ScreenCorners
2781-2785  impl From<ScreenCorners> for core::ScreenCorners
2787-2797  impl From<core::ScreenShape> for ScreenShape
2799-2809  impl From<ScreenShape> for core::ScreenShape
2811-2824  impl From<core::DeviceInfo> for DeviceInfo
2826-2840  impl From<DeviceInfo> for core::DeviceInfo
2842-2851  impl From<core::PowerLevel> for PowerLevel
2853-2862  impl From<PowerLevel> for core::PowerLevel
2864-2878  impl From<core::Battery> for Battery
2880-2895  impl From<Battery> for core::Battery
2897-2911  impl From<LinkState> for Link
2913-2924  impl From<core::PairedDevice> for PairedDevice
2926-2930  impl From<core::DiscoveredDevice> for DiscoveredDevice
2932-2945  impl From<core::LocalSendPeer> for LocalSendPeer
2947-2958  impl From<core::PairingFailure> for PairingFailure
2960-2964  impl From<core::LiveSegment> for LiveSegment
2966-2970  impl From<LiveSegment> for core::LiveSegment
2972-2976  impl From<core::LivePoint> for LivePoint
2978-2982  impl From<LivePoint> for core::LivePoint
2984-2998  impl From<core::NotificationLive> for NotificationLive
3000-3014  impl From<NotificationLive> for core::NotificationLive
3016-3026  impl From<core::TaskNotify> for TaskNotify
3028-3038  impl From<TaskNotify> for core::TaskNotify
3040-3050  impl From<core::NotificationChatMessage> for NotificationChatMessage
3052-3062  impl From<NotificationChatMessage> for core::NotificationChatMessage
3064-3074  impl From<core::NotificationConversation> for NotificationConversation
3076-3086  impl From<NotificationConversation> for core::NotificationConversation
3088-3092  impl From<core::SmsAttachment> for SmsAttachment
3094-3098  impl From<SmsAttachment> for core::SmsAttachment
3100-3124  impl From<core::Notification> for Notification
3126-3150  impl From<Notification> for core::Notification
3152-3156  impl From<core::RecordingMarker> for RecordingMarker
3158-3162  impl From<RecordingMarker> for core::RecordingMarker
3164-3204  impl From<core::Transfer> for Transfer
3206-3233  fn file_to_send
3235-3254  fn files_to_send
3256-3259  fn upgrade
3261-3272  impl From<FeatureState> for FeatureStatus
3274-3276  fn features
3278-3432  impl Event
3434-3436  fn parse_id
3440-3456  enum UnlockRefusal
3458-3464  impl From<uniffi::UnexpectedUniFFICallbackError> for UnlockRefusal
3466-3475  impl From<UnlockRefusal> for core::unlock::KeyRefusal
3477-3489  enum NotificationFailure
3491-3495  impl From<uniffi::UnexpectedUniFFICallbackError> for NotificationFailure
3497-3505  impl From<NotificationFailure> for core::NotificationError
3507-3519  enum MediaFailure
3521-3525  impl From<uniffi::UnexpectedUniFFICallbackError> for MediaFailure
3527-3535  impl From<MediaFailure> for core::MediaError
3537-3552  enum StorageFailure
3554-3558  impl From<uniffi::UnexpectedUniFFICallbackError> for StorageFailure
3560-3571  impl From<StorageFailure> for core::StorageError
3573-3910  trait Platform
3912-3917  trait KeyProtector
3919-3923  trait EventListener
3925-3928  struct FfiMirrorSink
3930-3934  impl std::fmt::Debug for FfiMirrorSink
3936-3947  impl FfiMirrorSink
3949-3967  impl core::MirrorSink for FfiMirrorSink
3969-3969  struct PlatformAdapter
3971-3975  impl std::fmt::Debug for PlatformAdapter
3977-3989  fn backup_row_to_core
3991-4674  impl core::Platform for PlatformAdapter
4676-4676  struct KeyProtectorAdapter
4678-4679  const ANDROID_KEYSTORE_PROTECTOR
4681-4691  impl core::KeyProtector for KeyProtectorAdapter
4695-4713  struct NodeOptions
4715-4722  enum RelayRegion
4724-4730  struct RelayServer
4732-4737  struct HomeRelay
4739-4743  struct RelayRoute
4745-4750  struct RelaySnapshot
4752-4757  struct RelayProbe
4759-4765  enum RelayEdit
4767-4774  enum RelayEditResult
4776-4778  struct LinuxUnlockAttempt
4780-4789  impl LinuxUnlockAttempt
4791-4796  struct NectarlinkNode
4798-4802  impl std::fmt::Debug for NectarlinkNode
4804-4822  impl NectarlinkNode
4824-4829  enum Delivery
4831-4833  const DELIVERY_QUEUE
4835-4862  fn spawn_event_delivery
4864-4885  fn resync_events
4887-6653  impl NectarlinkNode
6655-6660  fn classify_clip
6662-6666  fn tracking_search_url
6668-6672  fn maps_web_url
6674-6680  enum HandoffKind
6682-6690  impl From<core::HandoffKind> for HandoffKind
6692-6700  struct HandoffLink
6702-6712  impl From<core::HandoffLink> for HandoffLink
6714-6719  fn extract_handoff_link
6721-6726  fn with_video_timestamp
6728-6732  fn geo_to_maps_https
6734-6739  fn is_safe_handoff_document
6741-6759  struct FfiRolePalette
6761-6781  impl From<core::RolePalette> for FfiRolePalette
6783-6790  struct FfiThemeScheme
6792-6818  impl From<core::ThemeScheme> for FfiThemeScheme
6820-6830  fn extract_artwork_scheme
6832-6836  fn theme_scheme_from_seed
6838-6845  fn install_id_from
6847-6853  fn whats_new_note_start
6855-6859  fn whats_new_pending
6861-6866  fn whats_new_json
6868-6872  fn whats_new_mark_seen
6874-6875  const PHONE_LOG_SEGMENT_BYTES
6877-6907  fn init_logging
6909-6917  fn count_health
6919-6924  fn flush_health
6926-6950  fn record_crash
6952-6953  static DIAG_DIR
6954-6955  static LAST_REPORT
6957-6959  fn diag_dir
6961-6963  fn now_secs
6965-6970  struct ReportPair
6972-6974  static PEER_PARTS
6976-6976  struct PeerParts
6978-6983  impl std::ops::Deref for PeerParts
6985-6989  impl std::ops::DerefMut for PeerParts
6991-6995  fn peer_parts
6997-7007  fn peer_log_arrived
7009-7022  enum ReportPeer
7024-7041  struct ReportDevice
7043-7059  impl ReportDevice
7061-7065  fn report_guess_area
7067-7122  fn report_prepare
7124-7128  fn report_looks_like_contact
7130-7135  fn report_issue_url
7137-7148  struct OutgoingReport
7150-7154  impl From<core::diag::send::Outgoing> for OutgoingReport
7156-7166  impl From<OutgoingReport> for core::diag::send::Outgoing
7168-7172  fn report_services
7174-7183  fn report_outgoing
7185-7196  enum ReportOutcome
7198-7234  fn report_answer
7236-7244  struct CountInstall
7246-7252  struct DailyCount
7254-7264  fn daily_count_due
7266-7270  fn daily_count_sent
7272-7277  fn daily_count_forget
7279-7283  fn report_pending
7285-7294  fn report_queued
7296-7303  struct FollowedReport
7305-7310  enum ReportNotice
7312-7313  static CARD
7315-7321  struct CrashCard
7323-7334  fn crash_card
7336-7342  fn crash_card_fixed_in
7344-7348  fn known_crashes_url
7350-7356  fn crash_card_done
7358-7363  fn crash_card_off
7365-7378  fn report_followed
7380-7388  fn report_issue_answer
7390-7404  fn report_queued_answer
7406-7420  struct ReportConversation
7422-7438  fn report_conversations
7440-7450  struct ReportAnswer
7452-7466  fn answers
7468-7473  fn report_thread
7475-7481  fn report_latest_answer
7483-7489  struct ReportReplyRequest
7491-7501  fn report_reply_request
7503-7510  enum ReportReplyOutcome
7512-7522  fn report_reply_answer
7524-7532  fn report_reply_sent
7534-7535  mod conversion_tests
7537-7769  mod tests
7771-7805  fn Java_app_nectarlink_android_core_AndroidContext_nativeInstall
```

</details>

<details><summary><code>core/nectarlink-cli/src/main.rs</code> (138 items)</summary>

```text
   7-7     use std::{io::Write, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration}
   9-9     use anyhow::{Context, Result, bail}
  10-10    use clap::{Parser, Subcommand, ValueEnum}
  11-19    use nectarlink_core::{
  20-20    use tokio::sync::broadcast::error::RecvError
  22-22    mod daemon
  24-90    struct Cli
  92-604   enum Command
 606-611   enum Power
 613-620   enum PhoneScreen
 622-673   impl PhoneScreen
 675-681   enum PowerArg
 683-690   enum MediaCommandArg
 692-702   impl From<MediaCommandArg> for MediaAction
 704-706   static MEDIA_COMMANDS
 708-715   enum InputArg
 717-774   enum RemoteArg
 776-781   enum MouseButtonArg
 783-791   enum SlideArg
 793-815   enum SmsArg
 817-847   enum PhotosArg
 849-854   fn parse_photo_cursor
 856-861   enum CallArg
 863-867   enum OnOff
 869-874   enum TogglesArg
 876-884   enum DeckArg
 886-935   enum StorageArg
 937-943   fn temp_name
 945-956   fn write_new_temp
 958-968   fn new_temp_dir
 970-972   static BASE_CAPS
 974-982   fn with_base_caps
 984-985   static RECORDING
 987-993   struct Recording
 995-1001  struct RecordingStats
1003-1033  impl nectarlink_core::MirrorSink for Recording
1035-1062  fn read_wav
1064-1081  fn write_wav
1083-1107  fn stream_sound
1109-1113  static MIC_ASKS
1115-1116  type WatchOffer
1117-1119  static WATCH_OFFERS
1121-1122  static SCREEN_ASKS
1123-1124  static SCREEN_APPS
1125-1130  type ScreenSession
1131-1131  static SCREEN_SESSIONS
1132-1133  static WEBCAM_ASKS
1134-1135  static WEBCAM_SESSIONS
1136-1146  const SAMPLE_APPS
1148-1159  fn sample_icon
1161-1206  fn png
1208-1209  type SampleText
1210-1210  static TEXTS
1211-1212  static TEXTS_NODE
1214-1262  fn sample_texts
1264-1264  static CHAT_NOTES
1266-1364  fn sample_chat_notifications
1366-1366  static CONTACTS
1367-1367  static CALL_LOG
1369-1419  fn sample_contacts
1421-1446  fn sample_call_log
1448-1461  fn contact_name_for
1463-1464  static CALL
1465-1465  static CALL_NODE
1466-1467  static CALL_CONTROLS
1469-1470  static TOGGLES
1471-1471  static TOGGLES_NODE
1473-1486  fn sample_toggles
1488-1489  static PHOTO
1490-1490  const PHOTO_ID
1492-1496  struct SampleGalleryItem
1498-1498  static GALLERY_ALBUMS
1499-1499  static GALLERY_ITEMS
1501-1635  fn sample_jpeg
1637-1874  fn sample_photos
1876-1876  static PHONE_STORAGE
1878-1906  fn sample_storage_tree
1908-1910  struct TerminalPlatform
1912-2652  impl Platform for TerminalPlatform
2654-2657  struct CliWebcamSink
2659-2687  impl nectarlink_core::WebcamSink for CliWebcamSink
2689-2760  fn main
2762-2788  fn forwardable
2790-2801  fn command_name
2803-2920  fn start_node
2922-2929  fn node_power
2931-4587  fn run
4589-4614  fn pair
4616-4648  fn nearby
4650-4660  fn confirm_code
4662-4672  fn send_files
4674-4682  fn parse_recording_marker
4684-4718  fn send_recording
4720-4750  fn wait_for_outgoing_transfer
4752-4933  fn sample_m4a
4935-4939  fn clock
4941-4957  fn first_player
4959-5014  fn play
5016-5043  fn watch
5045-5051  fn format_marker_time
5053-5335  fn print_event
5337-5355  fn summarize_toggles
5357-5367  fn summarize_deck_state
5369-5391  fn print_deck
5393-5419  fn parse_phone_toggle_value
5421-5448  fn print_phone_toggles
5450-5462  fn print_capabilities
5464-5474  fn describe_state
5476-5492  fn describe_upgrade
5494-5505  fn describe_reason
5507-5513  fn power_name
5515-5524  fn print_device
5526-5532  fn describe_link
5534-5550  fn resolve
5552-5601  fn resolve_send_target
5603-5605  fn parse_id
5607-5645  fn link_test_line
5647-5662  fn wait_until_online
5664-5677  fn print_qr
5679-5689  fn access_units
5691-5694  fn is_keyframe
5696-5749  fn stream_screen
5751-5790  fn stream_webcam
5792-5800  fn parse_progress
5802-5808  fn parse_hex_color
5810-5828  fn parse_segments
5830-5845  fn parse_points
5847-5855  fn parse_update_step
5857-5912  fn build_cli_live
5914-5916  fn now_unix_ms
5918-5925  fn default_command_title
5927-5934  enum TaskTransport
5936-5970  impl TaskTransport
5972-6029  fn connect_task_transport
6031-6208  fn run_notify_when
6210-6368  mod win_watch
6370-6559  mod linux_watch
6561-6875  mod tests
```

</details>

<details><summary><code>desktop/app/src/pc_mirror.rs</code> (3 items)</summary>

```text
   6-6867  mod imp
6869-6910  mod imp
6912-6912  use imp::*
```

</details>

<details><summary><code>desktop/app/src/mirror.rs</code> (223 items)</summary>

```text
   9-9     use crate::i18n::tr
  10-19    use std::{
  21-21    use cxx_qt_lib::{QList, QString, QStringList, QUrl}
  22-25    use nectarlink_core::{
  27-42    use crate::{
  44-53    enum Quality
  55-81    impl Quality
  83-94    fn screen_options
  96-100   fn app_options
 102-107   fn with_frame_rate
 109-119   fn on_relay
 121-126   fn retry_at_balanced
 128-129   static UNPROVEN_QUALITY
 131-135   fn set_unproven
 137-155   const OPTIONS
 156-157   const BACKLOG
 158-159   const STATS_EVERY
 160-162   const SHOW_AT_LEAST_EVERY
 163-164   const NOTICE_DURATION
 165-166   const CONTROL_NOTICE_DURATION
 167-169   const CONTROL_ASK_WHAT
 170-172   const CONTROL_ASK_EVERY
 173-174   static LAST_CONTROL_ASK
 176-185   fn control_ask_due
 187-187   const _
 188-190   const SCREEN_OFF_NOTICE_DURATION
 192-198   struct Window
 200-214   impl Window
 216-225   enum Phase
 227-240   struct Shown
 242-248   enum Apps
 250-263   struct App
 265-273   enum AllApps
 275-288   struct ListedApp
 290-295   impl App
 297-304   struct WindowGeometry
 306-326   struct SavedWindows
 328-349   impl SavedWindows
 351-358   struct AppCache
 360-364   impl <T> Default for AppCache<T>
 366-389   impl <T> AppCache<T>
 391-421   struct State
 423-492   impl State
 494-499   fn follow_app_windows
 501-520   impl Default for State
 522-523   static MUTED
 524-525   static NEXT_SESSION
 526-527   static NOTICE_SEQ
 529-538   enum LatestFrame
 540-548   impl LatestFrame
 550-550   type FrameMap
 552-553   static FRAMES
 554-555   static RECORDERS
 556-557   static ACTIVE_RECORDERS
 558-559   static LAST_CONFIG
 560-561   static LAST_AUDIO_CONFIG
 562-563   static LAST_SPS_PPS
 564-565   static LAST_CODEC
 567-574   fn codec_of
 576-578   fn muted
 580-597   fn set_muted
 599-602   fn has_sound
 604-607   fn sound_device
 609-612   fn set_sound
 614-617   fn stay_awake
 619-622   fn screen_off
 624-649   fn set_stay_awake
 651-693   fn set_screen_off
 695-713   fn rotate
 715-731   fn remember_screen_off
 733-742   fn last_notice
 744-746   fn set_notice
 748-768   fn set_notice_for
 770-776   fn save_latest_frame
 778-785   fn save_latest_gpu_frame
 787-800   fn clear_window_buffers
 802-830   fn latest_bitmap
 832-853   fn screenshot_clipboard
 855-934   fn screenshot_file
 936-944   fn is_recording
 946-957   fn recording_started_ms
 959-1034  fn toggle_recording
1036-1111  fn stop_recording
1113-1113  static STATE
1115-1117  fn state
1119-1150  fn set_phase
1152-1155  fn phase
1157-1161  fn take_focus_request
1163-1168  fn windows
1170-1172  const SCREEN_GEOMETRY
1174-1178  fn geometry
1180-1188  fn flexible
1190-1197  fn saved_key
1199-1202  fn dark
1204-1219  fn set_dark
1221-1242  fn set_flexible
1244-1268  fn restart
1270-1271  const RESTART_FALLBACK
1273-1282  fn finish_restart
1284-1291  fn zoom
1293-1294  const ZOOM_STEP
1296-1300  fn zoomed
1302-1327  fn change_zoom
1329-1348  fn save_geometry
1350-1370  fn recent_apps
1372-1387  fn merge_recent_apps
1389-1395  fn record_recent
1397-1400  fn power
1402-1405  fn android_release
1407-1415  fn shows_stay_awake
1417-1423  fn can_stay_awake
1425-1428  fn is_showing_screen
1430-1434  fn latest_screen_frame
1436-1493  fn start
1495-1498  fn keyboard_device
1500-1517  fn set_remote_keyboard
1519-1526  fn toggle_remote_keyboard
1528-1534  fn keyboard_press
1536-1552  fn keyboard_text
1554-1563  fn keyboard_paste
1565-1569  fn start_app
1571-1583  fn start_app_from_notification
1585-1651  fn start_app_with_notification
1653-1673  fn open_app_window
1675-1683  fn open_notification_in_window
1685-1715  fn reopen
1717-1738  fn resize
1740-1754  fn zoom_display
1756-1758  static ATTEMPTS
1760-1765  fn next_attempt
1767-1769  fn is_latest_attempt
1771-1845  fn request
1847-1982  mod screen_off_tests
1984-2098  mod quality_tests
2100-2101  const APP_START_TIMEOUT
2103-2124  fn stop
2126-2140  fn end_reason
2142-2145  fn phone_name
2147-2148  const END_REASON_CHARS
2150-2157  fn can_screen_off
2159-2163  fn phone_lights_when_picked_up
2165-2180  fn kept_off_notice
2182-2192  fn screen_lit_notice
2194-2379  fn on_event
2381-2384  fn apps
2386-2389  fn apps_version
2391-2394  fn apps_with_version
2396-2411  fn recent_app_entries
2413-2492  fn load_apps
2494-2497  fn all_apps_version
2499-2503  fn all_apps_with_version
2505-2550  fn load_all_apps
2552-2560  fn reload_apps_after_change
2562-2585  fn listed_apps
2587-2594  fn sort_apps
2596-2598  fn saved_apps_path
2600-2608  struct SavedApp
2610-2613  fn saved_label
2615-2623  fn app_profile_kind
2625-2655  fn saved_apps
2657-2679  fn save_apps
2681-2749  fn palette_apps
2751-2754  fn stream_size
2756-2781  fn input
2783-2793  fn active_or_showing_window
2795-2802  fn dropped_paths
2804-2811  fn apk_paths
2813-2834  fn drop_files
2836-2847  fn input_blocked
2849-2854  fn phone_input_blocked
2856-2889  fn request_control
2891-2899  fn enter_window
2901-2904  fn leave_window
2906-2913  fn note_remote_clipboard
2915-2947  fn sync_clipboard_for_device
2949-2958  fn sync_clipboard_on_focus
2960-2962  const LEFT_THUMB_DEADZONE
2963-2965  const RIGHT_THUMB_DEADZONE
2966-2968  const TRIGGER_THRESHOLD
2970-2980  struct GamepadState
2982-2995  impl GamepadState
2997-3000  fn deadzone_axis
3002-3015  fn normalize_gamepad_state
3017-3038  fn poll_xinput_gamepad
3040-3104  fn poll_winrt_gamepad
3106-3109  fn poll_gamepad
3111-3119  struct JsEvent
3121-3186  fn apply_js_event
3188-3194  fn is_gamepad
3196-3198  const BTN_GAMEPAD
3200-3208  fn has_key
3210-3214  struct LinuxGamepadPoller
3216-3221  impl Default for LinuxGamepadPoller
3223-3280  fn poll_gamepad
3282-3285  fn poll_gamepad
3287-3325  fn ensure_gamepad_loop
3327-3337  fn sink
3339-3343  enum Item
3345-3351  struct Sink
3353-3368  fn ask_keyframe
3370-3371  static STOPPING
3372-3373  static DECODERS
3374-3375  const STOP_CHECK
3376-3377  const STOP_WAIT
3379-3389  fn stop_decoders
3391-3405  fn join_by
3407-3419  fn next_item
3421-3427  struct Video
3429-3433  impl Sink
3435-3457  impl Video
3459-3466  fn publish_wait_ms
3468-3477  fn stream_format_changed
3479-3483  impl Sink
3485-3640  impl MirrorSink for Sink
3642-3918  fn decode
3920-3922  fn should_show_frame
3924-3930  struct DecodeGate
3932-3953  impl DecodeGate
3955-3967  fn scale_bgrx
3969-3981  struct Stats
3983-4060  impl Stats
4062-4206  mod adaptive
4208-4834  mod tests
```

</details>

<details><summary><code>desktop/app/src/storage.rs</code> (3 items)</summary>

```text
  11-2816  mod imp
2818-2858  mod imp
2860-2860  use imp::*
```

</details>

<details><summary><code>desktop/app/src/linux/storage.rs</code> (135 items)</summary>

```text
   9-23    use std::{
  25-25    use nectarlink_core::{DeviceId, LinkState, NodeEvent, StorageEntry}
  27-27    use crate::core_host
  28-28    use crate::state::{Changes, CoreStatus}
  29-29    use crate::storage::{base_sync_dir, folder_names, sanitize_folder_name}
  31-31    const FUSE_KERNEL_VERSION
  32-32    const FUSE_KERNEL_MINOR_VERSION
  33-33    const FUSE_ROOT_ID
  34-35    const MOUNT_RETRY_AFTER
  37-37    const FUSE_ASYNC_READ
  38-38    const FUSE_ATOMIC_O_TRUNC
  39-39    const FUSE_BIG_WRITES
  41-41    const FATTR_SIZE
  43-43    const FUSE_LOOKUP
  44-44    const FUSE_FORGET
  45-45    const FUSE_GETATTR
  46-46    const FUSE_SETATTR
  47-47    const FUSE_MKNOD
  48-48    const FUSE_MKDIR
  49-49    const FUSE_UNLINK
  50-50    const FUSE_RMDIR
  51-51    const FUSE_RENAME
  52-52    const FUSE_OPEN
  53-53    const FUSE_READ
  54-54    const FUSE_WRITE
  55-55    const FUSE_STATFS
  56-56    const FUSE_RELEASE
  57-57    const FUSE_FSYNC
  58-58    const FUSE_FLUSH
  59-59    const FUSE_INIT
  60-60    const FUSE_OPENDIR
  61-61    const FUSE_READDIR
  62-62    const FUSE_RELEASEDIR
  63-63    const FUSE_FSYNCDIR
  64-64    const FUSE_ACCESS
  65-65    const FUSE_CREATE
  66-66    const FUSE_DESTROY
  67-67    const FUSE_BATCH_FORGET
  68-68    const FUSE_RENAME2
  69-70    const RENAME_NOREPLACE
  72-72    const DT_DIR
  73-73    const DT_REG
  75-75    const DIR_CACHE_TTL
  76-76    const STREAM_READ_CHUNK_BYTES
  77-77    const MAX_FUSE_MSG_LEN
  79-90    struct FuseInHeader
  92-98    struct FuseOutHeader
 100-119   struct FuseAttr
 121-131   struct FuseEntryOut
 133-140   struct FuseAttrOut
 142-150   struct FuseInitIn
 152-165   struct FuseInitOut
 167-173   struct FuseOpenIn
 175-182   struct FuseOpenOut
 184-195   struct FuseReadIn
 197-208   struct FuseWriteIn
 210-216   struct FuseWriteOut
 218-226   struct FuseCreateIn
 228-236   struct FuseMknodIn
 238-244   struct FuseMkdirIn
 246-251   struct FuseRenameIn
 253-260   struct FuseRename2In
 262-282   struct FuseSetAttrIn
 284-292   struct FuseReleaseIn
 294-302   struct FuseFlushIn
 304-311   struct FuseFsyncIn
 313-327   struct FuseKStatfs
 329-337   struct FuseDirentHeader
 339-341   fn lock
 343-346   fn as_bytes
 348-354   fn read_struct
 356-363   fn parse_cstr
 365-371   fn parse_two_cstrs
 373-399   fn pack_fuse_dirents
 401-427   fn format_file_uri
 429-434   fn format_gtk_bookmark_line
 436-461   fn upsert_gtk_bookmarks_content
 463-473   fn remove_gtk_bookmarks_content
 475-488   fn escape_xml
 490-514   fn upsert_xbel_bookmarks_content
 516-524   fn remove_xbel_bookmarks_content
 526-556   fn remove_xbel_blocks_matching
 558-563   struct InodeMeta
 565-572   struct Spool
 574-608   impl Spool
 610-614   impl Drop for Spool
 616-625   struct OpenFileHandle
 627-638   struct FuseState
 640-770   impl FuseState
 772-774   fn join_rel_path
 776-781   fn parent_and_name
 783-795   struct MountedDevice
 797-821   impl MountedDevice
 823-823   static MOUNTS
 824-824   static LINUX_RECONCILING
 825-825   static SHUTTING_DOWN
 826-828   static LINK_ONLINE
 830-833   fn online_changed
 834-834   static STAGE_COUNTER
 836-839   fn mounts
 841-843   fn get_mounted_device
 845-847   fn mounted_path_for
 849-854   fn gtk_bookmarks_path
 856-861   fn xbel_bookmarks_path
 863-880   fn register_sidebar_bookmarks
 882-895   fn unregister_sidebar_bookmarks
 897-913   fn find_fusermount_binary
 915-926   fn clear_stale_mount
 928-958   fn is_listed_mount
 960-974   fn unmount_fuse_path
 976-981   union CmsgAligned
 983-1052  fn recv_fd_via_scm_rights
1054-1113  fn open_fuse_mount
1115-1128  fn send_fuse_reply
1130-1157  fn fetch_dir_entries
1159-1176  fn refresh_inode_meta
1178-1211  fn read_remote_slice
1213-1215  fn io_errno
1217-1234  fn storage_errno
1236-1238  fn new_spool
1240-1250  fn upload_file
1252-1273  fn download_to_spool
1275-1297  fn load_for_writing
1299-1332  fn truncate_file
1334-1951  fn handle_fuse_request
1953-2023  fn mount_worker
2025-2038  fn start
2040-2079  fn sync
2081-2086  struct DesiredMount
2088-2147  fn reconcile
2149-2163  fn unmount_device
2165-2189  fn on_event
2191-2198  fn shutdown
2200-2224  fn unregister_all
2226-2502  mod tests
```

</details>

<details><summary><code>desktop/app/src/linux/input.rs</code> (121 items)</summary>

```text
  18-25    use std::{
  27-29    use nectarlink_core::{
  31-32    const EV_SYN
  33-33    const EV_KEY
  34-34    const EV_REL
  36-36    const SYN_REPORT
  38-38    const REL_X
  39-39    const REL_Y
  40-40    const REL_HWHEEL
  41-41    const REL_WHEEL
  43-43    const BTN_LEFT
  44-44    const BTN_RIGHT
  45-45    const BTN_MIDDLE
  47-47    const BUS_USB
  49-49    const UI_DEV_CREATE
  50-50    const UI_DEV_DESTROY
  51-51    const UI_DEV_SETUP
  52-52    const UI_SET_EVBIT
  53-53    const UI_SET_KEYBIT
  54-54    const UI_SET_RELBIT
  55-55    const UI_SET_ABSBIT
  56-56    const UI_ABS_SETUP
  58-58    const EV_ABS
  59-59    const ABS_X
  60-60    const ABS_Y
  61-61    const BUS_VIRTUAL
  63-71    struct AbsInfo
  73-77    struct UinputAbsSetup
  79-80    const _
  82-88    struct InputId
  90-95    struct UinputSetup
  97-105   struct InputEvent
 107-117   fn open_uinput
 119-121   struct UinputDevice
 123-224   impl UinputDevice
 226-236   impl Drop for UinputDevice
 238-243   fn with_uinput
 245-256   struct UinputPointer
 258-334   impl UinputPointer
 336-340   fn axis_max
 342-350   impl Drop for UinputPointer
 352-352   static UINPUT_POINTER
 354-364   fn with_uinput_pointer
 366-370   fn gamescope_session
 372-379   fn prepare_gamescope_pointer
 381-392   enum TouchPath
 394-406   fn touch_paths
 408-414   fn evdev_button_code
 416-423   fn evdev_key_for_mod
 425-467   fn evdev_key_for_sym
 469-479   fn press_mods
 481-493   fn key_code_for_sym
 495-505   fn char_to_x11_keysym
 507-514   struct RemoteDesktopPortal
 516-757   impl RemoteDesktopPortal
 759-763   enum InputPortal
 765-767   macro thread_local!
 769-782   fn with_screencast_input
 784-792   fn with_wayland_portal
 794-794   static PORTAL
 796-817   fn standalone_portal
 819-843   fn has_remote_desktop_portal
 845-861   struct X11TestApi
 863-864   impl Send for X11TestApi
 865-865   impl Sync for X11TestApi
 867-867   struct X11Display
 869-870   impl Send for X11Display
 872-878   fn load_sym
 880-910   fn x11_test_api
 912-926   fn open_xtest_display
 928-971   fn with_xtest
 973-976   fn uinput_writable
 978-994   fn is_available
 996-999   fn has_executable_in_path
1001-1012  struct InputState
1014-1055  impl InputState
1057-1065  static STATE
1067-1069  fn has_display_env
1071-1073  fn has_wayland_display
1075-1077  fn has_x11_display
1079-1090  fn run_quiet
1092-1113  fn run_with_stdin
1115-1151  fn display_dimensions
1153-1159  fn normalized_to_pixels
1161-1193  fn move_relative
1195-1199  fn main_screen_size
1201-1204  fn move_to_main
1206-1233  fn move_absolute
1235-1277  fn mirror_touch
1279-1285  fn x11_button_num
1287-1293  fn xdotool_button_id
1295-1356  fn mouse_button
1358-1448  fn release_held_buttons
1450-1518  fn scroll
1520-1620  fn type_text
1622-1686  fn resolve_key
1688-1695  fn mod_name
1697-1713  fn format_xdotool_combo
1715-1722  fn mod_x11_keysym_name
1724-1816  fn press_key
1818-1828  fn slide
1830-1850  fn parse_idle_output_ms
1852-1922  fn query_idle_ms
1924-1931  fn is_user_active_within_ms
1933-1935  static SWITCHER
1936-1937  const SWITCHER_IDLE
1939-1939  const KEY_TAB
1940-1940  const KEY_W
1941-1941  const KEY_LEFTCTRL
1942-1942  const KEY_D
1943-1943  const KEY_LEFTSHIFT
1944-1944  const KEY_V
1945-1945  const KEY_LEFTALT
1946-1946  const KEY_LEFT
1947-1947  const KEY_RIGHT
1948-1948  const KEY_LEFTMETA
1950-1963  fn keys
1965-1974  fn chord
1976-2049  fn gesture
2051-2056  fn close_switcher
2058-2354  mod tests
```

</details>

<details><summary><code>desktop/app/src/pc_audio_stream.rs</code> (12 items)</summary>

```text
   7-19    fn pick_target
  21-31    fn should_switch_target
  33-36    const RECORDERS
  38-50    enum Run
  52-60    enum GiveUp
  62-74    struct RecorderPick
  76-105   impl RecorderPick
 107-286   mod mixer
 288-431   mod tests
 433-2115  mod imp
2117-2136  mod imp
2138-2138  use imp::*
```

</details>

<details><summary><code>desktop/app/src/linux/tray.rs</code> (105 items)</summary>

```text
   8-20    use std::{
  22-25    use crate::{
  27-55    enum TrayEvent
  57-64    struct TrayAnchor
  66-81    struct MenuLabels
  83-83    const MOD_ALT
  84-84    const MOD_CONTROL
  85-85    const MOD_SHIFT
  86-86    const MOD_WIN
  87-87    const MOD_NOREPEAT
  89-89    static LAST_EXTERNAL_WINDOW
  90-90    static WINDOW_ID_MAP
  91-92    static HOTKEY_SPECS
  93-93    static HOTKEY_GENERATION
  95-97    fn window_id_map
  99-101   fn has_x11_display
 103-105   fn has_wayland_display
 107-111   fn has_desktop_session
 113-116   fn is_nectarlink_title
 118-144   fn parse_window_handle
 146-153   fn raw_window_id
 155-162   fn run_command_stdout
 164-188   fn is_tray_available
 190-203   fn is_numeric_window_id
 205-205   type XErrorHandler
 207-207   static X11_ERROR_LOCK
 208-208   static X11_HAD_ERROR
 210-213   fn x11_ignore_bad_access
 215-241   struct XWindowAttributes
 243-254   struct XClientMessageEvent
 256-292   struct X11Lib
 294-294   static X11_LIB
 296-299   fn load_x11_sym
 301-325   fn x11_lib
 327-344   fn with_x11_error_guard
 346-394   fn x11_window_title
 396-456   fn x11_query_active_window
 458-479   fn x11_is_window_alive_and_visible
 481-534   fn x11_focus_window
 536-561   fn query_active_window
 563-570   fn record_foreground_window
 572-583   fn snapshot_target_window
 585-607   fn is_window_alive_and_visible
 609-653   fn focus_window
 655-659   fn is_wayland_session
 661-676   fn target_window_identity
 678-694   fn send_paste_fallback_if_not_foreground
 696-724   fn apply_no_activate_style_by_title
 726-802   fn parse_hotkey
 804-816   fn update_hotkeys
 818-818   const X11_SHIFT_MASK
 819-819   const X11_LOCK_MASK
 820-820   const X11_CONTROL_MASK
 821-821   const X11_MOD1_MASK
 822-822   const X11_MOD2_MASK
 823-823   const X11_MOD4_MASK
 824-824   const X11_CLEAN_MOD_MASK
 826-842   fn mods_to_x11_mask
 844-868   fn vk_to_x11_keysym
 870-888   struct XKeyEvent
 890-896   union XEvent
 898-1054  fn run_x11_hotkey_loop
1056-1064  fn spawn_x11_hotkey_thread
1066-1075  fn parse_portal_shortcut_id
1077-1117  fn hotkey_to_portal_trigger
1119-1122  fn hotkey_specs
1124-1132  fn portal_shortcut_ids
1134-1139  fn portal_has_shortcuts
1141-1161  fn listed_shortcut_ids
1163-1211  fn bind_portal_global_shortcuts
1213-1390  fn try_run_wayland_portal_shortcuts
1392-1398  fn spawn_wayland_global_shortcuts_listener
1400-1406  fn is_portal_appearance_setting
1408-1408  type TrayEventHandler
1410-1412  struct SharedHandler
1414-1432  impl SharedHandler
1434-1436  static ONE_COLOUR
1437-1438  const ONE_COLOUR_ICON
1439-1439  const ONE_COLOUR_SVG
1441-1452  fn set_one_colour
1454-1470  fn install_one_colour_icon
1472-1476  fn one_colour_icon_path
1478-1481  fn old_one_colour_icon_path
1483-1493  fn verified_tmp_cache_dir
1495-1503  fn tray_icon_cache_path
1505-1538  fn spawn_login1_sleep_listener
1540-1574  fn spawn_portal_appearance_listener
1576-1585  fn parse_tray_click
1587-1591  fn double_click_time
1593-1608  fn parse_tray_helper_action
1610-1611  fn set_hover_flyout
1613-1614  fn set_wheel_enabled
1616-1618  fn is_fullscreen_app_active
1620-1634  fn tray_anchor
1636-1636  fn position_flyout_window
1638-1638  fn activate_flyout_window
1640-1640  fn set_flyout_watching
1642-1643  fn set_shelf_watching
1645-1648  fn mouse_button_held
1650-1659  struct Tray
1661-1669  impl std::fmt::Debug for Tray
1671-1814  impl Tray
1816-1829  impl Drop for Tray
1831-1850  mod one_colour_tests
1852-2097  mod tests
```

</details>

<details><summary><code>desktop/app/src/mac/storage.rs</code> (96 items)</summary>

```text
  11-25    use std::{
  27-27    use nectarlink_core::{DeviceId, LinkState, NodeEvent, StorageEntry}
  29-33    use crate::{
  35-35    const DIR_CACHE_TTL
  36-36    const MOUNT_RETRY_AFTER
  37-37    const STREAM_READ_CHUNK_BYTES
  38-38    const MAX_HEADER_BYTES
  39-39    const MAX_CONTROL_BODY_BYTES
  40-40    const MAX_PUT_BODY_BYTES
  41-41    const MAX_CONNECTIONS
  42-42    const CONN_IO_TIMEOUT
  44-44    static SHUTTING_DOWN
  45-45    static MAC_RECONCILING
  46-46    static MOUNTS
  47-47    static LINK_ONLINE
  49-51    fn lock
  53-55    fn mounts
  57-59    fn get_mounted_device
  61-63    fn mounted_path_for
  65-68    fn online_changed
  70-73    struct DirCache
  75-109   impl DirCache
 111-123   struct MountedDevice
 125-147   impl MountedDevice
 149-154   struct DesiredMount
 156-166   fn start
 168-207   fn sync
 209-282   fn reconcile
 284-295   fn unmount_device
 297-321   fn on_event
 323-330   fn shutdown
 332-337   fn unregister_all
 339-339   const K_CF_STRING_ENCODING_UTF8
 341-366   extern "C"
 368-379   extern "C"
 381-386   fn cf_str
 388-494   fn netfs_mount_webdav
 496-501   fn generate_mount_credentials
 503-506   fn format_basic_auth
 508-517   fn constant_time_eq
 519-522   fn is_allowed_host
 524-528   enum AuthHostCheck
 530-544   fn check_request_auth_and_host
 546-553   fn is_mounted
 555-559   fn clear_stale_mount
 561-578   fn unmount_path
 580-583   fn wake_listener
 585-635   fn serve_and_mount
 637-637   struct ConnSlot
 639-652   impl ConnSlot
 654-658   impl Drop for ConnSlot
 660-718   fn handle_connection
 720-728   struct RequestHead
 730-735   struct HttpRequest
 737-741   enum BodyReadError
 743-745   fn max_body_bytes
 747-749   fn exceeds_body_limit
 751-755   enum RequestBody
 757-760   struct StageFile
 762-777   impl StageFile
 779-783   impl Drop for StageFile
 785-799   fn read_bounded_line
 801-849   fn read_request_head
 851-877   fn read_request_body
 879-901   fn read_exact_to_tempfile
 903-942   fn read_chunked_bytes
 944-1003  fn read_chunked_to_tempfile
1005-1025  fn dispatch_request
1027-1034  fn send_options
1036-1039  fn send_empty_status
1041-1044  fn send_close_status
1046-1056  fn send_xml_status
1058-1101  fn handle_propfind
1103-1127  fn append_propfind_response
1129-1208  fn handle_get_or_head
1210-1260  fn handle_put
1262-1281  fn handle_mkcol
1283-1304  fn handle_delete
1306-1348  fn handle_move
1350-1366  fn handle_proppatch
1368-1386  fn handle_lock
1388-1406  fn fetch_dir
1408-1419  fn fetch_entry
1421-1432  fn core_err_to_http
1434-1436  fn join_rel
1438-1451  fn is_finder_metadata
1453-1472  fn normalize_uri_path
1474-1493  fn percent_decode
1495-1502  fn hex_val
1504-1523  fn encode_href
1525-1538  fn xml_escape
1540-1564  fn parse_range_header
1566-1588  fn unix_ms_to_utc_parts
1590-1598  fn format_rfc1123
1600-1603  fn format_iso8601
1605-1917  mod tests
```

</details>

<details><summary><code>desktop/app/src/linux/clipboard.rs</code> (94 items)</summary>

```text
  15-15    use std::io::{BufRead, BufReader, Write}
  16-16    use std::path::{Path, PathBuf}
  17-17    use std::process::{Command, Stdio}
  18-18    use std::sync::atomic::{AtomicBool, Ordering}
  19-19    use std::sync::{Arc, Mutex, OnceLock}
  20-20    use std::time::{Duration, Instant}
  22-22    use super::image::{self, Bitmap}
  24-30    enum Fingerprint
  32-32    type OnCopy
  33-33    type WrittenRich
  35-35    static ON_COPY
  37-39    static LAST_REPORTED
  41-44    static MAYBE_STALE
  46-54    enum Seen
  56-64    fn classify
  66-68    static LAST_WRITTEN_RICH
  70-72    static LAST_CLIP
  74-77    static LAST_PRIVATE_TEXT
  79-80    static LAST_FILES
  82-85    enum Image
  87-93    impl Image
  95-107   enum Clip
 109-111   fn fnv
 113-131   fn fingerprint
 133-135   fn has_display_server
 137-139   fn is_wayland
 141-148   fn has_gnome_privacy_hint
 150-152   fn has_kde_password_hint
 154-160   fn has_mime_target
 162-168   fn is_kde_secret_value
 170-175   fn seed_initial_clipboard
 177-206   fn start
 208-216   fn on_data_control_change
 218-254   fn wayland_watch_loop
 256-290   fn watcher_loop
 292-331   fn report_if_changed
 333-336   fn is_gnome_wayland
 338-338   static NO_DATA_CONTROL
 340-341   const CLIPBOARD_TARGETS_TIMEOUT
 342-343   const CLIPBOARD_READ_TIMEOUT
 344-345   const CLIPBOARD_WRITE_TIMEOUT
 346-347   const MAX_CLIPBOARD_READ
 349-409   fn run_clipboard_cmd
 411-427   fn wayland_helpers
 429-451   fn query_os_targets
 453-465   fn read_os_mime
 467-484   fn clean_valid_utf8_text
 486-522   fn read_os_plain_text
 524-535   fn enrich_with_last_written_rich
 537-542   fn has_copied_files_mime
 544-558   fn is_copied_file_uri_text
 560-573   fn read_plain_text_fallback
 575-694   fn read_from_os
 696-703   fn clear_private
 705-712   fn write_secret
 714-721   fn snapshot_for_restore
 723-727   fn sequence_number
 729-736   fn restore_if_unchanged
 738-748   fn clear_secret
 750-757   fn read_private_text
 759-765   fn peek_text
 767-786   fn read
 788-792   fn read_for_sync
 794-808   fn read_for_paste
 810-815   fn read_image_png
 817-819   fn write
 821-823   fn write_rich
 825-827   fn write_private
 829-831   fn write_text
 833-842   fn write_text_marked
 844-905   fn write_text_with
 907-942   fn write_to_desktop
 944-952   fn fallback_writers
 954-956   const MAX_SMALLER_PNG_EDGE
 958-960   fn write_image
 962-979   fn prepare_image_png
 981-1012  fn write_image_with_options
1014-1014  const PNG_MAGIC
1016-1019  fn original_jpeg
1021-1030  fn image_offers
1032-1056  fn text_offers
1058-1104  fn pipe_to_cmd_timeout
1106-1108  fn pipe_to_cmd
1110-1127  fn to_file_uri
1129-1136  fn hex_val
1138-1172  fn from_file_uri
1174-1181  fn format_uri_list
1183-1185  fn parse_uri_list
1187-1221  fn read_files
1223-1244  fn write_files
1246-1281  fn decode_cf_html
1283-1290  fn parse_cf_html_offset
1292-1299  fn decode_cf_rtf
1301-1721  mod tests
```

</details>

<details><summary><code>desktop/app/src/linux/mp4.rs</code> (49 items)</summary>

```text
  13-19    use std::{
  21-26    fn local_timestamp_filename
  28-54    fn local_ymdhms
  56-68    fn civil_from_days
  70-93    fn split_annexb
  95-98    fn nal_type
 100-103   fn has_idr_slice
 105-109   fn is_parameter_only
 111-117   enum VideoCodec
 119-128   impl VideoCodec
 130-134   fn can_record
 136-141   fn merge_sps_pps
 143-171   fn merge_h264_sps_pps
 173-178   struct RecordedFrame
 180-188   fn temp_payload_path_for
 190-212   fn open_private_temp_file
 214-236   fn annexb_to_avcc_sample
 238-267   struct MirrorRecorder
 269-480   impl MirrorRecorder
 482-487   impl Drop for MirrorRecorder
 489-556   fn mux_audio_with_ffmpeg
 558-558   const TIMESCALE
 560-567   fn mp4_box
 569-578   fn mp4_full_box
 580-585   struct EncodedAacTrack
 587-610   extern "C"
 612-694   fn encode_pcm_to_aac
 696-699   fn encode_pcm_to_aac
 701-797   fn write_mp4_container
 799-812   fn extract_sps_and_pps_vecs
 814-823   fn build_ftyp
 825-858   fn build_moov
 860-876   fn build_mvhd
 878-899   fn aac_lc_audio_specific_config
 901-1007  fn build_audio_trak
1009-1037  fn build_trak
1039-1057  fn build_tkhd
1059-1094  fn build_mdia
1096-1122  fn build_minf
1124-1150  fn build_stbl
1152-1192  fn build_stsd
1194-1212  fn build_stts
1214-1221  fn build_stss
1223-1230  fn build_stsc
1232-1240  fn build_stsz
1242-1256  fn build_stco
1258-1272  fn silence_gap_frames
1274-1280  fn silence_room_frames
1282-1509  mod tests
```

</details>

<details><summary><code>desktop/app/src/bridge/app.rs</code> (124 items)</summary>

```text
   5-5     use crate::i18n::tr
   6-12    use std::{
  14-14    use cxx_qt::{CxxQtThread, CxxQtType, Threading}
  15-17    use cxx_qt_lib::{
  18-18    use nectarlink_core::{DeviceId, Error, FeatureState, LinkState, PhoneToggleValue, features::Upgrade}
  20-24    use crate::{
  26-862   mod qobject
 864-978   struct AppControllerRust
 980-982   static CONTROLLER
 983-983   static SHELF_OPEN
 984-984   static QUIT_REQUESTED
 986-990   enum ToastAction
 992-992   static LAST_TOAST_ACTION
 994-1001  fn why_no_unlock
1003-1012  fn why_no_unlock
1014-1017  fn why_no_unlock
1019-1021  fn set_last_toast_action
1023-1026  fn is_shelf_open
1028-1033  fn toggle_shelf_from_anywhere
1035-1093  fn install_update_in_background
1095-1098  fn megabytes
1100-1130  fn diagnose_in_background
1132-1134  fn controller
1136-1143  fn request_quit
1145-1160  fn popup_menu_at
1162-1174  fn ask_to_quit
1176-1180  fn is_quit_requested
1182-1187  fn request_activation
1189-1195  fn show_page
1197-1209  fn show_messages
1211-1222  fn show_chat
1224-1235  fn show_badges
1237-1242  fn toggle_notifications_pause
1244-1251  fn show_message
1253-1263  fn show_message_with_action
1265-1306  fn show_offline_queued_toast
1308-1336  fn open_dialer
1338-1356  fn open_text_link
1358-1367  fn online_instead_of
1369-1381  fn describe
1383-1413  fn describe_queue_full
1415-1427  fn on_bluetooth
1429-1435  fn needs_network
1437-1445  fn describe_for
1447-1462  fn spawn_update_support_refresh
1464-1469  struct RetentionRefresh
1471-1486  impl RetentionRefresh
1488-1503  fn spawn_data_retention_refresh
1505-1514  fn layer_shell_available
1516-1690  impl cxx_qt::Initialize for qobject::AppController
1692-1701  fn media_tray_settings_changed
1703-1805  fn on_media_tray_event
1807-1808  static PENDING_JUMP_TASKS
1810-1821  fn handle_jump_task
1823-1952  fn dispatch_jump_task
1954-1967  fn format_tray_device_summary
1969-2062  fn on_tray_event
2064-2123  fn run_tray_click
2125-2142  fn open_player_app
2144-2157  fn show_now_playing
2159-2167  fn open_command_palette
2169-2183  fn screen_phone
2185-2187  static WALLPAPER_GENERATION
2189-2195  fn accent_json
2197-2216  fn refresh_wallpaper_colors
2218-2224  fn tray_battery
2226-2234  fn waiting_in_queue
2236-2304  fn phone_colors_json
2306-2313  fn ring_device
2315-4337  impl qobject::AppController
4339-4360  fn find_guide_file_on_disk
4362-4818  fn load_guide_doc_content
4820-4829  impl qobject::AppController
4831-4834  fn selected_device
4836-4858  fn resolve_shelf_device
4860-4877  fn device_can_take_clips
4879-4915  fn shelf_devices_json
4917-4922  fn unix_ms
4924-4943  fn shelf_transfers_changed
4945-4953  fn shelf_clip_image_extension
4955-5216  fn compute_shelf_items_json
5218-5236  fn localsend_peers_json
5238-5253  fn compute_data_retention_json
5255-5283  fn data_retention_json
5285-5291  impl Drop for AppControllerRust
5295-5313  struct HomeDeviceSummary
5315-5319  struct HomeSummaryStore
5321-5321  static HOME_SUMMARY
5323-5325  fn home_store
5327-5338  fn bump_home_summary
5340-5345  fn release_home_summary
5347-5357  fn forget_home_layout
5359-5369  fn forget_shelf_device
5371-5391  fn home_summary_json
5393-5399  fn watch_home
5401-5423  fn update_home_sms
5425-5451  fn update_home_calls
5453-5527  fn on_home_event
5529-5550  fn refresh_shelf_photo_if_needed
5552-5609  fn spawn_home_photo_fetch
5611-5670  fn refresh_home_if_needed
5672-5676  fn shelf_title
5678-5679  const FLYOUT_GAP
5681-5684  const SHELF_REOPEN_GUARD
5686-5691  fn qt_scale_factor
5693-5696  fn parse_scale_factor
5698-5702  fn flyout_pixel_ratio
5704-5715  fn native_flyout_position
5717-5719  fn media_flyout_title
5721-5727  enum TaskbarEdge
5729-5770  fn detect_taskbar_edge
5772-5823  fn compute_flyout_position
5825-5842  fn peer_permissions_json
5844-5846  fn edge_drop_title
5848-5859  fn resolve_online_drop_device
5861-5877  fn on_edge_drop_enter
5879-5892  fn on_edge_drop_link_changed
5894-5902  fn on_edge_drop_shift
5904-5910  fn on_edge_drop_leave
5912-5935  fn on_edge_drop_files
5937-5967  fn feature_state_map
5969-5982  fn take_pc_audio_prompt
5984-5998  fn take_pc_mirror_prompt
6000-6413  mod tests
```

</details>

<details><summary><code>desktop/app/src/bridge/prefs.rs</code> (24 items)</summary>

```text
   6-6     use crate::i18n::tr
   7-14    use std::{
  16-16    use cxx_qt::{CxxQtType, Threading}
  17-17    use cxx_qt_lib::{QString, QUrl}
  19-22    use crate::{
  24-24    use super::deck::DeckControllerRust
  26-774   mod qobject
 776-978   struct PreferencesRust
 980-1994  impl cxx_qt::Initialize for qobject::Preferences
1996-3144  impl qobject::Preferences
3146-3149  fn rail_devices_json
3151-3156  fn rail_pages_json
3158-3163  fn clipboard_excluded_apps_json
3165-3197  fn clipboard_entries_json
3199-3205  fn paired_rail_devices
3207-3213  fn set_machine_auto_in_background
3215-3241  fn save_in_background
3243-3258  fn new_rule_id
3260-3276  fn folder_from_url
3278-3289  fn names_a_path
3291-3304  fn local_folder
3306-3312  fn folder_unwritable
3314-3322  fn picked_folder
3324-3365  mod tests
```

</details>

<details><summary><code>desktop/app/src/settings.rs</code> (313 items)</summary>

```text
   5-9     use std::{
  11-11    use serde::{Deserialize, Serialize}
  13-13    const FILE_NAME
  15-26    enum Theme
  28-50    impl Theme
  52-56    impl <'de> Deserialize<'de> for Theme
  58-65    enum ColorMode
  67-76    impl <'de> Deserialize<'de> for ColorMode
  78-86    enum RecordingFormat
  88-93    impl <'de> Deserialize<'de> for RecordingFormat
  95-113   impl RecordingFormat
 115-126   enum MirrorToolbarLayout
 128-146   impl MirrorToolbarLayout
 148-152   impl <'de> Deserialize<'de> for MirrorToolbarLayout
 154-154   const DEFAULT_LOCAL_API_PORT
 155-155   const DEFAULT_WINDOW_WIDTH
 156-156   const DEFAULT_WINDOW_HEIGHT
 157-159   const MIN_WINDOW_WIDTH
 160-160   const MIN_WINDOW_HEIGHT
 161-161   const MAX_WINDOW_WIDTH
 162-162   const MAX_WINDOW_HEIGHT
 164-166   fn default_local_api_port
 168-170   fn default_window_width
 172-174   fn default_window_height
 176-178   fn default_history_days
 180-182   fn default_mirror_fps
 184-186   fn default_folder_sync_interval_secs
 188-191   fn sane_mirror_fps
 193-195   fn sane_pc_screen_resolution
 197-199   fn sane_pc_screen_fps
 201-203   fn default_island_edge
 205-208   fn normalize_island_edge
 210-212   fn default_island_position
 214-216   fn default_island_show
 218-226   fn normalize_island_show
 228-230   fn default_island_look
 232-233   const DEFAULT_TYPE_OTP_HOTKEY
 235-236   const FLUENT_BACKDROPS
 238-240   fn default_fluent_backdrop
 242-245   fn normalize_fluent_backdrop
 247-249   fn default_edge_drop_side
 251-253   fn normalize_edge_drop_side
 255-257   fn default_true
 259-261   fn default_close_to_tray
 263-267   fn default_tray_one_colour
 269-318   macro_rules! tray_action
 320-360   enum TrayClickAction
 362-426   impl TrayClickAction
 428-454   macro_rules! tray_click
 456-464   macro tray_click!
 465-473   macro tray_click!
 474-482   macro tray_click!
 483-492   macro tray_click!
 494-502   macro tray_click!
 503-512   macro tray_click!
 513-521   macro tray_click!
 522-531   macro tray_click!
 533-543   fn legacy_tray_double_click
 545-556   enum CallMedia
 558-577   impl CallMedia
 579-581   fn normalize_notification_media
 583-585   fn normalize_call_media
 586-595   macro tray_action!
 596-605   macro tray_action!
 607-610   fn set_tray_wheel
 612-615   fn set_tray_hover
 617-621   static MEDIA_TRAY_HOVER
 623-630   fn parse_media_tray_hover
 632-634   fn default_media_tray_hover
 636-638   fn normalize_media_tray_hover
 640-645   fn media_tray_hover
 647-655   fn set_media_tray_hover
 657-658   static MEDIA_TRAY
 659-659   static MEDIA_TRAY_KEEP
 661-665   fn media_tray
 667-671   fn media_tray_keep
 673-681   fn set_media_tray
 683-685   fn default_webcam_camera
 687-689   fn default_webcam_source
 691-698   fn normalize_media_player_order
 700-701   const MAX_ORDERED_PLAYERS
 703-717   fn normalize_player_ids
 719-722   fn normalize_media_view
 724-731   fn normalize_media_layout
 733-735   fn default_media_layout
 737-739   fn normalize_webcam_camera
 741-748   fn normalize_webcam_source
 750-750   static CLIPBOARD_AUTO_COPY_FILES
 751-751   static NECTAR_ISLAND
 752-753   static NECTAR_ISLAND_CALLS
 754-755   static MENU_BAR_STATUS
 756-756   static STREAM_PC_AUDIO
 757-757   static SHARE_PC_STORAGE
 758-758   static FORWARD_PC_NOTIFICATIONS
 759-759   static AWAY_MODE
 760-760   static FLOW_FOLLOW_CLIPBOARD
 761-762   static HIDE_CURSOR_ON_PHONE
 763-763   static MIRROR_QUALITY
 764-764   static MIRROR_FPS
 765-765   static PC_SCREEN_QUALITY
 766-766   static SYNC_PASSWORDS
 767-768   const MAX_CLIPBOARD_EXCLUDED_APPS
 769-769   static CLIPBOARD_EXCLUDED_APPS
 770-770   static CLIPBOARD_HISTORY_EXCLUDED_APPS
 771-771   static CLIPBOARD_EXCLUDED_GEN
 773-780   enum ClipboardAppExclusion
 782-796   impl ClipboardAppExclusion
 798-811   enum ClipboardPolicy
 812-812   static KEEP_POPUPS_PAUSED
 813-813   static NOTIFICATION_BADGE_ALL
 814-815   static SAVE_LOCK
 816-816   static USB_DEBUGGING
 817-817   static SYNC_WIFI_ONLY
 818-818   static SMALLER_COPIED_PHOTO_PNG
 819-819   static OPEN_SHARED_FILES
 820-820   static ENTER_SENDS
 821-821   static RING_SOUND
 822-823   static RECEIVED_FOLDER
 825-826   static FOLDER_SYNC_RULES
 827-828   static FOLDER_SYNC_INTERVAL_SECS
 829-830   static AUTOMATION_RULES
 831-832   static PC_AUDIO_PHONES
 833-833   type WindowGeometryState
 834-835   static WINDOW_GEOMETRY
 837-839   fn clipboard_auto_copy_received_files
 841-843   fn set_clipboard_auto_copy_received_files
 845-848   fn mirror_quality
 850-853   fn mirror_fps
 855-857   fn set_mirror_fps
 859-863   fn pc_screen_quality
 865-868   fn set_pc_screen_quality
 870-872   fn set_mirror_quality
 874-879   fn usb_debugging
 881-883   fn set_usb_debugging
 885-887   fn sync_passwords
 889-891   fn set_sync_passwords
 893-909   fn executable_name
 911-915   fn normalize_clipboard_excluded_app
 917-933   fn normalize_clipboard_excluded_apps
 935-961   fn normalize_clipboard_exclusion_lists
 963-978   fn is_excluded_owner
 980-1006  fn decide_clipboard_policy
1008-1012  fn clipboard_excluded_apps
1014-1018  fn clipboard_history_excluded_apps
1020-1025  fn clipboard_exclusion_lists
1027-1038  fn set_clipboard_exclusion_lists
1040-1045  fn clipboard_excluded_generation
1047-1052  fn has_clipboard_excluded_apps
1054-1060  fn has_clipboard_exclusion_rules
1062-1070  fn with_clipboard_excluded_app
1072-1079  fn without_clipboard_excluded_app
1081-1102  fn add_clipboard_excluded_app
1104-1112  fn remove_clipboard_excluded_app
1114-1140  fn set_clipboard_excluded_app_mode
1142-1145  fn keep_popups_paused
1147-1149  fn set_keep_popups_paused
1151-1155  fn notification_badge_all
1157-1159  fn set_notification_badge_all
1161-1173  fn remember_popups_paused
1175-1177  fn sync_wifi_only
1179-1181  fn set_sync_wifi_only
1183-1188  fn smaller_copied_photo_png
1190-1192  fn set_smaller_copied_photo_png
1194-1196  fn open_shared_files
1198-1200  fn set_open_shared_files
1202-1208  fn enter_sends
1210-1212  fn set_enter_sends
1214-1217  fn ring_sound
1219-1221  fn set_ring_sound
1223-1226  fn received_folder
1228-1231  fn set_received_folder
1233-1253  fn folder_is_writable
1255-1264  fn pick_received_folder
1266-1272  fn set_screen_edge_drop
1274-1277  fn nectar_island
1279-1281  fn set_nectar_island
1283-1287  fn nectar_island_calls
1289-1291  fn set_nectar_island_calls
1293-1298  fn menu_bar_status
1300-1302  fn set_menu_bar_status
1304-1307  fn stream_pc_audio_to_phone
1309-1313  fn set_stream_pc_audio_to_phone
1315-1317  fn share_pc_storage
1319-1321  fn set_share_pc_storage
1323-1325  fn forward_pc_notifications_to_phone
1327-1333  fn set_forward_pc_notifications_to_phone
1335-1338  fn flow_follow_clipboard
1340-1342  fn set_flow_follow_clipboard
1344-1350  fn hide_cursor_on_phone
1352-1354  fn set_hide_cursor_on_phone
1356-1364  fn set_phone_beside
1366-1367  static BESIDE_OPTIONS
1369-1372  fn beside_options_all
1374-1376  fn set_beside_options_all
1378-1391  fn set_beside_options_for
1393-1402  fn beside_options_for
1404-1407  fn beside_edge_zone
1409-1412  fn beside_dwell_ms
1414-1417  fn beside_drag_to_scroll
1419-1433  fn normalize_beside_options
1435-1438  fn away_mode
1440-1445  fn set_away_mode
1447-1447  static BATTERY_FULL_THRESHOLD
1449-1451  fn battery_full_threshold
1453-1456  fn set_battery_full_threshold
1458-1459  const UI_SCALES
1461-1463  fn default_ui_scale
1465-1467  const TEXT_SIZES
1469-1471  const ISLAND_SIZES
1473-1475  fn default_percent
1477-1480  const TEXT_RENDERINGS
1482-1484  fn default_text_rendering
1486-1489  fn normalize_text_rendering
1491-1494  const PHONE_PICTURES
1496-1498  fn default_phone_picture
1500-1503  fn normalize_phone_picture
1505-1506  const MAX_FONT_FAMILY_CHARS
1508-1517  fn normalize_font_family
1519-1521  fn default_battery_full_threshold
1523-1526  fn default_sound_buffer_ms
1528-1528  static PHONE_SOUND_BUFFER_MS
1530-1533  fn phone_sound_buffer_ms
1535-1537  fn set_phone_sound_buffer_ms
1539-1541  fn default_phone_sound_volume
1543-1543  static PHONE_SOUND_VOLUME
1545-1546  static CLEAR_PHOTO_THUMBNAILS_ON_DISCONNECT
1548-1551  fn clear_photo_thumbnails_on_disconnect
1553-1555  fn set_clear_photo_thumbnails_on_disconnect
1557-1560  fn phone_sound_volume
1562-1564  fn set_phone_sound_volume
1566-1576  fn remember_phone_sound_volume
1578-1580  fn default_battery_low_threshold
1582-1582  static BATTERY_LOW_THRESHOLD
1584-1587  fn battery_low_threshold
1589-1591  fn set_battery_low_threshold
1593-1594  static NICKNAMES
1596-1597  const MAX_PINNED_APPS
1599-1600  static PINNED_APPS
1602-1605  fn pinned_apps_all
1607-1609  fn set_pinned_apps_all
1611-1619  fn pinned_apps
1621-1633  fn set_app_pinned
1635-1635  static HOME_LAYOUTS
1637-1640  fn home_layouts_all
1642-1644  fn set_home_layouts_all
1646-1650  fn with_home_layouts
1652-1654  const MAX_RAIL_DEVICES
1656-1656  static RAIL_DEVICES
1658-1661  fn rail_devices
1663-1665  fn set_rail_devices
1667-1667  static SHELF_DEVICE
1669-1673  fn shelf_device
1675-1677  fn set_shelf_device
1679-1682  fn normalize_shelf_device
1684-1687  fn is_device_id
1689-1700  fn normalize_rail_devices
1702-1711  fn with_rail_pinned
1713-1722  fn with_rail_moved
1724-1732  fn rail_devices_among
1734-1741  fn unpin_rail_device
1743-1747  const DEFAULT_RAIL_PAGES
1749-1749  static RAIL_PAGES
1751-1755  fn rail_pages
1757-1759  fn set_rail_pages
1761-1780  fn effective_rail_pages
1782-1786  fn is_default_rail_pages
1788-1793  fn normalize_rail_pages
1795-1805  fn with_rail_page_moved
1807-1807  static KEEP_SCREEN_OFF
1809-1809  static OWN_NAME
1811-1814  fn own_name
1816-1818  fn set_own_name
1820-1823  fn keep_screen_off_phones
1825-1832  fn with_keep_screen_off
1834-1836  fn set_keep_screen_off_phones
1838-1840  fn device_nicknames
1842-1844  fn set_device_nicknames
1846-1849  fn nickname_for
1851-1859  fn set_nickname
1861-1861  static OBS
1863-1866  fn obs_settings
1868-1870  fn set_obs_settings
1872-1876  fn protect_obs_password
1878-1884  fn obs_password
1886-1892  fn folder_sync_rules
1894-1900  fn set_folder_sync_rules
1902-1904  fn folder_sync_interval_secs
1906-1910  fn set_folder_sync_interval_secs
1912-1918  fn automation_rules
1920-1927  fn set_automation_rules
1929-1932  fn pc_audio_phones
1934-1936  fn set_pc_audio_phones
1938-1940  fn window_geometry
1942-1960  fn set_window_geometry
1962-1975  struct BesideDeviceOptions
1977-1986  impl Default for BesideDeviceOptions
1988-2005  impl BesideDeviceOptions
2007-2009  fn default_offline_clipboard_retry
2011-2020  fn normalize_offline_clipboard_retry
2022-2032  fn offline_clipboard_expiry
2034-2048  struct ShelfControls
2050-2066  impl Default for ShelfControls
2068-2080  impl ShelfControls
2082-2698  struct Settings
2700-2701  const SETTINGS_LAYOUT_SIDEBAR
2702-2702  const SETTINGS_LAYOUT_ONE_PAGE
2704-2705  const COMMUNITY_PROMPT_EVERY_SECS
2706-2707  const COMMUNITY_PROMPT_TIMES
2709-2749  impl Settings
2751-2944  impl Default for Settings
2946-3208  impl Settings
3210-3229  fn create_private_file
3231-5350  mod tests
```

</details>

<details><summary><code>desktop/app/src/folder_sync.rs</code> (143 items)</summary>

```text
   7-7     use crate::i18n::tr
   8-17    use std::{
  19-19    use nectarlink_core::{ConnectionPath, DeviceId, LinkState, Node, NodeEvent}
  20-20    use serde::{Deserialize, Serialize}
  21-21    use unicode_normalization::UnicodeNormalization
  23-23    use crate::{core_host, settings}
  25-54    struct FolderSyncRule
  56-62    impl FolderSyncRule
  64-65    const MAX_IGNORE_PATTERNS
  66-67    const MAX_IGNORE_PATTERN_BYTES
  69-88    fn parse_ignore_patterns
  90-109   fn validate_ignore_patterns
 111-118   fn is_internal_sync_name
 120-148   fn collect_dot_ancestors
 150-158   struct IgnoreMatcher
 160-164   impl Default for IgnoreMatcher
 166-258   impl IgnoreMatcher
 260-267   struct IgnoredEntries
 269-283   impl IgnoredEntries
 285-285   const MODE_PHONE_TO_PC
 287-288   const TOAST_GROUP
 290-304   fn pc_folder_keeping_name
 306-334   fn show_progress
 335-335   const MODE_PC_TO_PHONE
 336-336   const MODE_TWO_WAY
 338-344   struct SyncEntry
 346-356   enum SyncAction
 358-367   impl SyncAction
 369-374   fn sync_key
 376-390   struct Synced
 392-400   enum SavedSynced
 402-411   impl From<SavedSynced> for Synced
 413-421   impl From<Synced> for SavedSynced
 423-439   impl Synced
 441-442   type Baseline
 444-448   fn trusted
 450-452   fn unverified
 454-454   type RuleBaselineMap
 456-456   static LAST_SYNCED
 458-471   fn phone_folder_path
 473-482   fn phone_storage_relative
 484-501   fn suggested_pc_folder
 503-510   fn replace_rules
 512-519   fn still_syncing
 521-527   fn baselines
 529-548   fn keyed
 550-552   fn baselines_path
 554-568   fn save_baselines
 570-591   fn conflict_file_name
 593-607   fn current_date_yyyymmdd
 609-611   fn matches_state
 613-616   fn look_alike
 618-635   fn ambiguous_keys
 637-640   fn by_key
 642-654   fn plan_removals
 656-677   fn removals_from
 679-681   const MANY_REMOVALS
 683-685   fn too_many_removals
 687-701   fn plan_two_way_removals
 703-723   fn filter_removed_actions
 725-733   fn under_skipped_symlink
 735-751   fn filter_symlink_actions
 753-762   fn filter_symlink_baseline
 764-770   fn filter_ignored_actions
 772-782   fn filter_ignored_baseline
 784-811   fn reconcile_baseline
 813-818   struct WriteWindow
 820-821   const CLOCK_SLACK_MS
 823-832   fn pushed
 834-850   fn keep_listed_phone_dates
 852-856   fn now_ms
 858-875   fn plan_two_way_sync
 877-998   fn plan_two_way_sync_with_date
1000-1001  const MAX_SUBFOLDER_DEPTH
1003-1003  const STREAM_CHUNK_SIZE
1005-1008  fn read_pc_entries
1010-1012  fn read_pc_entries_filtered
1014-1018  fn read_pc_entries_with_symlinks
1020-1030  fn read_pc_entries_with_filter
1032-1092  fn read_pc_entries_inner
1094-1151  fn resolve_inside_pc_dir
1153-1162  fn canonical_escape
1164-1218  fn ensure_parent_dirs_inside_pc_dir
1220-1230  fn safe_remove_part
1232-1244  fn hidden_by_windows
1246-1249  fn hidden_by_windows
1251-1262  fn join_phone_path
1264-1269  fn storable_here
1271-1319  fn list_phone_entries
1321-1324  fn temp_part_path
1326-1411  fn write_verified_part_file
1413-1419  struct Fetched
1421-1427  fn still_as_listed
1429-1450  fn place_pull
1452-1552  fn fetch_phone_file
1554-1559  fn hash_file
1561-1569  fn numbered
1571-1583  fn claim_free_name
1585-1596  enum Settled
1598-1601  fn file_state
1603-1613  fn settle_conflict
1615-1652  fn settle_conflict_hashing
1654-1669  fn keep_both
1671-1680  fn keep_phone_date
1682-1688  fn link_allows_sync
1690-1697  fn sync_allowed
1699-1715  struct SyncReport
1717-1718  type FileStates
1720-1724  struct Backoff
1726-1730  struct Failed
1732-1732  const RETRY_FIRST
1733-1733  const RETRY_MOST
1735-1762  impl Backoff
1764-1767  fn backoff
1769-1775  fn mtime_ms
1777-1783  struct Copied
1785-1884  fn copy
1886-1899  fn note_ambiguous
1901-2100  fn sync_rule_pass
2102-2183  fn sync_now
2185-2212  fn trigger_sync_now
2214-2214  static POLLER_WAKE
2215-2216  static RUN_NOW
2217-2218  static HURRY
2219-2220  static INTERVAL_CHANGED
2222-2223  const DEFAULT_INTERVAL_SECS
2224-2225  const INTERVAL_CHOICES_SECS
2226-2230  const POLL_SLOWEST
2232-2236  fn sane_interval_secs
2238-2240  fn poll_base
2242-2246  fn wake_poller
2248-2253  fn hurry_poller
2255-2259  fn on_interval_changed
2261-2268  fn poll_wait
2270-2274  fn local_check_interval
2276-2279  fn found_work
2281-2286  fn local_fingerprint
2288-2298  fn fingerprint_of
2300-2302  fn local_fingerprint_now
2304-2316  fn rule_covers
2318-2339  fn on_event
2341-2419  fn start_poller
2421-4206  mod tests
```

</details>

<details><summary><code>desktop/app/src/messages.rs</code> (157 items)</summary>

```text
   8-8     use crate::i18n::tr
   9-17    use std::{
  19-22    use nectarlink_core::{
  23-23    use serde_json::{Value, json}
  25-28    use crate::{
  30-31    const THREADS
  32-33    const UNREAD_LOOKBACK
  34-34    const PAGE
  36-37    const MAX_ATTACHMENT_BYTES
  39-54    enum Status
  56-77    impl Status
  79-90    struct StagedAttachment
  92-143   struct State
 145-147   static DRAFTS
 149-158   fn save_draft
 160-168   fn draft
 170-182   fn shown_chat_messages
 184-188   fn set_chat_messages
 190-214   impl State
 216-217   static MARK_READ_ON_PHONE
 219-221   static ON_SCREEN
 223-229   fn set_on_screen
 231-234   static MARKED
 236-247   fn set_mark_read_on_phone
 249-251   static SHOW_CHAT_APPS
 253-255   fn show_chat_apps
 257-262   fn chat_app_visible
 264-297   fn set_show_chat_apps
 299-301   fn has_visible_chats
 303-318   fn mark_open_read
 320-362   fn ask_phone_mark_read
 364-371   fn forget_marked
 373-374   const RECENT_CONVERSATIONS
 376-376   static STATE
 378-380   fn state
 382-384   fn changed
 386-406   fn release_idle_resources
 408-410   fn files_dir
 412-414   fn is_message_cache_file
 416-442   fn clear_cache
 444-447   fn seen_file
 449-451   fn load_seen
 453-457   fn seen_for
 459-462   fn open_thread_of
 464-471   fn note_seen
 473-479   fn save_seen
 481-490   fn remember_recent
 492-512   fn cache_stats
 516-558   struct View
 560-570   fn shown_filter
 572-733   fn view
 735-742   fn choose_sim
 744-761   fn title_of
 763-773   fn mark_thread
 775-805   fn thread_json
 807-826   fn chat_thread_json
 828-830   fn now_ms
 832-844   fn sender_of
 846-850   fn one_time_code
 852-885   fn message_json
 887-905   fn chat_message_json
 909-923   fn set_app_filter
 925-934   fn thread_date
 936-941   fn close_if_open
 943-949   fn managed
 951-960   fn is_shown
 962-965   fn filter_matches_sms
 967-970   fn filter_matches_chat
 972-979   enum ReadScope
 981-992   struct MarkedAllRead
 994-1034  fn mark_read_in_state
1036-1041  fn mark_all_read
1043-1051  fn mark_threads_read
1053-1082  fn mark_read
1084-1098  fn mark_threads_unread
1100-1122  fn mark_messages_unread
1124-1164  fn mark_unread_on_phone
1166-1179  fn archive_threads
1181-1192  fn unarchive_threads
1194-1231  fn delete_threads
1233-1253  fn delete_problem
1255-1261  enum PhoneDelete
1263-1307  fn delete_on_phone
1309-1371  fn delete_messages
1373-1384  impl State
1386-1397  fn open_device
1399-1425  fn chat_threads_of
1427-1432  fn unread_after
1434-1454  fn drop_cleared_unread
1456-1497  fn load_chat_threads
1499-1574  fn load_threads
1576-1597  fn save_photos
1599-1640  fn save_chat_assets
1642-1692  fn open_thread
1694-1713  fn start_chat
1715-1744  fn select_chat
1746-1752  struct LinkBody
1754-1754  static LINK_BODY
1756-1769  fn link_phone
1771-1781  fn pick_link_phone
1783-1830  fn start_from_link
1832-1846  fn release_link_body
1848-1855  fn take_compose_body
1857-1891  fn palette_recipients
1893-1901  fn open_thread_from_palette
1903-1916  fn load_older
1918-2001  fn load_messages
2003-2046  fn fetch_pictures
2050-2063  fn cached_picture
2065-2068  fn picture_mime
2070-2081  fn picture_save_suggestion
2083-2087  fn copy_picture
2089-2097  fn save_picture
2099-2113  fn share_picture
2117-2127  fn format_attachment_size
2129-2158  fn url_to_path
2160-2165  fn is_drive_path
2167-2200  fn detect_or_convert_attachment
2202-2242  fn attachment_bytes
2244-2262  fn shrink_to_fit
2264-2275  fn attach_file
2277-2282  fn prepare_attachment
2284-2319  fn prepare_from
2321-2333  impl State
2335-2339  fn read_attachment
2341-2368  fn load_attachment
2370-2373  fn stage_error
2375-2395  fn is_attachable_name
2397-2421  fn paste_clipboard_image
2423-2429  fn clear_attachment
2431-2447  fn send_problem
2449-2458  fn chat_reply_problem
2460-2488  fn send
2490-2540  fn send_chat_reply
2542-2645  fn send_to
2647-2648  const SENT_MATCH_MS
2650-2665  fn unlisted_local
2667-2674  struct Unsent
2676-2686  fn reload_after_send
2688-2698  const SMS_APPS
2700-2710  struct TextNotification
2712-2719  struct OpenFor
2721-2721  static NOTIFICATION
2723-2742  fn open_from_notification
2744-2747  fn messages_available
2749-2752  fn sms_available
2754-2771  fn open_notification_thread
2773-2790  fn thread_for_notification
2792-2805  fn message_for_notification
2807-2808  static PENDING_OPEN
2810-2814  fn digits
2816-2823  fn digit_set
2825-2831  fn reload
2833-2860  fn close_thread
2862-2930  fn on_event
2932-2947  fn open_pending
2949-3711  mod tests
```

</details>

<details><summary><code>desktop/app/src/photos.rs</code> (159 items)</summary>

```text
  10-10    use crate::i18n::tr
  11-16    use std::{
  18-21    use nectarlink_core::{
  22-22    use serde_json::{Value, json}
  24-30    use crate::{
  32-33    const TOAST_GROUP
  34-34    const ACTION_SAVE
  35-35    const ACTION_COPY
  37-38    const PAGE
  39-39    const THUMB_BATCH
  40-40    const MAX_THUMB_IN_FLIGHT
  41-41    const GALLERY_SELECTION_LIMIT
  43-67    enum Intent
  69-82    struct State
  84-91    enum Ended
  93-100   impl Ended
 102-102   static STATE
 103-103   const KEEP_FINISHED
 104-106   const KEEP_PRIVATE
 108-110   fn state
 112-190   fn on_event
 192-198   fn is_private
 200-205   fn handles
 207-233   fn show
 235-250   fn save_preview
 252-254   fn fingerprint
 256-259   fn fingerprint_bytes
 261-285   fn on_toast
 287-290   fn attach_requested
 292-296   fn drag_requested
 298-343   fn asked
 345-371   fn finished
 373-490   fn deliver
 492-600   fn complete_gallery_batch
 602-617   fn continue_gallery_save
 619-623   fn already_in_folder
 625-627   fn sync_photo
 629-638   fn save_for_move
 640-650   fn move_or_copy
 652-656   fn copy_into_place
 658-682   fn free_path
 684-732   fn copy_file_to_clipboard
 736-743   enum CellKind
 745-752   impl CellKind
 754-770   struct ItemRow
 772-783   enum Rows
 785-800   struct View
 802-839   struct GalleryState
 841-845   impl GalleryState
 847-847   static GALLERY
 849-851   fn gallery_state
 853-855   fn gallery_changed
 857-883   fn release_idle_resources
 885-887   fn photos_cache_root
 889-891   fn photos_drag_dir
 893-895   fn thumbs_dir
 897-899   const THUMBS_BUDGET
 900-900   const FULL_BUDGET
 902-903   const MAX_PHOTO_CACHE_AGE_SECS
 904-904   const MAX_PHOTO_CACHE_FILES
 906-918   fn collect_cache_files
 920-974   fn prune_cache
 976-991   fn clear_cache_at
 993-1009  fn clear_cache
1011-1029  fn reset_gallery_for_offline
1031-1050  fn clear_device_disk_cache_at
1052-1072  fn clear_device_cache
1074-1100  fn clear_offline_devices_cache
1102-1122  fn cache_stats
1124-1126  fn thumb_path
1128-1142  fn write_thumb
1144-1165  fn populate_disk_thumbs
1167-1171  fn view
1173-1233  fn view_since
1235-1244  fn full_url_of
1246-1250  enum Cell
1252-1287  impl Cell<'_>
1289-1289  const DAY_MS
1291-1334  fn cells
1336-1342  fn set_columns
1344-1360  fn item_row
1362-1379  fn row_differs
1381-1384  fn should_skip_reload
1386-1424  fn open_device
1426-1444  fn select_album
1446-1449  fn reload
1451-1454  fn reload_quiet
1456-1468  fn load_older
1470-1498  fn load_albums
1500-1554  fn load_items
1556-1559  fn need_thumb
1561-1563  fn need_album_thumb
1565-1602  fn enqueue_thumb
1604-1613  fn drop_thumb
1615-1628  fn take_thumb_worker_slot
1630-1634  fn spawn_thumb_workers
1636-1645  fn drain_thumb_batch
1647-1714  fn pump_thumbs
1716-1718  fn should_skip_disk_thumb_write
1720-1755  fn save_thumb_batch
1757-1801  fn ensure_full
1803-1803  static IMAGE_FORMATS
1805-1815  fn image_formats
1817-1820  fn known_formats
1822-1829  fn extension_of
1831-1835  fn can_show
1837-1846  enum ViewedAs
1848-1859  fn viewed_as
1861-1917  fn ensure_shown
1919-1924  enum OpenAction
1926-1944  fn prepare_open
1946-1953  fn clear_open_busy
1955-1983  fn open_item
1985-2097  fn open_latest_photo
2099-2106  struct GalleryClipboard
2108-2115  struct ClipboardTransfer
2117-2124  impl ClipboardTransfer
2126-2129  fn copy_items
2131-2137  fn copy_rotated
2139-2164  fn copy_items_with_rotation
2166-2178  fn fetch_clipboard_batch
2180-2210  fn complete_clipboard_batch
2212-2273  fn stage_clipboard_files
2275-2294  fn publish_clipboard
2296-2300  fn copy_item
2302-2305  fn copy_rotated
2307-2342  fn copy_item_with_rotation
2344-2349  fn set_save_folder
2351-2378  fn delete_items
2380-2388  fn remove_trashed_from_gallery
2390-2393  fn save_items
2395-2403  fn save_rotated
2405-2426  fn move_items
2428-2438  struct GalleryDownload
2440-2488  impl GalleryDownload
2490-2531  fn download_items
2533-2551  fn request_gallery_batch
2553-2571  fn stop_gallery_download
2573-2583  fn finish_gallery_download
2585-2593  fn dismiss_finished_download
2595-2600  fn dismiss_download
2602-2609  fn show_downloaded_files
2611-2664  fn trash_after_save
2666-2675  fn finish_clipboard_copy
2677-2729  fn share_items
2731-2735  fn share_dir
2737-2739  fn clear_shared_files
2741-2743  fn file_name_of
2745-2768  fn stage_for_share
2770-2781  fn share_ready
2783-2786  fn take_share_ready
2788-2790  fn show_share_failed
2792-2798  fn show_photo_error
2800-2814  fn safe_file_name
2816-2825  fn sanitize_drag_filename
2827-2902  fn stage_for_drag_in
2904-2913  fn cached_full
2915-2921  fn stage_for_drag
2923-3681  mod tests
```

</details>

<details><summary><code>desktop/app/src/phone_files.rs</code> (142 items)</summary>

```text
  26-35    use std::{
  37-37    use nectarlink_core::{DeviceId, Error, LinkState, Node, NodeEvent, StorageEntry}
  38-38    use serde_json::{Value, json}
  40-47    use crate::{
  49-49    const STREAM_CHUNK
  50-51    const LARGEST_TO_OPEN
  52-53    const MOST_FILES
  54-55    const DEEPEST
  56-57    const PROGRESS_EVERY
  58-60    const KEEP_DRAGGED
  61-63    const DRAG_SPACE_MARGIN
  64-66    const SYSTEM_FOLDERS
  67-68    const PLACES
  69-74    const MEDIA
  75-79    const THUMB_EXTENSIONS
  80-122   const RUNS_CODE
 126-137   enum Kind
 139-152   impl Kind
 154-161   fn extension
 163-180   fn kind_of
 182-185   fn is_media
 187-190   fn is_thumbnailable
 192-195   fn runs_code
 197-210   fn size_text
 214-221   enum SortKey
 223-247   impl SortKey
 249-258   struct Options
 260-270   impl Options
 272-307   fn natural_cmp
 309-323   fn compare
 325-331   fn is_hidden
 333-336   fn matches_query
 338-351   fn shown_entries
 353-367   fn row
 369-378   fn places
 382-390   enum NameProblem
 392-412   fn check_name
 414-435   fn free_name
 437-440   fn local_name
 444-446   const ROOT_NAMES
 448-463   fn typed_path
 465-482   fn storage_root_len
 484-487   fn shown_path
 491-501   struct Folder
 503-515   enum JobKind
 517-530   impl JobKind
 532-544   struct Job
 546-554   struct Dragged
 556-598   struct State
 600-708   impl State
 710-710   static STATE
 712-714   fn state
 716-719   static DRAGGING
 720-720   static MISSED
 722-728   fn changed
 730-736   fn set_dragging
 738-740   fn show_message
 742-772   struct View
 774-813   fn view
 815-819   fn is_online
 821-831   fn why
 835-872   fn open
 874-883   fn hide
 885-888   fn open_folder
 890-893   fn refresh
 895-898   fn reload
 900-911   fn list
 913-950   fn begin_listing
 952-1002  fn go_to_path
1004-1010  fn clear_path_problem
1012-1063  fn listed
1065-1074  fn set_sort
1076-1089  fn set_query
1091-1097  fn set_show_hidden
1099-1185  fn on_event
1189-1192  fn thumb_for
1194-1227  fn need_thumb
1229-1243  fn request_thumb
1245-1290  fn check_thumb
1292-1301  fn drop_thumb
1303-1321  fn clear_thumbnails
1323-1328  fn cancel_active_thumbs
1330-1353  fn retry_wanted_thumbs
1355-1381  fn thumb_arrived
1385-1391  enum Failed
1393-1397  impl From<Error> for Failed
1399-1403  impl From<std::io::Error> for Failed
1405-1408  fn lost
1410-1419  fn begin
1421-1429  fn set_totals
1431-1435  fn advance
1437-1441  fn finish
1443-1450  fn stop
1452-1457  fn stopped
1459-1508  fn read_to_file
1510-1552  fn ensure_dir_under
1554-1583  fn open_exclusive_dest
1587-1590  fn open_dir
1592-1654  fn open_file
1656-1663  fn clean_up
1667-1670  fn drag_dir
1672-1675  fn drag_root_at
1677-1681  fn drag_folder_name
1683-1695  fn sweep_dragged
1697-1704  fn sweep_later
1706-1710  fn has_room
1712-1716  fn present
1718-1725  enum Staged
1727-1749  fn stage_drag
1751-1754  fn drag_copies
1756-1816  fn prepare_drag
1818-1835  fn drag_message
1839-1845  struct Download
1847-1857  struct DownloadPlan
1859-1871  fn reserve
1873-1917  fn plan_download
1919-1943  fn save_items
1945-1953  struct SaveReport
1955-1979  impl SaveReport
1981-1993  fn save
1995-2024  fn download_planned
2028-2034  struct Upload
2036-2043  struct UploadPlan
2045-2077  fn plan_upload
2079-2111  fn walk_local
2113-2160  fn upload
2162-2199  fn send
2203-2209  fn name_problem
2211-2242  fn rename
2244-2248  fn new_folder_name
2250-2275  fn new_folder
2279-2300  fn plan_move
2302-2311  struct MoveReport
2313-2327  impl MoveReport
2329-2376  fn move_items
2380-2390  struct DeleteReport
2392-2413  impl DeleteReport
2415-2423  fn delete_items
2425-2437  fn delete_untrashable
2439-2443  fn keep_untrashable
2445-2507  fn run_delete
2509-3116  mod tests
```

</details>

<details><summary><code>desktop/app/src/updater.rs</code> (173 items)</summary>

```text
  34-34    use crate::i18n::tr
  35-36    use std::os::windows::process::CommandExt
  37-45    use std::{
  47-47    use sha2::{Digest, Sha256}
  49-55    use crate::{
  57-57    const FIRST_CHECK
  58-60    const NIGHTLY_EVERY
  61-61    const STABLE_EVERY
  62-64    const MIN_BETWEEN
  65-67    const MAX_INSTALLER
  68-69    const SERVICE_DIR_PREFIX
  70-73    const ELEVATED_WAIT
  74-75    const TOAST_GROUP
  76-76    const ACTION_UPDATE
  77-77    const AVAILABLE_TOAST_KEY
  79-92    struct Update
  94-103   impl Update
 105-106   const TASK
 107-108   const SERVICE_ARG
 109-111   const ELEVATED_ARG
 112-113   const QUIET_FOR
 114-115   const LOOK_FOR_QUIET
 116-117   const CREATE_NO_WINDOW
 118-119   const DETACHED_PROCESS
 121-121   static AUTO
 122-122   static AUTO_INSTALL
 123-123   static CHECKING
 124-126   static LAST_CHECKED
 127-127   const LAST_CHECKED_FILE
 128-129   static CHANNEL_REVISION
 131-133   fn revision
 135-138   fn eligible
 140-140   static FOUND
 141-142   static CHANNEL
 143-144   static SOON
 146-148   fn found
 150-153   fn available
 155-162   fn channel
 164-178   fn set_channel
 180-185   fn task_installs
 187-190   fn machine_channel
 192-196   fn service_channel_file
 198-211   fn write_service_channel
 213-214   fn write_service_channel
 216-222   fn read_service_channel
 224-230   fn legacy_auto_file
 232-244   struct MachineAuto
 246-263   impl MachineAuto
 265-273   fn machine_auto
 275-280   fn machine_auto
 282-285   fn task_may_install
 287-309   fn write_machine_auto
 311-312   fn write_machine_auto
 314-322   fn parse_service_auto
 324-337   fn read_small_file
 339-342   fn is_regular_file
 344-347   fn read_service_channel
 349-354   fn check_soon
 356-363   fn wait_for_soon
 365-368   fn check_every
 370-376   fn check_every_for
 378-380   fn set_auto
 382-385   fn set_auto_install
 387-394   fn set_machine_auto
 396-410   fn can_update
 412-418   fn can_update_known
 420-424   fn installed_copy
 426-435   fn external_update_note
 437-442   fn can_install_unattended
 444-507   fn start
 509-548   fn check_now
 550-562   fn last_checked
 564-571   fn mark_checked
 573-589   fn announce
 591-594   fn latest
 596-630   fn latest_for
 632-640   fn notes_url
 642-646   fn feed_update
 648-664   fn feed_update_for
 666-669   fn is_link
 671-678   fn is_old_installer
 680-688   fn is_installer_name
 690-694   fn install_suffixes
 696-699   fn install_suffixes
 701-704   fn install_suffixes
 706-708   const INSTALLER_SUFFIX
 710-716   const APPIMAGE_SUFFIXES
 718-719   const DEB_SUFFIXES
 721-723   const TARBALL_SUFFIXES
 725-727   const RPM_SUFFIXES
 729-741   enum LinuxInstallKind
 743-782   fn classify_linux_install
 784-789   struct FoundOnce
 791-807   impl <T: Copy> FoundOnce<T>
 809-812   static LINUX_INSTALL_KIND
 814-817   fn linux_install_kind
 819-832   fn detect_linux_install_kind
 834-846   fn pacman_owns
 848-858   fn rpm_installed
 860-869   fn linux_suffixes
 871-871   use crate::version::is_newer
 873-894   fn quiet
 896-907   fn task_registered
 909-912   fn task_registered
 914-932   fn refresh_before_install
 934-948   fn prepare_install
 950-979   fn install
 981-987   enum StageError
 989-1006  impl StageError
1008-1016  impl std::fmt::Display for StageError
1018-1029  fn staging_dir
1031-1036  fn current_euid
1038-1044  fn is_private_dir
1046-1059  fn ensure_private_temp_parent
1061-1094  fn prepare_unix_staging_dir
1096-1099  fn existing_staging_dir
1101-1110  fn existing_staging_dir
1112-1121  fn staging_dir
1123-1125  fn sha256_file
1127-1138  fn sha256_read
1140-1185  fn stage
1187-1206  fn install_with_task
1208-1212  fn relaunch_version_allowed
1214-1217  fn install_with_task
1219-1236  fn spawn_relauncher
1238-1256  fn hidden_powershell
1258-1278  fn spawn_relauncher
1280-1306  fn relauncher_script
1308-1334  fn run_service
1336-1347  fn run_elevated
1349-1364  enum ServiceExit
1366-1395  impl ServiceExit
1397-1495  fn install_latest
1497-1503  fn service_accepts
1505-1529  fn service_accepts_for
1531-1535  fn unix_seconds_now
1537-1552  fn remove_old_service_dirs
1554-1558  fn made_by_service
1560-1564  fn made_by_service
1566-1573  fn new_service_dir_name
1575-1584  fn service_parents
1586-1609  fn service_dir
1611-1619  fn service_dir
1621-1627  struct Verified
1629-1641  fn open_held
1643-1647  fn open_held
1649-1661  fn open_staged
1663-1666  fn open_staged
1668-1672  fn is_plain_file
1674-1678  fn installer_limit
1680-1684  fn installer_size_fits
1686-1713  fn copy_installer
1715-1726  fn open_checked
1728-1759  fn download_verified
1761-1790  fn install_with_prompt
1792-1805  const PRIVILEGED_DEB_INSTALL_SCRIPT
1807-1813  const RPM_INSTALL_COMMAND
1815-1828  const PRIVILEGED_RPM_INSTALL_SCRIPT
1830-1841  const PRIVILEGED_TAR_INSTALL_SCRIPT
1843-1853  fn installed_exe
1855-1863  fn strip_deleted
1865-1871  fn relaunch_after_install
1873-1999  fn install_with_prompt
2001-2004  fn install_with_prompt
2006-2007  const UPDATED_ARG
2009-2011  const LAST_VERSION_FILE
2013-2025  fn note_running_version
2027-2032  fn release_line
2034-2037  fn new_release_line
2039-2051  fn announce_update
2053-2062  fn announce_update_failed
2064-2087  fn after_start
2089-2816  mod tests
```

</details>

<details><summary><code>desktop/app/src/webcam.rs</code> (137 items)</summary>

```text
  16-24    use std::{
  26-27    use nectarlink_core::WebcamPicture
  28-31    use nectarlink_core::{
  32-33    use nectarlink_vcam::DEFAULT_MAPPING_NAME
  34-35    use nectarlink_vcam::channel::CameraChannel
  36-38    use nectarlink_vcam::{
  40-51    use crate::{
  53-54    const PREVIEW_STREAM
  56-57    const BACKLOG
  59-67    enum Source
  69-76    struct SourceSupport
  78-126   impl Source
 128-146   enum Phase
 148-174   struct State
 176-186   fn replace_camera
 188-192   fn camera_channel
 194-194   static STATE
 195-195   static MIRROR
 196-197   static TORCH
 198-198   static CAMERA_FRONT
 199-199   static HEIGHT
 200-202   static UHD
 203-203   static PREVIEW_ACTIVE
 204-206   static MIRROR_TAP_ACTIVE
 207-207   static NEXT_LOCAL_GEN
 209-209   struct PreviewRequests
 210-210   const HOME_PREVIEW
 211-211   const SETTINGS_PREVIEW
 212-213   const WINDOW_PREVIEW
 214-228   impl PreviewRequests
 229-229   static PREVIEW_DEMAND
 231-233   fn state
 235-242   fn taps_mirror
 244-246   fn sync_mirror_tap
 248-254   fn normalize_height
 256-264   fn resolution_of
 266-278   fn follow_stream
 280-288   fn dimensions
 290-293   fn current_target_dims
 295-302   fn resolution
 304-315   fn set_resolution
 317-352   fn init
 354-371   fn shutdown
 373-377   fn save_settings
 379-408   fn selected_phone
 410-415   fn set_selected_phone
 417-426   fn phone_screen_supported_for
 428-430   fn phone_screen_supported
 432-434   fn video_file_supported
 436-438   fn pc_window_supported
 440-446   fn source_support
 448-451   fn source
 453-456   fn effective_source
 458-464   fn active_source
 466-493   fn set_source
 495-497   fn video_file
 499-504   fn video_file_name
 506-531   fn set_video_file
 533-535   fn pc_window_id
 537-539   fn pc_window_title
 541-544   fn pc_windows_json
 546-561   fn take_window_list
 563-577   fn refresh_pc_windows
 579-611   fn set_pc_window
 613-620   fn can_start
 622-624   fn height
 626-630   fn uhd
 632-645   fn set_height
 647-649   fn camera
 651-664   fn set_camera
 666-668   fn mirror
 670-677   fn set_mirror
 679-681   fn torch
 683-690   fn set_torch
 692-706   fn torch_on_start
 708-710   fn phase
 712-714   fn addon_registered
 716-718   fn addon_busy
 720-731   fn addon_needs_program_files
 733-744   fn addon_needs_signed_app
 746-756   fn addon_needs_approval
 758-762   fn open_approval_settings
 764-769   fn previous_camera_file
 771-779   fn camera_was_updated
 781-799   fn addon_status
 801-845   fn setup_addon
 847-871   fn remove_addon
 873-885   fn settle_registration
 887-890   fn phone_name_for
 892-914   fn join_camera_mapping
 916-926   fn mapping
 928-935   fn idle_mapping
 937-970   fn refresh_idle_frame
 972-982   fn set_preview_visible
 984-995   fn set_preview_demand
 997-1012  fn release_idle_resources
1014-1023  fn current_webcam_start
1025-1050  fn current_phone_screen_start
1052-1065  fn reconfigure_active_stream
1067-1072  macro thread_local!
1074-1080  fn publish_bgrx_frame
1082-1124  fn publish_bgrx_frame_with
1126-1132  enum RemoteStop
1134-1141  impl RemoteStop
1143-1163  fn take_active
1165-1170  fn spawn_remote_stop
1172-1217  fn start
1219-1262  fn start_phone_camera
1264-1352  fn start_phone_screen
1354-1355  type FrameSink
1357-1424  fn start_local_worker
1426-1444  fn start_video_file
1446-1462  fn start_pc_window
1464-1473  fn stop
1475-1489  fn yield_to_camera
1491-1615  fn on_event
1617-1632  fn wants_mirror_frames
1634-1658  fn feed_mirror_frame
1660-1684  fn release_screen
1686-1713  fn on_mirror_stream_ended
1715-1728  fn mirror_sink
1730-1733  fn sink
1735-1739  enum Item
1741-1744  struct Video
1746-1749  struct Sink
1751-1762  impl Sink
1764-1767  struct PhoneScreenSink
1769-1780  impl PhoneScreenSink
1782-1795  impl Video
1797-1853  impl WebcamSink for Sink
1855-1916  impl MirrorSink for PhoneScreenSink
1918-1930  fn mirror_bgrx_in_place
1932-1933  static HEVC_SUPPORTED
1935-1938  fn supports_hevc
1940-1947  fn probe_hevc
1949-2199  fn decode
2201-2463  mod tests
```

</details>

<details><summary><code>desktop/app/src/state.rs</code> (38 items)</summary>

```text
   6-11    use std::{
  13-17    use nectarlink_core::{
  19-21    struct Changes
  23-99    impl Changes
 101-106   impl std::ops::BitOr for Changes
 108-112   impl std::ops::BitOrAssign for Changes
 114-120   enum CoreStatus
 122-136   struct DeviceView
 138-158   impl DeviceView
 160-173   impl From<PairedDevice> for DeviceView
 175-184   struct PlayerView
 186-217   enum PairingView
 219-225   struct NotificationView
 227-238   enum AppRule
 240-248   struct HistoryEntry
 250-252   static HISTORY_DAYS
 253-254   const HISTORY_DAY_CHOICES
 255-256   const HISTORY_PER_DAY
 257-258   const MAX_HISTORY_EVER
 260-263   fn valid_history_days
 265-268   fn set_history_days
 270-272   fn history_days
 274-278   fn history_ms
 280-282   fn days_ms
 284-287   fn max_history_for
 289-295   struct SentReply
 297-305   struct TransferView
 307-309   fn unix_ms
 311-312   const MAX_FINISHED_TRANSFERS
 314-315   const MAX_NOTIFICATIONS
 317-393   struct AppState
 395-1334  impl AppState
1336-1341  struct Listener
1343-1348  struct Hub
1350-1354  impl std::fmt::Debug for Hub
1356-1358  fn lock
1360-1392  impl Hub
1394-2404  mod tests
```

</details>

<details><summary><code>desktop/app/src/home_layout.rs</code> (49 items)</summary>

```text
  22-25    use std::{
  27-27    use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap}
  28-28    use serde_json::{Map, Value}
  30-32    const VERSION
  33-34    const MAX_LANES
  35-36    const LANE_MIN_WIDTH
  37-38    const GUTTER
  39-40    const UNDO_STEPS
  41-42    const GRID_COLUMNS
  43-44    const CARD_MIN_WIDTH
  45-46    const DEFAULT_PHONE
  47-48    const CORRUPT_KEY
  50-58    enum Size
  60-77    impl Size
  79-116   struct Card
 118-120   fn is_false
 122-124   fn is_zero
 126-142   impl Card
 144-159   struct HomeLayout
 161-178   struct CardSpec
 180-182   fn yes
 184-208   impl CardSpec
 210-215   struct Catalog
 217-317   impl Catalog
 319-323   fn phone_catalog
 325-328   fn default_weights
 330-347   fn normalize
 349-355   fn lanes_that_fit
 357-361   fn lanes_for_width
 363-366   fn effective_lane
 368-376   enum Dir
 378-439   enum Op
 441-448   enum Band
 450-458   struct Rect
 460-466   struct Placement
 468-996   impl HomeLayout
 998-1007  fn read_weights
1009-1060  fn read_card
1062-1072  struct History
1074-1128  impl History
1130-1136  struct HomeLayouts
1138-1207  impl HomeLayouts
1209-1221  impl Serialize for HomeLayouts
1223-1230  impl <'de> Deserialize<'de> for HomeLayouts
1232-1235  fn to_json
1237-1241  fn from_json
1243-1246  fn op_from_json
1248-1259  fn catalog_json
1261-2299  mod tests
```

</details>

<details><summary><code>desktop/app/src/command_palette.rs</code> (36 items)</summary>

```text
  12-12    use crate::i18n::tr
  13-13    use std::{collections::HashSet, path::PathBuf, sync::Mutex, time::Instant}
  15-15    use nectarlink_core::{ClipboardItemKind, DeviceId, LinkState, PhoneToggleValue, TimelineKind}
  16-16    use serde_json::{Value, json}
  18-24    use crate::{
  26-27    const MAX_RESULTS
  29-55    enum PaletteUiAction
  57-68    struct PaletteCandidate
  70-82    impl PaletteCandidate
  84-91    struct PaletteState
  93-99    static STATE
 101-103   fn with_state
 105-109   fn set_preferred_device
 111-127   fn open
 129-143   fn close
 145-148   fn is_open
 150-161   fn mark_shown
 163-166   fn last_open_ms
 168-178   fn search
 180-182   fn serialize_results
 184-410   fn execute
 412-414   fn device_index_of
 416-425   fn ring_device_from_palette
 427-440   fn open_voice_recordings
 442-531   fn execute_phone_toggle
 533-1315  fn build_candidates
1317-1358  fn clipboard_number_candidates
1360-1374  fn quit_candidate
1376-1377  const CLIPBOARD_BOOST
1379-1408  fn filter_and_rank
1410-1457  fn synthesize_direct_command
1459-1516  fn score_candidate
1518-1520  const PINYIN_TOKEN_SCORE
1522-1542  fn token_score
1544-1596  fn fuzzy_subsequence_score
1598-1879  mod tests
```

</details>

<details><summary><code>desktop/app/src/win/unlock.rs</code> (87 items)</summary>

```text
  15-22    use std::{
  24-27    use nectarlink_core::{
  28-74    use windows::{
  75-75    use wire::CLSID_TEXT
  77-80    mod wire
  82-85    mod system_seal
  87-89    const PUBLIC_KEY_VALUE
  90-91    const EVENT_LOG_KEY
  92-93    const EVENT_LOG_TYPES_SUPPORTED
  95-95    const REGISTER_ARG
  96-96    const UNREGISTER_ARG
  98-110   enum SetupFailure
 112-137   impl SetupFailure
 139-144   struct SetupError
 146-150   impl SetupError
 152-156   impl std::fmt::Display for SetupError
 158-158   const CLASSES
 159-159   const PROVIDERS
 160-161   const SESSION_LOCKED
 162-163   const SESSION_UNLOCKED
 165-167   fn dll_path
 169-184   fn protected
 186-191   fn installed_in_program_files
 193-214   fn reg_string
 216-227   fn is_registered
 229-233   fn machine_public_key
 235-237   fn to_hex
 239-244   fn from_hex
 246-258   trait KeyStore
 260-308   fn provision_machine_key
 310-440   fn machine_key_public
 442-472   fn read_key_dacl
 474-496   fn set_key_dacl
 498-521   fn only_system_and_admins
 523-545   fn delete_machine_key
 547-581   fn register_hklm
 583-632   fn register_event_source
 634-635   static PHONE_REQUEST
 637-639   fn phone_request_ready
 641-660   fn request_from_phone
 662-680   fn from_phone_check
 682-692   fn requested_phone
 694-709   fn unregister_hklm
 713-737   fn current_user_sid
 739-745   fn user_name
 747-753   fn current_user_name
 755-760   enum LogonOutcome
 762-767   enum PasswordVerdict
 769-783   fn password_verdict
 785-826   fn password_ok
 830-835   fn this_session
 837-844   enum SessionState
 846-884   fn session_info
 886-900   fn session_string
 902-910   fn session_account
 912-916   fn same_account
 918-920   fn session_locked
 922-930   fn this_session_lock_state
 932-936   fn this_session_locked
 938-962   fn is_logonui
 964-997   fn client_is_system
 999-1020  fn process_name
1022-1022  static SERVING
1024-1029  static UNLOCKED_SINCE_START
1031-1079  fn watch_first_unlock
1081-1090  fn same_logon_as_before
1092-1104  fn unlocked
1106-1110  const LOGON_MARKER
1112-1116  fn should_record
1118-1122  fn marker_text
1124-1128  fn marker_accepted
1130-1133  fn read_marker
1135-1171  fn write_volatile
1173-1198  fn create_key
1200-1203  fn close_key
1205-1222  fn serve
1224-1224  struct Pipe
1226-1231  impl Drop for Pipe
1233-1321  fn run_pipe
1323-1385  fn serve_one
1387-1427  fn forget_rejected
1429-1464  fn answer
1468-1481  enum Enrolled
1483-1535  fn enroll
1537-1541  fn enrolled_with_any
1543-1547  fn enrolled_with
1549-1866  mod tests
```

</details>

<details><summary><code>desktop/app/src/pointer_flow.rs</code> (65 items)</summary>

```text
  17-17    use std::collections::VecDeque
  19-19    use nectarlink_core::{PointerAt, PointerEdge, PointerMove, PointerScreen}
  21-26    enum Side
  28-44    impl Side
  46-54    enum ZonePosition
  56-74    impl ZonePosition
  76-77    const DEFAULT_ZONE_HEIGHT
  78-78    const MIN_ZONE_HEIGHT
  79-79    const MAX_ZONE_HEIGHT
  81-87    struct EdgeZone
  89-93    impl Default for EdgeZone
  95-132   impl EdgeZone
 134-142   struct Bounds
 144-146   const PUSHES
 147-149   const INSTANT_PUSHES
 150-151   const PUSH_DRIFT
 152-154   const REARM
 155-157   const MAX_PUSH_GAP_MS
 158-159   const DEFAULT_DWELL_MS
 160-161   const MAX_DWELL_MS
 162-164   const INSTANT_MIN_DWELL_MS
 165-167   const INSTANT_APPROACH_SPEED_PX_S
 168-170   const INSTANT_APPROACH_WINDOW_MS
 172-182   struct EdgeWatch
 184-307   impl EdgeWatch
 309-313   fn fraction
 315-319   fn at_fraction
 321-331   fn return_point
 333-346   fn hides_cursor
 348-350   const RETURN_GUARD_MS
 352-367   fn held_move
 369-377   fn queued_edge_move
 379-401   fn merge_move
 403-415   struct Step
 417-418   const CHECK_COUNTS
 420-422   const STUCK_COUNTS
 424-427   const ANDROID_SLOW
 428-431   const ANDROID_FAST
 432-432   const ANDROID_FASTEST
 434-438   fn android_acceleration
 440-445   fn slowest_acceleration
 447-449   const SPEED_WINDOW_MS
 450-451   const SPEED_MIN_SPAN_MS
 452-453   const SPEED_MOVES
 455-460   struct Speed
 462-481   impl Speed
 483-517   struct OnPhone
 519-528   enum Answer
 530-544   enum Report
 546-710   impl OnPhone
 712-714   const DRAG_SCROLL_THRESHOLD_PX
 716-727   enum DragEvent
 729-741   enum DragState
 743-748   struct DragScroll
 750-854   impl DragScroll
 856-873   enum KeyAction
 875-915   mod vk
 917-955   fn key_action
 957-969   fn phone_key_action
 971-978   struct Held
 980-994   impl Held
 996-1009  enum PcKey
1011-1069  fn pc_key
1071-1083  fn wheel_notches
1085-1836  mod tests
```

</details>

<details><summary><code>desktop/app/src/win/tray.rs</code> (118 items)</summary>

```text
  12-19    use std::{
  21-72    use windows::{
  74-74    use super::tray_hook
  75-78    use crate::{
  80-112   enum TrayEvent
 114-121   struct TrayAnchor
 123-138   struct MenuLabels
 140-140   const CALLBACK_MESSAGE
 141-141   const WM_UPDATE_HOTKEYS
 142-142   const WM_UPDATE_TRAY_MODE
 143-143   const WM_TRAY_WHEEL
 144-144   const WM_FLYOUT_DISMISS
 145-145   const WM_SHELF_DISMISS
 146-146   const WM_REFRESH_ICON
 147-147   const WM_PASTE_MSG
 148-148   const TIMER_MOUSE_HOOK
 149-150   const TIMER_CLICK
 151-152   const TIMER_MIDDLE_LOOK
 153-155   const MIDDLE_LOOK_MS
 156-156   const HOTKEY_PHOTO_ID
 157-157   const HOTKEY_SCAN_ID
 158-158   const HOTKEY_PALETTE_ID
 159-159   const HOTKEY_SHELF_ID
 160-160   const HOTKEY_OTP_ID
 161-161   const ICON_ID
 162-162   const CMD_OPEN
 163-163   const CMD_FIND_PHONE
 164-164   const CMD_QUIT
 165-165   const CMD_OPEN_LINK
 166-166   const CMD_TAKE_PHOTO
 167-167   const CMD_SCAN_DOCUMENT
 168-168   const CMD_COMMAND_PALETTE
 169-169   const CMD_SHELF
 170-170   const CMD_PAUSE_NOTIFICATIONS
 171-171   const CMD_NOW_PLAYING
 172-172   const CMD_SHOW_ISLAND
 173-173   const PBT_APMRESUMEAUTOMATIC
 174-174   const PBT_APMPOWERSTATUSCHANGE
 175-176   const NIN_KEYSELECT
 177-177   const SPI_SETCLIENTAREAANIMATION
 178-178   const SPI_SETDESKWALLPAPER
 180-180   type Handler
 182-182   static TRAY_HWND
 183-184   static SESSION_NOTIFY_REGISTERED
 185-185   static HOVER_FLYOUT
 186-186   static WHEEL_ENABLED
 187-187   static LAST_EXTERNAL_FOREGROUND
 188-189   static HOTKEY_SPECS
 190-191   static OTP_HOTKEY
 193-216   macro thread_local!
 218-222   fn has_session_notifications
 224-232   fn window_title
 234-242   fn window_class_name
 244-282   fn inspect_external_window
 284-299   fn find_top_external_window
 301-321   fn record_foreground_window
 323-336   fn snapshot_target_window
 338-346   fn is_window_alive_and_visible
 348-395   fn focus_window
 397-427   fn target_window_identity
 429-443   fn send_paste_fallback_if_not_foreground
 445-463   fn find_own_window_by_title
 465-479   fn apply_no_activate_style_by_title
 481-490   fn is_fullscreen_app_active
 492-502   fn query_icon_rect
 504-516   fn refresh_icon_rect
 518-525   fn tray_anchor
 527-553   fn anchor_for_rect
 555-574   fn position_flyout_window
 576-589   fn activate_flyout_window
 591-610   fn sync_mouse_hook
 612-624   fn maybe_unhook_mouse
 626-639   fn set_flyout_watching
 641-667   fn set_shelf_watching
 669-677   fn mouse_button_held
 679-689   fn set_hover_flyout
 691-703   fn set_wheel_enabled
 705-766   fn parse_hotkey
 768-777   fn layout_vk
 779-790   fn vk_from_scan
 792-810   fn update_hotkeys
 812-822   fn set_type_otp_hotkey
 824-864   fn apply_hotkeys_on_window
 866-870   struct Tray
 872-956   impl Tray
 958-995   impl Drop for Tray
 997-1017  fn icon_data
1019-1029  fn add_icon
1031-1033  static ONE_COLOUR
1035-1047  fn set_one_colour
1049-1055  struct IconLook
1057-1064  impl IconLook
1066-1087  fn tray_icon_size
1089-1112  fn refresh_icon
1114-1123  fn create_icon
1125-1129  fn small_icon_size
1131-1134  fn taskbar_ink
1136-1172  fn icon_from_rgba
1174-1180  fn emit
1182-1186  fn double_click_time
1188-1201  fn finish_click
1203-1206  fn on_click
1208-1220  fn dispatch_click
1222-1228  fn on_key
1230-1240  fn middle_mouse
1242-1247  fn double_click_slop
1249-1250  type MiddleLook
1252-1262  fn start_middle_look
1264-1288  fn middle_look_tick
1290-1310  fn run_click
1312-1321  fn dismiss_unfocused_flyout
1323-1328  fn open_menu
1330-1390  fn show_menu
1392-1432  fn popup_menu_at_cursor
1434-1458  fn foreground_event_proc
1460-1678  fn window_proc
1680-1721  fn menus_follow_dark_mode
1723-1775  mod tests
```

</details>

<details><summary><code>desktop/app/src/mirror_drag.rs</code> (94 items)</summary>

```text
  26-34    use std::{
  36-39    use nectarlink_core::{
  40-40    use serde_json::{Map, Value, json}
  41-41    use tokio::sync::Notify
  43-49    use crate::{
  51-52    const PHOTOS_LISTED
  53-54    const FILES_LISTED
  55-56    const DOWNLOADS
  57-58    const THUMB_BATCH
  59-60    const SHARED_KEPT
  61-62    const ARRIVAL_FRESH
  63-64    const PREFETCH_MAX
  65-66    const PREFETCH_AT_ONCE
  67-68    const KEEP_STAGED
  69-70    const STAGED_BUDGET
  71-72    const PROGRESS_EVERY
  73-73    const STREAM_CHUNK
  74-75    const STREAM_TIMEOUT
  76-78    const ENDED_KEPT
  80-89    enum Kind
  91-99    impl Kind
 101-104   fn key_of
 106-112   fn parse_key
 114-122   struct Item
 124-128   struct Listing
 130-140   struct Tray
 142-155   struct Job
 157-168   enum ItemState
 170-191   struct State
 193-343   impl State
 345-345   static STATE
 347-349   fn state
 353-353   type Notifier
 354-354   static NOTIFIER
 355-357   static DRAGGING
 358-358   static MISSED
 360-363   fn set_notifier
 365-373   fn changed
 375-381   fn set_dragging
 385-406   struct View
 408-416   fn blocked
 418-428   fn gates
 430-440   fn section_status
 442-458   fn size_text
 460-467   fn rows
 469-474   fn is_picture
 476-480   fn shared_item
 482-492   fn state_json
 494-567   fn view
 569-581   fn why
 583-585   fn not_kept
 589-612   fn open
 614-630   fn close
 632-645   fn load
 647-649   fn photos_of
 651-653   fn files_of
 655-668   fn begin_listing
 670-685   fn load_photos
 687-696   fn photo_items
 698-712   fn load_files
 714-729   fn file_items
 731-752   fn listed
 754-792   fn fetch_thumbs
 796-801   fn relayed
 803-830   fn prepare
 832-843   fn cancel_item
 845-855   fn cancel
 857-860   fn staging_dir
 862-864   fn staging_root
 866-868   fn staging_root_at
 870-882   fn is_offered
 884-893   fn path_key
 895-904   fn is_staged_under
 906-915   fn staged_name
 917-929   fn stage
 931-936   fn remove_staged
 938-946   fn finished
 948-994   fn fetch_photo
 996-1020  fn photo_arrived
1022-1025  fn photo_failed
1027-1043  fn fetch_file
1045-1091  fn read_to_file
1093-1097  fn progress
1101-1118  fn drag_path
1120-1125  fn dismiss_arrival
1129-1169  fn on_event
1171-1189  fn on_transfer
1191-1215  fn shared
1219-1259  fn prune
1261-1269  fn dir_size
1271-1279  fn prune_soon
1281-1284  fn clean_up_at
1286-1289  fn clean_up
1291-1716  mod tests
```

</details>

<details><summary><code>desktop/app/src/local_api.rs</code> (105 items)</summary>

```text
  24-24    mod controls
  25-25    mod pages
  26-26    mod privacy
  28-39    use std::{
  41-41    use data_encoding::HEXLOWER
  42-42    use nectarlink_core::{DeviceId, FeatureState, LinkState, TaskNotify}
  43-43    use serde::{Deserialize, Deserializer, Serialize}
  44-44    use serde_json::{Value, json}
  45-49    use tokio::{
  51-51    use crate::settings::{DEFAULT_LOCAL_API_PORT, Settings}
  53-54    const DEFAULT_PORT
  56-59    const API_LEVEL
  61-62    const TOKEN_FILE_NAME
  64-64    const MAX_REQUEST_BYTES
  65-66    const MAX_CONCURRENT_CONNECTIONS
  67-68    const IO_TIMEOUT
  69-70    const ROUTE_TIMEOUT
  72-73    type Reply
  75-80    struct ApiTokenFile
  82-88    struct ServerHandle
  90-102   impl ServerHandle
 104-108   impl Drop for ServerHandle
 110-121   struct ServerSlot
 123-123   static RUNNING
 124-124   static TOKEN_LOCK
 125-125   static LIFECYCLE_LOCK
 127-129   fn running_slot
 131-133   fn lifecycle_lock
 135-138   fn token_file_path_in
 140-143   fn token_file_path
 145-152   fn generate_token
 154-156   fn is_valid_token_hex
 158-163   fn read_token_file
 165-178   fn write_token_file
 180-191   fn ensure_token_file
 193-199   fn remove_token_file
 201-213   fn constant_time_eq
 215-220   fn sync_from_settings
 222-231   fn set_switches_now
 233-237   fn init
 239-250   fn stop
 252-256   static PRIVATE
 258-262   fn set_private
 264-268   fn private_epoch
 270-272   fn is_current_generation
 274-279   fn clear_desired_if_current
 281-289   fn drain_stopping
 291-295   fn disable_and_remove_token
 297-315   fn begin_start
 317-378   fn finish_start
 380-390   fn apply_settings
 392-422   fn start_on_port
 424-431   struct HttpRequest
 433-491   fn read_http_request
 493-509   fn parse_target
 511-531   fn percent_decode
 533-540   fn from_hex
 542-556   fn write_json_response
 558-569   fn handle_connection
 571-587   fn answer
 589-592   fn with_state
 594-597   fn with_state
 599-602   fn try_node
 604-607   fn try_node
 609-610   static TEST_CLIPBOARD
 612-624   fn read_pc_clipboard
 626-636   fn write_pc_clipboard
 638-661   fn match_device
 663-665   struct NoSuchDevice
 667-686   fn target_device
 688-690   fn no_device
 692-696   fn device_id
 698-701   fn online
 703-710   fn feature_state
 712-717   fn feature_access
 719-740   fn route_request
 742-749   fn battery_json
 751-807   fn handle_get_devices
 809-819   struct SendPayload
 821-861   fn handle_post_send
 863-882   fn core_send_error
 884-911   fn handle_get_clipboard
 913-918   struct ClipboardPayload
 920-934   fn handle_post_clipboard
 936-943   struct NotifyPayload
 945-969   fn handle_post_notify
 971-978   struct RingPayload
 980-982   fn ring_on
 984-988   impl Default for RingPayload
 990-1006  fn handle_post_ring
1008-1013  struct PlayOnPhonePayload
1015-1038  fn handle_post_play_on_phone
1040-1046  struct CameraPayload
1048-1067  fn handle_post_camera
1069-1109  fn handle_get_timeline
1111-1112  const MAX_NOTIFICATIONS
1113-1114  const SMS_THREADS
1115-1116  const SMS_WAIT
1118-1121  fn not_allowed
1123-1131  fn device_filter
1133-1135  fn unknown_device
1137-1176  fn handle_get_notifications
1178-1254  fn handle_get_messages
1256-1264  fn bearer_token
1266-1675  mod tests
```

</details>

<details><summary><code>desktop/app/src/recordings.rs</code> (45 items)</summary>

```text
   9-9     use crate::i18n::tr
  10-15    use std::{
  17-17    use nectarlink_core::{RecordingMarker, Transfer, TransferState}
  18-33    use windows::{
  35-36    use crate::platform::h264::ensure_mf_started
  37-42    use crate::{
  44-49    struct RuntimeConfig
  51-52    static CONFIG
  54-60    fn init
  62-66    fn set_folder
  68-72    fn set_format
  74-79    fn default_folder
  81-85    fn effective_folder
  87-104   fn active_config
 106-109   fn format_recording_stem
 111-117   fn current_recording_stem
 119-136   fn current_recording_stem
 138-154   fn stem_from_phone
 156-173   fn unique_recording_path
 175-179   fn markers_path_for
 181-192   fn format_markers
 194-205   fn format_timestamp_ms
 207-258   fn save_received_recording
 260-267   fn move_file
 269-289   fn ffmpeg_args
 291-317   fn convert_audio
 319-324   struct DemuxedM4a
 326-348   fn default_aac_lc_asc
 350-564   fn demux_m4a_aac
 566-589   extern "C"
 591-689   fn decode_m4a_to_pcm_s16le
 691-694   fn decode_m4a_to_pcm_s16le
 696-719   fn encode_wav_s16le
 721-820   fn encode_flac_verbatim
 822-848   struct LameApi
 850-882   fn lame_api
 884-953   fn encode_mp3_with_lame
 955-966   fn convert_audio_in_process
 968-971   fn convert_audio
 973-1011  fn convert_audio
1013-1067  fn write_decoded_wav
1069-1118  fn transcode_with_sink_writer
1120-1172  fn choose_encoder_output_type
1174-1269  fn on_done
1271-1654  mod tests
```

</details>

<details><summary><code>desktop/app/src/calls.rs</code> (108 items)</summary>

```text
   8-8     use crate::i18n::tr
   9-9     use crate::local_contacts
  10-18    use std::{
  20-23    use nectarlink_core::{
  24-24    use serde_json::{Value, json}
  26-36    use crate::{
  38-40    static CALL_MEDIA
  41-42    static CALL_MEDIA_SKIP_QUIET
  44-49    fn set_call_media
  51-53    fn call_media
  55-57    static ONGOING_CALLS
  59-61    fn ongoing_calls
  63-77    fn note_call_ongoing
  79-98    fn media_for_call
 100-108   fn phone_keeps_quiet
 110-113   fn rings_quietly
 115-120   fn call_sound_here
 122-137   fn note_call_ended
 139-140   const LOG_PAGE
 141-141   const CONTACTS_PAGE
 142-143   const MAX_CONTACT_PAGES
 145-146   const TOAST_GROUP
 147-147   const ACTION_SILENCE
 148-148   const ACTION_MUTE
 149-149   const ACTION_UNMUTE
 150-150   const ACTION_SPEAKER
 151-151   const ACTION_EARPIECE
 152-153   const ACTIVE
 155-157   static RINGING
 159-161   fn ringing
 163-164   static IN_PROGRESS
 166-168   fn in_progress
 170-171   static NOTIFIED
 173-175   fn notified
 177-180   fn active
 182-187   fn all
 189-204   fn active_or_ringing
 206-211   fn can_control_call
 213-218   fn can_control
 220-225   fn can_dial
 227-229   fn key
 231-314   fn on_event
 316-384   fn changed
 386-396   fn dnd_keeps_quiet
 398-400   fn quiet_for_dnd
 402-404   const JUST_ANSWERED_MS
 406-417   fn local_since
 419-421   fn now_ms
 423-431   fn finish
 433-438   fn ring_silenced
 440-472   fn silence
 474-479   fn stop_ringing
 481-484   fn is_app_call
 486-491   fn caller_name
 493-498   fn caller
 500-502   fn phone_name
 504-524   fn island_shows_call
 526-562   fn show_ringing
 564-603   fn show_in_progress
 605-608   static ANSWERED_HERE
 610-612   static DIALED_HERE
 614-616   const DIALED_HERE_FOR
 618-623   fn note_answered_here
 625-633   fn command
 635-645   fn show_command_error
 647-663   fn show_missed
 665-671   fn caller_photo
 673-687   fn caller_photo_in
 689-735   fn on_toast
 739-757   struct PageState
 759-759   static PAGE
 761-763   fn page_state
 765-767   fn page_changed
 769-789   fn forget_page_data
 791-805   fn release_idle_resources
 807-821   struct View
 823-881   fn view
 885-886   static CHOSEN_SIMS
 888-890   fn sims_file
 892-898   fn load_chosen
 900-905   fn save_chosen
 907-910   fn chosen_sim
 912-924   fn sim_from
 926-937   fn choose_sim
 939-957   fn load_sims
 959-969   fn log_entry_json
 971-991   fn contact_json
 993-1009  fn open_device
1011-1026  fn ensure_contacts
1028-1034  fn reload
1036-1048  fn load_older
1050-1101  fn load_call_log
1103-1157  fn load_contacts
1159-1179  fn save_log_photos
1181-1201  fn save_contact_photos
1203-1214  fn dial_problem
1216-1217  struct DialStarts
1219-1229  impl DialStarts
1231-1263  fn dial
1265-1320  fn palette_contacts
1322-1325  fn dial_from_palette
1327-1327  static HFP_CACHE
1329-1337  fn refresh_hfp_cache
1339-1345  fn refresh_hfp_cache_async
1347-1363  fn hfp_status
1365-1388  fn connect_pc_audio
1390-1393  fn open_bluetooth_settings
1395-1651  mod tests
```

</details>

<details><summary><code>desktop/app/src/main.rs</code> (136 items)</summary>

```text
  11-11    mod agents
  12-13    mod app_links
  14-14    mod app_shortcuts
  15-15    mod automations
  16-16    mod badges
  17-17    mod battery
  18-20    mod bluetooth_link
  21-21    mod bridge
  22-22    mod call_audio
  23-23    mod call_audio_test
  24-24    mod call_volume
  25-25    mod calls
  26-26    mod camera_window
  27-27    mod chat
  28-28    mod clipboard
  29-29    mod command_palette
  30-30    mod continuity_camera
  31-31    mod core_host
  32-32    mod crash_events
  33-33    mod deck
  34-34    mod deck_images
  35-35    mod disconnect_alerts
  36-36    mod discord_presence
  37-37    mod doctor
  38-38    mod feed
  39-39    mod folder_sync
  40-40    mod fonts
  41-41    mod gamepad
  42-42    mod hdc
  43-43    mod home_layout
  44-46    mod hotkey_keys
  47-47    mod hotspot
  48-48    mod i18n
  49-49    mod icons
  50-50    mod input_share
  51-51    mod keymap
  52-52    mod launch
  53-53    mod link_change
  54-54    mod links
  55-55    mod local_api
  56-56    mod local_contacts
  57-57    mod logging
  58-60    mod mac_input
  61-61    mod magnifier
  62-62    mod mark
  63-63    mod media
  64-64    mod media_file
  65-65    mod media_interruptions
  66-69    mod media_tray
  70-71    mod menu_bar_island
  72-72    mod messages
  73-73    mod messages_local
  74-74    mod mirror
  75-75    mod mirror_drag
  76-76    mod new_settings
  77-77    mod notification_store
  78-78    mod notifications
  79-79    mod obs
  80-80    mod otp
  81-81    mod palette
  82-82    mod paste
  83-83    mod pc_audio_stream
  84-84    mod pc_battery
  85-85    mod pc_mirror
  86-86    mod pc_mute
  87-87    mod pc_notifications
  88-88    mod pc_storage
  89-90    mod pen_player
  91-91    mod phone_files
  92-92    mod phone_install
  93-93    mod phone_mic
  94-94    mod phone_picker
  95-95    mod phone_picture
  96-96    mod phone_sound
  97-97    mod photo_backup
  98-98    mod photo_exif
  99-99    mod photos
 100-100   mod play_on_phone
 101-101   mod pointer_in
 102-104   mod pointer_flow
 105-106   mod qml_hints
 107-107   mod qr
 108-108   mod quit
 109-109   mod quit_watchdog
 110-110   mod recordings
 111-111   mod remote
 112-112   mod report_requests
 113-113   mod ring_sound
 114-114   mod search
 115-115   mod section_status
 116-116   mod send_to
 117-117   mod settings
 118-118   mod setup
 119-119   mod startup
 120-120   mod state
 121-121   mod storage
 122-122   mod storage_thumbs
 123-123   mod switch_worker
 124-124   mod texts_backup
 125-125   mod transfers
 126-128   mod tray_clicks
 129-129   mod update_relay
 130-130   mod updater
 131-131   mod version
 132-133   mod volume_keys
 134-134   mod web_share
 135-135   mod webcam
 136-136   mod webcam_sources
 137-141   mod platform
 142-144   mod platform
 145-147   mod platform
 149-157   use std::{
 159-160   use cxx_qt_lib::QGuiApplication
 161-161   use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl}
 162-165   use nectarlink_core::{
 167-170   use crate::{
 172-173   const BUNDLED_FONTS
 174-176   const APP_ICON_SIZES
 178-181   fn app_icons
 183-185   struct DesktopPlatform
 187-473   impl Platform for DesktopPlatform
 475-538   struct Options
 540-542   const UI_CHECK_SECONDS
 544-552   fn ui_check_seconds
 554-570   fn explorer_paths
 572-574   fn parse_options
 576-788   fn parse_options_from
 790-792   fn default_data_dir
 794-811   fn watch_network
 813-818   fn start_toasts
 820-830   fn uninstall
 832-840   fn remove_user_entries
 842-893   fn note_previous_run
 895-934   fn run_setup_window
 936-1468  fn main
1470-1648  mod tests
```

</details>

<details><summary><code>desktop/app/src/win/clipboard.rs</code> (95 items)</summary>

```text
  14-25    use std::{
  27-62    use windows::{
  64-65    mod photos
  67-68    const CF_DIB
  69-69    const CF_UNICODETEXT
  70-70    const CF_HDROP
  71-71    const CF_DIBV5
  72-74    const MAX_BITMAP_BYTES
  75-78    const WATCH_MAX_PNG_BYTES
  79-79    const WATCH_MAX_BITMAP_BYTES
  80-83    const SETTLE
  84-85    const SETTLE_TIMER
  87-93    enum Image
  95-103   impl std::fmt::Debug for Image
 105-117   impl Image
 119-134   enum Clip
 136-136   type OnCopy
 138-138   type WrittenRich
 140-141   static WINDOW
 142-142   static ON_COPY
 143-145   static LAST_REPORTED
 146-149   static LAST_WRITTEN_RICH
 150-152   static WANTED
 153-155   static LAST_SEQUENCE
 157-160   fn set_wanted
 162-170   fn rich_echo_possible
 172-180   fn fingerprint
 182-198   fn start
 200-239   fn run
 241-263   fn window_proc
 265-313   fn on_clipboard_changed
 315-318   fn window
 320-325   fn read
 327-331   fn read_for_sync
 333-338   fn read_for_paste
 340-351   fn clear_private
 353-359   fn write_secret
 361-373   fn snapshot_for_restore
 375-379   fn sequence_number
 381-412   fn restore_if_unchanged
 414-421   fn clear_secret
 423-430   trait HeldClipboard
 432-452   impl HeldClipboard for Opened
 454-460   fn clear_if_unchanged
 462-469   fn read_private_text
 471-499   fn read_image_for_paste
 501-505   fn write
 507-510   fn write_rich
 512-517   fn write_private
 519-521   fn write_text
 523-525   fn write_without_history
 527-595   fn write_text_with_history
 597-602   fn write_image
 604-607   fn write_received_image
 609-641   fn write_clipboard_image
 643-657   fn global_block
 659-667   fn set_block
 669-672   struct Opened
 674-675   const OPEN_RETRY_WAITS_MS
 677-690   impl Opened
 692-699   impl Drop for Opened
 701-704   fn format
 706-708   fn photo_format
 710-717   fn clear_photo_copy
 719-803   fn read_limited_with_policy
 805-826   fn encode_cf_html
 828-876   fn decode_cf_html
 878-883   fn encode_cf_rtf
 885-893   fn decode_cf_rtf
 895-913   fn read_unicode_text
 915-947   fn peek_text
 949-953   fn read_block
 955-975   fn read_block_up_to
 977-998   fn read_dword
1000-1022  fn build_dropfiles_payload
1024-1053  fn parse_dropfiles_payload
1055-1090  fn read_files
1092-1107  fn write_files
1109-1115  struct CachedAppInfo
1117-1117  static APP_INFO_CACHE
1119-1128  fn clipboard_owner_path
1130-1138  fn window_process_path
1140-1151  fn process_image_path
1153-1163  fn is_owner_excluded
1165-1167  const PICKER_SKIP_CLASSES
1169-1201  fn is_picker_window
1203-1224  fn uwp_child_pid
1226-1276  fn exe_version_string
1278-1303  fn exe_icon_data_url
1305-1321  fn load_app_info
1323-1335  fn remember_app_path
1337-1348  fn app_paths_lookup
1350-1418  fn running_windowed_apps
1420-1473  fn describe_excluded_apps
1475-1575  mod tests
```

</details>

<details><summary><code>desktop/app/src/win/media_sessions.rs</code> (76 items)</summary>

```text
  11-16    use std::{
  18-18    use nectarlink_core::{MediaAction, MediaError, MediaPlayer}
  19-36    use windows::{
  38-38    use super::toast::AUMID
  40-41    const ART_BYTES
  42-43    const SETTLE
  44-44    const MAX_SETTLE
  45-46    const WINDOWS_TO_UNIX_SECS
  47-47    const MAX_ID_BYTES
  49-49    type OnChange
  51-51    static MANAGER
  52-53    static RECHECK
  54-58    const RECHECK_AFTER
  59-59    static SESSIONS
  60-62    static VIDEO
  64-66    fn with_sessions
  68-77    fn truncate_id_bytes
  79-93    fn strip_instance_suffix
  95-99    fn format_instance_id
 101-105   struct TrackedSession
 107-111   struct SessionIds
 113-117   impl <S> Default for SessionIds<S>
 119-157   impl <S: PartialEq + Clone> SessionIds<S>
 159-162   fn aumid_for
 164-167   fn says_video
 169-181   fn start
 183-260   fn run
 262-277   fn rescan_after
 279-281   const TIMELINE_HOLD
 283-293   struct SteadyTimelines
 295-304   struct SeenTimeline
 306-320   impl SeenTimeline
 322-374   impl SteadyTimelines
 376-413   fn players_meaningfully_changed
 415-441   fn watch
 443-479   fn snapshot
 481-485   fn sort_snapshot
 487-493   fn is_own_id
 495-600   fn player
 602-602   const MAX_ART_ATTEMPTS
 604-604   type CachedArtEntry
 606-614   struct ArtCache
 616-742   impl ArtCache
 744-746   fn fnv
 748-783   fn thumbnail
 785-803   fn is_opaque_id
 805-836   fn registry_aumid_display_name
 838-838   static APP_NAME_CACHE
 840-862   fn app_name
 864-898   fn readable_name
 900-900   const CAN_OPEN_APP
 902-919   fn activate_aumid
 921-934   fn id_kind
 936-941   fn log_id
 943-957   enum Opened
 959-970   impl Opened
 972-993   fn open_app
 995-1031  fn open_app_by
1033-1053  fn session_for
1055-1061  enum Call
1063-1074  fn play_pause_tries
1076-1115  fn run_on
1117-1141  fn command
1143-1159  fn recheck_soon
1161-1173  fn is_playing
1175-1197  fn playing_now
1199-1206  struct PausedForCall
1208-1227  impl PausedForCall
1229-1229  static PAUSED_FOR_CALL
1231-1233  static CALL_MEDIA
1235-1237  fn paused_for_call
1239-1242  fn pause_for_call_now
1244-1246  fn pause_for_automation_now
1248-1276  fn pause_playing
1278-1304  fn resume_after_call_now
1306-1586  mod tests
```

</details>

<details><summary><code>desktop/app/src/hdc.rs</code> (96 items)</summary>

```text
  18-29    use std::{
  31-31    use nectarlink_core::{DeviceId, MIRROR_SCREEN, MirrorInput, TouchAction}
  32-32    use serde::{Deserialize, Serialize}
  34-34    use crate::{core_host, i18n::tr, mirror::Window, state::Changes}
  38-50    struct Binding
  52-69    impl Binding
  71-76    struct Saved
  78-78    static SAVED
  80-82    fn saved_path
  84-94    fn with_saved
  96-107   fn save
 109-112   fn binding
 114-127   fn change
 129-135   fn set_enabled
 137-146   fn set_program
 148-156   fn set_target
 158-174   fn forget
 176-183   fn controls
 187-198   enum ProgramProblem
 200-214   impl ProgramProblem
 216-232   fn program_problem_by_name
 234-237   fn program_problem
 239-248   fn valid_target
 250-255   fn wireless_address
 257-271   fn parse_targets
 275-280   struct Point
 282-295   enum Command
 297-309   impl Command
 311-331   fn key_code
 333-334   const SHADE_SWIPE
 336-343   fn key_command
 345-346   const MAX_TEXT_CHARS
 348-384   fn text_commands
 386-395   fn quoted
 397-402   struct Screen
 404-423   impl Screen
 425-426   const SCROLL_STEP
 427-428   const SCROLL_MAX
 429-430   const SCROLL_MS
 432-441   fn scroll_swipe
 443-451   enum TextWay
 453-484   fn shell_line
 486-487   const SCREEN_QUERY
 489-511   fn parse_screen_size
 513-541   fn first_size
 543-544   const EXIT_MARK
 546-550   fn marked
 552-560   enum Outcome
 562-578   fn outcome
 580-585   fn uitest_refused
 589-590   const MOVE_SLOP
 591-592   const LONG_PRESS_AFTER
 593-594   const LONG_PRESS_MIN_MS
 595-595   const LONG_PRESS_MAX_MS
 596-597   const SWIPE_MIN_MS
 598-598   const SWIPE_MAX_MS
 600-605   struct Finger
 607-639   impl Finger
 643-644   const MAX_QUEUED
 646-648   const KEY_ENTER
 649-649   const KEY_TAB
 651-654   fn is_typing
 656-662   struct Queue
 664-710   impl Queue
 714-714   static FINGERS
 716-751   fn input
 753-760   fn showing
 762-768   fn window_closed
 772-773   const RUN_LIMIT
 774-775   const OUTPUT_LIMIT
 777-782   enum RunError
 784-795   impl RunError
 797-842   fn run
 844-853   fn run_line
 855-874   fn run_line_reconnecting
 878-884   struct Worker
 886-886   static WORKERS
 888-889   const IDLE_END
 891-908   fn worker
 910-917   fn stop_worker
 919-927   fn retire
 929-930   const TROUBLE_EVERY
 932-1072  fn work
1074-1077  fn cant_see
1081-1090  struct Ui
1092-1092  static UI
1094-1101  fn ui
1103-1109  fn with_ui
1111-1113  fn set_result
1115-1117  fn clear_result
1119-1143  fn busy_job
1145-1154  fn refresh_targets
1156-1183  fn add_wireless
1185-1204  fn test
1206-1212  fn first_line
1214-1525  mod tests
```

</details>
