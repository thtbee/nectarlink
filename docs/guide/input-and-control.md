# Input and Control

NectarLink lets you control your PC from your phone and control your phone from your PC. Use your phone as a multi-touch trackpad, gyroscope air mouse, remote keyboard, voice dictation mic, presentation clicker with a laser pointer, `Deck` macro pad, or bedside `Desk clock` display. Going the other way, type on your phone from your PC keyboard without screen mirroring, toggle phone system settings from PC Home, or lock, sleep, and wake your PC remotely.

<p align="center">
  <img src="images/type-on-phone.png" alt="Typing on the phone from the PC keyboard and controlling phone settings on Home" width="760">
</p>

## What You Need

| Feature | Requirements |
| :--- | :--- |
| **Control PC from phone (Touchpad, Air mouse, Keyboard, Voice dictation, Presentation remote)** | `Standard` power level on Android. Per-phone **Remote mouse, keyboard and Deck** (`remote_input`) toggle enabled on the PC in **Settings › Control** (off by default; the PC shows a one-time consent prompt the first time your phone asks). Air mouse requires a phone gyroscope sensor; Voice dictation requires Android **Microphone** permission (`RECORD_AUDIO`). |
| **Gamepad** | The **Remote mouse, keyboard and Deck** toggle on the PC, as above. On Windows, the free [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases) driver installed on the PC (many PCs already have it from DS4Windows or similar). On Linux, access to `/dev/uinput`, which the one-command install sets up, and from 0.1.8 the `.deb` and `.rpm` too. Not on macOS yet. |
| **Type on phone from PC keyboard (without mirroring)** | `Assist` (Android Accessibility Service) or `Elevated` (Wireless Debugging) on the phone. |
| **`Deck` macro pad** | Per-phone **Remote mouse, keyboard and Deck** (`remote_input`) toggle enabled on the PC. Tiles that run custom PC shell commands also require the separate per-phone **Run Deck shell commands** (`commands`) toggle in PC **Settings › Control** (off by default). |
| **Phone controls on PC Home** | `Standard` for the volumes (media, ring, notification, alarm), Ringer mode (Ring/Vibrate), and Flashlight. **Do Not Disturb and silent mode** requires Android Notification Policy Access (**Settings › Power and permissions**). **Screen brightness** and **Automatic brightness** require Android Modify system settings. **Wi-Fi** and **Bluetooth** toggles require `Elevated` (which also grants DND and brightness permissions automatically). |
| **Lock, Sleep, and Wake-on-LAN** | **Lock, sleep and wake PC** (`pc_actions`) toggle enabled in PC **Settings › Lock, unlock and wake** (on by default). Wake-on-LAN requires a PC network adapter with Wake on LAN enabled in Windows Device Manager and BIOS/UEFI (typically Ethernet). |

## Step-by-Step Use

### 1. Controlling Your PC from Your Phone

Tap **Control PC** on the Android Home screen. The first time you open it, click **Allow** on the prompt shown on your PC (or turn on **Remote mouse, keyboard and Deck** in PC **Settings › Control**). The prompt closes after a minute; if you missed it, close **Control PC** on the phone and open it again, and it comes back within a minute. If it doesn't, close and open it once more. The pages are at the top of the phone screen: **Touchpad**, **Air mouse**, **Slides** and **Screen**, and [any you add](#making-control-pc-your-own). The keyboard, voice typing and **Gamepad** open from there too:

#### Touchpad Mode

- **Move cursor**: Drag one finger across the pad. Adjust pointer speed (`0.5x` to `2.5x`) in Android **Settings › Screen and control › Touchpad speed**.
- **Left-click**: Tap with one finger, or tap the **Left** button below the pad.
- **Right-click**: Tap with two fingers, or tap the **Right** button.
- **Middle-click**: Tap the **Middle** button.
- **Scroll**: Drag two fingers up, down, left, or right, or drag one finger on the scroll wheel strip at the pad's right edge. With TalkBack, the strip has **Scroll up** and **Scroll down** actions.
- **Zoom**: Spread or pinch two fingers.
- **Task View** and **show the desktop**: Swipe three fingers up or down.
- **Switch apps**: Swipe three fingers left or right and keep them down to go through the app switcher; lift them to open the app picked.
- **Switch virtual desktops**: Swipe four fingers left or right.
- **Search**: Tap with three fingers. **Notifications**: Tap with four fingers.

  These work as on a Windows laptop's touchpad, and on Linux with the desktop's own keys. They need the PC on the newest NectarLink; macOS doesn't take them yet.
- **Click and drag**: Double-tap and hold with one finger, then drag.
- **Zoom the PC's screen**: The small pill at the pad's top corner zooms the whole PC monitor with its magnifier, for when you're too far away to read it. Tap the magnifying glass with a plus to zoom in a step (1.5x, 2x, 3x, 4x, 6x, 8x), the one with a minus to zoom out, and the struck-through one to go back to normal size. While it's zoomed, the view follows the pointer, so move a finger on the pad to look around. This is the PC's own screen, not the zoom inside a mirror window; **Zoom** with two fingers above still zooms the app under the pointer.
  - **Windows**: the whole screen zooms smoothly around the pointer. Press `Win`+`Esc` to return to normal size. The screen also returns to normal when the phone disconnects or you turn off Remote input. If Windows doesn't let NectarLink zoom the screen directly, it steps Windows' own Magnifier instead.
  - **Linux**: on GNOME it turns on Accessibility › Zoom and sets how far it zooms; on KDE Plasma it uses the desktop's Zoom effect, which has to be on (it is by default). Other desktops don't show the pill.
  - **macOS** doesn't have the screen magnifier pill yet.

  The pill only shows when the PC can zoom. If it answers that it can't right now (KDE with its Zoom effect off, for example), the pill says **Zoom isn't available on this PC**. It works under the same **Remote input** permission as the rest of the touchpad, and zooming goes back to normal when NectarLink on the PC quits.

#### Air Mouse Mode

- Hold your thumb on the center pad and tilt your phone in the air, or turn **Keep aiming** on below the pad so you can move the pointer and click **Left** and **Right** with one hand without holding the pad. NectarLink reads your phone's gyroscope with hand-tremor filtering to move the PC cursor accurately where you point, and turns **Keep aiming** off automatically when you leave the app or lock the phone.
- Tap the pad while holding to left-click, and release the pad to park the cursor. Tap with two fingers to right-click.
- Drag two fingers on the pad to scroll, up and down or sideways, or drag the scroll wheel strip beside the pad. The cursor holds still while you scroll. (If your phone does not have a gyroscope sensor, NectarLink lets you know and suggests Touchpad mode.)

#### Keyboard and Voice Dictation

- **Remote Keyboard**: Tap **Keyboard** to open your phone's soft keyboard and type straight into the focused window on your PC. Above the keyboard sits a scrollable bar of PC modifier and special keys: **`Ctrl`**, **`Alt`**, **`Shift`**, **`Win`**, **`Esc`**, **`Tab`**, **Arrow keys**, **`Home`**, **`End`**, **`PgUp`**, **`PgDn`**, **`Del`**, **`Copy`**, and **`Paste`**. Tap a modifier key (`Ctrl`, `Alt`, `Shift`, `Win`) to latch it for the next keystroke. A line break in the typing field, as in text you paste there, presses **`Enter`** on the PC, so in many chat apps it sends the line before it.
- **Voice Dictation**: Tap or hold **Dictate** and speak. NectarLink uses your phone's speech recognizer (on-device recognition where available) to stream live partial transcripts and type the finished sentence directly into the active text field on your PC.

#### Presentation Remote and Laser Pointer

Switch to **Slides** on the phone when giving a talk or slideshow:

- Tap **Next slide** or **Previous** to step through slides. While Slides is open on your phone and the PC is connected, your phone's physical **Volume Up** and **Volume Down** buttons also advance or go back a slide without looking at the screen.
- Tap **Start show** (`F5`), **End show** (`Esc`), or **Black screen** (`B`) to control PowerPoint, Google Slides, Keynote Web, or PDF presenters.
- **Hold for laser pointer**: Press and hold the laser button to project a bright, accent-colored laser dot overlay onto your PC monitor that follows how you tilt your phone (via gyroscope) or drag your finger. On GNOME with Wayland the dot needs NectarLink running through X11 (see [Known Limitations](known-limitations.md#on-linux)).

#### Screen Mode

With **Share PC screen to phone** and **Remote mouse, keyboard and Deck** on for this phone, **Screen** shows your PC's screen on the phone and controls it:

- Drag on the touchpad below the picture to move the cursor. Tap to click, and use two fingers to right-click or scroll.
- In full screen, pick **Touch** to tap where you want to click, or **Mouse** to use a pointer: drag anywhere to move it, tap to click, hold then drag to select, and use two fingers to scroll, zoom the picture or right-click. **Left click** and **Right click** are beside the picture in Mouse mode. The **Touchpad** tab has Windows' three- and four-finger gestures.
- A double tap on the picture is a double click on the PC, zoomed in or not. The full-screen button makes the picture bigger, and pinching zooms it in and back out.
- The buttons stay out of the way: on most phones they sit beside the picture. Where there's no room, tap the small handle at the top edge to show them. In full screen, tap **Hide controls** (the crossed-out eye) to hide the sidebars and other controls altogether, and tap the faint handle at the top edge to bring them back.
- A USB-C or Bluetooth game controller attached to your phone (such as a Backbone, Razer Kishi, Redragon, DualShock or Xbox controller) also works here as your PC's Xbox controller, so you can watch and play PC games on your phone like a handheld. Turn on **Hide gamepad buttons when a controller is connected** under Android **Settings › Screen and control** to hide the full-screen sidebars automatically as soon as you use the controller.
- **Gamepad** (on the left side in full screen, or in **⋮** if you changed the sides) lays the [Gamepad](#gamepad-over-the-picture) over the picture, to play on the phone.
- **Keyboard** opens a box above the phone's keyboard. What you type goes to the PC as you type it, **Send** presses Enter, and the key beside it deletes. In full screen, closing the phone's keyboard closes the box too.
- **Use as a new monitor**, under **Choose what to share**, makes the phone or tablet one more monitor of the PC instead. See [A phone or tablet as a second monitor](mirroring.md#phone-as-a-monitor).
- **Choose what to share** (on a Windows PC) opens a picker with a preview of each screen. Its **Applications** tab lists the PC's open app windows: pick one and the phone shows only that app, view-only and without sound. If an app closes while you watch, the phone asks you to pick again.
- The quality button sets the resolution (480p, 720p, 1080p or 1440p) and frame rate (15, 30 or 60 fps, plus 90 fps on compatible displays). Change the defaults under **Settings › Screen and control** on the phone. The PC can override either setting under **Settings › Screen › This PC's screen on your phones**.
- 1440p and 90 fps are experimental limits. A smaller source stays at its own size. The PC, network and phone can all limit the frame rate. If playback stutters, try 1080p at 60 fps.
- On a Windows PC with more than one screen, **Screen** goes to the next one. You can also swipe sideways on the picture with three fingers: left for the next screen, right for the one before. Let go before a quarter of the way to stay where you are. A small bar at the top of the picture shows one shape per screen, with the one on show lit.
- On Windows, User Account Control prompts, the Ctrl+Alt+Del screen and the lock screen run on Windows' secure desktop, which an app running as your user cannot view or control. While one is up, the phone holds the last picture and says why, and how to answer it there the next time; once you answer or unlock it on the PC, the picture and control come back on their own. You can let a phone [answer administrator prompts](#administrator-prompts) itself. Windows also blocks a normal app from clicking or typing into an elevated (administrator) window until focus moves to a normal window. A program running as administrator can also hold the focus without showing a window, often once every other window is closed. NectarLink takes the focus back from it within a second or two. If the pointer still doesn't move, open any window on the PC.

#### <a id="administrator-prompts"></a>Answering administrator prompts from the phone

Windows' "Do you want to allow this app to make changes?" can show on your phone, so you can answer it while you're away from the PC. It's off until you turn it on.

**To turn it on**, at the PC:

1. Open **Settings › Control** and turn on **Remote mouse, keyboard and Deck** for the phone, then **Answer administrator prompts from the phone**.
2. Windows asks for permission. Then the PC shows a six-digit code on a screen of its own.
3. Open NectarLink on the phone, tap **Enter code** and type it. If USB debugging or Wireless debugging is on there, turn it off first. You can turn it back on afterwards.

**To answer a prompt**: while you control the PC or watch its screen and Windows asks, the prompt opens on the phone. Look at what's asking: two fingers zoom the picture. Then tap **Yes** or **No** below it. **Yes** asks for your fingerprint, for this one prompt. **No** doesn't. **Stop** leaves the prompt to the PC.

- It needs Android 11 or later with a fingerprint that Android counts as strong (a face isn't enough), and NectarLink on the PC in Program Files.
- It's only for prompts with **Yes** and **No**. One that wants a password, a PIN or Windows Hello still has to be answered at the PC, and so do the lock screen and Ctrl+Alt+Del.
- The phone also sees the PC's screen behind the prompt, even if you don't share the screen with it.
- After you add a fingerprint to the phone, turn the switch off and on again: the phone can't say Yes with the old key any more.
- It doesn't work over Bluetooth alone.
- When you unpair the phone, Windows asks for permission to take this away too. If you say no, **Settings › Control** keeps offering to remove it.

#### Making Control PC your own

Tap the **pencil** at the top to change the page you're on. Until you do, every page stays as it came.

- **Add a button**: pick one of the usual ones (**Refresh**, **Screenshot**, **Close window**), search by plain words or keys, put a **combination** together, or let it **type a text** (a line break in it presses `Enter`, so many chat apps send each line), press a button of your `Deck`, or do **several steps**. The same button does the right thing on Windows, Linux and a Mac: **Close window** is `Alt+F4` on Windows and `Command+W` on a Mac. On Linux, **Search**, **Notifications** and the next or previous desktop go by what GNOME or KDE Plasma has for them, and **Screenshot** is `Print Screen`. KDE Plasma has no keys for its notifications: give **Super+N** to them there to use that button.
- **Tap a button** for **Earlier**, **Later**, **Change** and **Remove**, or drag it. **Change** has its name, its width, and how it's pressed: **Once**, **While held** or **Stays on**. Everything saves as you go. **Undo** takes back the last change.
- **Tap the pad** for its speed, the scroll strip, what one finger moves (the pointer, the page or the arrow keys), every gesture, the phone's volume buttons and vibration.
- **⋮** has the **pages**: order, hide or add up to ten. Ready ones are **Video**, **TV**, **Drawing** and **Game with keys**, and **My page** starts nearly empty. **Reset** takes a page, or everything, back to how it came.
- On **Screen**, the pencil changes the bar under the picture, and in full screen both sides. Standard buttons you take out of the bar wait in its **⋮**.

The arrows, **Backspace**, **Del**, **Page up**, **Page down**, scrolling, zooming and the volume repeat while you hold their button.

The pages are the same for every PC, and each PC opens on the page you last used there. A few things always stay: **Back**, the pencil, one page, the way out of full screen, and one **Left click** on a page that moves the pointer.

A button the PC can't do is faint and says why. Keys that really stay down, for drawing and games, need NectarLink 0.1.8 or later on the PC. On an older one **While held** repeats the key and **Stays on** presses it once. Mouse buttons stay down on every PC, except **Left click** and **Right click** on **Screen**, which click where the pointer is on the picture.

**Restart** and **Shut down** always ask first. Texts are kept on this phone as you write them, so don't put a password there. **Export settings** takes your pages along to your next phone, without Deck buttons, which belong to one PC. Buttons that type or do several steps come turned off there: tap one, see what it does, and turn it on. Android's own backup and phone-to-phone transfer leave the pages out.

#### Gamepad

Tap the controller button at the top of **Control PC** and pick **Gamepad** to use your phone as a game controller, or **Gamepad over the PC's screen** to [see the game behind it](#gamepad-over-the-picture). The phone turns sideways and the PC gets an Xbox controller that games see like a real one.

- Two sticks, a d-pad, **A B X Y**, the bumpers and triggers, **Back**, **Home** and **Start**. Put your thumbs on the sticks and your index fingers on top.
- A stick starts wherever your thumb lands on its side of the screen, and stays with that thumb until it lifts. Tap it twice, quickly and without moving, and hold to click it in.
- Slide your thumb across **A B X Y** to go from one to the next without lifting it. Between two of them it holds both, so you can keep running with **X** and jump with **A**.
- The pad is filled while it plays and only outlines while it can't, such as when the PC is offline. It goes on by itself when the PC is back.
- **Options**: tap the PC's name at the top for the pad's **Size**, **Vibration**, **Press triggers partway** (off by default: slide a finger down on **LT** or **RT** to press harder), **Rumble**, **Hide controls** and **Leave**.
- <a id="customize-the-gamepad"></a>**Move the buttons around**: **Customize** in the options. Drag a part to its place. Tap it to make it smaller or larger, or to hide it; hidden parts stay there as outlines, to bring back. **Reset** puts everything back, and **Undo** takes that back. **Done** saves. **A B X Y** move together. Meanwhile nothing is pressed on the PC and nothing rumbles, and the controller stays plugged in, so a running game doesn't pause. The Gamepad and the pad over the PC's picture each have their own arrangement, and both go into **Export settings**. On another screen the parts keep their distance to the edges. A part can't go under the bar at the top or onto the middle of another.
- **Back** asks for a second press within 2 seconds while you play, so a swipe from the side doesn't end the game. **Leave** in the options leaves at once.
- The Gamepad follows the phone's rotation lock. With a controller attached to the phone, it turns the way the phone is held.
- **Physical controllers**: plug in a USB-C clip-on controller (Backbone, Razer Kishi, Redragon) or pair a Bluetooth controller (Xbox, DualShock, DualSense) to your phone and its sticks, analog triggers, d-pad, face buttons, shoulders, **Back/Select**, **Start** and **Home/Guide** drive the PC's virtual Xbox controller directly without moving focus on the phone. A few controllers send Android's own **Back** instead of Select. From Android 13 the phone can't tell that press from its own Back: the first one goes to the game, and pressing **Back** again within 2 seconds leaves the Gamepad or the PC's screen. Unplugging a controller releases every button right away.
- **Hide on-screen controls**: tap the name at the top, then **Hide controls**, to clear the screen for immersion, and tap the faint handle at the top edge to bring them back. With a physical controller connected, turn on **Hide gamepad buttons when a controller is connected** there or in **Settings › Screen and control** to hide the on-screen buttons automatically once you start playing with the controller.
- Several phones can each be a controller at once, up to four.
- **Rumble**: when a game makes the controller vibrate, the phone does too, or the controller attached to it if that has motors of its own. It follows the game's strength where the phone's motor can. Turn **Rumble** off in the options to stop it; **Vibration** there is only the click under the buttons. It needs NectarLink 0.1.9 or later on the phone and the PC, and on Linux read access to `/dev/uinput`, which the install sets up.
- If you put the phone down or it loses the connection, the PC lets go of every button within a second.
- The Gamepad needs Wi-Fi or a USB cable. Over Bluetooth alone it doesn't work, and says so.

##### Gamepad over the picture

To see the game on the phone and play it there, tap the controller button at the top of **Control PC** and pick **Gamepad over the PC's screen**. In full screen, **Gamepad** does the same. The same pad then lies over the PC's picture, see-through, with a bar at the top:

- **Mouse** takes the pad away, and the whole picture moves the PC's pointer: drag to move it, tap to click. The bar gets **Right click** and **Esc**. **Gamepad** brings the pad back.
- **Keyboard** opens the phone's keyboard. Close it to go back to what was there.
- **⋮** has the Gamepad's options, and **Visibility**: how solid the pad is (**Faint**, **Medium** or **Strong**).

The controller stays plugged in while you use the mouse or the keyboard, with every button let go, so the game doesn't pause for a lost controller. **Back** and **Start** lie beside the bar (on small phones under it) and **Home** at the bottom, away from the middle of the game.

**Leave** in the options, or **Back** twice, returns to plain full screen. Held upright, a phone has no room for the pad: it goes away and comes back when you turn the phone sideways. It isn't there for a Mac, or for a single app window or the PC's webcam. Full screen always opens without the pad.

On Windows, if the PC doesn't have ViGEmBus yet, the Gamepad says so: tap **Open download on `<PC>`**, install it on the PC, then tap **Try again**.

### 2. Typing on Your Phone from Your PC Keyboard (Without Mirroring)

When your phone is sitting on a stand next to your monitor and you just want to type a quick message or search on the phone using your physical PC keyboard without opening a screen-mirroring window:

1. On PC **Home**, click **Type on phone** (or open the `Command Palette` with `Ctrl+Alt+Space` and select **Type on phone with PC keyboard**).
2. While the **Type on phone** card is active on your PC, every keystroke you type (including letters, numbers, Unicode text, **Arrow keys**, **Backspace**, **Enter**, and `Ctrl+V` clipboard paste) goes straight into the focused text field on your phone.
3. Your phone displays a top banner (**Typing from `<PC>`**) with a one-tap **Stop typing** button, and pressing **Escape** on your PC ends keyboard capture immediately.

A PC you paired with 0.1.8 or newer can type there only once you've tapped **Always allow this PC** on the phone, or while it mirrors the phone's screen. Until then the PC says so. On the phone, turn off **Settings › `<PC>` › Ask before sharing my screen**, which is the same as **Always allow this PC**, or mirror the screen first ([more](mirroring.md#when-the-phone-asks-first)).

To send a message with Enter, turn on **Enter sends messages** in PC **Settings › Screen**. The first time you press Enter beside an app's Send button in a mirroring or app window, NectarLink asks once whether it should. Enter then presses the app's Send button, even in apps whose own Enter makes a new line, and **Shift+Enter** or **Ctrl+Enter** makes a new line. It works the same in mirroring and app windows and with the mouse over the screen edge, and needs `Assist` on the phone. Without `Assist`, Enter stays Enter, and the mirroring or app window says what to turn on. `Assist` finds the Send button by its name in the app, so in an app where it can't find one, Enter types a new line as before.

With `Assist` running on the phone (including with **Assist only while a PC uses the phone**), NectarLink hides the phone's on-screen keyboard while you type from the PC (through **Type on phone**, screen mirroring, or the mouse over the screen edge) so more of the screen stays visible. The keyboard comes back as soon as you stop typing, close mirroring, leave the phone's screen, disconnect, or after 30 seconds without keys from the PC. With the PC's mouse over on the phone it's hidden from the start, so clicking a text field doesn't move the page, and it comes back when the mouse leaves or hasn't been used for 2 minutes. Turn off **Hide the phone's keyboard while typing from your PC** in Android **Settings › Screen and control** if you prefer to keep it showing.

#### Your PC's mouse on the phone, over the screen edge (Windows)

With the phone on a stand beside your monitor, on Windows (or [a Mac](#from-a-mac)), the PC's mouse can go over the edge of the screen onto it, like a second screen, with a pointer of the phone's own.

1. Turn on Elevated on the phone (Settings › Power and permissions on the phone).
2. On the PC, open **Settings › Control** and click **Arrange…** next to **Beside this PC** on the phone's card. **Around your monitors** shows your monitors as they're arranged: drag the phone to the edge it sits at ([more about that page](#around-your-monitors)). The edge lights up for a moment.
3. Push the mouse past that edge of the screen. Use **Edge delay** on the same card to set how long you push against the edge before it moves over, from **Instant** (a deliberate move into the edge, at any angle) up to **2.0 s** (default: **0.2 s**). The corners stay with the PC, so you can still reach a maximized window's X, and if you move away before the phone's pointer shows, the mouse stays on the PC. The phone shows a pointer where it came in, and the mouse and keyboard work there: click, scroll (with the wheel or a laptop's touchpad, or turn on **Drag with left button to scroll** to hold the left button and drag like a finger swipe), type, Ctrl+C, Ctrl+X, Ctrl+A, and Ctrl+V types what's on the PC's clipboard. Esc is Back, the Windows key is Home, and a mouse's back button is Back. **Page Up** and **Page Down** move what's under the pointer by about a page, or to the next one in apps like Instagram Reels and YouTube Shorts; hold the key to keep going.
4. Move the pointer back past the phone's edge facing the PC to return. The PC's cursor comes back on its own edge, at the same height. From a phone above the PC that's its bottom edge, and the cursor comes back as far across. **Ctrl+Alt+Esc** brings the mouse back from anywhere, and it comes back by itself if the phone disconnects.

<a id="around-your-monitors"></a>**Around your monitors.** Several devices can be around your monitors at once, phones and other PCs, each at one edge of one monitor. The mouse is on one of them at a time.

- Drag a device to an edge, or click it (or press **Space** on it) and then an edge. For a device that has a place already, click it, then **Move**, and then the edge. Drop it on an edge that has a device and the two swap. **Take away** leaves it without a place.
- Only edges with no other monitor against them can have a device. Where two monitors touch, the mouse goes across to the other monitor, so there's nothing to push against. If a monitor covers less than half of an edge, the rest of it can be used.
- Windows 11 can move the cursor over to the next monitor when it's stuck at an edge (**Ease cursor movement between displays** in Windows' display settings). On the part of an edge where the mouse crosses to a device, it stays at the edge instead, so it can go over. Everywhere else Windows' setting works as before.
- **Where the mouse crosses** is the **Whole edge**, or only its **Top**, **Middle** or **Bottom** (**Left**, **Middle** or **Right** above and below a monitor). For any other part, drag the two round ends along the edge, or move them with the arrow keys. How long the top, middle or bottom part is, **Zone height** or **Zone width**, is on the device's card, with **Edge delay** and the rest.
- To keep a monitor out of this, a small one in your PC's case for example, click it and turn on **Leave out**. No device can be at its edges then, and the mouse still moves onto it as always.
- With only one monitor connected, as on a laptop by itself, a device you put at an edge is on that side with any monitors you connect later, at the outermost one. With several connected, it stays with the monitor you put it at.
- Unplug that monitor and its device waits. It comes back when the monitor does, and never moves to another edge by itself. A monitor plugged into another port can count as a new one: then put the device there again.
- A phone or PC you had beside this PC before 0.1.8 stays at the outermost monitor on that side.

**At the top edge** the PC keeps what's up there. Over a maximized window, or anything else that reaches the top, the mouse goes over only when you keep pushing for about 0.3 s (or your **Edge delay**, if that's longer; **Instant** goes straight over), so throwing it up to a browser tab, a menu or the title bar leaves it on the PC. The ends of the edge, where a window's buttons are, never cross. Where a taskbar hides at the top, it takes about 0.7 s, so the taskbar comes out first. After a click or a drag up there, move away from the edge before you push. The bottom edge works the same: over the taskbar the mouse goes over only when you keep pushing, or at once with **Instant**. In a remote desktop session or a virtual machine, Windows may not say how hard you push against the edge: there the mouse stays on the PC over a maximized window. Cross over the desktop, or use the **Mouse to the phone and back** shortcut.

With **Ask before sharing my screen** on for this PC on the phone (as it is for a PC paired since 0.1.8, until you tap **Always allow this PC**), the mouse goes over only while the phone's screen is mirrored; otherwise a notification on the PC says so.

**Shortcuts.** In **Settings › Shortcuts and rules** you can give these keys of your own, for the keyboard or a Stream Deck. They're empty until you do, and they work while the mouse is on the phone too:

- **Mouse to the phone and back** takes the mouse straight to the device it was on last, from anywhere on the PC. Press it again and it's back where it was. If that device can't take it right now, NectarLink says so and the mouse stays.
- **Beside this PC: left**, **Beside this PC: right** and **Beside this PC: top** turn every device on that side of a monitor off, or on again, so the mouse stays on the PC when you'd rather it did. The edge lights up for a moment when it's turned on. With no device there, the only one you have beside the PC moves to that side.
- **Keep the mouse on this PC** brings the mouse back if it's away and keeps it here: no edge sends it over until you press it again. A notification says which it is now, and the switch of the same name on the device's card in **Settings › Control** shows it too. It stays that way after a restart. Another PC's mouse can still come over to this one.
- **Lock phone** locks the phone, and the mouse comes back to the PC if it was there. This one works on Linux too, and without a phone beside the PC: it locks the phone the app shows. It needs `Assist` (Android 9 or newer) or Elevated on the phone, and **Screen mirroring** on for this PC. A phone with an older NectarLink takes it only while the mouse is on it or its screen is mirrored.

NectarLink never asks for your phone's PIN and can't unlock it. Android's own **Extend Unlock** (**Smart Lock** on some phones) can keep the phone unlocked while it's near your PC.

While it's on the phone, Android's pointer acceleration is off on Android 16 and newer (it's given back after), and on Android 15 the phone evens it out itself, so the PC can follow the pointer. Android 14 and older speed the pointer up with fast moves, and Android 13 and older can't tell the PC where it is, so there the mouse comes back only once the pointer can't be anywhere but the edge facing the PC: if it doesn't come back at once, push a little more.

While the mouse is on the phone, the PC's cursor is out of sight, so only the phone's pointer shows. It's held still in the middle of the screen it left, so Windows never stops a move at the edge, and when you return it shows again at the edge you came back from, at the same height. To keep it showing in the middle instead, turn off **Hide the PC pointer while it's on the phone** on the phone's card in **Settings › Control**. Only NectarLink's own small window under the held cursor hides it, so it shows again whatever happens: the mouse coming back, the phone disconnecting, the lock screen or Ctrl+Alt+Del, or NectarLink closing or crashing.

While a mouse button is held, or the move comes from a pen or touch screen, the mouse stays on the PC, so dragging a window or a selection to that edge doesn't take it over.

**Share files on the way over.** Drag files or folders from any window to the edge facing the phone and drop them there. They go to the phone, the mouse goes over onto it where you dropped, and once they arrive the phone opens its Share sheet, so you can pick the chat or app to send them to. They're saved in Downloads as well. If Android doesn't let the Share sheet open by itself, tap **Share** on the notification for the files. It works while the phone is connected, and not over a fullscreen app. With the phone above the PC, drop them where the desktop reaches the top edge: a maximized window, or any other up there, keeps what you drop on it. A phone on 0.1.6 or older saves the files without opening the Share sheet.

#### One mouse and keyboard for two PCs, over the screen edge

The same works between two paired PCs, with no phone needed: your mouse goes over the edge of the screen onto the other PC, and the keyboard types there.

1. On the PC whose mouse and keyboard you'll use (Windows, or [a Mac](#from-a-mac)), open **Settings › Control**, click **Arrange…** on the other PC's card and drag it to the edge it sits at.
2. Push the mouse past that edge. The first time, the other PC asks whether to allow it; you can also turn on **Remote mouse, keyboard and Deck** (**Remote mouse and keyboard** on a Mac) for this PC in its **Settings › Control**.
3. The mouse moves, clicks, drags and scrolls on the other PC. Shift+arrows, Ctrl+C and other shortcuts, Alt+F4 and the function keys work, and the Windows key on its own opens Start there. A mouse's back button is Alt+Left.
4. Move the mouse back past the other PC's edge facing this one to return, or press **Ctrl+Alt+Esc** (**Control+Option+Esc** on a Mac).

**You type in the other PC's keyboard language.** Its own layout says what each key types, so accents, AltGr and input methods (Chinese, Japanese, Korean) work as they do there. To switch the language, press what that PC uses for it (Alt+Shift, Ctrl+Shift or Win+Space), or click it in its taskbar. Caps Lock follows the keyboard you type on, and goes back to how it was on that PC when the mouse leaves. The number pad types digits when Num Lock is on there. Shortcuts go by their letter. This needs NectarLink 0.1.8 or later on both PCs, and a PC on Windows or Linux at the other end. A Mac, or an older NectarLink, gets the text your keys type with this PC's layout instead.

With several monitors on the other PC, the mouse reaches all of them. It comes in on the outermost monitor at that height and goes from one to the next as they're arranged in that PC's display settings, about as fast on each whatever its scaling. It comes back only where no other monitor is further out at that height. Plug in, remove or rearrange a monitor meanwhile, and the mouse goes on from the nearest one. Only the other PC needs NectarLink 0.1.8 or later for this. In Steam's Game Mode the mouse stays on the main screen. On Linux with Wayland it goes over to GNOME and KDE Plasma, which ask on that PC first, and [not to other desktops](known-limitations.md#on-linux).

The other PC can be on Windows, Linux or a Mac. On a Mac, allow NectarLink to use the mouse and keyboard the first time (NectarLink notifies you with a button to open the right settings, or click **Allow…** under **Settings › Control**; [where it is on your macOS](#allow-it-on-a-mac)). Both PCs can send their mouse to each other, and there's one pointer for both: whichever mouse is in your hand moves it. With the laptop's touchpad you go over to the PC, pick up the PC's own mouse, go on from where the pointer is, and push it past the edge to be back on the laptop. For that, put each on the other's edge, and have NectarLink 0.1.9 or later on both; a Linux PC takes the mouse but doesn't send its own. With an older version, the mouse that went over has to come back first, and a notification says so. While a third PC's mouse is there, yours stays where it is. This PC's cursor is out of sight while the mouse is over there, as with a phone. Keys are sent as they're pressed, not held, so it's for working across two PCs rather than for games.

When the connection stalls, keys that would arrive more than 2 seconds late aren't typed any more, on a PC or a phone, so a word or an Enter doesn't land in whatever you're doing by then. For keys held up on the way, the other device needs NectarLink 0.1.9 or later.

<a id="from-a-mac"></a>**From a Mac.** A Mac's mouse and keyboard can go over to a Windows or Linux PC, another Mac or a phone the same way. This is new and not tried on many Macs yet.

- macOS has to [let NectarLink use the mouse and keyboard](#allow-it-on-a-mac). **Around your monitors** shows a button for it.
- Command is Ctrl there, Control is the Windows key and Option is Alt, so Command+C copies on a PC too. If you'd rather have them where a PC's keyboard has them, pick **As on a PC** under **Keys on that PC** on its card: then Control is Ctrl, Option is the Windows key and Command is Alt, the right one AltGr. It counts from the next time the mouse goes over. Command+Tab goes through the PC's windows as Alt+Tab does there: keep Command down and press Tab again to go on (with Shift to go back), and let go to pick one. With **As on a Mac**, Control+Tab is Task View, and Control on its own opens Start. On another Mac each key is itself. On a phone, Option types its characters as on the Mac. An accent you type as a key of its own (Option+E, then E) doesn't reach the letter on a phone, a Mac or an older NectarLink.
- **Control+Option+Esc** brings the mouse back from anywhere. The Mac also takes its mouse and keyboard back by itself if NectarLink hangs or closes, the connection drops, the permission is taken away, the display it left from is unplugged, or the Mac locks or sleeps.
- While the mouse is away, the Mac's cursor waits at the right edge of the screen, with only its tip showing, and it's back where you come back. macOS has no safe way for an app in the background to hide it, so NectarLink doesn't: if anything goes wrong, the cursor is still there, and moving the mouse brings it out. Where another display is on the right, it stays where you left. To have it stay there always, turn off **Hide this PC's pointer while it's on that PC**. Gestures with three or more fingers still work on the Mac.
- While a password field is active on the Mac, macOS gives the keys to nobody else, **Control+Option+Esc** included. So the mouse stays on the Mac then, or comes back to it, and a notification says why when you push it against the edge. **Secure Keyboard Entry** in Terminal does the same for as long as it's on.
- The menu bar and the Dock get their push first, as the taskbar does on Windows.
- If the mouse stands still on a Windows PC, the window in front there may belong to a program that [runs as administrator](#administrator-windows).
- macOS doesn't recognise NectarLink after an update yet, so you may have to allow it again each time.

<a id="allow-it-on-a-mac"></a>**Where a Mac allows it.** Apple renamed this permission twice. It's in **System Settings › Privacy & Security**:

| macOS | Where | What to do |
| :--- | :--- | :--- |
| 26 and older | **Accessibility** | Turn on NectarLink. |
| 27.0 to 27.2 | **Device Control and Data Access** | Turn on NectarLink. |
| 27.3 and newer | **System & App Protection Override** | Click **+**, choose NectarLink, then **Override System Protections** (Apple's help calls it **Bypass System Protections**), and confirm each warning. With **Choose Apps** instead, the mouse and keyboard may not work, even though macOS shows NectarLink as allowed. The list still called **Accessibility** is for screen readers and similar apps. |

If you allowed NectarLink before you updated macOS, it stays allowed.

**If the pointer stutters,** it's mostly the Wi-Fi of the PC the mouse is on. A Mac's Wi-Fi can pause for a moment about twice a second. From NectarLink 0.1.8 on both PCs, the pointer catches up smoothly after such a pause instead of jumping. A network cable avoids the pauses.

**Which key is which on a Mac.** With a Mac beside the PC, its card in **Settings › Control** has **Keys on that Mac**:

| Choice | Ctrl | Win | Alt |
| :--- | :--- | :--- | :--- |
| **As on Windows** (default) | Command | Control | Option |
| **As on a Mac** | Control | Option | Command |
| **Your own** | your pick | your pick | your pick |

**As on Windows** keeps shortcuts where your fingers know them, so Ctrl+C copies on the Mac too. **As on a Mac** puts the keys where they are on a Mac's keyboard. The left and right keys are the same, except that where your keyboard language has AltGr, it still types its characters. The choice is kept for each Mac and counts from the next key you press; the Mac needs no particular version. The Windows key on its own opens Spotlight only while it's Control. Ctrl+Alt+Esc brings the mouse back with every choice.

#### The phone as a touchpad and keyboard for a tablet

A paired tablet (or another phone) with Elevated shows **Touchpad** on its card on the phone's Home. The page moves a pointer on the tablet, clicks and scrolls, and its **Keyboard** button types there. It sends no picture and doesn't ask each time: it's for a tablet you're looking at. The tablet asks the first time; **Let it control this device** on the phone's page in its **Settings › Your devices** turns it off again. On NectarLink's own screens there it moves the pointer but doesn't click or type, and its click doesn't answer NectarLink's questions.

The pointer crosses the tablet's screen about as fast as it crosses a PC's. Both speed settings count: **Touchpad speed** on the phone, and the tablet's own pointer speed in its Android settings.

### 3. `Deck`: Customizable Macro Pad and PC Audio Controller

`Deck` turns your phone into pages of buttons for your PC, with its volume and sound output:

1. **Using `Deck` on your phone**: Tap **Deck** on the Android Home screen.
   - The header gives you a live **PC master volume slider**, a **Mute** button, and an **Output device switcher** showing which speaker or headset is active on your PC.
   - Swipe left or right between pages of action tiles, or tap **Full screen** to fill your phone in portrait or landscape with haptic feedback on every press.
   - Live tiles update in real time to show whether PC media is **Playing** or **Paused**, the current speaker volume percentage, and whether your PC microphone is **Muted** or **Live**.
2. **Customizing `Deck` on your PC**: Click **Deck** in the left navigation bar on your PC. A click on a tile runs it, as on the phone (**Restart**, **Shut down** and **Touchpad** open for editing instead). The pencil, or a right-click, edits a tile, and dragging moves it.
   - Drag and drop tiles to reorder them, add new pages, and customize each tile's label, icon, and color. Volume and playback updates continue while you drag.
   - Give a tile your own picture: in its editor, click **Choose…** next to **Picture** and pick an image (PNG, JPEG, BMP, GIF or WebP, up to 20 MB). NectarLink crops it to a square and makes it small, and the phone shows it instead of the icon. **Remove** brings the icon back.
   - Choose from built-in tile types: **Play / Pause**, **Previous**, **Next**, **Volume up**, **Volume down**, **Mute audio**, **Mute microphone**, **Lock PC**, **Turn the screens off**, **Show desktop**, **Switch window**, **Screenshot**, **Zoom in**, **Zoom out** and **Magnifier off** (the PC's screen magnifier, as on the touchpad; not on Mac), **Keyboard shortcut** (press the keys to record them), **Open website**, **Type text**, **Launch application** (`.exe` or `.lnk`), **Run shell command**, **App group (phone apps)** (opens a [group of the phone's apps](mirroring.md#opening-a-group-of-apps-at-once) in windows on the PC), **Restart PC** or **Shut down PC**.
   - **Touchpad (on the phone)** is for a quick move or click without leaving `Deck`: the tile opens a small touchpad over it, with the gestures of [Control PC's touchpad](#touchpad-mode), the scroll strip and **Left**, **Middle** and **Right** buttons. The **X**, or Back, returns to the same `Deck` page. It uses the **Touchpad speed** you set and the same permission as the rest of `Deck`, and says so when the PC is away or doesn't allow control. With TalkBack, activating the pad clicks, a long press right-clicks, and its actions move the pointer a step at a time. It opens in **Desk clock** too. Phones with NectarLink older than 0.1.8 don't show the tile, and it isn't on Mac, where Deck has no touchpad yet.
   - **Macro (several actions)** runs up to 16 of those actions in a row, with a wait of up to 10 seconds after each (30 in all). Add steps, set what each one does, and move them up or down. A step that fails is skipped and the rest still run.
   - **On / off (two actions in turn)** runs one action to turn something on and another to turn it off, in turn with each press, like turning monitors off and on or an idle inhibitor. The tile on the phone stays lit while it's on, and the PC remembers which are on after a restart. Each side is one of the plain actions above; a side with a shell command needs **Run Deck shell commands** too.
   - **Restart PC** and **Shut down PC** ask on the phone before they do it, and apps with unsaved work can still stop them. They aren't on Mac yet, and they can't be macro steps.
   - **Shell command tiles are off until you allow them**: Tiles that execute custom PC shell commands, and macros with a shell command step, are blocked unless you also turn on **Run Deck shell commands** (`commands`, off by default) for that phone in PC **Settings › Control**.

### Now playing on the phone

When anything plays on your PCs or on the phone, the phone's Home shows **Now playing**: every player, a page each to swipe through, with play and pause, previous and next, and the position where the app allows seeking. **Plays on** opens **Where it plays**: for a PC's player, that PC's outputs, each with its own volume, or **This phone** (the PC's sound streamed to the phone); for the phone's own, **This phone**, Android's own switcher for headphones, Bluetooth and casting (Android 10 and later), or a PC that plays the phone's sound (it needs Screen mirroring on for this phone in the PC's **Settings › Screen**). Both move all of that device's sound, not one app's. The phone's own players need notification access, as for showing them on the PC.

Tap the **Now playing** chevron to fold the card down to one row. To hide it completely, turn off **Show Now playing on Home** under **Settings › Appearance**. Both controls leave playback running.

With **Volume buttons control your PC** on in the phone's Settings, the phone's volume buttons change a playing PC's volume, unless something plays on the phone itself or the phone is that PC's speaker: then they change how loud the phone is. On Windows they press the PC's own volume keys, so Windows shows its volume pop-up as it would for a key on the PC. The volume slider on the phone sets the level without the pop-up. On Linux and macOS both set the level.

What plays on your PCs also shows in the phone's notifications and media controls. To keep it out of them, turn off **Show PC media in notifications** under **Settings › Sound and media**. **Now playing** in the app and the home-screen widgets keep working. The volume buttons work through that notification's media controls, so with it off, **Volume buttons control your PC** turns off too and can't be changed. Your choice for the volume buttons comes back when you turn the notification on again.

### The PC's Wi-Fi and Bluetooth on the phone

On a Windows or Linux PC that has them, the PC's card on the phone's Home and the bar at the top of **Deck** show whether its Wi-Fi and Bluetooth are on, and tapping one switches it. Turning the PC's Wi-Fi off asks first: if the phone reaches the PC over Wi-Fi, the two lose the connection until Wi-Fi is back on at the PC. It needs **Lock, sleep and wake PC** (PC **Settings › Lock, unlock and wake**) or **Remote mouse, keyboard and Deck** (PC **Settings › Control**) on for that phone, like the PC's volume. On Linux, NetworkManager and BlueZ decide whether your user may switch them.

### The PC's brightness on the phone

**System and power** on the phone's Home has a **Brightness** slider for a Windows or Linux PC. It starts where the PC's screen is and follows changes made on the PC. With several screens, each has its own slider.

- **A laptop's own screen** works on Windows and Linux.
- **External monitors** work on Windows when the monitor takes DDC/CI, which some have as a setting in their own menu, and the cable or dock passes it on. Two monitors that mirror each other have no slider. On Linux they need the `ddcci` kernel driver.
- **On a Mac** it isn't there: macOS has no public way for apps to set the brightness.

A PC with no screen it can set shows no slider, and neither does one with an older NectarLink. It needs **Lock, sleep and wake PC** on for that phone (PC **Settings › Lock, unlock and wake**). If you picked what **System and power** shows yourself, tick **Brightness** under **Choose what it shows**.

### Now playing on the PC

The PC's Home shows what plays on the phone and on this PC, with **Phone** and **PC** to switch between them. When several players run on this PC, such as Spotify and a video player, their names sit in a row under the header: click one to control it. The card stays on that player until it closes or another player starts playing, which it then follows. To keep these buttons in one order, pick **A to Z** or **Custom** for **Player order** in **Settings › Sound and media**; with **Custom**, drag a button to where you want it.

With two or more players, the list button on the card shows them all under the one you're controlling: click one to control it, or use its play button. Click the button again for one player at a time. The tray flyout's card works the same way and remembers the same choice.

For a calmer card that keeps the app's colors instead of the artwork's, turn on **Plain Now playing** in **Settings › Sound and media**.

To have one thing play at a time, turn on **Play one at a time** in **Settings › Sound and media**: pressing Play in NectarLink then pauses whatever else plays on the PC and your phones.

### 4. Phone Controls on PC Home

The **Phone controls** section on your PC's Home screen lets you check and toggle your phone's hardware and sound settings from your desk:

- **Media volume**: Drag the slider to change your phone's media playback volume.
- **Ring, notification and alarm volume**: Drag their sliders under **Sound and display**. Notification volume waits while the ringer is on **Vibrate** or **Silent**, as it does on the phone, and on many phones it moves together with the ring volume. While the ringer is silent, changing the ring volume needs Do Not Disturb access on the phone.
- **Ringer mode**: Switch between **Ring**, **Vibrate**, and **Silent**.
- **Do Not Disturb**: Turn Do Not Disturb on or off.
- **Flashlight**: Turn your phone's rear flashlight on or off.
- **Screen brightness**: Drag the slider to adjust your phone's display brightness.
- **Automatic brightness**: Turn it on or off. It needs the same permission as the brightness.
- **Wi-Fi and Bluetooth** (available at `Elevated`): Toggle your phone's Wi-Fi or Bluetooth radios. Turning Wi-Fi off from the PC asks for confirmation first so you do not accidentally drop a Wi-Fi connection.
- **Location**: Turn your phone's location (GPS) on or off. It shows while `Elevated` runs on the phone through Wireless debugging, USB, Shizuku or root.

### 5. Desk clock on Android

Put your phone on a stand or charger and tap **Desk clock** under **Control** on Home. It opens with the PC asleep or off too, as a bedside clock.

- **At rest** it shows only the time, as big as the screen allows, the date, one line with the phone's battery and the PC, and what the PC plays. Nothing to press, unless you keep a [to-do list](#to-do-list) there. The time follows your phone's 12 or 24 hour setting.
- **Swipe between pages** when your PC is connected: the clock is the first page, followed by **Deck** and **Remote** (Touchpad, Air mouse, and Slides), with small page dots along the top edge and day or night brightness carried across them. **Back** from any page returns to the clock. Full-screen flows that lock orientation or own the display (**Screen** mirror and **Gamepad**) still open over the clock and return to it on Back.
- **Tap anywhere** on the clock to bring up one tray from the bottom: the song with its controls and the PC's volume, then **Remote**, **Deck** (both jump straight to that page) and **Lock PC** or **Unlock PC**, then **Night**, **Tasks**, **Customize** and **Exit**. It slips away 6 seconds after your last touch. In landscape the song and its controls are on the left and the actions on the right. With the PC asleep, the tray offers **Wake** instead of the player.
- **Lock PC / Unlock PC** follows whether the PC is locked: **Lock PC** while it's unlocked (held until it fills so a stray tap on a bedside clock can't lock your PC; a tap just says **Hold to lock**, and TalkBack locks at once), **Unlock PC** while it's locked when unlocking with this phone is set up and turned on (using the same checks and fingerprint prompt as Unlock PC in the app), and hidden when the PC is offline or doesn't support it.
- **Night** takes the screen as dim as it goes, dims the time and hides seconds and album art. Turn it on from the tray, or leave **Dim in the dark** on (the default) to follow the light sensor.
- **Burn-in:** everything lit on the screen moves together a little once a minute, so no pixel shows the same thing all night.
- **Customize** sets the background (Black, Graphite or Accent), the clock's font (Theme follows your theme: Figtree in Bloom, Instrument Serif in Graphite), **Wide** or **Stacked** digits (hours above minutes, in portrait), what to show (date, battery, PC media, seconds), the **To-do list**, **Go back to the clock after** (Off by default, or 45 s, 90 s, or 3 min untouched on Deck or Remote, pausing while a drag, keyboard, dictation, air mouse, laser, or dialog is active), and **Charging limits**.
- On a charger the screen stays on; on battery it stays on for 10 minutes after your last touch, and not at all once the battery is at its lower limit.

#### To-do list

Keep a few short tasks beside the time. Tap the clock, then **Tasks**, and write one down (or start from **Customize › To-do list**). The list then shows under the clock, or beside it with the phone sideways. With nothing on it, the clock looks as it always did.

- **On the clock:** tap a task's circle to tick it, and its text to change or delete it. A ticked task stays put for a moment, so a second tap lands where you meant it, then moves below the others. As many tasks as fit are shown, up to four, then **+3 more**, which opens the whole list.
- **In Tasks:** add, change, tick and delete (with **Undo**), drag a task by its handle to sort, and **Clear done**. TalkBack has **Move up** and **Move down** for each task instead of the handle.
- **At night** the list dims with the clock and can't be ticked by a stray touch: the first tap brings up the tray, as everywhere on the clock. **Customize › To-do list** can hide it at night instead.
- **Customize** also has **Show on the clock**, and **Clear done tasks each day**, which takes ticked ones off early in the morning (off by default).

**Reminders:** give a task a time with **In 30 min**, **Today…** or **Tomorrow…** under its text. When it's due, the phone makes one short sound and vibrates; with **Ring until stopped** on for that task, it rings like an alarm until you answer it, for up to 10 minutes. Answer with **Done**, **Snooze 10 min** or **Stop** on the notification or, while Desk clock is open, on the pill under the time. A reminder that doesn't ring goes away with a tap on its words.

- The time is what the clock on the wall shows: 14:30 stays 14:30 when you travel or change the phone's clock.
- Reminders come with NectarLink closed, and are set again after a restart (once you unlock the phone) or an update. One that came due while the phone was off shows once, without ringing.
- The first time you set a time, Android asks for notifications, and for **Alarms & reminders** so they come to the minute. Without the second, a reminder can come up to an hour late while the phone sleeps, and **Tasks** says so. The Google Play build never asks for it: its reminders are on time while NectarLink runs in the background and the phone is awake or charging.
- Do Not Disturb decides as it does for other apps: a ringing task counts as an alarm, a plain one as a notification. Change either one's sound in Android's notification settings for NectarLink (**Task reminders**, **Task reminders that ring**).
- On the lock screen, what the task says follows Android's setting for sensitive notifications, and the full-screen alarm only says **Task reminder** until you unlock.

It's one list for the phone, whichever PC's clock you open. It's kept only on the phone, in NectarLink's private storage: never sent to a PC, never in a report, and left out of Android's backups. Delete it in **Settings › Storage and privacy › Desk clock tasks**; **Clear everything** takes it too.

#### Charging limits

Older phones can't stop charging at 80% by themselves, and Android doesn't let an app stop charging (that takes root or the phone maker's own tools). NectarLink reminds you instead. Turn on **Battery limit alerts** in **Settings › Battery and background** or in Desk clock's **Customize**. They're off until you do.

- **Unplug alert** (70 to 95%, 80% by default): once the phone reaches it on a charger, **Unplug your phone** with **Snooze 15 min** and **Dismiss**. It comes once, not again while the phone holds there, and again only after you unplug or it drops 5% below. Snooze reminds you once more after 15 minutes if it's still plugged in.
- **Plug in alert** (10 to 30%, 20% by default): once the phone gets down to it off the charger, **Plug in your phone**. It comes again after you charge or it climbs 10% past it.
- **Silent at night** (on by default): no sound from 22:00 to 07:00, or while Desk clock is dimmed for the night. The alert still shows.
- **Also alert on your PC** (on by default): the phone sends its limits, and your PCs alert at the same levels instead of their own, with a toast and a pill on the phone's card on Home.
- With Desk clock open, the alert shows there as a pill under the time instead of a notification: **Unplug** in your theme's color, **Plug in** in amber, and 10% or less in red. Tap it to put it away.

The alerts come while NectarLink runs on the phone. To turn off their sound only, use Android's notification settings for NectarLink (**Battery limits**).

### 6. Lock, Sleep, Find My Device, and Wake-on-LAN

- **Find my device (both ways)**: Click **Find phone** on PC Home to ring your phone at full volume on the alarm audio stream, even if the phone is on silent or Do Not Disturb. With Do Not Disturb set to total silence, Android mutes alarms, so the phone only vibrates. Tap **Ring PC** on your phone (or on the **PC at a glance** or **Quick actions** home-screen widget) to play an alert chime on your PC. To change either sound, use **Ring sound**: in the phone's **Settings › Sound and media**, and in the PC's **Settings › Sound and media**.
- **Lock, Sleep or Hibernate PC**: Tap **Lock PC** or **Sleep** on your phone (or **Power** on the **PC at a glance** or **Quick actions** home-screen widget) to lock your Windows session or put the PC to sleep when you walk away. You can also give those widgets **Lock**, **Sleep** or **Screen off** as buttons of their own ([Home screen widgets](settings.md#home-screen-widgets)). **Hibernate** shows next to them when the PC can hibernate: on Windows only while hibernation is turned on (`powercfg /h on`), and on Linux when logind says it can (swap and resume set up). **Restart** and **Shut down**, in the app and under **Power** on those widgets, ask first, on Windows and Linux. If Windows doesn't lock (for example when a policy turns locking off), the phone says it went wrong instead of saying the PC is locked.
- **Screen off**: Turns the PC's screens off and leaves everything running and unlocked; move the mouse or press a key to turn them back on. Pick it in **System and power › Choose what it shows** on the phone. It's on Windows (except PCs that sleep the Modern Standby way, where turning the screen off sleeps the PC), on a Mac, and on Linux with X11, GNOME, KDE Plasma (Wayland) or niri.
- **Wake PC (Wake-on-LAN)**: When your PC is asleep or powered off, tap **Wake** on your phone (or on the **PC at a glance** home-screen widget).
  - On the local network, your phone sends Wake-on-LAN UDP packets to every MAC and broadcast address stored for your PC during prior connections.
  - If you have another NectarLink device online on your home LAN while you are on mobile data (**Connect over mobile data**), NectarLink can also relay the wake request through your online home device.
  - Check **Settings › Lock, unlock and wake › Wake from your phone** on your PC to verify whether your Windows network adapter has Wake on LAN enabled in Device Manager.
  - A PC that was shut down starts at its sign-in screen. NectarLink runs in your account, so the phone can connect only once you've signed in on the PC, with its password or PIN: nothing of NectarLink runs before that, and unlocking with the phone doesn't work for the first sign-in after a restart. The phone can't tell a PC waiting there from one that's off, so after about a minute it says the PC may be waiting for sign-in and lists what to check if it didn't wake.

#### Unlock the PC with the phone (Windows)

When the PC is locked, pick **Unlock with phone** on the lock screen and touch the fingerprint sensor on your phone. Off by default.

1. On the phone, in **Settings**, turn on **Unlock this PC with your fingerprint** under that PC. It needs Android 11 or newer with a fingerprint (or another strong biometric) set up.
2. On the PC, in **Settings › Lock, unlock and wake**, turn on **Unlock this PC with the phone** for that phone. Windows asks for an administrator once: this adds NectarLink's sign-in option to the lock screen. It needs NectarLink in a folder that only administrators can change, since Windows loads the sign-in option from there. Its default folder in Program Files always is one, and so is a folder you chose whose updates don't ask for an administrator. Elsewhere the switch stays off and says so; reinstall NectarLink without changing **Installs in** (your settings and pairings stay). In a copy that is installed [only for you](getting-started.md#only-for-me), **Install for everyone…** beside the switch does it.
3. Enter your Microsoft account password or local Windows account password and press **Set up**. Windows Hello PINs and passwordless accounts aren't supported. The phone asks you to confirm with your fingerprint.

You can also start from the phone while the PC is locked: tap **Unlock PC** on the PC's card on the phone's Home, or **Power** on the **PC at a glance** widget and then **Unlock PC**, or the small **Unlock PC** widget, which unlocks in one tap. With more than one PC, the widget's first tap asks which PC it's for. The PC brings up the same fingerprint prompt, without picking NectarLink on the lock screen first.

Each unlock asks for your fingerprint on the phone, which names the PC, and the account too once the phone is unlocked. It works while you're signed in and the PC is locked, not for the first sign-in after a restart, and only with the phone connected directly (the same network or USB), never through a relay. Your normal password and PIN keep working.

Each Windows account sets this up for itself, and turning it off in one leaves it on in the others. The sign-in option goes from Windows with the last account that turns it off, after asking for an administrator. Where several accounts used NectarLink before 0.1.9, it may stay until you uninstall NectarLink; the lock screen doesn't show it.

If **Unlock PC** doesn't bring up the prompt, the phone says why: unlocking is off on one side, the phone isn't on the PC's network, the PC isn't locked, the PC needs your password once (after a restart, when nobody has signed in with it since NectarLink started, or when you locked the PC within about 30 seconds of signing in), the account on the PC isn't set up for this phone, or an unlock is already on its way. If it says the PC isn't ready, restart NectarLink on the PC. A PC still on 0.1.6 only says to lock it and use the same network.

The lock screen's **Unlock with phone** only asks the NectarLink it was installed with, running as the account that is signed in. If it says NectarLink isn't running for this account, start NectarLink and lock the PC again. If it says NectarLink is running under another account, quit it and start it normally from your own account, not with **Run as administrator**. If it says something other than the installed NectarLink answered, use your password and restart NectarLink. Each time it can't reach NectarLink, the tile writes which check failed to the Windows Application event log (source "NectarLink Unlock"), without names or passwords.

How it's kept: the PC stores your password encrypted, and the key to it lives only on the phone, inside its secure hardware, where it needs your fingerprint for every use. A new fingerprint on the phone, turning the switch off on either side, or unpairing ends it; change your Windows password and you set it up again. Five failed tries in 15 minutes pause it for 15 minutes: **Cancel** on the phone, too many wrong fingers, or a prompt nobody answered. A prompt the phone closed by itself doesn't count.

### 7. Run adb Commands on Your Phone from the PC

If you use Android's `adb`, a page in the PC app runs commands on the phone you've picked, one at a time or a list of them in order, so you don't have to look up its serial or its address. Off by default.

1. Turn on **adb commands** in **Settings › Connection** on the PC. **adb** appears in the sidebar.
2. Pick the phone at the top, if you have more than one. The line under it says whether `adb` reaches it, by USB or by Wi-Fi, or what's missing: `adb` isn't on this PC, debugging is off, or the phone hasn't allowed this PC. When `adb` doesn't reach the phone, it also says whether NectarLink itself is connected, with a button for each one that's missing.
3. Type what comes after `adb`, such as `shell getprop ro.product.model`, `logcat`, `install C:\Downloads\app.apk` or `pull /sdcard/DCIM/photo.jpg`, and press **Enter** or **Run**. The output shows as it comes, with the exit code at the end. **Stop** ends the command and everything it started.
4. **Save…** keeps a command under a name, to run with one click. The up arrow brings back what you ran since NectarLink started; that isn't kept.

**A list of commands.** **New list…** takes several commands, one on each line, and saves them under a name. They run one after another, each once the one before it has ended with exit code 0, and stop at the first that fails. The output names each command before what it prints, and the line above it says which one runs, such as *Command 2 of 5*. A command that never ends by itself, such as `logcat`, keeps the ones after it waiting: use `logcat -d`. After `root` and others that end the connection for a moment, the next command waits up to 20 seconds for the phone. The pencil beside a saved command changes it, or makes a list of it. Don't put your phone's PIN in one: saved commands are plain text in NectarLink's settings file.

**File names.** Android's shared storage (`/sdcard`) takes no `" * : < > ? \ |` in names. Before a `push` there, NectarLink looks at the names on the PC and shows the ones the phone may not take, before anything is copied. **Copy anyway** goes on all the same. Rename the files on the PC to be sure. A rule has nobody to ask, so it copies, and `adb` stops at the first name that's refused.

**While it runs.** The page says how long a command has been running, and how long it took once it ends. For `install`, `install-multiple`, `push` and `pull` a bar shows how much has been copied and how fast, and for an install when the phone goes on to install it. These numbers are what has really arrived: NectarLink asks the phone for them about once a second, or looks at the files on the PC for a pull. When the phone doesn't say, there's no bar, and neither for `push --sync`, `pull -a`, `install --fastdeploy`, `install-multi-package` or a push of more than 1,000 files and folders.

**Leaving the page.** The command goes on, also with the window closed to the tray, and **adb** in the sidebar has a small dot while one runs on any phone. If NectarLink's window isn't the one in front when a command you started on the page ends, a notification says which one it was (only its first word, such as `install`) and how long it took. Quitting NectarLink stops it, and asks first.

**Reading the output.** The buttons above the output pause it (the command goes on, and what it prints waits), show only the lines with a text in them, copy what's shown, and save it to a file. A file saved while a command runs also gets everything it still prints, up to 1 GB, whatever the filter: the page itself keeps only the end.

**The right phone.** Before each command, NectarLink asks its own app on the phone, through `adb`, which phone it is, and runs nothing unless it's the one you picked. The phone signs its answer with its own key, so a device that only claims to be it is passed by. The phone needs NectarLink 0.1.8 or newer, and has to have been unlocked once since it started. The PC needs `adb` 1.0.40 or newer.

**Without a cable**, turn on **Wireless debugging** in the phone's **Developer options** and pair it with this PC once: click **Connect adb** on the page, tap **Pair device with pairing code** on the phone, and type the code on the PC. If NectarLink can't find the phone, type the address it shows too; the one under the code is for pairing, and the one at the top of **Wireless debugging** for connecting. After that NectarLink finds the phone by itself on the same network. It never turns debugging on, and pairs `adb` only when you type the code.

**Connect adb** also tries port 5555, where phones listen that have `adb` over the network turned on the older way (`adb tcpip 5555`, or a switch in some systems' Developer options). Those ask on the phone whether to allow this PC. That connection isn't encrypted, so use it only on a network you trust. When a connection over Wi-Fi drops, NectarLink connects to the same address again, before the next command too, until you quit it. With a cable and Wi-Fi at once, choose **USB** or **Wi-Fi** at the top of the page.

**What's typed.** Everything after `shell` goes to the phone's shell exactly as you typed it, quotes and spaces too. For the other commands, put a path with spaces in `"` quotes. No command prompt or shell on the PC reads it, so `~`, `*` and `%NAME%` on the PC's side stay as they are: type the whole path. A file pulled without a place goes to your Downloads folder.

**What it doesn't run.** Commands that would reach another device or change `adb` itself: `-s`, `-H` and the other options before the command, `connect`, `disconnect`, `pair`, `tcpip`, `usb`, `kill-server`, `start-server` and `keygen`, `forward --remove-all`, and any port NectarLink's own cable connection uses. There's no terminal either: `shell` needs a command after it.

**With a shortcut.** In **Settings › Shortcuts and rules**, each saved command or list can have keys of its own, on Windows and Linux. They work from any app, and run it on the phone NectarLink shows, or the only one that's connected. A notification says when it's done or why it didn't run. If a file name needs your answer first, click the notification. On Linux with Wayland, each has a switch, and your desktop keeps the keys.

**In a rule.** In **Settings › Shortcuts and rules**, a rule of your own can run a saved command on the phone it happens on: when it connects, for example. It keeps running with the page closed, until it ends or you press **Stop** on the page.

## What the Options Do

- **Remote mouse, keyboard and Deck** (**Remote mouse and keyboard** on macOS) (`Settings › Control` on PC, default: **Off**): Allows the selected phone or PC to control the PC's mouse and keyboard (plus presentation remote and standard `Deck` tiles on Windows and Linux). A device with this on can do anything you can do at the PC with a mouse and keyboard, opening a terminal and typing commands too, so turn it on only for devices you trust.
- **Run Deck shell commands** (`Settings › Control` on PC, default: **Off**): Allows the selected phone to trigger `Deck` tiles that execute custom shell commands on the PC. It guards against a wrong press; it doesn't limit a device that may use the mouse and keyboard.
- **Phone controls** (`Settings › Control` on PC, default: **On**): Allows the PC to view and change the phone's volumes, ringer, DND, flashlight, brightness, Wi-Fi, and Bluetooth.
- **Lock, sleep and wake PC** (`Settings › Lock, unlock and wake` on PC, default: **On**): Allows the selected phone to lock or sleep the PC, set the [brightness of its screens](#the-pcs-brightness-on-the-phone) and learn its MAC address for Wake-on-LAN.
- **Beside this PC** (`Settings › Control` on PC, Windows and macOS, default: **Off**): **Arrange…** opens [Around your monitors](#around-your-monitors), where you drag each device to the edge of the monitor it sits at, for the mouse to go over that edge onto it.
- **Where the mouse crosses** (on **Around your monitors**, default: **Whole edge**) and **Zone height** (`Settings › Control` on PC, on the device's card): Which part of the edge (**Whole edge**, **Top**, **Middle**, **Bottom**, or a part you drag) and how much of it (15% to 75%) sends the mouse over, saved per device. Along a top or bottom edge it's **Left**, **Middle** or **Right**, and **Zone width**. The corners of the screen never do. Changing the setting briefly highlights the zone on that edge.
- **Edge delay** (`Settings › Control` on PC, on the card of the device beside it, default: **0.2 s**): How long you push against the edge before the mouse moves over, from **Instant** (0 s, requiring a deliberate move into the edge or brief push) up to **2.0 s**, saved per device. At the top and bottom edges, a little longer over a maximized window or the taskbar, except with **Instant**. Where a taskbar hides, it's always about 0.7 s.
- **Drag with left button to scroll** (`Settings › Control` on PC, on the card of the phone beside it, default: **Off**): While the mouse is on the phone's real screen, holding the left button and dragging injects a finger swipe so you can scroll lists and pages instead of mouse-dragging. Short clicks still click normally. Saved per phone.
- **Hide the PC pointer while it's on the phone** (`Settings › Control` on PC, on the card of the device beside it, Windows and macOS, default: **On**): Keeps the PC's cursor out of sight while the mouse is on the phone or the other PC, until it comes back at the edge. On a Mac it waits at the right edge of the screen instead, with only its tip showing.
- **Keep the mouse on this PC** (`Settings › Control` on PC, on the card of the device beside it, Windows and macOS, default: **Off**): No edge sends the mouse over, to any device, until you turn it off again. On Windows it can have a shortcut in **Settings › Shortcuts and rules**.
- **Touchpad speed** (`Settings › Screen and control` on Android, default: `1.0x`): Adjusts pointer sensitivity from `0.5x` to `2.5x`.
- **Hide gamepad buttons when a controller is connected** (`Settings › Screen and control` on Android, default: **Off**): Automatically hides the on-screen Gamepad buttons and full-screen PC screen sidebars while you play with a physical game controller attached to the phone.
- **Show PC media in notifications** (`Settings › Sound and media` on Android, default: **On**): Shows what plays on your PCs in the phone's notifications and media controls. Off also turns off **Volume buttons control your PC**.
- **Hide the phone's keyboard while typing from your PC** (`Settings › Screen and control` on Android, default: **On**, on vivo and iQOO phones **Off**, because only the first letter you type arrives there while the keyboard is hidden): Uses `Assist` to keep Android's on-screen keyboard hidden while a PC is typing on the phone's screen or has its mouse over on it, restoring it as soon as typing stops, mirroring ends, the mouse leaves, the connection drops, or after 30 seconds without typing (2 minutes with the mouse there).

## Data and Privacy

- **Consent before remote input**: Incoming mouse, keyboard, and `Deck` input from a phone is **off by default** on the PC and prompts for your approval the first time a paired phone requests control. Once allowed, the phone can do anything you can do at the PC. Custom shell command tiles have their own toggle (**Run Deck shell commands**) in PC Settings, so one can't be pressed by accident.
- **Visible banner when typing on phone**: Whenever your PC keyboard is typing into your phone via **Type on phone**, your phone shows an active banner (**Typing from `<PC>`**) with a one-tap **Stop typing** button.
- **adb commands**: They run only when someone at the PC runs them, or from a rule made there. A phone, another PC, the Deck, AI agents, the local API and the command line can't run, save or turn them on, and a settings file never brings any. The output stays in memory, the last 2,000 lines and at most 256 KB of it, and is gone when you quit; only **Save output to a file…** writes it to the disk. Neither the commands nor their output are logged or go into a problem report. A device you let use this PC's mouse and keyboard can use this page too, like everything else on the PC.
- **Voice dictation**: Voice typing uses Android's system `SpeechRecognizer` (preferring on-device recognition when installed on your phone) and sends only the recognized text strings over your encrypted QUIC connection to the PC.

## Limits

- <a id="administrator-windows"></a>**Windows of programs that run as administrator**: While one is in front, Windows takes only the PC's own mouse and keyboard, and drops what a phone or another PC sends through NectarLink. A notification on the PC says so. Click another window with the PC's own mouse to go on, or start that program without administrator rights. Screenshot tools that cover the whole screen, such as Snipaste, do this too when they're set to run as administrator. The mouse of a PC or Mac still goes back over the edge, and **Ctrl+Alt+Esc** (**Control+Option+Esc** on a Mac) brings it back.
- **Gamepad on macOS**: a Mac only lets an app add a game controller with permission Apple grants, so the Gamepad isn't there on a Mac yet.

- **The mouse over the screen edge** starts from Windows or a Mac for now, not from Linux, and needs Elevated on the phone. On Android 14 and older, the phone's pointer still speeds up with fast moves, so it can take a little more push at the edge to come back.
- **Wake-on-LAN Hardware Requirements**: Waking a sleeping or powered-off PC over the network requires Wake-on-LAN to be enabled in your PC's BIOS/UEFI and in your network adapter's Windows Device Manager properties (**Power Management › Allow this device to wake the computer**). Most desktop Ethernet adapters support waking from both sleep (`S3`) and shutdown (`S5`), whereas many laptop Wi-Fi cards only support waking from low-power standby (`S0ix`) or sleep, not full shutdown.
- **Wi-Fi and Bluetooth Toggles on Android 10+**: Starting in Android 10, regular apps cannot toggle Wi-Fi or Bluetooth directly. Those two toggles on PC Home require the `Elevated` power level on your phone.
