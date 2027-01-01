<p align="center"><b>English</b> | <a href="docs/README.zh-CN.md">简体中文</a></p>

<div align="center">

<img src="assets/brand/icon.svg" alt="" width="96" height="96">

# NectarLink

**Your Android phone and your PC, working as one.**

**[nectarlink.org](https://nectarlink.org)**

Notifications, messages, calls, clipboard, files, photos, screen mirroring and
phone apps in windows, between Android and Windows 10 (2004+), Windows 11, Linux or a Mac (preview). Free and open source.
Local-first, end-to-end encrypted, no account and no cloud.

Hi, I'm Bee, and yes, a bee built an app called NectarLink. I build cool stuff
in the open on [𝕏 @thtbee_](https://x.com/thtbee_), so come see what's next.
Feedback, bugs or ideas? DM me directly, or come hang out in the
[Hive on Discord](https://nectarlink.org/discord).

[![Website: nectarlink.org](https://img.shields.io/badge/website-nectarlink.org-F5A623)](https://nectarlink.org)
[![Latest release](https://img.shields.io/github/v/release/offhive/nectarlink?label=download)](https://github.com/offhive/nectarlink/releases/latest)
[![CI](https://github.com/offhive/nectarlink/actions/workflows/ci.yml/badge.svg)](https://github.com/offhive/nectarlink/actions/workflows/ci.yml)
[![Apps: GPL-3.0-or-later](https://img.shields.io/badge/apps-GPL--3.0--or--later-blue)](LICENSES/LICENSING.md)
[![Core: MPL-2.0](https://img.shields.io/badge/core-MPL--2.0-blue)](LICENSES/LICENSING.md)
[![Discord](https://img.shields.io/badge/Discord-the%20Hive-5865F2?logo=discord&logoColor=white)](https://nectarlink.org/discord)

<a href="https://trendshift.io/repositories/312285?utm_source=repository-badge&amp;utm_medium=badge&amp;utm_campaign=badge-repository-312285">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://trendshift.io/api/badge/repositories/312285?theme=dark">
    <img src="https://trendshift.io/api/badge/repositories/312285" alt="offhive/nectarlink | Trendshift" width="250" height="55">
  </picture>
</a>

<a href="https://buymeacoffee.com/thtbee_"><img src="https://img.buymeacoffee.com/button-api/?text=Buy%20me%20some%20honey&emoji=%F0%9F%8D%AF&slug=thtbee_&button_colour=FFDD00&font_colour=000000&font_family=Cookie&outline_colour=000000&coffee_colour=ffffff&v=3" alt="Buy me some honey" height="40"></a>

</div>

<p align="center">
  <img src="docs/screenshots/desktop-glass-home.png" alt="NectarLink for Windows: Home with the phone's notifications and music playing, Glass theme" width="880">
</p>

## Why NectarLink

NectarLink came out of my own frustration. I kept juggling Phone Link for
notifications and messages, KDE Connect for the clipboard and LocalSend for
files, and always wanted one app that did all of it. So I made one.

It covers what those three did for me, with one app on each side, plus a lot
of new features I wanted that I think you'll enjoy having too.

## Download

| | Download | Needs |
|---|---|---|
| **Windows (x64)** | [Installer (.exe)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-x64-setup.exe) | Windows 10 (2004+) or 11, 64-bit Intel or AMD |
| **Windows (ARM64)** | [Installer (.exe)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-arm64-setup.exe) | Windows 11 on ARM (Snapdragon) |
| **Mac (preview)** | [Disk image (.dmg)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-macos-universal.dmg) | macOS 14.4 or newer, Apple silicon or Intel. Not signed by Apple yet: see [Getting started](docs/guide/getting-started.md) to open it the first time |
| **Linux (x86_64)** | [One command](#on-linux), or a [.deb](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink_0.1.8_amd64.deb), [.rpm](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink-0.1.8-1.x86_64.rpm), [AppImage](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-x86_64.AppImage) or [.tar.gz](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-x86_64.tar.gz) | Ubuntu 24.04 or newer, Debian 13, Fedora 40 or newer, 64-bit Intel or AMD |
| **Linux (ARM64)** | [One command](#on-linux), or a [.deb](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink_0.1.8_arm64.deb), [.rpm](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink-0.1.8-1.aarch64.rpm), [AppImage](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-aarch64.AppImage) or [.tar.gz](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-aarch64.tar.gz) | Ubuntu 24.04 or newer, Debian 13, Fedora 40 or newer, 64-bit ARM |
| **Android** | [App (.apk)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-android.apk) | Android 8.0 or newer |

The apps update themselves from the project's own `downloads.nectarlink.org`, or
from GitHub Releases, and check every download against its SHA-256 sums. The Mac app doesn't yet: install a new release over
the old one.

GitHub is slow or doesn't open for you? [nectarlink.org/download](https://nectarlink.org/download#mirror)
has the same files from the project's own address, `downloads.nectarlink.org`.

### On Linux

One command installs NectarLink with everything it needs, and shows each
step as it goes:

```bash
curl -fsSL https://github.com/offhive/nectarlink/releases/latest/download/install.sh | sh
```

It picks the package for your system (.deb with apt, .rpm with dnf or zypper,
the tarball elsewhere), checks it against the release's SHA-256 sums and
installs it with its dependencies. Then it sets up the phone as a webcam, the
phone as a keyboard and mouse, and the firewall for your local network only.
To remove it all again, end the same command with `sh -s -- --uninstall`
instead of `sh`. See [Installing on Linux](docs/guide/getting-started.md#on-linux)
for the details.

If you prefer Flatpak, the community repository
[FlatPark](https://flatpark.org/apps/org.nectarlink.desktop/) packages the
release for 64-bit Intel and AMD PCs:

```bash
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak remote-add --if-not-exists --user flatpark https://dl.flatpark.org/flatpark.flatpakrepo
flatpak install --user flatpark org.nectarlink.desktop
```

A few features need an extra permission there or don't work: see
[Flatpak, from FlatPark](docs/guide/getting-started.md#flatpak-from-flatpark).

Others package NectarLink too. On Arch there's [`nectarlink-bin`](https://aur.archlinux.org/packages/nectarlink-bin)
in the AUR, by nagar and crux. On Debian and Ubuntu, `deb-get install nectarlink`
works with [deb-get](https://github.com/wimpysworld/deb-get), by Martin Wimpress and
its contributors, on 64-bit Intel and AMD PCs. The Nix flake is our own: see [With Nix](#with-nix).

### On Android with Obtainium

If you keep your apps up to date with [Obtainium](https://github.com/ImranR98/Obtainium),
[add NectarLink to it](https://apps.obtainium.imranr.dev/redirect?r=obtainium://app/%7B%22id%22%3A%22app.nectarlink%22%2C%22url%22%3A%22https%3A%2F%2Fgithub.com%2Foffhive%2Fnectarlink%22%2C%22author%22%3A%22offhive%22%2C%22name%22%3A%22NectarLink%22%2C%22additionalSettings%22%3A%22%7B%5C%22apkFilterRegEx%5C%22%3A%5C%22%5ENectarlink-%5B0-9.%5D%2B-android%5B.%5Dapk%24%5C%22%7D%22%7D)
from your phone. It takes the same APK from GitHub Releases, without the Nightlies.

> [!NOTE]
> SmartScreen may warn about the Windows installer the first time, because it
> isn't code-signed yet: choose **More info**, then **Run anyway**. On Android,
> allow your browser or file manager to install apps when asked.

> [!IMPORTANT]
> In India and many other countries, Google Play Protect blocks the APK with
> no **Install anyway** button. Pause **Scan apps with Play Protect** while you
> install it (Play Store › your profile › Play Protect › Settings), then turn it
> back on, or install it from a PC with `adb install`. See
> [Play Protect blocks the APK](docs/guide/troubleshooting.md#google-play-protect-blocks-the-apk-without-an-install-anyway-button).

## Get started

1. Install NectarLink on your PC and on your phone.
2. On the PC, the setup walkthrough shows a QR code. Scan it with the phone
   (from the NectarLink app or any camera app), or pick the PC from the phone's
   list of nearby devices and compare a 6-digit code. A USB cable works too, with Android's `adb` running on the PC.
3. Allow what you want to share. Every feature has its own switch per device,
   and the sensitive ones are off until you turn them on.
4. Optional: set up **Wireless debugging** once in the phone app for the
   features Android reserves for privileged apps (phone apps in windows, real
   touch input, background clipboard sync). No root, nothing else to install.

The [user guide](docs/guide/README.md) walks through every step and feature.

The whole setup in 74 seconds: installing the phone app, pairing by QR code, Assist and Elevated, and the connected Home on both:

https://github.com/user-attachments/assets/8561261f-bf59-4257-85b5-9ecde4827dd8

## What it does

**Stay on top of your phone**
- **Notifications** on the PC, with replies, actions, Live Updates (progress,
  timers, deliveries) and a **Copy code** button for one-time codes. Clear on
  one side, cleared on the other.
- **Messages**: SMS and MMS conversations plus chats from RCS, WhatsApp,
  Telegram, Signal and other apps in one inbox. Reply, send pictures, start
  new conversations.
- **Calls**: see who's calling, answer, decline or hang up from the PC, call
  any number or contact through the phone, and browse recent calls.

**Move things between devices**
- **Clipboard**: copy on one device, paste on the other, with optional
  encrypted history. Passwords from password managers aren't sent unless you
  turn on **Sync copied passwords**, and one-time codes are never kept in the history.
- **Files and folders** both ways at Wi-Fi speed, with resume after a dropped
  connection, **Send to** in File Explorer, and the phone's storage in File
  Explorer. It also works with LocalSend devices, without pairing, and shares
  files by QR code with any phone or computer nearby.
- **Synced folders**: keep a phone folder and a PC folder in step, one way or
  both ways, with a copy kept when a file changed on both sides.
- **Photos**: the phone's camera roll, screenshots and albums on the PC, and
  **Photo backup**, which copies new photos into a folder on the PC by year and
  month and never deletes anything.
- **Handoff**: links, maps and videos (at the same timestamp) open on the
  other device.

**Use your phone from the PC**
- **Screen mirroring** at up to 120 frames a second with the phone's sound,
  screenshots and recording.
- **See screen**: one of your phones or tablets shows and uses the screen of
  another one, after a tap on Allow there each time.
- **Apps**: open any phone app in a window of its own on the PC, with its own
  taskbar icon, running beside whatever the phone shows.
- **Type on the phone** with the PC keyboard, without mirroring.
- **Phone controls** on the PC: Do Not Disturb, ringer, volume, flashlight,
  brightness, Wi-Fi and Bluetooth.

**Use your PC from the phone**
- **Touchpad, air mouse, keyboard, voice typing and presentation remote.**
- **Your PC's screen on the phone**, with control from the phone.
- **Deck**: a Stream Deck style grid of buttons for the PC (media, shortcuts,
  apps, OBS Studio, commands), with live volume and mute.
- **Your PC in your pocket**: look through the PC's folders and download from
  them, on the devices you turn it on for. Read only.
- **Lock, sleep and wake** the PC.

**Camera and sound**
- **Phone as a webcam** in Zoom, Teams, Meet, OBS and the Camera app.
- **Take photo and Scan document**: take a photo or scan a document with the phone and
  have it on the PC's clipboard.
- **Phone as a speaker** for the PC's sound, and a **voice recorder** that
  saves straight to the PC.
- **The phone's sound on the PC**, without a mirror window.
- **Phone as a microphone** for Discord, Zoom, OBS or Teams, through a virtual
  audio cable such as VB-CABLE.
- **Play on phone**: carry on with the video playing on the PC.

**And more**: media controls both ways, battery alerts, Find my device, a
searchable **Timeline** of everything that moved, a **Command Palette**
(`Ctrl+Alt+Space`), a slide-out **Shelf** with your clipboard history, home-screen widgets, and a
**Connection Doctor** that finds and fixes what keeps devices from connecting.
An optional **Nectar Island** at the top of the screen shows calls, music and
transfers. Five themes, **Hive**, **Bloom**, **Glass**, **Graphite** and **Fluent**, each
in light and dark. In English, German, Turkish, Simplified Chinese, Traditional Chinese, Brazilian Portuguese, Vietnamese, Spanish, Russian, Japanese, Polish, Ukrainian, Indonesian, Korean, Arabic, French and Persian.

### Platform support

| Feature | Windows | Linux | macOS (Preview) |
|---|---|---|---|
| Pairing & mutual TLS | Yes | Yes | Yes |
| Files & folder transfer | Yes | Yes | Yes |
| Photos browser & download | Yes | Yes | Yes |
| Take photo and Scan document | Yes | Yes | Yes |
| Calls & SMS viewer | Yes | Yes | Yes |
| Phone quick toggles & volume | Yes | Yes | Yes |
| Clipboard text & image sync | Yes | Yes | Yes |
| System notifications | Yes | Yes | Yes (system banners) |
| Phone screen mirroring | Yes | Yes | Yes (H.264) |
| Screen recording (MP4) | Yes | Yes | Yes (H.264) |
| PC audio stream / phone mic | Yes | Yes | Yes (PC audio needs Screen Recording permission) |
| Phone as webcam | Yes | Yes (with v4l2loopback) | Not yet (needs a Developer ID signed build) |
| Phone storage in the file manager | Yes | Yes | Yes (Finder via WebDAV) |

## Private by design

- **Local-first.** Devices talk directly over your network, a USB cable or
  Tailscale. Nothing goes through a server, and there's no account.
- **End-to-end encrypted.** Every connection is QUIC with TLS 1.3, authenticated
  with device keys exchanged when you pair. Keys are protected by Windows DPAPI,
  the macOS Keychain and the Android Keystore. On Linux by file permissions, or
  by your keyring if you turn that on.
- **You decide what's shared.** Each paired device has its own feature
  switches, and on the phone you choose what each PC can use: texts, calls,
  photos, the screen, the camera and more. Remote control of the PC, shell
  commands, the PC's folders and phone storage are off until you allow them.
- **What goes over the internet** is the update check, which you can turn off (against
  the project's own `downloads.nectarlink.org`, and GitHub), a daily count you can turn off, problem reports you choose to send, and, if you turn it on,
  **Connect over mobile data**, which relays encrypted traffic it can't read. A few
  features fetch something when you use them, such as Android's USB tools or a virtual
  microphone. [The whole list](docs/guide/privacy-and-security.md#network-connections-nectarlink-makes)
  has each of them, and how to turn it off.
  Voice typing uses your phone's own speech recognizer, which may use its
  provider's servers.

The daily count sends the app version and channel, platform, OS version,
phone make and model on Android, and yesterday's feature outcome counts.
It includes a random 128-bit ID made only for this count. To count how many
different phones connected to a paired device in a week, the report service also
keeps, with a keyed hash of a phone's ID, whether it connected the day before:
yes or no, deleted after 30 days. The daily count starts on for
PC and GitHub builds, and off for F-Droid and Google Play, where you can switch
it on at the end of setup or in Settings. Debug builds send nothing.
Android waits a day after installing, or after you turn it on, before the first
count. Turn off **Send a daily count** in **Settings > Storage and privacy** to
delete the ID.
Turning it back on creates a new ID. PC packagers can set `NECTARLINK_NO_DAILY_COUNT=1`.

Details: [Privacy and security](docs/guide/privacy-and-security.md) and the
[security model](docs/technical/security-model.md).

## Screenshots

**Hive** is an exclusive theme: honey, with a living honeycomb that breathes
behind the app.

| Hive, light | Hive, dark |
|:---:|:---:|
| <img src="docs/screenshots/desktop-hive-light.png" alt="Home in the Hive theme, light"> | <img src="docs/screenshots/desktop-hive-dark.png" alt="Home in the Hive theme, dark"> |

Also **Bloom**, soft and colorful; **Glass**, translucent cards over the
Windows backdrop; and **Graphite**, ink on paper. All in light and dark.

| Bloom | Glass | Graphite |
|:---:|:---:|:---:|
| <img src="docs/screenshots/desktop-bloom-home.png" alt="Home with notifications and music playing on the PC, Bloom theme"> | <img src="docs/screenshots/desktop-glass-home.png" alt="Home with notifications and music playing on the PC, Glass theme"> | <img src="docs/screenshots/desktop-graphite-home.png" alt="Home with notifications and music playing on the PC, Graphite theme"> |
| <img src="docs/screenshots/desktop-bloom-settings.png" alt="Settings, Bloom theme"> | <img src="docs/screenshots/desktop-glass-settings.png" alt="Settings, Glass theme"> | <img src="docs/screenshots/desktop-graphite-settings.png" alt="Settings, Graphite theme, dark"> |

<p align="center">
  <img src="docs/screenshots/desktop-apps.png" alt="The Apps page with two phone apps open in their own windows" width="880"><br>
  <sub>The phone's apps on the PC, each in a window of its own.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/desktop-messages.png" alt="Messages: a conversation from the phone, answered on the PC" width="880"><br>
  <sub>The phone's texts on the PC.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/desktop-mirroring.png" alt="The phone's screen mirrored in a window next to Home" width="880"><br>
  <sub>The whole phone screen in a window, with mouse and keyboard control.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/pairing-and-android.png" alt="Pairing a phone by QR code, next to the Android app's Home with the PC connected" width="880"><br>
  <sub>Pairing by QR code, and the Android app once connected.</sub>
</p>

## How it works

```
 Android app (Kotlin, Compose)            Desktop app (Qt Quick, Rust)
          │ UniFFI                                │ cxx-qt
          ▼                                       ▼
 ┌─────────────────────┐   QUIC (iroh),   ┌─────────────────────┐
 │  nectarlink-core    │◄────────────────►│  nectarlink-core    │
 │  pairing, sessions, │  end-to-end      │  pairing, sessions, │
 │  storage, features  │  encrypted       │  storage, features  │
 └─────────────────────┘                  └─────────────────────┘
```

- **One core, two apps.** Protocol, pairing, sessions, the trust store and the
  capability matrix live in Rust (`core/`) and run unchanged on both platforms.
- **Native on both sides.** A desktop app for Windows, Linux and macOS built with Qt
  Quick and Rust, and an Android app built with Jetpack Compose.
- **Capability matrix.** Both apps work out which features a pair of devices
  supports and what would enable the rest, so the interface never offers
  something that can't work.
- **Protocol.** Versioned and documented in [docs/protocol/v0.md](docs/protocol/v0.md):
  length-prefixed CBOR messages on QUIC streams.

## Repository layout

```
core/
  nectarlink-protocol/   Message types, framing, pairing cryptography      (MPL-2.0)
  nectarlink-core/       Identity, trust store, pairing, sessions, features (MPL-2.0)
  nectarlink-ffi/        UniFFI bindings used by the Android app          (MPL-2.0)
  nectarlink-feed-signature/ Signing and verification for update feeds    (MPL-2.0)
  nectarlink-adb/        Client for the PC's adb, for USB connections      (MPL-2.0)
  nectarlink-actions/    Agent action registry and gateway                 (MPL-2.0)
  nectarlink-mcp/        MCP server and CLI for AI agents (`nectarlink-agent`) (GPL)
  nectarlink-cli/        Command-line client (`nectarlink`)                (GPL)
desktop/
  app/                   Desktop app: Rust host, cxx-qt bridge, QML UI     (GPL)
  vcam/                  Windows virtual camera DLL                        (GPL)
  credprov/              Windows credential provider for phone unlock      (GPL)
  pam-unlock/            Linux-PAM verifier and enrollment for phone unlock (GPL)
  shellmenu/             Windows Explorer context-menu send handler        (GPL)
  thumbprov/             Windows Explorer thumbnail provider for phone files (GPL)
  installer/             NSIS installer script and Sparse Package manifest (GPL)
  plasma/                Widget for KDE Plasma 6                           (GPL)
  packaging/             Linux packages, macOS DMG script, install script  (GPL)
android/                 Android app: Kotlin and Jetpack Compose (API 26+) (GPL)
assets/fonts/            Fonts both apps ship with                         (OFL-1.1)
assets/brand/            The app icon (see the trademark policy)
tools/xtask/             Code generation (theme tokens) and checks         (GPL)
third_party/             Patched copies of dependencies, under their own licenses
scripts/                 Build, packaging and check scripts
docs/                    Guide, technical docs, protocol, design system    (CC BY 4.0)
```

## Building from source

| Part | Needs |
|---|---|
| Core and CLI | [Rust](https://rustup.rs) (stable, pinned in `rust-toolchain.toml`) |
| Windows app | Windows 11, Visual Studio 2022 Build Tools (C++, with its CMake tools), [Qt 6.12](https://www.qt.io/download-open-source) for MSVC 2022 x64 |
| Linux app | Ubuntu 24.04 or newer (glibc 2.39), a C++17 compiler, CMake, pkg-config, the X11, Wayland and D-Bus development packages, [Qt 6.12](https://www.qt.io/download-open-source) (`gcc_64`, with Qt Shader Tools and Qt Wayland Compositor) |
| macOS app | macOS 14.4+, Xcode Command Line Tools, CMake, [Qt 6.12](https://www.qt.io/download-open-source) (or Homebrew Qt 6, for your Mac's own chip only: `ARCH=arm64`) |
| Android app | Android SDK (platform 37.1 for `compileSdk = 37.1`, `targetSdk = 37`, NDK 30.0.16248370), JDK 17 or newer, `cargo-ndk` (see [android/README.md](android/README.md)) |

CMake (3.16 or newer) builds libopus, which the desktop app links in to play a
phone's sound sent as Opus.

For Linux hardware video encoding and decoding, install `libavcodec-dev` and
`libavutil-dev` before building. The backend loads the matching FFmpeg runtime
libraries when needed and tries available GPU drivers. Release packages support
FFmpeg 6 through 9: the Ubuntu 24.04 release build includes an FFmpeg 6 backend,
and separate adapters support versions 7, 8 and 9. Source builds use the
matching runtime for their headers. Without matching libraries or a working
hardware backend, the existing software H.264 path remains available. HEVC
encoding requires hardware; if unavailable, screen sharing falls back to H.264.

```sh
cargo test -p nectarlink-protocol -p nectarlink-core -p nectarlink-ffi   # core and tests
cargo run -p nectarlink-cli -- --help                                     # command-line client
cargo run -p nectarlink-desktop                                           # desktop app (Qt's bin on PATH)
cd android && ./gradlew assembleGithubDebug                               # Android app
```

```powershell
./scripts/package.ps1    # Windows installer: target\package\Nectarlink-<version>-x64-setup.exe
./scripts/check.ps1      # every check CI runs; add -Android and -Arm64 for the full set
```

Releases are built by CI from a `v*` tag; see
[docs/technical/releasing.md](docs/technical/releasing.md).

### Building the macOS app

Checked on Intel Macs (a 2019 MacBook Pro) with Qt 6.12.1 from the Qt online installer.
Run the exports in the same Terminal tab as the build: a new tab forgets them, and
`build-dmg.sh` then fails with "macdeployqt not found".

```sh
export PATH="$HOME/Qt/6.12.1/macos/bin:$PATH"
export QT_ROOT_DIR="$HOME/Qt/6.12.1/macos"
git clone https://github.com/offhive/nectarlink.git
cd nectarlink
cargo run -p nectarlink-desktop                # run it
./desktop/packaging/macos/build-dmg.sh         # dist/Nectarlink-<version>-macos-universal.dmg
```

`ARCH=arm64` or `ARCH=x86_64` builds for one chip only, which Homebrew's Qt needs. Signing and
notarization are in [docs/technical/releasing.md](docs/technical/releasing.md).

### With Nix

Run or develop NectarLink using Nix flakes:

```sh
nix run                           # run desktop app
nix run .#cli                     # run CLI client
nix develop                       # enter development environment
```

Stable releases and recent nightlies are built for x86_64 Linux and kept in the
[`nectarlink` Cachix cache](https://nectarlink.cachix.org), so Nix downloads them instead of
building for about twenty minutes. Run a release by its tag, such as
`nix run github:offhive/nectarlink/v0.1.8`, and use the cache one of two ways:

- **Answer yes when Nix asks.** The flake names the cache in its `nixConfig`, and Nix asks once
  whether to trust it. Your user has to be in `trusted-users` for that, or pass
  `--accept-flake-config`.
- **Or add it for good** with [Cachix](https://docs.cachix.org/installation): `cachix use nectarlink`.
  Without Cachix, add it to `/etc/nix/nix.conf` (or your NixOS `nix.settings`) yourself:

  ```
  extra-substituters = https://nectarlink.cachix.org
  extra-trusted-public-keys = nectarlink.cachix.org-1:YG7lG+pV/KJHYYSPo5KInljxLHa335kGinnOLZd1zX4=
  ```

A build from a commit between nightlies isn't in the cache and still builds locally.

## Documentation

- [User guide](docs/guide/README.md): setup, pairing and every feature, on Windows, Linux, macOS and Android
- [Technical documentation](docs/technical/README.md): architecture, security model, protocol, storage, performance and builds
- [Protocol v0](docs/protocol/v0.md) and the [capability registry](docs/protocol/capabilities.md)
- [Architecture decision records](docs/adr) and the [design system](docs/design/README.md)
- [Original plan, October 2026](docs/PLAN.md) (history)

## Questions and ideas

Ask questions, share ideas and show your setup in
[Discussions](https://github.com/offhive/nectarlink/discussions). Issues are for
bugs and agreed feature work. For quick help and chat, there's the
[Hive on Discord](https://nectarlink.org/discord).

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](.github/CONTRIBUTING.md) first;
for anything larger than a small fix, open an issue to agree on the approach.
Contributions are accepted under the [Developer Certificate of Origin](LICENSES/DCO.txt),
and everyone is expected to follow the [Code of Conduct](.github/CODE_OF_CONDUCT.md).

To translate NectarLink into your language, see
[docs/translating.md](docs/translating.md).

To report a security issue, follow [SECURITY.md](.github/SECURITY.md). Please don't
open a public issue.

## Sponsors

![Exa logo](https://exa.imgix.net/site/brand/exa-mark-email.png)

Sponsored by **Exa**, the search engine for AI. [Try Exa Search →](<https://exa.ai/?utm_source=github&utm_medium=readme&utm_campaign=oss_builder_grant&utm_content=oss_84fd7b65418fadcfd776e826f78ed1f6>)

## License

- Desktop and Android apps, CLI, MCP server: [GPL-3.0-or-later](LICENSES/GPL-3.0-or-later.txt),
  with an [app-store exception](LICENSES/APP-STORE-EXCEPTION.md)
- Core libraries: [MPL-2.0](LICENSES/MPL-2.0.txt)
- Protocol specification and documentation: [CC BY 4.0](LICENSES/CC-BY-4.0.txt)

See [LICENSING.md](LICENSES/LICENSING.md) for which license applies where. The NectarLink name and
logo are covered by the [trademark policy](LICENSES/TRADEMARKS.md).
