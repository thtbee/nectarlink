# Mirroring and App Windows

NectarLink streams your phone's screen to your PC in a dedicated window at up to 120 frames per second (60 by default; 90 and 120 where the phone's screen supports them) with hardware video encoding (H.264 or H.265) and live audio forwarding. Depending on your Android power level, you can view your screen, control it with your PC mouse and keyboard, open individual Android apps in their own desktop windows (`app window`), or reverse-mirror your PC's screen to your phone.

<p align="center">
  <img src="images/mirroring-window.png" alt="Phone screen mirrored in a window on Windows 11" width="760">
</p>

## What You Need

| Feature | Requirements |
| :--- | :--- |
| **View phone screen and audio on PC (`mirror`)** | `Standard` power level. **Screen mirroring** toggle enabled in PC **Settings › Screen** (on by default). At `Standard` or `Assist`, Android displays a system **Start recording or casting** prompt on your phone each time mirroring starts. With `Elevated`, NectarLink grants `PROJECT_MEDIA` automatically so mirroring starts without Android's prompt; a PC paired since 0.1.8 is asked about by NectarLink itself until you tap **Always allow this PC** (not in the Google Play build, where Android asks whenever Elevated can't share the screen itself). |
| **Tap, swipe, scroll, and type from PC** | `Assist` (Android Accessibility Service enabled in **Settings › Power and permissions**) or `Elevated` (Wireless Debugging). `Elevated` adds real-time touch dragging, XInput gamepad passthrough, and stylus pressure/tilt. |
| **Turn off physical phone screen while mirroring** | `Elevated` power level. |
| **Phone apps in individual PC windows (`app window`)** | `Elevated` power level on Android 11 or newer. A phone runs up to 10 app windows for one PC, and 12 in all. |
| **Look after the phone's apps from the PC** | `Elevated` power level. Clear storage, Turn off or on, Remove and Restore also need **Manage apps from this PC**, in the phone's settings for that PC (off by default). |
| **Another phone's or tablet's screen (See screen)** | The same network, and a tap on **Allow** on the other device each time. To touch it: `Assist` or `Elevated` there. |
| **Reverse mirroring (PC screen on phone)** | Per-device **Share PC screen to phone** (`pc_mirror`) toggle in PC **Settings › Screen** (off by default), or one-time approval on the PC's consent dialog when requested from the phone. Controlling the PC from the reverse-mirror view also requires **Remote mouse, keyboard and Deck** (`remote_input`, off by default). |

## Step-by-Step Use

### Mirroring Your Phone Screen to Your PC

1. On your PC, click **Mirror screen** on the **Home** screen (or press `Ctrl+Alt+Space` and choose **Mirror phone screen**).
2. If your phone is at `Standard` or `Assist`, tap the notification on your phone and approve Android's screen-sharing dialog. If your phone is at `Elevated`, the `mirror` window opens immediately on your PC once you've tapped **Always allow this PC** ([more](#when-the-phone-asks-first)).
3. Your phone's screen streams at up to 1920 pixels on the long edge and 60 fps by default. NectarLink uses H.265 when both devices can and H.264 otherwise (always H.264 from the Redmi Note 12 Pro 4G, whose H.265 picture arrives broken), and adapts when you rotate your phone between portrait and landscape. If the phone's hardware encoder can't take that size (some tablets stop at 1920 x 1088), the picture is scaled down to the largest size it takes, keeping its shape.
4. On Android 10 and newer, your phone's media and game audio plays through your PC's speakers automatically during mirroring. Click the speaker icon in the `mirror` window toolbar at any time to mute or unmute the phone's audio on your PC. While the phone's own speaker would play it, the phone goes quiet so the sound isn't heard twice; connecting earbuds or a Bluetooth speaker restores the phone's volume. Some audio (apps that opt out of playback capture, navigation voice, the Assistant, and apps targeting Android 9 or older) can't be captured by Android and won't play on the PC.

### When the Phone Asks First

A PC you pair with 0.1.8 or newer has to ask before it sees the phone's screen or opens an app in a window. The phone says which PC it is and offers:

- **Always allow this PC**: it isn't asked about again. For your own PC, tap this once. It then connects again, opens its pinned app windows and works with the phone locked in a pocket, and its mouse and keyboard can come over without mirroring. Without `Elevated`, Android still shows its own prompt each time. In the Google Play build, NectarLink also says each time that the sound goes along.
- **Allow**: covers the screen and app windows alike, while the PC shows either and for a minute after, so changing from one to the other doesn't ask again. **Stop** or **Close all** on the phone ends it at once, and closes all that the PC still sees, screen and app windows, also one that is only starting. Android's own Stop in the status bar ends the mirror and the **Allow**, but leaves app windows open. If only the phone's sound was asked for, it covers only that.
- **Not now** (or Back): the PC stops waiting. A touch beside the question does nothing. For the next 5 seconds its requests get the same answer by themselves, and longer each time you tap **Not now** again, up to 5 minutes. For 10 minutes its question also stays a notification instead of opening over NectarLink. A yes ends both.

If nobody answers, the PC says to tap **Allow** in the notification on the phone. A PC gives an app window 15 seconds, but its question stays on the phone for two minutes: tap **Allow**, then open the app again. With NectarLink's notifications off, the phone can only ask while NectarLink is open on it. The buttons that allow something work half a second after the question comes up, so a tap meant for what was there before doesn't count. The phone shares its screen with one PC at a time: allow a second one meanwhile, and the phone says which PC has it.

PCs paired before 0.1.8 stay as they were. So does a PC you unpair and pair again within 7 days. Change it anytime under **Settings › `<PC>` › Ask before sharing my screen** on the phone.

While a PC sees the screen or an app window, a notification on the phone says which one and since when, with **Stop** or **Close all**. It comes up with a sound the first time each day for each PC, and quietly after that.

### Controlling Your Phone from the Mirror Window

Once `Assist` or `Elevated` is enabled on your phone:

- **Left-click and drag**: Taps or swipes the screen. At `Elevated`, pointer movement streams continuously in real time so you can drag icons, scrub video timelines, or draw without stutter.
- **Mouse wheel / two-finger trackpad scroll**: Scrolls vertically or horizontally under the cursor. If the list behind an open comment section scrolls along, turn on **Scroll apps like a finger** in the phone's **Settings › Screen and control** (needs `Elevated`): only the list under the cursor moves then. Games in an app window always get a plain mouse wheel.
- **Right-click**: Triggers Android **Back**.
- **Middle-click**: Triggers Android **Home**.
- **Your own shortcuts**: Give **Back**, **Home**, **Recent apps** and **Notifications** keys of your own in **Settings › Shortcuts and rules › In the phone's screen and app windows**, such as `Alt+B`. They have none until you set them, and work only while a mirroring or app window has the keyboard. To use a mouse button, give it the same keys in the mouse's own software (Logi Options+, for example). **Recent apps** and **Notifications** work in the phone's screen, not in an app's window.
- **Keyboard typing and shortcuts**: Type directly into any focused Android field. At `Elevated` (when `/dev/uhid` is permitted by your phone's kernel/SELinux policy), NectarLink registers a virtual gamepad so connected Xbox/XInput controllers work natively inside Android apps and games. The controller drives the phone while its mirror window is in front; with another window in front, it's left to your PC's games.
  In a password box that already has text in it, typing without `Elevated` adds nothing until you select all.
  Your PC's input methods (Chinese, Japanese and Korean ones, and the emoji panel) type into the phone too. What you're still spelling shows just above the middle of the picture, with the input method's list of candidates under it, and only the word you pick goes to the phone. Where `Assist` can't put that word into the phone's text box, `Elevated` pastes it.
- **Clipboard and file drop inside the mirror**: Pressing `Ctrl+C` or `Ctrl+V` while the `mirror` window is focused syncs your clipboard, and dragging files from Windows File Explorer onto the `mirror` window sends them straight to `Download/Nectarlink` on your phone.
- **Stylus / Pen**: Windows Ink pen pressure, tilt, and barrel buttons are forwarded to the phone screen at `Elevated`.

On Xiaomi, Redmi and POCO phones, `Elevated` control also needs **USB debugging (Security settings)** turned on in **Developer options**.

#### A Real Mouse in Apps

Many Android apps know a mouse: they show what's under it, open a menu on a right-click and close a tab with a middle-click. Turn on **Real mouse in apps** in **Settings › Screen** on the PC, and mirroring and app windows give the phone your mouse as a mouse instead of a finger:

- Moving over the picture hovers, and right-click, middle-click and the wheel are what they are on a PC. Drag to select text, for example.
- `Esc` is still **Back** and the `Home` key **Home**. The mouse's own Back button is **Back** too.
- Some apps don't scroll when you drag with a mouse: use the wheel there.
- A finger on your PC's touchscreen stays a finger, and so does everything while [key mapping](#key-mapping-for-games) is on.

It's off by default. It needs `Elevated` on the phone, started through Wireless debugging, Shizuku or root, and NectarLink 0.1.9 there. Where a phone can't take a mouse (with `Assist` only, with the custom ROM's NectarLink Services, or while a Xiaomi phone refuses `Elevated`'s input), its windows keep using a finger, and the setting names the phones that are connected and do.

### Using a Phone with a Broken Screen

NectarLink's own screens and questions on the phone, such as its settings or a pairing code to confirm, take taps from the phone itself. If your phone's screen no longer takes touches, a PC with **USB debugging** access to the phone can tap and type there too:

1. Connect the phone to the PC with a USB cable, with **USB debugging** on in the phone's **Developer options** and this PC allowed under **Allow USB debugging?**. A PC connected through **Wireless debugging** counts too.
2. Leave **Use USB debugging** on in the PC app's **Settings › Connection**.
3. Mirror the phone, and tap NectarLink's screens like any other app. There's nothing to turn on or tap in NectarLink on the phone.

The phone checks this with that PC by itself, and again every couple of minutes. A PC that only could connect earlier, or one that's paired but has no USB debugging access, can't: the phone says so when you tap, and **Back** or **Home** leaves the screen. When you unplug the cable or turn USB debugging off, it stops right away. A PC with USB debugging access can already control everything on your phone, so allow it only for PCs you trust, and use **Revoke USB debugging authorizations** in **Developer options** to take it back.

### Controlling a HarmonyOS Phone Through HDC

HarmonyOS 5 and later don't let NectarLink's app control the phone, but Huawei's HDC tool can. It's optional and off until you set it up:

1. Turn on **USB debugging** in the phone's **Developer options** (or wireless debugging, to work without a cable).
2. Get Huawei's command-line tools, which include the `hdc` program. NectarLink doesn't download or include it.
3. On the PC, open **Settings › Control**, find the phone, and turn on **Control with HDC (HarmonyOS)**.
4. Click **Choose…** and pick the `hdc` program (`hdc.exe` on Windows).
5. With the phone on a cable, click **Refresh** and pick it. For wireless debugging, type the address the phone shows (like `192.168.1.20:5555`) and click **Connect**.
6. Click **Test**. The phone goes to its Home screen when it works.

The mirror window then takes your clicks, the wheel, Back, Home and typing, and says **Controlling through HDC** when it opens. Each tap or key takes about a fifth of a second, and a drag happens on the phone when you let go of the mouse. Shift+click is a long press, and `Ctrl+V` types the PC's clipboard. **Recent apps**, `Ctrl+C`, `Ctrl+X` and `Ctrl+A`, several fingers at once and key mapping aren't available this way. If HDC loses a wireless phone, NectarLink connects again once before it says it can't see the phone.

Only NectarLink's own fixed commands go to the phone (taps, swipes, keys and the text you type), and only while the switch is on.

### Dragging Files from the Mirror onto Your PC

Files go the other way too: from the phone onto your desktop, into a folder, or into any app on the PC. Click **Drag files to your PC** (the download arrow) in the toolbar of a mirroring or app window. A tray opens over the bottom of the picture:

- **Just shared**: files you sent to this PC from the phone while its window was open. Share from any app on the phone and pick **NectarLink**, and the file shows up here.
- **Photos**: the phone's 30 latest photos and videos.
- **Downloads**: the 30 newest files in the phone's `Download` folder.

Press a tile and drag it where you want it. A file that isn't on the PC yet comes over first: the tile shows how far along it is, and the drag starts as soon as it's here, even if you're still holding it. Small files come over when you rest the pointer on them, so they're usually ready before you press. Hover a tile that's coming over and click the **x** to stop it. If the phone goes away while a file from **Downloads** that you pressed is coming over, it waits up to a minute and goes on where it was. Closing the tray stops what's still on its way.

When the phone sends a file while its window is open, a chip with its name shows over the picture for a moment. Drag the chip straight onto your PC, or click it to open the tray.

**Photos** needs **Photos** and **Files** turned on for the phone, and photo access allowed on it. **Downloads** needs the phone to let this PC browse its files (the `storage` permission). A section the phone doesn't allow says how to turn it on; one an older phone doesn't offer isn't shown. **Just shared** works with every phone.

### Mirror Toolbar and Keyboard Shortcuts

The toolbar has **Copy screenshot**, **Record video**, **Drag files to your PC**, **Fullscreen** and **More**. **More** has the other buttons by name, and the shortcuts work whether or not the button shows:

| Action | Shortcut | What It Does |
| :--- | :--- | :--- |
| **Copy screenshot** | `Ctrl+Shift+C` | Captures the current mirrored frame directly onto the Windows clipboard as a PNG image. |
| **Save screenshot** | `Ctrl+S` | Saves a PNG screenshot of the mirrored screen to `Downloads\Nectarlink`. |
| **Record video (MP4)** | `Ctrl+R` | Records the live mirror stream and phone audio to an `.mp4` file in `Downloads\Nectarlink` using lossless H.264 stream passthrough (zero video re-encoding overhead on your PC). Press `Ctrl+R` again to stop and save. A video holds one picture size, so when you turn the phone or resize an app's window, the recording goes on in a second file (`… (2).mp4`). A file is called `… (unfinished).mp4` until it's complete, so if NectarLink or the PC stops in the middle, what was recorded is still there; on Linux and Mac it plays, with its sound beside it as `… sound.wav`. When less than 256 MB is free on the drive, the recording ends, is saved and NectarLink tells you, while the mirror goes on. Sound that can't be added to the video is saved beside it as `… sound.wav`. |
| **Keep phone awake** | **More** | Prevents your phone's screen timeout from locking the device while mirroring is active. App windows on Android 14 and later don't have it: their apps keep running while the phone sleeps. |
| **Turn phone screen off** | **More** (`Elevated`) | Blanks your phone's physical OLED/LCD display while the `mirror` window or `app window` continues running on your PC, and turns the physical display back on automatically when the last of them closes. It's for this mirroring only: to start every mirroring with the screen off, turn on **Keep phone screen off** on the phone's card in **Settings › Screen** on the PC. To get the phone back while its screen is off, touch it or press a volume key: the screen lights and stays on until the windows close or you turn it off again. Its power button puts it to sleep, and it wakes with the screen on. It also lights for a call or an alarm, and when the connection to the PC drops. Where the panel can't be turned off on its own, Elevated running as root turns the backlight off instead, and without root the phone may only dim. |
| **Lock phone** | **More** | Locks the phone, as its power button would. Shows when you can control the phone. |
| **Drag files to your PC** | Toolbar | Opens the tray of the phone's files to drag onto the PC. See [Dragging Files from the Mirror onto Your PC](#dragging-files-from-the-mirror-onto-your-pc). |
| **Play the sound on the phone / here** | **More** | Stops sending the phone's sound to the PC so the phone plays it again, or brings it back to the PC. While it's on the phone, new mirroring leaves it there. |
| **Hide the toolbar** | `Ctrl+Shift+T` | Hides the toolbar in every mirroring and app window, so it no longer covers the top corner of the app. `Ctrl+Shift+T` in a window, or **Settings › Screen › Toolbar in mirroring and app windows**, shows it again. |
| **Toolbar beside the picture** | **Settings › Screen** | Gives the toolbar a strip of its own beside the phone's picture, so it never covers the app's buttons. The window grows by the strip, and the toolbar stays in view. Drag it by its grip to the top or the bottom, or to the left or the right for the side bar. |
| **Key mapping** | Controller icon (`Elevated`), `` ` `` | Turns keys and mouse buttons into touches for games. See [Key Mapping for Games](#key-mapping-for-games). |
| **Toolbar layout** | Right-click the toolbar | Picks how the toolbar lays out its buttons, in every mirroring and app window. Also in **Settings › Screen › Toolbar layout**. See below. |

#### Toolbar layouts

Right-click the toolbar or its grip (or press the menu key on one of its buttons) to pick a layout:

- **Top bar**: one row with Copy screenshot, Record, Drag files to your PC, Fullscreen and **More**. **More** opens a menu with the other buttons, by name. The sound button joins the row while the phone's sound is muted, and the controller while key mapping is available.
- **Side bar**: every button, without a menu. They go down the window's left or right edge, the side the toolbar was dragged to. When the window is too short for them all, the bar scrolls. With **Toolbar beside the picture** on, the side bar has a strip of its own and the window is wider by it instead of taller.
- **Compact**: one short row with Copy screenshot, Record, Fullscreen, the sound button and **More**.

Back, Home and Recent apps keep their own pill in every layout: beside the toolbar or under it, or at the other end of the side bar's strip. In fullscreen the toolbar still shows when the pointer reaches the top edge, in the layout you picked.

### Key Mapping for Games

With `Elevated` on the phone, the mirror window can turn your keyboard and mouse into touches for games made for touch screens. Several keys work at once, so you can move and use skills together.

1. Click the controller button in the window's toolbar, then **New profile**. The editor opens on the picture.
2. Right-click the picture and pick **Add tap here** or **Add joystick here**. A tap waits for its key: press it. A joystick starts on `W` `A` `S` `D`.
3. Drag an item to move it, and drag a joystick's edge to make it bigger or smaller. Click an item, then press a key (or a mouse button, for a tap) to change it; for a joystick, press its keys for up, left, down and right in turn.
4. Name the profile at the top, and click **Done**.
5. Turn mapping on with **Use key mapping** in the same menu, or the `` ` `` key (left of `1`). Press it again to type normally.

How each item plays:

- **Tap**: holds a finger on its spot while you hold its key.
- **Joystick**: puts a finger on its middle with the first of its keys and slides it the way the keys point, diagonals included. Let go and it slides back and lifts.

Keys you didn't map keep doing what they do in the mirror window, and the left mouse button stays your own finger on the picture unless you map it. Mapped mouse buttons count only while mapping is on.

The editor works from the keyboard too: `Tab` picks an item, the arrow keys nudge it (with `Shift`, further), `Enter` waits for its key, `Delete` removes it, `Ctrl+Z` undoes, and the menu key adds a tap or joystick. `F2` goes to the name, and `Ctrl+S` saves like **Done**. `Esc` stops waiting for a key, then clears the selection; with nothing selected, it closes the editor like **Cancel**. Nothing is saved until **Done**, and with unsaved changes, `Esc` and **Cancel** ask first: **Discard** throws them away, **Keep editing** (or `Esc` again) goes back to the editor.

A profile is made for the way the phone was turned when you made it, landscape or portrait, and works only that way up. In an app window, the profile made for that app is picked when it opens; on the whole screen, the one you used last. Mapping always starts off, so typing in a game's chat isn't eaten. Faint labels show the keys on the picture while mapping is on; **Show keys on the picture** hides them.

Profiles are small files you can share. **Export…** saves one; **Import…** adds one someone gave you. A file that isn't a key mapping, or has anything off the screen, is refused with **This isn't a key mapping NectarLink can read.** The format:

```json
{
  "format": 1,
  "name": "My game",
  "app": "com.example.game",
  "orientation": "landscape",
  "switch_key": "Backquote",
  "items": [
    { "type": "tap", "key": "KeyE", "x": 0.82, "y": 0.64 },
    { "type": "joystick", "x": 0.15, "y": 0.72, "r": 0.08,
      "keys": { "up": "KeyW", "left": "KeyA", "down": "KeyS", "right": "KeyD" } }
  ]
}
```

Positions are fractions of the phone's screen (0 to 1, from the left and the top). A joystick's `r` is how far its finger goes, as a fraction of the screen's width. Keys are named by where they sit on a US keyboard (the web's `KeyboardEvent.code` names, plus `MouseRight`, `MouseMiddle`, `MouseX1` and `MouseX2`), so a profile works on any keyboard layout. `app` is optional.

Some online games don't allow key mapping and may treat it as cheating, so check the game's rules first. NectarLink says so the first time you turn it on.

Key mapping needs `Elevated` started through Wireless debugging, Shizuku or root, which can hold several fingers down at once. It isn't offered with `Assist` or with the custom ROM's NectarLink Services.

### Opening Phone Apps in Their Own PC Windows (`app window`)

With `Elevated` on Android 11 or newer, you can run individual phone apps in separate Windows 11 windows without mirroring your whole phone screen:

<p align="center">
  <img src="images/app-window.png" alt="An Android app running in its own independent window on Windows 11" width="760">
</p>

1. Click **Apps** in the PC sidebar to see every app on your phone. You can also click **Open an app** on **Home**, or any phone notification in the feed, Notification history, or a Windows notification popup. Opened from a notification in the feed or a popup, on Android 12 or newer, the window shows that notification's conversation or screen.
2. **Apps** shows a **Recent** row (apps you opened from the PC and apps that recently posted notifications) above your phone's full app list. Apps are in name order, Chinese names by their pinyin among the others. Type to search, and press Enter to open the first match. Chinese app names also match their pinyin, in full or by initials (`weixin` or `wx` for 微信). Apps already open on the PC are marked with a dot.

<p align="center">
  <img src="images/apps-page.png" alt="The Apps page on the PC listing the phone's apps" width="760">
</p>

3. Click any app. NectarLink creates an isolated virtual display on your phone and opens that app on your PC in its own `app window` with its own Windows taskbar icon.
4. The app runs independently beside whatever is shown on your phone's physical screen, and typing from your PC does not pop up the on-screen soft keyboard on your phone. You can open an app while the phone is locked with its screen off: if its window's display is asleep, the phone is woken first with its own screen kept dark, and the lock screen stays as it is. Where the phone won't start the app until it's unlocked, the window says so after a few seconds: unlock the phone, then open the app again. With Android 15 or newer, and on some phones with Android 14, an app opened this way leaves no card in the phone's recent apps. Some phones, such as a few from Xiaomi, don't allow that and keep the cards.
5. Resize the `app window` on your PC and the Android app re-lays out to fill the window's new shape when you let go of the edge; while you hold it, the window shows the app blurred under its icon. With **Flex mode** on, the virtual display has your window's shape and follows your monitor's display scaling, so text and buttons match normal PC apps at 100% zoom and adjust if you drag the window to a monitor with different scaling. Hold `Ctrl` and turn the mouse wheel to make the app draw bigger or smaller (50% to 200%). Zooming leaves your phone's own display size as it was: on the few phones where it changed it, NectarLink puts it back and the zoom reaches the app a moment later instead. For an app that doesn't take odd shapes well, turn off **Flex mode** in the window's toolbar: the app restarts at your phone's own resolution and density and the window keeps that shape. Do the same for a game whose taps land beside where you click, and keep its zoom at 100%. Flex mode and zoom are remembered for each app, and a zoom chosen with Flex mode on isn't used with it off. NectarLink remembers each app's window size and screen position for the next time you open it. You can open multiple `app window` instances side by side in tabs or separate windows.
6. The phone's sound comes to your PC with its app windows, and the phone itself goes quiet. It's the phone's whole sound, so with several app windows open you hear all of them. The speaker icon in any `app window` toolbar mutes it on the PC, and the sound stops when you close the last `app window`.
7. The app fills its window. If something on the phone, such as a small-window mod, shrinks it just after it opens, NectarLink puts it back to full screen once (Android 12 or newer). If it's shrunk again it stays that way: exclude **Shell** (`com.android.shell`) in the mod's settings.
8. **Work and cloned apps**: When both your phone and PC support it, **Apps** also includes launchable apps from your unlocked Work profile and cloned / OEM twin profiles (for example Xiaomi Dual Apps / XSpace, Samsung Dual Messenger, ColorOS, or Honor App Twin). Cloned apps show a badge on the icon, while Work-profile apps keep Android's briefcase badge. A clone has the name you gave it on the phone; where the phone doesn't share that name, it's numbered, such as **WhatsApp (Clone 2)** and **WhatsApp (Clone 3)**, the app itself being the first. Locked profiles, profiles in quiet mode, Private Space, Guests, and other device users are never listed or launchable.

### Continuing What's Open on the Phone

An app window starts the app anew, beside the copy that may be open on the phone. To go on with that copy instead, right-click the app on **Apps** (or long-press it, or press the Menu key) and turn on **Continue what's open on the phone**. It's off until you do, and kept for each app. It needs `Elevated` through Wireless debugging, Shizuku or root, and Android 12 or newer on the phone; otherwise the switch isn't there.

- **When you open the window**, the app leaves the phone's screen and shows in the window. If it isn't open on the phone, or it's in split screen, a small window or picture-in-picture there, it starts anew as usual.
- **When you close the window**, the app goes back to the phone, behind whatever the phone shows by then. You find it among the recent apps.
- **Good for** chats, mail, notes and browsers. The window has another size than the phone, so some apps load their screen again on the way there and back: half-typed text, a video or a game may start over.

Without this, an app that allows only one copy of itself, such as some games and banking apps, comes over from the phone too, and also goes back when its window closes (Android 12 or newer).

The other way round, tap the app's icon on the phone while its window is open: the app moves to the phone, where you left off if Android sees it as the same start, and the window on the PC closes.

If you started `Elevated` with a cable and pull it out, app windows come back by themselves a few seconds later. An app you have in front on the phone by then stays there, and its window on the PC closes. The phone's desktop closes with its apps, and its window says so.

### The Phone's Desktop in a Window (Trial)

Some phones have a desktop of their own for a monitor: Samsung DeX, or Android's desktop mode. NectarLink can ask for it in a window on your PC. This is a trial: it's off, it hasn't been tried on many phones, and on some it won't come up.

It needs `Elevated` through Wireless debugging, Shizuku or root, Android 16 or newer, and a phone that says it has a desktop. With such a phone connected, turn on **Phone's desktop in a window** in **Settings › Screen**. Without one, the switch isn't there. **Apps** then has a button for it beside the search box.

- Apps open as windows inside the desktop. The mouse is a mouse there: hover, right-click, middle-click and the wheel. `Esc` is **Back**.
- The desktop follows the size of its window. Hold `Ctrl` and turn the wheel to make everything on it bigger or smaller.
- The phone's sound comes along, as with app windows.
- Closing the window closes the apps in it, also one that came over from the phone's screen. Save your work first.
- NectarLink's own settings don't open there. They're for the phone's own screen.

If it doesn't come up, the window says which part didn't work. NectarLink asks for the desktop only on that window's display, so the phone's own screen and settings stay as they are.

### When the Connection Drops

If the connection to the phone is lost while its screen or app windows are open on the PC, they come back by themselves once it's there again. Each window stays where it is, says **Waiting for** your phone, and shows the picture again a moment after the phone is back. The phone isn't asked a second time, and says as always that its screen is seen.

- **It needs `Elevated`** running on the phone, and NectarLink from 0.1.9 on both. Otherwise the window says that the connection was lost, and **Try again** (or **Open again** for an app) asks the phone as usual.
- **It waits up to 45 seconds.** After that, or if the phone doesn't agree, you get the same button.
- **It doesn't come back** once you close the window, lock the PC or turn off reconnecting to the phone, or when you stopped it on the phone. If the PC has to ask each time, it comes back only while your last **Allow** still counts.
- An app you have in front on the phone by then stays there.
- The phone's desktop keeps its apps open meanwhile, for a minute at most. If it can't come back, they're closed, and the window says so.
- A recording ends when the connection drops, and is saved up to there.

### Pinning Apps and Putting Them in Order

Right-click an app (or long-press it, or press the Menu key) and choose **Pin to the top** to keep it above the others. A new pin goes last. To change the order:

- **Drag** a pinned app to its new place; the others move aside. Let go away from the pinned apps, or press `Esc`, to cancel.
- **Menu:** choose **Move left** or **Move right** in the app's menu. This also works with a finger, which scrolls the page instead of dragging.
- **Keyboard:** focus a pinned app and press `Ctrl+Shift+Left` or `Ctrl+Shift+Right` (`Cmd` on a Mac).

Each phone has its own pinned apps, and their order stays across restarts.

To have the same ones everywhere, open the **More** menu (`...`) beside the search box and turn on **Pin the same apps on all phones** (off by default). The phones' pins are joined, and from then on pinning, unpinning and moving an app counts for every phone paired with this PC, one you pair later included. A phone that doesn't have an app leaves it out; install it there and it's pinned. When you turn it off, each phone keeps the pins it has now.

### Opening a Group of Apps at Once

To open the same few apps together, such as your app stores when you look for updates, make a group:

1. On the **Apps** page, open the **More** menu (`...`) beside the search box and choose **New app group…**.
2. Give it a name and click its apps, up to 10. The numbers show the order they open in.
3. Click **Save**. The group is at the top of the page, under **Groups**. One click opens its apps, each in a window of its own, one after another.

The pencil on a group, a right-click or the Menu key changes or deletes it. Each phone has its own groups. An app that's gone from the phone or turned off there is left out. If the first app can't open, the others aren't tried, and its window says why.

A `Deck` tile can open a group too, from the PC or from a phone: add a tile, choose **App group (phone apps)** and pick the group. The apps open on the PC.

### Hiding Apps from the Apps Page

To keep **Apps** short, right-click an app (or long-press it, or press the Menu key) and choose **Hide from this page**. The app stays on the phone, turned on and working; it just leaves the page, **Pinned** and **Recent** included. To get it back, open the **More** menu (`...`) beside the search box, choose **Show hidden apps**, and pick **Show on this page** from the app's menu. While they're shown, hidden apps are faded, marked **Hidden**, and in a group of their own, **Hidden**, after **All apps**. Showing them lasts until you leave the page.

The same menu has **Show turned-off apps**, on by default. They have a group of their own too, **Turned off**, at the end of the page; while hidden apps are shown, one that's both is here, and moves to **Hidden** once it's turned on. Turn it off to leave out apps turned off on the phone. A group with no apps in it doesn't show, and a search looks through both. **System apps** still lists every app, hidden and turned-off ones too.

Both are kept for each phone and stay across restarts.

To hide the same apps on every phone, turn on **Hide the same apps on all phones** in that menu (off by default). From then on, hiding an app on one phone hides it on all phones paired with this PC, and showing it again shows it on all of them. The app's menu says **Hide on all phones** and **Show on all phones** while it's on.

- **When you turn it on**, the phones' lists are joined: an app hidden on any of them is hidden on all of them.
- **When you turn it off**, nothing comes back. Each phone keeps what's hidden now, and you change each one on its own again.
- **A phone you pair later** gets the same hidden apps while it's on.
- **A phone that doesn't have the app** is left as it is. If you install the app there later, it's already hidden.
- **Copies in a work profile or a second user** count as apps of their own: hiding the main one leaves the copy on the page, and the other way round. Android numbers these profiles itself, so if a copy still shows on another phone, hide it there once too.

### Looking After Your Phone's Apps from the PC

With `Elevated`, **Apps** also does what the phone's App info screen does. This works on any Android version, including Android Go phones that can't open apps in windows. On a phone like that, a note above the apps says why they don't open, and clicking an app highlights the note.

Right-click an app (or long-press it, or press the Menu key) to see:

- **App info on the phone**: opens the app's App info screen on the phone, for anything else, such as permissions or notifications.
- **Force stop**: stops the app, for one that's stuck.
- **Clear storage**: clears everything the app keeps on the phone, its accounts, settings and files. It asks again first, since this can't be undone.
- **Turn off**: turns the app off, as Android's **Disable** does. It stays on the phone but won't run or show up until you turn it on again. It asks again first.
- **Turn on**: shown for an app that's turned off. Turned-off apps show faded in **Apps**, marked **Off**, under **Turned off**, so you can find them again.
- **Uninstall**, for apps you installed. After the first press you can turn on **Keep its data**: the app goes, but its settings and files stay on the phone, so installing it again brings it back as it was.
- **Remove**, for apps that came with the phone, which Android doesn't let you uninstall. It removes the app for you; Android keeps a copy, so you can bring it back with **Restore**. **Keep its data** works here too. It asks again first.

#### System apps

The usual list only holds apps with an icon on the phone's home screen. Click **System apps** beside the search box to see every app on the phone instead: the ones that came with it, ones without an icon, and ones you turned off or removed. Each row shows the app's package name, which search matches too, and a word for its state: **Preinstalled**, **Off**, **Removed** (restore it from its menu), or **Data kept** (uninstalled with its data kept; install it again to get it back). The full list is loaded only when you ask for it and never saved on the PC.

**App info** and **Force stop** work right away. **Clear storage**, **Turn off**, **Turn on**, **Remove**, **Restore** and uninstalling with **Keep its data** also need **Manage apps from this PC**, in `Settings › <PC>` on the phone, off by default; until then the PC says **Turn on Manage apps from this PC on the phone first.** Before clearing, turning off or removing one of Android's own apps or Google Play services, the PC warns that Android and other apps may rely on it.

Some apps are never stopped, cleared, turned off or removed from the PC, since the phone or NectarLink need them: Android itself, System UI, Settings, the phone app, the permission controller, WebView, the package installer, NectarLink, and the home screen, keyboard, SMS and phone apps you use. The PC says so if you try. Only your phone's main user's apps can be looked after, not Work or cloned ones.

To install an app, drop one or more `.apk` files on **Apps**, or click the download button beside the search box. They're sent to the phone, which asks you to confirm each install.

### Reverse Mirroring: Viewing Your PC Screen on Your Phone

You can also view (and optionally control) your PC's desktop from your phone:

1. On your phone, open **NectarLink** and tap **Control PC**, then **Screen**.
2. **Explicit PC Consent**: Because a PC screen is sensitive, reverse mirroring is **off by default** (**Share PC screen to phone** in **Settings › Screen**). If it is not already enabled for your phone, your PC asks: **Allow once** (until you stop viewing), **Allow for this device** (turns on **Share PC screen to phone** for that phone) or **Not now**. The phone says that it waits for your answer. After **Not now**, or a minute without an answer, the PC doesn't ask again for a minute, and the phone says to wait.
3. **Sharing indicator**: While a phone views the PC, the tray icon wears a mark and its menu has **Stop sharing the screen**, and the window's title bar shows **Sharing screen with `<Phone>`** with **Stop**. A notification with **Stop sharing** says when it starts. After a stop there, or once another device has the screen, the phone doesn't ask again by itself: tap **Try again** on it, or open **Screen** anew. Only a lost connection comes back by itself.
4. **Input Gating**: Viewing the PC screen from your phone is read-only unless you have also enabled **Remote mouse, keyboard and Deck** (`remote_input`) for that phone on your PC.
5. **Several screens**: The phone starts on the PC's main screen. When the PC offers its other screens, the **Screen** button moves to the next one, and a sideways swipe with three fingers on the picture goes to the next or previous screen. On Windows these are all of the PC's screens. On Linux with Wayland, they're the monitors you pick in the system's screen sharing dialog when sharing starts, and the phone starts on the first of them. Pick more than one to switch between them; with one, there's no **Screen** button. The PC remembers the choice for next time. To control the PC from the phone, also allow remote interaction there if the dialog asks (GNOME does).
6. **Slow connections**: On a slow link (mobile data through the relay), the PC lowers the video bitrate until the picture flows smoothly, and raises it again once the link recovers.
7. **Sound on phone**: The screen comes without sound unless you turn on **Sound on phone** under the picture (off by default; the phone remembers it). The PC's sound then plays on the phone the way **Play on phone** sends it, and stops when you leave the screen view or turn the switch off. If **Mute this PC while a phone plays its sound** is on in the PC's **Settings › Sound and media** (it is by default), the PC's own speakers go quiet while you listen and come back afterwards. The switch shows only for a PC with NectarLink 0.1.7 or later; with an older PC, use **Use phone as speaker** instead.
8. **Play with a controller attached to your phone**: On Windows (with ViGEmBus) and Linux, a USB-C clip-on controller or Bluetooth gamepad connected to your phone works as the PC's Xbox controller while you view the PC's screen, so you can play PC games on your phone like a handheld. In full screen, tap **Hide controls** (the crossed-out eye) to hide the sidebars and controls for a clean picture, and tap the faint handle at the top edge to bring them back; or turn on **Hide gamepad buttons when a controller is connected** under Android **Settings › Screen and control**. Without a controller, **Gamepad** in full screen lays one over the picture (see [Input and Control](input-and-control.md#gamepad-over-the-picture)).
9. **Draw with a stylus** (Windows or Linux PC): With **Remote mouse, keyboard and Deck** on, a stylus on the picture is the PC's own pen, as a pen display plugged into it: drawing apps see its pressure, its tilt, the pen hovering before it touches, the eraser end and its side buttons. A small ring under the tip shows where it lands while it hovers. Fingers keep working as before, except while the pen is near the screen (and for half a second after): then every finger is ignored, on the picture and on the buttons beside it, so a palm resting on the screen presses nothing. A tap with the pen still works on those buttons. A stroke begun on the black bars beside the picture only hovers. The pen draws on the screen being viewed; zoomed in, it draws where it is on the zoomed picture, and while you draw zoomed in, two fingers move and zoom the view instead of scrolling the PC. It works with a PC on NectarLink 0.1.7 or later; with any other PC, or a Mac, the stylus acts as a finger. The first time the pen comes near, a short hint says what it does.
   - On the phone, **Settings › Screen and control › Stylus** shows on a phone or tablet with a stylus. **Use as a pen** (on by default) makes it a finger again when off. **Side button** is **Pen button** (the PC's own pen button, right click in most apps) or **Eraser** (erases while you hold it, for a pen with no eraser end). **Pressure feel** is **Soft**, **Normal** or **Firm**: how hard you press for a full line.
   - On Windows, the pen is a Windows Ink pen, so Krita, Photoshop, Clip Studio Paint, OneNote, Whiteboard and the browser take it like a Surface pen. Windows has one pen button, the barrel button, so either side button presses it. It stays on the screen being viewed, with the PC's other monitors around it.
   - On Linux, the pen is a drawing tablet, **NectarLink Pen**, that Krita, GIMP, Inkscape, Xournal++ and the browser take through libinput. It needs access to `/dev/uinput`, as the gamepad does (see [Input and Control](input-and-control.md)).
   - Strokes keep your hand's pace: the PC plays each sample back at the moment the tablet measured it, later by just enough to even out Wi-Fi's bursts (2 ms on a steady network, up to 30 ms on a busy one), so lines don't bunch up or jump. On Android 11 and later the tablet sends every sample as it comes rather than once a frame. While you draw, and for ten seconds after, the tablet keeps its Wi-Fi out of power saving. To see how each stroke went, turn on **Detailed log** (**Settings › Connection**): every stroke logs `pen stroke played` with its samples, rate, delay and any late samples.

   **Drawing apps**
   - **Krita** on Windows listens to WinTab by default, which gives no pressure. In **Settings › Configure Krita › Tablet settings**, choose **Windows 8+ Pointer Input**.
   - **Clip Studio Paint** on Windows: in **File › Preferences › Tablet**, set the tablet service to **TabletPC**.
   - **Photoshop** takes Windows Ink as it is. If pressure doesn't come through, check that its `PSUserConfig.txt` doesn't have `UseSystemStylus 0`, which switches it to WinTab.
   - Windows doesn't let a normal app draw or click in an elevated (administrator) window, so the pen does nothing there, as with the mouse.
   - On a phone with Samsung's **Air command**, pressing the side button over the screen opens Air command. To use the button in drawing apps, turn off **Open Air command with Pen button** in the phone's S Pen settings (on some models, turn off Air command).
   - On Linux with more than one monitor, the PC spreads the pen over all of them. To keep it to the one you view, map it to that output: on niri, `input { tablet { map-to-output "eDP-1"; } }`; on KDE Plasma, **System Settings › Drawing Tablet**; elsewhere, your desktop's tablet settings. The tablet is called **NectarLink Pen**.

#### <a id="phone-as-a-monitor"></a>A phone or tablet as a second monitor

Your phone or tablet can be one more monitor for the PC, in its own shape, for a chat or a document beside your work.

1. On the phone, open **Control PC › Screen** and tap **Choose what to share**, then **Use as a new monitor**.
2. The PC asks the same as for viewing its screen, if you haven't allowed that yet. On Linux the system asks too: choose the new virtual screen there. On Hyprland it's called **NectarLink**.
3. The monitor fills the phone's screen. Drag windows onto it with the PC's mouse. In the PC's display settings you choose which side of your other monitors it's on.

Turn the phone, and the monitor turns with it. Tap the faint handle at the top edge for the controls, or go back to leave full screen. To see one of the PC's own screens again, pick it under **Choose what to share**.

- **Touch, keys and the pen** work on that monitor, with **Remote mouse, keyboard and Deck** on for the phone. Turn that on before you start: on Linux the system asks for it together with the screen. To type with a keyboard that's attached to a tablet, tap **Keyboard** first.
- **The size of things** goes by the quality button: 720p makes everything larger, 1080p or 1440p fits more and is sharper.
- **When you leave** the page, lock the phone or open another app, the monitor goes. On Linux that's at once, on Windows after 30 seconds, and its windows move to your other monitors. To keep it on Windows, turn off **Turn off the extra monitor when it isn't used** in the PC's **Settings › Screen**.
- **When the connection drops**, the phone asks for its monitor again by itself once the PC is back. On Linux your windows are on the other monitors by then. After **Allow once** the PC asks you again.
- **Battery and heat**: the phone's screen stays on, and the PC sends a video all the time something moves. 30 fps is enough for chats and documents. Use USB or good Wi-Fi, and plug the phone in if it stays for long.

What each PC does:

| PC | New monitor | Its size | Touch on it |
| :--- | :--- | :--- | :--- |
| **Windows** | With a virtual display driver, such as [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver) | The closest one the driver has, turned for upright | Yes, and the pen with pressure |
| **Linux, GNOME** (Wayland) | Yes | The phone's | Yes, the pen as a finger |
| **Linux, KDE Plasma 6.5 or later** (Wayland) | Yes | 1920 × 1080 | Yes, the pen as a finger |
| **Linux, older KDE Plasma** (Wayland) | Yes | You set it in the system's dialog | No |
| **Linux, Hyprland 0.45 or later** | Yes, called NectarLink | The phone's | Yes, the pen as a finger |
| **Sway, niri, X11, macOS** | No | | |

- **On Windows** the driver isn't part of NectarLink. Install it on the PC and choose **Extend these displays** in Windows' display settings. Without it the phone says so, and can open the driver's page on the PC. For a monitor of exactly the phone's size, add that size to the driver's list of resolutions, for example 1600 × 720. The resolution you had comes back when the phone stops.
- **On GNOME**, leave the new monitor's scale at 100%: with another one, touches land beside your finger.
- **On Hyprland** NectarLink has Hyprland make the monitor and take it away again. Hyprland's sharing dialog lists it as **NectarLink** under the screens: choose that one. Tick **Remember this choice for future requests** in the dialog (**Allow a restore token** in older versions), and it doesn't ask the next time. If you choose another screen, the phone shows nothing and lets you try again. If NectarLink is ended by force meanwhile, the monitor goes the next time NectarLink starts; `hyprctl output remove NectarLink` takes it away at once.
- **On Sway** the phone can show a monitor that you make yourself with `swaymsg create_output`. Then open **Screen** on the phone and pick it in the sharing dialog. That takes a dialog with a list, such as `wofi` or `fuzzel`: with `slurp`, where you click on a screen, there's nothing to click on. `swaymsg output HEADLESS-1 unplug`, with its own name, takes it away.

On Linux Wayland, NectarLink automatically tries the CUDA/NVENC capture path for HEVC when all active displays are on NVIDIA and GStreamer provides the required plugins (including `cudaupload` and `nvh265enc`). If the path cannot start or stops producing frames, NectarLink falls back to regular capture. No setting is required. For troubleshooting, restart NectarLink with `NECTARLINK_DISABLE_WAYLAND_NVENC=1` to skip this path.

Game Mode on Bazzite, SteamOS and other Gamescope sessions works too. There's no screen sharing dialog there: the PC shares the picture Gamescope shows, read straight from PipeWire, so it needs the same GStreamer PipeWire plugin (`gst-launch-1.0` and `pipewiresrc`) as Wayland.

In Game Mode, taps and moves from the phone go through the same virtual mouse as the touchpad, **NectarLink Virtual Input**, which needs access to `/dev/uinput`. On a PC with Steam that access usually comes with Steam. Without it, NectarLink hands them to Gamescope through its Xwayland. Gamescope's picture comes without its pointer, so the PC draws one in while the pointer moves, and hides it a few seconds after it stops, as Gamescope does. Gamescope sends a picture only when something on its screen changes. From Gamescope 3.17 NectarLink gets the first one right away; with an older one, a still screen can take a while to show.

### Seeing Another Phone or Tablet

One of your phones or tablets can show the screen of another one, and use it. Both need NectarLink with this feature, and both have to be on the same network.

1. On the device in your hand, open the other one's tab on **Home** and tap **See screen**.
2. On the other device, tap **Allow**. Android asks there too, unless Elevated took care of that in the GitHub build.
3. Its screen opens. Touch it as if you held it. **Back**, **Home**, **Recents**, **Keyboard** and **Close** are under the picture, or beside it when you hold the device sideways. Your own back gesture is Back on the other device; **Close** leaves.

It's for your own devices, so it's never quiet or automatic:

- **Someone taps Allow each time**, on the device that is shown, while it's unlocked. There's no setting that skips the question, and Elevated doesn't either.
- **The shown device says who sees it**, with **Stop**: in a notification that buzzes and comes up again after a minute and then every ten, on Home, and in Android's own sign. Where NectarLink may show over other apps, a small sign at the top and a line around the screen say so too; before Android 15, the question offers that with **Show a sign on the screen**. With that notification off or silent, the view ends.
- **Afterwards it says so too**: a notification with who saw the screen, whether they used it, and from when to when, with **Don't let it ask again**. The Timeline keeps it as **Your screen on another device**.
- **It ends when the shown device is locked** or its screen goes off, when either one leaves the network, and when you leave the picture for another app. After half an hour it ends by itself. Coming back asks again.
- **The shown device locks as it always does.** Nothing keeps it awake, and only touches on that device itself count, not yours from here. So it can end while you're helping someone: ask them to touch their screen now and then, or to choose a longer **Screen timeout** in Android's display settings before you start. To go on, tap **Ask again**, and they tap **Allow**.
- **Some screens are for the person there**: from here you can't tap or type in NectarLink itself, in Android's Settings, in an app store, or where Android installs an app or gives it a permission. You can still look, and go **Back** and **Home**. Tell them where to tap: whoever is holding the phone can do it.
- **Touchpads rest meanwhile**, whichever device they're on.
- **One device looks at a time**, and never both ways.
- After **Not now**, the next question from that device waits a minute, then five, then half an hour. **Stop** counts as a no: a minute's wait. To stop its questions altogether, turn off **Can ask to see this screen** on its page in **Settings › Your devices** on the shown device.

What you can do in the picture depends on the shown device when it asked, and stays that way until the end: with `Elevated`, several fingers, live; with `Assist`, a tap or a swipe plays once your finger lifts; with neither, you only see it. Apps that hide their screen, such as banking apps, are black. Sound stays on the shown device, and there are no screenshots or recordings. Without `Elevated`, Android captures for one device at a time: if a PC plays the shown device's sound, that stops when someone taps **Allow**, and a PC can't start it until you're done looking.

If **See screen** says the other device can't ask, turn on NectarLink's notifications there, and don't set **Your screen on another phone** to silent or turn **Who saw your screen** off: without them it couldn't say who sees the screen.

To move a pointer on a tablet you're looking at anyway, use [Touchpad](input-and-control.md#the-phone-as-a-touchpad-and-keyboard-for-a-tablet) instead.

## What the Options Do

- **Mirror quality**: **Smoother** lowers both screen mirroring and app windows to at most 1280 pixels and 4 Mbps. Reopen an app window after changing it. This reduces encoding, network and decoding work; it can help responsiveness when several apps are open. Through the relay, which may use the phone's mobile data, **Sharper** is the same as **Balanced**, and **Smoother** stays as light as it is. On a monitor below 175% scaling, **Balanced** and **Sharper** ask for more pixels than a small or medium app window has, which makes its text sharper. Through the relay they don't.
- **Frame rate** (`Settings › Screen`, default: **60**): How many pictures a second the phone sends for screen mirroring and app windows. **90** and **120** are smoother where the phone's screen refreshes that fast, and use more battery and Wi-Fi; **30** is easier on both. Over mobile data through the relay it stays at most 60.
- **Pin an app to the taskbar** (Windows): right-click an app window's taskbar button and pick **Pin to taskbar**. The pinned icon opens that app in a window, starting NectarLink first if it isn't running.
- **Pin the phone's screen to the taskbar** (Windows): while the phone's screen is open, right-click its taskbar button and pick **Pin to taskbar**. The pin has an icon of its own and the phone's name, and opens that phone's screen with one click. The phone asks as it does when you click **Mirror screen**. With several phones, pin each one's screen. If the phone isn't connected, the window says so.
- **The phone's screen in the taskbar menu**: right-click NectarLink on the taskbar (or in a Linux dock) and pick **`<Phone>`'s screen**. Up to three phones are all there; with more, it's the one whose screen you opened last.
- **Phone screen on the desktop** (**Phone screen in the app menu** on Linux): on the **Apps** page, open **More** at the top right and tick it for an icon that opens the phone's screen. Untick it to remove the icon.
- **Dark picture** (the moon button on a mirroring or app window): Swaps light and dark in the picture, for apps with no dark mode of their own, such as a white map. Colors keep their hue. It's remembered for each app and for the phone's screen.
- **Screen mirroring** (`Settings › Screen` on PC, default: **On**): Allows your PC and phone to start phone-to-PC screen mirroring and `app window` sessions.
- **Share PC screen to phone** (`Settings › Screen` on PC, default: **Off**): Allows the selected phone to view this PC's screen without the PC asking each time.
- **Remote mouse, keyboard and Deck** (`Settings › Control` on PC, default: **Off**): Allows the selected phone to send touch/mouse clicks and keystrokes to this PC (including during reverse mirroring).
- **Assist** (`Settings › Power and permissions` on Android): Opens Android Accessibility settings to enable or disable `Assist` mode. While `Assist` is off, NectarLink hides it from Android, so it shows in Android's Accessibility settings only when opened from here, unless **Keep Assist in Android's Accessibility list** is on.
- **Elevated** (`Settings › Power and permissions` on Android): Guides you through setting up or turning off `Elevated` mode.
- **Mirroring and control only while I'm near** (`Settings › <PC> › When you're away` on Android, default: **Off**): Mirroring, app windows, the phone's sound, camera and microphone, control from that PC, file browsing and quick settings need the phone near the PC. Asked while you're away, the PC says **<phone> is away from this PC. Bring it closer to mirror its screen.** If you walk away, what's running stops with **Mirroring stopped because <phone> moved away.** **Find phone** still works. When the phone can't tell whether it's near, it asks **Allow once?** first. The PC shows the setting under **Settings › Devices** as **Mirroring and control: only while near**.

## Data and Privacy

- **Live streaming only**: Video frames and audio samples are encoded in hardware, transmitted directly over your end-to-end encrypted QUIC connection, and decoded into GPU textures in memory. Nothing is recorded to disk unless you explicitly press **Save screenshot** (`Ctrl+S`) or **Record video** (`Ctrl+R`).
- **Files dragged out of the mirror**: A photo or file brought over for a drag waits in NectarLink's cache folder until it's dropped. Each one goes after an hour, the oldest go first beyond 2 GB, and all of them go when NectarLink quits or starts, or when you unpair the phone. They don't show in **Transfers** or **Timeline**. Files you dropped stay where you dropped them.
- **Screen-edge file drop**: The pill leaves the files a mirror window offers alone, both the ones brought over for a drag and the ones under **Just shared**, so one let go over it isn't sent back to the phone it came from.
- **Session log in `Timeline`**: When a mirroring session ends, `Timeline` records a single summary entry noting the device name and session duration (without storing any video or screenshots).
- **Your phone's app list**: It goes to the PC only when **Apps** asks for it. Turned-off apps are listed only for a PC that can look after them, and the PC never saves them. The PC keeps the list and the sharper icons in its cache folder until you unpair the phone. Neither side logs which apps you have or which one you managed.
- **Consent and visibility**: Phone-to-PC mirroring shows a persistent **Sharing your screen with `<PC>`** notification on your phone with a **Stop** button (and an **app is open in a window on a PC** notification with **Close all** when using `app window` streaming). Viewing the PC's screen on the phone needs a yes on the PC, which shows it for as long as it lasts.

## Limits

- **Dragging from inside a phone app**: Android doesn't show the PC a drag inside a phone app, so a long press in Google Photos or Files can't be pulled past the window's edge. Share it to NectarLink instead (it shows up under **Just shared**), or pick it in the tray.
- **`FLAG_SECURE` Protected Content**: Android apps that set the `FLAG_SECURE` window flag (such as banking apps, password managers, and DRM-protected video streaming apps like Netflix) render black inside `Standard` and `Assist` `MediaProjection` streams by Android OS design.
- **Audio Capture Rules and `REMOTE_SUBMIX`**: Standard Android 10+ `AudioPlaybackCapture` captures apps that allow playback capture (`USAGE_MEDIA`, `USAGE_GAME`). Apps that opt out of playback capture in their manifest cannot be captured at `Standard` or `Assist`. At `Elevated`, NectarLink attempts internal audio capture via `REMOTE_SUBMIX` (`UID 2000`), which works on AOSP/Pixel builds but may be blocked by custom SELinux policies on some OEM ROMs (falling back automatically to standard playback capture).
- **Recording the phone's screen while mirroring**: Android lets only one app at a time capture the screen through its screen sharing. When the mirror uses it (at `Standard` or `Assist`, and at `Elevated` on Android 13 and older unless Elevated started with root), starting a screen recorder that uses it too stops the mirror, and mirroring again stops the recording. With Elevated on Android 14 and newer, or started with root, the mirror captures the screen its own way.
- **HarmonyOS 5 and later**: The phone's screen shows on the PC, but HarmonyOS doesn't let Android apps control it, so `Assist` and `Elevated` can't be turned on. The mirror window says so and shows no controls that need them, unless you [control it through HDC](#controlling-a-harmonyos-phone-through-hdc), which is slower and taps only once you let go. HarmonyOS 4 and older work like Android.
- **H.265 on Linux**: NectarLink doesn't open your graphics card when it starts, so a laptop's second GPU can sleep until you mirror. To know whether the GPU decodes H.265, it asks a short-lived helper process once, a few seconds after its first start, and remembers the answer until your drivers or NectarLink change (and at most for 30 days). Until that first answer, mirroring uses H.264. With an NVIDIA GPU, once you mirror, it stays awake until you quit NectarLink.
- **UHID Kernel/SELinux Access**: The virtual gamepad at `Elevated` opens `/dev/uhid` as `shell` (`UID 2000`). On OEM ROMs whose SELinux policy denies `shell` access to `/dev/uhid`, NectarLink falls back automatically to standard Android `InputManager` key and motion injection.
