# Getting Started

This guide walks you through installing NectarLink on Windows, Linux, macOS and Android, completing the first-run setup walkthrough, pairing your devices, and choosing the Android power level that fits how you work.

## System Requirements

| Platform | Minimum Version | Notes |
| :--- | :--- | :--- |
| **Windows PC** | Windows 10 (version 2004 or newer) or Windows 11, 64-bit | On Windows 10 the phone as webcam shows in 64-bit apps that use DirectShow, at 720p or 1080p. The Mica backdrop needs Windows 11 22H2 (build 22621) or newer. The phone's storage in File Explorer has only been tested on Windows 11. |
| **Linux PC** | Ubuntu 24.04 or newer, Debian 13, Fedora 40 or newer, or another distribution from 2024 on (glibc 2.39 or newer), 64-bit Intel or AMD, or 64-bit ARM from 0.1.7 | X11 or Wayland. The phone as a webcam needs the `v4l2loopback` driver, which the install command sets up. |
| **Mac (preview)** | macOS 14.4 or newer, Apple silicon or Intel | A preview: mirroring, recording, the phone's sound and microphone, the menu bar icon, the Mac's sound on the phone (macOS asks for Screen Recording permission the first time), the phone's storage in Finder and the rest of the shared features work. The phone as a webcam needs NectarLink signed with an Apple Developer ID, which the preview isn't yet. |
| **Android Phone or Tablet** | Android 8.0 (API 26) or newer | Android 10+ required for internal audio capture during mirroring; Android 11+ required for on-device Wireless Debugging (`Elevated`) and `app window` streaming; Android 12+ required for `Elevated` in-call mute/hold/speaker controls. |
| **iPhone** | iOS 26 | Not out yet. See [NectarLink on iPhone](iphone.md). |
| **Network** | Shared Wi-Fi / LAN, USB cable, or **Connect over mobile data** | By default, all device-to-device traffic travels directly over your local network or a USB data cable without leaving your LAN (installed copies also check `downloads.nectarlink.org` and GitHub over HTTPS for app updates and most send a daily count you can turn off; see [Privacy and Security](privacy-and-security.md)). |

## Installing NectarLink

### On Windows

1. Download the latest Windows installer (`Nectarlink-<version>-x64-setup.exe` for Intel/AMD PCs or `Nectarlink-<version>-arm64-setup.exe` for Snapdragon/ARM64 PCs) from the project's GitHub Releases page.
2. Run the installer. The installer isn't code-signed yet, so Windows SmartScreen may show **Windows protected your PC**: choose **More info**, then **Run anyway**.
3. Click **Install** and allow the administrator prompt. Setup installs NectarLink in Program Files; to put it somewhere else, such as another drive, click **Change** next to **Installs in** first (in a folder others can change, as on most second drives, updates then ask for an administrator, and Unlock with phone and the webcam can't be turned on). It goes into a new `Nectarlink` folder inside the one you pick, on a drive inside the PC (not USB or network). Updates install without asking in Program Files or at the top of a drive. In a folder that people without administrator rights can change, such as one you made yourself, updates ask for your permission instead, so nothing else can slip in its own files to run with full rights. Setup also registers the required Windows Firewall rule for local QUIC discovery and connections, adds a Start Menu shortcut (and a desktop one, unless you untick **Add a desktop shortcut**), and sets NectarLink to start in the system tray when you sign in (turn this off with **Start with Windows** in **Settings › General**). **What this installs** on the first screen lists everything it adds.

   **Without an administrator:** choose **Only for me** above **Install**. Setup then puts NectarLink into your own user folder, `%LOCALAPPDATA%\Programs\Nectarlink`, for your Windows account only, and asks nobody. See [Only for me](#only-for-me).
4. The last screen shows a QR code for the Android app's download page. Scan it with your phone's camera, then click **Open NectarLink**.

#### Only for me

For a work or school PC, or whenever you don't want to give administrator rights. NectarLink updates by itself without asking, goes back to the version before like any other copy, and uninstalls from **Settings › Apps** without an administrator. Other accounts on the PC don't see it.

Windows keeps a few things for programs that only an administrator can change, so these need NectarLink installed for everyone:

| What | With **Only for me** |
|---|---|
| **Unlock this PC with the phone** | Not available. Its switch says so and offers **Install for everyone…** |
| **NectarLink Webcam** in Zoom, Teams, Meet and OBS | Not available, and **Settings › Camera** offers the same. The phone's camera still shows in NectarLink |
| **Answer administrator prompts from the phone** | Not available, says so and offers the same |
| **Windows Firewall** | Setup can't let NectarLink in. Windows may ask when it first starts, and **Connection Doctor** has **Allow**; both need an administrator once. To set a network to Private, Windows' settings open. A USB cable works without |
| Thumbnails in the phone's folder in File Explorer | File icons instead of previews |
| [Sharing a saved Wi-Fi network](wifi.md) | You type its password: NectarLink doesn't ask Windows for it |

**From one to the other:** click **Install for everyone…** in **Settings › Updates**, or run the installer again and choose **Install for everyone instead** or **Install only for me instead**. Your settings, pairings and messages stay. Going from everyone to only you uninstalls NectarLink for the other accounts too, so Windows asks for an administrator; if you say no, everything stays as it was. When the PC has both, each account that has its own copy uses one at a time, and updating or uninstalling one leaves the other alone.

### On Linux

Open a terminal and run:

```bash
curl -fsSL https://github.com/offhive/nectarlink/releases/latest/download/install.sh | sh
```

It shows each step as it runs, and `sudo` asks for your password once. It:

1. Checks that your system can run NectarLink.
2. Downloads the package for your system (a `.deb` with apt on Ubuntu and Debian, an `.rpm` with dnf on Fedora or zypper on openSUSE, the tarball elsewhere) and checks it against the release's `SHA256SUMS.txt`. If it doesn't match, nothing is installed.
3. Installs it with the libraries and tools it needs, and adds NectarLink to your app menu.
4. Sets up the phone as a webcam: installs the `v4l2loopback` driver and loads it as **NectarLink Webcam**, now and at every start. On Fedora the driver comes from RPM Fusion, which the installer doesn't add for you; it tells you how. With Secure Boot on, it also tells you how to enroll the driver's key.
5. Lets the phone type and move the pointer: a udev rule gives the signed-in user access to `/dev/uinput`, as game controller drivers do. The `.deb` and `.rpm` bring that rule themselves.
6. Opens NectarLink's ports (7718, or the one it already uses, mDNS on 5353, and LocalSend on 53317) in ufw or firewalld, to your local network only. NectarLink takes 7718 the first time it starts and keeps its port from then on. If something else has 7718, it takes another, and **Connection Doctor** opens that one.

To leave out steps 4 and 6, end the command with `sh -s -- --no-extras` instead of `sh` (with the tarball, step 5 too). Without administrator rights (no `sudo` or `doas`, or an account that may not use them), it installs the tarball in your home folder and skips steps 4 to 6; `sh -s -- --user` does that on purpose.

It works on 64-bit Intel and AMD PCs and, from 0.1.7, on 64-bit ARM ones too, with the same systems (Ubuntu 24.04 or newer, Debian 13, Fedora 40 or newer), and picks the right package by itself. A 32-bit system on an ARM board can't run it.

You can also download a package from the GitHub Releases page yourself: `nectarlink_<version>_amd64.deb`, `nectarlink-<version>-1.x86_64.rpm`, `Nectarlink-<version>-x86_64.AppImage`, or `Nectarlink-<version>-linux-x86_64.tar.gz` (run its `install.sh`). On 64-bit ARM they're `nectarlink_<version>_arm64.deb`, `nectarlink-<version>-1.aarch64.rpm`, `Nectarlink-<version>-aarch64.AppImage` and `Nectarlink-<version>-linux-aarch64.tar.gz`. The AppImage adds itself to your app menu the first time it runs. If it doesn't open on an X11 desktop, install `libxkbcommon-x11-0` (Debian, Ubuntu, Mint) or `libxkbcommon-x11` (Fedora, Arch); up to 0.1.7 it also needs `libxcb-cursor0` or `xcb-util-cursor`. **Connection Doctor** in NectarLink's **Settings › Connection** finds anything still missing for the webcam, input or firewall and says how to fix it.

Each kind of install updates itself the same way it was installed.

#### Flatpak, from FlatPark

[FlatPark](https://flatpark.org/apps/org.nectarlink.desktop/) is a community Flatpak repository. Its maintainers package NectarLink for 64-bit Intel and AMD PCs from the `.tar.gz` on the GitHub Releases page:

```bash
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak remote-add --if-not-exists --user flatpark https://dl.flatpark.org/flatpark.flatpakrepo
flatpak install --user flatpark org.nectarlink.desktop
```

`flatpak update` brings new versions. A Flatpak runs in a sandbox, so some things differ from the other packages:

- The phone as a webcam, and the phone as a keyboard and mouse on X11, need access to all devices: `flatpak override --user --device=all org.nectarlink.desktop`. The webcam also needs the `v4l2loopback` driver, which you install yourself.
- Bluetooth, locking the PC from the phone and showing the phone your whole home folder need extra permissions too. FlatPark's page lists the command for each.
- Starting at login, **Send to** in the file manager and the phone's storage in the file manager don't work.
- It can't open your firewall. If the phone doesn't find the PC, allow UDP 5353 and NectarLink's own UDP port from your local network. The port is 7718 from 0.1.8 on, unless something else has it; up to 0.1.7 it's a free one that NectarLink picks once and keeps.

If something goes wrong with this package, tell [FlatPark](https://github.com/flatpark/flatpark/issues) first.

#### Other packages

On Arch there's [`nectarlink-bin`](https://aur.archlinux.org/packages/nectarlink-bin) in the AUR, by nagar and crux. On Debian and Ubuntu, `deb-get install nectarlink` works with [deb-get](https://github.com/wimpysworld/deb-get), by Martin Wimpress and its contributors, on 64-bit Intel and AMD PCs. The [Nix flake](../../README.md#with-nix) is our own. None of them sets up the webcam, and the AUR package and the flake don't open the firewall; **Connection Doctor** says what's missing.

### On macOS (preview)

1. Download `Nectarlink-<version>-macos-universal.dmg` from the project's GitHub Releases page and open it. One file runs on both Apple silicon and Intel Macs. Up to 0.1.6 it was `Nectarlink-<version>-macos-arm64.dmg`, for Apple silicon only.
2. Drag **NectarLink** onto **Applications**.
3. Open NectarLink from Applications. It isn't signed with an Apple Developer ID yet, so macOS stops it the first time with **"NectarLink" Not Opened**. Click **Done**, not **Move to Trash**. Then open **System Settings › Privacy & Security**, scroll down to the message about NectarLink, click **Open Anyway** there and once more in the question that follows, and enter your Mac's password.
4. When macOS asks whether NectarLink may find devices on local networks, choose **Allow**. Without it, no phone is found.

The Mac app doesn't update itself yet: quit it from the menu bar, then install a new version the same way, over the old one. If Finder says that NectarLink is in use, it's still running in the menu bar. macOS stops each new version once, so **Open Anyway** comes again.

After an update, macOS asks for your Mac's password before NectarLink may use its key in your Keychain, because it takes each version for a new app. Enter it and choose **Always Allow**: that key opens your pairings. With **Allow**, macOS asks again each time. If you chose **Deny**, click **Try again** in NectarLink. If another permission stops working, such as Accessibility for the mouse and keyboard, the switch in **System Settings › Privacy & Security** still belongs to the old version, even if it shows as on. Select NectarLink in that list, remove it with **−**, and add it again with **+**.

### On Android

1. Download `Nectarlink-<version>-android.apk` from the GitHub Releases page (or scan the QR code shown when Windows setup finishes, or in the PC walkthrough). It runs on every supported phone. `Nectarlink-<version>-android-arm64-v8a.apk` is the same app at about half the size, for phones with a 64-bit processor (nearly all since 2017); later updates pick the right one by themselves. With [Obtainium](https://github.com/ImranR98/Obtainium), you can [add NectarLink to it](https://apps.obtainium.imranr.dev/redirect?r=obtainium://app/%7B%22id%22%3A%22app.nectarlink%22%2C%22url%22%3A%22https%3A%2F%2Fgithub.com%2Foffhive%2Fnectarlink%22%2C%22author%22%3A%22offhive%22%2C%22name%22%3A%22NectarLink%22%2C%22additionalSettings%22%3A%22%7B%5C%22apkFilterRegEx%5C%22%3A%5C%22%5ENectarlink-%5B0-9.%5D%2B-android%5B.%5Dapk%24%5C%22%7D%22%7D) from your phone instead; it takes the same APK.
2. Open the downloaded APK and allow installation if Android prompts you. Because NectarLink supports full SMS/MMS messaging, call logs, notification actions, accessibility input, and optional `All files access` for mounting phone storage in File Explorer (permissions that Google Play restricts), the full app is distributed directly as a signed APK with built-in SHA-256 verified updates:
   - If Google Play Protect shows an unrecognized-developer prompt, tap **More details › Install anyway**.
   - Where Google Play Protect's **Enhanced Fraud Protection** is on (185 markets, including India), it blocks browser-sideloaded APKs that declare `READ_SMS`, `BIND_NOTIFICATION_LISTENER_SERVICE`, or `BIND_ACCESSIBILITY_SERVICE` without showing an **Install anyway** button. Install it from the PC over USB instead (below), or temporarily pause **Scan apps with Play Protect** in **Google Play Store › Profile icon › Play Protect › Settings (gear)** while installing the APK, then turn it back on.
3. Open **NectarLink** on your phone.

#### From the PC, over a USB cable

On the PC, open **Settings › Install on a phone**. It checks three things, live, and says what to do about any that isn't ready:

1. **Android's USB tools** (`adb`). NectarLink uses the ones already on the PC (Android Studio, a package manager or `PATH`). If there are none, **Download from Google** gets Google's platform-tools (about 8 MB), checks them against the SHA-1 Google publishes, and keeps only `adb` in NectarLink's own folder. Phones on a cable then connect through it too. Linux on ARM has no build from Google: install your distribution's `adb` package.
2. **The phone.** Plug it in with a data cable and turn on USB debugging (the page walks you through it), then tap **Allow** on the phone's **Allow USB debugging?** prompt. On Windows, the page says when the phone needs its maker's USB driver; on Linux, when it needs Android's udev rules.
3. **The app.** **Install** downloads the newest phone app on the PC's update channel from NectarLink's [own address](privacy-and-security.md#automatic-update-checks) (or its GitHub releases when that fails), checks its SHA-256, sends it straight to the phone and opens it. If the phone refuses (installs over USB turned off on Xiaomi phones, another build of NectarLink signed differently, no space, Play Protect), the page says why and what to do.

### Uninstalling

- **Windows:** open **Settings › Apps › Installed apps**, choose **NectarLink**, then **Uninstall**. This removes the app, its firewall rule, update task, shortcuts and Share sheet entry, and deletes its settings and pairings on this PC. A copy installed [only for you](#only-for-me) goes without an administrator; if you clicked **Allow** for the firewall, that one rule stays, as only an administrator can remove it. Files you received and voice recordings stay where they were saved. A [backup of texts and calls](messages.md#backing-up-texts-and-calls) is deleted too: to keep it, choose **Save as file** in **Settings › Messages** before you uninstall.
- **Linux:** run `curl -fsSL https://github.com/offhive/nectarlink/releases/latest/download/install.sh | sh -s -- --uninstall`. This removes the app however it was installed, its webcam, input and firewall settings, its menu entry and starting with your computer. Your settings and pairings stay in `~/.local/share/Nectarlink`; delete that folder to remove them too, but look first whether it has an **Unsaved files** folder: those never reached your phone. An AppImage is removed by deleting the file.
- **macOS:** turn off **Start at login** in **Settings**, quit NectarLink and move it from Applications to the Trash. Your settings and pairings stay in `~/Library/Application Support/Nectarlink`; delete that folder to remove them too. A cache in `~/Library/Caches/Nectarlink` and the key `app.nectarlink.identity` in **Keychain Access** stay as well, and can go once that folder is gone.
- **Android:** uninstall it like any other app.

## First-Run Setup Walkthrough

When you open NectarLink for the first time on a new installation, a guided walkthrough sets up your device in a few short steps. You can go back or skip any optional step, and if you close the app midway, it resumes where you left off. You can also reopen the walkthrough at any time from **Settings › Help and about** on either device.

### PC Walkthrough Steps

<p align="center">
  <img src="images/walkthrough-pc.png" alt="First-run setup walkthrough on Windows" width="760">
</p>

1. **Welcome**: Introduces NectarLink and how your phone and PC work together.
2. **Privacy**: What stays on your devices, how the connection is encrypted, and what's sent (a daily count you can turn off).
3. **Install the Phone App**: A QR code of the download page for the phone's camera, or **Install over USB** with a cable.
4. **Pair**: Displays your PC's live pairing QR code and listens for nearby phones or USB connections. Look for a check mark in your theme's color when the phone pairs.
5. **What's Shared**: Switches for what your first phone and this PC share. What you turn off here is off from the moment the phone pairs. What starts off (seeing this PC's screen, controlling this PC, opening this PC's folders) can be turned on once a phone is paired. Each feature's section in **Settings** changes it later.
6. **Optional PC Setup**: Checks that notifications are allowed, whether NectarLink starts with your PC, and the firewall and network through the `Connection Doctor`.
7. **Done**: Opens the in-app **Features Guide**, which shows every feature, its live availability for your paired phone, and a **Show me** button that navigates straight to each control.

<p align="center">
  <img src="images/features-guide-pc.png" alt="In-app Features Guide on Windows" width="760">
</p>

### Android Walkthrough Steps

<p align="center">
  <img src="images/walkthrough-android.png" alt="First-run setup walkthrough on Android" width="320">
  <img src="images/features-guide-android.png" alt="In-app Features Guide on Android" width="320">
</p>

1. **Welcome**: Introduces the companion app.
2. **Permissions**: One at a time, each with what it's for. Once you allow one, the next comes by itself; **Next** passes one over (the Google Play build has **Accept** and **Not now** where a permission shares something with your PCs). Allow only what you use, and change any of them later in Settings:
   - **Notifications**: See, dismiss and reply to phone notifications on your PC, and control media.
   - **Unrestricted battery**: Keeps your phone reachable when the screen is off.
   - **Calls**: See incoming calls on your PC, answer or decline them, and dial.
   - **Messages**: Read and send SMS and MMS from your PC. Names need Contacts, which you allow separately.
   - **Photos**: Browse your photos on your PC.
   - **Phone storage on your PC**: Browse the phone's folders from your PC.
   - **Assist**: Control the mirrored screen with your PC's mouse and keyboard.
3. **Pair**: Scans the QR code shown on your PC or connects using a 6-digit nearby code.
4. **Choose a Power Level**: Explains `Standard`, `Assist`, and `Elevated` so you can pick the level of integration you prefer.
5. **Done**: Takes you to the Home screen and links to the in-app **Features Guide**. The Google Play build also has the switch for the daily count here, off to start with.

> **Note on Android 13 and newer ("Restricted settings")**: When you install an APK outside an app store on Android 13 or newer, Android initially grays out the **Notification access** and **Accessibility** switches as a security precaution. If a switch is grayed out, tap **App info** inside NectarLink's prompt (or open Android's **Settings › Apps › NectarLink**), tap the three-dot menu in the top-right corner, tap **Allow restricted settings**, verify with your screen lock, and return to NectarLink.

## Pairing Your Phone and PC

NectarLink supports three ways to `pair` your phone and PC. All three methods establish the same mutual Ed25519 cryptographic trust and end-to-end encrypted QUIC session.

<p align="center">
  <img src="images/pairing.png" alt="Pairing a phone by scanning the QR code shown on the PC" width="760">
</p>

### Method 1: Scan the QR Code (Fastest on Wi-Fi)

1. On your PC, open NectarLink. If no phone is paired yet, click **Pair a phone** on Home. Otherwise, go to **Settings › Devices** and click **Pair a new device**.
2. On your phone, open NectarLink and tap **Pair a PC** on Home (or **Pair a device** in **Settings**) and scan the code (or point your phone's built-in camera app at the QR code on the PC screen).
   With another camera app, the phone asks first and then both devices show a 6-digit code to compare, as in Method 2.
3. The QR code contains your PC's public key, local IP addresses, and a one-time 128-bit cryptographic secret (`s`) that expires after 5 minutes. Both devices verify the HMAC-SHA256 proof and complete pairing immediately. If the phone can't reach the PC, both say what to do: see [Pairing says the PC can't be reached](troubleshooting.md#pairing-says-the-pc-cant-be-reached).

### Method 2: 6-Digit Nearby Code (No Camera Needed)

1. Make sure both your phone and PC are on the same Wi-Fi or local network.
2. Open the pairing screen in NectarLink on your PC.
3. On your phone, tap **Pair nearby instead** and select your PC's name from the discovered list.
4. Both screens display a 6-digit verification code derived via HMAC-SHA256 from both devices' committed random nonces and Ed25519 public keys over the TLS 1.3 pairing session.
5. Verify that the 6 digits match on both screens, then click **Codes match** on the PC and tap **Codes match** on the phone. If the numbers do not match, tap **They don't match** to abort the connection.

### Method 3: Plug in a USB Cable (Auto-Pair)

If you have USB debugging (`adb`) enabled on your phone, NectarLink detects the phone as soon as you plug it into your PC with a USB cable. USB needs Android's `adb` on the PC: **Settings › Install on a phone** can download Google's platform-tools for you, or install them yourself so `adb` is on your `PATH`. When NectarLink starts and no adb server is running, it starts one, so a restart needs nothing from you.

adb's server has no sign-in of its own: while it runs, every account on the PC can use it to reach the phones you've allowed USB debugging for. On a PC you share, turn off **Use USB debugging** in **Settings › Connection** if you don't need the cable. NectarLink then doesn't start the server; one that's already running stops with `adb kill-server` or a restart of the PC.

<p align="center">
  <img src="images/usb-autopair.png" alt="USB auto-pair confirmation with 6-digit verification code on PC" width="760">
</p>

1. Connect your phone to your PC with a USB data cable and approve the Android **Allow USB debugging** prompt on your phone if asked.
2. NectarLink sets up a local loopback tunnel over USB and automatically opens the 6-digit confirmation prompt on both the PC and the phone.
3. Confirm that the 6-digit code matches on both screens and accept on both devices.
4. Once paired, NectarLink uses the high-speed USB connection (`On USB`) whenever the cable is plugged in and switches to Wi-Fi automatically when you unplug it. With a version before 0.1.8 on one of the two, the connection can stay on Wi-Fi with the cable in, and NectarLink then says Wi-Fi.

If you turn on **USB tethering** on the phone, NectarLink connects through that network as well, and picks between it and `adb` as it connects. When the connection goes over the tethering, Home says **USB network**. Android's USB tethering also shares the phone's mobile data with the PC, so leave it off unless you want that. **Connection Doctor › Test the connection** shows the round trip and speed of the way you're connected, to compare the two.

The phone pairs this way, without its pairing screen open, only with a PC that reached it through `adb`: the PC first hands it a one-time key over `adb`, which other apps on the phone can't do. If you decline or the pairing fails, the phone pairs over USB only with its pairing screen open for the next few minutes: open **Pair with your PC** on the phone and plug the cable in again, or pair by QR code. A PC on NectarLink 0.1.6 or older doesn't hand over that key, so the phone pairs with it over USB only with its pairing screen open; update the PC, or pair by QR code or the 6-digit code.

### Several Devices

The device at the bottom of the sidebar, above the **+** button, is the one the pages show; click it to pick another. To keep the ones you use most a click away, pin them: open that list and click the pin next to a device, or turn on **Pin to the sidebar** in **Settings › Devices**. Pinned devices stand in the sidebar in your order, each with a dot that shows whether it's connected and a count of what's new on it. A long name takes two lines when there's room, and the whole name is in its tooltip. Drag one to change the order, or focus it and press `Ctrl+Shift+Up` or `Ctrl+Shift+Down` (`Cmd` on a Mac). Right-click one, or press `Shift+F10`, to move or unpin it. Devices that aren't pinned are under **More**, which stands for the device the pages show when that one isn't pinned.

With two or more devices paired, they're also beside the page's title at the top of the window, on the pages that are about one device: click one to switch. On **Notifications** they filter the list, with **All phones** first. When they don't all fit, the rest are behind a button such as **+2**.

In a shorter window the pinned devices drop their names (hover one to see its name and whether it's connected), and when even that doesn't fit, the last ones move to the top of the **More** list. Up to 8 devices can be pinned. Unpairing a device unpins it.

The list of devices also shows each connected device's battery, with a bolt while it charges. When it's low (20%, or the phone's own lower limit from **Battery limit alerts**), the battery is filled in and has a **!** before the number. To see every connected device's battery without opening NectarLink, rest the pointer on the tray icon or right-click it. The menu shows each connected device that reports a battery level and says when it’s charging.

### Reordering Sidebar Pages

You can arrange the page buttons in the left rail (**Notifications**, **Messages**, **Calls**, **Photos**, **Apps**, **Deck** and **Guide**) to match how you use the app. **Home** stays first and **Settings** stays last.

- **Drag** a page button (or press and hold it, then drag) to a new spot; the other buttons slide aside and a highlight marks where it will land. Let go away from the rail, or press `Esc`, to cancel.
- **Keyboard:** focus a page button and press `Alt+Up` or `Alt+Down` (`Option` on a Mac), or `Ctrl+Shift+Up` / `Ctrl+Shift+Down`.
- **Menu or sheet:** right-click any button in the rail (or press `Shift+F10` or the Menu key) to move it up or down, open **Reorder pages…**, or pick **Reset order**. **Settings › Appearance › Sidebar pages** has **Edit pages** and **Reset order** as well.

Your order is saved across restarts and applies in every theme and compact rail height, separate from pinned devices.

To hide a page you don't use, turn off its switch in **Reorder pages…** (or **Settings › Appearance › Sidebar pages › Edit pages**). Its button leaves the rail, and the page still opens from the Command Palette and links. **Home** and **Settings** always stay.

### Bluetooth When There's No Network

A phone and PC that are already paired in NectarLink can keep notifications, texts, calls (without their sound), clipboard text and quick settings going over Bluetooth when there's no Wi-Fi, data or cable. Files, mirroring, the webcam and other heavy features wait for a network. It's on Windows and Linux; not on Mac yet.

1. Turn on **Bluetooth when there's no network** on both devices: on the phone in **Settings › Connection**, on the PC in **Settings › Connection**. On the phone, allow **Nearby devices** when Android asks, and let it turn Bluetooth on. The PC turns its own Bluetooth on.
2. If the line under the switch says the devices aren't paired over Bluetooth yet, pair them once: tap **Pair over Bluetooth** on the phone and keep that screen open, then click **Pair over Bluetooth** on the PC, add a Bluetooth device there and pick your phone. Confirm the same code on both.

The line under each switch then says where the link stands: **Ready for when there's no network** while the devices are connected another way, **Waiting for the PC** on the phone or **Waiting for the phone** on the PC while the other one is out of reach, or **Connected over Bluetooth**. When something's missing it says what, with a button to fix it. After the link drops, or Bluetooth comes back on, the PC tries again within a few seconds, then less often while the phone stays away. NectarLink has to be running on the phone: if you quit it from its notification, the PC can't reach it until you open it again.

### Only Bluetooth

Where a phone and PC may not use Wi-Fi together, as in some offices, they can do with Bluetooth alone. First set up the link above, on both devices. Then turn on **Bluetooth only** on one of them: on the PC on the phone's card in **Settings › Devices**, or on the phone on the PC's page in **Settings**.

- From then on that phone and that PC connect over Bluetooth and no other way: no Wi-Fi, mobile data, relay or USB cable, also when one is there. Your other devices connect as before.
- It carries what the link above does. Files and copied pictures wait, and photos, mirroring, the webcam, **Phone as speaker**, the gamepad, moving the PC's mouse from the phone, and waking or unlocking the PC from it don't work until you turn it off.
- It's one setting for the two: once they're connected over Bluetooth, the other device has it on as well, and you can turn it off on either.
- If Bluetooth doesn't connect them after all, turn it off where you turned it on. When it's already on for both and they can't meet over Bluetooth any more, turn it off on each. Until then, the one where it's off says that it's still on for the other.
- Before you go back to a version older than 0.1.9 on one of them, turn it off. If you already went back, turn it off on the other one.
- **USB only** on the phone and **Bluetooth only** exclude each other, and **Bluetooth when there's no network** stays on while a device needs it.
- Pairing goes over a network or a cable, never over Bluetooth. Pairing the two again turns **Bluetooth only** off.
- It needs NectarLink 0.1.9 or newer on both. A Mac, an iPhone and a second PC have no such link.

While the phone is out of reach the PC looks for it less and less often, at most every five minutes, and the phone only listens.

## Choosing an Android Power Level

Android groups app capabilities into tiers of system access. NectarLink is designed so that everyday features work out of the box at the `Standard` level, while power users can opt into `Assist` or `Elevated` without rooting their phone.

### Comparison of Power Levels

| Feature or Capability | `Standard` (Default) | `Assist` (Accessibility) | `Elevated` (Wireless Debugging / ADB) |
| :--- | :--- | :--- | :--- |
| **Setup required** | Ordinary Android permissions | Turn on from NectarLink, which opens Android Accessibility | One-time Wireless Debugging pairing on phone (or USB `adb`) |
| **Notifications, inline reply, actions, dismiss sync** | Yes | Yes | Yes |
| **Sensitive notification text & OTPs on Android 15+** | Hidden by Android OS | Hidden by Android OS | **Enabled** (`RECEIVE_SENSITIVE_NOTIFICATIONS`) |
| **SMS, MMS, Unified Conversations, Calls, Contacts, Photos** | Yes | Yes | Yes |
| **File transfers, Folder sync, Phone storage in Explorer** | Yes | Yes | Yes |
| **PC-to-phone clipboard sync** | Automatic | Automatic | Automatic |
| **Phone-to-PC clipboard sync** | Manual (Quick Settings tile, share sheet, or app button) | Manual (Quick Settings tile, share sheet, or app button) | **Automatic in the background** |
| **Screen mirroring (view video & audio on PC)** | Yes (Android prompts each time) | Yes (Android prompts each time) | **No Android prompt** (`PROJECT_MEDIA` granted automatically); NectarLink asks until you tap **Always allow this PC** |
| **Control phone from PC mouse & keyboard during mirroring** | View-only | Tap, swipe, scroll, basic text entry | **Real-time touch dragging, XInput gamepad, stylus pressure/tilt** |
| **Turn off physical phone screen while mirroring** | No | No | **Yes** |
| **Phone apps in individual PC windows (`app window`)** | No | No | **Yes** (Android 11+) |
| **In-call mute, hold, speakerphone & keypad from PC** | Answer, decline, hang up, volume | Answer, decline, hang up, volume | **Yes** (Android 12+) |
| **Phone controls on PC Home** | Volume, ringer mode, flashlight (plus DND and brightness with their settings toggles) | Same as `Standard` | **Adds Wi-Fi and Bluetooth toggles** (and auto-grants DND and brightness permissions) |

### Trade-Offs to Know

- **`Standard`** requires the least setup and grants NectarLink zero input-injection or shell capabilities. Its only limits come from Android OS rules: background apps cannot read the clipboard automatically, Android shows a confirmation dialog each time screen mirroring starts, and mirroring is view-only.
- **`Assist`** takes about 30 seconds to turn on: tap **Allow** under **Assist** in NectarLink's **Settings › Power and permissions**, then turn on **NectarLink: control from your devices** in the Accessibility settings that open. Start from NectarLink: while `Assist` is off, NectarLink hides it from Android so other apps (banking apps, for one) don't see it, and Android's Accessibility settings list it only after NectarLink opens them. It lets your PC mouse and keyboard, or your other phone or tablet, tap, swipe, and type on the mirrored screen. Because Android's Accessibility gesture API dispatches completed strokes rather than live pointer streams, dragging (such as long-press drag-and-drop) is discrete rather than continuous.
- **`Elevated`** runs a small, open-source companion process (`app.nectarlink.android.elevated.InputServer`) inside Android's `shell` user (`UID 2000`) via Android's built-in Wireless Debugging. It gives NectarLink the same capabilities as desktop `scrcpy`, plus background clipboard sync and `app window` streaming, without needing a PC cable or root. Only NectarLink itself can talk to the helper: on every connection the two check each other with a random token made when the helper starts.

### How to Enable `Elevated` on Your Phone (Wireless Debugging)

You can set up `Elevated` directly on your phone in about two minutes on Android 11 or newer:

<p align="center">
  <img src="images/wireless-debugging.png" alt="Setting up Elevated mode via Wireless Debugging in NectarLink for Android" width="760">
</p>

1. Open **NectarLink** on your phone and go to **Settings › Power and permissions**.
2. Under **Elevated**, tap **Set up**.
3. If **Developer options** is not enabled on your phone yet, open Android's **Settings › About phone** and tap **Build number** 7 times until Android confirms you are a developer.
4. Tap **Open Developer options** in NectarLink. Scroll down to **Wireless debugging**, turn the switch **On**, and tap the words **Wireless debugging** to open its sub-screen.
5. Tap **Pair device with pairing code**. A dialog appears showing a 6-digit Wi-Fi pairing code.
6. Do not close that dialog. Pull down the notification shade at the top of your screen, find NectarLink's **Pair NectarLink with Wireless debugging** notification, tap **Enter code**, type the 6-digit code, and send it.
   If the notification shows no field to type in (some Xiaomi tablets on MIUI 13 do this), tap **Type in app** instead. Settings drops the code when another window covers it, so on a tablet put Settings and NectarLink side by side in split screen first, or tap **Open Settings beside this** in NectarLink's code box, then open the pairing code again and type it there.
7. NectarLink pairs with Wireless Debugging and starts the `Elevated` helper immediately. After this one-time pairing, NectarLink automatically restarts `Elevated` in the background whenever you reconnect to Wi-Fi or reboot your phone.

**On Xiaomi, Redmi and POCO phones**, also turn on **USB debugging (Security settings)** in **Developer options**. Without it, the phone ignores taps and typing from your PC, even though mirroring works.

### Alternative: Automatic `Elevated` via USB Cable

This needs `adb` running on the PC, as in [Method 3](#method-3-plug-in-a-usb-cable-auto-pair).

If you connect your phone to your PC with a USB cable and have **USB debugging** enabled in Developer options, NectarLink on your PC can start the `Elevated` helper on your phone over `adb` automatically without needing the Wi-Fi pairing code step. If you turned `Elevated` off before, or have NectarLink from Google Play, tap **Set up** under **Elevated** on the phone first. When apps can't open in windows and the PC has no `adb`, the **Apps** page says so, and **Set up USB** there opens the page that gets it.

While the cable is in, the phone keeps to it: it asks the PC before Wireless debugging, even when it's also set up for Wireless debugging, and Wi-Fi coming on or going off doesn't move `Elevated` off the cable. The helper runs until you unplug the phone, turn `Elevated` off or quit NectarLink on the PC. When you unplug the phone and the connection goes on over Wi-Fi, a mirrored screen or app window stands still for a few seconds until `Elevated` has started through Wireless debugging, Shizuku or root, then goes on in the same window. An app in a window opens anew. **Stop** and **Close all** on the phone work meanwhile. If `Elevated` can't start another way within 15 seconds, app windows close, and a mirrored screen ends, unless NectarLink is open on the phone and Android shares it without asking.
