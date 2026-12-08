# Settings Reference

This page explains every setting in the PC app (Windows, Linux and macOS) and the Android app one by one, including its exact in-app label, default value, and what changing it does.

<p align="center">
  <img src="images/settings-appearance.png" alt="Categorized two-pane Settings screen in NectarLink for Windows" width="760">
</p>

## PC App Settings

Settings lists 22 sections in three groups: **Your devices**, **Features** and **App**. By default a sidebar shows one section at a time. **Appearance › Settings layout** switches to **One page**, which lists every section with a header that folds it open where it is; several can be open at once, and **Fold all** closes them. Windows narrower than 680 pixels always show one page. In a short window the sidebar scrolls, with a scrollbar beside it, and keeps the section you open, or move to with `Tab`, in view. Search, at the top, finds a setting in any section, folded or not, shows it as *Section › Setting*, and opens that section on it.

After the update that brought One page, Settings asks once whether to try it. **Try** switches; **Not now**, Escape or a click outside keeps the sidebar, and it doesn't ask again. A new install doesn't ask.

A feature's section starts with a card for each paired device it works with, holding that device's switches for the feature on this PC, then the options for the whole app. A switch the device hasn't allowed yet is greyed with the reason under it (*Needs Contacts on Pixel 9*, *Waiting for Pixel 9 to allow this*) and **Ask on phone** beside it, which opens the right screen on the phone; it then says *Sent. Finish on Pixel 9.* A phone on 0.1.6 or older gets *Open NectarLink on Pixel 9 to allow it* instead of the button. A section's header shows **Needs permission** when something switched on can't work on a device yet, and **Limited** when it works with a limit, such as the clipboard at Assist. All of it comes from the same capability matrix the app uses everywhere ([Capabilities](../architecture/capabilities.md)).

Preferences are stored atomically in `%LOCALAPPDATA%\Nectarlink\desktop-settings.json`, and the per-device switches in the local SQLite database (`nectarlink.db`). Links to the old sections (Camera & Audio, Files & Sync, Community, Report a problem) open where those settings are now.

<p align="center">
  <img src="images/settings-appearance.png" alt="Settings in NectarLink for Windows" width="760">
</p>

---

## Your devices

### 1. Devices

Every paired device in its own card, with its connection, **Unpair**, **Pin to the sidebar** (keeps it in the sidebar, in the order you choose, for switching in one click; see [Several Devices](getting-started.md#several-devices)), and for a phone **Join this phone's hotspot** (the saved Wi-Fi network this PC joins when Instant Hotspot turns it on). When a phone allows mirroring and control only while it's near this PC, its card says so, with **Ask on phone** to change it there (see [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc)). Below them: **Pair a new device** and **This PC's name**, how this PC shows on your phones and other PCs (empty uses the computer's name). With nothing paired, the card offers **Pair a device** and **Install on a phone**.

---

### 2. Permissions

What each device allows, read-only, since it's granted on the device: its power level (Basic, Assist or Elevated) with **Change on phone**, the Android permissions it hasn't allowed, then **Not allowed for this PC**, its own switches for this PC that are off (*Browse this phone's storage in File Explorer*, *Use this phone as a microphone*, *Unlock this PC with your fingerprint*, *Share my clipboard with it*, *Accept its clipboard*, *Open its links here*), each with **Ask on phone**. Everything allowed folds into one row. The header counts what's left to allow. A last card lists what this PC needs itself: the virtual camera add-on, and NectarLink in Program Files for unlocking with the phone. This PC's own switches for each device are in the features, never here.

---

### 3. Install on a phone

Installs the phone app over a USB cable. It looks for phones only while the section is open.

---

## Features

### 4. Calls

Uses Phone and Contacts on your phones.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Calls** (`calls`) | **On** | Incoming call banners, caller ID, recent call history, dialing from the PC, and in-call controls. |
| **Talk through this PC** (`call_audio`) | **On** | Moving a call's sound to this PC: its speakers and microphone. |
| **Contacts** (`contacts`) | **On** | Syncing phone contacts and avatars for Calls and Messages. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Media during calls** | **Pause** | What media playing on this PC does when your phone rings or is in a call: **Pause** it and play it again when the call ends, **Lower the volume** to a quarter and put it back where it was afterwards (also after a crash, at the next start; a level you set during the call is kept), or **Nothing**. If the call's sound moves to this PC, a lowered volume comes back and the media pauses instead. |
| **Not for calls my phone keeps quiet** *(shown unless Media during calls is Nothing)* | **On** | Leaves PC media alone while a call rings that your phone keeps quiet: Do Not Disturb holds it back, or the ringer is on vibrate or silent. Answering it pauses or lowers the media as usual. |
| **Microphone for calls** *(Windows and macOS)* | System default | Which microphone this PC uses when you talk through it on a call. |
| **Test call audio** | **Test** button | Speak into this PC's microphone and hear it come back through the phone, with the levels a call would use. Works without a call. |
| **Also use the Mac's Contacts** *(macOS)* | **Off** | Adds the people only this Mac knows, for names and pictures on calls and messages. macOS asks once. |

---

### 5. Messages

Uses SMS and Contacts on your phones. **Copy one-time codes** is in Clipboard.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Messages** (`messages`) | **On** | Syncing SMS/MMS conversations and Unified Conversations, and sending text or MMS replies from the PC. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Sync read state with the phone** | **Off** | When you read an SMS conversation on your PC it is marked read on the phone too, so the phone's unread count and notification match. NectarLink presses the messaging app's own **Mark as read** button on the conversation's notification (needs notification access), and dismisses the notification if the app has no such button. With `Elevated` it also marks the texts read in the phone's messages directly. Nothing happens when the conversation has no notification on the phone and `Elevated` is off. Marking a conversation unread here marks it unread on the phone too (with `Elevated`), and only with this on. |
| **Show chat apps in Messages** | **On** | Includes conversations from messaging apps like Telegram and WhatsApp alongside SMS. Their notifications still show when it's off. |

---

### 6. Notifications

Both ways, with quiet times and the phone's battery. Uses Notification access on your phones. Notification history is in Storage and privacy.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Notifications** (`notifications`) | **On** | Receiving phone notifications on the PC, inline replies, action buttons, and optional PC-to-phone notification forwarding. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Quiet while this PC is locked** | **On** | No pop-ups while the PC is locked; notifications still collect on Home. |
| **Don't receive while this PC is locked** | **Off** | The phone sends nothing until you unlock, then Home shows what's still on the phone. |
| **Notification sound** | **On** | Notifications play the system's notification sound when they pop up. Off, they pop up without one. Calls still ring. |
| **Media during notification sounds** | **Nothing** | What media playing on this PC does while a notification makes a sound on your phone: **Pause** it, or **Lower the volume** to a quarter, and put it back a moment after the last sound. Silent notifications, ones Do Not Disturb holds back, a phone on vibrate or silent, and calls leave it alone. Needs Android 10 or later on the phone. |
| **Don't receive while your phone is away** | Set on each phone | Read-only: what the phone is set to (**Set on <phone>: On** or **Off**). **Ask on phone** opens the setting on the phone. See [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc). |
| **Keep pop-ups paused after a restart** | **Off** | **Pause pop-ups** on Home stays on until you resume them, even after a restart. |
| **Badge counts** | **New since you looked** | What the badge on **Notifications** in the left rail counts: what came since you last opened **Notifications** or a notification, or **Everything on the phone** you can clear. |
| **Follow phone Do not disturb** | **Off** (default) | Mutes Windows notification popups on this PC whenever your phone is in Do Not Disturb mode (notifications still wait quietly in the NectarLink feed). Incoming call popups follow it too, except calls your phone's Do Not Disturb lets ring through. |
| **Quiet hours** | **Set a schedule** button | Opens Windows 11 **System › Notifications** settings to configure automatic Focus / Do Not Disturb schedules. |
| **Per-app notification rules** | `Show` (default), `No pop-ups`, `Hide` | For every phone app that has posted a notification: **Show** displays both Windows popups and feed cards; **No pop-ups** keeps alerts in the NectarLink feed without desktop popups; **Hide** blocks that app's notifications completely. Each app shows its icon, or its first letter until one arrives. Right-click an app (or press the Menu key or `Shift+F10` on it) and choose **Remove from list** to take it off with its rule; it comes back as a new entry if it sends a notification again. |
| **Forward PC notifications** | **Off** (default) | Sends the PC's alerts to connected phones. On Linux, other apps' desktop notifications; on Windows and macOS, only your automations' alerts. See [Forwarding PC Notifications](notifications.md#forwarding-pc-notifications-to-your-phone-optional). |
| **Battery alerts** | **On** | Shows a desktop notification when a connected phone's battery drops low or reaches a full charge. They come even when that phone's **Notifications** switch is off. The other way round, the phone says when a connected laptop's battery drops to 15% unplugged, once until it's charged again; turn that off in Android's notification settings for NectarLink (**PC battery**). |
| **Low battery at** and **Full charge target** *(with Battery alerts on)* | 15%, and 100% | When the low battery alert comes (5 to 30%), and when the full one comes (75, 80, 85, 90 or 100%). A phone with its own **Battery limit alerts** on sends its limits, and the PC alerts at those instead: **Galaxy A35 reached 80%**, **Unplug it to protect the battery.** The phone's card on Home then says **Unplug** or **Low** with the level. |

---

### 7. Photos

Uses Photos and videos on your phones. **Sync on Wi-Fi only**, which photo backup follows, is in Files.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Photos** (`photos`) | **On** | Browsing the phone's camera roll, screenshots, and albums in the **Photos** page and receiving new photo alerts. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Photo backup** *(per phone)* | **Off** | Copies new photos from every album into a folder on this PC, by year and month, never deleting anything. With **Include videos**, **Back up now** and a folder of your choice. An item that can't be saved is tried again later, less often each time, and after a few tries you get one notice. |

---

### 8. Files

Both ways, plus folder sync and sending. Uses Storage on your phones.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Files** (`files`) | **On** | Sending and receiving files, folders, and `Handoff` links/documents. |
| **Show the phone in File Explorer** (`storage`) | **Off** (and the phone's own **Browse this phone's storage in File Explorer** for this PC) | Mounting the phone's storage under `%USERPROFILE%\Nectarlink\<Phone name>` via Windows Cloud Files (includes an **Open** button when enabled), and allowing the phone to browse shared PC folders when **Your PC in your pocket** is also turned on. |
| **Voice recordings** (`recordings`) | **On** | Receiving voice notes recorded on the phone. |
| **Open links from this phone** (`links`) | **On** | Opening the web links and map locations this phone sends in your browser. Turned off, the phone hears that links are off for it here. |
| **Open links from this PC** (`links`) | **On** | The same for another paired PC: links it sends with **Open a link** open in your browser. Turned off, that PC is told links are off for it here. |
| **Remote PC file access** (`remote_files`) | **Off** | Allowing storage browsing when the phone and PC are connected over mobile data / relay (**Connect over mobile data**) rather than your local Wi-Fi network. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **File Explorer Send to** | **On** (default) | Adds your paired phones and PCs to the right-click **Send to** menu in Windows File Explorer. |
| **Screen-edge file drop** | **Off** (default) | Windows only. Drag files to the edge of the screen and a pill slides out there; drop them on it to send them to your phone, or hold `Shift` to send and open them on the phone. Only while a phone is connected, and not over fullscreen apps. |
| **Drop edge** | **Right** (default), **Left** | Which edge of the screen the pill comes out from. Shows while **Screen-edge file drop** is on. |
| **Save received files in** | `Downloads\Nectarlink` (default); **Choose folder** / **Reset to default** | The folder files from your devices are saved in. If the folder you chose isn't there or can't take files, they go to `Downloads\Nectarlink` and NectarLink tells you once. Mirror screenshots and recordings stay in `Downloads\Nectarlink`. |
| **Open files shared from the phone** | **Off** (default) | When you share a single photo or document from the phone, opens it in its default Windows app as soon as it arrives. When off, the file is saved in the folder for received files without opening anything. |
| **Copy received files** | **On** | Automatically places small incoming files received from your phone onto the Windows clipboard (`CF_HDROP`) so you can press `Ctrl+V` to paste them anywhere. |
| **LocalSend on local network** | **Off** (default) | Enables the built-in LocalSend v2.1 client and server (UDP/TCP port `53317`) to send and receive files with nearby LocalSend devices on your Wi-Fi network without pairing. |
| **Voice recordings** | Format: `M4A` (default), `MP3`, `WAV`, `FLAC`; Folder: **Choose folder** / **Reset** | Sets where incoming voice notes from your phone are saved (`Documents\Nectarlink Recordings` or `Downloads\Nectarlink` by default) and automatically converts them to MP3, WAV, or FLAC if selected. |
| **Synced folders** | **Sync now**, **Add folder**, per-rule toggle, **Edit** & **Remove** | Configures automatic folder sync rules: **Phone to PC**, **PC to phone** or **Both ways** (keeping conflict copies), with BLAKE3 integrity verification. See [Automatic Folder Sync](files-and-transfers.md#automatic-folder-sync). |
| **Sync on Wi-Fi only** | **Off** | Folder sync and photo backup wait while the phone is away, so they don't use its mobile data. |
| **Your PC in your pocket** | **Off** (default) | Shares your PC's `Downloads`, `Documents`, `Desktop`, `Pictures`, and `NectarLink Shared` folders with paired phones that have **File Explorer integration** enabled. |

---

### 9. Clipboard

Copy on one device, paste on another. Clipboard history is in Storage and privacy, and **Copy received files** in Files.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Clipboard** (`clipboard`) | **On** | Sharing copied text, HTML, images, and files between this PC and the selected phone. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Sync clipboard** | **On** | Automatically sends text and images copied on this PC (`Ctrl+C`) to connected phones and paired PCs. |
| **Clipboard follows control** | **On** | Sends the PC clipboard to the phone when you start controlling it: the mouse moves into its mirror window, or a remote control session starts. |
| **Suggest clipboard actions** | **On** | Offers one-click context chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when a web link, street address, phone number, parcel tracking number, or email address arrives from your phone's clipboard. |
| **Copy one-time codes** | **Off** | Automatically copies 4-to-8-digit verification codes detected in incoming phone notifications and SMS messages onto your PC clipboard. |
| **Clear copied codes** *(with Copy one-time codes on)* | **On** | Takes a code that was copied automatically off the clipboard again after 45 seconds. Only that copy goes: if anything was copied meanwhile, even the same code again, the clipboard is left alone. On Linux this needs a Wayland desktop that lets apps use the clipboard in the background, such as KDE Plasma or Sway; elsewhere the code stays. |
| **Sync copied passwords** *(Windows and Linux)* | **Off** | Also sends what password managers mark private. It leaves the phone's clipboard after a minute where Android allows it and is never kept in history. |

---

### 10. Screen

Mirroring and app windows on this PC, and this PC's screen on your phones.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Screen mirroring** (`mirroring`) | **On** | Mirroring the phone's screen and opening phone apps in windows (`app window`) on this PC. |
| **Keep phone screen off** | **Off** | Mirroring and app windows start with this phone's screen off. Needs Elevated. |
| **Share PC screen to phone** (`pc_mirror`) | **Off** | Allowing this phone to view this PC's screen (reverse mirroring) without showing a one-time consent dialog on every session. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Mirror quality** | **Balanced** | **Sharper** is the phone's full resolution, **Smoother** holds up on weak Wi-Fi, **Adaptive** lowers the picture while this PC can't keep up. |
| **Frame rate** | **60** | 30, 60, 90 or 120 frames a second, where the phone's screen refreshes that fast. |
| **Enter sends messages**, **Right-click is a long press** | **Off** | How the keyboard and mouse act on the phone. Enter sends messages works wherever this PC types on the phone: mirroring and app windows, **Type on phone**, and the mouse over the screen edge. Right-click is a long press works in mirroring and app windows. |
| **Toolbar in mirroring and app windows**, **Toolbar layout**, **Toolbar beside the picture** | On, **Top bar**, Off | Whether the window's toolbar shows, as a row, a side bar or compact, and whether it gets its own strip beside the picture. |
| **Resolution**, **Frame rate** *(under This PC's screen on your phones)* | **Follow phone** | The quality of the next stream when a phone views this PC: 480p, 720p or 1080p, and 15, 30 or 60 frames a second. **Follow phone** uses what the phone asks for; anything else wins over the phone's choice. |

---

### 11. Camera

The phone as a webcam, photos and scans. Uses Camera on your phones. The **Take photo** and **Scan document** shortcuts are in Shortcuts and rules. On Windows, until the virtual camera add-on is set up, a note at the top offers **Set up**.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Webcam** (`webcam`) | **On** | Using this phone's camera as a webcam and triggering Continuity Camera photo/document captures. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Virtual camera add-on** | **Set up** / **Remove** | Registers or unregisters `nectarlink_vcam.dll` with Windows 11 Media Foundation (requires a one-time Administrator prompt) so **NectarLink Webcam** appears in Zoom, Teams, Meet, and OBS. On a Mac it installs or removes the camera extension, which you then allow once in System Settings (**Open System Settings**); that needs NectarLink signed with an Apple Developer ID, which the Mac preview isn't yet. |
| **Phone** *(shown when more than one phone is paired)* | First paired phone | Picks which paired phone provides the webcam video feed. |
| **Camera** | `Back` (default), `Front` | Selects the phone's rear or front camera lens. |
| **Mirror image** | **Off** (default) | Flips the webcam video horizontally. |
| **Resolution** | `720p` (default), `1080p`, `4K` | Sets the vertical resolution (`720`, `1080`, or `2160`) of the webcam video stream at 30 fps. |
| **Torch on with the back camera** | **Off** | Turns the phone's torch on when the webcam starts with the back camera. |
| **Start webcam / Stop webcam & Preview** | Live 16:9 preview | Starts or stops the webcam stream and displays a live preview directly inside Settings. |

---

### 12. Sound and media

Media controls, phone sound and the microphone. Uses Microphone on your phones.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Media controls** (`media`) | **On** | Showing now-playing media and transport controls in both directions, and streaming PC audio via **Phone as speaker**. |
| **Phone as microphone** (`mic`) | **On** | Using this phone's microphone on this PC. Starting it from the PC still needs a tap on the phone. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Now playing time** | **Remaining** | What the time on the right of Now playing on Home shows. |
| **Play one at a time** | **Off** | Pressing Play in NectarLink pauses whatever else is playing on this PC and your phones. |
| **Plain Now playing** | **Off** | Now playing on Home and in the tray flyout uses the app's colors instead of the artwork's. |
| **Player order** | **Automatic** | The order of this PC's player buttons in Now playing: **Automatic**, **A to Z** or **Custom**. With **Custom**, drag a button there to move it. |
| **Show what's playing in Discord** | **Off** | Shows what's playing on your phone or this PC as your Discord status: "Listening to", the title, the artist (or the app) and the time. It goes through the Discord app on this PC and appears once Discord is running. Discord shows it to people who can see your status. It clears when playback pauses or stops, and nothing shows for apps set to **Hide** under **Notifications** or while the PC is locked. |
| **Stream PC audio to phone** | **Off** (default) | Streams real-time Windows system audio (uncompressed 16-bit stereo) to your connected phone so you can listen through your phone's speakers or headphones. |
| **Mute this PC while a phone plays its sound** *(Windows and Linux)* | **On** | Mutes this PC's speakers while a phone plays its sound, so you don't hear it twice: with **Stream PC audio to phone**, **Play on phone** or **Sound on phone** on Windows, and with **Play on phone** or **Sound on phone** on Linux. They come back as they were when the sound stops, the phone disconnects or NectarLink quits, and at the next start after a crash. Speakers you muted yourself stay muted, and if you unmute them meanwhile, they stay on. |
| **Phone sound buffer** | **Low** | A bigger buffer smooths phone sound on a busy Wi-Fi, with a little more delay. |
| **Phone as microphone** and **Microphone volume** | Off, 100% | Starts the phone's microphone into an output; with a virtual audio cable, apps pick its other end as a microphone. |
| **Ring sound** | Default sound, or a file you pick | What plays when your phone rings this PC to find it. **Choose file** picks a WAV, MP3, OGG or FLAC file (WAV, MP3, FLAC, AIFF or M4A on a Mac). **Play** tries it for five seconds, and **Use default** goes back to the system alarm sound. If the file is moved or won't play, the default sound rings instead. |

---

### 13. Control

Both ways: mouse, keyboard and Deck.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Remote mouse, keyboard & Deck** (`remote_input`) | **Off** | Allowing this phone to move the PC cursor, type keystrokes, use presentation controls, and press standard `Deck` tiles. |
| **Run Deck shell commands** (`commands`) | **Off** | Allowing this phone to trigger `Deck` tiles that execute custom shell commands on this PC. Only enable for a phone you trust. |
| **Phone controls** (`toggles`) | **On** | Viewing and changing the phone's volume, ringer mode, Do Not Disturb, flashlight, brightness, Wi-Fi, and Bluetooth from PC Home. |
| **Beside this PC** *(Windows)* | **Off** | Move the mouse past the left or right edge of the screen to use it on that device, and type there. Ctrl+Alt+Esc comes back. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **OBS Studio** | Port `4455`, no password | Where Deck tiles with `obs:` commands (`obs:record`, `obs:stream`, `obs:scene:<name>`) reach OBS's WebSocket server on this PC. Enter the password from OBS's **Tools › WebSocket Server Settings** and click **Save**; it is stored encrypted with Windows DPAPI. **Test connection** checks the port and password. |

---

### 14. Lock, unlock and wake

From your phone, with your fingerprint.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Lock, sleep & wake PC** (`pc_actions`) | **On** | Allowing this phone to lock or sleep this PC and receive its MAC addresses for Wake-on-LAN. |
| **Unlock this PC with the phone** *(Windows and Linux)* | **Off** | Unlocks the lock screen with your fingerprint on the phone, once the phone allows it for this PC too. On Windows it asks for the Windows password once and needs NectarLink in Program Files. A phone that can't do it gets one line saying why instead, such as needing Android 11 or later and a fingerprint Android counts as strong. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Wake from your phone** | Read-only status indicator (`Ready`, `Off in Windows`, `Check settings`, `No adapter`) | Inspects your active Windows network adapter and tells you whether Wake on LAN is enabled in Device Manager so your phone can wake this PC from sleep. |

---

## App

### 15. Appearance

Theme, mode, size, font and layout.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Theme** | `Hive`, `Bloom` (default), `Glass`, `Graphite`, `Fluent` | Selects the visual style. **Hive** is honey on charcoal (dark) or warm wax (light), with a living honeycomb behind the whole window that grows from the logo, breathes, and sends soft pulses of light; its colors are fixed, so the color options below are hidden. **Bloom** uses soft, tinted Material You surfaces. **Glass** renders translucent cards over the Windows backdrop, each with a lit glass rim: a specular edge from the top left, a softer reflection at the bottom right, and a faint inner glow. **Graphite** uses high-contrast monochrome ink-on-paper surfaces. **Fluent** looks like Windows 11's own apps: Mica behind everything, Segoe UI Variable, Windows' controls and your Windows accent color, so the color options below are hidden. Its backdrop is Mica unless you pick another under **Backdrop** (on Windows 10 and Linux it uses solid colors). |
| **Mode** | `System` (default), `Light`, `Dark` | Follows Windows 11's system light/dark mode or locks NectarLink to Light or Dark. |
| **App size** | `100%` (default), `110%`, `125%`, `150%` | Makes everything bigger, text included, from the next start. It adds to the system's own display scaling. |
| **Text size** | `Default`, `Large`, `Larger` | Makes text bigger without changing the rest, on top of App size. Nectar Island, the Now playing flyout and mirroring windows keep their size. |
| **Font** | `Theme` (default), `System`, or another installed font | The theme's own font, the system's UI font, or any font on this PC that has the letters for the app's language, such as Microsoft YaHei UI or Noto Sans SC. Each family is listed once, without its bold, light or italic faces, and is drawn upright at the theme's weights. A picked font replaces Graphite's serif headings and mono labels too; codes keep their mono font. If the picked font is removed from the PC, the theme's font is used again. |
| **Text** *(Windows and Linux)* | `Automatic` (default), `Sharp`, `Smooth` | How text is drawn. **Sharp** uses the system's own renderer, which lines letters up with the screen's pixels. **Smooth** keeps their exact shapes. **Automatic** uses Sharp for Chinese and Japanese on Windows and Smooth otherwise. |
| **Phone picture** | `Theme` (default), `Phone's wallpaper`, `Custom image…` | What the phone picture on Home shows on its screen. **Theme** uses the theme's colors. **Phone's wallpaper** shows each phone's home-screen wallpaper (NectarLink 0.1.7 on the phone, **Photos** on for it on both sides; on Android 13 and later the phone needs **All files access**, which the Google Play version doesn't have). **Custom image…** shows a picture from this PC for every phone; **Change image…** picks another. See [Home](home.md#the-phones-picture). |
| **Settings layout** | **Sidebar** | **Sidebar** shows one section at a time. **One page** lists every section, and each opens where it is. A narrow window always shows one page. |
| **Home layout** | | **Reset Home on all devices** puts every phone's Home back to the default cards and order, with **Undo** until you leave Settings. To arrange a phone's Home, use **Customize** on Home (see [Home](home.md)). |
| **Color** *(shown in Bloom and Glass)* | **Wallpaper** (default), **Honey**, **Lavender**, **Ocean**, **Sage**, **Black**, **Media artwork**, or **Phone color pills** | Picks the accent seed color. **Wallpaper** extracts colors from your desktop wallpaper. **Media artwork** dynamically adapts the app's palette to the album art of whatever song is currently playing. **Phone color pills** sync live with each paired phone's Material You wallpaper palette. |
| **Pure black (AMOLED)** | **Off** (default) | Shown inline as an **AMOLED** pill when the **Black** color swatch is selected in Bloom/Glass, or as a dedicated row in **Graphite Dark**. Replaces dark gray backgrounds with pure `#000000` black for OLED monitors. |
| **Animated comb** *(Hive)* | **On** (default) | Lets Hive's honeycomb breathe and pulse. It also holds still while animations are off in Windows, while energy saver is on, and while the window isn't in front. Shown in place of **Mica backdrop**, which Hive doesn't use. |
| **Mica backdrop** | **On** (default) | Uses Windows 11's native Desktop Window Manager (DWM) Mica material to subtly tint the window background with your desktop wallpaper. |
| **Backdrop** *(Fluent, Windows 11)* | `Mica` (default), `Mica Alt`, `Acrylic`, `Off` | The Windows 11 material behind Fluent, drawn by Windows itself as in its own apps. **Mica** is tinted with your wallpaper; **Mica Alt** takes more of its color, as in tabbed apps such as Terminal; **Acrylic** blurs whatever is behind the window; **Off** uses Fluent's solid colors. Shown in place of **Mica backdrop**. |

---

### 16. General

Language, startup, the tray and Nectar Island.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Language** | **System** | NectarLink follows the system language unless you pick one. |
| **Start with Windows** | **On** for installed copies | Launches NectarLink quietly in the Windows system tray when you sign in to your PC. |
| **When closing the window** | **Keep in tray** | **Keep in tray** keeps NectarLink running in the system tray (unloading the UI window to ~5 to 10 MB working set) when you close the main window, so your phone stays connected. **Quit** closes the app completely. On macOS the choice is **Keep in menu bar**, and the Dock icon goes while it runs there. On a Linux desktop without a tray, closing the window always quits. On a new install, the first close after pairing a phone asks which you want. |
| **Tray icon** | **Color**, and **One color** on macOS | The tray icon as the colored tile, or in one color: white or black to match the taskbar on Windows or the menu bar on macOS, or the panel's colors where the desktop recolors tray icons, as KDE Plasma does. |
| **Tray left-click** *(Windows and Linux)* | **Open NectarLink** | What left-clicking the tray icon does, picked from a list: **Open NectarLink**, **Show or hide window** (hides it the way closing it does, or minimizes it when closing quits), the **Command palette**, a page (**Open Messages**, **Calls**, **Notifications**, **Photos**, **Apps** or **Deck**), show and hide the **Now playing** flyout, **Play or pause** what's playing (the phone first when both play), **Previous track** or **Next track** of it, **Open the player's app** (on Windows the app playing on this PC comes to the front or opens; for a phone's player, or on Linux, **Now playing** opens), show and hide the **Shelf**, open **Send files**, **Mirror screen** for the connected phone, or **Nothing**. On Windows, **Tray menu** opens the menu a right-click shows. Right-click always opens the tray menu. Some Linux panels open the menu on every click and don't pass the click on. Selecting the icon with the keyboard on Windows runs this action, or opens NectarLink when it's **Nothing**. |
| **Tray double-click** *(Windows and Linux)* | **Open NectarLink** | The same choices for a double-click. When it does something different from the left-click, one click waits for your double-click time (set in Windows or your desktop) before it runs, so a double-click never does both. When it's the same or **Nothing**, one click runs at once, and the second click of a double-click doesn't run it again, so a double-click never shows and then hides the window. Panels that never report a double-click, such as KDE Plasma's and GNOME's, work the same way: two quick clicks are a double-click. A settings file from before this option keeps what a double-click did then: it opens NectarLink, or does nothing when a left-click shows **Now playing**. |
| **Tray middle-click** *(Windows and Linux)* | **Nothing** | The same choices for a middle-click. |
| **Tray middle double-click** *(Windows and Linux)* | **Nothing** | The same choices for two quick middle-clicks, and the same rule: one middle-click only waits when this does something different from it. |
| **Tray hover** *(Windows)* | **Off** | Shows the **Now playing** flyout after a short pause over the tray icon, without taking focus. It replaces the icon's tooltip. |
| **Tray mouse wheel** *(Windows)* | **Nothing** | Scrolling over the tray icon changes the volume of what's playing, 5% per notch, the phone first when both play. |
| **Media tray icon** *(Windows and Linux)* | **Off** | A second tray icon, beside NectarLink's, for what's playing on your phone or this PC. On Windows, resting the pointer on it opens **Now playing** beside it; on Linux its tooltip says what plays and where. Click to play or pause, middle-click for the next track, double middle-click for the one before, right-click for **Previous**, **Play** or **Pause**, **Next** and **Open Now playing**. On Windows 11 it may start with the hidden icons. |
| **Keep it when nothing plays** *(shown when Media tray icon is On)* | **Off** | Keeps the media tray icon, faint, when nothing plays. Off, it goes away until something plays. |
| **Media icon hover** *(Windows, shown when Media tray icon is On)* | **Now playing** | Shows the **Now playing** flyout beside the media tray icon after a short pause over it, without taking focus, in place of its tooltip. **Off** shows the tooltip instead. It's separate from **Tray hover**, so each icon can do its own thing. Linux tray icons don't report hover, so it isn't shown there. |
| **Media icon left-click**, **double-click**, **middle-click** and **middle double-click** *(shown when Media tray icon is On)* | **Play or pause**, **Play or pause**, **Next track**, **Previous track** | What each click on the media tray icon does, from the same list as **Tray left-click**, and the same rule: one click only waits for a second when its double-click does something different, so by default a middle-click waits a moment before it skips ahead. **Tray menu** opens the media icon's own menu. Selecting it with the keyboard on Windows runs the left-click's action, or plays or pauses when that's **Nothing**. |
| **Plain Now playing** | **Off** | Now playing on Home and in the tray flyout keeps the app's own colors, with no glow from the artwork behind it. In the flyout the card takes a calm surface with a touch of your accent color. Graphite already looks this way. |
| **Player order** | **Automatic** | The order of this PC's player buttons on the **Now playing** card: as Windows or Linux lists them (**Automatic**), by name (**A to Z**), or your own (**Custom**). With **Custom**, drag a button on the card to move it, or focus it and press `Ctrl` with the left or right arrow; NectarLink remembers the order, and players it hasn't seen yet go at the end. |
| **Play one at a time** | **Off** | Pressing Play in NectarLink (Now playing on Home, the tray flyout, Nectar Island) pauses everything else playing on this PC and your phones. Players you start in their own apps aren't affected. |
| **Nectar Island** | **Off**, **On** on macOS | Shows a compact pill at the top or bottom of your primary monitor (top center by default) during active phone events. On macOS it shows them on the menu bar icon instead, with the Island's card under it, unless **Island style** is **Floating**. |
| **Island style** *(macOS, shown when Nectar Island is On)* | **In the menu bar** | **In the menu bar** shows a call's time, a transfer's percentage or a small note for media on the menu bar icon; click it for the card. **Floating** shows the pill below the menu bar instead. |
| **Island triggers** *(shown when Nectar Island is On)* | **Calls**: On, **Transfers**: On, **Media**: On, **Alerts**: Off | Toggles which phone events expand `Nectar Island`: incoming/active **Calls**, active file **Transfers**, now-playing **Media**, and phone notification **Alerts** (including OTPs, timers, and recordings). In the Mac's menu bar there's no **Alerts**: notifications stay notifications. |
| **Island edge** *(Windows, macOS, Linux X11 and Wayland with layer-shell, shown when the pill is on)* | **Top** | Places `Nectar Island` along the **Top** of the screen, or at the **Bottom** just above the taskbar, Dock or panel. On Wayland without layer-shell, such as GNOME, drag the pill instead. |
| **Island position** *(Windows, macOS, Linux X11 and Wayland with layer-shell, shown when the pill is on)* | **Center** | Where the pill sits along that edge: **Left**, **Center** or **Right**. |
| **Keep out of the way** *(Windows, shown when Nectar Island is On)* | **On** | With a window under it, the pill gets small and clicks go through to the window; rest the pointer on it to bring it back. Hidden behind full-screen apps, except for calls. |
| **Island size** *(shown when Nectar Island is On)* | `Small`, `Normal` (default), `Large` | How big the Island is, on top of App size. |

**Quit NectarLink** sits in its own card at the foot of **General**. It asks first only when quitting would stop something, such as a file still sending, a call or screen sharing, and says what. `Ctrl+Q` (`Cmd+Q` on a Mac), the tray menu, a right-click on Nectar Island and the Command Palette quit the same way.

---

### 17. Shortcuts and rules

Hotkeys and automations.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Command palette** | `Ctrl+Alt+Space` | Global Windows shortcut to open the `Command Palette` from any app. Click the box and press a new key combination to change it, or click **Reset**. |
| **File shelf** | `Ctrl+Alt+S` | Global Windows shortcut to slide out the `Shelf` edge panel. |
| **Take photo** | `Ctrl+Alt+C` | Global Windows shortcut to trigger Continuity Camera in Photo mode on your phone. |
| **Scan document** | `Ctrl+Alt+D` | Global Windows shortcut to trigger Continuity Camera in Document Scan mode on your phone. |
| **Type latest code** | **Off** (`Ctrl+Alt+O` once on) | Types the newest one-time code that arrived in the last 2 minutes into the field you're in, once you let go of the shortcut's keys. It types the digits, so the clipboard isn't touched. Turn it on with its switch, then click the box to pick other keys. Windows only for now: on Linux and macOS the row is greyed out. |
| **Trigger-action rules** | Empty by default (includes quick buttons for **Lock PC on disconnect**, **Lock PC when phone moves away** and **Pause media on ring**) | Runs automated actions on your PC (`Lock this PC`, `Sleep this PC`, `Pause PC media`, `Resume PC media`, `Mute PC audio`, `Unmute PC audio`, `Show notification`, `Run command`) when a phone event occurs (`When phone connects`, `When phone disconnects`, `When phone moves away`, `When phone comes back`, `When phone rings`, `When call ends`, `When phone battery is low`, `When phone is charged`). The phone decides when it moved away, by the PC's Bluetooth signal, and only when it's sure: never while it can't tell. **Lock this PC** never runs within 10 seconds of someone using the PC's keyboard or mouse. |

---

### 18. AI agents

Assistants that use your devices. See [AI agents](ai-agents.md).

---

### 19. Storage and privacy

History, caches and what leaves this PC.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Hide from screen sharing** | **Off** | Keeps NectarLink windows, mirrored screens and pop-ups out of screen shares and screenshots. |
| **Send an anonymous daily count** | **On** | Once a day sends the app's version, the platform and how often each feature worked or failed, with a random ID made only for counting installs. Off, nothing goes and that ID is deleted. See [Privacy and Security](privacy-and-security.md). |
| **Clipboard history** | **On** (default) / up to 50 clips / 128 MB / kept 7 days | Toggles the Windows DPAPI encrypted local clipboard history (`clipboard_history.enc` and `clipboard_images/<id>.enc`) and provides a **Clear** button. |
| **Notification history** | **On** (default) / up to 300 alerts a day, at most 3,000 | Keeps dismissed phone notifications (`notification-history.json`) and cached notification images on this PC, with a **Clear** button. |
| **Keep notification history for** | **1 day** (default), 3 days, 1 week or 30 days | How long notification history is kept before it's removed. Cached images stay a day longer. |
| **Cross-device timeline** | `30d`, `90d` (default), `1y`, `All` (max 5,000 items) | Sets how long `Timeline` activity entries are kept before auto-purging, with **Open** and **Clear** buttons. |
| **Delete chat notes after** | **Off** (default), 1 day, 1 week or 30 days | Deletes chat notes on this PC once they're older than this. A shorter period asks first and says how many notes go. Files stay, the `Timeline`'s own limit still applies, and your other devices keep their copies. |
| **Cached messages** | Kept 90 days | Shows the count and disk size of cached SMS and Unified Conversation threads and MMS attachments, with a **Clear** button. |
| **Photo thumbnails** | Kept 30 days | Shows the count and disk size of cached gallery thumbnails in `%LOCALAPPDATA%\Nectarlink\cache\photos-thumbs\`, with a **Clear** button. |
| **Transfer history** | Kept with `Timeline` | Shows the number of logged file transfer records and lets you **Clear** the log (never deletes saved files in `Downloads`). |
| **Clear photo thumbnails when disconnected** | **Off** | Removes cached photo thumbnails as soon as a phone disconnects. |
| **Clear all local history & caches** | **Clear everything...** button | Wipes clipboard history, `Timeline`, notification history, cached messages, photo thumbnails, and transfer history on this PC in one step while keeping your paired devices, settings, and downloaded files intact. |

<p align="center">
  <img src="images/settings-storage.png" alt="Storage and privacy settings on Windows" width="760">
</p>

---

### 20. Connection

The Doctor, the network, the API and logs.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Connection Doctor** | **Check** button | Runs a live check of Windows Firewall rules, network profile type (Public vs Private), active VPN interfaces, and suspected Wi-Fi AP isolation, and fixes firewall or network profile issues with one click. |
| **Connect over mobile data** | **Off** | Allows this PC and paired phones to stay connected over LTE/5G or across separate networks via end-to-end encrypted relay packets when direct LAN/USB is unavailable. |
| **Use USB debugging** | **On** | Connects, pairs, installs the app and starts Elevated over a USB cable. Off, NectarLink never asks a phone on a cable for USB debugging. Elevated also starts without a cable, over Wireless debugging on the phone (Android 11 and later), with this on or off. Applies when NectarLink restarts. |
| **Bluetooth when there's no network** | **Off** | With a phone also paired in Windows' or Linux's Bluetooth settings, keeps notifications, texts, calls (without their sound), clipboard text and quick settings going over Bluetooth when there's no Wi-Fi, data or cable. Files, mirroring, the webcam and other heavy features wait for a network. Turn it on on the phone too. Not on Mac yet. |
| **Network interface** *(Linux)* | System default | Which network interface local connections and relays use. |
| **Iroh relay servers** | **Manage** button | Active routes, their latency, and the relay servers in use. |
| **Local automation API** | **Off** (default port `53320`) | Starts the loopback-only HTTP/JSON server (`127.0.0.1:<port>`) for PowerToys, AutoHotkey, and scripts, and writes the 256-bit Bearer token to `%LOCALAPPDATA%\Nectarlink\api-token.json`. |
| **Notifications and messages** *(with the API on)* | **Off** | Tools using the API can also read your phones' notifications, conversations, call history and photos. Apps you hide stay hidden. |
| **Detailed log** | Toggle, **Off** by default | Also logs what the USB cable, the connection and a call's sound do, step by step, to find out why something doesn't connect, and on Windows each click on the tray icons and how media commands and **Open the player's app** went for players on this PC, and how each stroke of a phone's stylus was played on Windows and Linux (samples, rate, delay, late samples). The log still holds no names, numbers, messages, files or addresses. Turn it off again when you're done: it fills the log's two files faster. |
| **View the log** | **View** button | Shows the end of this app's log, updating as it goes, with a box to show only the lines with a word (`usb`, `heartbeat`, `call`…), **Copy** and **Open folder**. |

---

### 21. Updates

The version and everything about updates, with when the PC last checked.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **NectarLink `<version>`** | **Check for updates** button | Says when the PC last heard from the update feed, checks it now, or shows **Update to …** when a newer build is waiting. A copy run from its folder, and the Mac app for now, say they don't update themselves. |
| **What's new** | **Open** button | Opens the same panel as the sparkle button at the top of the window: what changed since you last looked, in short points by category, and a link to the full release notes. After an update that brought something new, the button shows a dot until you open it (on Nightly too). |
| **Check for updates** | **On** (shown on installed copies) | Checks the update channel's feed over HTTPS (`https://raw.githubusercontent.com/thtbee/nectarlink/channels/<channel>.sig.json`, signed) 30 seconds after startup, then every 12 hours on **Stable** and every 2 hours on **Nightly** (twice as long on battery), and tells your phone when there's a new build. A check of an unchanged feed is a few hundred bytes. |
| **Update channel** | **Stable** (**Nightly** on a nightly build) | **Stable** gets releases. **Nightly** gets a build from the latest code every couple of hours when it changes, with the newest fixes and features and sometimes new bugs, and releases too. Switching back to **Stable** keeps the nightly installed until the next release is newer. An install stays on its channel when it takes a release, until you change it. |
| **Install updates automatically** | **On** | Installs a newer release by itself when nobody has used the PC for 10 minutes and nothing is in progress (no mirroring, app window, transfer, call, screen sharing or webcam). No administrator prompt: the installer sets up a task that does it. Turn it off to install from the notification or **Check for updates** when you choose; the task then installs nothing, and **Update** asks for an administrator. Where updates install for every account, the last choice anyone made counts for the whole PC. |

---

### 22. Help and about

**Report a problem** comes first: tell us what went wrong, and see the whole report before it goes anywhere. **Your reports** has the reports you sent, the answers and a place to reply. Then **Setup walkthrough**, **Features guide**, the version with **Open logs**, and Community: Discord, X, GitHub and **Support NectarLink**.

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
| **Show Now playing on Home** | **On** (default) | Shows or hides the **Now playing** card on Home across your paired devices. When on, Now playing hides itself while nothing is playing unless you turn off **Hide when nothing plays** from its header menu. |
| **Reset Home on all devices** | **Reset** button (with **Undo**) | Restores the default Home cards, sizes and order for every paired PC, phone or tablet. |

#### Customizing Home on Android

Each paired device keeps its own Home layout. The PC card comes first, with the PC's name as its title, then **Control** and **Now playing**. Live banners and incoming requests always show above the cards. Setup cards sit under the PC card and the **Control** and **Now playing** cards right after it; on a Home you arranged, they sit under the PC card wherever you put it. A clip waiting for a PC shows in a small notice above the bottom bar instead, so the cards don't move when it comes or goes.

**Waiting to send** and **Transfers** are cards too, there only while something waits or moves. They start under the PC card and its controls, where they showed before, also on a Home you already arranged. Move them and change their size like the other cards: at **S**, Waiting to send shows the next three to go and Transfers the latest three, each with how many more; **M** shows all of them. They can't be hidden. In **Edit Home** each one shows faded with what it's for, so you can place it.

- **Permissions & setup:** The **×** hides the card until something it hasn't listed before needs setting up, with **Undo**. **Settings › Permissions** always lists everything.
- **Transfers:** **Clear** takes sent, received, failed and cancelled transfers off the card. Ones still going stay, and the card goes once nothing is left. Your files and the Timeline keep them.

- **Device chips:** When two or more devices are paired, chips at the top of Home switch between them without losing each device's card order.
- **Quick changes without edit mode:** Tap a card's header to fold or unfold it. Long-press a card's header to change its size (**S**, **M**, **L**), toggle **Hide when nothing plays** on **Now playing**, open **Choose what it shows** on **Control**, **Send** or **System & power**, **Hide from Home** (with **Undo**), or open **Edit Home**. The device's own card (the PC, phone or tablet) has no header outside **Edit Home**; change its size there.
- **Edit Home:** Tap the pencil button at the top of Home (in **More options** ⋮ when the screen is too narrow for every button beside the title) to reorder cards with up/down buttons, resize them, choose which actions appear inside a card, hide or add cards from **Add cards** (which also lists every card on Home with Move up, Move down and Hide), undo or redo up to 50 steps, reset to the default layout, or apply the layout to all paired PCs (when two or more PCs are paired). Tap **Done** or press Back when finished; an **Undo** bar lets you revert the whole edit session.
- **TalkBack:** In normal mode every card offers **Hide from Home** and **Edit Home** custom actions. In edit mode each card announces its position and size and offers **Move up**, **Move down**, **Make smaller**, **Make larger**, **Choose what it shows** and **Hide from Home** actions.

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
| **Stop looking after** | **Never stop** | With no PC reachable for 15 minutes, 1 hour or 4 hours, the phone stops looking until the network changes or you open NectarLink. Its notification says so. With **Never stop**, it keeps looking. |

### 3. Permissions

Each permission row shows its live state (**On** / **Allowed** vs **Off**) and a direct button (**Allow** or **Manage**) that opens the exact Android system prompt or settings screen:

| Section & Setting | Power Level / Purpose |
| :--- | :--- |
| **Notifications › Ring sound** | Picks what plays when a PC rings this phone to find it, from Android's alarm sounds and ringtones (each plays as you tap it). **Default** is your alarm sound. Whatever you pick rings at full volume on the alarm stream, even on silent. If the sound is gone, the alarm sound rings instead. |
| **Notifications › Show notifications on your PC** | Grants Android Notification Listener access so phone notifications, inline replies, and actions work on your PC. Includes an **App info** helper on Android 13+ if **Allow restricted settings** is needed. |
| **Control from your PC › Use your PC's mouse and keyboard** | Enables NectarLink's Android Accessibility Service (`Assist` power level) so you can tap, swipe, and type on your phone from your PC during screen mirroring or via **Type on phone**. |
| **Control from your PC › Keep Assist in Android's Accessibility list** | **Off** by default; not in the Google Play build, which always lists it. While `Assist` is off, NectarLink hides it from Android so banking apps don't see it, and lists it again when you turn it on from NectarLink. On, it stays in Android's Accessibility settings, so you can turn it on from there too, and banking apps can see it. |
| **Control from your PC › Hide the phone's keyboard while typing from your PC** | **On** by default. While `Assist` is running, keeps Android's on-screen keyboard out of the way while a PC types on the phone's screen, and brings it back as soon as typing stops, mirroring ends, the connection drops, or after 30 seconds idle. |
| **Control from your PC › Elevated** | Sets up or manages the `Elevated` power level via Android's built-in Wireless Debugging, Shizuku or root (real-time touch dragging, gamepad, `app window` streaming, background clipboard sync, Android 15+ sensitive OTPs, in-call mute/hold/speaker, and Wi-Fi/Bluetooth toggles). |
| **Control from your PC › Turn on Wireless debugging by itself** | **On** by default, shown once `Elevated` is set up through Wireless debugging. Elevated needs Wireless debugging, so NectarLink turns it back on when it finds it off, on any Wi-Fi. Turn this off to switch it on yourself in Developer options. |
| **Control from your PC › Do Not Disturb and silent mode** | Grants Notification Policy Access so your PC can toggle Do Not Disturb and set the ringer to silent. |
| **Control from your PC › Screen brightness** | Grants Modify system settings (`WRITE_SETTINGS`) so your PC can adjust your phone's screen brightness slider. |
| **Background & battery › Stay reachable in the background** | Requests Android's unrestricted battery usage exemption (`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`) and displays step-by-step instructions tailored to your phone's manufacturer (Samsung, Xiaomi, OnePlus, Oppo/Realme, Vivo, Huawei, Pixel) with a **Battery settings** button. |
| **Background & battery › Battery limit alerts** | **Off** by default. Reminds you to unplug at an upper limit (70 to 95%, 80% by default) and to plug in at a lower one (10 to 30%, 20% by default), silent at night if you like, and on your PCs too. Android doesn't let apps stop charging, so these only remind. Details in [Charging limits](input-and-control.md#charging-limits). |
| **Background & battery › Wake when PC is nearby (Companion Device)** | Associates your paired PC with Android's `CompanionDeviceManager` so Android wakes NectarLink automatically when your PC's Bluetooth LE beacon is in range. The PC broadcasts it only while a phone has this set up, and what it broadcasts changes every 15 minutes, so only your paired phones recognise it. |
| **Calls, contacts and messages › Calls on your PC** | Grants phone state, call log, and call control permissions. |
| **Calls, contacts and messages › Contacts on your PC** | Grants contact read access so names and avatars appear in Calls and Messages on your PC. |
| **Calls, contacts and messages › Text from your PC** | Grants SMS permissions to read and send texts on your PC. |
| **Photos and videos › Photos and videos on your PC** | Grants media access (`Allow all` or `Select photos`) so you can browse your camera roll and get new screenshot alerts on your PC. |
| **Photos and videos › All files access / Selected folders only** | Configures whether File Explorer storage mounting and folder sync can access your whole shared storage (`MANAGE_EXTERNAL_STORAGE`) or only specific folders you pick with Android's folder picker (`Add folder` / `Remove`). |
| **Photos and videos › Open files shared from the PC** | **Off** by default. A photo or document the PC hands off to the phone opens as soon as it arrives. When off, it's saved to `Download/Nectarlink` and its notification has an **Open** button. |
| **Photos and videos › Show received files in** | **Android's Downloads** by default. The file manager that **Show in folder** opens, from a received file's notification or the Timeline, at `Download/Nectarlink` or the folder the PC sent. Lists the apps on the phone that can show a folder. |

### 4. Features & Data (and About)

| Section & Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Clipboard › Background clipboard access** | **Allow** / **Manage** | Opens the `Elevated` Wireless Debugging setup so clipboard changes on your phone sync to your PC automatically in the background. |
| **Clipboard › Suggest actions for copied text** | **On** (default) | Shows context chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when text arrives from your PC. |
| **Screen › Resolution**, **Frame rate** | `480p`, `720p` (default), `1080p`; `15`, `30` (default), `60` fps | What a new stream of your PC's screen starts with. The quality button in **Control PC › Screen** changes it while you watch. |
| **Control your PC › Touchpad speed** | `0.5x` to `2.5x` (`1.0x` default) | Adjusts the pointer sensitivity of the remote touchpad when controlling your PC from your phone. |
| **Control your PC › Stylus › Use as a pen** | **On** (default) | On a phone or tablet with a stylus: the stylus is the PC's own pen on its screen, with pressure and tilt, on a Windows or Linux PC with NectarLink 0.1.7 or later. Off, it's a finger, as before. |
| **Control your PC › Stylus › Side button** | **Pen button** (default), **Eraser** | **Pen button** sends the PC's own pen button (right click in most apps). **Eraser** erases while you hold it, for a pen with no eraser end. On a phone with Samsung's Air command, turn off **Open Air command with Pen button** in S Pen settings, or Air command opens first. |
| **Control your PC › Stylus › Pressure feel** | **Soft**, **Normal** (default), **Firm** | How hard you press for a full line. **Soft** reaches full pressure sooner, **Firm** later. For apps with no pressure curve of their own, such as Photoshop and OneNote. |
| **LocalSend › LocalSend** | **Off** (default) | Enables sending and receiving files with nearby LocalSend devices on your Wi-Fi network (always prompts before saving incoming files). |
| **Data & storage › Notification history** | Informational summary | Explains that notifications are mirrored live to paired PCs and not stored a second time on the phone. |
| **Data & storage › Clipboard history** | **On** (default) + **Clear** button | Toggles the Android Keystore AES-256-GCM encrypted 50-item (7-day / 128 MB) clipboard history on this phone and lets you clear it. |
| **Data & storage › Timeline** | `30d`, `90d` (default), `1y`, `All` + **Clear** button | Sets how long cross-device `Timeline` entries are kept on this phone (up to 5,000 items) and lets you clear them. |
| **Data & storage › Message cache** | **Clear** button | Clears temporary MMS staging files (automatically cleaned up after 5 minutes). |
| **Data & storage › Photo thumbnails & camera cache** | **Clear** button | Clears temporary Continuity Camera captures (automatically cleaned up after 24 hours). |
| **Data & storage › Received-file history** | **Clear** button | Clears the transfer log without deleting any saved files in `Download/Nectarlink`. |
| **Data & storage › Clear everything...** | Confirmation dialog | Deletes all clipboard history, `Timeline`, transfer records, and temporary caches on this phone while keeping your paired PCs and settings. |
| **About › NectarLink `<version>` & Check for updates** | **Check for updates** button | Shows the installed version and checks the channel's signed update feed for a newer APK, checked against its SHA-256 before it installs. |
| **About › Update channel** | **Stable** (**Nightly** on a nightly build) | As on the PC. A paired PC tells the phone about new builds, so the phone rarely checks on its own: once a day on **Stable**, every six hours on **Nightly**, and when the app opens. |
| **About › Check for updates automatically** | **On** | Checks GitHub for a newer build on its own: on the schedule above and when a paired PC hears of one. Off, the phone checks only when you tap **Check for updates**, and **Install updates automatically** is off with it. |
| **About › Install updates automatically** | **On** | Installs a newer build by itself. Android 12 and later install it without asking once NectarLink has installed an update before; otherwise a notification asks for one tap. Needs **Install unknown apps** allowed for NectarLink. |
| **About › Send an anonymous daily count** | **On** | As on the PC. |

<p align="center">
  <img src="images/android-update.png" alt="About in the Android app with Install updates automatically" width="360">
</p>
