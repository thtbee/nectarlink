<div align="center">

<img src="../assets/brand/icon.svg" alt="" width="96" height="96">

# NectarLink

**你的 Android 手机和电脑，合为一体。**

**[nectarlink.org](https://nectarlink.org)**

通知、消息、通话、剪贴板、文件、照片、屏幕镜像，以及把手机应用放进窗口，连接 Android 与 Windows 10 (2004+)、Windows 11、Linux 或 Mac（预览版）。免费开源。本地优先，端到端加密，无需账号、不进云端。

你好，我是 Bee。是的，一只蜜蜂做了个叫 NectarLink 的应用。我在 [𝕏 @thtbee_](https://x.com/thtbee_) 上公开做一些有趣的东西，欢迎来看看接下来有什么。想提反馈、报 bug 或出主意？可以直接私信我，或者来 [Discord 蜂巢（Hive）](https://nectarlink.org/discord) 一起玩。

[![Website: nectarlink.org](https://img.shields.io/badge/website-nectarlink.org-F5A623)](https://nectarlink.org)
[![Latest release](https://img.shields.io/github/v/release/offhive/nectarlink?label=download)](https://github.com/offhive/nectarlink/releases/latest)
[![CI](https://github.com/offhive/nectarlink/actions/workflows/ci.yml/badge.svg)](https://github.com/offhive/nectarlink/actions/workflows/ci.yml)
[![Apps: GPL-3.0-or-later](https://img.shields.io/badge/apps-GPL--3.0--or--later-blue)](../LICENSES/LICENSING.md)
[![Core: MPL-2.0](https://img.shields.io/badge/core-MPL--2.0-blue)](../LICENSES/LICENSING.md)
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
  <img src="screenshots/desktop-glass-home.png" alt="NectarLink for Windows: Home with the phone's notifications and music playing, Glass theme" width="880">
</p>

## 为什么是 NectarLink

NectarLink 源于我自己的烦恼。我一直同时开着 Phone Link 看通知和消息、KDE Connect 同步剪贴板、LocalSend 传文件，还总是希望有一个应用能全部搞定。于是我自己做了一个。

它做到了那三个应用为我做的事，每台设备只装一个应用，外加许多我想要、也相信你会喜欢的新功能。

## 下载

| | 下载 | 需要 |
|---|---|---|
| **Windows (x64)** | [安装程序 (.exe)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-x64-setup.exe) | Windows 10 (2004+) 或 11，64 位 Intel 或 AMD |
| **Windows (ARM64)** | [安装程序 (.exe)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-arm64-setup.exe) | Windows 11 on ARM（Snapdragon） |
| **Mac（预览版）** | [磁盘镜像 (.dmg)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-macos-universal.dmg) | macOS 14.4 或更新，Apple 芯片或 Intel。尚未由 Apple 签名：首次打开请看[入门指南](guide/getting-started.md) |
| **Linux (x86_64)** | [一条命令](#on-linux)，或 [.deb](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink_0.1.8_amd64.deb)、[.rpm](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink-0.1.8-1.x86_64.rpm)、[AppImage](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-x86_64.AppImage) 或 [.tar.gz](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-x86_64.tar.gz) | Ubuntu 24.04 或更新、Debian 13、Fedora 40 或更新，64 位 Intel 或 AMD |
| **Linux (ARM64)** | [一条命令](#on-linux)，或 [.deb](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink_0.1.8_arm64.deb)、[.rpm](https://github.com/offhive/nectarlink/releases/download/v0.1.8/nectarlink-0.1.8-1.aarch64.rpm)、[AppImage](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-aarch64.AppImage) 或 [.tar.gz](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-aarch64.tar.gz) | Ubuntu 24.04 或更新、Debian 13、Fedora 40 或更新，64 位 ARM |
| **Android** | [应用 (.apk)](https://github.com/offhive/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-android.apk) | Android 8.0 或更新 |

应用会从项目自己的 `downloads.nectarlink.org` 或 GitHub Releases 自动更新，并且每个下载都会对照其 SHA-256 校验。Mac 版暂时还不会自动更新：请直接用新版本覆盖安装。

GitHub 很慢或打不开？[nectarlink.org/zh-CN/download](https://nectarlink.org/zh-CN/download#mirror) 提供同样的文件，从项目自己的地址 `downloads.nectarlink.org` 下载。

<a id="on-linux"></a>

### 在 Linux 上

一条命令即可装好 NectarLink 及全部依赖，每一步都会显示进展：

```bash
curl -fsSL https://github.com/offhive/nectarlink/releases/latest/download/install.sh | sh
```

它会为你的系统挑选合适的包（apt 用 .deb，dnf 或 zypper 用 .rpm，其它系统用 tarball），先对照该版本发布的 SHA-256 校验再连同依赖一起安装。接着它还会把手机配置为摄像头、配置为键鼠、只对本地网络放行防火墙。要全部卸载，在命令末尾用 `sh -s -- --uninstall` 代替 `sh` 即可。细节见 [Linux 安装指南](guide/getting-started.md#on-linux)。

如果你更喜欢 Flatpak，社区软件源 [FlatPark](https://flatpark.org/apps/org.nectarlink.desktop/) 为 64 位 Intel 和 AMD 电脑打包了正式版：

```bash
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak remote-add --if-not-exists --user flatpark https://dl.flatpark.org/flatpark.flatpakrepo
flatpak install --user flatpark org.nectarlink.desktop
```

在那里，有些功能需要额外权限，有些无法使用：见 [Flatpak（来自 FlatPark）](guide/getting-started.md#flatpak-from-flatpark)。

社区里还有其他人打包 NectarLink。Arch 用户可以用 AUR 中的 [`nectarlink-bin`](https://aur.archlinux.org/packages/nectarlink-bin)，由 nagar 和 crux 维护。在 64 位 Intel 和 AMD 的 Debian 和 Ubuntu 上，装好 [deb-get](https://github.com/wimpysworld/deb-get)（由 Martin Wimpress 和贡献者维护）后运行 `deb-get install nectarlink`。Nix flake 由我们自己维护：见[使用 Nix](#使用-nix)。

### 在 Android 上使用 Obtainium

如果你用 [Obtainium](https://github.com/ImranR98/Obtainium) 更新应用，可以在手机上[把 NectarLink 添加进去](https://apps.obtainium.imranr.dev/redirect?r=obtainium://app/%7B%22id%22%3A%22app.nectarlink%22%2C%22url%22%3A%22https%3A%2F%2Fgithub.com%2Foffhive%2Fnectarlink%22%2C%22author%22%3A%22offhive%22%2C%22name%22%3A%22NectarLink%22%2C%22additionalSettings%22%3A%22%7B%5C%22apkFilterRegEx%5C%22%3A%5C%22%5ENectarlink-%5B0-9.%5D%2B-android%5B.%5Dapk%24%5C%22%7D%22%7D)。它从 GitHub Releases 获取同一个 APK，不含 Nightly。

> [!NOTE]
> SmartScreen 第一次运行 Windows 安装程序时可能弹出警告，因为它还没有代码签名：选择 **More info**，再点 **Run anyway**。在 Android 上，安装时按提示允许你的浏览器或文件管理器安装应用。

> [!IMPORTANT]
> 在印度和许多其他国家，Google Play Protect 会拦截这个 APK，而且没有 **Install anyway** 按钮。安装时先暂停 **Scan apps with Play Protect**（Play 商店 › 你的个人资料 › Play Protect › 设置），装完再打开；或者在电脑上用 `adb install` 安装。见 [Play Protect 拦截 APK](guide/troubleshooting.md#google-play-protect-blocks-the-apk-without-an-install-anyway-button)。

## 开始使用

1. 在电脑和手机上安装 NectarLink。
2. 在电脑上，设置向导会显示一个二维码。用手机（NectarLink 应用或任意相机应用）扫码，或者从手机的附近设备列表里选中这台电脑并比对 6 位数字码。用 USB 线也行，前提是电脑上运行着 Android 的 `adb`。
3. 开放你想共享的功能。每个功能都可以在每台设备上单独开关，敏感功能默认关闭，直到你自己打开。
4. 可选：在手机应用里一次性设置好 **无线调试**，即可使用 Android 只留给特权应用的功能（手机应用放进窗口、真实触控输入、后台剪贴板同步）。无需 root，也不用装其它任何东西。

[用户指南](guide/README.md)会带你走完每一步、每一个功能。

整个设置过程只需 74 秒：安装手机应用、扫码配对、Assist 与 Elevated、连接后电脑和手机上的 Home：

https://github.com/user-attachments/assets/8561261f-bf59-4257-85b5-9ecde4827dd8

## 它能做什么

**随时掌握手机动态**
- 电脑上看**通知**，支持回复、操作、Live Updates（进度、计时器、快递）和一次性验证码的 **复制验证码** 按钮。一端清除，另一端同步清除。
- **消息**：SMS、MMS 会话，连同 RCS、WhatsApp、Telegram、Signal 等应用的聊天，全部汇入一个收件箱。回复、发送图片、发起新会话。
- **通话**：在电脑上看到来电、接听、拒接或挂断，通过手机拨打任意号码或联系人，并可浏览最近通话记录。

**在设备之间搬运东西**
- **剪贴板**：一端复制、另一端粘贴，可开启加密历史。密码管理器复制的密码默认不传输，除非你打开 **同步复制的密码**；一次性验证码绝不进入历史。
- **文件和文件夹**：Wi-Fi 速度双向传输，断线可续传，支持资源管理器里的 **发送到**，手机存储也能出现在资源管理器中。它还能与 LocalSend 设备互通，无需配对，并能通过二维码与附近任何手机或电脑分享文件。
- **同步文件夹**：让手机上的文件夹和电脑上的文件夹保持同步，单向或双向皆支持，两边都改过的文件会保留副本。
- **照片**：在电脑上浏览手机相册、截图和相机胶卷；还有 **照片备份**，按年月把新照片复制到电脑的一个文件夹里，绝不删除任何东西。
- **接力（Handoff）**：链接、地图和视频（同一时间戳）在另一台设备上继续打开。

**在电脑上使用手机**
- **屏幕镜像**：最高每秒 120 帧，带手机的声音，还能截图和录屏。
- **应用（Apps）**：把任意手机应用在电脑上的独立窗口打开，各自有任务栏图标，与手机当前画面并列运行。
- **打字**：用电脑键盘直接向手机打字，无需投屏。
- **手机控制**：在电脑上管理勿扰、响铃、音量、手电筒、亮度、Wi-Fi 和蓝牙。

**在手机上使用电脑**
- **触控板、空中鼠标、键盘、语音输入和演示遥控。**
- **在手机上看到电脑屏幕**，并可用手机操控。
- **Deck**：为电脑打造的 Stream Deck 风格按钮网格（媒体、快捷方式、应用、OBS Studio、命令），带实时音量和静音。
- **锁定、睡眠和唤醒**电脑。

**摄像头和声音**
- 手机作为**摄像头**，可用于 Zoom、Teams、Meet、OBS 和系统相机应用。
- **拍照和扫描文档**：用手机拍照或扫描文档，直接出现在电脑的剪贴板上。
- 手机作为电脑的**扬声器**，还有**录音机**，录音直接保存到电脑。
- 手机上播放的声音直接传到电脑，无需投屏窗口。
- 手机作为**麦克风**，供 Discord、Zoom、OBS 或 Teams 使用，通过 VB-CABLE 等虚拟声卡。
- **在手机上播放**：把电脑正在播放的视频搬到手机上继续看。

**以及更多**：双向媒体控制、电量提醒、找我的设备、所有传输的可搜索 **Timeline**、**命令面板**（`Ctrl+Alt+Space`）、带剪贴板历史的滑出式 **Shelf**、主屏幕小组件，以及能找出并修复连接问题的 **连接诊断（Connection Doctor）**。可选的 **Nectar Island** 浮在屏幕顶部，显示来电、音乐和传输进度。五种主题：**Hive**、**Bloom**、**Glass**、**Graphite** 和 **Fluent**，各有浅色和深色。用户界面支持英语、德语、土耳其语、简体中文、繁体中文、巴西葡萄牙语、越南语、西班牙语、俄语、日语、波兰语、乌克兰语、印尼语、韩语、阿拉伯语、法语和波斯语。

### 平台支持

| 功能 | Windows | Linux | macOS（预览版） |
|---|---|---|---|
| 配对与双向 TLS | 是 | 是 | 是 |
| 文件与文件夹传输 | 是 | 是 | 是 |
| 照片浏览与下载 | 是 | 是 | 是 |
| 拍照和扫描文档 | 是 | 是 | 是 |
| 通话与短信查看 | 是 | 是 | 是 |
| 手机快捷开关与音量 | 是 | 是 | 是 |
| 剪贴板文本与图片同步 | 是 | 是 | 是 |
| 系统通知 | 是 | 是 | 是（系统横幅） |
| 手机屏幕镜像 | 是 | 是 | 是（H.264） |
| 屏幕录制（MP4） | 是 | 是 | 是（H.264） |
| 电脑音频流 / 手机麦克风 | 是 | 是 | 是（电脑音频需屏幕录制权限） |
| 手机作为摄像头 | 是 | 是（需 v4l2loopback） | 暂不支持（需带 Developer ID 签名的构建） |
| 手机存储出现在文件管理器 | 是 | 是 | 是（经 WebDAV 出现在 Finder） |

## 隐私优先的设计

- **本地优先。** 设备直接通过你的网络、USB 线或 Tailscale 通信。一切都不经过服务器，也没有账号。
- **端到端加密。** 每条连接都是带 TLS 1.3 的 QUIC，用配对时交换的设备密钥认证。密钥受 Windows DPAPI、macOS Keychain 和 Android Keystore 保护；Linux 靠文件权限保护，你也可以打开密钥环保护。
- **共享内容由你决定。** 每台已配对设备都有各自的功能开关。对电脑的远程控制、shell 命令和手机存储默认关闭，直到你主动开放。
- **会联网的内容**包括更新检查（可关闭；访问项目自己的 `downloads.nectarlink.org` 和 GitHub）、一个可关闭的每日计数、你选择发送的问题报告，以及在你打开时的**通过移动数据连接**，它会中继那些它读不了的加密流量。语音输入使用手机自带的语音识别，可能由手机识别服务的厂商服务器处理。

每日计数会发送应用版本和渠道、平台、系统版本、Android 上的手机品牌和型号，以及前一天各功能的成功与失败次数。它带有一个随机的 128 位 ID，只为这项计数而生成。为了统计一周内有多少部不同的手机连接过已配对的设备，报告服务还会随手机 ID 的带密钥哈希保存它前一天是否连接过：只有“是”或“否”，30 天后删除。每日计数在电脑版和 GitHub 版默认开启，在 F-Droid 版默认关闭。Google Play 版在你第一次打开时询问一次，你同意前一直关闭。调试版什么都不发送。Android 在安装后或你打开它后，等一天才发送第一次计数。在 **设置 › 存储与隐私** 里关闭 **发送每日计数** 会删除这个 ID，重新打开会生成新的 ID。电脑上的打包者可以设置 `NECTARLINK_NO_DAILY_COUNT=1`。

细节见[隐私与安全](guide/privacy-and-security.md)和[安全模型](technical/security-model.md)。

## 截图

**Hive** 是独占主题：蜂蜜色，背后是缓缓呼吸的活蜂窝。

| Hive，浅色 | Hive，深色 |
|:---:|:---:|
| <img src="screenshots/desktop-hive-light.png" alt="Home in the Hive theme, light"> | <img src="screenshots/desktop-hive-dark.png" alt="Home in the Hive theme, dark"> |

还有 **Bloom**（柔和多彩）、**Glass**（半透明卡片叠在 Windows 背景之上）、**Graphite**（墨在纸上）。每种主题都有浅色和深色。

| Bloom | Glass | Graphite |
|:---:|:---:|:---:|
| <img src="screenshots/desktop-bloom-home.png" alt="Home with notifications and music playing on the PC, Bloom theme"> | <img src="screenshots/desktop-glass-home.png" alt="Home with notifications and music playing on the PC, Glass theme"> | <img src="screenshots/desktop-graphite-home.png" alt="Home with notifications and music playing on the PC, Graphite theme"> |
| <img src="screenshots/desktop-bloom-settings.png" alt="Settings, Bloom theme"> | <img src="screenshots/desktop-glass-settings.png" alt="Settings, Glass theme"> | <img src="screenshots/desktop-graphite-settings.png" alt="Settings, Graphite theme, dark"> |

<p align="center">
  <img src="screenshots/desktop-apps.png" alt="The Apps page with two phone apps open in their own windows" width="880"><br>
  <sub>手机应用在电脑上，每个都在自己的窗口里。</sub>
</p>

<p align="center">
  <img src="screenshots/desktop-messages.png" alt="Messages: a conversation from the phone, answered on the PC" width="880"><br>
  <sub>手机上的文字消息，出现在电脑上。</sub>
</p>

<p align="center">
  <img src="screenshots/desktop-mirroring.png" alt="The phone's screen mirrored in a window next to Home" width="880"><br>
  <sub>整个手机屏幕放进一个窗口，配上鼠标和键盘控制。</sub>
</p>

<p align="center">
  <img src="screenshots/pairing-and-android.png" alt="Pairing a phone by QR code, next to the Android app's Home with the PC connected" width="880"><br>
  <sub>扫码配对，以及连接后的 Android 应用。</sub>
</p>

## 工作原理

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

- **一个核心，两个应用。** 协议、配对、会话、信任库和能力矩阵都活在 Rust（`core/`）里，在两个平台上一字不改地运行。
- **两边都用原生实现。** Windows、Linux 和 macOS 的桌面应用用 Qt Quick 和 Rust 构建；Android 应用用 Jetpack Compose 构建。
- **能力矩阵。** 两个应用会自行判断一对设备支持哪些功能、开启剩余功能还差什么，界面永不提供做不到的事。
- **协议。** 版本化并记录在[docs/protocol/v0.md](protocol/v0.md)：QUIC 流上的带长度前缀的 CBOR 消息。

## 仓库结构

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

## 从源码构建

| 部分 | 依赖 |
|---|---|
| 核心库与 CLI | [Rust](https://rustup.rs)（stable，版本固定在 `rust-toolchain.toml`） |
| Windows 应用 | Windows 11、Visual Studio 2022 Build Tools（C++，含 CMake 工具）、[Qt 6.12](https://www.qt.io/download-open-source)（MSVC 2022 x64） |
| Linux 应用 | Ubuntu 24.04 或更新（glibc 2.39）、C++17 编译器、CMake、pkg-config、X11、Wayland 和 D-Bus 开发包、[Qt 6.12](https://www.qt.io/download-open-source)（`gcc_64`，含 Qt Shader Tools 和 Qt Wayland Compositor） |
| macOS 应用 | macOS 14.4+、Xcode Command Line Tools、CMake、[Qt 6.12](https://www.qt.io/download-open-source)（或 Homebrew Qt 6，但仅限你 Mac 自己的芯片：`ARCH=arm64`） |
| Android 应用 | Android SDK（`compileSdk = 37.1` 需平台 37.1、`targetSdk = 37`、NDK 30.0.16248370）、JDK 17 或更新、`cargo-ndk`（见 [android/README.md](../android/README.md)） |

CMake（3.16 或更新）会构建 libopus，桌面应用链接它来播放手机以 Opus 发送的声音。

在 Linux 上做硬件视频编解码，构建前请先安装 `libavcodec-dev` 和 `libavutil-dev`。后端在需要时加载匹配的 FFmpeg 运行时库，并尝试可用的 GPU 驱动。发布版支持 FFmpeg 6 到 9：Ubuntu 24.04 的发布构建内含 FFmpeg 6 后端，另有独立适配器支持 7、8、9 各版本。源码构建使用与头文件匹配的运行时。没有匹配的库或可用的硬件后端时，现有的软件 H.264 路径仍然可用。HEVC 编码必须有硬件支持；不可用时屏幕共享会退回 H.264。

```sh
cargo test -p nectarlink-protocol -p nectarlink-core -p nectarlink-ffi   # 核心库与测试
cargo run -p nectarlink-cli -- --help                                     # 命令行客户端
cargo run -p nectarlink-desktop                                           # 桌面应用（Qt 的 bin 需在 PATH 上）
cd android && ./gradlew assembleGithubDebug                               # Android 应用
```

```powershell
./scripts/package.ps1    # Windows 安装程序：target\package\Nectarlink-<version>-x64-setup.exe
./scripts/check.ps1      # 运行 CI 的全部检查；加上 -Android 和 -Arm64 可跑完整集
```

发布版本由 CI 从 `v*` 标签构建；见[docs/technical/releasing.md](technical/releasing.md)。

### 构建 macOS 应用

在一台 Intel Mac（2019 款 MacBook Pro）上用 Qt 在线安装器的 Qt 6.12.1 验证过。导出命令要和构建在同一个 Terminal 标签页里运行：新标签页会忘记它们，`build-dmg.sh` 随后会报 "macdeployqt not found"。

```sh
export PATH="$HOME/Qt/6.12.1/macos/bin:$PATH"
export QT_ROOT_DIR="$HOME/Qt/6.12.1/macos"
git clone https://github.com/offhive/nectarlink.git
cd nectarlink
cargo run -p nectarlink-desktop                # 运行它
./desktop/packaging/macos/build-dmg.sh         # dist/Nectarlink-<version>-macos-universal.dmg
```

`ARCH=arm64` 或 `ARCH=x86_64` 只构建单一芯片，这是 Homebrew 的 Qt 需要的。签名和公证见[docs/technical/releasing.md](technical/releasing.md)。

### 使用 Nix

用 Nix flakes 运行或开发 NectarLink：

```sh
nix run                           # 运行桌面应用
nix run .#cli                     # 运行 CLI 客户端
nix develop                       # 进入开发环境
```

x86_64 Linux 的稳定版和近期 Nightly 会预构建并放在 [`nectarlink` Cachix 缓存](https://nectarlink.cachix.org)里，Nix 会直接下载，而不是本地构建那约二十分钟。按标签运行发布版，例如 `nix run github:offhive/nectarlink/v0.1.8`；使用缓存有两种方式：

- **Nix 询问时点“是”。** flake 在 `nixConfig` 里声明了这个缓存，Nix 会问一次是否信任它。你的用户需要在 `trusted-users` 里，或者传 `--accept-flake-config`。
- **或者永久添加**：用 [Cachix](https://docs.cachix.org/installation) 执行 `cachix use nectarlink`。没有 Cachix，就自己把它加进 `/etc/nix/nix.conf`（或 NixOS 的 `nix.settings`）：

  ```
  extra-substituters = https://nectarlink.cachix.org
  extra-trusted-public-keys = nectarlink.cachix.org-1:YG7lG+pV/KJHYYSPo5KInljxLHa335kGinnOLZd1zX4=
  ```

两个 Nightly 之间的提交不在缓存里，仍会在本地构建。

## 文档

- [用户指南](guide/README.md)：Windows、Linux、macOS 和 Android 上的安装、配对和每个功能
- [技术文档](technical/README.md)：架构、安全模型、协议、存储、性能和构建
- [协议 v0](protocol/v0.md) 与[能力注册表](protocol/capabilities.md)
- [架构决策记录](adr) 与[设计系统](design/README.md)
- [最初的计划（2026 年 10 月）](PLAN.md)

## 问题与想法

在 [Discussions](https://github.com/offhive/nectarlink/discussions) 提问、分享想法、展示你的配置。Bug 和已确定的功能工作开 Issue。快速求助和闲聊请来 [Discord 蜂巢（Hive）](https://nectarlink.org/discord)。

## 参与贡献

欢迎贡献。请先阅读 [CONTRIBUTING.md](../.github/CONTRIBUTING.md)；比小修复更大的改动请先开 Issue 商定方案。贡献以 [开发者原产地证书（DCO）](../LICENSES/DCO.txt) 的条款接受，所有人都应遵守[行为准则](../.github/CODE_OF_CONDUCT.md)。

参与 NectarLink 的翻译，请看[docs/translating.md](translating.md)。

报告安全问题请遵循 [SECURITY.md](../.github/SECURITY.md)，请不要公开开 Issue。

## 许可

- 桌面与 Android 应用、CLI、MCP 服务器：[GPL-3.0-or-later](../LICENSES/GPL-3.0-or-later.txt)，附带[应用商店例外](../LICENSES/APP-STORE-EXCEPTION.md)
- 核心库：[MPL-2.0](../LICENSES/MPL-2.0.txt)
- 协议规范与文档：[CC BY 4.0](../LICENSES/CC-BY-4.0.txt)

各文件适用哪份许可见 [LICENSING.md](../LICENSES/LICENSING.md)。NectarLink 名称与标志受[商标政策](../LICENSES/TRADEMARKS.md)保护。