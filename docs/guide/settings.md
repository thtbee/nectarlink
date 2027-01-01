# Settings Reference

This page explains every setting in the PC app (Windows, Linux and macOS) and the Android app one by one, including its exact in-app label, default value, and what changing it does.

<p align="center">
  <img src="images/settings-appearance.png" alt="Categorized two-pane Settings screen in NectarLink for Windows" width="760">
</p>

## PC App Settings

Settings lists 22 sections in three groups: **Your devices**, **Features** and **App**. By default a sidebar shows one section at a time. **Appearance › Settings layout** switches to **One page**, which lists every section with a header that folds it open where it is; several can be open at once, and **Fold all** closes them. Windows narrower than 680 pixels always show one page. In a short window the sidebar scrolls, with a scrollbar beside it, and keeps the section you open, or move to with `Tab`, in view.

**Search**, at the top, finds a setting in any section, folded or not, and shows it as *Section › Setting*. The best match comes first and `Enter` opens it: its section opens, and the row is outlined for a moment. Search looks at names, choices and descriptions, and knows other words for many settings: *dark mode* finds **Mode**, *download folder* finds **Save received files in**. English words work in every language, Chinese also by its pinyin, and small typing mistakes are forgiven when nothing else fits. After the first 12 results, **+5 more** shows the rest. The Command Palette (`Ctrl+K`) finds the same settings.

After the update that brought One page, Settings asks once whether to try it. **Try** switches; **Not now**, Escape or a click outside keeps the sidebar, and it doesn't ask again. A new install doesn't ask.

A feature's section starts with a card for each paired device it works with, holding that device's switches for the feature on this PC, then the options for the whole app. A switch the device hasn't allowed yet is greyed with a button under it (**Allow Contacts on Pixel 9**, **Allow this on Pixel 9**), which opens the right screen on the phone; it then says *Sent. Finish on Pixel 9.* A phone on 0.1.6 or older gets the reason and *Open NectarLink on Pixel 9 to allow it* instead of the button. A section's header shows **Needs permission** when something switched on can't work on a device yet, and **Limited** when it works with a limit, such as the clipboard at Assist. All of it comes from the same capability matrix the app uses everywhere ([Capabilities](../architecture/capabilities.md)).

Preferences are stored atomically in `%LOCALAPPDATA%\Nectarlink\desktop-settings.json`, and the per-device switches in the local SQLite database (`nectarlink.db`). `desktop-settings.last.json` beside it is a copy of the last save. If a value in the file can't be read, only that setting is reset (sync, history and the daily count go off); if the file can't be read at all, the copy is used. The file as it was stays there as `desktop-settings.old-<day>.json`. Links to the old sections (Camera & Audio, Files & Sync, Community, Report a problem) open where those settings are now.

---

## Your devices

### 1. Devices

Every paired device in its own card, with its connection, **Unpair**, **Pin to the sidebar** (keeps it in the sidebar, in the order you choose, for switching in one click; see [Several Devices](getting-started.md#several-devices)), and for a phone **Join this phone's hotspot** (the saved Wi-Fi network this PC joins when Instant Hotspot turns it on) and **Share Wi-Fi** (`wifi_share`, on until you turn it off): give the phone one network this PC knows, and take ones it shares, after asking you each time (see [Sharing a Wi-Fi Network](wifi.md)). **Bluetooth only** (off, Windows and Linux) connects this PC and that phone over Bluetooth and no other way; when it can't be turned on, the row says what's missing (see [Only Bluetooth](getting-started.md#only-bluetooth)). When a phone allows mirroring and control only while it's near this PC, its card says so, with **Ask on phone** to change it there (see [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc)). Below them: **Pair a new device** and **This PC's name**, how this PC shows on your phones and other PCs (empty uses the computer's name). With nothing paired, the card offers **Pair a device** and **Install on a phone**.

---

### 2. Permissions

What each device allows, read-only, since it's granted on the device: its power level (**Standard**, **Assist** or **Elevated**) with **Change on phone**, the Android permissions it hasn't allowed, then **Not allowed for this PC**, its own switches for this PC that are off (*Browse this phone's storage*, *Use this phone as a microphone*, *Unlock this PC with your fingerprint*, *Share my clipboard with it*, *Accept its clipboard*, *Open its links here*), each with **Ask on phone**. Everything allowed folds into one row. The header counts what's left to allow. A last card lists what this PC needs itself: the virtual camera add-on, and NectarLink in Program Files for unlocking with the phone. This PC's own switches for each device are in the features, never here.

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
| **Media during calls** | **Pause** on Windows and Linux, **Nothing** on macOS | What media playing on this PC does when your phone rings or is in a call: **Pause** it and play it again when the call ends, **Lower the volume** to a quarter and put it back where it was afterwards (also after a crash, at the next start; a level you set during the call is kept), or **Nothing**. If the call's sound moves to this PC, a lowered volume comes back and the media pauses instead on Windows and Linux. On macOS, **Pause** is unavailable and a saved **Pause** acts as **Nothing**. |
| **Not for calls my phone keeps quiet** *(shown unless Media during calls is Nothing)* | **On** | Leaves PC media alone while a call rings that your phone keeps quiet: Do Not Disturb holds it back, or the ringer is on vibrate or silent. Answering it pauses or lowers the media as usual. |
| **Microphone for calls** *(Windows and macOS)* | System default | Which microphone this PC uses when you talk through it on a call. |
| **Speaker for calls** *(Windows and macOS)* | System default | What a call plays on when you talk through this PC: the system's default, Windows' device for calls, or one output of its own, such as a headset. If the one you chose isn't there, the call stays on your phone. |
| **Test call audio** | **Test** button | Speak into this PC's microphone and hear it come back through the phone, with the levels a call would use. Works without a call. |
| **Also use the Mac's Contacts** *(macOS)* | **Off** | Adds the people only this Mac knows, for names and pictures on calls and messages. macOS asks once. |

---

### 5. Messages

Uses SMS and Contacts on your phones. **Copy one-time codes** is in Clipboard.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Messages** (`messages`) | **On** | Syncing SMS/MMS conversations and Unified Conversations, and sending text or MMS replies from the PC. |
| **Back up texts and calls** (`backup`) | **Off** | Keeps an encrypted copy of the phone's texts, picture messages and call history on this PC, once a day while it's connected. The phone must allow it too. See [Backing Up Texts and Calls](messages.md#backing-up-texts-and-calls). |
| **Back up contacts** (`contacts_backup`) | **Off** | Keeps the phone's contacts as a vCard file in this PC's Documents folder, not encrypted, checked once a day while it's connected. The phone must allow it too. See [Backing Up Contacts](messages.md#backing-up-contacts). |

**Texts and calls backup** shows, for each phone with a backup, how many texts, picture messages and calls it holds and when it last ran, with **Back up now**, **Save as file** (one JSON file, not encrypted) and **Delete** (asks first, and turns **Back up texts and calls** off for that phone). Backups of phones you've unpaired are listed too, with **Save as file** and **Delete**.

**Contacts backup** shows, for each phone with one, how many contacts it holds and when it last ran, with **Back up now** and **Show in folder**.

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
| **Quiet while this PC is locked** | **Off** | No pop-ups while the PC is locked; notifications still collect on Home. |
| **Don't receive while this PC is locked** | **Off** | The phone sends nothing until you unlock, then Home shows what's still on the phone. |
| **Notification sound** | **On** | Notifications play the system's notification sound when they pop up. Off, they pop up without one. Calls still ring. |
| **Pop-ups that stay** | No app | For the apps you pick with **Choose apps**, NectarLink shows a pop-up of its own instead of the system's. **How long they stay** is **15 seconds**, **1 minute** or **Until closed** (default). Not on macOS, nor on GNOME with Wayland. See [Pop-ups That Stay](notifications.md#pop-ups-that-stay). |
| **Media during notification sounds** | **Nothing** | What media playing on this PC does while a notification makes a sound on your phone: **Pause** it on Windows and Linux, or **Lower the volume** to a quarter, and put it back a moment after the last sound. Silent notifications, ones Do Not Disturb holds back, a phone on vibrate or silent, and calls leave it alone. Needs Android 10 or later on the phone. |
| **Don't receive while your phone is away** | Set on each phone | Read-only: what the phone is set to (**Set on <phone>: On** or **Off**). **Ask on phone** opens the setting on the phone. See [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc). |
| **Keep pop-ups paused after a restart** | **Off** | **Pause pop-ups** on Home stays on until you resume them, even after a restart. |
| **Badge counts** | **New since you looked** | What the badge on **Notifications** in the left rail counts: what came since you last opened **Notifications** or a notification, or **Everything on the phone** you can clear. |
| **Open texts and calls here** | **Off** | Clicking a text or call in the Notifications list opens it in **Messages** or **Calls** instead of the phone's app in a window. |
| **Badge on the app icon** | **On** | Shows on NectarLink's icons that texts or missed calls are waiting: a dot on Windows, a number on a Mac and on Linux docks that show one. See [Badge on the App Icon](notifications.md#badge-on-the-app-icon). |
| **Follow the phone's Do Not Disturb** | **Off** (default) | Mutes Windows notification popups on this PC whenever your phone is in Do Not Disturb mode (notifications still wait quietly in the NectarLink feed). Incoming call popups follow it too, except calls your phone's Do Not Disturb lets ring through. |
| **Quiet hours** | **Set a schedule** button | Opens Windows 11 **System › Notifications** settings to configure automatic Focus / Do Not Disturb schedules. |
| **Per-app notification rules** | `Show` (default), `No pop-ups`, `Not when open on PC`, `Hide` | For every phone app that has posted a notification: **Show** displays both Windows popups and feed cards; **No pop-ups** keeps alerts in the NectarLink feed without desktop popups; **Not when open on PC**, for apps that also run on this PC, does that only while the app is open here; **Hide** blocks that app's notifications completely. Each app shows its icon, or its first letter until one arrives. Right-click an app (or press the Menu key or `Shift+F10` on it) and choose **Remove from list** to take it off with its rule; it comes back as a new entry if it sends a notification again. |
| **Forward PC notifications** | **Off** (default) | Sends the PC's alerts to connected phones. On Linux, other apps' desktop notifications; on Windows and macOS, only your automations' alerts. See [Forwarding PC Notifications](notifications.md#forwarding-pc-notifications-to-your-phone-optional). |
| **Battery alerts** | **On** | Shows a desktop notification when a connected phone's battery drops low or reaches a full charge. They come even when that phone's **Notifications** switch is off. The other way round, the phone says when a connected laptop's battery drops to 15% unplugged, once until it's charged again; turn that off on the phone with **Settings › Battery and background › Other devices' battery alerts**. |
| **Low battery at** and **Full charge target** *(with Battery alerts on)* | 15%, and 100% | When the low battery alert comes (5 to 30%), and when the full one comes (75, 80, 85, 90 or 100%). A phone with its own **Battery limit alerts** on sends its limits, and the PC alerts at those instead: **Galaxy A35 reached 80%**, **Unplug it to protect the battery.** The phone's card on Home then says **Unplug** or **Low** with the level. |
| **Disconnect alerts** | **Off** | Shows a notification on this PC when a connected phone stays disconnected for 5 seconds. Brief reconnects and quitting NectarLink don't trigger it, and reconnecting clears the alert. While it's on, the PC checks on your phones every 5 seconds, also with their screens off, so they sleep less. |

---

### 7. Photos

Uses Photos and videos on your phones. **Sync on Wi-Fi only**, which photo backup follows, is in Files.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Photos** (`photos`) | **On** | Browsing the phone's camera roll, screenshots, and albums in the **Photos** page and receiving new photo alerts. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Photo backup** *(per phone)* | **Off** | Copies new photos from every album into a folder on this PC, by year and month, never deleting anything. With **Include videos**, **Back up now** and a folder of your choice. A photo you edit on the phone is copied again, beside the one from before. **Back up everything again** copies the whole library once more, for a folder you moved or emptied; what's still in it isn't copied twice. A phone that's reset and paired again goes on with its backup and its synced folders. An item that can't be saved is tried again later, less often each time, and after a few tries you get one notice. |

---

### 8. Files

Both ways, plus folder sync and sending. Uses Storage on your phones.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Files** (`files`) | **On** | Sending and receiving files, folders, and `Handoff` links/documents. |
| **Show the phone in File Explorer** (`storage`) | **Off** (and the phone's own **Browse this phone's storage** for this PC) | Mounting the phone's storage under `%USERPROFILE%\Nectarlink\<Phone name>` via Windows Cloud Files (includes an **Open** button when enabled). |
| **Voice recordings** (`recordings`) | **On** | Receiving voice notes recorded on the phone. |
| **Open links from this phone** (`links`) | **On** | Opening the web links and map locations this phone sends in your browser. Turned off, the phone hears that links are off for it here. |
| **Open links from this PC** (`links`) | **On** | The same for another paired PC: links it sends with **Open a link** open in your browser. Turned off, that PC is told links are off for it here. |
| **See this PC's folders** (`pc_folders`) | **Off** | Letting this device look at the folders **Your PC in your pocket** shares, and download from them. It can't add, change or delete anything there. |
| **Remote PC file access** (`remote_files`) | **Off** | Allowing storage browsing when the phone and PC are connected over mobile data / relay (**Connect over mobile data**) rather than your local Wi-Fi network. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **File Explorer Send to** | **On** (default) | Adds your paired phones and PCs to the right-click **Send to** menu in Windows File Explorer. |
| **Screen-edge file drop** | **Off** (default) | Windows only. Drag files to the edge of the screen and a pill slides out there; drop them on it to send them to your phone, or hold `Shift` to send and open them on the phone. Only while a phone is connected, and not over fullscreen apps. |
| **Drop edge** | **Right** (default), **Left** | Which edge of the screen the pill comes out from. Shows while **Screen-edge file drop** is on. |
| **Save received files in** | `Downloads\Nectarlink` (default); **Choose folder** / **Reset to default** | The folder files from your devices are saved in. If the folder you chose isn't there or can't take files, they go to `Downloads\Nectarlink` and NectarLink tells you once. Mirror screenshots and recordings stay in `Downloads\Nectarlink`. |
| **Show the phones' folders in** | `~/Nectarlink` (default); **Choose folder** / **Reset to default** | Linux only. The folder your phones' folders are mounted in, also outside your home folder. It has to be one your user can write to. See [Mounting Phone Storage on Linux](files-and-transfers.md#mounting-phone-storage-on-linux). |
| **Open files shared from the phone** | **Off** (default) | When you share a single photo or document from the phone, opens it in its default Windows app as soon as it arrives. When off, the file is saved in the folder for received files without opening anything. |
| **Copy received files** | **On** | Automatically places small incoming files received from your phone onto the Windows clipboard (`CF_HDROP`) so you can press `Ctrl+V` to paste them anywhere. |
| **LocalSend on local network** | **Off** (default) | Enables the built-in LocalSend v2.1 client and server (UDP/TCP port `53317`) to send and receive files with nearby LocalSend devices on your Wi-Fi network without pairing. |
| **Voice recordings** | Format: `M4A` (default), `MP3`, `WAV`, `FLAC`; Folder: **Choose folder** / **Reset** | Sets where incoming voice notes from your phone are saved (`Documents\Nectarlink Recordings` or `Downloads\Nectarlink` by default) and automatically converts them to MP3, WAV, or FLAC if selected. |
| **Synced folders** | **Sync now**, **Add folder**, per-rule toggle, **Edit** & **Remove** | Configures automatic folder sync rules. The phone folder is a one-tap chip, a typed path, or one picked with **Browse the phone's folders**. Each rule syncs **Phone to PC**, **PC to phone** or **Both ways** (keeping conflict copies), with BLAKE3 integrity verification, optional gitignore-style **Ignore patterns** (with preset chips and `!` negation), and an **Include dotfiles** switch (off by default; specific dotfiles can also be opted in with `!` patterns). Newly ignored files stop syncing and are never deleted on either side. See [Automatic Folder Sync](files-and-transfers.md#automatic-folder-sync). |
| **Check synced folders every** | **1 min** (default); **5 s**, **15 s**, **30 s**, **5 min**, **15 min** | How often this PC checks synced folders while connected. Shorter intervals slow down to every 10 minutes while nothing changes, to save phone battery. **5 s** uses more of the phone's battery; big folders and the phone's battery saver slow it down. |
| **Sync on Wi-Fi only** | **Off** | Folder sync and photo backup wait while the phone is away, so they don't use its mobile data. |
| **Your PC in your pocket** | **Off** (default) | Shares your PC's `Downloads`, `Documents`, `Desktop` and `Pictures` folders, to look at and download from, with the devices that have **See this PC's folders** on. |

---

### 9. Clipboard

Copy on one device, paste on another. Clipboard history is in Storage and privacy, and **Copy received files** in Files.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Clipboard** (`clipboard`) | **On** | Sharing copied text, HTML, images, and files between this PC and the selected phone. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Clipboard access** *(macOS, shown only while macOS blocks it)* | **Allow…** | Shown when macOS is set not to let NectarLink read what you copy, so nothing is sent from the Mac. **Allow…** opens **System Settings › Privacy & Security**. |
| **Sync clipboard** | **On** | Automatically sends text and images copied on this PC (`Ctrl+C`) to connected phones and paired PCs. |
| **Keep trying to send to offline devices for** | `1 day` (`Never`, `1 hour`, `1 day`, `1 week`, `Until sent`) | How long what you send with **Send clipboard** waits for an offline device. What you only copy goes to the devices that are connected then, and doesn't wait. Picking **Never** skips queueing clips for offline devices and drops any waiting clips; picking **Until sent** keeps them until delivered. |
| **Clipboard follows control** | **On** | Sends the PC clipboard to the phone when you start controlling it: the mouse moves into its mirror window, or a remote control session starts. |
| **Suggest clipboard actions** | **On** | Offers one-click context chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when a web link, street address, phone number, parcel tracking number, or email address arrives from your phone's clipboard. |
| **Copy one-time codes** | **Off** | Automatically copies 4-to-8-digit verification codes detected in incoming phone notifications and SMS messages onto your PC clipboard. |
| **Clear copied codes** *(with Copy one-time codes on)* | **On** | Takes a code that was copied automatically off the clipboard again after 45 seconds. Only that copy goes: if anything was copied meanwhile, even the same code again, the clipboard is left alone. On Linux this needs a Wayland desktop that lets apps use the clipboard in the background, such as GNOME, KDE Plasma or Sway; elsewhere the code stays. |
| **Sync copied passwords** *(Windows and Linux)* | **Off** | Also sends what password managers mark private. It leaves the phone's clipboard after a minute where Android allows it and is never kept in history. |
| **Smaller photos for apps that need PNG** *(Linux)* | **Off** | Shrinks only the `image/png` copy of large copied photos to at most 2048 px on the longest side. Apps that take JPEG still get the original photo. |
| **Apps kept out of clipboard history** *(Windows)* | Empty list | Lets you list apps whose copies stay out of clipboard history. Each app can be set to **Excluded** (neither saved to history nor sent to other devices) or **History only** (kept out of history on both devices while still syncing the latest copy). Add from currently running windowed apps or browse for a `.exe` file; matches by executable file name (case-insensitive). New apps start as **Excluded**. What a password manager marks private is never saved to history and never syncs as a normal copy, even from a **History only** app. |

**Clipboard history**, its limits on this PC (with history off in Storage and privacy, they wait for it):

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Incognito mode** | **Off** | Stops this PC saving new clips to its history. Clips still sync. The Shelf's header has the same switch, and can turn it on for 15 minutes or 1 hour; the minutes left show here then. |
| **Move a copied item to the top** | **On** | Copying something already in history moves it to the top of recent clips. Pinned clips stay where they are. |
| **Maximum saved clips** | `50` (`25`, `50`, `100`, `250`, `500`) | The oldest clips go first. Pinned clips don't count. |
| **Keep clipboard history for** | `1 week` (`1 hour`, `1 day`, `1 week`, `30 days`, `Forever`) | How long unpinned clips stay. |

**Shelf**, how it opens and closes:

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Paste clip on double-click** | **On** | Double-clicking a clip in the Shelf copies and pastes it into the previously active window (using `Shift+Insert` in terminals on Windows and X11), then restores your previous text clipboard if nothing else copied since. Falls back to copy-only on Wayland, and on macOS unless Accessibility permission is already granted. Turn off to only copy. |
| **Close Shelf after copying** | **Off** | Hides the Shelf after you copy a clip from it. A pinned Shelf stays open. |
| **Close Shelf after leaving it** | `Immediately` (`5 seconds` up to `15 minutes`) | How long an unpinned Shelf waits before closing when you click away. Coming back cancels the countdown. |
| **Show which device each clip came from** | **On** | Lists the device name under each clip in the Shelf. |
| **Open Shelf at screen edge** *(Windows)* | **Off** | Opens the Shelf when the pointer reaches the edge of the main screen. It waits while a full-screen app or game is in front. When on: **Screen edge** (`Left`, `Right`, default `Right`), **Trigger position** (`Top`, `Center`, `Bottom`, default `Center`), **Trigger height** (`15%`, `25%`, `50%`, default `25%`), **Trigger thickness** (`2 px`, `4 px`, `8 px`, default `4 px`) and **Edge indicator** (`Off`, `Neutral`, `Accent`, default `Off`). |

---

### 10. Screen

Mirroring and app windows on this PC, and this PC's screen on your phones.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Screen mirroring** (`mirroring`) | **On** | Mirroring the phone's screen and opening phone apps in windows (`app window`) on this PC. |
| **Keep phone screen off** | **Off** | Mirroring and app windows start with this phone's screen off. Needs Elevated. |
| **Share PC screen to phone** (`pc_mirror`) *(Windows and Linux)* | **Off** | Letting this phone view this PC's screen (reverse mirroring) without asking each time. While it's off, the PC asks when the phone wants to view it. |
| **Share this PC's screen** (`pc_screen`) *(Windows and Linux, another PC's card)* | **Off** | Letting that PC see this PC's screen without asking each time. While it's off, this PC asks. See [Two PCs Together](pc-to-pc.md#the-other-pcs-screen). |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Mirror quality** | **Balanced** | **Sharper** is the phone's full resolution, **Smoother** holds up on weak Wi-Fi, **Adaptive** lowers the picture while this PC can't keep up. |
| **Frame rate** | **60** | 30, 60, 90 or 120 frames a second, where the phone's screen refreshes that fast. |
| **Enter sends messages**, **Right-click is a long press** | **Off** | How the keyboard and mouse act on the phone. Enter sends messages works wherever this PC types on the phone: mirroring and app windows, **Type on phone**, and the mouse over the screen edge. Right-click is a long press works in mirroring and app windows. |
| **Real mouse in apps** | **Off** | Apps on the phone see your mouse as a mouse, with hover, right-click, middle-click and the wheel, instead of a finger. Needs Elevated and NectarLink 0.1.9 on the phone; other phones keep getting a finger, and the row names the connected ones that do. See [A Real Mouse in Apps](mirroring.md#a-real-mouse-in-apps). |
| **Phone's desktop in a window** | **Off** | A trial, shown only with a connected phone that says it has a desktop. Adds a button to **Apps** that opens it. See [The Phone's Desktop in a Window](mirroring.md#the-phones-desktop-in-a-window-trial). |
| **Toolbar in mirroring and app windows**, **Toolbar layout**, **Toolbar beside the picture** | On, **Top bar**, Off | Whether the window's toolbar shows, as a row, a side bar or compact, and whether it gets its own strip beside the picture. |
| **Resolution**, **Frame rate** *(under This PC's screen on your phones)* | **Follow phone** | Choose 480p, 720p, 1080p or 1440p and 15, 30, 60 or 90 frames a second for the next stream. **Follow phone** uses the phone's choice for that setting. A fixed value overrides it. |
| **Choose the shared screens again** *(Linux with Wayland)* | Nothing chosen | Your system's dialog asks once which screens to share, and the choice is kept. After adding a monitor, click **Ask again**: the dialog opens the next time a device looks at this PC. What's shared now goes on. |
| **Turn off the extra monitor when it isn't used** *(Windows)* | **On** | For a virtual monitor that [another PC shows](pc-to-pc.md#as-a-monitor): Windows turns it off 30 seconds after that PC stops, and it's back in its place when that PC shows it again. |

---

### 11. Camera

The phone as a webcam, photos and scans. Uses Camera on your phones. The **Take photo** and **Scan document** shortcuts are in Shortcuts and rules. On Windows, until the virtual camera add-on is set up, a note at the top offers **Set up**.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Webcam** (`webcam`) | **On** | Using this phone's camera as a webcam and taking photos and scans with it. |
| **Share PC webcam to phone** (`pc_camera`) *(Linux)* | **Off** | Letting this phone watch this PC's webcam without asking each time. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Virtual camera add-on** | **Set up** / **Remove** | Registers or unregisters `nectarlink_vcam.dll` with Windows (Media Foundation on Windows 11, DirectShow on Windows 10; requires a one-time Administrator prompt) so **NectarLink Webcam** appears in Zoom, Teams, Meet, and OBS. On a Mac it installs or removes the camera extension, which you then allow once in System Settings (**Open System Settings**); that needs NectarLink signed with an Apple Developer ID. |
| **Source** | **Camera** | What streams to NectarLink Webcam. **Phone screen** needs **Screen mirroring** for that phone. **Video file** is available on Windows, and **PC window** on Windows and Linux with X11. |
| **Phone** *(shown for Camera or Phone screen when more than one phone is paired)* | First paired phone | Picks which paired phone provides the webcam video feed. When another phone starts its camera for this PC meanwhile, the one in use stays, and a notification offers **Switch**. |
| **Video file** *(Video file source)* | No file selected | Choose a local video to play on a loop. |
| **Window** *(PC window source)* | No window selected | Choose an open window to stream. **Refresh** updates the list. |
| **Camera** *(Camera source)* | `Back` (default), `Front` | Selects the phone's rear or front camera lens. |
| **Mirror image** | **Off** (default) | Flips the webcam video horizontally. |
| **Resolution** | `720p` (default), `1080p`, `4K` | Sets the vertical resolution (`720`, `1080`, or `2160`) of the webcam video stream at 30 fps. |
| **Flashlight on with the back camera** | **Off** | Turns the phone's flashlight on when the webcam starts with the back camera. |
| **Start when an app opens the camera** *(Windows, Camera source)* | **Off** | Starts the phone's camera when an app opens NectarLink Webcam, and stops it about 10 seconds after the last one closes it. The phone asks first, unless you let this PC start its camera without asking. See [Starting with your apps](cameras-and-audio.md#starting-with-your-apps). |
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
| **Play one at a time** | **Off** | Pressing Play in NectarLink (Now playing on Home, the tray flyout, Nectar Island) pauses everything else playing on this PC and your phones. Players you start in their own apps aren't affected. |
| **Plain Now playing** | **Off** | Now playing on Home and in the tray flyout keeps the app's own colors, with no glow from the artwork behind it. In the flyout the card takes a calm surface with a touch of your accent color. Graphite already looks this way. |
| **Player order** *(Windows and Linux)* | **Automatic** | The order of this PC's player buttons on the **Now playing** card: as Windows or Linux lists them (**Automatic**), by name (**A to Z**), or your own (**Custom**). With **Custom**, drag a button on the card to move it, or focus it and press `Ctrl` with the left or right arrow; NectarLink remembers the order, and players it hasn't seen yet go at the end. |
| **Now playing layout** | **Compact** | Choose **Compact**, **Controls** or **Full** for Now playing on Home and in the tray flyout. |
| **Skip by** | **10 s** | How far the skip buttons in Now playing go, and **Skip back**, **Skip forward** and **Media icon mouse wheel** on the tray icons: **5**, **10**, **15** or **30** seconds. A skip stops at the start and just before the end, so the track never changes. |
| **Active player at bottom** | **Off** | In the all-players list, puts the active player below the others, so its buttons sit closer to a taskbar at the bottom. |
| **Show Open app button** | **On** | Keeps the open-app button in Now playing's header. Clicking the cover or title still opens the app. |
| **Show what's playing in Discord** | **Off** | Shows what's playing on your phone or this PC as your Discord status: "Listening to" and the player, the title, the artist (or the app) and the time, with the player's icon in the corner of the picture for common browsers, music and video apps. Discord fetches that icon from NectarLink's repository. It goes through the Discord app on this PC and appears once Discord is running. Discord shows it to people who can see your status. It clears when playback pauses or stops, and nothing shows for apps set to **Hide** under **Notifications** or while the PC is locked. |
| **Show the song's cover** (under **Show what's playing in Discord**) | **Off** | Makes the song's cover the picture in your Discord status, in place of NectarLink's icon. Players give NectarLink the picture itself, and Discord only takes a web address, so NectarLink looks the song up: it sends the title and artist to [MusicBrainz](https://musicbrainz.org), a public music database, and asks the [Cover Art Archive](https://coverartarchive.org) whether that release has a cover. Some players on Linux, such as Spotify, already give a public address, and then nothing is looked up. The cover appears a few seconds after the title. When the title and artist don't both match, as for many videos, podcasts and live versions, NectarLink's icon stays. |
| **Stream PC audio to phone** | **Off** (default) | Streams real-time Windows system audio (uncompressed 16-bit stereo) to your connected phone so you can listen through your phone's speakers or headphones. |
| **Mute this PC while a phone plays its sound** *(Windows and Linux)* | **On** | Mutes this PC's speakers while a phone plays its sound, so you don't hear it twice: with **Stream PC audio to phone**, **Play on phone** or **Sound on phone** on Windows, and with **Play on phone** or **Sound on phone** on Linux. They come back as they were when the sound stops, the phone disconnects or NectarLink quits, and at the next start after a crash. Speakers you muted yourself stay muted, and if you unmute them meanwhile, they stay on. |
| **Boost sound for phone speakers** | **Off** | Gives the PC's sound on your phone more bass and treble and makes it a little louder, for the phone's own speaker. Leave it off for headphones: then the sound goes as the PC plays it. |
| **Phone sound buffer** | **Low** | A bigger buffer smooths phone sound on a busy Wi-Fi, with a little more delay. |
| **Phone as microphone** and **Microphone volume** | Off, 150% | Starts the phone's microphone into an output; with a virtual audio cable, apps pick its other end as a microphone. |
| **Phone** *(under **Phone as microphone**, with more than one phone paired)* | First connected phone | Whose microphone to use. The one you started last stays chosen. Stop the microphone to change it. |
| **Start when an app opens the microphone** *(Windows and Linux)* | **Off** | Starts the phone's microphone when an app opens the one it plays into, and stops it about 10 seconds after the last one closes it. Needs a virtual audio cable or microphone as **Output**. The phone asks first, unless you let this PC start its microphone without asking. See [Starting the microphone with your apps](cameras-and-audio.md#starting-the-microphone-with-your-apps). |
| **Ring sound** | Default sound, or a file you pick | What plays when your phone rings this PC to find it. The ring is heard on a muted PC too: while it lasts, the speakers are on and at 60% or more, and then they go back as they were. **Choose file** picks a WAV, MP3, OGG or FLAC file (WAV, MP3, FLAC, AIFF or M4A on a Mac). **Play** tries it for five seconds, and **Use default** goes back to the system alarm sound. If the file is moved or won't play, the default sound rings instead. |

---

### 13. Control

Both ways: mouse, keyboard and Deck.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Remote mouse, keyboard and Deck** *(**Remote mouse and keyboard** on macOS)* (`remote_input`) | **Off** | Allowing this phone or PC to move the PC cursor and type keystrokes (plus presentation controls and standard `Deck` tiles on Windows and Linux). |
| **Answer administrator prompts from the phone** *(Windows, phones and tablets only)* | **Off** | Shows Windows' administrator prompts on this phone, where you answer Yes or No. Each Yes needs your fingerprint. The phone also sees the PC's screen behind the prompt, even with screen sharing off. Turning it on asks Windows for permission and shows a code to type on the phone. See [Answering administrator prompts from the phone](input-and-control.md#administrator-prompts). |
| **Run Deck shell commands** (`commands`) *(Windows and Linux)* | **Off** | Allowing this phone to trigger `Deck` tiles that execute custom shell commands on this PC. Only turn this on for a phone you trust. |
| **Phone controls** (`toggles`) | **On** | Viewing and changing the phone's volume, ringer mode, Do Not Disturb, flashlight, brightness, Wi-Fi, and Bluetooth from PC Home. |
| **Beside this PC** *(Windows and macOS)* | **Off** | Move the mouse past an edge of a monitor to use it on that device, and type there. Ctrl+Alt+Esc (Control+Option+Esc on a Mac) comes back. **Arrange…** opens **Around your monitors**, where you drag each device to its edge and set **Where the mouse crosses** (**Whole edge**). Once it has a place, the card also has **Zone height** (**Zone width** above and below), **Edge delay** (**0.2 s**), **Drag with left button to scroll** (**Off**, phones only), **Hide the PC pointer while it's on the phone** (**On**) and **Keep the mouse on this PC** (**Off**), which counts for every device. See [What the options do](input-and-control.md#what-the-options-do). |
| **Keys on that Mac** *(Windows, a Mac beside this PC)* | `As on Windows` (default), `As on a Mac`, `Your own` | What Ctrl, Win and Alt are there: Command, Control and Option, the keys in the same places as on a Mac's keyboard, or your pick for each. See [One mouse and keyboard for two PCs](input-and-control.md#one-mouse-and-keyboard-for-two-pcs-over-the-screen-edge). |
| **Keys on that PC** *(macOS, a PC beside this Mac)* | `As on a Mac` (default), `As on a PC` | What Command, Control and Option are there: Ctrl, Win and Alt, or the keys in the same places as on a PC's keyboard. See [From a Mac](input-and-control.md#from-a-mac). |
| **Control with HDC (HarmonyOS)** *(HarmonyOS 5 and later only)* | **Off** | Controls the phone's mirrored screen through Huawei's `hdc` tool, since HarmonyOS won't let NectarLink's app do it. Pick the `hdc` program, then the phone (**Refresh** lists the ones on a cable; **Connect** takes a wireless debugging address), and click **Test**, which presses Home on the phone. See [Mirroring](mirroring.md#controlling-a-harmonyos-phone-through-hdc). |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Mouse and keyboard permission** *(macOS)* | **Allowed** or **Allow…** | Shows whether macOS lets NectarLink move this Mac's pointer and type here for another PC or phone, and opens System Settings when needed. The list there has a different name in each macOS: [where to find it](input-and-control.md#allow-it-on-a-mac). |
| **OBS Studio** | Port `4455`, no password | Where Deck tiles with `obs:` commands (`obs:record`, `obs:stream`, `obs:scene:<name>`) reach OBS's WebSocket server on this PC. Enter the password from OBS's **Tools › WebSocket Server Settings** and click **Save**; it is stored encrypted with Windows DPAPI. **Test connection** checks the port and password. |

---

### 14. Lock, unlock and wake

From your phone, with your fingerprint.

Per paired device:

| Switch | Default | What It Controls |
| :--- | :--- | :--- |
| **Lock, sleep and wake PC** (`pc_actions`) | **On** | Allowing this phone to lock or sleep this PC, set the brightness of its screens and receive its MAC addresses for Wake-on-LAN. |
| **Unlock this PC with the phone** *(Windows and Linux)* | **Off** | Unlocks the lock screen with your fingerprint on the phone, once the phone allows it for this PC too. On Windows, setup requires your Microsoft account password or local Windows account password and NectarLink in Program Files or another folder only administrators can change. A phone that can't do it gets one line saying why instead, such as needing Android 11 or later and a fingerprint Android counts as strong. |

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Wake from your phone** *(Windows and Linux)* | Read-only status indicator (`Ready`, `Off in Windows`, `Check settings`, `No adapter`) | Inspects your active Windows network adapter and tells you whether Wake on LAN is enabled in Device Manager so your phone can wake this PC from sleep. |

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
| **Font** | `Theme` (default), `System`, or another installed font | The theme's own font, the system's UI font, or any font on this PC that has the letters for the app's language, such as Microsoft YaHei UI or Noto Sans SC. Each family is listed once, without its bold, light or italic faces, and is drawn upright at the theme's weights. A picked font replaces Graphite's serif headings and mono labels too; codes keep their mono font. Arabic and Persian letters the font doesn't have come from Vazirmatn, which is included. If the picked font is removed from the PC, the theme's font is used again. |
| **Text** *(Windows and Linux)* | `Automatic` (default), `Sharp`, `Smooth` | How text is drawn. **Sharp** uses the system's own renderer, which lines letters up with the screen's pixels. **Smooth** keeps their exact shapes. **Automatic** uses Sharp in Fluent and for Chinese and Japanese on Windows below 150% scale, and Smooth otherwise. |
| **Reduce motion** | `System` (default), `On`, `Off` | **On** keeps NectarLink's animations to a minimum, and Hive's comb holds still. On Windows and macOS, NectarLink's windows also open and close without the system's animation. **Off** keeps them even when the system turns animations off. **System** follows **Animation effects** in Windows (**Settings › Accessibility › Visual effects**), **Reduce motion** on macOS, and on Linux the desktop's setting: GNOME's **Reduce Animation** (or **Animations** off), and on KDE Plasma an **Animation speed** set to **Instant** or slowed down. A change in Settings takes effect at once. |
| **Match the screen's refresh rate** | **On** on Windows, **Off** on macOS and Linux | Scrolling and animations move once per refresh of your screen, so a 120 or 144 Hz screen shows them as smoothly as it can. Off, they move about 60 times a second. A change takes effect at once. |
| **System title bar** *(Linux)* | **Off** | Your desktop's own title bar and window buttons on NectarLink's main window, in place of NectarLink's, as KDE Plasma draws them for its own apps. The bar with the page's name stays below it. On GNOME with Wayland, which draws no title bars for other apps, it's a plain one in GNOME's style. Window managers without title bars, such as Sway and Hyprland, show only their border, so use their keys to close the window. |
| **Phone picture** | `Theme` (default), `Phone's wallpaper`, `Custom image…` | What the phone picture on Home shows on its screen. **Theme** uses the theme's colors. **Phone's wallpaper** shows each phone's home-screen wallpaper (NectarLink 0.1.7 on the phone, **Photos** on for it on both sides; on Android 13 and later the phone needs **All files access**, which the Google Play version doesn't have). **Custom image…** shows a picture from this PC for every phone; **Change image…** picks another. See [Home](home.md#the-phones-picture). |
| **Settings layout** | **Sidebar** | **Sidebar** shows one section at a time. **One page** lists every section, and each opens where it is. A narrow window always shows one page. |
| **Home layout** | | **Reset Home on all devices** puts every phone's Home back to the default cards and order, with **Undo** until you leave Settings. To arrange a phone's Home, use **Customize** on Home (see [Home](home.md)). |
| **Sidebar pages** | Default order, all shown | **Edit pages** opens a list of the sidebar's page buttons, with **Move up** and **Move down** buttons and a switch for each page (**Home** stays first and **Settings** stays last, and neither can be hidden). Turn a page's switch off to hide its button from the sidebar; it keeps its place for when you turn it back on, and still opens from the Command Palette and links. Hiding the page you're on takes you to **Home**. **Reset order** puts the pages back in the default order and leaves hidden ones hidden. You can also drag page buttons in the sidebar, press `Alt+Up` / `Alt+Down` on a focused button, or right-click one (see [Reordering Sidebar Pages](getting-started.md#reordering-sidebar-pages)). |
| **Color** *(shown in Bloom and Glass)* | **Wallpaper** (default), **Honey**, **Lavender**, **Ocean**, **Sage**, **Black**, **Media artwork**, or **Phone color pills** | Picks the accent seed color. **Wallpaper** extracts colors from your desktop wallpaper. **Media artwork** dynamically adapts the app's palette to the album art of whatever song is currently playing. **Phone color pills** sync live with each paired phone's Material You wallpaper palette. |
| **Pure black (AMOLED)** | **Off** (default) | Shown inline as an **AMOLED** pill when the **Black** color swatch is selected in Bloom/Glass, or as a dedicated row in **Graphite Dark**. Replaces dark gray backgrounds with pure `#000000` black for OLED monitors. |
| **Animated comb** *(Hive)* | **On** (default) | Lets Hive's honeycomb breathe and pulse. It also holds still while **Reduce motion** is on or follows the system with animations off, while energy saver is on, and while the window isn't in front. Shown in place of **Mica backdrop**, which Hive doesn't use. |
| **Mica backdrop** *(Bloom and Graphite, Windows 11)* | **On** (default) | Uses Windows 11's native Desktop Window Manager (DWM) Mica material to subtly tint the window background with your desktop wallpaper. Hidden on Hive, Glass and Fluent. |
| **Backdrop** *(Fluent, Windows 11)* | `Mica` (default), `Mica Alt`, `Acrylic`, `Off` | The Windows 11 material behind Fluent, drawn by Windows itself as in its own apps. **Mica** is tinted with your wallpaper; **Mica Alt** takes more of its color, as in tabbed apps such as Terminal; **Acrylic** blurs whatever is behind the window; **Off** uses Fluent's solid colors. Shown in place of **Mica backdrop**. |

---

### 16. General

Language, startup, the tray and Nectar Island.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Language** | **System** | NectarLink follows the system language unless you pick one. |
| **Direction** *(Arabic and Persian)* | `The language's own` (default), `Left to right` | Which side menus, buttons and pages start from. **Left to right** lays the app out as in English; the texts themselves still read right to left. It counts at once. |
| **Start with Windows** | **On** for installed copies | Launches NectarLink quietly in the Windows system tray when you sign in to your PC. If you turned it off in Task Manager or in Windows' **Startup** settings, the switch is off here too and says so; turning it on allows it again. On Linux the switch is **Start at login**: a full desktop runs an autostart entry, and on Hyprland, sway and other window managers NectarLink adds a systemd user unit (`nectarlink-autostart.service`) or a marked block in the compositor's config instead (Hyprland, sway, i3, niri, labwc, bspwm or river). Where neither fits, such as a `bspwmrc` or river `init` that isn't a shell script, it keeps the autostart entry, which some window managers don't run. If you sign in to more than one kind of session, each keeps its own way, and when NectarLink moves (a new AppImage, say) the others are updated to the new path. Where a session runs two of them, the second start does nothing. Turned off or removed in the desktop's own startup settings, it stays off, and the switch shows that. Turning the switch off removes all of them, and so does uninstalling with `install.sh --uninstall`. If you edit the marked block and remove one of its two marker lines, NectarLink leaves that file alone and the switch can't change; put the line back or delete the block. On a Mac, NectarLink has to be in a folder that stays, such as Applications: opened from its disk image, the switch turns itself off again and says so. |
| **When closing the window** | **Keep in tray** | **Keep in tray** keeps NectarLink running in the system tray (unloading the UI window to ~5 to 10 MB working set) when you close the main window, so your phone stays connected. **Quit** closes the app completely. On macOS the choice is **Keep in menu bar**, and the Dock icon goes while it runs there. On a Linux desktop without a tray, closing the window always quits. On a new install, the first close after pairing a phone asks which you want. With the tray icon hidden, the choice is **Keep running**. |
| **Hide tray icon** (**Hide menu bar icon** on macOS) | **Off** | Takes NectarLink's icon out of the system tray or menu bar at once, while NectarLink keeps running. To open the window, pick NectarLink in the Start menu or your app launcher, or start it again; on a Mac, click its Dock icon, which stays while the icon is hidden. Shortcuts, the Command Palette and the **Media tray icon** still work. The tray icon's own settings below are hidden while it is. On a Mac, Nectar Island can only be the floating pill while the icon is hidden. Turn it off to bring the icon back. |
| **Tray icon** | **Color**, and **One color** on macOS | The tray icon as the colored tile, or in one color: white or black to match the taskbar on Windows or the menu bar on macOS, or the panel's colors where the desktop recolors tray icons, as KDE Plasma does. |
| **Tray left-click** *(Windows and Linux)* | **Open NectarLink** | What left-clicking the tray icon does, picked from a list: **Open NectarLink**, **Show or hide window** (hides it the way closing it does, or minimizes it when closing quits), the **Command palette**, a page (**Open Messages**, **Calls**, **Notifications**, **Photos**, **Apps** or **Deck**), show and hide the **Now playing** flyout, **Play or pause** what's playing (the phone first when both play), **Previous track** or **Next track** of it, **Skip back** or **Skip forward** in it, **Open the player's app** (on Windows the app playing on this PC comes to the front or opens; for a phone's player, or on Linux, **Now playing** opens), show and hide the **Shelf**, open **Send files**, **Mirror screen** for the connected phone, or **Nothing**. On Windows, **Tray menu** opens the menu a right-click shows. Right-click always opens the tray menu. Some Linux panels open the menu on every click and don't pass the click on. Selecting the icon with the keyboard on Windows runs this action, or opens NectarLink when it's **Nothing**. |
| **Tray double-click** *(Windows and Linux)* | **Open NectarLink** | The same choices for a double-click. When it does something different from the left-click, one click waits for your double-click time (set in Windows or your desktop) before it runs, so a double-click never does both. When it's the same or **Nothing**, one click runs at once, and the second click of a double-click doesn't run it again, so a double-click never shows and then hides the window. Panels that never report a double-click, such as KDE Plasma's and GNOME's, work the same way: two quick clicks are a double-click. A settings file from before this option keeps what a double-click did then: it opens NectarLink, or does nothing when a left-click shows **Now playing**. |
| **Tray middle-click** *(Windows and Linux)* | **Nothing** | The same choices for a middle-click. |
| **Tray middle double-click** *(Windows and Linux)* | **Nothing** | The same choices for two quick middle-clicks, and the same rule: one middle-click only waits when this does something different from it. |
| **Tray hover** *(Windows)* | **Off** | Shows the **Now playing** flyout after a short pause over the tray icon, without taking focus. It replaces the icon's tooltip. |
| **Tray mouse wheel** *(Windows)* | **Nothing** | Scrolling over the tray icon changes the volume of what's playing, 5% per notch, the phone first when both play. |
| **Media tray icon** *(Windows and Linux)* | **Off** | A second tray icon, beside NectarLink's, for what's playing on your phone or this PC. On Windows, resting the pointer on it opens **Now playing** beside it; on Linux its tooltip says what plays and where. Click to play or pause, middle-click for the next track, double middle-click for the one before, right-click for **Previous**, **Play** or **Pause**, **Next** and **Open Now playing**. On Windows 11 it may start with the hidden icons. |
| **Keep it when nothing plays** *(shown when Media tray icon is On)* | **Off** | Keeps the media tray icon, faint, when nothing plays. Off, it goes away until something plays. |
| **Media icon hover** *(Windows, shown when Media tray icon is On)* | **Now playing** | Shows the **Now playing** flyout beside the media tray icon after a short pause over it, without taking focus, in place of its tooltip. **Off** shows the tooltip instead. It's separate from **Tray hover**, so each icon can do its own thing. Linux tray icons don't report hover, so it isn't shown there. |
| **Media icon mouse wheel** *(Windows and Linux, shown when Media tray icon is On)* | **Nothing** | **Skip in the track** makes the wheel over the media tray icon skip in what plays: up goes forward, down goes back, by **Skip by** in **Sound and media** for each notch. On Linux it needs a panel that shows tray icons through StatusNotifierItem, as KDE Plasma, Waybar and GNOME's AppIndicator extension do. |
| **Media icon left-click**, **double-click**, **middle-click** and **middle double-click** *(shown when Media tray icon is On)* | **Play or pause**, **Play or pause**, **Next track**, **Previous track** | What each click on the media tray icon does, from the same list as **Tray left-click**, and the same rule: one click only waits for a second when its double-click does something different, so by default a middle-click waits a moment before it skips ahead. **Tray menu** opens the media icon's own menu. Selecting it with the keyboard on Windows runs the left-click's action, or plays or pauses when that's **Nothing**. |
| **Nectar Island** | **Off**, **On** on macOS | Shows a compact pill at the top or bottom of your primary monitor (top center by default) during active phone events. On macOS it shows them on the menu bar icon instead, with the Island's card under it, unless **Island style** is **Floating**. |
| **Island style** *(macOS, shown when Nectar Island is On)* | **In the menu bar** | **In the menu bar** shows a call's time, a transfer's percentage or a small note for media on the menu bar icon; click it for the card. **Floating** shows the pill below the menu bar instead. |
| **Island triggers** *(shown when Nectar Island is On)* | **Calls**: On, **Transfers**: On, **Media**: On, **Notifications**: Off | Toggles which phone events expand `Nectar Island`: incoming/active **Calls**, active file **Transfers**, now-playing **Media**, and phone **Notifications** (including OTPs, timers, and recordings). In the Mac's menu bar there's no **Notifications**: they stay notifications. |
| **Island edge** *(Windows, macOS, Linux X11 and Wayland with layer-shell, shown when the pill is on)* | **Top** | Places `Nectar Island` along the **Top** of the screen, or at the **Bottom** just above the taskbar, Dock or panel. On Wayland without layer-shell, such as GNOME, drag the pill instead. |
| **Island position** *(Windows, macOS, Linux X11 and Wayland with layer-shell, shown when the pill is on)* | **Center** | Where the pill sits along that edge: **Left**, **Center** or **Right**. |
| **Keep out of the way** *(Windows, shown when Nectar Island is On)* | **On** | With a window under it, the pill gets small and clicks go through to the window; rest the pointer on it to bring it back. Hidden behind full-screen apps, except for calls. |
| **Island look** *(shown when Nectar Island is On)* | **Dark** | **Dark** keeps the Island dark always; **Like the app** makes it light or dark with the app. |
| **Island size** *(shown when Nectar Island is On)* | `Small`, `Normal` (default), `Large` | How big the Island is, on top of App size. |
| **Island shows** *(shown when the pill is on)* | **While something's on** | **Always** keeps the pill up with nothing on, showing your phone's name; a click opens NectarLink. **While something's on** shows it during a call, a transfer, a song or a notification. **Briefly** shows it for a few seconds when something starts or ends, then hides it until the next thing; calls stay shown all through. To never show it, turn off **Nectar Island**. |
| **Small pill** *(shown when the pill is on)* | **Off** | Keeps the Island small on any system, showing only what's on (the album art, a transfer's progress, a call's time) without words or buttons. Point at it to open it whole. A new song, call, transfer or notification shows it whole for a few seconds. |
| **This PC's players too** *(Windows and Linux, shown when Island triggers › Media is On)* | **Off** | Also shows music and videos playing on this PC. With more than one, a button switches between them. |

#### Settings file

**Settings file** in **General** saves your settings to a file and brings them back, to set up another PC the same way or this one after a reinstall. **Export** saves a small JSON file wherever you pick. **Import** reads one, says how many of your settings it changes, which of its entries it leaves out and which it keeps for a newer version, and asks before it changes anything. If it keeps notification history, the Timeline or chat notes for less time than now, it says first what that deletes. What it changes applies at once, as if you had changed each setting here; everything else stays as it is. The file has no password, and nothing in it needs one: it holds only your preferences.

These never go in the file, and are left out if a file has them: anything about your phones and other devices (their names, pinned and hidden apps and whether all phones hide or pin the same ones, Home layouts, **Beside this PC**, folder sync, and whether this PC's sound plays on a phone and on which), this PC's own name, folders, files, screens, microphone and sound output, the OBS password, the local API and AI agents' access, **adb commands** and the ones you saved, and rules, which can run commands on this PC. Neither are the app's own notes to itself, such as the setup walkthrough's progress or which questions you've answered. A file from a newer NectarLink is imported as far as this version knows its settings. The others are kept, go along when you export, and are imported once you update to a version that knows them. If the file has a form this version can't read, it says so: update NectarLink first. An entry this PC can't use as it is, such as a shortcut this PC can't register or a choice NectarLink doesn't offer, is left out rather than changed. The phone app has [a settings file of its own](#settings-file-on-the-phone), and neither app imports the other's. The two lists of apps kept out of the clipboard come in together or not at all, so an app never falls out of both. Import never turns on **Sync copied passwords**, **Open files shared from the phone**, **Your PC in your pocket**, **Use USB debugging** or **Send a daily count**, and never takes an app off those lists: it names them, so you can change them yourself. A phone picked for the app's colors goes in the file as any phone's colors.

**Quit NectarLink** sits in its own card at the foot of **General**. It asks first only when quitting would stop something, such as a file still sending, a call or screen sharing, and says what. `Ctrl+Q` (`Cmd+Q` on a Mac), the tray menu, a right-click on Nectar Island and the Command Palette quit the same way.

---

### 17. Shortcuts and rules

Hotkeys and automations. A shortcut is Ctrl, Alt, Shift or Win with one key: a letter, a digit, F1 to F12, Space, or a punctuation key such as `` ` ``, `-`, `=`, `[`, `]`, `\`, `;`, `'`, `,`, `.` or `/`. A punctuation key shows as what it types on a US keyboard, and NectarLink finds the key that types it on your keyboard layout. Ctrl alone or Shift alone with a letter, a digit or Space isn't taken, because apps need those for typing and editing: in the box, Ctrl+A, C, X and V select, copy, cut and paste the shortcut. Backspace turns a shortcut off. If another app already uses one, the row says so.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Command palette** | `Ctrl+Alt+Space` | Global shortcut on Windows and Linux to open the `Command Palette` from any app. Click the box and press a new key combination to change it, or click the arrow beside it to go back to this one. On Linux with Wayland your desktop keeps the keys of this and the next three shortcuts: Settings shows the ones it uses, and **Change** opens the desktop's own page for them (on desktops without one, such as Hyprland, they're set in its config file). |
| **Shelf** | `Ctrl+Alt+S` | Global shortcut on Windows and Linux to slide out the `Shelf` edge panel. |
| **Take photo** | `Ctrl+Alt+C` | Global shortcut on Windows and Linux to take a photo with your phone. |
| **Scan document** | `Ctrl+Alt+D` | Global shortcut on Windows and Linux to scan a document with your phone. |
| **Lock phone** | No key | Global shortcut on Windows and Linux to lock your phone from any app. If the PC's mouse is on the phone, it comes back. On Linux with Wayland it has a switch: turn it on, and your desktop keeps its key. See [Your PC's mouse on the phone](input-and-control.md#your-pcs-mouse-on-the-phone-over-the-screen-edge-windows). |
| **Mouse to the phone and back** *(Windows)* | No key | Takes the mouse straight to the phone beside this PC, and back to where it was. |
| **Beside this PC: left**, **Beside this PC: right**, **Beside this PC: top** *(Windows)* | No key | Turns that side of **Beside this PC** on or off. |
| **Keep the mouse on this PC** *(Windows)* | No key | Brings the mouse back and keeps it on this PC until you press it again. A notification says which it is. |
| **Saved adb commands** *(Windows and Linux, once you've saved one)* | No keys | A shortcut for each command or list saved on the [adb page](input-and-control.md#7-run-adb-commands-on-your-phone-from-the-pc). It runs on the phone NectarLink shows. |
| **Type latest code** | **Off** (`Ctrl+Alt+O` once on) | Types the newest one-time code that arrived in the last 2 minutes into the field you're in, once you let go of the shortcut's keys. It types the digits, so the clipboard isn't touched. Turn it on with its switch, then click the box to pick other keys. Windows only for now: on Linux and macOS the row is greyed out. |
| **In the phone's screen and app windows** | No keys | Your own keys for **Back**, **Home**, **Recent apps** and **Notifications** on the phone, on every system. They work only while a mirroring or app window has the keyboard, so other apps keep theirs. The last two work in the phone's screen only. |
| **Automations** | Empty | Ready-made rules that run on your PC when something happens on your phone: **Lock PC on disconnect**, **Lock PC when phone moves away** and **Pause media on ring** (Windows and Linux). Click one to add it, or **New rule** to choose the trigger and the action yourself; turn a rule off or remove it at any time. With more than one phone paired, **Phone** under the rule says which one it's for, or **Any phone**. Another paired PC never sets a rule off. The phone decides when it moved away, by the PC's Bluetooth signal, and only when it's sure: never while it can't tell. **Lock PC on disconnect** waits 5 seconds first, so a short drop doesn't lock. A phone sleeps better with its screen off, unless a rule here waits for it to disconnect: then the PC goes on checking on it every 5 seconds. It and the other rules for connecting and disconnecting never run for an iPhone, which leaves whenever NectarLink isn't open on it. **Lock this PC** never runs within 10 seconds of someone using the PC's keyboard or mouse: it waits until they stop, unless the phone is back by then. A few Linux desktops don't say whether the PC is in use; there **Lock PC when phone moves away** doesn't lock (Settings says so) and **Lock PC on disconnect** still does. Media that **Pause media on ring** paused plays again when the call ends, as with **Media during calls**, unless you started it again yourself. |

---

### 18. AI agents

Assistants that use your devices. See [AI agents](ai-agents.md).

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Let AI agents use NectarLink** | **Off** | AI assistants on this PC can read and act through NectarLink, each with the permissions you give it. |
| **Read-only for every agent** | **Off** | Agents can look, but can't send, change or delete anything. |
| **Folders agents can send files from** | Empty | Agents can send what's in these folders without asking. For any other file, NectarLink asks you first ([which files agents can send](ai-agents.md#which-files-agents-can-send)). |
| **Programs in Nectar Island** *(shown once a program has asked)* | Empty | The programs on this PC you were asked about, each with a switch for showing [its status in Nectar Island](desktop-surfaces.md#other-programs-in-the-island). |

---

### 19. Storage and privacy

History, caches and what leaves this PC.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Hide from screen sharing** | **Off** | Keeps NectarLink windows, mirrored screens and pop-ups out of screen shares and screenshots. |
| **Send a daily count** | **On** | Once a day sends the app's version, the platform and how often each feature worked or failed, with a random ID made only for this count. Off, nothing goes and that ID is deleted. See [Privacy and Security](privacy-and-security.md). |
| **Clipboard history** | **On** (default) / up to 50 clips, kept 7 days (both set in Clipboard) / 128 MB of images | Toggles the encrypted local clipboard history (Windows DPAPI or the macOS Keychain; on Linux your keyring if you turned on **This PC's key**, otherwise only file permissions protect it) (`clipboard_history.enc` and `clipboard_images/<id>.enc`) and provides a **Clear** button. |
| **This PC's key** | **Off**, on Linux where a keyring runs | Encrypts this PC's key with your keyring, and through it clipboard history, notification history, the send queue and the texts and calls backup. The keyring then has to be unlocked at each start, also if you sign in without a password, and NectarLink 0.1.7 can't open the key. Turning it off takes it back out at the next start. |
| **Notification history** | **On** (default) / up to 300 alerts a day, at most 3,000 | Keeps dismissed phone notifications on this PC, encrypted (`notification-history.enc`), with a **Clear** button. |
| **Keep notification history for** | **1 day** (default), 3 days, 1 week or 30 days | How long notification history is kept before it's removed. |
| **Timeline** | `30 days`, `90 days` (default), `1 year`, `All` (max 5,000 items) | Sets how long `Timeline` activity entries are kept before auto-purging, with **Open** and **Clear** buttons. Messages in your chats stay: they have their own setting. |
| **Delete chat notes after** | **Off** (default), 1 day, 1 week or 30 days | Deletes chat notes on this PC once they're older than this. A shorter period asks first and says how many notes go. Files stay, the `Timeline`'s limit and **Clear** don't touch chat notes, and your other devices keep their copies. A note that hasn't gone out yet stays, however old. |
| **Cached messages** | Kept 90 days | Shows the count and disk size of cached SMS and Unified Conversation threads and MMS attachments, with a **Clear** button. |
| **Photo thumbnails** | Kept 30 days | Shows the count and disk size of cached gallery thumbnails in `%LOCALAPPDATA%\Nectarlink\cache\photos-thumbs\`, with a **Clear** button. |
| **Phone files opened on this PC** | Kept until you free them | Windows only. A file you open in the phone's folder in File Explorer stays downloaded. Shows how many there are and their size; **Free up space** gives it back. The files stay on the phone and download again when you open them. Files you keep with **Always keep on this device** aren't counted and stay. See [Mounting Phone Storage in Windows File Explorer](files-and-transfers.md#mounting-phone-storage-in-windows-file-explorer). |
| **Transfer history** | Kept with `Timeline` | Shows the number of logged file transfer records and lets you **Clear** the log (never deletes saved files in `Downloads`). |
| **Clear photo thumbnails when disconnected** | **Off** | Removes cached photo thumbnails as soon as a phone disconnects. While it's on, the PC checks on your phones every 5 seconds, also with their screens off, so they sleep less. |
| **Start empty** | **Off** | Deletes this PC's history each time NectarLink starts, before anything shows: after you quit it, after a restart, an update or a crash, but not when you only open its window again. Turning it on asks first. **What to clear** then has a chip for each kind: **Clipboard history**, **Transfer history** (never the files), **Chats** (notes between your devices, and conversations from other apps' notifications), **Notification history** and **Timeline** (the rest of it). Pinned clips, and notes and files that haven't been sent yet stay. It's for this PC alone: your other devices keep their copies, and a settings file leaves it out. A chat app's notification that still shows on your phone brings its messages back when the phone connects. Notifications still on your phone show again then too: they're current, not history. |
| **Clear all local history and caches** | **Clear everything…** button | Wipes clipboard history with pinned clips, `Timeline`, chat notes, notification history, cached messages, what you archived, deleted or marked unread only on this PC, what AI agents did, photo thumbnails, photos of callers and contacts, album art, transfer history, and copied items and links waiting to be sent, on this PC in one step while keeping your paired devices, settings, and downloaded files intact. |

<p align="center">
  <img src="images/settings-storage.png" alt="Storage and privacy settings on Windows" width="760">
</p>

---

### 20. Connection

The Doctor, the network, the API and logs.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Connection Doctor** | **Check** button | Runs a live check of the firewall (Windows and Linux), network profile type (Public vs Private, on Windows), active VPN interfaces (Windows and Linux), and suspected Wi-Fi AP isolation, and fixes firewall or network profile issues with one click. On Linux it also says which features still need something installed or set up. |
| **Connect over mobile data** | **Off** | Allows this PC and paired phones to stay connected over LTE/5G or across separate networks via end-to-end encrypted relay packets when direct LAN/USB is unavailable. |
| **Use USB debugging** | **On** | Connects, pairs, installs the app and starts Elevated over a USB cable. It keeps Android's `adb` server running, which every account on this PC can use ([more](getting-started.md#method-3-plug-in-a-usb-cable-auto-pair)). Off, NectarLink never asks a phone on a cable for USB debugging. Elevated also starts without a cable, over Wireless debugging on the phone (Android 11 and later), with this on or off. Applies when NectarLink restarts. |
| **adb commands** | **Off** | Adds the **adb** page to the sidebar, which runs `adb` commands on the selected phone, one at a time or a saved list in order. Needs **Use USB debugging**. Turning it off stops what runs and takes the page away; saved commands stay for the next time. See [Run adb commands on your phone from the PC](input-and-control.md#7-run-adb-commands-on-your-phone-from-the-pc). |
| **Bluetooth when there's no network** | **Off** | With a phone also paired in Windows' or Linux's Bluetooth settings, keeps notifications, texts, calls (without their sound), clipboard text and quick settings going over Bluetooth when there's no Wi-Fi, data or cable. Files, mirroring, the webcam and other heavy features wait for a network. Turning it on turns this PC's Bluetooth on too, and the line under it says where the link stands, with **Turn on Bluetooth** or **Pair over Bluetooth** when something's missing. Turn it on on the phone too. It stays on while a phone is set to **Bluetooth only** under **Devices**. Not on Mac yet. See [Bluetooth when there's no network](getting-started.md#bluetooth-when-theres-no-network). |
| **Network interface** *(Linux)* | System default | Which network interface local connections and relays use. |
| **Relay servers** | **Manage** button | Active routes, their latency, and the relay servers in use. |
| **Local automation API** | **Off** (default port `53320`) | Starts the loopback-only HTTP/JSON server (`127.0.0.1:<port>`) for PowerToys, AutoHotkey, and scripts, and writes the 256-bit Bearer token to `%LOCALAPPDATA%\Nectarlink\api-token.json`. |
| **Notifications and messages** *(with the API on)* | **Off** | Tools using the API can also read your phones' notifications, conversations, call history and photos. Apps you hide stay hidden. |
| **Detailed log** | Toggle, **Off** by default | Also logs what the USB cable, the connection and a call's sound do, step by step, to find out why something doesn't connect, and on Windows each click on the tray icons and how media commands and **Open the player's app** went for players on this PC, and how each stroke of a phone's stylus was played on Windows and Linux (samples, rate, delay, late samples), and once a minute what each connection carried (`link traffic in the last minute`: how many messages of each kind and their bytes, each way, beside the connection's total). The log still holds no names, numbers, messages, files or addresses. Turn it off again when you're done: it fills the log's two files faster. |
| **View the log** | **View** button | Shows the end of this app's log, updating as it goes, with a box to show only the lines with a word (`usb`, `heartbeat`, `call`…), **Copy** and **Open folder**. |

---

### 21. Updates

The version and everything about updates, with when the PC last checked.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **NectarLink `<version>`** | **Check for updates** button | Says when the PC last heard from the update feed, checks it now, or shows **Update to …** when a newer build is waiting. Clicking **Update** re-checks the signed feed before downloading so it always installs the newest build. While a newer build waits, **Update** is also at the top of the window. A copy run from its folder, and the Mac app for now, say they don't update themselves. |
| **What's new** | **Open** button | Opens the same panel as the sparkle button at the top of the window: what changed since you last looked, in short points by category, and a link to the full release notes. After an update that brought something new, the button shows a dot until you open it (on Nightly too). |
| **Last update** | Shown after the first update | The version the last update brought and when, or why it didn't install. |
| **Go back to `<version>`** | Shown for 14 days after an update on Windows | Puts the version from before the update back, in case the new one causes trouble. It says first what that leaves out: usually nothing, sometimes what changed since the update. NectarLink reopens by itself, and only a newer version than the one you left is offered. |
| **Check for updates** | **On** (shown on installed copies) | Checks the update channel's signed feed over HTTPS 30 seconds after startup, then every 12 hours on **Stable** and every hour on **Nightly** (twice as long on battery), sooner again when a check failed, and when you open the window and the last check is over half an hour old. It tells your phone when there's a new build. The feed comes from `downloads.nectarlink.org`, with GitHub behind it ([more](privacy-and-security.md#automatic-update-checks)). |
| **Update channel** | **Stable** (**Nightly** on a nightly build) | **Stable** gets releases. **Nightly** gets a new build every so often, with the latest fixes and features and sometimes new bugs, and releases too. Switching back to **Stable** keeps the nightly installed until the next release is newer. An install stays on its channel when it takes a release, until you change it. |
| **Install updates automatically** | **On** | Downloads a newer release as soon as it's found, but not over a metered network, and installs it by itself when nobody has used the PC for 5 minutes (a minute when it's locked; 2 minutes once the update has waited a day and NectarLink's window is closed) and nothing is in progress (no mirroring, app window, transfer, call, screen sharing or webcam, no phone used as the gamepad, no mouse of another PC on this one, and no files being copied on the Files page, in the phone's folder in File Explorer or by a folder sync). An update that has waited for three days no longer waits for those copies or that mouse. No administrator prompt: the installer sets up a task that does it. Turn it off to install when you choose, from **Update** at the top of the window, the notification or **Check for updates**; the notification then pops up as soon as there's a new version, once for each. Left on, it pops up only when an update has waited for a day. While it's off, the task installs nothing, and **Update** asks for an administrator. A copy installed [only for you](getting-started.md#only-for-me) never asks, and this switch is only yours. Otherwise, on Windows, if any account turns automatic installs off, they stay off for the whole PC until each account that opted out turns them back on or an administrator clears those choices. An off setting from 0.1.6 still applies until someone changes the setting. |

---

### 22. Help and about

**Report a problem** comes first: tell us what went wrong, and see the whole report before it goes anywhere. **Your reports** has the reports you sent, the answers and a place to reply. Then **Setup walkthrough**, **Features guide**, the version with **Open logs**, and Community: Discord, X, GitHub and **Support NectarLink**.

---

## Android App Settings

On Android, tap **Settings** in the floating bottom dock. Settings opens on a short list:

- **What needs you**, only when something does: up to three things, such as notification access that's off, each with its one button (**Allow**, or **Open** when Elevated stopped), then **And 1 more** when there are others, which opens **Power and permissions**. A thing goes once Android says yes. SMS, Phone, Contacts and Photos join only once a paired PC asks for them, from a feature you tried there; until then their section just says *1 off*. With nothing needed it's one quiet line instead, such as *Assist on this phone. Everything's allowed.*, or *Nothing needs you.* while something nothing uses is off. A power level you haven't picked isn't something that needs you; only Elevated that stopped is.
- **Your devices**: each paired PC, phone or tablet, with whether it's connected. Tap one for its own page. Below them, **Pair a device** and **This phone's name**. With nothing paired, a card offers **Pair a device**.
- **This phone**: Power and permissions, Notifications, Calls and messages, Clipboard, Files and photos, Screen and control, Sound and media, Connection, Battery and background.
- **App**: Appearance, Storage and privacy, Help and about.

Each section shows a line of what's inside, such as *Assist · All allowed* or *720p · 30 fps · Touchpad 1.0×*, and opens a short page of its own. Heavier things get a page of their own too: Pause for banking apps, Battery limit alerts, Relay servers, Show received files in, and a PC's away limits. The big **Settings** title sits low on a tall phone, so the first rows are under your thumb, and shrinks into the bar as you scroll. On a pushed page the dock steps aside; Back, or the back gesture, goes up one page.

**Search** is at the top of the list. It finds any row by its name, the line under it, where it is, or a device's name, and a few terms such as *ADB* or *OLED*. A result says where the row lives (*Connection*, *Studio PC*, *Studio PC › When you're away*), opens that page, scrolls to the row and lights it up for a moment. Tap the **Settings** tab while the list shows to search; tap it from deeper to go back to the list.

On a tablet or an unfolded foldable in landscape, the list stays on the left and the page you pick shows on the right, its row lit in the list.

Where something else sends you to a setting, Settings lands on that row: a guide's **Show me**, a PC's **Ask on phone** (its away limits open on that PC's page), and a PC's request to allow something (the permission's own row). Every setting keeps its value from before; nothing to set again.

A switch that needs Elevated or Assist says so (*Needs Elevated* with **Set up**, which opens the power level) and can't be turned on until then. One you turned on before stays on and can still be turned off. The whole row is the switch, for touch and for TalkBack. The Google Play build has no All files access, starting the camera and microphone without a tap, managing apps from a PC, **Keep Assist in Android's Accessibility list**, **Display over other apps**, GitHub, **Support NectarLink**, **Back up texts and calls on this PC** or the update settings, has the daily count off until you switch it on, and adds **Your apps on your PC** and the privacy policy. The F-Droid build has no update settings or **Back up texts and calls on this PC**, and its daily count starts off.

### Your devices

**A device's page** has its name at the top the whole way down, and holds only what the phone lets that device do:

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Files › Browse this phone's storage** | **Off** | Lets this PC list, open, upload, rename and delete your shared files. With nothing shared yet, Android's All files screen opens. |
| **What it can use** | **On** | What of this phone this device may use, each with its own switch: **Notifications**, and for a PC also **Texts**, **Calls**, **Contacts**, **Photos and videos**, **Screen and app windows**, **Camera**, **Quick settings** and **Media**. The phone refuses what's off, and the PC says to allow it on the phone. Turning one off ends what's running. |
| **Screen and control › Ask before sharing my screen** *(PC)* | **On** for a PC paired since 0.1.8, until you tap **Always allow this PC**; **Off** for one paired before | Each time this PC wants to see your screen or open an app in a window, it waits for your tap. One **Allow** covers the screen and its app windows until a minute after the last of them closes. The PC can use **Type on phone** and **Beside this PC** only while it sees your screen. Without this, Elevated shares it at once; where Elevated can't, Android itself still needs your OK, and the notification says so. A PC you pair again within 7 days keeps its choice, and On stays on however long it was. An imported settings file can't turn it off. See [When the Phone Asks First](mirroring.md#when-the-phone-asks-first). |
| **Screen and control › Manage apps from this PC** *(PC, not Play)* | **Off** | Lets this PC clear an app's storage and turn apps off or on. Needs Elevated. **App info** and **Force stop** work without it. |
| **Screen and control › Let it control this device** *(phone or tablet)* | **Off** | That device can use this one as its touchpad and keyboard target. Needs Elevated here. |
| **Screen and control › Can ask to see this screen** *(phone or tablet)* | **On** | That device can ask to [see this one's screen](mirroring.md#seeing-another-phone-or-tablet). You answer each time, here; turned off, it can't ask. |
| **Microphone and camera › Use this phone as a microphone** *(PC)* | **On** | This PC can ask for the microphone. It turns on only when you tap **Start**, or right away with the next setting on. |
| **Microphone and camera › Start the camera and microphone without asking** *(PC, not Play)* | **Off** | When this PC asks, they turn on with no tap on the phone. Needs Elevated. |
| **Clipboard and links › Share my clipboard with it** | **On** | What you copy goes there by itself while Elevated is on. Sending it by hand works without. Off stays off for a device you pair again. |
| **Clipboard and links › Accept its clipboard** | **On** | What it copies lands here. |
| **Wi-Fi › Wi-Fi sharing with this PC** *(PCs)* | **On** | Either side can share one Wi-Fi network at a time, and you confirm each one. **Share a Wi-Fi network** under it gives the PC one: scan its QR code or type it. See [Sharing a Wi-Fi Network](wifi.md). |
| **Connection › Bluetooth only** *(PCs)* | **Off** | This phone and this PC connect over Bluetooth and no other way: no Wi-Fi, mobile data or cable. The PC has it on too once they're connected that way, and either can turn it off. When it can't be turned on, the row says what's missing. Not with a Mac. See [Only Bluetooth](getting-started.md#only-bluetooth). |
| **Clipboard and links › Open its links here** | **On** | Links it sends open in this phone's browser. Turned off, it hears that links are off for it. |
| **Backup › Back up texts and calls on this PC** *(PC, GitHub build)* | **Off** | Lets this PC keep an encrypted copy of your texts, picture messages and call history. It only reads them. The PC must turn it on too. |
| **Backup › Back up contacts on this PC** *(PC, GitHub build)* | **Off** | Lets this PC keep your contacts as a vCard file, not encrypted. It only reads them. The PC must turn it on too. |
| **Unlock › Unlock this PC with your fingerprint** *(PC)* | **Off** | Turn it on here and on the PC; every unlock asks. Outside the Play build, **Allow** under it lets the fingerprint prompt open straight away instead of a notification to tap (Display over other apps). |
| **When you're away from <PC>** *(PC)* | All **Off** | A page of its own: **Hide notifications while I'm away**, **Mirroring and control only while I'm near** and **Clipboard sync only while I'm near**, with **How near** (**In the same room**, **On the same network**, **At the desk**) and **Measure where I sit**. The status line says whether the phone is near, away, or can't tell and why. **I'm at <PC>** counts as near for an hour. See [Holding Notifications While You're Away](notifications.md#holding-notifications-while-youre-away-from-the-pc). |
| **Unpair** | | Forgets the device on this phone, after you confirm. |

**Pair a device** opens pairing: scan the QR code on your PC, or pair one nearby. **This phone's name** is how your devices see this phone; empty uses the phone's own name.

### Power and permissions

The power level as one thing, with a bar of three steps lit up to where the phone is:

- **Standard**, always on: notifications, calls, messages, photos, files, the Send clipboard tile and view-only mirroring.
- **Assist**, on or off: mouse and keyboard from your PC while it shows this screen. **Allow** opens Android's Accessibility settings. On HarmonyOS 5 and later the system doesn't run it, and Settings says so.
- **Elevated**: real touch and every key, the clipboard in the background, apps in their own PC windows, the camera and microphone without a tap. It shows its state (Not set up, Waiting, Starting, On, Stopped) with the step to take: **Set up**, **Try again**, **Developer options**, **Type the code**, **Open Shizuku** or **Turn off**. **Start it with** picks Wireless debugging, Shizuku (or Shevery) or root when the phone has more than one. With the system add-on that covers it, it's on by itself.

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Assist › Keep Assist in Android's Accessibility list** *(not Play)* | **Off** | While Assist is off, NectarLink hides it from Android so banking apps don't see it, and lists it again when you turn it on from NectarLink. On, it stays listed, so you can turn it on from Android's settings too, and banking apps can see it. |
| **Assist › Assist only while a PC uses the phone** | **Off** | Shown once Elevated is set up. Keeps Assist off until a PC needs it. With this off, Assist stays allowed but rests while no PC types or taps on the phone. |
| **Assist › Pause for banking apps** | None chosen | A page of its own. Some banking apps won't open while debugging or an accessibility service is on: choose them, and NectarLink turns those off while they're open and back on when you leave. Each chosen app gets **Add shortcut**, which opens it with the pause. In the GitHub and F-Droid builds on Android 12 and later, **Choose services** under **Pause other accessibility services** pauses chosen accessibility services from other apps too. Needs Elevated set up once, and usage access to see which app is open. |
| **Elevated › Turn Wireless debugging back on** | **On** (**Off** in the Google Play version) | Shown once Elevated is set up through Wireless debugging. Elevated needs it, so NectarLink turns it back on when it finds it off, on networks where it has worked before. Turn this off to switch it on yourself in Developer options. |
| **Elevated › Keep Elevated on without Wi-Fi** | Off, unless USB debugging is on | Shown once Elevated is set up through Wireless debugging. It is the phone's own **USB debugging** switch. Android turns Wireless debugging off when the Wi-Fi drops or changes, and with USB debugging off too it stops Elevated. With it on, Elevated goes on. Where NectarLink can't change it, Developer options open instead. If you turned it on here, turning Elevated off turns USB debugging off again. |
| **Elevated › Bring NectarLink back if the phone closes it** | **On** | Shown once Elevated is set up. While Elevated is running, a device is paired and **Run in the background** is on (and **USB only** is off), the Elevated helper starts NectarLink's connection service again if the phone closes it in the background, backing off up to a cap. Quitting or force-stopping NectarLink, or **Stop** in Android's list of active apps, keeps it off. |

**Android permissions** lists every permission NectarLink uses, each with **Allow** when it's off (with why, beside a warning sign) or **Manage** when it's allowed: notification access, calls, contacts, texts, photos and videos (**Allow all** while only some are allowed), All files access, Do Not Disturb, screen brightness, staying reachable in the background, display over other apps (not Play), and on Play **Your apps on your PC**. The same rows sit in each feature's own section; both open Android's own screen, so they always agree.

### Notifications

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Show notifications on your PC** | Off until allowed | Notification access, so phone notifications, inline replies and actions work on your PC. On Android 13 and later, **App info** is there in case Android first needs **Allow restricted settings**. |
| **Quiet while you use the PC** | **Off** | No sound or vibration on the phone for notifications while a PC shows them. |
| *Each PC: Hide while you're away* | | Leads to that PC's away limits. |

### Calls and messages

**Calls on your PC**, **Contacts on your PC** and **Text from your PC**: the phone, contacts and SMS permissions, each with **Allow** or **Manage**.

### Clipboard

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Background sync** | | Says whether what you copy goes to your PCs by itself (with Elevated) and leads to the power level. Without it, send from the notification or the Home card. |
| **Sync copied passwords** | **Off** | Sends what a password manager marks as private too. It leaves the PC's clipboard after a minute and is never kept in history. |
| **Copy screenshots to PC** | **Off** | A new screenshot lands on your PC's clipboard. Needs the photos permission, which it asks for; **Allow** under it while it's missing. |
| **Save copied images automatically** | **Off** | Keeps images copied on your other devices in `Pictures/Nectarlink`. |
| **Share the last copy on startup** *(Play)* | **Off** | Sends the last text you copied when NectarLink starts or Elevated reconnects. |
| **Suggest actions for copied text** | **On** | Shows chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when text arrives from your PC. |
| **Clipboard history** | | Leads to the history in Storage and privacy. |
| *Each device: Share and accept* | | Leads to that device's clipboard switches. |

### Files and photos

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Photos and videos on your PC** | Off until allowed | Media access (all photos, or only the ones you pick), so you can browse your camera roll and get new screenshot alerts on your PC. It includes the place photos were taken, so copies on your PC keep it. **Allow** also shows while only that is missing. |
| **All files access** *(not Play on Android 11 and later)* | Off until allowed | Lets File Explorer browsing and folder sync reach all your shared storage. |
| **Selected folders only** | None | Shown while All files access is off: **Add folder** picks folders with Android's picker, each with **Remove**. |
| **Received from your PCs › Open files shared from the PC** | **Off** | A photo or document the PC hands to the phone opens as soon as it arrives. When off, it's saved to `Download/Nectarlink` and its notification has **Open**. |
| **Received from your PCs › Save received files in** | **Download/Nectarlink** | The folder for files and folders from your PCs and other devices, picked with Android's folder picker, also on an SD card. On Android 8 and 9 without the storage permission, it's a folder of NectarLink's own at first, which Android deletes with the app. **Reset** goes back to `Download/Nectarlink`, where files also go while the folder can't be used. It isn't copied to another phone with the settings file. |
| **Received from your PCs › Show received files in** | **Android's Downloads** | A page of its own: the file manager that **Show in folder** opens, from a received file's notification or the Timeline. Lists the apps on the phone that can show a folder. |
| *Each device: Browse this phone from it* | | Leads to that device's File Explorer switch. |
| **Nearby › LocalSend** | **Off** | Send and receive files with nearby LocalSend devices on your Wi-Fi. Incoming files always ask first. |

### Screen and control

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Your PC's screen on this phone › Resolution**, **Frame rate** | `720p`, `30 fps` | Choose `480p`, `720p`, `1080p` or `1440p` at `15`, `30` or `60` fps. On displays that support at least 90 Hz, you can also choose `90` fps. The quality button in **Control PC › Screen** changes it while you watch. |
| **Your PC's screen on this phone › Touchpad speed** | `1.0×` | The pointer's speed when you use the phone as your PC's touchpad (`0.5×` to `2.5×`). |
| **Your PC's screen on this phone › Stylus** *(phones and tablets with a stylus)* | | A page of its own: **Use as a pen** (**On**: the stylus is the PC's own pen on its screen, with pressure and tilt, on a Windows or Linux PC with NectarLink 0.1.7 or later; off, it's a finger), **Side button** (**Pen button**, the PC's own pen button, right click in most apps; or **Eraser**, which erases while you hold it), and **Pressure feel** (**Soft**, **Normal**, **Firm**: how hard you press for a full line, for apps with no pressure curve of their own, such as Photoshop and OneNote). On a phone with Samsung's Air command, turn off **Open Air command with Pen button** in S Pen settings, or Air command opens first. |
| **Your PC's screen on this phone › Hide gamepad buttons when a controller is connected** | **Off** | Hides the Gamepad's buttons and the full-screen controls while you play with a controller attached to the phone. |
| **This phone from your PC › Hide the phone's keyboard while typing from your PC** | **On** (**Off** on vivo and iQOO phones) | Needs Assist. Keeps Android's keyboard out of the way while a PC types on the phone's screen or has its mouse over on it, and brings it back once typing stops, mirroring ends, the mouse leaves, the connection drops, or after 30 seconds without typing (2 minutes with the mouse there). |
| **This phone from your PC › Scroll apps like a finger** | **Off** | Needs Elevated. Your PC's mouse wheel and touchpad scroll apps the way a finger does. With Assist on too, the wheel leaves sliders alone, such as a song's progress or a volume bar. Without Assist, or on a bar the app doesn't describe as one, a turn right over it can move it. Turn it on if the list behind an open comment section scrolls along; off, the wheel is smoother. |
| **This phone from your PC › Do Not Disturb and silent mode** | Off until allowed | Lets your PC turn on Do Not Disturb and set the ringer to silent. |
| **This phone from your PC › Screen brightness** | Off until allowed | Lets your PC change the screen brightness (Modify system settings, or Elevated). |
| *Each device: Screen sharing and control* | | Leads to that device's screen switches. |

### Sound and media

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Show PC media in notifications** | **On** | What's playing on your PC, in this phone's media controls. |
| **Volume buttons control your PC** | **On** | While PC media shows in notifications, the phone's volume buttons change the PC's volume. |
| **Pause when the sound stops playing on the PC** | **On** | Pauses what plays on the phone when its sound stops playing on the PC, so it doesn't go on aloud. |
| **PC sound buffer** | **Low** | More survives a busy Wi-Fi; less is closer to live (**Low**, **Medium**, **High**). |
| **Ring sound** | Your alarm sound | What plays when a PC rings this phone to find it, picked from Android's alarm sounds and ringtones (each plays as you tap it). It rings at full volume on the alarm stream, even on silent. If the sound is gone, the alarm sound rings instead. |

### Connection

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Ways to connect › Connect over mobile data** | **Off** | Stay connected to your PCs over LTE/5G, through a relay, when away from Wi-Fi. |
| **Ways to connect › Relay servers** | The default servers on | A page of its own: the home relay, the routes to each device, **Check all relays** to see how fast each answers, your own relays (**Add relay**, **Remove**), and each server by region with its own switch. |
| **Ways to connect › USB only** | **Off** | Only through a USB cable. No Wi-Fi, data or discovery. Can't be turned on while a PC is set to **Bluetooth only**. |
| **Ways to connect › Bluetooth when there's no network** | **Off** | Lets a PC also paired in the phone's Bluetooth settings reach it over Bluetooth when there's no network, for notifications, texts, calls (without their sound), clipboard text and quick settings. Turning it on asks for the Nearby devices permission and to turn Bluetooth on, and the line under it says where the link stands, with **Allow**, **Turn on Bluetooth** or **Pair over Bluetooth** when something's missing. It stays on while a PC is set to **Bluetooth only**. |
| **Looking for your PCs › Only on networks where a PC was found** | **Off** | The phone looks for your PCs by itself only on Wi-Fi where it has reached one directly before; **Forget them** clears the list. On other networks a PC can still reach the phone. With only mobile data, a PC on the phone's own hotspot or USB tethering is always looked for. Networks are told apart by their router and address range, so the phone needs no location permission. |
| **Looking for your PCs › Stop looking after** | **Never stop** | With no PC reachable for 15 minutes, 1 hour or 4 hours, the phone stops looking until the network changes or you open NectarLink. Its notification says so. |

### Battery and background

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Run in the background** | **On** | Keeps this phone reachable. Off, it connects only while the app is open. |
| **Stay reachable in the background** | Off until allowed | Android's unrestricted battery use, with steps for your phone's maker (Samsung, Xiaomi, OnePlus, Oppo and Realme, Vivo, Huawei, Infinix, Tecno and itel, Pixel) and **Battery settings** for the maker's own screen. |
| **Hide from recent apps** | **Off** | Clearing recent apps can't close it by accident. |
| **Wake when PC is nearby** | Not set up | Associates your PC with Android's companion devices, so Android wakes NectarLink when your PC's Bluetooth beacon is in range. The PC broadcasts it only while a phone has this set up, and what it broadcasts changes every 15 minutes, so only your paired phones recognize it. See [Wake when PC is nearby](wake-when-nearby.md). |
| **Charging › Battery limit alerts** | **Off** | A page of its own. Reminds you to unplug at an upper limit (70 to 95%, 80% by default) and to plug in at a lower one (10 to 30%, 20% by default), silent at night if you like, and on your PCs too. Android doesn't let apps stop charging, so these only remind. Details in [Charging limits](input-and-control.md#charging-limits). |
| **Charging › Other devices' battery alerts** | **On** | Shows on this phone when a paired PC, phone or tablet is down to 15% off its charger, or fully charged. Turning it off takes away the ones showing. It has nothing to do with **Battery limit alerts**, which are about this phone's own battery. |

### Appearance

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **Language** *(Android 13+)* | **System** | The app's own language, from the 17 it speaks. It shows in Android's App languages screen too. |
| **Direction** *(Arabic and Persian)* | `The language's own` (default), `Left to right` | Which side menus, buttons and pages start from, as on the PC. The texts themselves still read right to left. Widgets and notifications follow the phone. |
| **Theme** | `Bloom` (default), `Graphite`, `Hive`, `Glass`, as small previews | The visual style, matching the PC's. **Hive** draws the same honeycomb behind every screen, with its own honey colors. In **Glass** on Android 13 and newer, the floating dock is Liquid Glass: content scrolling beneath it bends at the rim. |
| **Mode** | `System` (default), `Light`, `Dark` | Follows Android's dark theme or keeps the app light or dark. |
| **Colors from wallpaper** *(Bloom and Glass, Android 12+)* | **On** | Uses your wallpaper's colors and follows when it changes. On Samsung phones with One UI's **Color palette** off, NectarLink reads the colors from the wallpaper itself. Paired PCs that pick **My phone's colors** use the same seed. |
| **Color** *(Bloom and Glass)* | **Honey** | **Honey**, **Lavender**, **Ocean**, **Sage** or **Black**, while wallpaper and artwork colors are off. |
| **Media artwork color** *(Bloom and Glass)* | **Off** | Tints the app to match the artwork of what's playing on the phone or a paired PC. With nothing playing, the wallpaper or preset colors apply. |
| **Pure black (AMOLED)** | **Off** | In Graphite, or with the **Black** color, when the mode isn't Light: true `#000000` surfaces for OLED screens. |
| **Animated comb** *(Hive)* | **On** | Lets Hive's honeycomb breathe and pulse. It rests a few seconds after your last touch, and holds still with **Remove animations** or battery saver on, behind a full-screen picture, and while the app isn't in front. |
| **Home › Home card color** | **Follow theme** | A preset or a hex color of your own for the device cards on Home. |
| **Home › Show Now playing on Home** | **On** | Shows or hides the **Now playing** card on Home across your paired devices. When on, it hides itself while nothing plays unless you turn off **Hide when nothing plays** in its header menu. |
| **Home › Reset Home on all devices** | **Reset** (with **Undo**) | Restores the default Home cards, sizes and order for every paired PC, phone or tablet. |
| **Home screen widgets** | | The NectarLink widgets on your phone's home screen, each with its colors, its actions and its PC. See [Home screen widgets](#home-screen-widgets). |

#### Home screen widgets

NectarLink has five widgets for your phone's home screen: **PC at a glance**, **Quick actions**, **Now playing**, **From your PC** and **Unlock PC**. Each one can look and work its own way. Touch and hold the widget, then tap its pencil or **Settings** (Android 12 and newer, where your launcher offers it), or open **Settings › Appearance › Home screen widgets** and pick it there. On Android 8 to 11 the same page opens when you add a widget. The top of the page shows the widget as it will look, and every change is on your home screen at once.

- **Color**: **Same as the app** follows the app's theme, mode and colors, also when you change them. **Colors from wallpaper** (Android 12 and newer) takes your phone's Material You colors whatever the app looks like. **Honey**, **Graphite** and **Hive** are always those. Widgets switch between light and dark with the phone, or stay as the app does if you set its **Mode** to light or dark. With **Glass** they're solid, so they stay readable on any wallpaper.
- **Choose what it shows**: the buttons and their order. **Quick actions** can have the clipboard, files, **Ring PC**, **Power**, **Lock**, **Sleep**, **Screen off**, **Unlock PC**, **Wake**, **Control PC**, **Deck**, **Webcam**, **Chat**, the media buttons, volume and mute. **PC at a glance** takes most of them too, and shows **Wake** by itself while the PC is off. **Now playing** can add volume and mute, and **From your PC** can show only clips or only files.
- **Choose a PC**: with more than one paired.

A widget shows as many of its actions as fit, in your order. Make it larger for more, or shrink **Quick actions** to a single cell for one. With large text, icons stand alone where names would be cut off; TalkBack still reads them. While the PC is away, what needs it is dimmed, and sending still works: it goes once the PC is back.

New widgets start with **Same as the app**. The ones you had before 0.1.9 stay as they are until you change something.

#### Customizing Home on Android

Each paired device keeps its own Home layout. The PC card comes first, with the PC's name as its title, how it's connected, its battery, and **Disconnect**, **Wake** or **Reconnect**. On a phone's or tablet's Home, its card has **See screen**, **Touchpad**, **Send files**, **Send clipboard**, **Ring** and **Chat**. Under a PC's card:

- **Control**: Control PC, Deck, Desk clock and Webcam.
- **Now playing**: what your PCs and this phone play.
- **Send**: Send files, Send a folder, Send clipboard, Browse PC files and Chat.
- **Sound**: the PC's volume, and this phone as its speaker or microphone.
- **System and power**: the PC's Wi-Fi and Bluetooth, Brightness, Record, Ring PC, Unlock PC, Lock PC, Sleep, Hibernate, Shut down and Restart, as far as the PC can do them.
- **LocalSend nearby**: LocalSend devices on your network.
- **Clipboard history** and **Timeline**: the latest, and a tap opens the whole page. Copied text that looks like a password or a code stays hidden until you tap it.

Live banners and incoming requests always show above the cards. Setup cards sit under the PC card and the **Control** and **Now playing** cards right after it; on a Home you arranged, they sit under the PC card wherever you put it. A clip waiting for a PC shows in a small notice above the bottom bar instead, so the cards don't move when it comes or goes. Pull Home down, or tap **Refresh**, to look for your devices again.

**Waiting to send** and **Transfers** are cards too, there only while something waits or moves. They start under the PC card and its controls. Move them and change their size like the other cards: at **S**, Waiting to send shows the next three to go and Transfers the latest three, each with how many more; **M** shows all of them. They can't be hidden. In **Edit Home** each one shows faded with what it's for, so you can place it.

- **Permissions & setup:** It asks for what NectarLink needs to work, and for texts, calls, contacts or photos once a PC asked for them. The **×** hides the card until something it hasn't listed before needs setting up, with **Undo**. **Settings › Power and permissions** always lists everything. In the Google Play build, a card for something that goes to your PCs says what's sent and has **Accept** and **Not now**, which closes the list.
- **Transfers:** Each shows how much is done and about how long it still takes. **Clear** takes sent, received, failed and canceled transfers off the card. Ones still going stay, and the card goes once nothing is left. Your files and the Timeline keep them.
- **Device chips:** When two or more devices are paired, chips at the top of Home switch between them without losing each device's card order. Two with the same name also say what tells them apart.
- **Quick changes without edit mode:** Tap a card's header to fold or unfold it. Long-press a card's header to change its size (**S**, **M**, **L**), toggle **Hide when nothing plays** on **Now playing**, open **Choose what it shows** on **Control**, **Send** or **System and power**, **Hide from Home** (with **Undo**), or open **Edit Home**. In **Choose what it shows**, something the PC can't do is greyed out with the reason (**Not on this PC**, **Needs setup on the PC** or **Turned off for this PC**), and **Screen off** stays off until you pick it. The device's own card (the PC, phone or tablet) has no header outside **Edit Home**; change its size there.
- **Edit Home:** Tap the pencil button at the top of Home (in **More options** ⋮ when the screen is too narrow for every button beside the title) to reorder cards with up/down buttons, resize them, choose which actions appear inside a card, hide or add cards from **Add cards** (which also lists every card on Home with buttons to move and hide it), undo or redo up to 50 steps, reset to the default layout, or apply the layout to all paired PCs (when two or more PCs are paired). Tap **Done** or press Back when finished; an **Undo** bar lets you revert the whole edit session.
- **TalkBack:** In normal mode every card offers **Hide from Home** and **Edit Home** custom actions. In edit mode each card announces its position and size and offers moving it up or down by name, **Make smaller**, **Make larger**, **Choose what it shows** and **Hide from Home**.
- **Sideways, tablets and open foldables:** Home and Settings move from the bottom bar to the side.

### Storage and privacy

| Setting | Options / Default | What It Does |
| :--- | :--- | :--- |
| **History › Notification history** | | Notifications go to your PCs live and aren't kept a second time on the phone. |
| **History › Clipboard history** | **On**, with **Clear** | The encrypted history on this phone (Android Keystore, AES-256-GCM; 50 items, 7 days, 128 MB) and a way to clear it. |
| **History › Timeline** | **90 days** (30 days, 90 days, 1 year, Always), with **Clear** | How long the Timeline keeps things on this phone (up to 5,000 items). **Clear** asks first. Messages in your chats stay: **Clear chat** in a chat's **⋮** deletes that chat's. |
| **History › Desk clock tasks** | **Clear**, after you confirm | Your [to-do list on the Desk clock](input-and-control.md#to-do-list). It's kept only on this phone. |
| **Caches › Message cache** | **Clear** | Temporary MMS files, cleared by themselves after 5 minutes. |
| **Caches › Photo thumbnails and camera cache** | **Clear** | Temporary photos and scans, cleared by themselves within 24 hours. |
| **Caches › Received-file history** | **Clear** | The transfer list, not the files themselves. Files that couldn't be saved yet stay too, for **Try again**. |
| **Caches › Start empty** | **Off** | Deletes this phone's history each time NectarLink starts: after **Quit**, a restart or a crash, and when Android closed it in the background, but not when you only open the app again. Turning it on asks first, and chips under it say what goes, as [on the PC](#19-storage-and-privacy) but for notification history, which the phone doesn't keep. The other device keeps its copies. |
| **Caches › Clear everything** | **Clear**, after you confirm | Clipboard history, the Timeline, the messages in your chats, Desk clock tasks, transfer records and caches on this phone. Your paired devices, settings and received files stay, also those that couldn't be saved yet. |
| **Settings file › Export settings**, **Import settings** | **Export**, **Import** | [This phone's settings to a file, or another phone's from one](#settings-file-on-the-phone). |
| **Privacy › Send a daily count** | **On** (**Off** in the F-Droid build; in the Google Play build too until you switch it on, here or on setup's last page) | As on the PC. |
| **Privacy › Privacy policy** *(Play)* | | Opens nectarlink.org/privacy. |

#### Settings file on the phone

To set up another phone the same way, tap **Export** in **Settings › Storage and privacy › Settings file** and pick where the small JSON file goes. Get the file to the other phone and tap **Import** there. It says how many settings change and what it leaves out, and asks before it changes anything. If the Timeline would then keep things for less time than now, it says so first. If NectarLink closes halfway, it finishes the import the next time it starts.

For several phones, send the file from a PC they're all paired with: **Send files** on the PC, then tap the notification on each phone and pick **NectarLink**. The phone asks first there too.

The file has:

- the theme, colors, language and Home's layout
- the clipboard, notification, screen, touchpad, stylus, controller and sound settings
- [Control PC's pages](input-and-control.md#making-control-pc-your-own), without Deck buttons and the Screen buttons a PC has of its own
- how the phone connects and when it looks for your PCs, background and battery settings, and charging limits
- the Desk clock's look (not its tasks), how long the Timeline is kept, and the update settings

A device's own switches stay with that device. Two things go in as what a new one starts with: Home's layout, if all your PCs (or all your phones) have the same, and each switch on a PC's page that's off for all your PCs, which then starts off for PCs you pair later on the other phone. PCs already paired there keep their switches; one without a Home layout of its own takes the new one. Turn a switch back on for any PC on its page.

Import never turns these on, and names them so you can: **Sync copied passwords**, **Open files shared from the PC**, **LocalSend**, **Send a daily count**, and any switch that starts off for new PCs. Control PC's buttons that type a text or do several steps come turned off, and it names those too. It also names what the phone can't do, such as **90** fps on a 60 Hz screen, and leaves that as it is.

These are never in the file, and are skipped if someone puts them there: the phone's name, identity and keys, paired devices, tokens, Android's permissions, folders and files, the ring sound, histories, Desk clock tasks, relay servers, known networks, **USB only**, **Bluetooth only**, away limits, banking apps, Assist and Elevated, and the switches for unlocking a PC, File Explorer, backups, managing apps, controlling the phone and starting the camera without asking. A file from a newer NectarLink isn't imported: update NectarLink first. The PC app has [a settings file of its own](#settings-file), and neither app imports the other's.

### Help and about

**Report a problem** comes first: tell us what went wrong, and see the whole report before it goes anywhere. **Your reports** has the reports you sent, the answers and a place to reply. Then **Features guide** and **Setup walkthrough**.

**About** shows the version, and **Licenses**: NectarLink's own license, where its source code is, and everything the app is made with, each with its license. It works offline. The Play and F-Droid builds say their store updates them. The GitHub build adds **Check for updates**, which checks the channel's signed update feed for a newer APK, checked against its SHA-256 before it installs, and **Updates**:

| Setting | Default | What It Does |
| :--- | :--- | :--- |
| **Check for updates automatically** | **On** | Checks for a newer build by itself, at `downloads.nectarlink.org` with GitHub behind it: once a day on **Stable**, every hour on **Nightly**, when the app opens, and when a paired PC hears of one. Off, it checks only when you tap **Check for updates**, and **Install updates automatically** is off with it. |
| **Install updates automatically** | **On** | Installs a newer build by itself, once NectarLink isn't in use. It's downloaded over Wi-Fi; on mobile data a quiet notification says it's there, and **Update** downloads it anyway. Android 12 and later install it without asking once NectarLink has installed an update before; otherwise a notification asks for one tap. Needs **Install unknown apps** allowed for NectarLink. Turn it off to get a quiet **Update available** notification once per version instead (which you can also turn off in Android's notification settings); tapping **Update** re-checks the signed feed before downloading so it always installs the newest build. |
| **Update channel** | **Stable** (**Nightly** on a nightly build) | As on the PC. |

**Community**: Discord, 𝕏, and outside the Play build GitHub and **Support NectarLink**. **Quit NectarLink**, last, stops it until you open it again, after you confirm. The **NectarLink** Quick Settings tile does the same in one tap, and a second tap starts it again; it reads **Connected** under its name while a PC is, **Off** when NectarLink isn't running, and long-pressing it opens the app. On the lock screen it asks to unlock the phone before it turns NectarLink off.
