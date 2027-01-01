# Desktop Surfaces and Automation

Beyond the main window, NectarLink has these on your desktop on Windows, Linux and macOS: the slide-out **`Shelf`** edge panel, **`Nectar Island`** at the top or bottom of your screen, the searchable cross-device **`Timeline`**, the global **`Command Palette`** (`Ctrl+Alt+Space`), rich **`Handoff`** for links, maps, videos, and documents, **`notify-when`** process completion alerts, **Automations**, a local **HTTP API**, and the `nectarlink` command-line client.

<p align="center">
  <img src="images/command-palette.png" alt="Global Command Palette open over the NectarLink window on Windows 11" width="760">
</p>

In a dialog, use **Tab** and **Shift+Tab** to move between controls. **Escape** closes the
top dialog unless it needs an answer. Focus returns to the control that opened it.

## What You Need

| Feature | Requirements |
| :--- | :--- |
| **`Shelf` edge panel (`Ctrl+Alt+S`)** | The PC app running (window open or in the system tray). |
| **`Nectar Island`** | Turn on **Nectar Island** in PC **Settings › General** (off by default; on a Mac it's on, in the menu bar). |
| **Now playing from the tray icon** | Right-click the tray icon and pick **Now playing** (on a Mac, click the menu bar icon). Left-click, double-click, middle-click, hover and the mouse wheel can be set up in PC **Settings › General**. |
| **`Timeline`** | On by default on the PC and the phone (retains up to 5,000 items or 90 days by default). |
| **`Command Palette` (`Ctrl+Alt+Space`)** | The PC app running (window open or in the system tray). |
| **Rich `Handoff` (links, maps, video timestamps, documents)** | `Standard` power level. **Files** toggle enabled in PC **Settings › Files**. |
| **`notify-when` task alerts & CLI (`nectarlink`)** | The PC app running in the same user session. |
| **Automations** | Configured in PC **Settings › Shortcuts and rules › Automations**. |
| **Local automation API (`127.0.0.1:53320`)** | Turn on **Local automation API** in PC **Settings › Connection** (off by default). |

## Step-by-Step Use

### 1. The `Shelf` Slide-Out Edge Panel

The `Shelf` is a lightweight edge panel on your PC with your clipboard history and your phone's recent items, ready to copy, send or drag into another app:

<p align="center">
  <img src="images/shelf-panel.png" alt="The slide-out Shelf edge panel showing the latest photo, screenshot, clipboard item, and recent files" width="760">
</p>

1. Press **`Ctrl+Alt+S`** from any application to slide out the `Shelf`. It takes the keyboard, so you can type a search straight away (`Ctrl+F` goes back to the search box).
2. The top row has the device the `Shelf` sends to and the search box. Under it, **All**, **Text**, **Links**, **Images** and **Files** show one kind of item at a time. Search looks at a clip's text and the device it came from.
3. **Clips**: **Pinned** clips stay at the top, in the order you give them, and **Recent** clips follow, newest first. Click **Pinned** or its chevron to collapse or expand the pinned section; the `Shelf` remembers your choice next time it opens and after a restart. **Copy** puts a clip back on the clipboard, and **Send** next to it opens a device menu listing every paired device that takes clips (online first, offline marked and queued, plus **All devices** when several are paired). Double-clicking a clip copies it and pastes it straight into the window and field you were working in (using `Shift+Insert` in terminals on Windows and X11), then restores your previous text clipboard once the paste lands. On Wayland, or on macOS without the [mouse and keyboard permission](input-and-control.md#allow-it-on-a-mac) already granted, double-clicking falls back to copying only. Turn off **Paste clip on double-click** in **Settings › Clipboard › Shelf** to always copy only. The clip's menu pins or unpins it, edits its text, moves a pinned clip up or down, or deletes it. An edit changes the clip on this PC only.

   A clip that doesn't show whole, of several lines or one long one, has a small arrow: click the clip to open it in place and read all of it before you paste, and click it again to close it. Ten lines show at a time and a longer text scrolls inside; opening another clip closes the first. With the keyboard, press `Tab` to reach the clip, `Enter` or the arrow keys to open and close it, and `Up`, `Down`, `Page Up` and `Page Down` to scroll it. Nothing is copied until you double-click or use **Copy**.

   Drag a pinned clip by its handle to reorder in **All** or any filter (**Text**, **Links**, **Images**); pinned clips keep one consistent order across every view and after a restart.
4. **Clear history** offers four time ranges that preserve pins, plus **Clear all history**, which asks before deleting every saved clip.
5. **Files** shows the **Latest photo** and **Latest screenshot** from your phone and your **Recent received files**.
6. **Drag out to any app**: Drag any item out of the `Shelf` directly into a browser text field, email, document, upload box, chat window, or File Explorer folder.
7. **Drop in to send**: Drag any file, folder, image, or text selection from your PC into the `Shelf` (or drag a clip from the `Shelf` itself onto the per-device drop zones at the bottom) to send it straight to a chosen device or **All devices**, with a 3-second **Undo** option. Each drop zone shows whether its device is online or offline; sending to an offline device queues it until it reconnects.
8. **Pick where it sends**: The name next to the search box is the device it sends to. With more than one device paired, click it, or press `Enter` or `Down` with it focused, for a list of your devices, and pick another. The `Shelf` remembers your pick on this PC, and sends there even while that device is offline: what you drop waits for it. A send waiting out its **Undo** goes to the device you picked when you sent it, even if you pick another meanwhile. Until you pick one, it sends to the device the window shows when it's connected, or else to one that is.
9. Press **Escape**, click **Close**, or click outside the `Shelf` to hide it. To keep it open while you work in another window, for example to drag files in from File Explorer, click the pin at its top; click it again to let a click outside close it. When hidden, the `Shelf` unloads its QML surface completely so it uses zero background GPU or memory overhead.

Drag the header to move the `Shelf` and its bottom corner to resize it. It opens with the same
size and place next time, even after a restart, and comes back onto a screen you still have if
one is unplugged or its scaling changes. On Wayland the desktop decides where it goes, so only its
size is kept, and with layer-shell it stays docked at the right edge.

Under **Settings › Clipboard › Shelf**, **Paste clip on double-click** (on by default) pastes a double-clicked clip straight into the window you were using and restores your previous text clipboard afterwards; on Wayland, or on macOS without the [mouse and keyboard permission](input-and-control.md#allow-it-on-a-mac) already granted, it falls back to copying only. **Close Shelf after copying** hides the `Shelf` after you copy a saved clip, unless it's pinned open. **Close Shelf after leaving it** sets how long an
unpinned `Shelf` waits before closing after you click away: **Immediately** (the default),
**5 seconds**, **15 seconds**, **30 seconds**, **1 minute**, **5 minutes** or **15 minutes**.
During the delay the `Shelf` stays open and usable, and coming back to it cancels the countdown; a
pinned `Shelf` ignores the delay, and **Escape** and **Close** still hide it at once. Turn off
**Show which device each clip came from** (on by default) to hide the device label under clips in
the `Shelf` while keeping the time. On Windows, **Open Shelf at screen edge** opens it
when the pointer reaches the left or right edge of the main screen. Pick where on the edge the
trigger sits, how tall and how thick it is, and whether a neutral or accent line marks it. Move
the pointer away from the trigger and the `Shelf` to close it, or pin it to keep it open; once
you click in it to search, it stays until you click outside it. The trigger waits while a
full-screen app or game is in front, and costs nothing while it's off.

### 2. `Nectar Island`

`Nectar Island` is an optional compact pill at the top or bottom of your primary monitor (top center by default) that surfaces live phone activity without covering your workspace in notification popups. On Linux with Wayland, NectarLink docks the Island, the `Shelf` and the laser dot on desktops that support layer-shell, such as KDE Plasma, Sway, Hyprland and Niri, much as on X11: the Island at the edge and position picked in Settings, clear of your bar or panel, and the `Shelf` at the right edge. GNOME has no layer-shell: there the desktop decides where the Island opens, which may not be the top of the screen; drag the pill to move it, and the `Shelf` by its header. On a Mac it lives in the menu bar unless you pick the pill (see [On a Mac](#on-a-mac-in-the-menu-bar)).

Docked this way they're layers, not windows, so window rules you made for them no longer apply. On Hyprland and Niri, layer rules can name them: `nectarlink-island`, `nectarlink-shelf`, `nectarlink-laser` and `nectarlink-popups`. To have regular windows again, start NectarLink with `NECTARLINK_DISABLE_LAYER_SHELL=1`. The laser dot then stays off on Wayland, and on Hyprland, which would tile the Island's window, NectarLink asks Hyprland (through `hyprctl`) to float it, pin it to every workspace, switch off its blur, shadow, border and dimming, and keep it at the edge and position picked in Settings. A build from source docks them when LayerShellQt is installed for the Qt it runs with.

On a Mac, with **Floating** picked under **Island style**, the pill sits just below the menu bar (or just above the Dock when set to **Bottom**), on every Space, and stays there when another app is in front and when NectarLink has no window open. It never covers the menu bar, a menu or the camera housing, even with the menu bar set to hide, and it doesn't show over a full-screen app. With **Notifications** on, a new phone notification shows in the pill instead of as a banner, so it never shows twice; while a call, a transfer or a song is on the pill, notifications come as banners as usual.

To set it up:

1. Turn on **Nectar Island** in PC **Settings › General** (it is **off by default**).
2. In the **Island triggers** row right below it, choose which activities appear in the pill:
   - **Calls** (on by default): Incoming caller ID with Answer/Decline buttons and live call duration.
   - **Transfers** (on by default): Live file transfer progress bars and `Waiting to send` count.
   - **Media** (on by default): Now-playing track artwork, title, and transport controls.
   - **Notifications** (off by default): Phone notifications, one-time verification codes, active timers/Live Updates, and incoming voice recordings.
3. Hover over or click `Nectar Island` to expand its interactive controls, or let it collapse back into a minimal pill when idle.
4. Pick where it sits under **Island edge** (**Top** or **Bottom**, just above the taskbar) and **Island position** (**Left**, **Center** or **Right**). On Wayland without layer-shell, such as GNOME, drag the pill instead.

To choose when the pill shows, use **Island shows** in **Settings › General**: **Always** (with nothing on it shows your phone's name, and a click opens NectarLink), **While something's on** (the default), or **Briefly**, which shows it for a few seconds when a song, transfer or notification starts and then hides it until the next one. Calls stay shown with **Briefly** too. To keep it small on any system, turn on **Small pill**: it shows only what's on, opens whole when you point at it, and shows whole for a few seconds when something new starts. **Island size** makes the whole pill **Small**, **Normal** or **Large**.

On Windows, `Nectar Island` keeps out of the way, like the Dynamic Island on a phone. When a window sits under it, the pill gets small, showing only what's on (the album art, a transfer's progress, a call's time), and clicks go straight through it to the window, so the buttons under it keep working. To use the Island, rest the pointer on it for a moment: it comes back whole and stays until the pointer leaves. A new song, call, transfer or notification shows it whole for a few seconds, still letting clicks through. In front of a full-screen game, video or presentation it hides, except for calls. Turn this off with **Keep out of the way** in **Settings › General**.

To put the media pill away without pausing playback, hover it and click **×**, or middle-click the pill. That session stays hidden from Nectar Island through short pauses, until it closes or pauses for more than five minutes, or a different player starts; calls, transfers, and notifications still show.

Clicking **×** on an expanded transfer pill opens a menu to either **Hide from Island** (keeping the transfer running) or **Cancel transfer**.

#### Other programs in the Island

A program or script on your PC can show a small status there, such as a quota or a build: its name, an icon, a short text and a percentage, and when you point at the pill, a few lines and when it ends or resets. Calls, transfers, media and notifications come first, and the status is back after them. With several programs, **›** in the opened pill goes to the next one, and **×** hides one until the program starts it again.

Nothing shows until a program uses the [local automation API](#8-local-http-api), which is off by default, and you allow it. NectarLink asks once for each program. To change your answer, open **Settings › AI agents › Programs in Nectar Island**, or right-click the status and pick **Turn off for** that program. The program's name is always shown, as the text is the program's own and not NectarLink's. On a Mac this needs the floating pill.

To send one from a script of yours, start with the [example](examples/island-status/README.md).

#### The Island's menu

Right-click the pill (or press **`Shift+F10`** or the **`Menu`** key when focused) for quick actions matched to what it's showing, plus **Hide for 1 hour** and **Island settings…**:

- **Media**: **Play** / **Pause**, **Next track**, **Open Now playing**, **Phone sound on this PC** or **Phone as speaker** when available, and **Hide until the next song**.
- **Calls**: **Answer call**, **Silence**, **Decline call**, **Mute microphone** / **Unmute microphone**, **On PC** / **Back to phone**, **End call** (as applicable), and **Hide during this call**.
- **Transfers**: **Cancel transfer** and **Hide** while running, or **Open**, **Show in folder**, and **Hide** when an incoming transfer finishes.
- **Notifications**: **Open** (opens **Notifications**) and **Dismiss**.
- **A program's status**: **Hide** and **Turn off for** that program.
- **Idle / Ready** (when set to **Always**): **Open NectarLink** and **Pause** / **Resume phone notifications**.

While Nectar Island is hidden, right-click the tray icon and pick **Show Nectar Island**, or pick it in the Command Palette, to bring it back early (or wait for the next song, call, or timer to finish). A new incoming call always shows again even while the Island is hidden, so a ringing call is never missed.

#### On a Mac: in the menu bar

On a Mac, `Nectar Island` lives in the menu bar, the way macOS shows its own Live Activities, and it's on by default. NectarLink's menu bar icon shows what's live: a phone and the call's time (with the caller's name when there's room), a transfer's percentage, or a small note while something plays. Nothing more; with nothing live it's the usual icon.

- Click the icon while something is live to open the Island's card under it, with **Answer** and **Hang up**, the transfer's progress, or the player's controls. Click the icon again, or anywhere outside NectarLink, to close it. Opening it doesn't bring NectarLink to the front.
- A ringing call opens the card by itself. When the icon can't be seen (behind the camera housing on a full menu bar, hidden in the menu bar settings, behind a full-screen app, or with the menu bar set to hide), the call rings as a notification instead.
- Notifications stay notifications; the menu bar icon doesn't show them.
- Right-click or Control-click the icon for its menu, which also has **Now playing**. With nothing live, a click opens the menu too.
- To turn it off, switch off **Nectar Island** in **Settings › General**. **Island triggers** choose whether calls, transfers and media show.
- For the floating pill instead, pick **Floating** under **Island style**, right below the switch. The menu bar icon then stays as it is, and the pill shows what's live, as described above. Pick **In the menu bar** to come back. If you turned the pill on before, it stays.

### 3. Cross-Device `Timeline`

The `Timeline` gives you one searchable local log of everything that has moved between your phone and your PC:

<p align="center">
  <img src="images/timeline-page.png" alt="Timeline page on Windows showing files, clips, links, photos, and sessions grouped by day" width="760">
</p>

1. On the PC's Home, click **Timeline** (the clock) at the top right. On the phone, tap the **Timeline** card on Home: it has a page of its own.
2. Entries are grouped by day (**Today**, **Yesterday**, and earlier dates) and include:
   - Sent and received **Files** and folders
   - Shared **Clips** (linked by ID to encrypted clipboard history so clip text is never duplicated in SQLite)
   - Opened **Links**, map locations, and video handoffs
   - Saved **Photos** and scans
   - Received **Recordings** (voice notes)
   - Screen mirroring and webcam **Sessions** (with duration)
   - Notes from the chat between your devices
3. Filter by category (**All**, **Files**, **Clips**, **Links**, **Photos**, **Recordings**, **Sessions**; the phone also has **Messages**), filter by paired device when you have more than one phone or PC, or type in the **Search timeline** box.
4. Each entry offers quick actions matched to its type: **Open**, **Show in folder**, **Copy**, **Send again**, or **Remove**.

### 4. Global `Command Palette` (`Ctrl+Alt+Space`)

Press **`Ctrl+Alt+Space`** from anywhere in Windows to open NectarLink's `Command Palette` over your current window:

1. Start typing to fuzzy-search every action, paired device, recent file, or setting:
   - **Mirror phone screen**
   - **Send clipboard**
   - **Take photo with phone** (`Ctrl+Alt+C`) / **Scan document with phone** (`Ctrl+Alt+D`)
   - **Type on phone with PC keyboard**
   - **Find phone**
   - **Go to Notifications** / **Browse phone storage in File Explorer**
   - **Setup walkthrough** / **Features guide**
   - **Connection Doctor**
   - Any setting, by its name or another word for it (*dark mode*, *autostart*): it opens on its row in Settings
   - **Go to Chat**
   Chinese app names, contacts and conversations also match their pinyin, in full or by initials (`wx` finds **Mirror 微信**).
2. You can also type or paste a web URL or text directly into the `Command Palette` to send it to your phone immediately.
3. Use the **Up** and **Down** arrow keys and press **Enter** to run the highlighted command, or press **Escape** to close the palette.

### 5. Rich `Handoff` (Links, Maps, Video Timestamps, and Documents)

`Handoff` lets you start reading, watching, navigating, or editing on one device and continue immediately on the other:

- **Web links**: Share any URL from your phone's browser to your PC via the Android share sheet (or send a URL from your PC via the `Command Palette` or `nectarlink send <url>`). The phone shows the link and the PC it goes to; after you tap **Open**, it opens in the default browser on the receiving device. Each device can turn off opening links from the other, in PC **Settings › Files** and in the phone's **Settings › <device>**.
- **Maps and street addresses**: Share a Google Maps link or `geo:` location URI between devices to open that location directly in Maps. On Linux, a `geo:` link you click in another app asks which device gets it first.
- **Video links with playback timestamp**: When you share a YouTube, Vimeo, or Twitch link (or run `nectarlink send <url> --at-seconds 142`), NectarLink attaches the current playback position so the receiving device offers a **Continue watching** action that resumes the video at the exact second you left off.
- **Documents (`--open` / `Shift+Drop`)**: Hold **`Shift`** while dropping a document onto NectarLink (or run `nectarlink send report.pdf --open`) to transfer the file and open it automatically in the default viewer on the receiving device as soon as the transfer finishes.

### 6. Task Completion Alerts (`nectarlink notify-when`)

When you start a long build, test run, render, or download on your PC and want to step away with your phone:

1. In any Windows terminal (PowerShell, Command Prompt, or Windows Terminal), wrap a command or attach to an existing process ID (`PID`):
   ```powershell
   # Run a command and alert your phone when it finishes or fails
   nectarlink notify-when -- cargo test --workspace

   # Or watch an already-running process by its PID
   nectarlink notify-when 14820
   ```
2. While the command or process is running on your PC, your phone displays a live ongoing notification (**Running on `<PC>`**) with a ticking chronometer timer.
3. As soon as the process exits, your phone receives a completion alert showing whether it succeeded or failed, its exit code, and how long it took (for example, `cargo test finished / Took 1m 42s` or `cargo build failed (exit 101)`). If your phone briefly goes offline while the task finishes, the completion alert waits in the `Waiting to send` queue and arrives on reconnect.

### 7. Automations

You can automate routine actions between your phone and PC without writing scripts:

1. Open PC **Settings › Shortcuts and rules** and scroll to the **Automations** card.
2. Click a ready-made rule to add it: **Lock PC on disconnect**, **Lock PC when phone moves away** or **Pause media on ring** (Windows and Linux).
3. For anything else, click **New rule** and choose what happens on the phone (it connects, disconnects, moves away, comes back, rings, ends a call, runs low or starts charging) and what the PC does then: lock, pause what plays, mute or unmute, run a command, run a Deck tile, or run a saved [adb command](input-and-control.md#7-run-adb-commands-on-your-phone-from-the-pc) on that phone while **adb commands** are on. With more than one phone paired, choose which phone it's for. An iPhone disconnects whenever NectarLink isn't open on it, so the rules for connecting and disconnecting don't run for one. A command runs as you, without asking.
4. Toggle individual rules on or off or click **Remove** to delete a rule at any time.

Media paused by **Pause media on ring** plays again when the call ends, as media paused by **Media during calls** does, unless you started it again yourself during the call.

### 8. Local HTTP API

For power users who use **PowerToys Command Palette**, **AutoHotkey**, **Raycast**, **Flow Launcher**, or custom PowerShell/Python scripts, NectarLink includes an opt-in local HTTP/JSON API:

1. Open PC **Settings › Connection** and turn on **Local automation API** (default port `53320`).
2. NectarLink binds strictly to loopback (`127.0.0.1:53320`, never exposed on LAN) and writes a random 256-bit Bearer token to `%LOCALAPPDATA%\Nectarlink\api-token.json`. The token stays the same until you turn the API off, or until another program has its port when NectarLink starts.
3. Every request must include `Authorization: Bearer <token>`, and any request carrying a browser `Origin` header is rejected with `403 Forbidden` to prevent cross-site browser attacks.
4. Available endpoints (see [`docs/api.md`](../api.md) for full request/response schemas and PowerShell/`curl` examples):
   - `GET /v1/devices`: List paired devices, connection status, and battery level.
   - `POST /v1/send`: Send files, URLs, or text to a phone.
   - `GET /v1/clipboard` and `POST /v1/clipboard`: Read or push clipboard text and history.
   - `POST /v1/notify`: Send a custom notification to a phone.
   - `POST /v1/ring`: Trigger Find phone.
   - `POST /v1/play-on-phone`: Play what this PC plays on the phone.
   - `POST /v1/camera`: Ask the phone for a photo or scan (`"photo"` or `"scan"`).
   - `POST /v1/island`: Show a program's status in Nectar Island.
   - `GET /v1/timeline`: Query recent cross-device `Timeline` entries.
   - `GET /v1/widget` and `POST /v1/widget`: What a desktop widget shows, and its buttons.
5. NectarLink asks you before a tool sends a text, places a call, opens a link on a device, presses a Deck tile or sends a file from a folder you haven't chosen. Choose the folders, and see what tools did, in **Settings › AI agents**.
6. To call it from a launcher such as the PowerToys Command Palette, start from the [PowerToys example](examples/powertoys/README.md), a small command-line program in Rust.

#### Your phone in a panel or widget

With the **Local automation API** on, any panel that can show a command's output can show your phone's battery and what's playing. `nectarlink-agent`, installed next to the app, prints it as JSON, a line for each change:

```sh
nectarlink-agent widget --follow
```

It isn't on your `PATH`: with the `.deb` and `.rpm` packages it's `/usr/lib/nectarlink/nectarlink-agent`, on a Mac `/Applications/NectarLink.app/Contents/MacOS/nectarlink-agent`, and on Windows `nectarlink-agent.exe` in NectarLink's install folder. The AppImage has it inside, where a panel can't reach it.

For example, the first phone's battery in [Waybar](https://github.com/Alexays/Waybar) (it needs `jq`), where a click rings it:

```json
"custom/phone": {
    "exec": "/usr/lib/nectarlink/nectarlink-agent widget --follow | jq --unbuffered -r '.devices[0].battery.level // \"-\"'",
    "format": "Phone {}%",
    "on-click": "/usr/lib/nectarlink/nectarlink-agent widget ring"
}
```

What the JSON holds and the buttons it takes are in [`docs/api.md`](../api.md#widgets-level-3).

##### On KDE Plasma

NectarLink has its own widget for Plasma 6, for a panel or the desktop. The `.deb`, `.rpm` and `.tar.gz` bring it along. It speaks your desktop's language where NectarLink does.

<p align="center">
  <img src="images/plasma-widget.png" alt="The NectarLink widget opened from a KDE Plasma panel, with four devices, their batteries and buttons" width="412">
</p>

1. Turn on **Local automation API** in PC **Settings › Connection**. The widget gets everything through it.
2. Right-click the panel or the desktop, pick **Add or Manage Widgets…** and drag **NectarLink** where you want it.

**With the AppImage,** download `Nectarlink-<version>-plasma.plasmoid` from the same [release](https://github.com/offhive/nectarlink/releases) and install it first:

```sh
kpackagetool6 --type Plasma/Applet --install Nectarlink-*-plasma.plasmoid
```

For a newer one, use `--upgrade` in place of `--install`.

The panel shows a phone that fills up with its battery, and the percentage. The phone is faint while it isn't connected. Click it for every paired device, with its connection and battery, or when it was last seen, and **Ring**, **Send clipboard** and **Send files…**.

Drop files or folders on the icon to send them to the device it shows. Keep them over it for a moment and it opens: drop them on another device there. Or copy files, click the widget and press **Ctrl+V**. With several devices, keep the pointer on the one they're for: they go to the device under it, or to the one whose button you reached with **Tab**. Otherwise they go to the device you picked in the widget's settings, and with none picked nothing is sent. Files for a device that isn't connected go when it's back. Sending files needs NectarLink 0.1.8. The first time you send from a folder, NectarLink asks you: **Always from this folder** sends the next ones from there right away.

Right-click it and pick **Configure NectarLink…** to choose what the panel shows (icon, percentage or both), which device it's about, whether it says how the device is connected, and which buttons it has. On the desktop the widget is always open, so the first two count only once you make it as small as an icon. **What's playing** is off, because Plasma's own media widget shows it already. **Clear notifications** is off too: turn it on for a button that clears all of a phone's notifications, on the phone as well. It asks first, and needs NectarLink 0.1.9. The widget on the desktop can be made as small as what's turned on needs. For two phones, add the widget twice and pick one in each.

**Notifications** (NectarLink 0.1.9, off at first) lists each phone's notifications under it, newest first, with the app's name:

1. Turn on **Notifications** in the widget's settings.
2. Turn on **Notifications and messages** in NectarLink's **Settings › Connection**, under **Local automation API**. Until then the widget says so.

It shows the ones that made a sound or popped up on the phone, up to 20 for each phone, while it's connected. The cross dismisses one, on the phone too. The arrow opens it in NectarLink with the reply field ready, where its app allows a reply. Apps you hid in NectarLink stay out.

Anyone who can see your screen can read a widget, so it shows no more than your phone's lock screen would. What the lock screen hides altogether isn't there, and where it hides the content you see only the app's name. That needs NectarLink 0.1.9 on the phone; an older one doesn't say, and everything is shown.

A widget that came with a package is updated with it, and Plasma shows the new one after you sign in again. One you installed yourself with `kpackagetool6` hides the package's and stays as old as it is. To remove it, and get the package's back:

```sh
kpackagetool6 --type Plasma/Applet --remove org.nectarlink.phone
```

With the AppImage the widget works while NectarLink runs, and says it's closed otherwise. It shows no messages or calls, and notifications only when you turn them on.

### 9. Now Playing from the Tray Icon

Control what plays on your phone or this PC without opening the main window.

1. Right-click the tray icon and pick **Now playing** (on a Mac, click the menu bar icon, or Control-click it while something is live). A small flyout opens beside the icon, on the screen and taskbar edge that hold the tray.
2. It shows the same card as Home: title, artist or app, artwork, previous, play or pause, next, and the seek bar, volume and player switcher when the player has them.
3. On Windows, for something playing on this PC, click the artwork, the title or the open button to bring the app that plays it to the front (Spotify, a browser, a media player), or open it when it isn't running. The flyout closes. The card's own expand button shows more controls.
4. Click outside it, switch to another window or press **Esc** to close it. Opened by hovering, or while a full-screen app runs, it doesn't take focus until you click it.
5. In PC **Settings › General**, pick what the tray icon does:
   - **Tray left-click**, **Tray double-click**, **Tray middle-click** and **Tray middle double-click**: open NectarLink, show or hide its window, the Command palette, a page (Messages, Calls, Notifications, Photos, Apps or Deck), Now playing, play or pause, the previous or next track, skip back or forward, the player's app, the Shelf, Send files, the phone's screen, or nothing, and on Windows the tray menu. By default a left-click and a double-click open NectarLink and the middle clicks do nothing. One click only waits to see if a second follows when the double-click does something different.
   - How far **Skip back** and **Skip forward** go in what's playing, on the phone or this PC, is **Skip by** under **Settings › Sound and media**: 5, 10 (default), 15 or 30 seconds. It counts for both tray icons and for the skip buttons in Now playing. A skip stops at the start and just before the end, so it never changes the track. A player that can't seek does nothing, and neither does **Skip forward** in a live stream.
   - **Tray hover** (Windows): off (default) or Now playing after a short pause. It takes the place of the icon's tooltip.
   - **Tray mouse wheel** (Windows): nothing (default) or the volume of what's playing, the phone first when both play.

### 10. A Tray Icon Just for What's Playing

On Windows and Linux, a second tray icon can sit beside NectarLink's own, just for media. It's off until you turn it on.

1. In PC **Settings › General**, turn on **Media tray icon**.
2. The icon shows the Pause sign while something plays and the Play sign while it's paused.
3. On Windows, rest the pointer on it and **Now playing** opens beside it after a short pause, the same flyout as the main icon's, in place of a tooltip. A pointer passing over it opens nothing. Move onto the flyout to use it; it closes shortly after the pointer leaves both. With nothing playing, the tooltip says so instead. To get the tooltip back, set **Media icon hover**, below **Media tray icon**, to **Off**; it's separate from the main icon's **Tray hover**. On Linux, resting the pointer shows the title, the artist, the app and where it plays: on your phone (by its name) or on this PC.
4. Click it to play or pause. Middle-click it for the next track, or double middle-click it for the one before; a middle-click waits a moment to see if a second follows. With **Now playing** open from a hover, a click keeps it open to show the change until you click elsewhere.
   - To change what a click does, pick it under **Media icon left-click**, **Media icon double-click**, **Media icon middle-click** or **Media icon middle double-click**, below **Media tray icon**. The choices are the main tray icon's. **Open the player's app** brings the app playing on this PC to the front, or opens it, on Windows, and shows a player that hides in the notification area (such as AIMP) again; for a phone's player, and on Linux, it opens **Now playing**.
   - To skip in the track with the mouse wheel, set **Media icon mouse wheel** to **Skip in the track**. Up goes forward and down goes back, by **Skip by** for each notch. It never changes the track, and does nothing with a player that can't seek.
5. Right-click it for **Previous**, **Play** or **Pause**, **Next** and **Open Now playing**. Items the player can't do are grayed out. On Linux, **Open Now playing** is how you open the flyout from this icon.
6. It acts on the same player as the main tray icon's middle-click and wheel, and **Now playing** shows that player too. It remembers the player you last played, paused or skipped from NectarLink (or picked in **Now playing**), so with nothing playing, Play resumes that one and not another paused app. A player that starts playing takes over, whether you started it in NectarLink or in its own app. Otherwise it's something playing on the phone first, then on this PC, then whatever is paused.
7. When nothing plays, it goes away and comes back with the next song. Turn on **Keep it when nothing plays** to keep it, faint, in the tray; its menu still opens **Now playing**.
8. On Windows 11, a new tray icon may start with the hidden icons. Drag it onto the taskbar, or turn it on under **Windows Settings › Personalization › Taskbar › Other system tray icons**. It turns white or black to match the taskbar.
9. On Linux it's a second tray icon next to NectarLink's (a StatusNotifierItem on most desktops). Desktops that recolor tray icons, such as KDE Plasma, show it in the panel's colors.

The main tray icon keeps its own ways to open **Now playing**: its menu, a click you set, and **Tray hover**.

## What the Options Do

- **Nectar Island** and **Island triggers** (`Settings › General` on PC, default: **Off**, on a Mac **On** in the menu bar): Enables the activity pill (on a Mac, the live status on the menu bar icon) and selects which triggers (`Calls`, `Transfers`, `Media`, `Notifications`) show. In the Mac's menu bar there's no `Notifications`: notifications stay banners.
- **Island style** (`Settings › General` on a Mac, default: **In the menu bar**): The live status on the menu bar icon with the Island's card under it, or **Floating** for the pill below the menu bar.
- **Command palette / Shelf / Take photo / Scan document shortcuts** (`Settings › Shortcuts and rules` on PC): Customizes the global Windows hotkeys (`Ctrl+Alt+Space`, `Ctrl+Alt+S`, `Ctrl+Alt+C`, `Ctrl+Alt+D`), with a **Reset** button next to each.
- **Automations** (`Settings › Shortcuts and rules` on PC): Manages the "When X, do Y" rules.
- **Timeline** (`Settings › Storage and privacy` on PC and `Settings › Storage and privacy` on Android, default: **90 days**): Sets auto-purge retention (**30 days**, **90 days**, **1 year**, or **All** up to 5,000 items; on the phone the last one is **Always**) and provides a **Clear** button.
- **Tray left-click / double-click / middle-click / middle double-click / hover / mouse wheel** (`Settings › General` on PC, defaults: **Open NectarLink**, **Open NectarLink**, **Nothing**, **Nothing**, **Off**, **Nothing**): What the tray icon does besides its right-click menu.
- **Hide tray icon** (`Settings › General` on PC, **Hide menu bar icon** on macOS, default: **Off**): Takes the tray icon away, with its clicks, hover and menu, while NectarLink keeps running. The **Media tray icon** stays if it's on.
- **Media tray icon** and **Keep it when nothing plays** (`Settings › General` on PC, Windows and Linux, default: **Off** for both): A second tray icon for what's playing, and whether it stays when nothing plays.
- **Media icon hover** (`Settings › General` on PC, Windows, shown when the media tray icon is on, default: **Now playing**): Whether resting the pointer on the media tray icon opens **Now playing** or shows its tooltip.
- **Media icon mouse wheel** (`Settings › General` on PC, shown when the media tray icon is on, default: **Nothing**): Whether the wheel over the media tray icon skips in the track.
- **Skip by** (`Settings › Sound and media` on PC, default: **10 s**): How far a skip goes, from Now playing and from the tray icons.
- **Media icon left-click / double-click / middle-click / middle double-click** (`Settings › General` on PC, shown when the media tray icon is on, defaults: **Play or pause**, **Play or pause**, **Next track**, **Previous track**): What each click on the media tray icon does.
- **Local automation API** (`Settings › Connection` on PC, default: **Off**, port `53320`): Starts or stops the localhost HTTP server and configures its TCP port (`1024` to `65535`).

## Data and Privacy

- **Local-only `Timeline`**: `Timeline` entries are stored exclusively in your local SQLite database (`nectarlink.db`) on each device and are automatically pruned according to your chosen retention period (**30 days**, **90 days**, **1 year**, or **5,000 items**). Clipboard entries in `Timeline` store only a pointer to your encrypted `clipboard_history.enc` file so clip text is never stored in plain text inside SQLite.
- **Zero network exposure for the Local API**: The Local automation API is off by default, binds only to `127.0.0.1`, requires a 256-bit CSPRNG Bearer token readable only by your Windows user account, and deletes `api-token.json` immediately when turned off.

## Limits

- **Global Hotkey Conflicts**: If another Windows application has already registered `Ctrl+Alt+Space`, `Ctrl+Alt+S`, `Ctrl+Alt+C`, or `Ctrl+Alt+D` as a system-wide hotkey, you can assign any non-conflicting `Ctrl`/`Alt`/`Shift`/`Win` key combination in **Settings › Shortcuts and rules**.
- **No widget for the Windows Widgets board or the Mac's desktop yet**: Windows shows only widgets from a signed package (or with Developer Mode on), and a Mac needs the app signed with a paid Apple account. KDE Plasma has [one](#on-kde-plasma). To make your own, see [Your phone in a panel or widget](#your-phone-in-a-panel-or-widget). The taskbar **Jump List** works on all installs, and on Android the **PC at a glance**, **Now playing**, **Quick actions** and **From your PC** home-screen widgets work on all devices.
- **Tray hover and mouse wheel are Windows only**: On Linux the tray icon reports clicks but not hover or scrolling, so those two settings aren't shown. The tray settings aren't on macOS yet.
- **The media tray icon's wheel on Linux** needs a panel that reports it, as KDE Plasma, LXQt, Waybar and GNOME's AppIndicator extension do. On a desktop with only the older X11 tray, scrolling over it does nothing.
- **The media tray icon's hover**: It opens **Now playing**, and **Media icon hover** shows, only on Windows, since Linux tray icons don't report hover. **Open the player's app** can bring up the app only on Windows. It isn't on macOS, where the menu bar icon is changing.
