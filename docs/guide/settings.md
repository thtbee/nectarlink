# Settings Reference

This page explains every setting in the PC app (Windows and Linux) and the Android app one by one, including its exact in-app label, default value, and what changing it does.

<p align="center">
  <img src="images/settings-appearance.png" alt="Categorized two-pane Settings screen in NectarLink for Windows" width="760">
</p>

## Windows 11 App Settings

On Windows, **Settings** uses a two-pane layout with 14 categories in the left navigation rail (or a scrollable top pill bar when the window is narrower than 680 pixels). Preferences are stored atomically in `%LOCALAPPDATA%\Nectarlink\desktop-settings.json`, while per-device permissions live in your local SQLite database (`nectarlink.db`).

---

### 1. Appearance

Controls the visual theme, light/dark mode, accent palette, OLED black surfaces, and Windows 11 Mica backdrop.

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Theme** | `Hive`, `Bloom` (default), `Glass`, `Graphite`, `Fluent` | Selects the visual style. **Hive** is honey on charcoal (dark) or warm wax (light), with a living honeycomb behind the whole window that grows from the logo, breathes, and sends soft pulses of light; its colors are fixed, so the color options below are hidden. **Bloom** uses soft, tinted Material You surfaces. **Glass** renders translucent cards over the Windows backdrop, each with a lit glass rim: a specular edge from the top left, a softer reflection at the bottom right, and a faint inner glow. **Graphite** uses high-contrast monochrome ink-on-paper surfaces. **Fluent** looks like Windows 11's own apps: Mica behind everything, Segoe UI Variable, Windows' controls and your Windows accent color, so the color options below are hidden and Mica is always on (on Windows 10 and Linux it uses solid colors). |
| **Mode** | `System` (default), `Light`, `Dark` | Follows Windows 11's system light/dark mode or locks NectarLink to Light or Dark. |
| **Color** *(shown in Bloom and Glass)* | **Wallpaper** (default), **Honey**, **Lavender**, **Ocean**, **Sage**, **Black**, **Media artwork**, or **Phone color pills** | Picks the accent seed color. **Wallpaper** extracts colors from your desktop wallpaper. **Media artwork** dynamically adapts the app's palette to the album art of whatever song is currently playing. **Phone color pills** sync live with each paired phone's Material You wallpaper palette. |
| **Pure black (AMOLED)** | **Off** (default) | Shown inline as an **AMOLED** pill when the **Black** color swatch is selected in Bloom/Glass, or as a dedicated row in **Graphite Dark**. Replaces dark gray backgrounds with pure `#000000` black for OLED monitors. |
| **Animated comb** *(Hive)* | **On** (default) | Lets Hive's honeycomb breathe and pulse. It also holds still while animations are off in Windows, while energy saver is on, and while the window isn't in front. Shown in place of **Mica backdrop**, which Hive doesn't use. |
| **Mica backdrop** | **On** (default) | Uses Windows 11's native Desktop Window Manager (DWM) Mica material to subtly tint the window background with your desktop wallpaper. |

---

### 2. General

Controls startup behavior, the system tray, `Nectar Island`, battery notifications, and clipboard automation.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Start with Windows** | **On** for installed copies | Launches NectarLink quietly in the Windows system tray when you sign in to your PC. |
| **Stay in system tray** | **On** | Keeps NectarLink running in the system tray (unloading the UI window to ~5 to 10 MB working set) when you close the main window, so your phone stays connected. When turned off, closing the window quits the app completely. On macOS the Dock icon goes too, and the menu bar icon stays. |
| **Tray icon** | **Color**, and **One color** on macOS | The tray icon as the colored tile, or in one color: white or black to match the taskbar on Windows or the menu bar on macOS, or the panel's colors where the desktop recolors tray icons, as KDE Plasma does. |
| **Tray left-click** *(Windows and Linux)* | **Open NectarLink** | Left-clicking the tray icon opens the main window, or shows and hides the **Now playing** flyout. Right-click always opens the tray menu, which has **Now playing** too. |
| **Tray middle-click** *(Windows and Linux)* | **Nothing** | Middle-clicking the tray icon does nothing, plays or pauses what's playing (the phone first when both play), or shows the flyout. |
| **Tray hover** *(Windows)* | **Off** | Shows the **Now playing** flyout after a short pause over the tray icon, without taking focus. It replaces the icon's tooltip. |
| **Tray mouse wheel** *(Windows)* | **Nothing** | Scrolling over the tray icon changes the volume of what's playing, 5% per notch, the phone first when both play. |
| **Plain Now playing** | **Off** | Now playing on Home and in the tray flyout keeps the app's own colors, with no glow from the artwork behind it. In the flyout the card takes a calm surface with a touch of your accent color. Graphite already looks this way. |
| **Player order** | **Automatic** | The order of this PC's player buttons on the **Now playing** card: as Windows or Linux lists them (**Automatic**), by name (**A to Z**), or your own (**Custom**). With **Custom**, drag a button on the card to move it, or focus it and press `Ctrl` with the left or right arrow; NectarLink remembers the order, and players it hasn't seen yet go at the end. |
| **Play one at a time** | **Off** | Pressing Play in NectarLink (Now playing on Home, the tray flyout, Nectar Island) pauses everything else playing on this PC and your phones. Players you start in their own apps aren't affected. |
| **Nectar Island** | **Off** | Shows a compact pill at the top center of your primary monitor during active phone events. Automatically hides during full-screen games/videos or Windows Do Not Disturb. |
| **Island triggers** *(shown when Nectar Island is On)* | **Calls**: On, **Transfers**: On, **Media**: On, **Alerts**: Off | Toggles which phone events expand `Nectar Island`: incoming/active **Calls**, active file **Transfers**, now-playing **Media**, and phone notification **Alerts** (including OTPs, timers, and recordings). |
| **Battery alerts** | **On** | Shows a desktop notification when a connected phone's battery drops low or reaches a full charge. The other way round, the phone says when a connected laptop's battery drops to 15% unplugged, once until it's charged again; turn that off in Android's notification settings for NectarLink (**PC battery**). |
| **Sync clipboard** | **On** | Automatically sends text and images copied on this PC (`Ctrl+C`) to connected phones and paired PCs. |
| **Clipboard follows control** | **On** | Sends the PC clipboard to the phone when you start controlling it: the mouse moves into its mirror window, or a remote control session starts. |
| **Sync read state with the phone** | **Off** | When you read an SMS conversation on your PC it is marked read on the phone too, so the phone's unread count and notification match. NectarLink presses the messaging app's own **Mark as read** button on the conversation's notification (needs notification access), and dismisses the notification if the app has no such button. With `Elevated` it also marks the texts read in the phone's messages directly. Nothing happens when the conversation has no notification on the phone and `Elevated` is off. (**Mark as unread** is its own ask, and reaches the phone's messages with `Elevated` whatever this setting is.) |
| **Copy one-time codes** | **Off** | Automatically copies 4-to-8-digit verification codes detected in incoming phone notifications and SMS messages onto your PC clipboard. |
| **Clear copied codes** *(with Copy one-time codes on)* | **On** | Takes a code that was copied automatically off the clipboard again after 45 seconds. Only that copy goes: if anything was copied meanwhile, even the same code again, the clipboard is left alone. On Linux this needs a Wayland desktop that lets apps use the clipboard in the background, such as KDE Plasma or Sway; elsewhere the code stays. |
| **Copy received files** | **On** | Automatically places small incoming files received from your phone onto the Windows clipboard (`CF_HDROP`) so you can press `Ctrl+V` to paste them anywhere. |
| **Suggest clipboard actions** | **On** | Offers one-click context chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when a web link, street address, phone number, parcel tracking number, or email address arrives from your phone's clipboard. |

---

### 3. Devices

Lists your paired phones (with a device selector pill bar at the top when more than one phone is paired), a **Pair a new device** button, an **Unpair** button, and 20 per-device feature permission toggles grouped into three sections.

<p align="center">
  <img src="images/settings-devices.png" alt="Per-device feature permission toggles in Settings › Devices on Windows" width="760">
</p>

#### Group A: Calls, messages & notifications

| Per-Device Toggle | Default | What It Controls for the Selected Phone |
| :--- | :--- | :--- |
| **Notifications** (`notifications`) | **On** | Receiving phone notifications on the PC, inline replies, action buttons, and optional PC-to-phone notification forwarding. |
| **Messages** (`messages`) | **On** | Syncing SMS/MMS conversations and Unified Conversations, and sending text or MMS replies from the PC. |
| **Calls** (`calls`) | **On** | Incoming call banners, caller ID, recent call history, dialing from the PC, and in-call controls. |
| **Contacts** (`contacts`) | **On** | Syncing phone contacts and avatars for Calls and Messages. |

#### Group B: Files, photos & clipboard

| Per-Device Toggle | Default | What It Controls for the Selected Phone |
| :--- | :--- | :--- |
| **Clipboard** (`clipboard`) | **On** | Sharing copied text, HTML, images, and files between this PC and the selected phone. |
| **Open links from this phone** (`links`) | **On** | Opening the web links and map locations this phone sends in your browser. Turned off, the phone hears that links are off for it here. |
| **Files** (`files`) | **On** | Sending and receiving files, folders, and `Handoff` links/documents. |
| **Photos** (`photos`) | **On** | Browsing the phone's camera roll, screenshots, and albums in the **Photos** page and receiving new photo alerts. |
| **Voice recordings** (`recordings`) | **On** | Receiving voice notes recorded on the phone. |
| **File Explorer integration** (`storage`) | **Off** | Mounting the phone's storage under `%USERPROFILE%\Nectarlink\<Phone name>` via Windows Cloud Files (includes an **Open** button when enabled), and allowing the phone to browse shared PC folders when **Your PC in your pocket** is also turned on. |
| **Remote PC file access** (`remote_files`) | **Off** | Allowing storage browsing when the phone and PC are connected over mobile data / relay (**Connect over mobile data**) rather than your local Wi-Fi network. |

#### Group C: Screen, camera & control

| Per-Device Toggle | Default | What It Controls for the Selected Phone |
| :--- | :--- | :--- |
| **Media controls** (`media`) | **On** | Showing now-playing media and transport controls in both directions, and streaming PC audio via **Phone as speaker**. |
| **Phone controls** (`toggles`) | **On** | Viewing and changing the phone's volume, ringer mode, Do Not Disturb, flashlight, brightness, Wi-Fi, and Bluetooth from PC Home. |
| **Screen mirroring** (`mirroring`) | **On** | Mirroring the phone's screen and opening phone apps in windows (`app window`) on this PC. |
| **Share PC screen to phone** (`pc_mirror`) | **Off** | Allowing this phone to view this PC's screen (reverse mirroring) without showing a one-time consent dialog on every session. |
| **Webcam** (`webcam`) | **On** | Using this phone's camera as a webcam and triggering Continuity Camera photo/document captures. |
| **Phone as microphone** (`mic`) | **On** | Using this phone's microphone on this PC. Starting it from the PC still needs a tap on the phone. |
| **Lock, sleep & wake PC** (`pc_actions`) | **On** | Allowing this phone to lock or sleep this PC and receive its MAC addresses for Wake-on-LAN. |
| **Remote mouse, keyboard & Deck** (`remote_input`) | **Off** | Allowing this phone to move the PC cursor, type keystrokes, use presentation controls, and press standard `Deck` tiles. |
| **Run Deck shell commands** (`commands`) | **Off** | Allowing this phone to trigger `Deck` tiles that execute custom shell commands on this PC. Only enable for a phone you trust. |

---

### 4. Camera & Audio

Configures **Phone as speaker**, call media pausing, the **NectarLink Webcam** virtual camera add-on, and live camera stream settings.

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Stream PC audio to phone** | **Off** (default) | Streams real-time Windows system audio (uncompressed 16-bit stereo) to your connected phone so you can listen through your phone's speakers or headphones. |
| **Pause media during calls** | **On** (default) | Automatically pauses media playing on this PC when your phone rings or is in an active call, and resumes when the call ends. |
| **Ring sound** | Default sound, or a file you pick | What plays when your phone rings this PC to find it. **Choose file** picks a WAV, MP3, OGG or FLAC file (WAV, MP3, FLAC, AIFF or M4A on a Mac). **Play** tries it for five seconds, and **Use default** goes back to the system alarm sound. If the file is moved or won't play, the default sound rings instead. |
| **Virtual camera add-on** | **Set up** / **Remove** | Registers or unregisters `nectarlink_vcam.dll` with Windows 11 Media Foundation (requires a one-time Administrator prompt) so **NectarLink Webcam** appears in Zoom, Teams, Meet, and OBS. |
| **Phone** *(shown when more than one phone is paired)* | First paired phone | Picks which paired phone provides the webcam video feed. |
| **Camera** | `Back` (default), `Front` | Selects the phone's rear or front camera lens. |
| **Mirror image** | **Off** (default) | Flips the webcam video horizontally. |
| **Resolution** | `720p` (default), `1080p`, `4K` | Sets the vertical resolution (`720`, `1080`, or `2160`) of the webcam video stream at 30 fps. |
| **Start webcam / Stop webcam & Preview** | Live 16:9 preview | Starts or stops the webcam stream and displays a live preview directly inside Settings. |

---

### 5. Notifications

Configures Do Not Disturb synchronization, PC-to-phone notification forwarding, Windows Quiet Hours, and per-app notification rules.

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Follow phone Do not disturb** | **Off** (default) | Mutes Windows notification popups on this PC whenever your phone is in Do Not Disturb mode (notifications still wait quietly in the NectarLink feed). |
| **Don't receive while your phone is away** | Set on each phone | Read-only: what the phone is set to (**Set on <phone>: On** or **Off**). **Ask on phone** opens the setting on the phone. See [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc). |
| **Forward PC notifications** | **Off** (default) | Sends the PC's alerts to connected phones. On Linux, other apps' desktop notifications; on Windows and macOS, only your automations' alerts. See [Forwarding PC Notifications](notifications.md#forwarding-pc-notifications-to-your-phone-optional). |
| **Quiet hours** | **Set a schedule** button | Opens Windows 11 **System › Notifications** settings to configure automatic Focus / Do Not Disturb schedules. |
| **Per-app notification rules** | `Show` (default), `No pop-ups`, `Hide` | For every phone app that has posted a notification: **Show** displays both Windows popups and feed cards; **No pop-ups** keeps alerts in the NectarLink feed without desktop popups; **Hide** blocks that app's notifications completely. |

---

### 6. Files & Sync

Configures File Explorer integration, PC folder sharing, LocalSend, voice recording output, and automatic folder synchronization.

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **File Explorer Send to** | **On** (default) | Adds your paired phones to the right-click **Send to** menu in Windows File Explorer. |
| **Your PC in your pocket** | **Off** (default) | Shares your PC's `Downloads`, `Documents`, `Desktop`, `Pictures`, and `NectarLink Shared` folders with paired phones that have **File Explorer integration** enabled. |
| **LocalSend on local network** | **Off** (default) | Enables the built-in LocalSend v2.1 client and server (UDP/TCP port `53317`) to send and receive files with nearby LocalSend devices on your Wi-Fi network without pairing. |
| **Save received files in** | `Downloads\Nectarlink` (default); **Choose folder** / **Reset to default** | The folder files from your devices are saved in. If the folder you chose isn't there or can't take files, they go to `Downloads\Nectarlink` and NectarLink tells you once. Mirror screenshots and recordings stay in `Downloads\Nectarlink`. |
| **Open files shared from the phone** | **Off** (default) | When you share a single photo or document from the phone, opens it in its default Windows app as soon as it arrives. When off, the file is saved in the folder for received files without opening anything. |
| **Voice recordings** | Format: `M4A` (default), `MP3`, `WAV`, `FLAC`; Folder: **Choose folder** / **Reset** | Sets where incoming voice notes from your phone are saved (`Documents\Nectarlink Recordings` or `Downloads\Nectarlink` by default) and automatically converts them to MP3, WAV, or FLAC if selected. |
| **Synced folders** | **Sync now**, **Add folder**, per-rule toggle, **Edit** & **Remove** | Configures automatic folder sync rules: **Phone to PC**, **PC to phone** or **Both ways** (keeping conflict copies), with BLAKE3 integrity verification. See [Automatic Folder Sync](files-and-transfers.md#automatic-folder-sync). |

---

### 7. Shortcuts & Rules

Configures global Windows keyboard shortcuts and trigger-action automation rules.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Command palette** | `Ctrl+Alt+Space` | Global Windows shortcut to open the `Command Palette` from any app. Click the box and press a new key combination to change it, or click **Reset**. |
| **File shelf** | `Ctrl+Alt+S` | Global Windows shortcut to slide out the `Shelf` edge panel. |
| **Take photo** | `Ctrl+Alt+C` | Global Windows shortcut to trigger Continuity Camera in Photo mode on your phone. |
| **Scan document** | `Ctrl+Alt+D` | Global Windows shortcut to trigger Continuity Camera in Document Scan mode on your phone. |
| **Type latest code** | **Off** (`Ctrl+Alt+O` once on) | Types the newest one-time code that arrived in the last 2 minutes into the field you're in, once you let go of the shortcut's keys. It types the digits, so the clipboard isn't touched. Turn it on with its switch, then click the box to pick other keys. Windows only for now: on Linux and macOS the row is greyed out. |
| **Trigger-action rules** | Empty by default (includes quick buttons for **Lock PC on disconnect**, **Lock PC when phone moves away** and **Pause media on ring**) | Runs automated actions on your PC (`Lock this PC`, `Sleep this PC`, `Pause PC media`, `Resume PC media`, `Mute PC audio`, `Unmute PC audio`, `Show notification`, `Run command`) when a phone event occurs (`When phone connects`, `When phone disconnects`, `When phone moves away`, `When phone comes back`, `When phone rings`, `When call ends`, `When phone battery is low`, `When phone is charged`). The phone decides when it moved away, by the PC's Bluetooth signal, and only when it's sure: never while it can't tell. **Lock this PC** never runs within 10 seconds of someone using the PC's keyboard or mouse. |
| **OBS Studio** | Port `4455`, no password | Where Deck tiles with `obs:` commands (`obs:record`, `obs:stream`, `obs:scene:<name>`) reach OBS's WebSocket server on this PC. Enter the password from OBS's **Tools › WebSocket Server Settings** and click **Save**; it is stored encrypted with Windows DPAPI. **Test connection** checks the port and password. |

<p align="center">
  <img src="images/settings-obs.png" alt="Shortcuts and Rules settings with the OBS Studio card" width="760">
</p>

---

### 8. Storage & Privacy

Displays live item counts and disk usage for every local history store and cache, with individual **Clear** buttons and a master **Clear everything** action.

<p align="center">
  <img src="images/settings-storage.png" alt="Storage and Privacy settings on Windows showing retention periods and Clear buttons" width="760">
</p>

| Setting | Retention / Default | What It Does |
| :--- | :--- | :--- |
| **Send an anonymous daily count** | **On** | Once a day sends the app's version, the platform and how often each feature worked or failed, with no ID. Off, nothing goes. See [Privacy and Security](privacy-and-security.md). |
| **Clipboard history** | **On** (default) / up to 50 clips / 128 MB / kept 7 days | Toggles the Windows DPAPI encrypted local clipboard history (`clipboard_history.enc` and `clipboard_images/<id>.enc`) and provides a **Clear** button. |
| **Notification history** | **On** (default) / up to 300 alerts a day, at most 3,000 | Keeps dismissed phone notifications (`notification-history.json`) and cached notification images on this PC, with a **Clear** button. |
| **Keep notification history for** | **1 day** (default), 3 days, 1 week or 30 days | How long notification history is kept before it's removed. Cached images stay a day longer. |
| **Cross-device timeline** | `30d`, `90d` (default), `1y`, `All` (max 5,000 items) | Sets how long `Timeline` activity entries are kept before auto-purging, with **Open** and **Clear** buttons. |
| **Cached messages** | Kept 90 days | Shows the count and disk size of cached SMS and Unified Conversation threads and MMS attachments, with a **Clear** button. |
| **Photo thumbnails** | Kept 30 days | Shows the count and disk size of cached gallery thumbnails in `%LOCALAPPDATA%\Nectarlink\cache\photos-thumbs\`, with a **Clear** button. |
| **Transfer history** | Kept with `Timeline` | Shows the number of logged file transfer records and lets you **Clear** the log (never deletes saved files in `Downloads`). |
| **Clear all local history & caches** | **Clear everything...** button | Wipes clipboard history, `Timeline`, notification history, cached messages, photo thumbnails, and transfer history on this PC in one step while keeping your paired devices, settings, and downloaded files intact. |

---

### 9. Connection & About

Provides network diagnostics, **Connect over mobile data**, Wake-on-LAN readiness, the local HTTP automation API, version info and logs. Updates have a section of their own.

<p align="center">
  <img src="images/settings-connection.png" alt="Connection and About settings on Windows" width="760">
</p>

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Connection Doctor** | **Check** button | Runs a live check of Windows Firewall rules, network profile type (Public vs Private), active VPN interfaces, and suspected Wi-Fi AP isolation, and fixes firewall or network profile issues with one click. |
| **Connect over mobile data** | **Off** | Allows this PC and paired phones to stay connected over LTE/5G or across separate networks via end-to-end encrypted relay packets when direct LAN/USB is unavailable. |
| **Bluetooth when there's no network** | **Off** | With a phone also paired in Windows' or Linux's Bluetooth settings, keeps notifications, texts, calls (without their sound), clipboard text and quick settings going over Bluetooth when there's no Wi-Fi, data or cable. Files, mirroring, the webcam and other heavy features wait for a network. Turn it on on the phone too. Not on Mac yet. |
| **Use USB debugging** | **On** | Connects, pairs, installs the app and starts Elevated over a USB cable. Off, NectarLink never asks a phone on a cable for USB debugging. Applies when NectarLink restarts. |
| **Wake from your phone** | Read-only status indicator (`Ready`, `Off in Windows`, `Check settings`, `No adapter`) | Inspects your active Windows network adapter and tells you whether Wake on LAN is enabled in Device Manager so your phone can wake this PC from sleep. |
| **Local automation API** | **Off** (default port `53320`) | Starts the loopback-only HTTP/JSON server (`127.0.0.1:<port>`) for PowerToys, AutoHotkey, and scripts, and writes the 256-bit Bearer token to `%LOCALAPPDATA%\Nectarlink\api-token.json`. |
| **NectarLink `<version>`** | **Open logs** and **Report a problem** buttons | Shows the app version and this PC's device name, opens the local diagnostic logs folder, or starts a problem report. |
| **Detailed log** | Toggle, **Off** by default | Also logs what the USB cable, the connection and a call's sound do, step by step, to find out why something doesn't connect. The log still holds no names, numbers, messages, files or addresses. Turn it off again when you're done: it fills the log's two files faster. |
| **View the log** | **View** button | Shows the end of this app's log, updating as it goes, with a box to show only the lines with a word (`usb`, `heartbeat`, `call`…), **Copy** and **Open folder**. |
| **Setup walkthrough & Features guide** | Action buttons / Command Palette entries | Reopens the first-run setup walkthrough or the interactive in-app Features Guide at any time. |

---

### 10. Updates

The version and everything about updates, with when the PC last checked.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **NectarLink `<version>`** | **Check for updates** button | Says when the PC last heard from the update feed, checks it now, or shows **Update to …** when a newer build is waiting. A copy run from its folder, and the Mac app for now, say they don't update themselves. |
| **What's new** | **Open** button | Opens the same panel as the sparkle button at the top of the window: what changed since you last looked, in short points by category, and a link to the full release notes. After an update that brought something new, the button shows a dot until you open it (on Nightly too). |
| **Check for updates** | **On** (shown on installed copies) | Checks the update channel's feed over HTTPS (`https://raw.githubusercontent.com/thtbee/nectarlink/channels/<channel>.json`) 30 seconds after startup, then every 12 hours on **Stable** and every 2 hours on **Nightly** (twice as long on battery), and tells your phone when there's a new build. A check of an unchanged feed is a few hundred bytes. |
| **Update channel** | **Stable** (**Nightly** on a nightly build) | **Stable** gets releases. **Nightly** gets a build from the latest code every couple of hours when it changes, with the newest fixes and features and sometimes new bugs, and releases too. Switching back to **Stable** keeps the nightly installed until the next release is newer. An install stays on its channel when it takes a release, until you change it. |
| **Install updates automatically** | **On** | Installs a newer release by itself when nobody has used the PC for 10 minutes and nothing is in progress (no mirroring, app window, transfer, call, screen sharing or webcam). No administrator prompt: the installer sets up a task that does it. Turn it off to install from the notification or **Check for updates** when you choose; the task then installs nothing, and **Update** asks for an administrator. Where updates install for every account, the last choice anyone made counts for the whole PC. |

---

## Android App Settings

On Android, tap **Settings** in the floating bottom dock. You can view all settings at once (**All**) or filter by category chip at the top (**Appearance**, **Devices**, **Permissions**, **Features & Data**).

<p align="center">
  <img src="images/android-settings.png" alt="Settings screen in NectarLink for Android" width="760">
</p>

### 1. Appearance

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Theme** | `Hive`, `Graphite` (default), `Bloom`, `Glass` | Selects the visual style on Android, matching the Windows themes. **Hive** draws the same honeycomb behind every screen, with fixed honey colors (no wallpaper or artwork colors). In **Glass** on Android 13 and newer, the floating Home and Settings dock is Liquid Glass: content scrolling beneath it bends at the rim. |
| **Mode** | `System` (default), `Light`, `Dark` | Follows Android's system dark theme or locks the app to Light or Dark. |
| **Animated comb** *(Hive)* | **On** (default) | Lets Hive's honeycomb breathe and pulse. It holds still with **Remove animations** or battery saver on, and while the app isn't in front. |
| **Pure black (AMOLED)** | **Off** (default) | Shown in Graphite Dark or as an inline **AMOLED** pill when the **Black** seed swatch is selected. Uses true `#000000` black surfaces for OLED phone screens. |
| **Media artwork color** *(Bloom and Glass)* | **Off** (default) | Tints the app to match the artwork of what is playing on the phone or a paired PC. Applies only while this is on. With nothing playing, the app uses the wallpaper or preset colors. |
| **Colors from wallpaper** *(Android 12+)* | **On** (default) | Uses your wallpaper's colors and updates when the wallpaper changes. On Samsung phones with One UI's **Color palette** off, NectarLink reads the colors from the wallpaper itself. Paired PCs that select **My phone's colors** use the same seed. |
| **Color swatches** | **Honey**, **Lavender**, **Ocean**, **Sage**, **Black** | Selects a preset accent color when **Media artwork color** and **Colors from wallpaper** are off. |

### 2. PCs (`Devices`)

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Paired PC list & Unpair** | Per paired PC | Shows each paired PC's name and live connection status (`Connected` or `Not connected`) with an **Unpair** button. |
| **Browse this phone's storage in File Explorer** | **Off** (per PC) | Allows that specific PC to mount this phone's shared storage (or selected folders) inside Windows File Explorer. |
| **Open its links here** | **On** (per PC) | Links that PC sends open in this phone's browser. Turned off, the PC hears that links are off for it. |
| **Pair another PC** | Button | Opens the pairing screen to scan a QR code or pair nearby with another PC. |
| **Connect over mobile data** | **Off** | Allows this phone to stay connected to paired PCs over LTE/5G or across different networks when away from Wi-Fi. |
| **Bluetooth when there's no network** | **Off** | Lets a PC also paired in the phone's Bluetooth settings reach it over Bluetooth when there's no network, for notifications, texts, calls (without their sound), clipboard text and quick settings. Needs the Nearby devices permission. |
| **Only on networks where a PC was found** | **Off** | The phone looks for your PCs by itself only on Wi-Fi where it has reached one directly before (it learns these as it goes; **Forget them** clears the list). On other networks a PC can still reach the phone. With only mobile data, a PC on the phone's own hotspot or USB tethering is always looked for. When the phone shares a Wi-Fi network, that Wi-Fi decides. Networks are told apart by their router and address range, so the phone needs no location permission. |
| **When you're away from <PC>** | All **Off** (per PC) | **Hide notifications while I'm away**, **Mirroring and control only while I'm near** and **Clipboard sync only while I'm near**, with **How near** (**In the same room**, **On the same network**, **At the desk**). The status line says whether the phone is near, away, or can't tell and why. **I'm at <PC>** counts as near for an hour. See [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc). |
| **Stop looking after** | **Never** | With no PC reachable for 15 minutes, 1 hour or 4 hours, the phone stops looking until the network changes or you open NectarLink. Its notification says so. |

### 3. Permissions

Each permission row shows its live state (**On** / **Allowed** vs **Off**) and a direct button (**Allow** or **Manage**) that opens the exact Android system prompt or settings screen:

| Section & Setting | Power Level / Purpose |
| :--- | :--- |
| **Notifications › Ring sound** | Picks what plays when a PC rings this phone to find it, from Android's alarm sounds and ringtones (each plays as you tap it). **Default** is your alarm sound. Whatever you pick rings at full volume on the alarm stream, even on silent. If the sound is gone, the alarm sound rings instead. |
| **Notifications › Show notifications on your PC** | Grants Android Notification Listener access so phone notifications, inline replies, and actions work on your PC. Includes an **App info** helper on Android 13+ if **Allow restricted settings** is needed. |
| **Control from your PC › Use your PC's mouse and keyboard** | Enables NectarLink's Android Accessibility Service (`Assist` power level) so you can tap, swipe, and type on your phone from your PC during screen mirroring or via **Type on phone**. |
| **Control from your PC › Elevated** | Sets up or manages the `Elevated` power level via Android's built-in Wireless Debugging, Shizuku or root (real-time touch dragging, gamepad, `app window` streaming, background clipboard sync, Android 15+ sensitive OTPs, in-call mute/hold/speaker, and Wi-Fi/Bluetooth toggles). |
| **Control from your PC › Turn on Wireless debugging by itself** | **On** by default, shown once `Elevated` is set up through Wireless debugging. Elevated needs Wireless debugging, so NectarLink turns it back on when it finds it off, on any Wi-Fi. Turn this off to switch it on yourself in Developer options. |
| **Control from your PC › Do Not Disturb and silent mode** | Grants Notification Policy Access so your PC can toggle Do Not Disturb and set the ringer to silent. |
| **Control from your PC › Screen brightness** | Grants Modify system settings (`WRITE_SETTINGS`) so your PC can adjust your phone's screen brightness slider. |
| **Background & battery › Stay reachable in the background** | Requests Android's unrestricted battery usage exemption (`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`) and displays step-by-step instructions tailored to your phone's manufacturer (Samsung, Xiaomi, OnePlus, Oppo/Realme, Vivo, Huawei, Pixel) with a **Battery settings** button. |
| **Background & battery › Wake when PC is nearby (Companion Device)** | Associates your paired PC with Android's `CompanionDeviceManager` so Android wakes NectarLink automatically when your PC's Bluetooth LE beacon is in range. The PC broadcasts it only while a phone has this set up, and what it broadcasts changes every 15 minutes, so only your paired phones recognise it. |
| **Calls, contacts and messages › Calls on your PC** | Grants phone state, call log, and call control permissions. |
| **Calls, contacts and messages › Contacts on your PC** | Grants contact read access so names and avatars appear in Calls and Messages on your PC. |
| **Calls, contacts and messages › Text from your PC** | Grants SMS permissions to read and send texts on your PC. |
| **Photos and videos › Photos and videos on your PC** | Grants media access (`Allow all` or `Select photos`) so you can browse your camera roll and get new screenshot alerts on your PC. |
| **Photos and videos › All files access / Selected folders only** | Configures whether File Explorer storage mounting and folder sync can access your whole shared storage (`MANAGE_EXTERNAL_STORAGE`) or only specific folders you pick with Android's folder picker (`Add folder` / `Remove`). |
| **Photos and videos › Open files shared from the PC** | **Off** by default. A photo or document the PC hands off to the phone opens as soon as it arrives. When off, it's saved to `Download/Nectarlink` and its notification has an **Open** button. |

### 4. Features & Data (and About)

| Section & Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Clipboard › Background clipboard access** | **Allow** / **Manage** | Opens the `Elevated` Wireless Debugging setup so clipboard changes on your phone sync to your PC automatically in the background. |
| **Clipboard › Suggest actions for copied text** | **On** (default) | Shows context chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when text arrives from your PC. |
| **Control your PC › Touchpad speed** | `0.5x` to `2.5x` (`1.0x` default) | Adjusts the pointer sensitivity of the remote touchpad when controlling your PC from your phone. |
| **LocalSend › LocalSend** | **Off** (default) | Enables sending and receiving files with nearby LocalSend devices on your Wi-Fi network (always prompts before saving incoming files). |
| **Data & storage › Notification history** | Informational summary | Explains that notifications are mirrored live to paired PCs and not stored a second time on the phone. |
| **Data & storage › Clipboard history** | **On** (default) + **Clear** button | Toggles the Android Keystore AES-256-GCM encrypted 50-item (7-day / 128 MB) clipboard history on this phone and lets you clear it. |
| **Data & storage › Timeline** | `30d`, `90d` (default), `1y`, `All` + **Clear** button | Sets how long cross-device `Timeline` entries are kept on this phone (up to 5,000 items) and lets you clear them. |
| **Data & storage › Message cache** | **Clear** button | Clears temporary MMS staging files (automatically cleaned up after 5 minutes). |
| **Data & storage › Photo thumbnails & camera cache** | **Clear** button | Clears temporary Continuity Camera captures (automatically cleaned up after 24 hours). |
| **Data & storage › Received-file history** | **Clear** button | Clears the transfer log without deleting any saved files in `Download/Nectarlink`. |
| **Data & storage › Clear everything...** | Confirmation dialog | Deletes all clipboard history, `Timeline`, transfer records, and temporary caches on this phone while keeping your paired PCs and settings. |
| **About › NectarLink `<version>` & Check for updates** | **Check for updates** button | Shows the installed version and checks GitHub Releases (`https://api.github.com/repos/thtbee/nectarlink/releases/latest`) for SHA-256 verified APK updates. |
| **About › Update channel** | **Stable** (**Nightly** on a nightly build) | As on the PC. A paired PC tells the phone about new builds, so the phone rarely checks on its own: once a day on **Stable**, every six hours on **Nightly**, and when the app opens. |
| **About › Install updates automatically** | **On** | Installs a newer build by itself. Android 12 and later install it without asking once NectarLink has installed an update before; otherwise a notification asks for one tap. Needs **Install unknown apps** allowed for NectarLink. |
| **About › Send an anonymous daily count** | **On** | As on the PC. |

<p align="center">
  <img src="images/android-update.png" alt="About in the Android app with Install updates automatically" width="360">
</p>
