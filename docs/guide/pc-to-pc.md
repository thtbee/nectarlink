# Two PCs Together

NectarLink isn't only for a phone and a PC. Two PCs, Windows, Mac or Linux in any mix, pair with each other the same way and work together with no phone involved.

## Pairing two PCs

1. On both PCs, open **Settings › Devices › Pair a new device** and choose **Pair nearby**.
2. Each PC shows up on the other's pairing screen. Pick it on one of them.
3. Check that both show the same 6 digits, then click **Codes match** on both.

The PCs need to be on the same network. It's the same as pairing a phone by code: see [Method 2](getting-started.md#method-2-6-digit-nearby-code-no-camera-needed).

## What two PCs do

The other PC gets its own page on Home, with its connection and battery:

| Action | What it does |
| :--- | :--- |
| **See its screen** | Shows the other PC's screen in a window here. See [The other PC's screen](#the-other-pcs-screen). |
| **Send files** | Sends files, or a folder with the folder button beside it. While the other PC is offline they wait and go when it's back. You can also drop files on the window. |
| **Send clipboard** | Sends what you copied. With **Sync clipboard** on in **Settings › Clipboard**, copies go both ways by themselves. |
| **Open a link** | Opens a web link, map link or street address in the other PC's browser. The copied one is filled in. |
| **Ring PC** | Plays a sound on the other PC so you can find it. **Stop ringing** turns it off. |

Other ways to send to it:

- **Send to** in File Explorer's right-click menu, and the right-click menus of file managers on Linux, list your paired PCs along with your phones.
- **The Shelf** sends to the device you pick next to its search box, so pick the other PC there and what you send goes to that PC. Until you pick one, it sends to the device open on Home while it's connected.
- **One mouse and keyboard.** From Windows or a Mac, your mouse can go over the screen edge onto a Windows, Linux or Mac PC and type there. See [One mouse and keyboard for two PCs](input-and-control.md#one-mouse-and-keyboard-for-two-pcs-over-the-screen-edge).

## The other PC's screen

**See its screen** on the other PC's page opens a window with what's on it. You look at it; its mouse and keyboard stay with that PC.

1. The first time, the other PC asks: **Allow once** (until you close the window), **Allow for this device** (turns on **Share this PC's screen** for your PC there) or **Not now**. Your window waits for the answer. After a no, or when nobody answers, you can ask again a minute later.
2. The bar above the picture has a number for each of the other PC's monitors when there are several, the same numbers as in Windows' display settings, and the name of the one you see, its sound, a screenshot, full screen and **More** with recording. The sound is off until you turn it on.
3. In full screen (**F11**), rest the pointer at the top edge and the bar comes down. **Esc** leaves full screen.

While you look, the other PC shows it: a notification with **Stop sharing**, a mark on its tray icon with **Stop sharing the screen** in the menu, and **Sharing screen with** your PC in its window's title bar, with **Stop**.

- **Which PCs.** A PC on Windows or Linux can show its screen; a Mac can look at another PC's screen, but doesn't show its own yet. Both need NectarLink 0.1.8 or later.
- **On Linux** with Wayland, the system also asks which monitors to share, and those are the ones you can pick. It remembers them: after adding a monitor there, click **Ask again** at **Choose the shared screens again** in that PC's **Settings › Screen**. With X11 all monitors show as one picture.
- **Its lock screen and permission prompts** (User Account Control) can't be shown. The last picture stays, dimmed, until someone unlocks or answers there.
- **One way at a time.** While one PC looks at the other, the other can't look back.
- **Picture quality** follows **Mirror quality** and **Frame rate** in your **Settings › Screen**. A picture wider than 2560 pixels is made smaller on the way, so small text on a 4K monitor is a little softer. [As a monitor](#as-a-monitor) it isn't.

### As a monitor

A spare laptop can be one more monitor for your PC. On the laptop, open **See its screen** for that PC and pick **Use as a monitor** under **More**. The picture fills the laptop's screen, and every pixel is sent as it is. You use that PC's own mouse and keyboard: move the mouse onto the new monitor as onto any other.

- **On Linux** with GNOME or KDE Plasma (Wayland), the system's sharing dialog opens on that PC. Choose the new virtual screen there. GNOME makes it as large as the laptop's screen. In KDE Plasma you set the size yourself, where your version lets you. The screen goes when you stop.
- **On Windows** it shows one of the monitors Windows has. Pick the one you want by its number in the bar, before or after. For a monitor of its own you need a virtual display driver, such as [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver), which isn't part of NectarLink. In Windows' display settings, choose **Extend these displays**.
- **The next time**, **See its screen** opens as a monitor again, in full screen where it was. **Esc** makes it a window, and **Use as a monitor** turns it off.
- **When that PC is locked**, the monitor goes black until it's unlocked. On Linux that works with the lock screens of GNOME and KDE Plasma; with others, such as swaylock or i3lock, it can stay as it was.
- **When the connection is lost**, because you closed the laptop, a PC went to sleep or restarted, or the Wi-Fi dropped, the monitor waits and comes back by itself. It waits for up to an hour of the laptop being on, and at most a day; **Cancel** ends it. Choose **Allow for this device** on the other PC for that. With **Allow once** it only comes back by itself within 2 minutes, and not if that PC was locked or asleep since; otherwise **Try again** asks there. A PC on Linux gives you those 2 minutes only with GNOME or KDE Plasma, and its monitor comes back by itself only if you chose the new virtual screen in the system's dialog, not one of its real monitors.
- **When another device looks at that PC**, such as a phone in **Control PC** or with **Play on phone**, the monitor waits. Both PCs say so, and it comes back by itself 10 to 20 seconds after the other one is done. With **Allow once**, only within the 2 minutes. **Stop sharing** on that PC ends it for every PC that waits, also one that is off or away right now: it comes back only when someone opens it there.
- **When you stop it** on either PC, it doesn't come back by itself. While it waits for a lost connection, the other PC has nothing to stop. If you don't want it back, turn off **Share this PC's screen** for the laptop there. After **Allow once** that switch is already off: lock the PC, or let the 2 minutes pass.
- **When the monitor you chose isn't there**, because its driver is off or its cable is out, the laptop says so and waits for it. It never shows another one by itself. You can pick another one there. If it goes away while you use it, the laptop waits for it too with **Allow for this device**; after **Allow once** the view ends then, and **Try again** asks there.
- **A virtual monitor on Windows goes while nobody looks at it**, so the mouse and windows don't end up on it. 30 seconds after the laptop stops, Windows turns it off, as with **Disconnect this display** in its display settings, and moves its windows to the others. When the laptop asks for it again, it's back at its old place and size. Your other monitors stay as they are.
  - That PC does neither while it's locked: the monitor goes, or comes back, once it's unlocked. It also stays on while another device looks at that PC, and while a game has the whole screen.
  - It stays if it's your main display, if it shows the same as another monitor, or if it's between two others, which would have to move together.
  - If you close NectarLink in between, the monitor stays off until NectarLink runs again and the laptop asks for it. Uninstalling NectarLink turns it on again. You can also choose **Extend desktop to this display** for it in Windows' display settings; then it stays until a laptop has shown it again.
  - To keep it always, turn off **Turn off the extra monitor when it isn't used** in that PC's **Settings › Screen**.
- **Sharp text.** Give the virtual monitor a resolution close to the laptop's own screen. 1920 × 1080 looks soft on a MacBook with a Retina display: pick 2560 × 1600 or more in Windows' display settings, and a scale of 150% or 200%.
- **HDR isn't sent.** Leave it off for that monitor; the picture is the same without it.
- **Size.** Up to 3840 pixels wide where the sending PC's graphics card can encode that, otherwise 2560. On Linux more than 2560 needs an NVIDIA card. If your Linux desktop is scaled, a real monitor's picture is a little softer; a new virtual screen is not.
- **Use a cable or good Wi-Fi.** The mouse pointer is part of the picture, so it's as late as the picture is. When the two PCs only reach each other through the relay, the picture gets smaller.
- **The laptop's screen stays on** while it shows the monitor in full screen. While the other PC is locked or the connection is gone, it turns off as usual.

## What each PC allows

Each PC decides for itself what the other one may do, in that PC's card in Settings:

| Switch | Where | Default |
| :--- | :--- | :--- |
| **Files** | Settings › Files | On |
| **Open links from this PC** | Settings › Files | On |
| **Clipboard** | Settings › Clipboard | On |
| **Share this PC's screen** (Windows and Linux) | Settings › Screen | Off (asks each time) |
| **Remote mouse, keyboard and Deck** (**Remote mouse and keyboard** on macOS) | Settings › Control | Off (asks the first time) |

What you allowed a phone never counts for a PC.

With a switch off, what the other PC sends for it is refused and that PC is told why.

## Limits

- Moving the mouse out over the screen edge starts from Windows, or from a Mac (new in 0.1.8); a Linux PC can receive it, not send it yet. On a Mac, allow NectarLink to use the mouse and keyboard the first time ([where to do that](input-and-control.md#allow-it-on-a-mac)).
- Phone features such as messages, calls, notifications, photos and app windows are between a phone and a PC only.
- Every pairing is between two devices. Pairing three PCs means pairing each pair, and nothing is passed on from one to another.
- A computer without a screen joins as a server instead: see [NectarLink on a Server](headless.md).
