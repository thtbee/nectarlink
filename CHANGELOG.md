# Changelog

All notable changes to NectarLink. Versions follow
[semantic versioning](https://semver.org); before 1.0, a minor version may
change things that need a step from you, and its notes say so.

## 0.1.9 (unreleased)

Play over your PC's picture with the gamepad, put its buttons where you want them, and feel a game's rumble on the
phone. The phone's apps can take your PC's mouse as a mouse, open as a group, and go on where you left them. When the
connection drops for a moment, the phone's screen comes back by itself.

The phone's home-screen widgets take the app's colors and the buttons you pick. Notifications can stay on the PC
until you close them, and you can answer Windows' administrator prompts from the phone. NectarLink installs on
Windows without an administrator, and goes back by itself when a new version doesn't run.

**Update both your PC and your phone.** What's new between two devices needs 0.1.9 on both.

**If you use scripts, launchers or panels with NectarLink:** with **Local automation API** on, it now asks you before
one of them sends a text, places a call, opens a link on a device, presses most Deck tiles or sends a file from a
folder you haven't chosen. A script that sends files by itself needs its folder added in **Settings › AI agents**.
The KDE widget asks the first time you send from a folder too. `unreadTotal` in `/v1/messages` now counts
conversations with something new, as the sidebar does, and no longer adds up their messages.

**What works differently after the update:** on a Mac, the cursor waits at the right edge of the screen while its
mouse is on another device. On GNOME with Wayland, the clipboard now syncs in the background, as on other desktops;
turn off **Sync clipboard** if you don't want that. On Windows, a virtual monitor that another PC shows is turned off
30 seconds after that PC stops; **Settings › Screen** has the switch. Files you downloaded from the phone's folder in
File Explorer stay on the PC when you turn the phone off or unpair it.

### New

- **Play over your PC's picture.** Tap the controller at the top of **Control PC** and pick **Gamepad over the PC's
  screen**: the controller lies over the picture on your phone, see-through. One tap there swaps it for the mouse or
  the keyboard, and the game keeps its controller. **Visibility** sets how solid it is. For Windows and Linux PCs.
  Thanks to Salme Bale for the idea.
- **Move the Gamepad's buttons where you want them.** **Customize** in the Gamepad's options: drag the sticks and
  buttons, make them larger or smaller, or hide them. The pad over your PC's picture has its own arrangement. Thanks
  to [@Kyrillos-AI](https://github.com/Kyrillos-AI) for the idea
  ([#1630](https://github.com/thtbee/nectarlink/discussions/1630)).
- **Games make the phone rumble.** When a game on the PC vibrates the controller, your phone does too, or the
  controller attached to it. Turn **Rumble** off in the Gamepad's options if you don't want it. Windows and Linux,
  with this version on both. Thanks to [@unamed666](https://github.com/unamed666) for the idea
  ([#741](https://github.com/thtbee/nectarlink/discussions/741)).
- **Set your PC's brightness from the phone.** **System and power** on the phone's Home has a slider for a laptop's
  own screen, and on Windows for each external monitor that takes DDC/CI. It starts where the screen is and follows
  changes made on the PC. For Windows and Linux PCs; on Linux, external monitors need the `ddcci` kernel driver. Both
  apps need this version. Thanks to [@isaiahscape](https://github.com/isaiahscape)
  ([#1884](https://github.com/thtbee/nectarlink/pull/1884)).
- **Answer administrator prompts from the phone.** When Windows asks whether an app may make changes, the prompt can
  show on your phone, where you answer **Yes** or **No**. Each Yes needs your fingerprint. It's off until you turn on
  **Answer administrator prompts from the phone** for a phone in **Settings › Control** and type a code on it. It
  needs Android 11 or later, and NectarLink in Program Files on the PC. Prompts that want a password still have to be
  answered at the PC. Thanks to [@jerrywoo96](https://github.com/jerrywoo96)
  ([#1539](https://github.com/thtbee/nectarlink/issues/1539)) and to Salme Bale on Discord for the idea.
- **The phone's screen and app windows come back by themselves** when the connection drops for a moment. They wait up
  to 45 seconds in the same window, and the phone doesn't ask again. Needs Elevated, and this version on both
  devices. Thanks to [@chaban-mb](https://github.com/chaban-mb)
  ([#1877](https://github.com/thtbee/nectarlink/issues/1877)).
- **A real mouse in the phone's apps.** With **Real mouse in apps** on in **Settings › Screen**, apps in the mirror
  and in app windows see your mouse as a mouse: hover, right-click, middle-click and the wheel. Off by default. Needs
  Elevated and this version on the phone. Thanks to [@Gustavoppw](https://github.com/Gustavoppw) for the idea
  ([#1856](https://github.com/thtbee/nectarlink/issues/1856)).
- **Continue what's open on the phone.** Right-click an app on **Apps** and turn it on: its window takes over the app
  as it's open on the phone, and gives it back when you close it. Needs Elevated and Android 12 or newer. Thanks to
  Adam. on Discord for the idea.
- **Open a group of apps with one click.** Make groups of a phone's apps on the Apps page (**More › New app group…**)
  and open them together, each in its own window, also from a Deck tile. Thanks to [@jed84](https://github.com/jed84)
  for the idea ([#1085](https://github.com/thtbee/nectarlink/issues/1085)).
- **Your own shortcuts for the phone's buttons.** Give **Back**, **Home**, **Recent apps** and **Notifications** keys
  of your own in **Settings › Shortcuts and rules**. They work while the phone's screen or an app window has the
  keyboard, so you can set a mouse button to them too. **Recent apps** and **Notifications** work in the phone's
  screen only. Thanks to [@xcjkk](https://github.com/xcjkk) for the idea
  ([#1857](https://github.com/thtbee/nectarlink/issues/1857)).
- **Your phone's own desktop in a window (trial).** Samsung DeX or Android's desktop mode, with its apps as windows,
  a real mouse and sound. It's off by default. **Phone's desktop in a window** in **Settings › Screen** shows only
  with a phone on Android 16 or newer that says it has a desktop, with Elevated on. It may not come up on every
  phone; the window then says what didn't work. When the connection drops for a moment, its apps stay open and the
  window goes on with them.
- **One pointer for two computers.** With the mouse of one on the other, either mouse moves the pointer and takes it
  back over the edge. Put each computer at the other's edge, with this version on both. A Linux PC takes the other's
  mouse but doesn't send its own. Thanks to [@ManuZhu0728](https://github.com/ManuZhu0728) for the idea
  ([#432](https://github.com/thtbee/nectarlink/discussions/432)).
- **Keep the mouse on this PC.** A switch in **Settings › Control** on Windows and a Mac keeps the mouse from going
  over to any device until you turn it off. On Windows it can have a shortcut too, which also brings the mouse back.
  Thanks to [@ManuZhu0728](https://github.com/ManuZhu0728) for the idea
  ([#432](https://github.com/thtbee/nectarlink/discussions/432)).
- **The phone's Features guide** has pages for the Gamepad, administrator prompts and home screen widgets.
- **Keys on that PC.** From a Mac, Control, Option and Command can sit where a PC's keyboard has them: pick **As on a
  PC** on the PC's card in **Settings › Control**. Thanks to [@herman925](https://github.com/herman925) for the idea
  ([#1807](https://github.com/thtbee/nectarlink/issues/1807)).
- **Pop-ups that stay.** For the phone apps you pick, NectarLink shows a pop-up of its own instead of the system's,
  for 15 seconds, a minute or until you close it, with the notification's buttons, reply and code. They wait while
  the PC is locked, on Do Not Disturb or showing something full screen. On Wayland, except Hyprland, you still hear
  their sound then, and they show afterwards. **Settings › Notifications › Pop-ups that stay**, on Windows and Linux,
  except GNOME with Wayland. Thanks to [@zzzbruno](https://github.com/zzzbruno) for the idea
  ([#1732](https://github.com/thtbee/nectarlink/discussions/1732)).
- **Clear your phone's notifications from the tray.** Right-click NectarLink's tray icon and pick **Clear phone
  notifications…**. It asks first, because they go on the phone too. Thanks to [@dnet890](https://github.com/dnet890)
  and [@h897105167](https://github.com/h897105167) for the idea
  ([#1885](https://github.com/thtbee/nectarlink/issues/1885),
  [#1833](https://github.com/thtbee/nectarlink/issues/1833)).
- **Your phone's notifications in the KDE widget.** Turn on **Notifications** in the widget's settings, and
  **Notifications and messages** under **Local automation API** in NectarLink's **Settings › Connection**. The widget
  then lists the ones that made a sound or popped up. You can dismiss them, or open one in NectarLink to answer it.
  With this version on the phone, it shows no more than the phone's lock screen would. **Clear notifications** there
  adds a button that clears them all, and asks first. Thanks to [@Jan-Jaap-blip](https://github.com/Jan-Jaap-blip)
  for the idea ([#1540](https://github.com/thtbee/nectarlink/issues/1540)).
- **Messages has all your conversations, and searches all your texts.** The list goes on past the latest 60, and your
  phone looks through every text for what you type. Click one to open the conversation there. Your phone needs this
  version too.
- **Set up your phone as a microphone for Windows apps.** In **Settings › Sound and media**, NectarLink can install
  VB-CABLE by VB-Audio, or use the one you have. Then pick **NectarLink Microphone** in your call or recording app.
  NectarLink has to be installed for everyone to set it up. On a PC with an ARM processor you install VB-CABLE
  yourself. Thanks to [@w-rakeeb](https://github.com/w-rakeeb)
  ([#1848](https://github.com/thtbee/nectarlink/pull/1848)).
- **The phone's microphone starts when an app opens it,** and stops when the last one closes it. Turn on **Start when
  an app opens the microphone** in **Settings › Sound and media**, on Windows with a virtual audio cable such as
  VB-CABLE, and on Linux. The phone asks first, unless you let this PC start its microphone without asking. With more
  than one phone, **Phone** sets whose it is. Thanks to [@biswassudipta05](https://github.com/biswassudipta05) for
  the idea ([#1665](https://github.com/thtbee/nectarlink/issues/1665)).
- **Skip in a track with the mouse wheel over the media tray icon.** Set **Media icon mouse wheel** to **Skip in the
  track** in **Settings › General**. Windows and Linux. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1854](https://github.com/thtbee/nectarlink/issues/1854)).
- **Home-screen widgets with the app's colors and the buttons you pick.** Each widget on your phone can follow the
  app's theme or your wallpaper's colors, or stay Honey, Graphite or Hive. It shows the actions you choose, in your
  order: lock, sleep, Control PC, Deck, volume and more. Touch and hold a widget, or open **Settings › Appearance ›
  Home screen widgets**. The widgets you have stay as they are until you change them. Thanks to
  [@nullxusername](https://github.com/nullxusername) for the idea
  ([#1442](https://github.com/thtbee/nectarlink/discussions/1442)).
- **Restart your PC from the phone's home screen.** It's under **Power** in the **PC at a glance** and **Quick
  actions** widgets, and asks first. Thanks to [@dnet890](https://github.com/dnet890) for the idea
  ([#1849](https://github.com/thtbee/nectarlink/issues/1849)).
- **Elevated starts through Shevery too.** With [Shevery](https://github.com/HmnDev-Tech/shevery) on the phone,
  **Start it with** offers it beside Wireless debugging. It doesn't need its Compatibility Stubs for that. Thanks to
  [@dnet890](https://github.com/dnet890) for the idea ([#1865](https://github.com/thtbee/nectarlink/issues/1865)).
- **Get back the space of phone files you opened in File Explorer.** Right-click them and pick **Free up space**, or
  use **Phone files opened on this PC** in **Settings › Storage and privacy** for all of them. They stay on the phone
  and download again when you open them. **Always keep on this device** does the opposite: files are downloaded and
  stay, with at least 10 GB left free on the drive ([#1866](https://github.com/thtbee/nectarlink/issues/1866)).
- **Choose the folder your phones show in on Linux,** also outside your home folder, so search tools leave the phone
  alone: **Show the phones' folders in** in **Settings › Files**. Thanks to [@sbstn87](https://github.com/sbstn87)
  for the idea ([#1835](https://github.com/thtbee/nectarlink/issues/1835)).
- **Lists of adb commands.** On the adb page, **New list…** saves several commands that run one after another and
  stop at the first that fails. A rule can run one too. Thanks to
  [@mohammadshabannejad](https://github.com/mohammadshabannejad) for the idea
  ([#1878](https://github.com/thtbee/nectarlink/issues/1878)).
- **Shortcuts for saved adb commands** and lists, in **Settings › Shortcuts and rules** on Windows and Linux. They
  run on the phone NectarLink shows, and a notification says when it's done or why it didn't run. Thanks to
  [@mohammadshabannejad](https://github.com/mohammadshabannejad) for the idea
  ([#1878](https://github.com/thtbee/nectarlink/issues/1878)).
- **Connect adb from the adb page.** The page says whether NectarLink or adb is missing, connects over Wi-Fi, pairs
  with the code the phone shows, and connects again after a drop. With a cable and Wi-Fi at once, you choose which
  one it uses. Thanks to [@s-shahriar](https://github.com/s-shahriar) for the idea
  ([#1804](https://github.com/thtbee/nectarlink/issues/1804)).
- **The adb page finds file names the phone may not take** before a `push` to its storage, and lists them before
  anything is copied, instead of stopping in the middle. Thanks to [@s-shahriar](https://github.com/s-shahriar) for
  the idea ([#1804](https://github.com/thtbee/nectarlink/issues/1804)).
- **Install NectarLink on Windows without an administrator.** Choose **Only for me** in setup: it goes into your own
  user folder, updates without asking and uninstalls the same way. **Unlock this PC with the phone**, the phone as a
  webcam in other apps, and administrator prompts on the phone need NectarLink installed for everyone, and say so.
  Windows' firewall may still ask for an administrator once. You can go from one to the other and keep your settings
  and pairings. Thanks to [@xmha97](https://github.com/xmha97) for the idea
  ([#901](https://github.com/thtbee/nectarlink/issues/901)).
- **A new version that doesn't run on your PC goes back by itself.** On Windows, NectarLink keeps the version before
  for 14 days. If the new one fails to start three times, the one before comes back and says so, and only a newer
  version is offered. **Go back** in **Settings › Updates** does it whenever you want in those days, and says first
  what it leaves out. Both work from the first update after this one. The kept version takes about 180 MB.
- **See how the last update went** in **Settings › Updates** on the PC: **Last update** has the version and the day,
  or why it didn't install. A problem report says it too.
- **Set a network to Private from the pairing screen.** When Windows has your home network as a public one, phones
  can't reach the PC. **Set to Private** names the network and asks you first, and then Windows asks for an
  administrator. It counts for every app on the PC.
- **The clipboard syncs in the background on GNOME with Wayland.** Copies reach your phone while another window is in
  front, and the phone's reach your PC. It uses XWayland, which GNOME usually has
  ([#1893](https://github.com/thtbee/nectarlink/issues/1893)).
- **Your desktop's own title bar on Linux:** turn on **System title bar** in **Settings › Appearance**. Thanks to
  [@Im-Haim](https://github.com/Im-Haim) for the idea ([#1847](https://github.com/thtbee/nectarlink/issues/1847)).
- **Connection Doctor says when macOS doesn't let NectarLink find devices on your network,** with a button to the
  setting.
- **Connect a phone and PC over Bluetooth only.** Where the two may not use Wi-Fi together, **Bluetooth only** keeps
  them on Bluetooth, and off Wi-Fi, mobile data, relays and cables. Notifications, texts, calls without their sound,
  clipboard text and quick settings work; files wait. Turn it on for the phone in **Settings › Devices** on the PC, or
  on the PC's page on the phone. It needs this version on both, and Windows or Linux on the PC
  ([#1905](https://github.com/thtbee/nectarlink/issues/1905)).
- **Other programs can show a status in Nectar Island.** A script or program on your PC can put its name, an icon, a
  short text and a percentage there, such as a quota or a build, through the local automation API. NectarLink asks you
  once for each program, and **Settings › AI agents** has a switch for each. Calls, transfers, media and notifications
  still come first. [Example scripts](https://github.com/thtbee/nectarlink/blob/main/docs/guide/examples/island-status/README.md)
  are in the docs. Thanks to [@ZiYan416](https://github.com/ZiYan416) for the idea
  ([#1506](https://github.com/thtbee/nectarlink/issues/1506)).
- **Tap on the PC's picture on Hyprland, Sway and niri.** Taps, drags and scrolling work there without `ydotool`, on the
  monitor you see. On Hyprland it needs xdg-desktop-portal-hyprland 1.3.12 or newer, and 1.4.0 or newer with two
  monitors of the same resolution. Thanks to [@Sataros221](https://github.com/Sataros221) for asking
  ([#1908](https://github.com/thtbee/nectarlink/issues/1908)).
- **Choose the shared screens again on Linux.** With Wayland, your system asks once which screens a phone or another PC
  may see, so a monitor you added later was missing. **Ask again** in **Settings › Screen** brings that question back
  the next time a device looks at this PC.

### Changed

- **Tools that use the local API ask you first.** A script, launcher or panel sends files without a question only
  from folders you chose. It asks in NectarLink's window each time for a text, a reply or a call. For a link, a
  photo, the phone's screen, its switches, typing on it and most Deck tiles, you can pick **Always allow for tools**.
  A request waits up to 45 seconds for your answer. What tools did is in **Settings › AI agents**, under
  **Activity**, where you can also pause them. If a script of yours sends files by itself, add its folder there.
  `/v1/messages` gives out chats only from phones with **Notifications** and **Messages** on.
- **While a Mac's mouse is on another device, its cursor waits at the right edge of the screen,** with only its tip
  showing, and is back where you come back. With another display on that side, it stays where it left. To have it
  stay there always, turn off **Hide this PC's pointer while it's on that PC**. Thanks to
  [@herman925](https://github.com/herman925) for the idea
  ([#1807](https://github.com/thtbee/nectarlink/issues/1807)).
- **The extra monitor goes when nobody looks at it.** On Windows, a virtual monitor that a laptop shows is turned off
  30 seconds after the laptop stops, so the mouse and windows don't end up on a screen you can't see. When the laptop
  is back, so is the monitor, in its old place. Your other monitors stay as they are. To keep it always, turn off
  **Turn off the extra monitor when it isn't used** in **Settings › Screen**. Thanks to
  [@herman925](https://github.com/herman925) ([#1808](https://github.com/thtbee/nectarlink/issues/1808)).
- **Files you downloaded from the phone's folder in File Explorer stay on the PC** as normal files when you turn the
  phone off, unpair it or uninstall NectarLink. When you turn the phone on again, only what you changed or added on
  the PC goes to it. Only that same phone gets the folder back.
- **Updates come from nectarlink.org first,** and from GitHub when that doesn't give them. **Check for updates** asks
  both, and the newest version counts. The signature decides on every one, wherever it came from.
- **An update is tried on your PC before it's installed.** On Windows, the new version starts once out of sight, on a
  copy of your data, while NectarLink keeps running. Only if it runs does it replace the version you have. This
  starts with the first update after this one.
- **Updates on Windows are done by a small program of their own,** `nectarlink-updater.exe`, instead of the app and a
  hidden PowerShell window.
- **Going back to an older version is safe from this one on.** The older version uses the data as it is when it can.
  When it can't, it goes back to its copy from before the update, keeps the newer data for 30 days, and pauses what
  was waiting to be sent, so nothing goes out twice. Going back to 0.1.8 still takes the steps in the
  [guide](https://github.com/thtbee/nectarlink/blob/main/docs/guide/troubleshooting.md#going-back-to-an-older-version).
- **The daily count also says whether an update of the PC app worked,** or which of a few fixed reasons stopped it,
  and nothing else about it.
- **Crash reports from Windows also say where the thread began,** so more crashes can be found.
- **The skip buttons in Now playing go as far as you set.** **Skip by** is now in **Settings › Sound and media**: 5,
  10, 15 or 30 seconds, for these buttons and the tray icons.
- **Keys that would come more than 2 seconds late aren't typed any more** on the device beside your PC when the
  connection stalls, so a word or an Enter doesn't land in what you're doing by then.
- **The KDE widget on the desktop can be smaller.** Its least height follows what you've turned on. The phone has a
  new icon, tablets have their own, and **Connection** in its settings is now **Connection type**
  ([#1540](https://github.com/thtbee/nectarlink/issues/1540)).
- **The questions about a star on GitHub and about Discord show only on Home,** and no longer cover switches on other
  pages.
- **The webcam and phone unlock also work in a folder you chose for NectarLink on Windows,** if only administrators
  can change it.
- **What you did with conversations and what AI agents did is encrypted on the PC,** and **Clear everything** removes
  it too.
- **Settings' search shows only what's there** on your system and with your devices.

### Fixed

- **Show in folder on Android opens the received folder directly.** Without a file manager picked in Settings,
  tapping **Show in folder** opened Android's root Downloads list instead of `Download/Nectarlink` (or the folder
  that arrived). It now opens that folder directly in Android's Files app when available, falling back to another
  folder app or Downloads otherwise. A file that came in a folder opens that folder from the Timeline too. Thanks to
  [@yusufsanverdi](https://github.com/yusufsanverdi) ([#1887](https://github.com/thtbee/nectarlink/pull/1887)) and to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for the idea
  ([#1870](https://github.com/thtbee/nectarlink/issues/1870)).
- **Clicking twice for a file picker no longer closes the PC app on Windows.** A double-click on **Send files**, or a
  second click before the picker came up, could crash it
  ([#1948](https://github.com/offhive/nectarlink/issues/1948)).
- **A video on the Photos page has its sound while the phone is this PC's speaker.** On Windows, with **Phone as
  speaker** and **Mute this PC while a phone plays its sound** on, it was heard on neither.
- **Phone as speaker no longer silences the PC over Bluetooth.** With the phone connected over Bluetooth only, the
  sound reached nobody. The PC now keeps it until the phone is on a network or a cable again.
- **The switch between Photos and Files slides like the others.** On the PC's Photos page, its highlight jumped from
  one side to the other. Thanks to Cloud on Discord.
- **Instant is instant at the top and bottom edges too.** With **Edge delay** on **Instant**, the mouse goes straight
  over to the device above or below, also over a maximized window or the taskbar. A taskbar that hides still comes out
  first. The first time over after a pause is quicker, and a hand that slips back a little no longer calls it off.
  Thanks to [@h897105167](https://github.com/h897105167)
  ([#1895](https://github.com/thtbee/nectarlink/pull/1895)).
- **Control PC no longer says that sharing failed while the PC still asks.** It says to tap **Allow** there, and
  after a no that you have to wait before you ask again.
- **Messages at the bottom of Control PC and Webcam** are no longer behind the phone's navigation buttons.
- **The app no longer stays sideways after the Gamepad.** When you opened it from **Screen** and went back, every page
  was in landscape until you closed the app, also with auto-rotate off. Thanks to Salme Bale.
- **The Gamepad's A button looks like the others.** It was filled in Graphite while **B**, **X** and **Y** were
  see-through. Thanks to Salme Bale.
- **Opening an app on the phone while its window is open on the PC** goes on where you were, instead of starting at
  its first screen.
- **When the phone can't open an app in a window,** the window goes on saying why.
- **An app that allows only one copy goes back to the phone when its window closes,** with Android 12 or newer.
- **After you pull the cable, an app you have open on the phone stays there** instead of moving back to the PC.
- **App windows start over faster,** as soon as the phone has closed the old one, with this version on both.
- **Stopping one thing leaves the other alone.** The phone's sound keeps playing on the PC when you stop viewing the PC
  on the phone. Both need this version.
- **A PC can mirror the phone while another device asks to see its screen**
  ([#1775](https://github.com/thtbee/nectarlink/issues/1775)).
- **A PC that starts playing the phone's sound** no longer ends another device's view of the screen.
- **The phone says that its screen was seen only when something was sent.**
- **A PC that can't show its screen says why.** Without GStreamer's PipeWire plugin on that Linux PC, **See its
  screen** said to update the app. It now says **Not set up there**, and `install.sh` installs the plugin with the
  portable download.
- **Linux and Mac: recordings over 13 hours show their whole length,** and so does sound over 4 GB beside a
  recording. A half-made copy that was left behind when NectarLink quit is removed.
- **The mouse and keyboard come back when NectarLink hangs on Windows** while the mouse is on another device, after
  about 2 seconds.
- **Another PC's mouse reaches every monitor on GNOME and KDE Plasma with Wayland,** and lands in the right place
  with display scaling. The desktop asks there first. If you don't allow it, the mouse stays on its own PC and you
  aren't asked again for a while.
- **NectarLink no longer holds up everything else on Linux** while the desktop asks whether it may be controlled.
- **The phone's microphone waits when VB-CABLE goes away during a call,** stays off your speakers, and is heard again
  once the cable is back ([#1848](https://github.com/thtbee/nectarlink/pull/1848)).
- **An update puts the new webcam in place without restarting the PC,** unless an app has a camera open
  ([#1665](https://github.com/thtbee/nectarlink/issues/1665)).
- **A phone you start as the webcam by hand takes over** from one that was only asked because an app opened the
  camera. Windows.
- **A phone that takes over as the webcam from a window or a video file shows on the PC,** with **Stop**.
- **The virtual camera stays in other apps when you cancel removing it.**
- **The phone's camera comes back in a call after a lost connection,** when an app on the PC started it. So does the
  microphone.
- **When another phone is already the webcam or microphone, the phone says so.** It didn't say why the PC didn't take
  its own.
- **The webcam's picture stays on Home when you switch phones** while a window or a video file is the webcam.
- **Photos you look at on the PC no longer show up in the phone's chat** as sent by you.
- **Ask on phone opens the phone's settings at the right switch,** and the notification names it.
- **A request and a chat note that wait together keep their own notifications,** and each opens its own place.
- **A chat notification on the phone follows when the note is changed or deleted.**
- **A notification that stays up for days keeps its picture.** It used to lose it after two days.
- **The apps of a phone you unpaired leave Settings › Notifications,** those that only that phone sent. An app you
  set to anything but **Show** stays, so your choice also counts for your next phone. Apps left over from a phone you
  unpaired earlier go too, where NectarLink can tell.
- **The same words written again in a chat app show up again.** When somebody wrote "ok" twice, some minutes apart,
  the second one was missing.
- **A number saved without its country** no longer opens another contact's conversation.
- **A text to someone you last wrote to long ago** goes on in the same conversation instead of an empty one.
- **The number of new messages is the same everywhere:** in the list, in the sidebar and in tools that use the local
  API, such as a Stream Deck.
- **When phone rings and When call ends run once for each call,** and PC media stays paused until the phone's last
  call is over.
- **Mac: a reply you type in a pop-up from before NectarLink was restarted isn't sent,** and NectarLink says so. The
  pop-up may show another chat by then.
- **A reply that doesn't reach the phone is no longer lost.** NectarLink says so, also with its window closed, and
  gives you your text back to copy.
- **Files you send while another one is paused** go right away and no longer wait for it.
- **Files that wait to be sent and change meanwhile** no longer show as cancelled, and don't arrive twice when only
  the answer got lost.
- **A paused transfer stays paused when NectarLink restarts,** and pausing works while the other device is away.
- **A paused transfer isn't lost** when you reinstall NectarLink on the phone and pair it again.
- **A file you save from the PC waits when the phone leaves the Wi-Fi** and goes on when it's back, while **Remote PC
  file access** is off.
- **Saving files from the phone goes on after the connection drops.** Save to PC, a file dragged out of the phone's
  window and one attached to a message wait for the phone and go on where they were. When they don't fit on the PC, they
  say so before they start.
- **`nectarlink storage get`** keeps the file that's there until the new one is whole.
- **A cable you plug in is used even when it answers late.** The connection could stay on Wi-Fi for as long as it was
  in.
- **When you pull the cable away from home in the middle of a file,** the rest no longer goes over mobile data while
  **Remote PC file access** is off.
- **Renaming a file in the phone's folder in File Explorer** no longer downloads it and sends it back.
- **A document from the phone's folder that you save while NectarLink is closed** takes the old one's place on the
  phone. It went beside it as a conflict copy. Windows.
- **Lines that a program adds to a file from the phone's folder reach the phone,** as with a log that's written to.
  Windows.
- **A folder with folders in it goes at once when you delete it in the phone's folder in File Explorer,** also when
  you didn't open its files. It could stay behind empty.
- **A folder of the phone's that another program deletes without looking inside** comes back with its files and a
  notification. You can delete it then. Windows.
- **Hidden files go back to the phone with a restored folder** also after NectarLink was restarted. Windows.
- **Files you downloaded from the phone's folder stay on the PC when its SD card is out** or another one is in, or
  when a folder is gone or was emptied on the phone.
- **Folder sync stops when the phone's SD card is pulled out,** and no longer sends each remaining file for nothing.
- **Folder sync leaves the PC's disk alone while the phone it syncs with is away.**
- **A file you had in a folder you picked on the phone no longer stays hidden** when saving a new one over it was cut
  off.
- **Photo backup fetches a photo again that the PC couldn't save at that moment,** because it was out of memory,
  without restarting NectarLink.
- **Photo backup goes on past a video that doesn't fit on the drive,** or an item the phone can't send, and still
  copies the smaller ones and new photos.
- **The PC app no longer stutters while photo backup copies to a slow disk.**
- **Files on the PC keeps up while many files arrive in the folder you have open,** and Explorer reads such a folder
  less often.
- **Folders with tens of thousands of files open faster,** and one that takes the phone long to read is waited for.
  Both need 0.1.9 on the phone and the PC.
- **Linux: file managers show the phone's real free space,** so copies over 32 GB work. The phone needs this version
  for the real number.
- **Linux: removing a folder with many photos** no longer holds up the phone's other folders.
- **Linux: Settings and Open say when fuse3 is missing** for the phone's folder.
- **A double click on Run on the adb page runs the command once,** instead of starting and stopping it.
- **NectarLink looks about every 15 minutes whether its connection still runs on the phone,** and starts it again if
  the phone closed it. That needs unrestricted battery use, and it never wakes the phone.
- **Stop in Android's list of active apps also works on phones that note it late:** NectarLink stays off there too.
- **Quit on the phone ends the connection at once,** also while NectarLink still waits for a server or for Elevated
  to start.
- **Opening NectarLink from Recents** shows Home, not the page a notification opened before.
- **A home-screen widget only ever acts on the PC you picked for it.** After that PC is paired again it goes along,
  and otherwise it asks for another.
- **The Power menu of the phone's widgets** scrolls when the phone is sideways, and says when NectarLink is off.
- **A pairing that worked on the PC no longer shows as failed on the phone** when the PC's last answer got lost on
  the way. Both apps need this version.
- **Two PCs with a copy of the same Windows both stay paired with your phone.** Pairing one used to remove the other.
  The phone and both PCs need this version.
- **A phone you pair again keeps the choices for its app windows, its texts backup and its shortcuts.**
- **Connection Doctor on Linux says when the firewall is open for home networks only** and this PC is on another one,
  and when your phone's folder couldn't be mounted.
- **NectarLink's firewall rules on Linux go before ones that deny.** An update opens the port that's in use, and
  uninstalling also closes ports from a setup that stopped half way.
- **Turning off Unlock this PC with the phone in one Windows account** leaves it on for the other accounts on the PC.
- **After too many tries to unlock the PC, the phone says to wait** instead of telling you to restart NectarLink.
- **"Allow once?" on the phone comes up once,** also when the PC loses the connection and comes back, and **Not now**
  counts then too.
- **Turning on the PC's Bluetooth from the phone** no longer holds up the touchpad and everything else until the PC
  is done.
- **Setup on Windows opens in the middle of the screen,** its main button is readable in the light look, and it says
  in your language when there's too little space. Uninstalling uses the language you chose in the app.
- **Only one setup runs at a time on Windows,** also with NectarLink in a folder of your own.
- **An update that was cut off goes back to the version you had** when a virus scanner took the new one's app
  meanwhile. Windows.
- **An automatic update no longer waits for days while files are copied in the phone's folder,** when there's a new
  version every day or two. Windows.
- **An automatic update waits while you play with the phone as gamepad.**
- **Uninstalling on Windows says when the drive is too full for it,** instead of doing nothing.
- **Going back to an older version keeps the settings it doesn't know,** for when you update again.
- **Importing settings no longer turns on Phone as speaker.**
- **Uninstalling NectarLink with a very full phone's folder** and installing it again before a restart no longer
  leaves it without files after that restart. Windows.
- **Cut-off texts on the PC's Home:** the connection, the phone's name with larger text and the player's app are
  whole, or make room for what matters. In a small window, the red sharing pill says what it's for.
- **Unlocking works on the phone's hotspot.** With the PC on the phone's own hotspot and **Connect over mobile data**
  on, unlocking the PC with the phone failed every now and then, as the two were connected over the phone's mobile
  address. They now use the hotspot's own. Thanks to [@SudiptaSN](https://github.com/SudiptaSN) for the precise report
  ([#1919](https://github.com/thtbee/nectarlink/issues/1919)).
- **A PC connected through Wireless debugging can tap on NectarLink's own screens again** when its `adb` had lost the
  phone, for example with the PC on a network cable. When it can't, the phone says what's missing. Thanks to
  [@xcjkk](https://github.com/xcjkk) for the report ([#1857](https://github.com/thtbee/nectarlink/issues/1857)).
- **On Linux, the PC goes quiet while your phone plays its sound** with **Phone as speaker**, so you don't hear it twice.
  Turn off **Mute this PC while a phone plays its sound** to keep both
  ([#1909](https://github.com/thtbee/nectarlink/issues/1909)).
- **The PC stays quiet while your phone plays its sound,** also when you press the phone's volume buttons or have a
  silent phone's screen open.
- **The PC's log says where the window is stuck** when it ever stops responding on Windows, and which steps took the time
  when it opens slowly. The window also waits less for other programs when it opens or comes to the front, and the start
  no longer waits for Windows' camera service. Thanks to [@VictorBashayi](https://github.com/VictorBashayi) for the report
  and the numbers ([#1923](https://github.com/thtbee/nectarlink/issues/1923)).
- **The phone's microphone and camera start sooner for an app on the PC:** about half a second after it opens the
  microphone and a second after it opens the camera, where it took two to three. With **Start the camera and microphone
  without asking** on, the phone also no longer shows the request for a split second, and an app that opens both gets
  both. Thanks to [@biswassudipta05](https://github.com/biswassudipta05) for testing and measuring
  ([#1665](https://github.com/offhive/nectarlink/issues/1665)).
- **One notification for a call on the PC.** The phone app's own came up beside NectarLink's, with two Hang up buttons.
  Thanks to [@xcjkk](https://github.com/xcjkk) for the report
  ([#1857](https://github.com/offhive/nectarlink/issues/1857)).
- **The New label stands out in every theme.** In dark Graphite it was grey on grey. Thanks to
  [@jed84](https://github.com/jed84) for pointing it out ([#1928](https://github.com/offhive/nectarlink/issues/1928)).
- **A song your PC plays is listed once** when a music app on the phone shows it too. Play and pause also go only once
  to a player that plays on another device, as some took the second one as a pause
  ([#1909](https://github.com/thtbee/nectarlink/issues/1909)).
- **GNOME shows the icon of the phone's app on its notifications,** not NectarLink's own. One with a picture still shows
  the picture. Thanks to [@daxrpm](https://github.com/daxrpm)
  ([#1929](https://github.com/offhive/nectarlink/pull/1929)).
- **Nectar Island shows the notification that just came.** When it was gone again at once, because you read it on the
  phone, an older one came up as if it were new. Thanks to
  [@mohammadshabannejad](https://github.com/mohammadshabannejad) for the report
  ([#1917](https://github.com/thtbee/nectarlink/issues/1917)).
- **Your own message no longer comes back as a notification** when a messaging app adds it to the conversation
  ([#1917](https://github.com/thtbee/nectarlink/issues/1917)).
- **Smaller fixes by [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin):** a message from someone with the
  same name as you shows as a notification ([#1937](https://github.com/offhive/nectarlink/pull/1937)). The phone's volume
  buttons set the PC's volume again when a music app on the phone plays on the PC
  ([#1938](https://github.com/offhive/nectarlink/pull/1938)). An extra monitor keeps its number when another one goes
  ([#1940](https://github.com/offhive/nectarlink/pull/1940)). Searching texts while you're away from the PC finds older
  ones too ([#1941](https://github.com/offhive/nectarlink/pull/1941)).
- **Persian and Arabic texts on the PC use their own font, Vazirmatn, in every language of the app.** Messages,
  notifications and songs had the system's letters unless NectarLink itself was in Persian or Arabic. Thanks to
  [@mohammadmahdim1](https://github.com/mohammadmahdim1) for the report
  ([#1914](https://github.com/thtbee/nectarlink/issues/1914)).
- **In Persian and Arabic, letters are no longer cut off below while you type on the PC**
  ([#1800](https://github.com/thtbee/nectarlink/issues/1800)).
- **Arabic and Persian: headings on Apps and Calls** and the caret in empty text boxes are on the right side.
- **Nectar Island's menu no longer has a square shadow on Windows,** and the hint in the message box isn't cut off.
- **Setup on the phone says how Elevated was really started,** and the card in **About** stays still while it checks
  for updates.
- **On Plasma, the app takes its colors from Plasma's default wallpaper too,** and follows a new wallpaper without a
  restart.
- **A floating window on niri keeps the shape of the picture** when you resize it, and opens at that size again.
- **With two windows of the same name on Hyprland,** as with two phones of one name, NectarLink no longer sizes the
  wrong one.
- **The tray menu on Linux keeps the _ in a phone's name.**
- **This PC's key says when you have to make a wallet or keyring first,** on Linux.
- **Show desktop and F11 from a phone work on a Mac.**
- **Deck uses a Mac's words on a Mac.**
- **Shortcuts can be recorded with a Greek, Cyrillic or Arabic keyboard layout** on Windows and Linux.

## 0.1.8 (2026-12-31)

See another Android phone's screen on your phone or tablet, or another PC's screen on this one, and use a laptop as
one more monitor. Arrange phones, tablets and PCs around your monitors, and the mouse and keyboard of a Windows PC,
and now of a Mac too, go over to them.

Control PC takes your own buttons, pages and gestures, and the gamepad is redesigned. Your phone and PC can share a
Wi-Fi network, calls can play on a speaker of their own on Windows and a Mac, and chat notes wait until the other
device is back. There's a widget for KDE Plasma 6, and NectarLink now also speaks Persian.

With USB debugging set up, the connection moves onto a USB cable when you plug it in, and back to the network when you
unplug it. Files go faster over Wi-Fi, and updates still arrive when GitHub can't be reached. The PC app has one slim
bar at the top and smoother animations, and the texts of both apps are shorter.

**Update both your PC and your phone.** What's new between two devices needs 0.1.8 on both.

**Before you update:** on Windows, the update needs up to 400 MB of free space. The PC app keeps a copy of its
database for up to 30 days, which you need to [go back to
0.1.7](https://github.com/thtbee/nectarlink/blob/main/docs/guide/troubleshooting.md#going-back-to-an-older-version).
Unpairing a device or **Clear everything** deletes that copy.

**After you update:** if you look at your PC's folders from your phone (**Your PC in your pocket**), turn on **See
this PC's folders** for that phone in **Settings › Files** on the PC. Scripts that overwrite a file with `nectarlink
storage put` now need `--force`.

**On a Mac,** install the update yourself: quit NectarLink from the menu bar and put the new version over the old one.
macOS stops it once: click **Done**, then **Open Anyway** in **System Settings › Privacy & Security**. It then asks
for your Mac's password before NectarLink may use its key in your Keychain. Choose **Always Allow**, so it doesn't ask
at every start; if you chose **Deny**, click **Try again** in NectarLink. If a permission stops working, remove
NectarLink from its list in **Privacy & Security** with **−**, even if it shows as on, and add it again with **+**.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.8-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-x64-setup.exe) | Windows | Windows 10 (2004+) or 11, 64-bit Intel or AMD |
| [Nectarlink-0.1.8-arm64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-arm64-setup.exe) | Windows on ARM | Windows 11 on ARM (Snapdragon) |
| [Nectarlink-0.1.8-macos-universal.dmg](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-macos-universal.dmg) | Mac (preview) | macOS 14.4 or newer, Apple silicon or Intel |
| [nectarlink_0.1.8_amd64.deb](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/nectarlink_0.1.8_amd64.deb) | Ubuntu, Debian | Ubuntu 24.04 or newer, Debian 13, 64-bit Intel or AMD |
| [nectarlink_0.1.8_arm64.deb](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/nectarlink_0.1.8_arm64.deb) | Ubuntu, Debian | Ubuntu 24.04 or newer, Debian 13, 64-bit ARM |
| [nectarlink-0.1.8-1.x86_64.rpm](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/nectarlink-0.1.8-1.x86_64.rpm) | Fedora, openSUSE | Fedora 40 or newer, 64-bit Intel or AMD |
| [nectarlink-0.1.8-1.aarch64.rpm](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/nectarlink-0.1.8-1.aarch64.rpm) | Fedora, openSUSE | Fedora 40 or newer, 64-bit ARM |
| [Nectarlink-0.1.8-x86_64.AppImage](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-x86_64.AppImage) | Other Linux | A distribution from 2024 or newer (glibc 2.39), 64-bit Intel or AMD |
| [Nectarlink-0.1.8-aarch64.AppImage](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-aarch64.AppImage) | Other Linux | A distribution from 2024 or newer (glibc 2.39), 64-bit ARM |
| [Nectarlink-0.1.8-linux-x86_64.tar.gz](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-x86_64.tar.gz) | Other Linux | As the x86_64 AppImage |
| [Nectarlink-0.1.8-linux-aarch64.tar.gz](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-aarch64.tar.gz) | Other Linux | As the aarch64 AppImage |
| [Nectarlink-0.1.8-linux-x86_64-cli.tar.xz](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-x86_64-cli.tar.xz) | A Linux server (the `nectarlink` command only) | glibc 2.39 or newer, 64-bit Intel or AMD |
| [Nectarlink-0.1.8-linux-aarch64-cli.tar.xz](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-linux-aarch64-cli.tar.xz) | A Linux server (the `nectarlink` command only) | glibc 2.39 or newer, 64-bit ARM |
| [Nectarlink-0.1.8-plasma.plasmoid](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-plasma.plasmoid) | The KDE Plasma widget, for the AppImage | Plasma 6. The .deb, .rpm and desktop .tar.gz have it inside |
| [Nectarlink-0.1.8-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-android.apk) | Android | Android 8.0 or newer |
| [Nectarlink-0.1.8-android-arm64-v8a.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-android-arm64-v8a.apk) | Android, a smaller download | Android 8.0 or newer, 64-bit ARM. When in doubt, take the one above |
| [Nectarlink-0.1.8-android-armeabi-v7a.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-android-armeabi-v7a.apk) | Android, a smaller download | Android 8.0 or newer, 32-bit ARM |

All are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.8/SHA256SUMS.txt).
On Linux, `curl -fsSL https://github.com/thtbee/nectarlink/releases/latest/download/install.sh | sh`
picks the right one. Installed copies update themselves; the Mac app doesn't yet.

### New

- **See another PC's screen on this one.** A paired PC's page on Home has **See its screen**: the other PC asks
  first, and then its screen shows in a window here, with a choice of its monitors, its sound when you want it,
  screenshots and recording. It says so for as long as you look, with **Stop**. Windows and Linux PCs can show
  their screen, and a Mac can look. Both PCs need this version.
- **Make Control PC your own.** Tap the pencil to add a button such as F5, move, change or remove one, and set
  gestures, the scroll strip and the phone's volume buttons. Add pages for video, a TV, drawing or a game. The PC's
  screen has its own bar and full-screen sides to change. Arrows, Backspace and the volume repeat while you hold
  them.
- **Share a Wi-Fi network between your phone and PC,** so you don't type its password again. On Windows, pick a
  network it knows (Windows asks you first) or type one; on Linux and a Mac, type it. On the phone, scan the network's
  QR code or type it. One network at a time, never a sync: the other device asks before it saves it, and NectarLink
  doesn't keep the password. Android 11 or later, Windows and Linux with NetworkManager save it for you; elsewhere
  NectarLink copies the password and opens the Wi-Fi settings. Both apps need this version. Thanks to [@jerrywoo96](https://github.com/jerrywoo96) for the idea
  ([#1781](https://github.com/thtbee/nectarlink/issues/1781)).
- **Paste files and pictures into Chat.** Copy files or a screenshot on the PC and press `Ctrl+V` in the chat:
  NectarLink shows what it is, how large, and which device it goes to, and sends it when you press Enter. Text still
  goes into the box. Thanks to [@amir1376](https://github.com/amir1376) for the idea
  ([#1828](https://github.com/thtbee/nectarlink/issues/1828)).
- **Choose what each PC can use on your phone:** texts, calls, photos, the screen, the camera and more,
  each with its own switch on the PC's page in the phone app.
- **Pin your phone's screen to the taskbar.** On Windows, open the phone's screen, right-click its taskbar button
  and pick **Pin to taskbar**: one click opens it from then on, for each phone you pin. It's also in the menu when
  you right-click NectarLink on the taskbar or in a Linux dock. Thanks to [@jed84](https://github.com/jed84) for the
  idea ([#1829](https://github.com/thtbee/nectarlink/issues/1829)).
- **Use a laptop as one more monitor for your PC.** On the laptop, open **See its screen** for that PC and pick **Use
  as a monitor** under **More**. The picture fills the laptop's screen. On Linux with GNOME or KDE Plasma (Wayland),
  choose the new virtual screen in the system's sharing dialog on that PC. On Windows, a monitor of its own needs a
  virtual display driver, which isn't part of NectarLink. Thanks to [@herman925](https://github.com/herman925) for
  trying it early ([#1808](https://github.com/thtbee/nectarlink/issues/1808)).
- **See and use one of your phones on another phone or tablet.** Tap **See screen** on its Home card. Someone has to
  tap **Allow** on the other phone each time. That phone always says who sees it, and locking it ends the sharing. To
  control it too, turn on Assist or Elevated on that phone. Only on the same network, and both need this version. The
  button **Control** for another phone or tablet is now called **Touchpad**
  ([#1775](https://github.com/thtbee/nectarlink/issues/1775)).
- **Several devices around your monitors.** Drag phones and PCs to the edge of the monitor they sit at, also above or
  below it, on a page that shows your monitors, and the mouse goes over to each. Tabs, menus, window buttons and the
  taskbar stay in reach. A device waits when its monitor is unplugged and comes back with it. Drag the ends of the
  part of the edge where the mouse crosses, and leave out a monitor you don't want in it. In **Settings › Control**,
  click **Arrange…**. It works from a PC on Windows or a Mac, onto a phone with Elevated or another PC. Thanks to
  [@herman925](https://github.com/herman925) ([#1807](https://github.com/thtbee/nectarlink/issues/1807)) and
  [@ildrosos](https://github.com/ildrosos) ([#1450](https://github.com/thtbee/nectarlink/issues/1450)) for the ideas.
- **A Mac's mouse and keyboard can go over to a PC or phone beside it.** Put the device at the edge it sits at in
  **Settings › Control › Arrange…** and allow NectarLink under **Mouse and keyboard permission**. It can be a Windows
  or Linux PC, another Mac or a phone with Elevated. Command is Ctrl on a PC, and Command+Tab goes through its
  windows. **Control+Option+Esc** brings the mouse back. It also comes back by itself when the connection drops, the
  Mac locks or sleeps, or a password field there needs the keyboard. Thanks to
  [@herman925](https://github.com/herman925) for the idea and for trying it early
  ([#1807](https://github.com/thtbee/nectarlink/issues/1807)).
- **NectarLink in Persian.** The phone and the PC apps speak Persian (فارسی), laid out right to left.
  It's picked for you on a phone or PC set to Persian, or in **Settings › General › Language** on the PC
  and **Settings › Appearance › Language** on the phone. One-time codes in Persian texts are found too.
  Thanks to [@amirwolf5122](https://github.com/amirwolf5122) for asking
  ([#1696](https://github.com/thtbee/nectarlink/issues/1696)).
- **Copy the phone app's settings to another phone.** **Settings › Storage and privacy › Settings file**
  saves them to a small file, and **Import** on the other phone says how many change and asks first. For
  several phones, send the file from your PC and open it with NectarLink on each. Paired devices, keys,
  permissions and folders never go in it, and an import never turns on password copying, file access or
  unlocking. Thanks to [@jerrywoo96](https://github.com/jerrywoo96) for the idea
  ([#1709](https://github.com/thtbee/nectarlink/issues/1709)).
- **NectarLink asks once whether Enter should send:** when you type in a chat app from a mirroring or app window and
  Enter leaves your text beside the app's **Send** button, the window asks. You can change it later in **Settings ›
  Screen**. Needs **Assist** on the phone.
- **Persian and Arabic have a font of their own,** Vazirmatn, on the PC and on Android 10 and newer.
- **A speaker of its own for calls:** with **Talk through this PC**, choose what calls play on in **Settings › Calls
  › Speaker for calls**, such as a headset, while everything else stays where it is. If it isn't there, the call
  stays on your phone instead of coming out of the loudspeakers. Windows and Mac
  ([#1811](https://github.com/thtbee/nectarlink/issues/1811)).
- **Battery levels in the tray menu.** Right-click the tray icon to see each connected device's battery
  level and whether it's charging. Thanks to [@devpratyushh](https://github.com/devpratyushh), and to
  [@dnet890](https://github.com/dnet890) for the idea ([#1846](https://github.com/thtbee/nectarlink/issues/1846)).
- **Skip back and forward from the tray icon.** Set a click on the tray icon or the media icon to **Skip back** or
  **Skip forward**, by 5, 10, 15 or 30 seconds, in what plays on your phone or PC. Windows and Linux. Thanks to
  [@jed84](https://github.com/jed84) for the idea ([#1830](https://github.com/thtbee/nectarlink/issues/1830)).
- **Hold keys down on your PC from the phone.** In **Control PC**, a button set to **While held** or **Stays on**
  really keeps its key or mouse button down, on Windows, Linux and a Mac, for games and drawing. The PC lets go
  by itself when the phone goes quiet. Both apps need this version.
- **Run adb commands on the phone you picked, from the PC.** Turn on **adb commands** in **Settings ›
  Connection**, and a page in the sidebar runs what you'd type after `adb`, over a cable or Wireless
  debugging, with live output, **Stop** and commands you can save. NectarLink adds the phone itself, once
  the phone has shown it's the right one, which takes this version on the phone too. A saved command can
  also be a rule's action. Off by default, and
  only from the PC: not from a phone, an AI agent or the Deck. Thanks to
  [@s-shahriar](https://github.com/s-shahriar) for the idea
  ([#1733](https://github.com/thtbee/nectarlink/issues/1733)).
- **Track an adb command's progress.** The adb page shows how long a command has been running. For installs, pushes
  and pulls it also shows progress and speed when it can, and an install says when the phone goes on to install it. The command goes on when you leave the page: **adb** in the sidebar has a dot meanwhile, and a
  notification says when it's done if you're in another window. You can also pause the output, show only the lines
  with a text in them, and save all of it to a file. Thanks to [@s-shahriar](https://github.com/s-shahriar) for the
  idea ([#1804](https://github.com/thtbee/nectarlink/issues/1804)).
- **Your phone's battery and what's playing in your own desktop panel.** With **Local automation API** on,
  `nectarlink-agent widget --follow` prints them as they change, for Waybar and other panels that show a command's
  output, and it can ring the phone, send the clipboard, and play or pause. It's also what the widget for KDE
  Plasma uses. Thanks to [@Jan-Jaap-blip](https://github.com/Jan-Jaap-blip) for the idea
  ([#1540](https://github.com/thtbee/nectarlink/issues/1540)).
- **Elevated can stay on when the Wi-Fi drops,** so what you copy on the phone still reaches your PC. If you set it up
  through Wireless debugging, turn on **Keep Elevated on without Wi-Fi** in **Settings › Power and permissions**. It
  turns on USB debugging, without which Android stops Elevated along with Wireless debugging. After a phone restart or
  a NectarLink update, Elevated needs Wi-Fi to start ([#1791](https://github.com/thtbee/nectarlink/issues/1791)).
- **Start with an empty history.** Turn on **Settings › Storage and privacy › Start empty** and NectarLink deletes
  the clipboard history, transfer history, chats and Timeline each time it starts, and on the PC the notification
  history too, also after a restart or a crash. Choose which of them go. Pinned clips, files and what hasn't been
  sent yet stay. Each device has its own switch, off by default. Thanks to
  [@s-shahriar](https://github.com/s-shahriar) for the idea
  ([#1810](https://github.com/thtbee/nectarlink/issues/1810)).
- **Encrypt this PC's key with your keyring on Linux:** GNOME Keyring, KWallet or KeePassXC, and through it
  the clipboard and notification history. Off by default, in **Settings › Storage and privacy › This PC's
  key**. The keyring then has to be unlocked at each start, also if you sign in without a password, and
  0.1.7 can't open the key. Thanks to
  [@TheGeekyM](https://github.com/TheGeekyM) ([#189](https://github.com/thtbee/nectarlink/pull/189)).
- **No double notifications from apps that are open on your PC too.** Set WhatsApp, Telegram, Discord
  or another chat app to **Not when open on PC** in **Settings › Notifications**, and its phone
  notifications don't pop up or make a sound while its PC version runs. They stay in the list, and
  calls and one-time codes still come through. Thanks to [@Rokxah](https://github.com/Rokxah) for the
  idea.
- **A to-do list on the Desk clock.** Tap the clock, then **Tasks**. Give a task a time and the phone
  reminds you, or rings until you stop it. Tasks stay on your phone. Thanks to
  [@hichamb1](https://github.com/hichamb1) for the idea
  ([#1470](https://github.com/thtbee/nectarlink/issues/1470)).
- **Ring, notification and alarm volume and automatic brightness from the PC,** in **Sound and
  display** ([#1447](https://github.com/thtbee/nectarlink/issues/1447)).
- **Put pinned apps in your own order** on the Apps page: drag them, or pick **Move left** or **Move
  right** in an app's menu. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1623](https://github.com/thtbee/nectarlink/issues/1623)).
- **Hide an app on all your phones at once.** Turn on **Hide the same apps on all phones** in the Apps
  page's **More** menu. Off by default. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1628](https://github.com/thtbee/nectarlink/issues/1628)).
- **The same pinned apps on all your phones,** in the same order. Turn on **Pin the same apps on all
  phones** in the Apps page's **More** menu. Off by default. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#1628](https://github.com/thtbee/nectarlink/issues/1628)).
- **Write chat notes while your other device is away.** They wait in the chat, with a small clock, and go
  out in order when it connects, also after a restart. You can still change or delete them until then.
  Thanks to [@kedar284](https://github.com/kedar284) for the idea
  ([#698](https://github.com/thtbee/nectarlink/issues/698)).
- **See the files that wait in the chat, and cancel them there.** They stand where you added them. Of several
  sent together you can cancel one, and the others still go. Thanks to
  [@kedar284](https://github.com/kedar284) for the idea
  ([#698](https://github.com/thtbee/nectarlink/issues/698)).
- **Copy a chat note with one tap** on the phone, or from its notification on the phone and the PC. **Select
  text** in a message's menu on the phone copies a part of it. Thanks to
  [@kedar284](https://github.com/kedar284) for the idea
  ([#698](https://github.com/thtbee/nectarlink/issues/698)).
- **Hidden and turned-off apps have groups of their own** on the Apps page, after **All apps**, while they're
  shown. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1745](https://github.com/thtbee/nectarlink/issues/1745)).
- **Pick your PC's sound output on the phone, and set each one's volume.** Tap the output's name under the PC's
  volume on Home or in **Deck**: a tap on one makes it the default, and its slider changes only its own
  volume. On a Mac too. Both need this version. Thanks to [@EvanSunde](https://github.com/EvanSunde) for the idea
  ([#1731](https://github.com/thtbee/nectarlink/issues/1731)).
- **See the battery of every connected device** in the device list at the bottom of the sidebar and when you rest
  the pointer on the tray icon. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1019](https://github.com/thtbee/nectarlink/issues/1019)).
- **Back up a phone's contacts** to a vCard file on the PC, beside texts and calls. Off by default; the
  phone's Contacts app can import the file. Thanks to [@liuyixin0302](https://github.com/liuyixin0302)
  for the idea ([#1591](https://github.com/thtbee/nectarlink/issues/1591)).
- **Shortcuts for the phone beside your PC:** take the mouse there and back, turn a side on or off, or
  lock the phone. Set them in **Settings › Shortcuts and rules**; **Page Up** and **Page Down** scroll
  the phone. Thanks to [@hichamb1](https://github.com/hichamb1) for the idea
  ([#1411](https://github.com/thtbee/nectarlink/issues/1411),
  [#1633](https://github.com/thtbee/nectarlink/issues/1633)).
- **Type on the PC beside yours in its own keyboard language.** Switch the language there and your keys
  follow, with its accents and input methods. Both PCs need this version; a Mac still gets your own
  layout. Thanks to [@ildrosos](https://github.com/ildrosos) for the idea
  ([#1450](https://github.com/thtbee/nectarlink/issues/1450)).
- **Pick which key is which on a Mac beside your PC.** Under **Keys on that Mac** in **Settings ›
  Control**, Ctrl, Win and Alt stay as on Windows, sit where they do on a Mac's keyboard, or are your
  own picks. Thanks to [@ManuZhu0728](https://github.com/ManuZhu0728) for the idea
  ([Discussion #432](https://github.com/thtbee/nectarlink/discussions/432)).
- **The laser dot shows on Hyprland, KDE Plasma, Sway and Niri.** Nectar Island and the Shelf dock at
  the screen's edge there too, clear of your bar, in every Linux download. Window rules you made for
  them no longer apply; `NECTARLINK_DISABLE_LAYER_SHELL=1` brings the regular windows back. Thanks to
  [@fadlullah07](https://github.com/fadlullah07) for the report
  ([#1051](https://github.com/thtbee/nectarlink/issues/1051)).
- **Ask the phone to share its files, from the PC.** When it doesn't yet, the **Files** view has **Ask on phone**,
  and a notification on the phone opens the right switch.
- **The phone's camera starts when an app opens NectarLink Webcam,** and stops when the last one closes
  it. Turn it on in **Settings › Camera** on Windows; the phone asks first, unless you let this PC start
  its camera without asking. Thanks to [@biswassudipta05](https://github.com/biswassudipta05) for the
  idea ([#1665](https://github.com/thtbee/nectarlink/issues/1665)).
- **Use NectarLink's own screens from the PC when the phone's screen is broken.** They take taps from a
  PC that has USB debugging access to the phone, over a cable or Wireless debugging. Thanks to
  [@princemalikxp](https://github.com/princemalikxp) for the report
  ([#1699](https://github.com/thtbee/nectarlink/issues/1699)).
- **Elevated works when Shizuku was started with root.** NectarLink's helper doesn't run as root then, but with the
  rights `adb` has.
- **Turn off other devices' battery alerts on the phone.** **Settings › Battery and background › Other
  devices' battery alerts** is the switch for "fully charged" and low battery alerts about your PCs and
  other devices. On by default. Thanks to [@mikiyasmechalo](https://github.com/mikiyasmechalo) for the
  report ([#1693](https://github.com/thtbee/nectarlink/issues/1693)).
- **A Touchpad tile for Deck:** tap it and a small touchpad opens over Deck to move the pointer, click or
  scroll, and its **X** takes you back to the same page. Add it in **Deck** on the PC. Thanks to
  [@hichamb1](https://github.com/hichamb1) for the idea
  ([#1704](https://github.com/thtbee/nectarlink/issues/1704)).
- **Read a whole clip on the Shelf** before you paste it: click one of several lines, or a line
  that's cut off, and it opens in place. A long one scrolls inside, and a double-click still pastes. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#1695](https://github.com/thtbee/nectarlink/issues/1695)).
- **Choose which folders AI agents can send files from.** For any other file, NectarLink asks you first. The
  list is in **Settings › AI agents**; agents you had always allowed to send files ask again.
- **Left to right with Arabic and Persian.** Pick **Left to right** under **Direction**, below the
  language in **Settings › General** on the PC and **Settings › Appearance** on the phone, and menus
  and buttons start on the left. Texts still read right to left. Thanks to
  [@amirwolf5122](https://github.com/amirwolf5122) for the idea
  ([#1696](https://github.com/thtbee/nectarlink/issues/1696)).
- **What's new is in Simplified Chinese** when the app is
  ([#1164](https://github.com/thtbee/nectarlink/issues/1164)).
- **Setup on the phone moves on by itself** once you allow a permission.
- **Answer, silence or decline a ringing call from Home and Calls** on the PC.
- **Animations move at your screen's refresh rate** on Windows. Turn it off in
  **Settings › Appearance**.
- **Choose what to share while you set up,** before you pair your phone.
- **Smaller phone updates.** Each release now also has an APK for just your phone's processor, about
  half the size. NectarLink picks the right one when it updates.
- **The Timeline and Clipboard history have pages of their own on the phone,** and copied text that
  looks like a password stays hidden until you tap it.
- **Swipe back on the phone to see where you're going,** on every screen. The page follows your finger, as it
  does between Android's own screens.
- **Make your own Automations:** choose what happens on the phone and what the PC does.
- **Limit an AI agent to the devices you choose,** and see which device a request reaches before you
  allow it.
- **Hide pages from the sidebar.** In **Settings › Appearance › Sidebar pages › Edit pages**, or
  **Reorder pages…** from a right-click in the sidebar, each page has a switch. Turn it off and the
  page's button leaves the sidebar, keeping its place for later; the page still opens from the
  Command palette and links. **Home** and **Settings** always stay. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#1608](https://github.com/thtbee/nectarlink/issues/1608)).
- **Choose the folder for received files on the phone,** also on an SD card. **Settings › Files and photos ›
  Save received files in** opens Android's folder picker. If the folder can't be used, files go to
  `Download/Nectarlink` and the phone tells you. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1773](https://github.com/thtbee/nectarlink/issues/1773)).
- **Reduce motion inside NectarLink.** **Settings › Appearance › Reduce motion** has **System**,
  **On** and **Off**. **System** keeps following Windows, macOS or your Linux desktop, and on KDE
  Plasma it now follows **Animation speed** too, when set to **Instant** or slowed down. **On** and
  **Off** decide for NectarLink alone. Thanks to [@sdqfrmnsyh](https://github.com/sdqfrmnsyh) for
  the idea ([#1605](https://github.com/thtbee/nectarlink/issues/1605)).
- **Hide the tray icon.** Turn on **Settings › General › Hide tray icon** (**Hide menu bar icon**
  on a Mac) and NectarLink's icon leaves the system tray or menu bar while NectarLink keeps
  running. Open the window from the Start menu or your app launcher, by starting NectarLink again,
  or on a Mac from the Dock. **Show Nectar Island** is in the Command palette too. Off by default.
  Thanks to [@Stryker-v-zakone](https://github.com/Stryker-v-zakone) for the idea
  ([#1514](https://github.com/thtbee/nectarlink/issues/1514)).
- **Move an app's voice chat to your PC.** On Windows and macOS, the **Calls** page has a **Voice
  chats** card: click **Find voice chats**, then **On PC** beside a game party or a chat app on your
  phone, to hear it on the PC's speakers and talk through its microphone. **Back to phone** gives it
  back, and it goes back by itself when the app leaves the chat. Needs Elevated on Android 13 or
  newer. Thanks to [@EQQX0](https://github.com/EQQX0)
  ([#1434](https://github.com/thtbee/nectarlink/pull/1434)).
- **Open a text or call from the notification list in NectarLink.** Turn on **Settings ›
  Notifications › Open texts and calls here**, and clicking a text in **Notifications** or on
  **Home** opens its conversation in **Messages**, and a call opens the **Calls** page, instead of
  the phone's app in a window. Anything else still opens the phone's app. Thanks to
  [@farfromrefug](https://github.com/farfromrefug)
  ([#1512](https://github.com/thtbee/nectarlink/pull/1512)).
- **Your PC's mouse and keyboard can go over to a Mac.** In a Windows PC's **Settings › Control**, click **Arrange…**
  on the Mac's card and drag it to the edge it sits at. Push the mouse past that edge, and it moves, clicks and types
  on the Mac. The first time, the Mac asks you to let NectarLink use its mouse and keyboard, with a button that opens
  the right list in System Settings.
- **Reorder the page buttons in the sidebar.** Drag a page button (or press and hold it, then drag)
  to put **Notifications**, **Messages**, **Calls**, **Photos**, **Apps**, **Deck** and **Guide**
  in your own order; **Home** stays first and **Settings** stays last. The other buttons slide aside
  and show where it will land. You can also move a focused button with `Alt+Up` and `Alt+Down`
  (`Option` on a Mac), right-click a button in the rail, or open **Edit pages** and **Reset
  order** in **Settings › Appearance › Sidebar pages**. The order stays across restarts in every
  theme. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1062](https://github.com/thtbee/nectarlink/issues/1062)).
- **Use a controller attached to your phone on the PC, and hide on-screen controls.** A USB-C clip-on controller (such
  as a Backbone, Razer Kishi or Redragon) or a Bluetooth gamepad connected to your phone now works as the PC's Xbox
  controller in **Gamepad** and while you view the PC's screen, with its sticks and triggers, and its Back and Home
  buttons no longer close the screen. **Gamepad** and the PC's screen in full screen have **Hide controls**, with a
  faint handle at the top edge to bring them back, and there's a setting, **Hide gamepad buttons when a controller is
  connected**, under **Settings › Screen and control** on the phone. It works with a Windows PC that has ViGEmBus, or a Linux PC.
  Thanks to [@ehsanishappytoflow-web](https://github.com/ehsanishappytoflow-web) for the idea
  ([#1308](https://github.com/thtbee/nectarlink/issues/1308)).
- **Bring NectarLink back if your phone closes it in the background.** On phones that still kill
  NectarLink in the background (such as OnePlus and ColorOS), the Elevated helper now watches for
  NectarLink closing unexpectedly and starts its connection service again, waiting longer between
  tries (5 seconds, 30 seconds, 2 minutes, then every 10 minutes, up to 10 tries). It stays off
  when you quit NectarLink, stop it in Android's list of active apps or its Settings, turn off **Run in the background**,
  or use **USB only**. Turn it on or off in **Settings › Power and permissions › Elevated › Bring
  NectarLink back if the phone closes it** (on by default once Elevated is set up). Thanks to
  [@yibanm](https://github.com/yibanm) for the idea
  ([#1165](https://github.com/thtbee/nectarlink/issues/1165)).
- **Drag with the left mouse button to scroll the phone's screen.** Under **Settings › Control**,
  turn on **Drag with left button to scroll** on a phone set to **Beside this PC** (off by default)
  so holding the left button and dragging scrolls like a finger swipe while short clicks still work
  as usual. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1070](https://github.com/thtbee/nectarlink/issues/1070)).
- **Choose how long to push against the screen edge before the mouse moves over.** Under
  **Settings › Control**, each device set to **Beside this PC** now has an **Edge delay** slider
  from **Instant** (0 s) up to 2.0 s (default: 0.2 s). Instant crossing still requires a deliberate
  move into the edge or a brief steady push so stray brushes along the border don't trigger it.
  Thanks to [@hichamb1](https://github.com/hichamb1) for the idea
  ([#1411](https://github.com/thtbee/nectarlink/issues/1411)).
- **Choose where along the screen edge the mouse crosses to a device beside this PC.** In **Settings › Control ›
  Arrange…**, each device has **Where the mouse crosses**: the **Whole edge**, or its **Top**, **Middle** or
  **Bottom** (**Left**, **Middle** or **Right** above and below a monitor). For a part of the edge, the device's card
  in **Settings › Control** has **Zone height** or **Zone width** (15%, 25%, 50% or 75%). The part you pick lights up
  for a moment, so you can see where it is. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1462](https://github.com/thtbee/nectarlink/issues/1462)).
- **Rotate photos in the PC photo viewer.** The **Photos** viewer now has **Rotate left** (`Ctrl+L` or `[`) and
  **Rotate right** (`Ctrl+R` or `]`), which turn a photo by 90° and keep your zoom. The next photo opens the normal
  way up. Files on the phone are never changed; a rotated JPEG you save or copy to the PC stays rotated, with no loss
  of quality. Thanks to the reporter of [#1503](https://github.com/thtbee/nectarlink/issues/1503).
- **A right-click menu on Nectar Island.** Right-click the pill for actions matched to what it's
  showing (playback and sound controls for media, call controls, open or cancel for transfers, open
  or dismiss for alerts), **Hide for 1 hour**, or **Island settings…**, and bring a hidden Island
  back from **Show Nectar Island** in the tray menu; a new incoming call always shows again. Thanks
  to [@jed84](https://github.com/jed84) for the idea
  ([#1507](https://github.com/thtbee/nectarlink/issues/1507)).
- **Images you copy on your phone sync to your PC automatically.** With Elevated running and
  clipboard sharing on, copying a picture in any Android app sends it straight to your connected
  PCs' clipboards, the same way copied text already does. Images over 20 MB are skipped with a
  notice, and screenshots sent by **Copy screenshots to PC** aren't sent twice. Thanks to
  [@vchina0909-max](https://github.com/vchina0909-max) for the idea
  ([#1499](https://github.com/thtbee/nectarlink/issues/1499)).
- **Pause phone media when its sound stops playing on the PC.** When your phone's sound stops playing on the PC,
  whether you turn it off on the PC or the phone or the connection drops, NectarLink pauses what was playing on the
  phone so it doesn't suddenly play from the phone's speaker. Calls are left alone. You can turn this off in the
  phone's **Settings › Sound and media › Pause when the sound stops playing on the PC** (on by default). Thanks to the
  reporter of [#1445](https://github.com/thtbee/nectarlink/issues/1445).
- **Ignore patterns and dotfile control for synced folders.** Each folder sync rule in PC
  **Settings › Files › Synced folders** now has an **Ignore patterns** box with gitignore-style
  syntax (`build/`, `*.tmp`, `!keep.me`), one-click preset chips (**Build output**, **Temp and
  caches**, **OS junk**, **Version control**), and an **Include dotfiles** switch (off by default,
  keeping existing rules unchanged). Even with **Include dotfiles** off, you can opt specific
  dotfiles or dot-folders back in using `!` patterns such as `!.env` or `!.rime/`. Both sides apply
  the same rules without requiring a phone update, and a file that becomes ignored stays untouched
  on both devices instead of being deleted. Thanks to [@Ocyss](https://github.com/Ocyss) for the
  idea ([#1489](https://github.com/thtbee/nectarlink/issues/1489)).
- **Pending sends move to the top-right sync icon, with an offline retry limit.** The **Waiting to
  send** banner on Home is gone so the page layout stays put. Items waiting for offline devices now
  show as a count badge on the sync icon in the top-right corner; clicking it opens a panel listing
  pending items per device with cancel, retry and manual sync. A new **Keep trying to send to
  offline devices for** option in **Settings › Clipboard** (**Never**, **1 hour**, **1 day**, **1
  week** or **Until sent**, defaulting to **1 day**) drops expired clips automatically. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#1300](https://github.com/thtbee/nectarlink/issues/1300)).
- **Send a Shelf clip to any device from a pinned Send button or per-device drop zones.** Each clip
  in the Shelf now has a **Send** button next to **Copy** that opens a device menu listing every
  paired device that takes clips, with online devices first, offline devices marked and queued, and
  an **All devices** option when more than one is paired. Dragging a clip (or dropping items into
  the Shelf) shows one drop zone per device at the bottom instead of only the device chosen at the
  top left. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1297](https://github.com/thtbee/nectarlink/issues/1297)).
- **Double-click a Shelf clip to paste it straight into the active window.** Double-clicking a clip in the Shelf now
  copies it, pastes it into the window and field you were working in (using `Shift+Insert` in terminals on Windows and
  Linux X11), and restores your previous text clipboard afterwards if nothing else changed it. On Wayland, or on macOS
  without the mouse and keyboard permission already granted, it falls back to copying only. Turn off **Paste clip on
  double-click** in **Settings › Clipboard › Shelf** to copy only. Thanks to [@jed84](https://github.com/jed84) for
  the idea ([#1414](https://github.com/thtbee/nectarlink/issues/1414)).
- **Save copied images on your phone.** Images copied from your PC now show a **Save** button on
  Android in **Clipboard history**, in **Timeline**, and in the silent notification when an image
  arrives, saving a copy to `Pictures/Nectarlink` so you can share it in apps that do not paste
  images. Turn on **Save copied images automatically** in **Settings › Clipboard** to save them
  without tapping. Thanks to [@jcfun](https://github.com/jcfun) for the idea
  ([#1361](https://github.com/thtbee/nectarlink/issues/1361)).
- **See what's waiting on the app's icon.** The count of texts you haven't read here and missed
  calls you haven't looked at, for every paired phone, now shows on the Dock icon and beside the
  menu bar icon on a Mac, as a number on the launcher entry (where the dock supports it, as GNOME's
  Dash to Dock and KDE Plasma do) and a dot on the tray icon on Linux, and as a dot on the taskbar
  button and the tray icon on Windows. It's on by default; **Settings › Notifications › Badge on
  the app icon** turns it off. The dot on the taskbar button is a small one, so the icon stays in
  view. Thanks to [@farfromrefug](https://github.com/farfromrefug).
- **See your PC's webcam on your phone.** On a Linux PC with a webcam, the phone's **Webcam**
  screen now goes both ways: pick **PC → Phone** and tap **View PC webcam** to watch it over the
  same encrypted connection, at home or away. The PC asks the first time, and **Share PC webcam to
  phone** in PC **Settings › Camera** keeps it allowed; it's a permission of its own, apart from
  sharing the screen. It's view only and without sound, and the camera is on only while the phone
  shows it. NectarLink's own virtual webcam (the phone's camera on the PC) is never the one shared.
  Both apps need this version. Thanks to [@lsgrrd](https://github.com/lsgrrd)
  ([#1481](https://github.com/thtbee/nectarlink/pull/1481)).
- **Start the webcam and switch its source from Home.** The **Phone as webcam** tile in the quick
  actions starts the source you chose last and says which one it is. Its corner button picks
  another and starts it: the phone's camera or screen, a window on this PC, or a video file. While
  the webcam runs, the **Webcam** card on Home has the same menu on its source button, and a window
  or video file shows there too. **Settings › Camera** keeps every option. Thanks to
  [@pawanwashudev-official](https://github.com/pawanwashudev-official) for asking
  ([#1351](https://github.com/thtbee/nectarlink/issues/1351)).
- **Share folders and text by QR code.** Next to **Choose files**, **Folder** shares a whole folder,
  which the other device downloads as one ZIP file, and **Text** shares what you type or paste,
  shown on the page with **Copy**. The other device still needs only a browser on the same network,
  and the link keeps its code, its time limit and the local network. If a file in a shared folder
  changes or goes while its ZIP downloads, the download fails and has to be started again. Thanks to
  [@pawanwashudev-official](https://github.com/pawanwashudev-official) for asking
  ([#1351](https://github.com/thtbee/nectarlink/issues/1351)).
- **Drag files and folders out of the phone's Files view.** Drag them from the Files view of the
  Photos page to the desktop or any folder. NectarLink brings them over first, with a progress bar
  and **Stop**, and the drag goes on as soon as they're here. Thanks to the reporter of
  [#1389](https://github.com/thtbee/nectarlink/issues/1389).
- **Share the PC's screen to the phone at 1440p and 90 fps.** The PC's screen on the phone now also
  offers 1440p, and 90 fps on phones whose screen runs at 90 Hz or more. The defaults stay as they
  were. Thanks to [@w-rakeeb](https://github.com/w-rakeeb) ([#1484](https://github.com/thtbee/nectarlink/pull/1484)).
- **Reorder pinned clips in every Shelf filter.** Drag pinned clips by their handle, or use
  **Move up** and **Move down**, in **Text**, **Links** and **Images** as well as **All**, keeping
  one consistent pinned order across every view. Thanks to [@jed84](https://github.com/jed84) for
  the idea ([#1393](https://github.com/thtbee/nectarlink/issues/1393)).
- **Collapse and expand the Shelf's Pinned section.** Click the **Pinned** title or the chevron
  beside it to fold pinned clips away and make more room for recent clips; the Shelf remembers
  whether it is open or folded across reopens and restarts. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#1386](https://github.com/thtbee/nectarlink/issues/1386)).
- **Hide apps from the Apps page.** Right-click an app in **Apps** and choose **Hide from this
  page** to leave it out of the list, **Pinned** and **Recent**; it stays on the phone. **More ›
  Show hidden apps** brings them back to show them again. **More › Show turned-off apps**, on by
  default, can leave out apps turned off on the phone. Both are kept for each phone. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#1606](https://github.com/thtbee/nectarlink/issues/1606)).
- **Incognito for a while.** Turning on incognito from the Shelf asks for how long: **For 15
  minutes**, **For 1 hour**, or **Until I turn it off**. The Shelf and **Settings › Clipboard** say
  how many minutes are left, and incognito ends by itself when the time is up, even after a restart.
  Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1611](https://github.com/thtbee/nectarlink/issues/1611)).
- **Export and import your settings.** **Settings › General › Settings file** saves your settings
  to a JSON file and brings them back on another PC or after a reinstall. Importing says how many
  settings change and what it leaves out, and asks first; a file it can't read changes nothing.
  Your phones, this PC's folders and devices, passwords and access for other programs stay out of
  the file, and an import never turns on password copying, file access or USB debugging: it names
  what it left for you to change. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#1607](https://github.com/thtbee/nectarlink/issues/1607)).
- **Another PC's mouse reaches all of a PC's monitors,** not only the main one. The PC with the
  monitors needs this version, and X11 if it's on Linux. Thanks to
  [@ildrosos](https://github.com/ildrosos) for the idea
  ([#1450](https://github.com/thtbee/nectarlink/issues/1450)).
- **Phone as microphone on Home:** start and stop it from **Phone controls**, beside **Speaker** and
  **Video**. If you've arranged Home, add it in **Customize**. Thanks to
  [@jimbodetritus](https://github.com/jimbodetritus) for the idea
  ([#1658](https://github.com/thtbee/nectarlink/issues/1658)).
- **The player's icon and the song's cover in your Discord status.** It says "Listening to Firefox", or
  whichever player it is, with that player's icon in the corner. To have the song's cover as the picture,
  turn on **Show the song's cover** under **Show what's playing in Discord**. It's off by default,
  because NectarLink sends the title and artist to MusicBrainz to find the cover. Thanks to the person on
  Discord who asked.
- **The phone app lists what it's made with.** **Settings › Help and about › Licenses** has NectarLink's own
  license and where its source is, then every font, icon set and library in the app with its license in full.
  It works offline.
- **Play the phone's videos in Photos,** without copying them first. A video starts right in the viewer and is
  read from the phone as it plays: jump around in it, change the volume, or watch it in full screen. Nothing
  is saved on the PC. **More › Open in the default player** still copies it to your own player. On
  Windows, HEVC videos need Microsoft's HEVC Video Extensions; on Linux it takes your distribution's FFmpeg.
  Both the PC and the phone need this version. Thanks to [@princemalikxp](https://github.com/princemalikxp) for the idea
  ([#1716](https://github.com/thtbee/nectarlink/issues/1716)).
- **An Update button at the top of the PC app** while a new version waits. With **Install updates automatically**
  off, a notification pops up too, once for each version. With it on, only when the update has waited for a day.
- **Open a received file from its notification.** On the phone it has an **Open** button beside **Show in folder**.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1871](https://github.com/thtbee/nectarlink/pull/1871)).
- **A widget for KDE Plasma 6,** in a panel or on the desktop. It shows the phone's battery at a glance; click it
  for each paired device, to ring it or send it the clipboard. Drop files on it to send them, or copy them
  and press **Ctrl+V** there. Choose which device the panel shows, and what's in it. Turn on **Local automation
  API** in **Settings › Connection**, then right-click the panel, pick **Add or Manage Widgets…** and drag
  **NectarLink** onto it. With the AppImage,
  [install its file first](https://github.com/thtbee/nectarlink/blob/main/docs/guide/desktop-surfaces.md#on-kde-plasma).
  Thanks to
  [@Jan-Jaap-blip](https://github.com/Jan-Jaap-blip) for the idea
  ([#1540](https://github.com/thtbee/nectarlink/issues/1540)).

### Changed

- **Smooth animations across the PC app.** Pages come from the way you went in the sidebar and its marker slides
  along, menus open out of the place you clicked, and when a notification goes the others close the gap. You can click
  on at any moment. With reduced motion, energy saver, Remote Desktop or no graphics card, things only fade.
- **One line at the top of the PC app.** Your devices sit beside the page's title, the window's buttons are smaller,
  and every page starts higher up. In a small window, the devices that don't fit are behind a button such as **+2**.
- **Apps and Deck are easier to tell apart.** Apps now has three shapes for its icon and Deck has nine dots, on the PC
  and on the phone. They were two sets of squares that looked almost the same.
- **A PC you pair from now on asks on the phone** before it sees the screen or opens an app in a window. Tap **Always
  allow this PC** once and NectarLink doesn't ask about that PC again; Android itself may still ask. PCs you've
  already paired stay as they are.
- **The phone's gamepad is redesigned.** Its buttons have shapes of their own, lie where your thumbs are on small
  phones and tablets, and show every press. Slide your thumb between two of **A B X Y** to hold both, to run and jump.
  Tap the PC's name at the top for its size, vibration and triggers that press partway. When the PC is gone the pad
  turns to outlines, and goes on by itself when it's back.
- **Files go faster over Wi-Fi,** most of all where the signal drops packets.
- **Updates still arrive when GitHub can't be reached.** The PC and phone apps then get them from the project's own
  second address, `downloads.nectarlink.org`, with the same signature and checksums. GitHub is always asked first.
  The install command for Linux does the same, and [nectarlink.org/download](https://nectarlink.org/download#mirror)
  lists the files there for a download by hand.
- **Set up Elevated with a USB cable:** the steps on the phone now say how, and the **Apps** page on the PC has a
  button to get adb when it's missing ([Discussion #1840](https://github.com/thtbee/nectarlink/discussions/1840)).
- **The phone says who sees its screen, and since when.** The first time each day for each PC that comes with a
  sound, and quietly after that.
- **Files from the PC go straight into Downloads** on phones with Android 11 or newer. They were
  received elsewhere and then copied, which took twice their size in free space. Thanks to
  [@Iaotle](https://github.com/Iaotle) ([#1673](https://github.com/thtbee/nectarlink/issues/1673),
  [#1700](https://github.com/thtbee/nectarlink/pull/1700)).
- **Shorter, clearer texts** in the phone and PC apps, in every language. The Features guide on the phone is much
  shorter too.
- **Unlock with phone waits until the PC has stayed unlocked for 30 seconds** after a restart. If you lock it
  sooner, use your password or PIN once more.
- **Apps you open from the PC no longer pile up in the phone's recent apps** with Android 15 or newer, and on
  some phones with Android 14. Phones that don't allow NectarLink a virtual device, such as some from Xiaomi, keep
  the cards.
- **Sharper app icons on the PC.** The Apps page and the list of a phone's apps to open show them at 96 px, and the
  PC keeps them on its disk, so they're there at once the next time. App windows and new shortcuts use them too.
  Both apps need this version. Thanks to [@juanyaferox](https://github.com/juanyaferox)
  ([#1795](https://github.com/thtbee/nectarlink/issues/1795),
  [#1789](https://github.com/thtbee/nectarlink/issues/1789)).
- **`nectarlink storage put` no longer replaces a file on the phone.** Add `--force` to replace it. Scripts that
  send a file again under the same name need it now.
- **The phone's keyboard no longer flashes when you click a text field with the PC's mouse.** With the mouse over on
  the phone (**Beside this PC**), the on-screen keyboard is hidden from the start, so the page stays where it was. It
  comes back when the mouse leaves, the connection drops, or the mouse hasn't been used for 2 minutes. Needs
  **Assist** on the phone, and **Hide the phone's keyboard while typing from your PC** in its **Settings › Screen and
  control**, which is off at first on vivo and iQOO phones. Thanks to [@Marigo001](https://github.com/Marigo001)
  ([#1796](https://github.com/thtbee/nectarlink/issues/1796)).
- **Search in Settings finds what you mean.** The best match comes first, and other words work too: *dark mode*
  finds **Mode**, *download folder* finds **Save received files in**. It also looks at the choices a setting has,
  forgives small typing mistakes, and finds words written without spaces, as in Chinese and Japanese.
- **The Command palette (Ctrl+K) finds settings and Chat.** Pick a setting and it opens on its row, which is
  outlined for a moment.
- **Setting up unlock with the phone on Windows says which password it needs:** your account password, not your
  PIN. If you type the PIN by mistake, it tells you. Thanks to [@w-rakeeb](https://github.com/w-rakeeb)
  ([#1749](https://github.com/thtbee/nectarlink/pull/1749)).
- **Chats from apps are encrypted on the PC's disk:** messages, names and pictures. Chats from before this
  version are encrypted in the background after the first start. On Linux the key to them is a file only
  your account can read.
- **A PC's notification history is encrypted on the disk,** with the list of what you cleared and the
  pictures in notifications. The history from before this version is encrypted at the first start, and
  the plain file is removed. On Linux the key to it is a file only your account can read.
- **A tidier pairing window on the PC.** The code is larger and stays where it is when a phone asks to pair,
  what's in the way fits in one line under it, and **Pair nearby** and **Install over USB** are always in sight.
- **Home closes up columns no card uses** on the PC, so hiding the last card on one side leaves no gap.
  **Customize** still shows them all. Thanks to [@pederbe](https://github.com/pederbe)
  ([#1622](https://github.com/thtbee/nectarlink/pull/1622)).
- **App clones show their own name or a number,** so two copies of an app are easy to tell apart. Thanks
  to [@yiriyangguang](https://github.com/yiriyangguang) for the idea
  ([#1513](https://github.com/thtbee/nectarlink/issues/1513)).
- **The phone says when it's Android that asks** before sharing its screen, and Assist rests while no PC
  uses the phone ([#1420](https://github.com/thtbee/nectarlink/issues/1420)).
- **The Shelf opens with less work:** it builds only the clips near the screen. Thanks to
  [@jed84](https://github.com/jed84) for asking
  ([#1391](https://github.com/thtbee/nectarlink/issues/1391)).
- **The Shelf reopens faster on Windows:** for half an hour after you close it, its window is kept ready,
  hidden and without your clips. Thanks to [@jed84](https://github.com/jed84) for measuring it
  ([#1391](https://github.com/thtbee/nectarlink/issues/1391)).
- **Synced folders can be checked every 5 seconds.** It uses more of the phone's battery, and slows down
  for big folders and on battery saver. Thanks to [@liuyixin0302](https://github.com/liuyixin0302) for
  the idea ([#1599](https://github.com/thtbee/nectarlink/issues/1599)).
- **After Wake, the phone says when the PC may be waiting for sign-in**
  ([#1291](https://github.com/thtbee/nectarlink/issues/1291)).
- **The call card says why there's no On PC button** when a phone doesn't let apps reach a call's sound
  ([#1431](https://github.com/thtbee/nectarlink/issues/1431)).
- **Fewer questions on the phone.** Android's own prompts for notifications and your local network come
  straight away. The Google Play version says what it shares on the card itself, without a dialog.
- **Going back to 0.1.7 needs a copy of your data.** This version changes NectarLink's database, and 0.1.7 can't open
  it afterwards. The PC app keeps one from before the update for 30 days, or until you unpair a device or use **Clear
  everything**. How to use it is in the
  [guide](https://github.com/thtbee/nectarlink/blob/main/docs/guide/troubleshooting.md#going-back-to-an-older-version).
- **Choose which devices see this PC's folders.** If you use **Your PC in your pocket**, turn on **See
  this PC's folders** for each of your devices in **Settings › Files**: it's off until you do. Your
  devices can look at and download files there, but no longer change them.
- **Files from your phone open read only,** and documents and media only. Save anything else to the PC
  first.
- **NectarLink asks which device gets what you share from another app** when more than one is paired.
- **Questions from your devices come one at a time,** with **Allow once** first.
- **Your PC always shows when a phone is viewing its screen or webcam,** with a button to stop.
- **Pairing from a link compares a code on both devices.**
- **While you're away from a PC, new texts, calls and photos stay on your phone too,** if you hide
  notifications while away.
- **Click a Deck tile to run it.** The pencil edits it.
- **The mirror window has one short toolbar,** with the rest under **More**.
- **Bloom's surfaces are easier to tell apart,** Graphite no longer writes its headings in capitals,
  and Windows high contrast is followed.
- **The Messages badge counts conversations,** and messages sent together share one time.
- **The sound boost for phone speakers is a setting,** off by default.
- **NectarLink lets go of the memory of large pages** a few minutes after you leave them.
- **New installs start with the Bloom theme** on the phone.
- **Automations can be for one phone,** or for any.
- **Lock on disconnect waits** until the phone stays away and nobody is typing.
- **NectarLink asks before sending to a LocalSend device without encryption.**
- **A device that removed yours now says so,** so you know to pair again or remove it.
- **The lock screen tile speaks all the app's languages.**
- **The Shelf uses pointing-hand and grab cursors for clips and pin handles.** Hovering over a clip
  shows a pointing hand, hovering over a pinned clip's drag handle shows an open hand instead of a
  resize arrow, and dragging it shows a closed hand. Thanks to [@jed84](https://github.com/jed84) for
  the idea ([#1376](https://github.com/thtbee/nectarlink/issues/1376)).
- **Updated background battery steps for Infinix, Tecno and itel phones.** Android Settings and the
  PC's Connection Doctor now include the second battery switch on XOS and HiOS (**Settings › Battery
  › Power Consumption Ranking › NectarLink › Power Consumption Behavior Control › No Restrictions**),
  which keeps NectarLink connected after the screen turns off.
- **The PC's screen on the phone has its controls as icons under the picture.** Upright, the
  buttons sit in a bar of icons below the PC's screen instead of a row of text, with sending the
  phone's clipboard and full screen beside them, and nothing covers the top of the picture. Full
  screen now turns with the phone, upright too, and a rotate button turns it the other way. A
  zoom in full screen can fill the black beside the picture. **Screen** opens a list of the PC's
  screens to pick one. Thanks to [@lsgrrd](https://github.com/lsgrrd).
- **Files shared from another app on the phone are no longer copied first,** which took their size in
  free space again. That's now only done when they have to wait, for the PC or for other files. If the
  app is closed halfway, it says that the file has to be shared again. Thanks to
  [@Iaotle](https://github.com/Iaotle) ([#1674](https://github.com/thtbee/nectarlink/issues/1674),
  [#1701](https://github.com/thtbee/nectarlink/pull/1701)).
- **A crash inside another program's code says so.** Windhawk, RivaTuner Statistics Server, Discord and Steam load
  a file of theirs into other programs. When NectarLink closes because of one, the crash card names it instead of
  asking for a report ([#1736](https://github.com/thtbee/nectarlink/issues/1736)).
- **Add folder starts with no phone folder picked.** **DCIM/Camera** was picked for you, so it could sync without
  you noticing ([#1717](https://github.com/thtbee/nectarlink/issues/1717)).
- **Updates of the PC app arrive sooner.** On Windows, with **Install updates automatically** on, a new version is
  downloaded as soon as it's found, not over a metered network. A quiet moment then only installs it, and **Update** has it at
  once. A quiet moment is now 5 minutes without anyone at the PC, or a minute when it's locked. Opening the window
  looks for a new version too.
- **The Shelf's latest photo and screenshot are sent with their Send button.** Flicking one up no longer sends it: any
  drag takes it out of the Shelf, to drop where you like.

### Fixed

- **Switching pages on the PC no longer stutters.** The new page is drawn in full before anything moves.
- **Pairing gets through more often, and says what's wrong when it can't.** The phone tries for longer,
  tells you if it's on another network or the PC's firewall is in the way, and tries again without a new
  scan. The PC's pairing screen says when its firewall keeps phones out, with a button to allow
  NectarLink ([#1204](https://github.com/thtbee/nectarlink/issues/1204),
  [#1088](https://github.com/thtbee/nectarlink/issues/1088)).
- **NectarLink says when Android blocks its network or a phone on a cable isn't ready.** With an always-on VPN off, the
  phone blamed the PC when pairing failed. It now says so, with a button to the VPN settings, or to App info for
  GrapheneOS' Network permission. The PC's Connection Doctor says when the phone hasn't allowed USB debugging or
  Windows has no driver for it.
- **A USB cable is used as soon as it's plugged in.** NectarLink said USB, but files went on over Wi-Fi until you
  disconnected and connected again. With USB debugging set up on the phone, the connection now moves onto the cable as
  it is, and back to Wi-Fi when you unplug it, without going offline, so transfers keep going. Both devices need 0.1.8
  for that ([#1868](https://github.com/thtbee/nectarlink/issues/1868),
  [#1877](https://github.com/thtbee/nectarlink/issues/1877)).
- **NectarLink says USB only when the cable carries the connection.** With an older version on the other device, it can
  stay on Wi-Fi with the cable in. Home and Connection Doctor said USB all the same
  ([#1876](https://github.com/thtbee/nectarlink/issues/1876)).
- **A mirrored screen and app windows go on when you pull the cable.** With Elevated started through the cable, the
  picture stands still for a few seconds, until Elevated has started through Wireless debugging, Shizuku or root, and
  goes on in the same window. An app in a window starts again. On a phone where Elevated only starts through the
  cable, app windows close and say so, and a mirrored screen usually ends too. Both devices need 0.1.8 for that
  ([#1877](https://github.com/thtbee/nectarlink/issues/1877)).
- **A phone on a cable no longer disconnects every minute** while Wi-Fi is on too. The phone could send over
  the cable while the PC answered over Wi-Fi, and then took the cable for dead, which closed app windows and
  mirroring ([#1692](https://github.com/thtbee/nectarlink/issues/1692)).
- **NectarLink always comes back after an update on Windows.** It now closes only once the update really installs, and
  the PC stays awake until that's done. On a slow PC, in another account, or in a folder with an apostrophe in its
  name, it could stay closed.
- **Update in the notification opens the PC app's window,** which shows how far the update is and says why when it
  fails. With the window closed, a failed one said nothing.
- **An update during a recording of the phone's screen waits until the recording is saved.** On Linux, NectarLink
  could stay closed after it, and on Windows a long recording could be cut off.
- **All contacts, calls and texts are listed.** The PC stopped at the first page the phone had to shorten, and at 5,000
  contacts.
- **Files over a USB cable go faster.** NectarLink lost packets when a fast cable brought more than it could hold for
  a moment, and slowed down. Thanks to [@lxf1992521](https://github.com/lxf1992521), who measured it
  ([#1805](https://github.com/thtbee/nectarlink/issues/1805)).
- **With its screen off, your phone finds its PC again sooner** when the PC was there only for a short while.
- **The phone app is less likely to stop responding while a PC is connected.** At every change of the
  volume, brightness, battery or theme, and each time a PC connected, it asked Android for many settings
  in a row and couldn't take a tap until all had answered. It now asks in the background
  ([#1764](https://github.com/thtbee/nectarlink/issues/1764)).
- **The PC app no longer keeps a CPU core busy on some Windows PCs,** seen on Windows 11 26H2 with AdGuard's network
  filter on. Windows' answer about a network connection was dropped and asked for again without end, and the PC
  didn't hear devices looking for it on the network. Thanks to [@15759928829](https://github.com/15759928829) for
  finding and fixing it ([#1778](https://github.com/thtbee/nectarlink/issues/1778),
  [#1779](https://github.com/thtbee/nectarlink/pull/1779)).
- **An update the PC app has found no longer disappears again for hours.** It did when GitHub served an older copy of
  its update information, as it can in the minutes after a release.
- **The PC app no longer goes a day or more without looking for updates.** One check without internet, as right after
  a start or a sleep, held up the next for 12 hours, and a sleeping PC's time didn't count. Two accounts signed in
  on one PC could also keep an update from ever installing by itself.
- **Photos and videos copied to your PC keep the place they were taken.** Android removed it without a word on most
  phones with Android 10 or later, also for **Photo backup** and **Move**. Open NectarLink on the phone once after the
  update. Until it may read the place, **Move** leaves your photos on the phone. Photos you copied or backed up before
  stay without their place: to get them with it, pick an empty backup folder and use **Back up everything again** in
  **Settings › Photos**.
- **Automatic updates on Windows also install behind a proxy** set for your account, and when the PC is about to
  sleep.
- **A notification no longer throws you out of a full-screen game.** Nectar Island showed for a moment before it knew
  that a game was in front ([#1861](https://github.com/thtbee/nectarlink/issues/1861)).
- **Refresh connects again at once** when a phone's connection kept ending soon, and so does opening NectarLink on a
  phone with nothing connected. It could take two minutes before.
- **NectarLink on the PC says so when it can't start** because the PC has run out of system resources, with a
  button to try again. Before, it closed without a word.
- **An automatic update of the PC app no longer closes it when you've just come back.** It looks again once the
  update is downloaded and right before it installs, and also waits while this PC's mouse is on a device beside it.
- **An automatic update waits while files are copied from or to the phone's folder in File Explorer,** and while a
  folder sync copies. It could stop the copy in the middle once you had left the PC. A copy that hasn't moved for a
  minute no longer holds it up. Windows.
- **The phone goes on looking for updates when Android never finished one,** as when its question was swiped away.
  Before, NectarLink said "Installing" until it was closed. A download that broke off goes on after an hour, not a day.
- **After an update, the phone reconnects by itself also when its first start takes long.**
- **An update from the Linux tarball no longer breaks NectarLink when the disk is full.** The version you have stays
  whole until the new one is there.
- **On openSUSE, a package that did install no longer counts as failed.** With a repository that couldn't be reached,
  the update and `install.sh` said that NectarLink wasn't installed, though it was.
- **An AppImage in a folder with an apostrophe in its name opens again after an update.**
- **On Linux, NectarLink says when you have to install an update yourself,** and opens its page: when it may not
  change its own AppImage, or nothing there can ask for your password. A .deb also waits while the system installs
  its own updates.
- **Other apps freeze far less over the phone's folder in File Explorer.** While a connected phone didn't answer, an
  app that looks through the folders, such as FastStone Image Viewer, stood still for ten seconds at each try. Now
  only the first try waits that long, and the next ones a second, until the phone answers again. Thanks to [@jed84](https://github.com/jed84) for the report
  ([#1850](https://github.com/thtbee/nectarlink/issues/1850)).
- **A program that deletes a whole folder in the phone's folder at once deletes all of it.** Some files could stay on
  the phone, and the folder came back.
- **Uninstalling the PC app takes the phone's folder out of File Explorer.** Its entry stayed behind. Files there that
  never reached the phone are kept.
- **Photos, videos and songs in a folder you delete in the phone's folder go to the phone's trash,** as single ones
  did. They were deleted for good. Restored, they're in the folder above the deleted one. What's in the phone's
  trash no longer shows on the PC as `.trashed-…` files. In File Explorer, Finder and Linux file managers, with All
  files access on Android 11 or later.
- **Moving or deleting a folder in the phone's folder no longer deletes files you never saw there.** File Explorer
  can't show some names, such as `Call 12:30.m4a`, and may not show yet what just came to the phone. Those files
  went with the folder. Now they stay on the phone, and so does a file that was edited there since. A folder with
  such files comes back after you delete it, and can't be moved out of the phone's folder. On a Mac, a folder
  that got a new file meanwhile stays too.
- **With two phones, an app's menu in Apps closes when the page turns to the other phone,** so **Clear storage** or
  **Turn off** can't reach the wrong one. Files you pick in Chat and app files you pick in Apps go to the device you
  chose them for.
- **A reply you're writing to a notification stays** when another message moves it up the list, and says so when the
  app put someone else's chat in its place.
- **A click beside a dialog that's just closing no longer takes back your answer,** for example to the new Settings
  layout. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1882](https://github.com/thtbee/nectarlink/pull/1882)).
- **Searching in Calls starts at the first match,** also after you scrolled down.
- **A conversation the phone couldn't read says so** instead of **No messages**.
- **Windows: a folder you restore in the phone's folder brings its hidden files back to the phone,** those that were
  downloaded to the PC, as long as NectarLink wasn't closed in between.
- **Folder sync leaves the phone's trash alone.** With **Include dotfiles** on, a photo deleted on the phone came to the PC
  as a `.trashed-…` file.
- **In Steam's Game Mode, taps on the PC's screen land where you tap.** In **Control PC › Screen** on Bazzite and
  other Gamescope sessions, a tap clicked wherever the pointer already was. The pointer in the picture now also shows
  when NectarLink was started from Steam, is large enough to see on a phone, and no longer jumps to the corner when it
  hides. A still screen shows right away instead of when something on it changes. Thanks to Salme Bale on Discord for
  the reports ([#1855](https://github.com/thtbee/nectarlink/issues/1855)).
- **In Steam's Game Mode, closing the PC's screen on the phone ends the capture cleanly.** On Bazzite, a PC went dark
  shortly after its screen was closed on the phone. Gamescope has a bug that can crash Game Mode when a program that
  shows its screen just goes away, and NectarLink did that each time. Thanks to Salme Bale for the reports
  ([#1890](https://github.com/thtbee/nectarlink/issues/1890)).
- **The phone app no longer crashes when a menu closes during a back swipe**
  ([#1852](https://github.com/thtbee/nectarlink/issues/1852)).
- **In Russian, the text about Elevated names the right Android versions:** Android 13 and older asks before each
  screen share, unless Elevated uses root.
- **The pairing page on the PC says what a phone shows during setup too.** It named a button that's only there
  afterwards.
- **On a Mac, German, Spanish and French texts show the Mac's own keys,** such as ⌘K instead of Strg+K.
- **On Linux with X11, the packages recommend the libraries that find all monitors and the time since the last
  input.** The Nix package now carries them.
- **When two PCs ask for your phone's screen at once, both questions show.** With NectarLink open, only the first
  one did.
- **After Not now, a PC can't ask again for a few seconds,** and longer each time you say no. For ten minutes its
  question also stays a notification instead of opening over NectarLink.
- **Stop and Close all also end what is only starting.** An app window that was just opening came back after them.
- **When you allow a second PC while another one has your phone's screen, the phone says so,** and the second PC
  stops waiting.
- **A PC with 0.1.7 stops waiting when nobody answers on the phone.**
- **Without Elevated, a PC that needn't ask gets no extra window before Android's own question** once NectarLink may
  record sound. In the Google Play build it stays.
- **Type on phone says what to do when the phone asks first.** It stopped without a word, and ended the phone's sound
  on the PC too.
- **A chat message and a camera request from the same PC stay apart.** Tapping one could open the other.
- **After Stop sharing on the PC, your phone doesn't open its screen again by itself** when the connection comes back,
  nor after another device took it. Tap **Try again**, or open **Screen** again.
- **Two Quick actions widgets for two PCs each send to their own.** Clipboard and Files went to the same PC from both.
- **Pairing again after "Stop reconnecting" makes one connection** instead of sometimes two, so the first thing you
  send right after it arrives.
- **A phone or PC whose app restarted is asked again for its texts, calls and wallpaper,** also when it was back at
  once.
- **"When phone connects" rules no longer run again when only the phone's app restarted.**
- **NectarLink opens on Linux when the graphics driver doesn't work,** as after a driver update without a restart. It
  closed before. It now runs without the graphics card until you open it again, a little slower, and **Connection
  Doctor** says so ([#1838](https://github.com/thtbee/nectarlink/issues/1838)).
- **Control PC works while the PC's mouse is on another device.** What you did on the phone went to the phone,
  tablet or PC beside it. Taps, typing, Deck buttons and the stylus reach the PC now, and its mouse comes back when
  you use it from the phone.
- **A PC's mouse no longer stays behind on another device** when NectarLink restarts on that PC or its Wi-Fi drops for
  a moment. A button it held there could stay down.
- **A second PC's mouse no longer takes over from the first without a word** on a phone or PC that has one already.
  It stays where it is, and NectarLink says why. Two PCs beside each other never swap their mice either
  ([#1807](https://github.com/thtbee/nectarlink/issues/1807)).
- **Unlock with phone no longer says that an account isn't set up** when Windows couldn't tell whether the PC was
  locked.
- **Text in app windows is sharp again on a screen at 100% scaling,** and sharper at 125% and 150%, at the same
  size. **Smoother** and the relay stay as light as before
  ([#1832](https://github.com/thtbee/nectarlink/issues/1832)).
- **Texts no longer show a second time under Google Messages** on the **Messages** page. Chats with RCS messages
  stay ([#1632](https://github.com/thtbee/nectarlink/issues/1632)).
- **Settings says to restart the PC for as long as Windows may still use the camera from before an update,** which
  can't start the phone's camera by itself ([#1665](https://github.com/thtbee/nectarlink/issues/1665)).
- **A pinned phone app opens when NectarLink wasn't running.** It waits for the phone to connect now, and the main
  window stays closed.
- **A PC's screen is sharp on your phone.** A 1920 × 1080 screen went out as 1920 × 1072, so all its text was drawn
  again a little smaller, and softer. Every pixel now goes over as it is, up to 2560 pixels wide. Update the PC
  whose screen you look at.
- **Scroll phone apps from your PC like with a finger.** If the feed scrolls along behind an open comment section,
  turn on **Scroll apps like a finger** in the phone's **Settings › Screen and control**: only what's under the
  pointer moves then. It's off at first, as the plain mouse wheel is smoother. Needs Elevated. Thanks to Del on
  Discord.
- **A file changed on the phone isn't lost when you save it on Linux or a Mac.** If it changed there while you had
  it open on the PC, your save goes into the file and the phone's version is kept beside it. A notification says so.
- **Synced files and downloads go on after a dropped connection.** A large file from the phone in a synced folder,
  or one you get on the phone from **Browse PC files**, goes on where it was instead of starting again or ending.
- **A file that changes while it's copied from the other device no longer arrives as a mix of both versions.** The
  copy fails instead, and you can start it again. A file that only got longer, such as a log, still arrives.
- **A setting you search for in Settings always shows where it is.** With several devices, one that only shows for
  the device beside your PC stayed out of sight. In a narrow window, so did the section of a setting that's hidden.
- **Turning the phone's screen on no longer drops a connection that only needs a moment to wake up.** The same goes
  for waking the PC and for Refresh.
- **When a file can't be read while it's sent, the app says so in your language.** It was in English.
- **The mouse moves more smoothly on a Mac beside your PC.** A Mac's Wi-Fi can pause for a moment about twice a
  second, and the pointer then stood still and jumped. It now catches up smoothly, and a lost packet no longer holds
  up the moves behind it. The same goes for a phone or another PC beside this one. Both need this version. Thanks to
  [@ManuZhu0728](https://github.com/ManuZhu0728), who measured it ([Discussion
  #432](https://github.com/thtbee/nectarlink/discussions/432)).
- **A click on a Mac brings the window forward again on macOS 27,** from the PC beside it and from your phone. A click
  into the page of a window behind another one left it behind, and only its title bar worked. Thanks to
  [@ManuZhu0728](https://github.com/ManuZhu0728) for reporting it ([Discussion
  #432](https://github.com/thtbee/nectarlink/discussions/432)).
- **A shortcut you send to a Mac lets go of its Command, Control, Option and Shift.** After Command+Shift+4, a click in
  the Dock could still count as one with Command and show the app in Finder. Thanks to
  [@ManuZhu0728](https://github.com/ManuZhu0728) for reporting it ([Discussion
  #432](https://github.com/thtbee/nectarlink/discussions/432)).
- **On a Mac, starting at login leaves NectarLink in the menu bar.** Its window opened each time, although **Start at
  login** says otherwise.
- **On a Mac, Cmd+M minimizes the window and Ctrl+Cmd+F fills the screen with it or takes it back.** A window that was
  closed in full screen opens in its own size again.
- **The PC says why a phone's or another PC's mouse stands still** in the window of a program that runs as
  administrator, such as Task Manager. Windows only takes the PC's own mouse and keyboard there. Thanks to
  [@herman925](https://github.com/herman925) for finding it
  ([#1807](https://github.com/thtbee/nectarlink/issues/1807)).
- **Elevated no longer restarts when Wireless debugging goes off while USB debugging is on.** Each time the Wi-Fi
  changed, real touch and sending copies stopped for a few seconds, and a screen turned off from the PC lit up
  ([#1791](https://github.com/thtbee/nectarlink/issues/1791)).
- **On macOS 27, NectarLink leads you to the right permission** for the mouse and keyboard. Apple renamed it in 27.0
  and moved it in 27.3, so the button and texts pointed to a list where NectarLink can't be allowed. If you allowed it
  before, you don't have to do anything.
- **A VPN or proxy in TUN mode, such as Clash, no longer interrupts the PC's sound on the phone.** NectarLink waited
  for its network adapter, up to 3 seconds each time, and sent nothing meanwhile. Sound that waited too long is left
  out now instead of coming late ([#1803](https://github.com/thtbee/nectarlink/issues/1803)).
- **Tecno, Infinix and itel phones stay connected with the screen off,** on Android 14 or later with Elevated running.
  NectarLink was frozen seconds after the screen went off, also with a widget and unrestricted battery use. It now asks
  the phone's own freezer to leave it alone, and turning Elevated off undoes that. Thanks to
  [@fiksofficial](https://github.com/fiksofficial), who found the setting and tested it
  ([#1784](https://github.com/thtbee/nectarlink/issues/1784),
  [#1851](https://github.com/thtbee/nectarlink/issues/1851)).
- **Typing from the PC works on vivo and iQOO phones.** Only the first letter arrived, because these phones hold the
  rest back while their keyboard is hidden. It now stays, unless you turn on **Hide the phone's keyboard while typing
  from your PC**. Thanks to [@Nisarg62](https://github.com/Nisarg62), who found out why
  ([#1813](https://github.com/thtbee/nectarlink/issues/1813)).
- **The PC no longer shows the wrong wallpaper for a phone.** With a style such as **Blur** on it, some phones give
  NectarLink their first wallpaper instead of yours. The PC then shows the lock screen's, if it's the same picture,
  or keeps the theme's look. Thanks to Del on Discord.
- **The PC says why Enter doesn't send.** With **Enter sends messages** on and Assist off on the phone, Enter only made
  a new line, and nothing said why. Thanks to Del on Discord.
- **Settings stay where they are when you pick Graphite.** The theme choice moved to a line of its own and pushed
  the rest down, and headings were a little taller than in the other themes.
- **Appearance's icon in Settings looks like the others.** It was greyer. Thanks to Del on Discord.
- **The phone says all of what a PC may do with its files.** The question on Home only said "browse", but **Allow** also
  lets the PC upload, rename and delete files, as Settings says.
- **Dropping a file with Shift held never moves it.** The Shelf and Messages now always take a copy. Before, they told
  Windows the file had been moved, and Explorer may then delete the original.
- **A file that's gone before the Shelf sends it says so.** Its address went to the phone's clipboard as text
  instead.
- **A home screen shortcut to a PC you unpaired no longer sends to your other PC.** It says that PC isn't paired.
- **A reply that wasn't sent is no longer lost** when you pick another phone or close the window. It comes back to
  the box, or waits above the conversations as **Not sent**, with its picture and its SIM. A reply to a chat app
  stays in its conversation, marked **Not sent**. If that SIM is no longer in the phone, NectarLink says so before the
  text goes out on another.
- **A text on a SIM that's no longer in the phone says it wasn't sent.** It looked sent, and never went out. Update the
  phone.
- **New messages in the open conversation count on the badge while the window is minimized.** They counted as read.
- **The Connection Doctor no longer gives a phone's advice for another PC.** It told you to open NectarLink on the phone
  and change its battery settings.
- **Going back to an older version with `install.sh --version` works on Debian, Ubuntu and openSUSE too.** apt refused
  it.
- **A deleted clip stays deleted.** If the PC can't save that, it says so and keeps the clip. Before, it was back
  after a restart.
- **Clear everything on the PC clears more:** photos of callers and contacts, and album art. One thing it can't clear
  doesn't keep the rest any more, and it says that pinned clips and what waits to be sent go too.
- **Unpairing a device removes everything the PC's settings kept about it:** its name, pinned and hidden apps, its
  hotspot's Wi-Fi name and its Home layout, also when you unpair from the phone. Folder sync, rules and key
  mapping profiles stay.
- **A damaged database no longer keeps NectarLink from starting.** Your devices stay paired if they can still be
  read, or come back from a copy, and the PC app says what happened. Before, it stopped at an error.
- **One wrong value no longer resets every setting on the PC.** Only that setting is reset, and sharing and
  history go off, not on, when their switch can't be read. If the whole file is damaged, NectarLink goes back
  to its last copy. The file it couldn't read stays beside it, and a pop-up tells you.
- **Smoother mirroring uses less data over the relay too.** Away from home it asked for as much as **Balanced**, twice
  what **Smoother** should. **Adaptive** keeps its lower step there as well.
- **On Windows 10, NectarLink Webcam no longer stays on its last picture when NectarLink crashes** or is ended in Task
  Manager. The others in the meeting see its idle picture after a few seconds.
- **A phone stops sharing its screen when the PC can't show its video.** The window said so, but the phone went on
  sending its picture and sound until you closed it.
- **A second phone no longer takes over the webcam or microphone.** When one phone is your PC's webcam or microphone
  and another one starts too, the first stays, and a notification on the PC offers **Switch**.
- **Type on phone goes on when the phone's sound stops on the PC,** or the phone's app restarts. The PC still said
  "Sent", but nothing arrived.
- **Mirror brings the phone's window to the front when it's open already,** from Home, the tray or the Command palette.
  It ended the mirroring, and a recording with it.
- **Phone sound on this PC plays again after a mirror window was muted.** It showed as playing, but neither the phone
  nor the PC made a sound.
- **After a restart, the PC's sound goes back only to the phone it was on.** With several phones it could play on another
  one. **Allow once** is over after a restart too.
- **A no on the phone ends the wait on the PC.** After **Cancel**, or two minutes without an answer, the mirror window
  went on saying "Allow it on your phone". It now offers **Try again**.
- **Mirroring says what to do when the phone can't show its request,** because NectarLink's notifications are off
  there. It showed an internal error, also with the phone's screen as webcam.
- **Phone sound you turn off stays off, also while it's just starting.** Turning a mirror's sound off and on quickly
  could start it anyway.
- **A mirror recording ends and tells you when the drive is almost full.** It went on showing as recording for as
  long as you left it, and the file could end up broken. Now it stops at once and is saved, and the mirror goes on.
  Until a recording is complete its name says **(unfinished)**, so one cut off by a crash or an unplugged drive is
  easy to tell.
- **On Linux and Mac, a mirror recording is no longer lost when the drive has little room.** Finishing it took as
  much free space again as the recording itself, and without it the video was deleted. It's now written straight
  into its file, which plays even if NectarLink or the PC stops in the middle. On a Mac without ffmpeg, the sound
  is saved beside the video instead of being left out.
- **Chinese one-time codes work without a space after the label.** NectarLink now recognises digits
  directly after labels such as 验证码 and 验证码为 in messages and notifications. Thanks to
  [@h897105167](https://github.com/h897105167) for finding and fixing it
  ([#1787](https://github.com/thtbee/nectarlink/issues/1787), [#1788](https://github.com/thtbee/nectarlink/pull/1788)).
- **One PC that hangs no longer holds up your other PCs.** While it took nothing, notifications, calls and texts
  could stop for all of them. The phone now closes that connection after a while, and it comes back by itself.
- **What you copied last stays on your other devices' clipboard.** On a slow connection a large picture could
  arrive after the text you copied next, and replace it. The picture now ends, or goes only in clipboard history.
- **A password or code from your phone is never sent on when another app puts it back on the clipboard,** as tools that
  paste text for you do. On Linux, what you copy after one is sent again.
- **A copied password stays for its full minute when you copy it again.** The first copy's minute could end the
  second one early on the other device.
- **What couldn't be sent says why in your language.** A copied text or link that waited for a device could show an
  English error in the list of what's waiting.
- **Clearing clipboard history also covers clips on their way.** A picture still being sent came back into history
  and the Timeline once it arrived.
- **The code a phone shows to pair another device always works.** After five minutes, or when you came back to the
  app, it went on showing the one from before, and scanning it said the codes didn't match.
- **A copied picture is sent to each device once.** One picture could go round between a PC, a Mac and a phone,
  again and again, when another app put it back on the clipboard as a copy of its own. NectarLink now knows a
  picture by what it shows, also as a bitmap, a JPEG or smaller. Thanks to
  [@herman925](https://github.com/herman925) for the report
  ([#1765](https://github.com/thtbee/nectarlink/issues/1765)).
- **A picture copied on a Mac goes to your other devices.** Only text did. Screenshots and pictures from a browser
  or Preview are sent as a PNG, also with **Send clipboard**, and you can paste one into a conversation. A copied
  file's icon isn't sent. Thanks to [@herman925](https://github.com/herman925) for the report
  ([#1786](https://github.com/thtbee/nectarlink/issues/1786)).
- **Show in folder and Open folder use the File Explorer window that already shows the folder.** Each click
  opened another one. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1759](https://github.com/thtbee/nectarlink/pull/1759), [#1758](https://github.com/thtbee/nectarlink/issues/1758)).
- **A photo or file with an impossible date no longer interrupts photo backup, folder sync or a download** on
  Windows. One dated tens of thousands of years ahead stopped them. The file is kept, with the date it came.
- **The PC app no longer crashes now and then while it draws its icons**
  ([#1755](https://github.com/thtbee/nectarlink/issues/1755)).
- **A PC short of memory no longer stops a transfer or the phone's screen.** Checking a large file failed then, and a
  phone's screen or a video drawn without the graphics card stopped. NectarLink now goes on with what it has ([#1222](https://github.com/thtbee/nectarlink/issues/1222)).
- **Home's picture of your phone has the phone's own shape.** It could be too wide and miss the camera, because the
  phone sometimes sent the shape of a window instead of its screen's. The phone also tells the PC when its screen
  changes, as when a foldable opens.
- **On Linux, NectarLink no longer crashes now and then as it starts.**
- **The PC app no longer closes now and then as it opens,** while Home's cards move into place.
- **What another PC may do is yours to see and take back.** Every paired PC has a switch for seeing this PC's
  screen under **Settings › Screen**, and setup's **What's shared** switches go to the phone you're setting up,
  never to another PC.
- **Translated texts name switches and buttons as they're written.** Many texts pointed to one by another
  name; they now use the word that's on it. In Indonesian the **Fluent** theme keeps its name.
  The steps for restricted settings and for Pixel, Samsung and Huawei batteries use the makers' own names.
- **Notification history kept for more than a day is still there after a restart** of the app on the PC.
  Each start cut it to the last day.
- **The Redmi Note 12 Pro 4G shares its screen in H.264.** Its H.265 picture arrived as blocks of colour and
  green at every **Mirror quality** but **Smoother**. Thanks to [@Rajdave69](https://github.com/Rajdave69) for the
  report ([#1560](https://github.com/thtbee/nectarlink/issues/1560)).
- **A synced folder that goes PC to phone copies the PC folder you picked.** NectarLink made an empty folder inside
  it and copied that, so nothing arrived. It also makes a phone folder that doesn't exist yet, and shows where the
  files go before you save. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1728](https://github.com/thtbee/nectarlink/pull/1728), [#1717](https://github.com/thtbee/nectarlink/issues/1717)).
- **A text from the PC stays in the conversation it belongs to** when the phone knows the number written in
  several ways, such as `+33 6 12 34 56 78` and `+33612345678`, also one sent with the `sms_send` action.
  Numbers are read as the SIM that sends them reads them. Thanks to [@army113](https://github.com/army113) and
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1616](https://github.com/thtbee/nectarlink/issues/1616), [#1726](https://github.com/thtbee/nectarlink/pull/1726)).
- **Caps Lock is back as you left it on the PC beside this one,** also when the mouse leaves in the middle of a key
  or comes straight back. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1725](https://github.com/thtbee/nectarlink/pull/1725)).
- **A shared file that can't be copied for lack of space isn't copied again every minute** while it waits its turn.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1727](https://github.com/thtbee/nectarlink/pull/1727)).
- **A link shared to a PC that's no longer paired isn't offered to another one.** The phone says that the PC isn't paired.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1873](https://github.com/thtbee/nectarlink/pull/1873)).
- **Older messages load again after you switch conversations** on the PC while some were still loading. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1875](https://github.com/thtbee/nectarlink/pull/1875)).
- **A connected phone can sleep with its screen off.** The PC checked on it every 5 seconds, and each check
  woke it up. While nothing runs between the two on your local network, it's now about every 50
  seconds, and everything you send still goes out at once. A phone sleeps better, unless something on the PC
  waits for it to disconnect, such as a **When phone disconnects** rule or **Disconnect alerts**: then the
  PC goes on checking every 5 seconds. A chat's notification no longer makes the PC read the phone's
  texts and calls again either. Update both the PC and the phone. Thanks to
  [@Neubulae](https://github.com/Neubulae) for the measurements
  ([#1729](https://github.com/thtbee/nectarlink/issues/1729)).
- **A PC no longer stays out of reach after a network change on Windows.** When Windows was slow to
  let NectarLink's network port go, no phone could connect until the app was restarted. It now takes
  the port again as soon as it's free. Thanks to [@f-liva](https://github.com/f-liva) for the logs
  ([#1715](https://github.com/thtbee/nectarlink/issues/1715)).
- **Mirroring no longer crashes on a phone without Android's own screen sharing prompt.** NectarLink says
  that it's missing or turned off ([#1711](https://github.com/thtbee/nectarlink/issues/1711)).
- **Send files no longer closes the phone app on a phone without Android's own Files app.** Picking files or
  a folder says that it's missing or turned off.
- **Assistive apps that press a switch change the setting too.** In the PC app, the switch showed on and nothing
  was saved. Toggling it, as most screen readers do, already worked.
- **Persian texts put names and numbers where they belong.** A PC's name in a file transfer's notification could
  end up in the wrong place, in Arabic too. The battery in the device list, the number of devices, and
  sizes, speeds and playing times are in Persian digits.
- **An AI agent that can't use a phone's storage says which switch to turn on.** It named one that doesn't
  exist. It's **Settings › Files › Show the phone in File Explorer** (**Finder** on a Mac, **the file manager**
  on Linux), and the other switches go by their real names now too.
- **The phone's pairing page goes on accepting a PC after Cancel or Try again.** It looked ready, but a PC that
  picked the phone from its list was refused until you left the page and came back.
- **Two Windows accounts on one PC both stay paired with your phone.** The phone took them for one PC that
  was reinstalled, and dropped the older pairing when its app restarted. It tells them apart now, on Linux
  and Mac too, and a PC you reinstall still takes its old place. Update both the PC and the phone, and let
  the first account connect once before you pair the second.
- **Nearby devices keep showing up on busy networks.** On Windows, the search for them could stop until
  the network changed or you opened a list of nearby devices.
- **The phone app speaks Indonesian when you pick it.** It stayed in English, because Android looked for
  the texts under another name.
- **Quitting works while the Shelf is open.** NectarLink stayed running until the Shelf was closed.
- **Beside this PC goes over quickly when you mean it, and not when you don't.** With **Edge delay** on
  **Instant**, a move into the edge counts at any angle and with any mouse, and phones show their pointer
  sooner. Move away before it shows, or click, and the mouse stays on the PC. The corners stay with the PC
  too, so going for a window's X doesn't take the mouse to the phone. On Android 13 and older it also comes
  back sooner after moving slowly. Thanks to [@hichamb1](https://github.com/hichamb1) for the report and
  the videos ([#1411](https://github.com/thtbee/nectarlink/issues/1411)).
- **NectarLink reopens itself when Windows runs out of resources.** It lost your phones until you quit and opened it
  again, and didn't say so. Now it saves your settings, finishes recordings and opens the way it was, in the tray or
  with its window. If it happens again within 30 minutes, it says so and has a **Reopen** button instead. Thanks to
  the reporter of [#1698](https://github.com/thtbee/nectarlink/issues/1698).
- **Page Up and Page Down go to the next Reel.** With the PC's mouse on the phone they could stop halfway
  between two in Instagram Reels, and then did nothing. Each press is a full page now, also when you press
  quickly or hold the key. Update both the PC and the phone. Thanks to
  [@hichamb1](https://github.com/hichamb1) for the report and the video
  ([#1633](https://github.com/thtbee/nectarlink/issues/1633)).
- **Dragging a file from the Files app for Windows to the screen's edge works.** That app and other newer ones start a
  drag in a way NectarLink didn't notice, so nothing came out at the **Drop edge**. Thanks to
  [@zknld](https://github.com/zknld) for the report ([#1703](https://github.com/thtbee/nectarlink/issues/1703)).
- **Pair with the phone's camera before setup is done.** After scanning the PC's code, the phone stayed on
  setup's first page and never showed the code to compare. It goes to pairing now, and on to what's left
  of setup after it. Opening the same code again asks again.
- **No black strip on top of other apps while something is shared to NectarLink**
  ([#1657](https://github.com/thtbee/nectarlink/issues/1657),
  [#1672](https://github.com/thtbee/nectarlink/issues/1672)).
- **Music comes back after a call with more players on Windows,** and Play works again in players that
  don't say they were paused.
- **The PC's Files view works without showing the phone in File Explorer.** It needed that switch on too, and
  said the phone doesn't share its files when it was off.
- **With Connect over mobile data off, NectarLink contacts no relay server at all.** Thanks to
  [@Iaotle](https://github.com/Iaotle) ([#1663](https://github.com/thtbee/nectarlink/pull/1663)).
- **Allowing NectarLink through Windows Firewall no longer opens it on public networks.** **Allow** in the Connection
  Doctor and on the pairing screen now covers private and domain networks, as setup does. On a network Windows has as
  public, both say to set it to Private if it's yours. A rule an earlier version made stays until you update with the
  installer or click **Allow** again. Thanks to [@Iaotle](https://github.com/Iaotle)
  ([#1664](https://github.com/thtbee/nectarlink/pull/1664)).
- **Unpairing reaches the other device when it is slow to answer too.** It sometimes went on showing the
  pair until it next tried to connect.
- **The Quick actions, Now playing and Unlock PC widgets load on Android 8 to 11.** They showed "Problem
  loading widget" there ([#1686](https://github.com/thtbee/nectarlink/issues/1686)).
- **The phone app no longer says a connected PC is offline.** A PC that connected while the app was still
  loading showed as **Offline** until the connection changed
  ([#1691](https://github.com/thtbee/nectarlink/issues/1691)).
- **The Connection Doctor no longer blames the router for a phone that went to sleep.** When the PC has been
  connected to the phone on this network before, it says the phone stopped answering and what to change on it
  ([#1555](https://github.com/thtbee/nectarlink/issues/1555),
  [#1587](https://github.com/thtbee/nectarlink/issues/1587)).
- **Unlock with phone can work on phones whose security chip can't read its own keys.** Setup went
  through and every unlock then failed. After a failed unlock, setting it up again uses the phone's
  regular key storage. Thanks to [@Ironjhin](https://github.com/Ironjhin) for the report and its logs
  ([#1734](https://github.com/thtbee/nectarlink/issues/1734)).
- **The phone says that unlocking a Linux PC needs a one-time setup first,** under its fingerprint switch. The
  switch was there without it and did nothing ([#1581](https://github.com/thtbee/nectarlink/issues/1581)).
- **Crash reports from Windows cover a kind of crash that left no trace before**
  ([#1604](https://github.com/thtbee/nectarlink/issues/1604),
  [#1614](https://github.com/thtbee/nectarlink/issues/1614)).
- **The Connection Doctor says when a phone is connected over the internet instead of your Wi-Fi,** and what
  usually causes it. It said everything was fine ([#1592](https://github.com/thtbee/nectarlink/issues/1592),
  [#1662](https://github.com/thtbee/nectarlink/issues/1662)).
- **Mirroring and file transfers go on when the network changes for a moment.** After any change, a phone
  had two seconds to answer, also while it was busy sending, and was disconnected if it didn't
  ([#1615](https://github.com/thtbee/nectarlink/issues/1615)).
- **Report a problem on the PC says when you haven't written what happened,** before you send it. The log
  alone often isn't enough to find the cause.
- **A problem report has the PC's graphics card and driver version,** which many mirroring problems and crashes
  come down to. You see it before you send, and **About the devices** leaves it out.
- **The laser dot shows on the PC's screen again** while you hold the laser button in the phone's presentation
  remote. Its window was made but stayed hidden.
- **Reconnect and Stop reconnecting on the PC's Home no longer trade places.** Each took the other's spot
  when clicked, so clicking again undid it and could leave reconnecting off
  ([#1688](https://github.com/thtbee/nectarlink/issues/1688)).
- **Pairing again connects the two devices, also after Disconnect or Stop reconnecting.** Reconnecting stayed
  off, so they kept turning each other away until you removed the pairing first
  ([#1730](https://github.com/thtbee/nectarlink/issues/1730),
  [#1750](https://github.com/thtbee/nectarlink/issues/1750)).
- **Settings changed just before Windows shuts down or restarts are kept.**
- **The phone app says when your phone keeps closing it in the background,** and opens the battery
  setting of its maker that stops it.
- **Cancelling on one device while comparing codes says so on the other,** instead of "The codes didn't
  match".
- **The pairing code always has your PC's Wi-Fi or Ethernet address,** also with a VPN and virtual
  machines on it.
- **Cancelling a pairing no longer says the other device couldn't be reached.**
- **NectarLink on Windows no longer closes by itself while something plays on the PC**
  ([#1510](https://github.com/thtbee/nectarlink/issues/1510)).
- **Mirroring, sound and touches stay smooth while a file is being sent.** The device getting the file
  could lose its own packets, so the picture froze and touches came late.
- **Sending the phone's clipboard no longer closes the app** when the copied text has a style Android can't
  read ([#1661](https://github.com/thtbee/nectarlink/issues/1661)).
- **An app window goes back to full screen when a phone mod shrinks it,** once per start. Thanks to
  [@yibanm](https://github.com/yibanm) for the report
  ([#1624](https://github.com/thtbee/nectarlink/issues/1624)).
- **Closing a mirror window on Windows no longer clicks what's under it**
  ([#1653](https://github.com/thtbee/nectarlink/issues/1653)).
- **Start at login works for NectarLink installed with Nix.** The app took itself for a build run from its
  folder and removed its own autostart entry at every start. The entry now starts it through the Nix
  profile, so it goes on working after an update. Thanks to
  [@Iaotle](https://github.com/Iaotle) ([#1666](https://github.com/thtbee/nectarlink/pull/1666)).
- **On Linux and macOS, NectarLink keeps running when the terminal it was started from closes**
  ([#1652](https://github.com/thtbee/nectarlink/issues/1652)).
- **The PC lets go of the mouse button when the phone's view of its screen ends in the middle of a drag**
  (Linux with X11).
- **Accented letters typed in a phone's window stay in order,** Vietnamese Telex included. Thanks to
  [@henryuseai-svg](https://github.com/henryuseai-svg)
  ([#1645](https://github.com/thtbee/nectarlink/pull/1645)).
- **"Ask before sharing my screen" stays on for a PC you pair again.**
- **"Share my clipboard with it" stays off for a PC you pair again.** After a reinstall on the PC, pairing
  it again turned sharing back on. Thanks to
  [@Iaotle](https://github.com/Iaotle) ([#1670](https://github.com/thtbee/nectarlink/pull/1670)).
- **Renaming a phone no longer starts a second photo backup folder.**
- **Started without a display on Linux, the app says so** and no longer leaves a crash report
  ([#1595](https://github.com/thtbee/nectarlink/issues/1595)).
- **The press highlight on the phone's Home cards has room around the title**
  ([#1553](https://github.com/thtbee/nectarlink/issues/1553)).
- **Files in a phone's folder that Windows calls corrupt are made again if none of their data is on the PC**
  (error 0x8007016B). Others stay as they are, so nothing of yours is lost. Open those on NectarLink's **Files** page
  ([#1598](https://github.com/thtbee/nectarlink/issues/1598)).
- **With Flex mode off, app windows use the phone's own size and density,** so taps land right in games
  that need it ([#1535](https://github.com/thtbee/nectarlink/issues/1535)). A zoom you chose with Flex
  mode on isn't used with it off.
- **USB only takes hold at once when it's on only on the phone,** and the session stays on the cable.
  It could drop now and then as the PC went back to Wi-Fi.
- **With two PCs connected, the phone's Home shows the same one at every start.** It was whichever
  connected first.
- **A phone near its PC moves off Bluetooth right away** when Wi-Fi or a cable can reach it. It could
  stay on the slower link for a minute.
- **A big file says it's being prepared before it goes,** and how far that is. The sender reads it once
  first to check it, and only showed that it waited.
- **A file shows once on the phone's Home,** under **Waiting to send** or **Transfers**. After a
  reconnect it could be under both.
- **A paused transfer shows the same percentage and size on both devices.** The sender counted what was
  still on its way, and the phone counted 1000 bytes to a KB where the PC counts 1024.
- **The mirror window says when the connection was lost.** It said the phone had stopped sharing.
- **Phone setup says why no PC turns up** when Android's network permission is off, with **Allow** beside
  it. **Don't allow** for notifications no longer opens another settings page.
- **Elevated clears up helpers that 0.1.7 left running.** They could pile up and fill the phone's memory
  until it restarted ([#1675](https://github.com/thtbee/nectarlink/issues/1675)).
- **Folder sync never overwrites or deletes a file it couldn't check,** and keeps both versions when
  both sides changed.
- **Folder sync deletes nothing after it was cut short.** With **Also remove deleted files** on, files it was
  bringing back to an emptied folder could be deleted on the other side if the phone went away halfway or one
  couldn't be copied. The first sync after this update deletes nothing: what's missing on one side comes back
  once.
- **A file you change while it waits to be sent goes as it is now.** Before, it stopped the whole send, and
  **Retry** failed each time.
- **LocalSend requests no longer pile up.** A notification goes once its request ended, and a device that was
  declined several times has to wait before it can ask again.
- **Folder sync no longer fills your PC's drive** with files that don't fit. It leaves those out, copies the
  smaller ones, and the folder's row says how many wait for room.
- **A synced folder no longer shows a notification for every small change.** Only a sync that takes longer than a few
  seconds shows its progress.
- **Synced folders that would mix are refused or paused,** and each row says what needs you.
- **A reinstalled phone keeps its synced folders and photo backup.** Photo backup no longer skips new
  photos, and copies edited ones again.
- **Files stay on the PC when there's no Recycle Bin for them.**
- **Taking out an SD card during a sync no longer leaves an "SD card" folder** with the rest of the files in the
  phone's own storage.
- **Android 8 and 9 say where received files really are:** in NectarLink's own folder, which goes when you
  uninstall the app. **Save received files in** picks another. With the storage permission, new files go to
  `Download/Nectarlink`.
- **Clearing the received-file history keeps files that still wait to be saved.** On a phone that was too full
  for them, **Clear** and **Clear everything** deleted them, and **Try again** did nothing.
- **Dragging a photo out gives the full photo** without freezing the window.
- **Sound and the call microphone carry on** when you plug headphones or speakers in or out.
- **Find my PC is heard on a muted PC.**
- **Recording a mirrored phone goes on in a second file when you turn it,** and quitting saves it
  first.
- **"Ask before sharing my screen" covers the PC's keyboard and mouse too.** With it on, a PC can type on the phone
  and move its mouse onto it only while you share your screen with it, and the PC says so when the mouse can't go
  over. Thanks to [@Iaotle](https://github.com/Iaotle) ([#1669](https://github.com/thtbee/nectarlink/pull/1669)).
- **The volume buttons change the phone's loudness while it's the PC's speaker**
  ([#1641](https://github.com/thtbee/nectarlink/issues/1641)).
- **Copying the same text again sends it again,** also on Linux and the Mac, and also when your phone wasn't there
  the first time.
- **A game controller drives the phone only while its window is in front.**
- **With a phone beside the PC, keys follow the keyboard layout in use.**
- **A Mac's display wakes up when your PC's mouse comes over.** A locked Mac shows its lock screen. Thanks to
  [@ManuZhu0728](https://github.com/ManuZhu0728) for the idea ([Discussion
  #432](https://github.com/thtbee/nectarlink/discussions/432)).
- **With two PCs, one that disconnects no longer takes the other's mouse off your phone.**
- **The keyboard works on another PC beside this one after NectarLink restarts,** not only the mouse
  ([#1450](https://github.com/thtbee/nectarlink/issues/1450)).
- **Accents reach the device beside your PC.** One typed before its letter, like the Greek tone or the
  French circumflex, was lost on the way. Thanks to [@ildrosos](https://github.com/ildrosos)
  ([#1450](https://github.com/thtbee/nectarlink/issues/1450)).
- **The device you pick on the PC stays selected** when another one connects first.
- **The camera window says when the picture stopped and why.**
- **Keys held while your PC hangs no longer all run when it's back.**
- **A recording on the phone survives the app being closed,** deleting one can be undone, and the
  recorder says when the microphone isn't available.
- **Closing a PC video right after seeking no longer freezes the phone app.**
- **The volume buttons turn slides only in Slides** (called Presentation before), and a double tap on the PC's screen
  is only a double click.
- **Unplugging headphones mutes the PC's sound on your phone** instead of playing it out loud.
- **A photo or scan your PC didn't get is kept on the phone.**
- **Your PC stops waiting when you decline its webcam request.**
- **The phone's rotation and speaker volume come back after mirroring.**
- **Another paired PC is no longer taken for your phone.**
- **Files saved in a phone's folder in File Explorer always reach the phone,** also when you save twice
  in a row or while it's away. A file edited on the phone shows its new version, and when both sides
  changed, both are kept.
- **A file you put in a phone's folder in File Explorer never replaces one it didn't show.** If the phone has
  another file of that name by the time yours gets there, both are kept, also for files that waited since
  0.1.7.
- **A file sent from Files never replaces one on the phone,** also when that one got there after the list was
  shown, or has the same accents written another way, as Macs often do. It gets a number, like any name that's
  taken. Folder sync no longer writes over a file you changed on the phone while the PC's was on its way.
- **Deleting in Files needs a second press of its own.** Holding Delete or double-clicking it no longer
  deletes at once.
- **The phone's folder keeps answering during big copies on Linux,** and on a Mac an ejected one comes
  back.
- **A script that writes to a phone's folder on Linux no longer sends the whole file for every command in it.**
- **The Linux installer opens the firewall for the port NectarLink really uses.** It opened 7718, which the app
  didn't use, so with ufw or firewalld on a phone often couldn't reach the PC. An update puts that right where the
  firewall was opened before, Connection Doctor no longer says all is fine with **Connect over mobile data** on,
  and uninstalling closes every port that was opened.
- **Connection Doctor reads the firewall of the network you're on, on Linux.** On Fedora Workstation it said that
  NectarLink wasn't allowed although phones could connect, and after a change of the network's zone it went on
  reading the old one.
- **The phone's gamepad and pen work on Linux without the installer script too.** The .deb and .rpm set up the access
  to `/dev/uinput` they need, also for the touchpad and keyboard. Before, only the one-command install did.
- **A tap on a Linux PC's screen never clicks somewhere else.** With Wayland, when the system didn't let NectarLink
  control the shared screen, a tap or drag from the phone, or a click from another PC, went to where the PC's own
  pointer was. Now nothing is pressed then.
- **Another PC's mouse no longer goes over to Sway, Hyprland and other Wayland desktops that don't let it move the
  pointer.** It clicked where the pointer already was. Now it stays on its own PC. To GNOME 46, KDE Plasma 6.1
  and newer, X11 and Steam's Game Mode it goes over as before.
- **Phone notifications show on Sway, i3 and Hyprland from the first one on.** Where the notification program, such as
  mako or dunst, only starts when it's needed, they didn't show until another program had shown one.
- **Connection Doctor says when a Mac isn't on a network.** It said that it was connected, also without Wi-Fi or a
  cable, and the pairing screen said nothing.
- **Connection Doctor on Linux no longer says something works because a program for it is installed.** Control from
  the phone, showing the screen and the webcam are checked the way the features check, the gamepad and pen have a
  row, and a firewall it can't read is no longer called off.
- **Copying to a full phone on Linux no longer fills your PC.** Each file that didn't fit was put in your folder
  for received files as well, with a notification of its own. Now that ends after the first 1 GB of a copy.
- **A phone that stops halfway through a file no longer hangs its folder** on Linux and Mac. After 30 seconds the
  program gets an error, and on Linux the other files open meanwhile.
- **On Linux, a file that didn't reach the phone is kept when NectarLink ends,** also when you quit or sign out
  during a slow copy, or after a crash. It's put in your folder for received files under its own name, at the
  latest when NectarLink starts again, and a notification says so.
- **Two programs can write to one phone file on Linux** without the last one to close undoing what the other
  wrote.
- **Elevated starts more reliably** and no longer stays on "Starting". Each step has a time limit.
- **Touches and keys from your PC keep working** while the phone installs, removes or switches
  something, and a very large copy from the PC no longer interrupts Elevated.
- **Saying no to a permission stays a no.** NectarLink no longer opens Android's settings after it, and
  **Allow camera** works again after you've refused twice.
- **Saving over a file in a folder you picked on the phone keeps the old file** until the new one is
  complete. A copy that broke off could leave neither.
- **The phone says when a received file can't be saved to Downloads,** and can try again. The file
  used to disappear without a message.
- **Phone updates wait for Wi-Fi and a quiet moment.** They no longer interrupt a transfer, a call or
  mirroring, ask again every hour, or stay on "Checking".
- **With the screen off, your phone looks less often for a PC that's off,** and right away when you
  turn the screen on.
- **Files you get from your PC show their progress and can be cancelled.**
- **Text shared to a PC is the text the phone showed you.** Its formatting goes along when it reads the same as the
  plain text, so bold, links and lists still arrive. You can scroll through a long text before you send it, where only
  its first 300 characters showed. Thanks to [@Iaotle](https://github.com/Iaotle)
  ([#1668](https://github.com/thtbee/nectarlink/pull/1668)).
- **Files another app shares through NectarLink are saved on the PC** without replacing its clipboard
  or opening by themselves.
- **Widget buttons are easier to tap,** and say when NectarLink is off.
- **Shortcuts from your phone press the right key on a Mac** with a French, German or other keyboard
  layout. Ctrl+A on a French layout quit the app in front.
- **A Mac checks that it really locked** when you lock it from your phone, and says when it didn't.
  Replying from a notification on a locked Mac asks for your password first.
- **The Mac app follows the system while it runs:** dark mode, Reduce motion, changing networks and waking up.
- **NectarLink says when macOS keeps it from reading what you copy,** in **Settings › Clipboard**.
- **Copied pictures and screenshots are much smaller on Linux and Mac,** and NectarLink's window no
  longer pauses on Linux when it comes to the front.
- **Pictures with `#`, `%` or `?` in their name show again.**
- **Problem reports kept for later are really sent.** A report that couldn't go out right away was
  turned down every time NectarLink tried again. It now goes out with the next check.
- **Report a problem keeps what you're writing** when you click away, refresh, or your phone
  switches between light and dark.
- **Your reports shows the answers and your own replies,** and tells you about an answer even when someone else
  commented after it. A report that can't take replies from NectarLink says so.
- **Share by QR code says when nothing is shared,** and **Open** and **Show in folder** work while
  other files are still moving.
- **Clearing the Timeline no longer deletes chat messages.**
- **Files can be attached in a chat with a connected PC.**
- **NectarLink connects right away on Linux PCs without Bluetooth.**
- **On Wayland, Settings shows your desktop's own shortcut keys** and opens where to change them.
- **Replies go to the right chat** when two chats share a name. A pop-up also goes away once its notification
  shows another chat, instead of sending your reply there.
- **Big transfers resume without starting over.**
- **Copying a large picture no longer freezes the window.**
- **QR code links stay open while files are still coming,** up to an hour.
- **One broken file no longer stops a LocalSend transfer.**
- **Text backups ask again for pictures they missed.**
- **Find phone in the tray no longer rings another PC.**
- **If the system can't open this PC's key,** NectarLink now starts, says so and offers a new one.
- **An update that can't be installed no longer reopens the app again and again.** If updating 0.1.7 fails three
  times, it stops trying by itself. **Update** still works.
- **Instant Hotspot works on Windows 11 with location turned off.**
- **Start with Windows shows as off** when Task Manager has it off.
- **A phone app's desktop shortcut no longer replaces the PC's own.**
- **Unmuting a phone brings back its own volume.**
- **Update no longer installs a release that was taken back.** If a release is withdrawn after your PC
  found it, **Update** looks again first, says there's nothing to install, and stops offering it.
- **Setup says so when a file was in use.** An update that couldn't replace all of NectarLink's files
  on Windows still reported success. It now tries again for a moment, then asks you to restart the
  PC, and NectarLink offers the update again.
- **An update on Windows that can't finish leaves the version you had.** With a full drive or a file in
  use, NectarLink could end up half updated and not start any more. Setup now checks for space first and
  only swaps the files once all the new ones are there. One cut off by a shutdown finishes at the next
  start, or by itself a few minutes later.
- **An update no longer cuts off NectarLink in another account on the same PC.** Automatic updates wait
  while someone else uses the PC. In an account that's signed in but not in use, and when you update by
  hand, it quits properly and opens again by itself.
- **Files show as pictures only when they are.** A file or message part that's a picture by name only
  shows as a file, instead of an empty picture.
- **Apps opens at the top again.** Opening Apps showed the page already scrolled down to All
  apps, with the pinned and recent apps above it out of view until you scrolled up. It happened
  each time the apps loaded and each time you came back to the page. Apps now opens at the top,
  and a page you scrolled down stays where you left it. Thanks to
  [@jed84](https://github.com/jed84) for reporting it
  ([#1627](https://github.com/thtbee/nectarlink/issues/1627)).
- **Phone notifications reach your PC again on phones that don't connect NectarLink's notification
  access.** Some phones (Xiaomi HyperOS 3) keep **Notification access** turned on for NectarLink but
  never connect it, so no notification went to the PC until you turned the access off and on in the
  phone's settings, again after every restart. A few seconds after it starts, the phone app now asks
  Android to connect it, and when that isn't enough and Elevated is running, Elevated turns the
  access off and on for you, once each time the app starts. It's never turned on when you turned it
  off, and nothing happens after **Quit**. Thanks to [@Xiaosenbei](https://github.com/Xiaosenbei)
  for reporting it in [#1625](https://github.com/thtbee/nectarlink/issues/1625).
- **Control PC's touchpad no longer stops moving the pointer until the phone app restarts.** If you
  moved a finger on it while NectarLink was stopping or starting on the phone, that movement was
  never sent, and every one after it waited behind it. Sticks on the Gamepad could stop the same way
  ([#1631](https://github.com/thtbee/nectarlink/issues/1631)).
- **Line breaks in text you paste into Control PC's typing field reach the PC,** as Enter. The lines ran
  together there before, and Backspaces after that deleted too much. The same goes for a real keyboard's
  Enter in that field.
- **The phone can move the PC's pointer again when every window is closed.** A program running as
  administrator without a window could hold the focus, and Windows then ignored the phone. NectarLink now
  takes the focus back from it, within about a third of a second. Thanks to [@wsjohncai](https://github.com/wsjohncai) for reporting and
  testing it ([#1643](https://github.com/thtbee/nectarlink/issues/1643)).
- **The PC app no longer crashes on Windows when a file picker opens a second time.** It could when Windows still
  counted the first one as open, in Send files, Send a folder, Hand off, LocalSend and the webcam's video. A plainer
  file picker opens then ([#1626](https://github.com/thtbee/nectarlink/issues/1626)).
- **The phone app no longer runs out of memory after you copy pictures.** Every picture still in clipboard history was
  kept in memory whole. After you copied many screenshots or photos, the phone app could close, often hours or days
  later. It now loads a picture only to show it ([#1621](https://github.com/thtbee/nectarlink/issues/1621)).
- **The media tray icon has a menu of its own on Linux.** On some panels, such as Caelestia's bar, NectarLink's icon
  and the media icon opened one menu with the entries of both.
- **Start at login works on Hyprland, sway and other Linux window managers.** The switch wrote an
  autostart entry that only full desktops such as GNOME and KDE run, so on Hyprland, sway, i3 and the
  like NectarLink never started. It now picks what the session runs: the autostart entry, a systemd
  user unit (`nectarlink-autostart.service`) when the session has a graphical systemd target, or a
  marked block in the compositor's own config (Hyprland, sway, i3, niri, labwc, bspwm, river) when it
  doesn't. The unit and the config block are only added once you turn the switch on yourself: until
  then the switch shows off in sessions that need one. Each kind of session you sign in to keeps its
  own way, updated when the app moves, and a second start at login does nothing. Turning the switch off, or uninstalling with
  `install.sh --uninstall`, removes all of them. Thanks to
  [@silentone12725](https://github.com/silentone12725) ([#1564](https://github.com/thtbee/nectarlink/pull/1564)).
- **NectarLink uses less memory on Linux.** Closing the window to the tray now gives memory back to
  the system, about 200 MB on a typical desktop, and Settings no longer builds every section at
  startup, about 85 MB less with the window open until you first open it.
- **The phone's screen, its camera and another PC's screen fill their tile on Hyprland, Sway and niri.** The window
  took the picture's shape inside its tile, and the desktop showed through the rest. It now keeps the size it's
  given, also tiled on KDE Plasma and GNOME, with the picture in the middle
  ([#1867](https://github.com/thtbee/nectarlink/issues/1867)).
- **Nectar Island no longer takes half the screen on Hyprland.** It opened as a tiled window. With
  `NECTARLINK_DISABLE_LAYER_SHELL=1` too, it now floats at the edge you picked. Thanks to
  [@silentone12725](https://github.com/silentone12725).
- **Messages shows which SIM a text goes out on by name.** With two SIMs, the button next to the
  message box said only **SIM 1** or **SIM 2**; it now shows the carrier too, as **Calls** does.
  Thanks to [@jed84](https://github.com/jed84) for the report
  ([#1609](https://github.com/thtbee/nectarlink/issues/1609)).
- **One device leaving no longer cuts off another device's control of the PC.** When a second
  phone or PC disconnected, stopped sharing its screen or turned off remote input, it could let
  go of another device's mouse drag, Alt+Tab, laser pointer or gamepad. Now each device lets go
  only of what it was holding, and the mouse no longer freezes the app while Linux asks for
  permission to control it. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1568](https://github.com/thtbee/nectarlink/pull/1568)).
- **A link you send to a paired device opens once.** If the connection dropped just after a link
  reached the other device, NectarLink sent it again when they reconnected and it opened twice.
  Now a link that already went out isn't sent again; one that never left still waits and opens
  once the device is back. A waiting link that went out but got no answer shows as failed in
  the send queue, so you can send it again if it didn't open.
- **The Linux installer adds the libraries NectarLink needs to open its window.** With the portable download on Arch,
  EndeavourOS and other distributions, NectarLink could stop at start with "no Qt platform plugin could be
  initialized" because `xcb-util-cursor` and a few other X11 libraries were missing. `install.sh` now installs them
  ([#1595](https://github.com/thtbee/nectarlink/issues/1595)).
- **The AppImage opens on X11 desktops without `libxcb-cursor`.** It now brings that library and the ones
  that go with it ([#1595](https://github.com/thtbee/nectarlink/issues/1595)).
- **Phone apps in their own windows are sharp and as large as PC apps.** With Flex mode on, they follow your monitor's
  scaling, also when you move them to another monitor. Ctrl+wheel still zooms
  ([#1590](https://github.com/thtbee/nectarlink/issues/1590)).
- **The phone's Desk clock reads correctly in Arabic, Hebrew, Persian and Urdu.** The digits were laid out
  right to left, so the time showed reversed. The media buttons, the hold-to-lock fill and the Customize sheet
  now follow the reading direction too ([#1600](https://github.com/thtbee/nectarlink/issues/1600)).
- **Mirroring your phone's screen no longer raises the phone's own volume to 100%.** With Elevated, NectarLink turned
  the volume up when mirroring started, so the sound wouldn't be too quiet. It now leaves the phone's volume where you
  set it ([#1550](https://github.com/thtbee/nectarlink/issues/1550)).
- **LocalSend nearby explains missing paired devices and drops devices that are gone.** Paired
  devices aren't listed there, since they send through NectarLink, and the card now says so while
  one is near. A LocalSend device that stops answering, such as one whose LocalSend app was
  closed, now drops off the list instead of staying and failing with "Can't reach".
- **Typing with an input method and pasting into app windows work while the phone is locked.** Android keeps apps from
  reading the clipboard behind the lock screen, so words from an input method, such as Chinese, and pasted text could
  get lost. Assist now writes them into the text box ([#1586](https://github.com/thtbee/nectarlink/issues/1586)).
- **A cancelled transfer stays cancelled.** Cancelling a send from the phone to the PC no longer brings it back as a
  new transfer after the PC or the phone restarts, the same file isn't sent twice when you tap send again while it's
  still being prepared, and received videos keep their name instead of becoming `Movie (1).mkv.webm`. Thanks to
  [@vedantkabir21](https://github.com/vedantkabir21) for the report
  ([#1542](https://github.com/thtbee/nectarlink/issues/1542)).
- **Answers to a problem report you sent keep reaching the app.** The app followed only your five newest reports, so
  sending more could drop one that was still being answered. A report that's being answered now stays followed, up to
  ten in all, for 30 days after the last answer ([#1455](https://github.com/thtbee/nectarlink/issues/1455)).
- **Nectar Island stays centred after a screen size change.** On Windows, changing the screen
  resolution while Nectar Island was showing could leave it off-centre until you turned it off and
  on again. It now checks the screen size again once the change settles and moves back into place.
  Thanks to [@franmartosr](https://github.com/franmartosr)
  ([#1572](https://github.com/thtbee/nectarlink/issues/1572)).
- **The phone's pointer no longer freezes and flies around when crossing over on phones that can't report where it
  is.** The PC kept asking such a phone for the pointer's position, and mouse moves piled up behind each question and
  then came all at once. The phone now answers in the background, clicks and scrolling stay in order, and the PC stops
  asking a phone that can't say. Thanks to [@fiksofficial](https://github.com/fiksofficial)
  ([#1455](https://github.com/thtbee/nectarlink/issues/1455)).
- **Paused players stay switchable on Nectar Island.** With **This PC's players too** turned on, pausing one player
  while another was playing dropped the paused player from the Island's switcher so you could not switch back to it
  and press Play. Players that were playing now stay in the switcher (playing first, then most recently paused, up to
  a limit) for as long as their app offers them ([#1574](https://github.com/thtbee/nectarlink/issues/1574)).
- **Agents can copy big phone files to the PC.** `storage.save` now returns a transfer to follow
  instead of waiting, so large files no longer stop at the 60-second action limit.
- **The phone app no longer stops responding when mobile signal changes on some phones.** It asked the phone for its
  network type on every signal change, which can stall on some phones; it now uses the type Android already sends with
  each change ([#1528](https://github.com/thtbee/nectarlink/issues/1528)).
- **Problem reports have more room for what matters.** The same line over and over no longer pushes errors out of the
  log.
- **Problem reports arrive from networks that block Cloudflare's workers.dev:** they go to reports.nectarlink.org now
  ([#1374](https://github.com/thtbee/nectarlink/issues/1374)).
- **Clean text in the Fluent sidebar over Mica and Acrylic.** With Fluent's Mica, Mica Alt or Acrylic backdrop on Windows, pinned phone labels and other sidebar text no longer show harsh coloured fringes on darker wallpapers.
- **The phone entry in the sidebar stays visible in short windows.** Shrinking the window in Hive, Bloom, Glass or Graphite no longer drops an unpinned phone at the bottom of the rail; the navigation items tighten and scroll first so the phone stays reachable down to the minimum window height in every theme.
- **Send more than 10 GB from the phone at once.** Files and folders you pick are no longer copied first, so they need
  no extra space on the phone. When something is too large to wait in the queue, NectarLink says so and what the limit
  is. Thanks to [@SUZQC](https://github.com/SUZQC) ([#1427](https://github.com/thtbee/nectarlink/issues/1427)).
- **Incoming files usually go straight to the drive you save them on.** They were kept on the system drive first, so
  a full one stopped them even when the other had room. If NectarLink can't make a temporary folder on that drive,
  it still needs space where it keeps its data. Thanks to [@SUZQC](https://github.com/SUZQC)
  ([#1427](https://github.com/thtbee/nectarlink/issues/1427)).
- **Using the phone as a webcam on a Mac isn't in this preview yet.** It needs a build signed with an Apple
  Developer ID. For those builds the picture is fixed. Thanks to [@farfromrefug](https://github.com/farfromrefug)
  ([#1496](https://github.com/thtbee/nectarlink/pull/1496)).
- **Nectar Island stays in its place during calls.** On Windows it could move to the left side of
  the screen during a call and stay there, in the way, with its buttons out of reach. It now goes
  back to its spot whenever something moves it, and its call buttons stay clickable when a call is
  answered with the pointer on it ([#1507](https://github.com/thtbee/nectarlink/issues/1507)).
- **App windows say when the phone refuses their taps.** On Xiaomi, Redmi and POCO phones without
  **USB debugging (Security settings)**, Assist took over the phone's own screen, but app windows
  stayed unresponsive with nothing on the PC saying why. They now say what to turn on
  ([#1509](https://github.com/thtbee/nectarlink/issues/1509)).
- **Typing from the PC into a text box that won't take Assist's text pastes it instead** on phones
  that refuse the Elevated helper's input, where it was lost before
  ([#1509](https://github.com/thtbee/nectarlink/issues/1509)).
- **The Wireless debugging pairing notification stays on its own.** On ColorOS and other phones
  that fold an app's notifications together, it went into a group with NectarLink's others, where
  **Enter code** couldn't be reached
  ([#1502](https://github.com/thtbee/nectarlink/issues/1502)).
- **Call sound on PC holds on more phones.** When the usual ways of reaching the caller's voice fail
  or go silent mid-call, NectarLink now tries two more, and problem reports show which ones the
  phone refused.
- **Another try for the PC's mic in calls on MediaTek phones.** On some MediaTek phones, moving a
  call to the PC let you hear the caller, but the phone dropped the PC's mic as soon as it started,
  and the call went back to the phone. When the usual ways fail, NectarLink now tries two more ways
  of sending the PC's mic into the call. Thanks to [@zSayf](https://github.com/zSayf) for the logs
  ([#1492](https://github.com/thtbee/nectarlink/issues/1492)).
- **The phone app no longer closes when a Bluetooth link drops as it opens.** If the PC's end
  of a Bluetooth link closed right as the phone set it up, the app closed
  ([#1498](https://github.com/thtbee/nectarlink/issues/1498)).
- **The screen comes back at its brightness on ColorOS after Turn phone screen off.** On ColorOS phones whose
  brightness uses the panel's own range, the screen could come back stuck at its dimmest until you moved the slider.
  NectarLink now turns the brightness about 1% down and back up, which works where ColorOS refuses the way it used
  before. Thanks to [@CeChang256](https://github.com/CeChang256)
  ([#1501](https://github.com/thtbee/nectarlink/pull/1501), [#1629](https://github.com/thtbee/nectarlink/pull/1629),
  [#1314](https://github.com/thtbee/nectarlink/issues/1314)).
- **Folder sync updates files on the phone again.** On some phones a file the PC changed never
  reached the phone, and sync kept retrying it with "can't put the copy in place". The phone now
  replaces the file that's there
  ([#1495](https://github.com/thtbee/nectarlink/issues/1495)).
- **The phone app no longer closes over an unusual notification.** On some phones, Android 16 in
  particular, a notification missing a field closed NectarLink while it read it. Such a
  notification is now skipped and the rest still reach the PC
  ([#1488](https://github.com/thtbee/nectarlink/issues/1488)).
- **Clicks on the PC's taskbar from the phone.** Controlling a Windows PC from the phone, clicks on
  taskbar icons could do nothing while Start worked. A click now moves the pointer onto the icon
  before pressing and holds the button for a moment as a real mouse does, which taskbars changed by
  ExplorerPatcher or Windhawk need, and a two-finger tap right-clicks where you tap
  ([#1487](https://github.com/thtbee/nectarlink/issues/1487)).
- **Home shows how a device is connected right away.** When a connection moved between Wi-Fi, a
  relay, USB tethering or Bluetooth, Home and the phone's widget kept showing the old way for
  several seconds until the next connection check. They now update as soon as the connection moves.
- **Phone notifications keep their icons, and stay on the phone once you walk away.** Right as a
  phone connected or refreshed its notifications, a list without the apps' icons could reach the
  PC after the one with them, and a notification could still slip through to the PC just after the
  phone said you'd walked away. Each PC now gets notification updates in the order they happen.
- **Phone screen mirroring no longer stays frozen after using the phone's own screen recorder.** On Android 13 and
  older, starting the recorder could stop the picture, and the PC went on showing the last one. Now the picture comes
  back once Android lets it go on, and the mirror ends if Android stopped it for good. Thanks to the reporter of
  [#1435](https://github.com/thtbee/nectarlink/issues/1435).
- **Screen mirroring no longer asks to continue when asking is off and Elevated is running.** With NectarLink open on
  the phone, some phones still showed "Share screen and sound?" each time you started a mirror with sound. Sharing now
  starts straight away there too. Thanks to the reporters of [#1453](https://github.com/thtbee/nectarlink/issues/1453)
  and [#1478](https://github.com/thtbee/nectarlink/issues/1478).
- **Home remembers which device you picked.** Switching from Home to Control PC, Deck, Desk,
  Webcam or Chat, or reopening the app, jumped back to the first paired device instead of the one
  you chose. Your choice is now saved on the phone and only falls back to the first device if the
  one you picked is no longer paired. Thanks to the reporter of
  [#1469](https://github.com/thtbee/nectarlink/issues/1469).
- **The phone says when the PC is on its hotspot.** A PC on the phone's own hotspot showed as just
  **Connected** on the phone's Home and widget. It now shows **On your hotspot**, as the PC's Home
  shows **Hotspot**. Thanks to the person who asked in
  [#1351](https://github.com/thtbee/nectarlink/issues/1351).
- **Fewer sudden closes on Windows while sharing the PC's screen with NVIDIA graphics.** When
  sharing stopped or the picture changed size, NectarLink shut down NVIDIA's video encoder while it
  was still working on the last frames on its own, and that work could then crash the app. Now the
  encoder finishes those frames first. Thanks to everyone who sent the crash reports
  ([#1259](https://github.com/thtbee/nectarlink/issues/1259),
  [#1449](https://github.com/thtbee/nectarlink/issues/1449)).
- **Type on phone no longer keeps the placeholder.** In Telegram and WhatsApp, typing from the PC
  into an empty message box left its placeholder in front of the text, so the box read
  "MessageHello". Some apps report the placeholder as the box's text, and NectarLink now spots
  that and starts from an empty box. Thanks to [@kedar284](https://github.com/kedar284) for
  reporting it in [#1454](https://github.com/thtbee/nectarlink/issues/1454).
- **Open and Show in folder work for photos saved to your gallery folder.** When Photos moved a
  received photo or video into the folder you picked for it, its row on Home still pointed at where
  it first landed, so **Open** failed and **Show in folder** opened the Desktop. Home now follows
  the file. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for reporting it in
  [#1451](https://github.com/thtbee/nectarlink/issues/1451) and fixing it
  ([#1456](https://github.com/thtbee/nectarlink/pull/1456)).
- **Clipboard permissions also apply when an AI agent pins or deletes a clip.** Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1457](https://github.com/thtbee/nectarlink/pull/1457)).
- **Folder sync skips links to other folders.** To sync a folder on another drive, select it directly. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1458](https://github.com/thtbee/nectarlink/pull/1458)).
- **Stopping a mirror with Elevated stays stopped.** Stopping it right as it started could make the
  phone ask for screen-capture consent anyway, or end a new mirror that had just replaced it. Thanks
  to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1459](https://github.com/thtbee/nectarlink/pull/1459)).
- **Elevated connects again after pairing on Android 17.** Pairing with Wireless debugging said the code was right,
  but Elevated then never connected, because the phone could remember one key while NectarLink kept another.
  NectarLink now makes only one. If your phone had this, pair once more. Thanks to
  [@rootless-dev](https://github.com/rootless-dev) ([#1460](https://github.com/thtbee/nectarlink/pull/1460)).
- **Esc closes only what's on top.** With a menu, sheet or panel open over a page that also
  closes on Esc, pressing Esc could do nothing at all, because both wanted the key. Now the topmost
  one takes it. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1474](https://github.com/thtbee/nectarlink/pull/1474)).
- **The phone's webcam state stays right after you stop or switch it.** A late update from the
  camera could mark a stopped webcam as running again, or give a restarted one the old size.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1475](https://github.com/thtbee/nectarlink/pull/1475)).
- **Live notifications keep their pace.** A progress or media notification could send an update
  early right after it was dismissed, and one that turned from quiet to live kept the slower pace.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1476](https://github.com/thtbee/nectarlink/pull/1476)).
- **Files saved from your phone get separate names even when only the capitalization differs,** like `Notes.txt` and
  `notes.txt`. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1477](https://github.com/thtbee/nectarlink/pull/1477)).
- **Crash reports say more:** on Windows, more of what led to the crash, and on Android, what NectarLink was waiting
  for when it stopped responding ([#1482](https://github.com/thtbee/nectarlink/issues/1482),
  [#1483](https://github.com/thtbee/nectarlink/issues/1483)).
- **On Linux laptops, the NVIDIA graphics card can stay asleep while you use the webcam, mirroring
  or screen sharing.** NectarLink tried the NVIDIA card first even while it was asleep to save
  battery, which woke it, and NVIDIA's driver then kept it awake until the app quit. While the
  NVIDIA card sleeps, NectarLink now uses the graphics built into the processor first, and wakes the
  NVIDIA card only if those can't do the job. PCs whose NVIDIA card is awake work as before
  ([#1493](https://github.com/thtbee/nectarlink/issues/1493)). Thanks to
  [@Konakonai](https://github.com/Konakonai) ([#1494](https://github.com/thtbee/nectarlink/pull/1494)).
- **Copying a file from the phone's storage notices when the file changed.** If a copy was
  interrupted and the file was edited on the phone without changing its size, the copy resumed and
  mixed old and new parts. It now checks the file's modified time too and stops with "file changed
  while copying". Unpairing a phone while a copy runs no longer leaves its row behind. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1567](https://github.com/thtbee/nectarlink/pull/1567)).
- **Phone notifications for transfers, links and PC media show even before NectarLink's service starts.** With the
  service off, such as for LocalSend with no paired PC or with **USB only**, Android dropped them. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1569](https://github.com/thtbee/nectarlink/pull/1569)).
- **Files queued over Bluetooth wait for Wi-Fi or a cable instead of failing.** Bluetooth carries
  no files, so a file sent while the phone was only reachable over Bluetooth used up its tries and
  failed. It now stays waiting in the queue, without starting, and goes as soon as Wi-Fi or a
  cable is back. Pausing or cancelling it while it waits works as usual. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1566](https://github.com/thtbee/nectarlink/pull/1566)).
- **Phone folders whose name has a `|` in it stay listed.** A folder picked under **Selected folders
  only** whose name had a `|` (common with Termux and some cloud apps) could vanish from the list, lose its
  access, or be removed along with another folder. Such names are now saved without the `|`, and
  folders saved by older versions load as before and keep their access. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1570](https://github.com/thtbee/nectarlink/pull/1570)).
- **The queue count leaves out a file that's already sending.** While a queued file was being
  sent, the sync badge, Nectar Island and the tray still counted it as waiting, and **Cancel all**
  in the queue panel showed over an empty list. They now count only what is still to go, and
  **Cancel all** leaves the file that's sending alone; it has its own cancel button in Transfers.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1565](https://github.com/thtbee/nectarlink/pull/1565)).
- **Agents can search text and chat conversations.** The `sms_threads` and `chat_threads` actions
  took a `query` but listed the newest conversations whatever it said. They now keep only the
  conversations whose names, numbers, title, app, sender or last message contain it, and a number
  is found however it is spaced. Thanks to [@army113](https://github.com/army113)
  ([#1617](https://github.com/thtbee/nectarlink/issues/1617)).
- **PC media plays again after a call more reliably.** With **Media during calls** set to
  **Pause** on Windows, media paused for a call could stay paused when the call ended, when the
  player was still seen playing for a moment after it was told to pause, as a browser tab can be.
  Media paused by the **Pause media on ring** rule plays again when the call ends too, as it did
  before 0.1.7, whatever **Media during calls** is set to.
  Only a player you start again yourself during the call is now left alone. Thanks to
  [@franmartosr](https://github.com/franmartosr)
  ([#1618](https://github.com/thtbee/nectarlink/issues/1618)).
- **Reduce motion also turns off the system's window animation,** so NectarLink's ordinary windows
  no longer move as they open or close on Windows and macOS. The Shelf already stayed still. Thanks to
  [@jed84](https://github.com/jed84) for the report
  ([#1694](https://github.com/thtbee/nectarlink/issues/1694)).
- **A phone's download you dismiss on the PC stays away while it runs.** Its notification came back
  each time its progress changed. Now only its end shows, once. The same goes for one you swipe away
  on the phone. Thanks to the person who reported it from the app, and to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for finding what brought it back after a restart
  ([#1723](https://github.com/thtbee/nectarlink/issues/1723), [#1761](https://github.com/thtbee/nectarlink/pull/1761)).
- **A PC you pair again while it's connected no longer shows as offline** on the phone.
- **A pairing that fails says why.** When you said the codes don't match, the other device could say the
  pairing was cancelled, and after a few minutes the reason on screen could change to an expired code.
- **On Linux, media keys and Bluetooth no longer stop working until you restart NectarLink.** A bug in the zbus
  library could cause that ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). NectarLink now has
  the version that fixes it.
- **Stop in Android's list of active apps keeps NectarLink off.** Android, or Elevated, started it again a
  few seconds later. Now it stays off until you open it, share something to it, or tap one of its tiles or
  widgets.
- **Open this PC's folders in setup lets the phone see them.** It turned on the phone's own files on the PC
  instead. Now it turns on what the phone needs: **See this PC's folders** for it, and **Your PC in your
  pocket**. What you turned on before stays as it is.
- **Pair a new phone in the Command palette shows the code.** It only opened Home.
- **A Mac no longer offers what it can't do yet:** **See this PC's screen** in setup, and **Wake from your
  phone** in Settings and the guide.
- **Uninstalling a phone app through an AI agent, the API or the command line leaves its clone and work copy
  alone.** They were removed too, with their data. It now needs Elevated's own helper: a phone that only has
  the add-on for custom ROMs no longer offers it.
- **An automatic update your phone refuses tells you, and isn't tried again every hour.** With no space for it,
  say, the phone app copied the whole update again at each check and said nothing. Now a notification says the
  update is there, and you start it.
- **Mirroring, the webcam and the microphone keep the phone awake for as long as you use them.** After 4 hours
  without a change the phone could go to sleep in the middle, and the picture turned black or stopped.
- **NectarLink in a work profile or for a second user leaves the main user's clipboard and app alone.** Copies there
  now go by hand, also with Elevated.
- **The NectarLink and USB only tiles ask to unlock the phone first.** Turning NectarLink on still works on the lock
  screen.
- **The NectarLink tile says Off when NectarLink isn't running.** With **Run in the background** off or **USB
  only** on, it said On after the app had stopped, and a tap quit an app that wasn't there. A tap starts it now.
- **A notification from your PC that's gone right away no longer stays on the phone.** It could be taken away
  before it was shown, and then stay until you swiped it.
- **NectarLink restored on a new phone runs its first setup again.** Android's backup brought over that setup
  was done, so it skipped pairing and permissions, kept the old phone's name, and stayed off if it was quit there.
- **A drive that fills up while files are saved says so on both devices,** also when a storage quota is what ran out.
  Before, the sending device only said it couldn't send.
- **The PC app stays quick after you send or receive thousands of files at once.** Its window looked for each of
  them on the disk again whenever you opened the chat or copied something, and could stop answering, longest with
  received files in a network folder. It now looks in the background.
- **A text goes only to who you picked for it.** While your first text to someone was still going out, starting one
  to someone else could end with the second text in the first person's conversation, or bring the first person back
  as who it's to. Nothing that comes late changes that any more, and a text that didn't go out, or that you left
  for another, waits above the conversations with its own recipient. Two people whose numbers end alike are no
  longer taken for one.
- **A phone call that ends no longer ends your WhatsApp call on the PC.** When a normal call rang during a call in an
  app and was declined or missed, the app's call lost its card and its **End** button on the PC, its sound went back
  to the phone, and paused music started again. Now only the call that ended goes. Update the phone too.
- **A "When phone rings" rule runs once per call.** It ran again when the phone learned the number or its ringer was
  silenced, so a rule could switch something on and straight off again.
- **The PC shows what came while the phone was away.** After a reconnect, an open conversation and the open call list
  stayed as they were until you clicked again.
- **Missed calls keep their badge while the window is minimized** on the **Calls** page. They counted as seen.
- **New picture messages and group texts count as unread on the PC,** in the list and in the badges, and **Sync read
  state with the phone** marks them read there too. Update the phone.
- **A text your phone did send no longer stays "Not sent" on the PC.** When the phone went away before it answered, the
  text showed twice, and you could send it again by mistake. It now says to check on the phone, until the phone's own
  messages show it.
- **Notifications from your PC go away on the phone once you clear them on the PC,** also after the phone app was
  updated or restarted.
- **A reply says when it may have gone out.** When the phone didn't answer in time, a reply from a notification read as
  failed, and an agent was told to send it again.
- **What you answer an agent counts, also after it stopped waiting.** After 45 seconds, a no wasn't counted, **Always
  allow** and **Always from this folder** weren't saved, and allowing did nothing without a word. Now they count, and
  NectarLink says that it happens once the agent asks again.
- **A problem report made on the PC keeps the log your phone shared** when you leave a part out, or go back and fix a
  word. It was lost, or the phone asked again.
- **Clicking a chat's notification opens that chat.** A click on a group without a name, or on one of two chats with the
  same name, could open another person's.
- **A message with a wrong date no longer freezes its chat.** One dated in the future kept the chat on top with its old
  text, and deleting the chat hid what that person wrote next.
- **An old code no longer comes back to the clipboard** when an app posts its notification again. **Copy one-time codes**
  also works with a phone whose clock is off by some minutes.
- **Unpairing a phone no longer brings back badges from another one.** The PC forgot what you had read on every phone.
  Pictures from conversations and photos of callers now also go from the PC's disk after 90 days, as the guide said.
- **A rule runs at most once in 5 seconds for a phone.** The app says when one was held back. Rules that lock the PC
  always run.
- **An AI agent asks for each Deck tile, and before it replaces a file on your phone.** **Always allow** is now for
  the one tile you saw, and a tile that types text asks every time. The window says what a tile opens, presses or
  runs.
- **Settings now shows when the local API couldn't start because another program was using its port.** It also says
  that tools that use it can make calls and send texts. If two phones have the same name, a tool has to say which one
  it means.
- **An AI agent's request to delete or copy photos shows them.** The window said only how many there were. It also
  says they go to the phone's trash.
- **The PC no longer says a phone has no contacts or calls when it only couldn't read them.** It says so, and keeps the
  contacts it had.
- **Setup on the PC shows the code when a phone starts pairing.** After **Install over USB** the phone showed a code to
  compare and the PC none, so pairing ran out of time. It also shows when you skip setup at that moment.
- **Setup on the phone shows the code also after its pairing step.** If you paired later, with the PC's code scanned at
  the last page, the phone showed nothing to compare and **Done** cancelled the pairing.
- **Setup on the phone stops searching for PCs when the screen goes off.** Left open at its pairing step, it kept asking
  the network and used battery.
- **On a Mac, setup, the features guide and the phone's files name the Mac's keys:** ⌘K, not Ctrl+K.
- **The phone's gamepad presses the right X and Y in games on Linux.** They were swapped.
- **The phone's gamepad does what your thumbs mean.** A finger that misses a button no longer lets go of the stick or
  moves one, quick swipes no longer press L3 or R3, a finger that lands while the controls hide doesn't stay pressed,
  and a swipe from the side doesn't close it: **Back** asks for a second press while you play. It keeps clear of the
  camera and respects the rotation lock.
- **The phone's gamepad says why it doesn't play:** when the PC turned off control in the middle of a game, and when
  the phone is connected over Bluetooth only.
- **A controller attached to the phone lets go of its sticks** when you pull down the notifications or leave the app.
  The game went on moving.
- **Several phones as gamepads don't disturb each other.** One that joined could make the PC let go of the others'
  buttons for a moment, and one that left could leave a controller behind for a minute.
- **Play, pause and skip on the PC also reach music apps on your phone that ignore other apps' controls,** as Apple
  Music may do. They go to such an app the way a headset's buttons do. The first press can take a moment, and a first
  skip may need a second press. Seeking in such an app still only works on the phone
  ([#1842](https://github.com/thtbee/nectarlink/issues/1842)).
- **On a PC with two graphics cards, your phone's screen is decoded on the one that draws it.** It could be decoded on
  the other one, and copying every picture between them made it stutter. When the one that draws can't decode H.265,
  the phone sends H.264. If a graphics driver stops in the middle, the picture comes back by itself after a few
  seconds. Windows ([#1822](https://github.com/thtbee/nectarlink/issues/1822)).
- **The PC's window opens in one go.** From the tray and at the start, it's on screen once it's drawn, not as an empty
  frame first. Windows.
- **A call started from Messages or Ctrl+K goes out on the SIM you picked under Call with.** It took the phone's own
  choice until you had opened **Calls** once since NectarLink started.
- **Ctrl+K no longer changes what the Calls page shows.** With two paired devices, one's calls and contacts could end up
  under the other's name. It also finds contacts again when several devices are paired: those of the phone you last
  opened in **Calls** or **Messages**.
- **Clearing your call history or deleting all the texts in a conversation on the phone now clears them on the PC
  too.**
- **Pairing goes on while you check the Wi-Fi.** Leaving NectarLink on the phone while it was still reaching the PC ended
  the pairing, and it then said the pairing had failed or was declined.
- **With two or more devices, a page stays on the one you opened.** When another device connected or dropped out,
  the page could close what you had open.
- **Long messages at the bottom of the PC's window show in full.** They were cut off after one line, and now stay
  longer as well.
- **Sending texts works while the phone is slow to list its conversations.** **Send** and **New message** switched
  off without saying why.
- **An automatic update waits for Save and Send on the Files page,** as it already did for transfers.
- **Photo backup counts a photo only once it's on the disk.** One written just before a power cut could be missing
  from the backup.
- **Uninstalling on Windows says when a backup of texts and calls goes too,** and how to save it as a file first.
- **On the Files page, what you pick or name no longer goes to another phone.** If the page went to another phone while you
  were choosing files, they were sent to that one.
- **In right-to-left languages, the arrow keys follow the photos.** In **Photos**, the left arrow went to the photo
  on the right.
- **Setup shows its steps when your Windows user name has an apostrophe** and you pick another folder.
- **Turning the phone no longer cancels the photo a PC asked for,** while Android asks for the camera. When the
  camera is refused, the PC says so.
- **Editing an older chat note on the phone keeps the new one you were writing.**
- **Sharing text with half an emoji no longer closes NectarLink on the phone.** Some apps cut text in the middle of
  one. A notification with such text also kept the others from the PC.
- **Find phone rings on Android 17 also after a restart or an update.** Android mutes an app that it started by itself,
  so the PC said the phone rings and nobody heard it. The PC's sound on the phone was silent for the same reason: a
  notification says so now, and opening NectarLink once brings the sound back.

## 0.1.7 (2026-12-14)

The Shelf is now your clipboard history, with pins, search and Incognito, and you can arrange Home
on the PC and on the phone. Your phone's stylus draws on a Windows or Linux PC, a Windows PC can
share a single app with the phone, and files go by QR code to any phone or computer nearby, with
no app on it. Settings are rebuilt on both apps. The PC can browse the phone's files and back up
its texts and calls, and NectarLink can run on a server with no screen. The Mac app now runs on
Intel Macs too, with Nectar Island in the menu bar and macOS's own notifications, and Linux gets
downloads for 64-bit ARM. Connections use post-quantum encryption and updates are signed.
NectarLink now also speaks French, Traditional Chinese, Korean and Arabic.

**Mac users need macOS 14.4 or newer.** When updating from 0.1.6, macOS may ask for Keychain
access again. Choose **Always Allow** for NectarLink to use your existing pairings. If you
declined, reopen NectarLink and try again. If a permission stops working, turn it off and back on
in **System Settings › Privacy & Security**.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.7-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-x64-setup.exe) | Windows | Windows 10 (2004+) or 11, 64-bit Intel or AMD |
| [Nectarlink-0.1.7-arm64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-arm64-setup.exe) | Windows on ARM | Windows 11 on ARM (Snapdragon) |
| [Nectarlink-0.1.7-macos-universal.dmg](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-macos-universal.dmg) | Mac (preview) | macOS 14.4 or newer, Apple silicon or Intel |
| [nectarlink_0.1.7_amd64.deb](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/nectarlink_0.1.7_amd64.deb) | Ubuntu, Debian | Ubuntu 24.04 or newer, Debian 13, 64-bit Intel or AMD |
| [nectarlink_0.1.7_arm64.deb](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/nectarlink_0.1.7_arm64.deb) | Ubuntu, Debian | Ubuntu 24.04 or newer, Debian 13, 64-bit ARM |
| [nectarlink-0.1.7-1.x86_64.rpm](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/nectarlink-0.1.7-1.x86_64.rpm) | Fedora, openSUSE | Fedora 40 or newer, 64-bit Intel or AMD |
| [nectarlink-0.1.7-1.aarch64.rpm](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/nectarlink-0.1.7-1.aarch64.rpm) | Fedora, openSUSE | Fedora 40 or newer, 64-bit ARM |
| [Nectarlink-0.1.7-x86_64.AppImage](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-x86_64.AppImage) | Other Linux | A distribution from 2024 or newer (glibc 2.39), 64-bit Intel or AMD |
| [Nectarlink-0.1.7-aarch64.AppImage](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-aarch64.AppImage) | Other Linux | A distribution from 2024 or newer (glibc 2.39), 64-bit ARM |
| [Nectarlink-0.1.7-linux-x86_64.tar.gz](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-linux-x86_64.tar.gz) | Other Linux | As the x86_64 AppImage |
| [Nectarlink-0.1.7-linux-aarch64.tar.gz](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-linux-aarch64.tar.gz) | Other Linux | As the aarch64 AppImage |
| [Nectarlink-0.1.7-linux-x86_64-cli.tar.xz](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-linux-x86_64-cli.tar.xz) | A Linux server (the `nectarlink` command only) | glibc 2.39 or newer, 64-bit Intel or AMD |
| [Nectarlink-0.1.7-linux-aarch64-cli.tar.xz](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-linux-aarch64-cli.tar.xz) | A Linux server (the `nectarlink` command only) | glibc 2.39 or newer, 64-bit ARM |
| [Nectarlink-0.1.7-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/Nectarlink-0.1.7-android.apk) | Android | Android 8.0 or newer |

All are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.7/SHA256SUMS.txt).
On Linux, `curl -fsSL https://github.com/thtbee/nectarlink/releases/latest/download/install.sh | sh`
picks the right one. Installed copies update themselves; the Mac app doesn't yet.

### New

- **The Shelf is now your clipboard history.** Pinned clips stay at the top, in the order you drag
  them into, with recent clips under them. Search and the device the Shelf sends to share the top
  row, and **All**, **Text**, **Links**, **Images** and **Files** show one kind at a time. Each clip
  has **Copy**, and a menu to pin it, send it, edit its text on this PC, move it or delete it. The
  Shelf now closes when you click outside it; the pin at its top keeps it open. A send you queue
  keeps going to the device you picked for it, even if you pick another during the Undo. With more
  than one device paired, click the device's name in the top row to pick another device to send to;
  the Shelf remembers it on this PC. Drag a clip into any app, Firefox and other browsers included,
  and drag files in from File Explorer: the Shelf stays open while you do. Thanks to
  [@UmarAlMukhtar](https://github.com/UmarAlMukhtar)
  ([#1254](https://github.com/thtbee/nectarlink/pull/1254)), and to
  [@jed84](https://github.com/jed84) for asking
  ([#1167](https://github.com/thtbee/nectarlink/issues/1167),
  [#1169](https://github.com/thtbee/nectarlink/issues/1169),
  [#1168](https://github.com/thtbee/nectarlink/issues/1168),
  [#1239](https://github.com/thtbee/nectarlink/issues/1239),
  [#1295](https://github.com/thtbee/nectarlink/issues/1295),
  [#1296](https://github.com/thtbee/nectarlink/issues/1296)), and to whoever sent
  [#1324](https://github.com/thtbee/nectarlink/issues/1324).
- **Incognito and limits for clipboard history on the PC.** Incognito, on the Shelf or in **Settings
  › Clipboard**, stops this PC saving new clips while clipboard sync carries on, and the Shelf says
  when it's on. Settings sets how many clips to keep (pins don't count) and for how long, and asks
  first when a tighter limit would delete some. **Clear history** on the Shelf clears the last 15
  minutes, hour, 8 hours or day and keeps your pins, or everything after asking. **Clear history**
  on Home and **Clear** in Settings keep your pins too; to remove them as well, tick **Also remove
  pinned clips** when the Shelf asks. Thanks to [@aihehye](https://github.com/aihehye)
  ([#1276](https://github.com/thtbee/nectarlink/pull/1276)), and to
  [@jed84](https://github.com/jed84) for asking
  ([#1240](https://github.com/thtbee/nectarlink/issues/1240),
  [#1303](https://github.com/thtbee/nectarlink/issues/1303)).
- **Move and resize the Shelf, and open it from the screen edge.** Drag its top to move it and a
  bottom corner to resize it. It opens there next time, and back on a screen you still have if one
  is unplugged. **Settings › Clipboard** can close it after you copy a clip, unless it's pinned
  open, and on Windows open it when the pointer reaches the left or right edge of the main screen,
  with an optional line marking the spot. That waits while a full-screen app or game is in front.
  Thanks to [@aihehye](https://github.com/aihehye)
  ([#1276](https://github.com/thtbee/nectarlink/pull/1276)), and to
  [@jed84](https://github.com/jed84) for asking
  ([#1239](https://github.com/thtbee/nectarlink/issues/1239),
  [#1346](https://github.com/thtbee/nectarlink/issues/1346),
  [#1353](https://github.com/thtbee/nectarlink/issues/1353)).
- **Double-click a clip in history to copy it.** Double-clicking any text, link or image item in
  the Shelf or in Home's Clipboard history sheet puts it back on your clipboard right away, while
  single clicks and the Copy button work as before. On the Shelf, it also respects **Close Shelf
  after copying**. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1285](https://github.com/thtbee/nectarlink/issues/1285)).
- **Choose whether re-copied clips move to the top of history.** Under **Settings › Clipboard ›
  Clipboard history**, **Move a copied item to the top** (on by default) moves an existing unpinned
  clip to the top of Recent and updates its timestamp whenever you copy it again (either in another
  app or from history itself). Turn it off to keep items where they were first saved. Pinned clips
  always keep their pinned position. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1293](https://github.com/thtbee/nectarlink/issues/1293)).
- **Wait before closing an unpinned Shelf.** Under **Settings › Clipboard › Shelf**, **Close Shelf
  after leaving it** lets an unpinned Shelf stay open for 5, 15 or 30 seconds, or 1, 5 or 15
  minutes after you click away, instead of closing right away (the default). Coming back to the
  Shelf cancels the countdown, a pinned Shelf ignores it, and Esc and Close still hide it at once.
  Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1344](https://github.com/thtbee/nectarlink/issues/1344)).
- **Hide the device name under clips in the Shelf.** Under **Settings › Clipboard › Shelf**, turn
  off **Show which device each clip came from** (on by default) to drop the device label under
  clips in the Shelf while keeping the time. Thanks to [@jed84](https://github.com/jed84) for
  asking ([#1280](https://github.com/thtbee/nectarlink/issues/1280)).
- **Keep chosen apps out of clipboard history on Windows.** **Settings › Clipboard › Apps kept
  out of clipboard history** takes any app you pick from the ones running, or its `.exe`. Set each
  app to **Excluded** (neither saved to clipboard history nor sent to other devices) or **History
  only** (kept out of history on both devices while still syncing the latest copy). New apps start
  as Excluded, so a list from before works the same. What a password manager marks private is
  never saved to history and never syncs as a normal copy, even from a History only app. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1279](https://github.com/thtbee/nectarlink/issues/1279)).
- **Arrange Home your way.** In **Customize** (or `Ctrl+E`), drag any card on the PC's Home to where
  you want it and it snaps into place; drag its sides to make it wider or narrower and its bottom
  edge to make it smaller or larger. Cards line up on a grid of 12 columns with the same gap
  everywhere, close up when one is hidden, and stay readable in a narrow window. The arrow keys move
  the card you're on and `Shift` with the arrow keys resizes it. Each card also has a **…** menu (or
  right-click it) to move it, resize it, hide it, or choose what it shows, and the bar has Undo,
  Redo, Reset and **Add cards**, which also lists what's on Home. Each phone keeps its own Home, and
  **Use for all phones** shares one. Everything works from the keyboard and with a screen reader.
  **Call**, **Webcam**, **Waiting to send** and **Transfers** are cards you can move and resize too.
  They still show only while something is going on; while you customize, each shows faded with what
  it's for, and at Small the queue and the transfers show three and say how many more. Now playing
  stays in the phone card, beside the phone (under it in a narrow window), and gets a card of its
  own only when the phone card is Small. The camera tiles moved into Quick actions, and calls and
  transfers stay at the top. In Phone controls, **Phone as speaker**, **Play on phone** and **Phone
  sound on this PC** are small toggles beside the phone's own, at every size
  ([#1093](https://github.com/thtbee/nectarlink/issues/1093)). Thanks to
  [@jed84](https://github.com/jed84) for asking
  ([#476](https://github.com/thtbee/nectarlink/issues/476),
  [#1196](https://github.com/thtbee/nectarlink/issues/1196)), to Del on Discord, and to the Discord
  community for the idea of placing and sizing cards freely.
- **Arrange Home on Android.** On the phone, the PC card now splits into **PC**, **Control**,
  **Send**, **Sound** and **System & power** cards alongside **Now playing**, **LocalSend**,
  **Clipboard history** and **Timeline**, with device chips at the top when two or more devices are
  paired. The PC card comes first, with the PC's name as its title, then **Control** and **Now
  playing**. Live banners and requests stay above the cards; setup prompts, the send queue and
  transfers sit under the PC card and the controls after it, also on a Home you already arranged.
  The **×** on **Permissions & setup** hides it until something new needs setting up (**Settings ›
  Power and permissions** still lists everything), and **Clear** on **Transfers** takes off the
  finished ones. Tap the pencil button to open **Edit Home**, or long-press any card's header to
  resize (**S** / **M** / **L**), hide (with **Undo**), choose which buttons appear on **Control**,
  **Send** or **System & power**, or toggle **Hide when nothing plays** on **Now playing** (on by
  default). **Waiting to send** and **Transfers** move and resize like the others, and show only
  while something is going on. A card's chevron folds it, and **Show Now playing on Home** in
  **Settings › Appearance** hides Now playing. In **Choose what it shows**, something the PC can't
  do is greyed out with the reason, such as **Needs setup on the PC** when hibernation is off. A
  Linux PC offers **Restart**, and a PC whose Bluetooth is off shows it off, with a tap to turn it
  back on. **Add cards** also works as a full list editor, every device keeps its own layout with
  **Use for all PCs** when two or more PCs are paired, and **Settings › Appearance › Reset Home on
  all devices** restores the defaults with **Undo**. Full TalkBack custom actions cover moving,
  resizing, choosing and hiding cards. Thanks to [@w-rakeeb](https://github.com/w-rakeeb) for the
  folding Now playing card ([#902](https://github.com/thtbee/nectarlink/pull/902)), and to Del and
  Salme Bale on Discord ([#476](https://github.com/thtbee/nectarlink/issues/476),
  [#900](https://github.com/thtbee/nectarlink/issues/900),
  [#913](https://github.com/thtbee/nectarlink/issues/913)).
- **Draw on a Windows or Linux PC with your phone's or tablet's stylus.** Viewing the PC's screen,
  the stylus is the PC's own pen: drawing apps get its pressure, tilt, hover, eraser end and side
  button through Windows Ink or libinput, and a palm resting on the screen presses nothing. On the
  phone, **Settings › Screen and control › Stylus** picks what the side button does and how hard to
  press, or makes the stylus a finger again. Thanks to
  [@pseudofractal](https://github.com/pseudofractal)
  ([#1247](https://github.com/thtbee/nectarlink/issues/1247)).
- **Share one app from your Windows PC, and pick the stream's quality.** In **Control PC ›
  Screen**, **Choose what to share** shows each of the PC's screens with a preview, and its
  **Applications** tab lists the open app windows: pick one and the phone shows only that app,
  view-only and without sound. The quality button sets 480p, 720p or 1080p at 15, 30 or 60 fps,
  the phone's **Settings › Screen and control** sets what a stream starts with, and the PC can set its own
  under **Settings › Screen**. Thanks to [@w-rakeeb](https://github.com/w-rakeeb)
  ([#968](https://github.com/thtbee/nectarlink/pull/968)).
- **Share files by QR code with any phone or computer nearby.** Pick **Share by QR code** in the
  device list or the command palette, choose files, and another device on the same network scans
  the code to download them in its browser, and can send files back to this PC when you turn that
  on. It needs no app and no pairing on the other device, and nothing leaves your network: the PC
  serves the page itself, the link holds a random code, and it ends after 10 minutes or when you
  stop sharing. A file sent to the PC is turned down when the drive has no room for it. On a
  network Windows calls public, the sheet says the link may not open and points to the
  Connection Doctor.
  Thanks to [@krakotay](https://github.com/krakotay) for the idea
  ([#1229](https://github.com/thtbee/nectarlink/issues/1229),
  [#745](https://github.com/thtbee/nectarlink/pull/745)).
- **Settings by feature, on one page if you like.** Settings has 22 sections in three groups: your
  devices, the features (Calls, Messages, Notifications, Photos, Files, Clipboard, Screen, Camera,
  Sound and media, Control, and Lock, unlock and wake) and the app. Each feature has a card for
  every paired device with its switches, so a phone's camera switch sits under Camera, not in a list
  of 20. A switch the phone hasn't allowed yet is greyed with the reason, and **Ask on phone** sends
  the phone a notification that opens the right screen. **Permissions** shows what each device
  allows, and a section is marked **Needs permission** when something you turned on can't work yet.
  **Appearance › Settings layout** offers **One page**, where every section folds open in place and
  search finds settings in folded ones; narrow windows always use it, and after this update Settings
  asks once whether to try it. Links to the old sections still land in the right place. Thanks to
  [@kedar284](https://github.com/kedar284) and [@decipher3114](https://github.com/decipher3114), and
  to the NectarLink community on Discord for the reports
  ([#813](https://github.com/thtbee/nectarlink/issues/813),
  [#293](https://github.com/thtbee/nectarlink/issues/293)).
- **A new Settings on the phone.** It opens on a short list: what needs you, only when something
  does (up to three, each with its one button), your devices, then this phone's sections and the
  app's, each with a line of what's inside. Texts, calls, contacts and photos show there only once a
  paired PC asks for them, and something you allow in Android's own settings goes as soon as you're
  back. A section opens a short page, and each paired device has its own page, with its name at the
  top, holding only what it may do on this phone. **Power and permissions** shows Standard, Assist
  and Elevated as one thing, with every Android permission in one list, and a switch that needs
  Elevated says so and offers **Set up**. Search finds every setting, says where it is, and lands on
  the row itself. Tap the Settings tab again to search. On a tablet, the list and the page sit side
  by side. Everything keeps its value, and a guide's **Show me** or a PC's **Ask on phone** opens
  the right page and row, as do the Guide's setup steps.
- **Browse the phone's files in NectarLink.** The Photos page has a **Files** view of the phone's
  storage: folders and files with their icons, sizes and dates, breadcrumbs, places for the usual
  folders, sort, and search in the folder. Open a file in the PC's app for it, save files and whole
  folders to the PC, drag files in (or click **Add files**) to send them to the folder shown,
  rename, make folders, and delete. Delete asks first and says where things go: photos, videos and
  music to the phone's trash, other files for good. A file that could run a program doesn't open
  from the phone, and the copy Open makes is marked as a download. It works with the keyboard and
  screen readers, and uses the same **Browse this phone's storage** switch on the phone as File
  Explorer. Thanks to [@mdziczkowski](https://github.com/mdziczkowski) and to the reporter of
  [#734](https://github.com/thtbee/nectarlink/issues/734) for asking
  ([#761](https://github.com/thtbee/nectarlink/issues/761),
  [#734](https://github.com/thtbee/nectarlink/issues/734)), and to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1118](https://github.com/thtbee/nectarlink/pull/1118)).
- **A path bar in the phone's Files, and Move to.** In **Photos › Files**, a long path keeps the
  folder you're in and folds the ones before it into "…". Click the empty part of the path bar,
  or press Ctrl+L, to type or paste a path and press Enter, or to copy it. Search folds into its
  magnifier until you use it. **Move to…** moves what's picked to another folder on the phone:
  open that folder, then **Move here**. The buttons above Photos and Files are one size, and
  **Save to folder…** is under **More** next to them. Thanks to
  [@yiriyangguang](https://github.com/yiriyangguang) for asking
  ([#1104](https://github.com/thtbee/nectarlink/issues/1104)).
- **Photos and videos show thumbnails in the Files view and in Windows File Explorer.** Browsing
  your phone's storage in NectarLink on a direct Wi-Fi or USB connection, photo and video rows load
  small thumbnails as they scroll into view and keep them on disk. File Explorer shows them too,
  from the same cache, without downloading the whole file. If NectarLink isn't running, or the phone
  doesn't answer within a few seconds, Explorer shows plain file icons. Explorer's thumbnails need
  the normal install (in Program Files), with NectarLink not running as administrator. Older phone
  versions keep showing the usual file icons. Thanks to
  [@liuyixin0302](https://github.com/liuyixin0302) for asking
  ([#1333](https://github.com/thtbee/nectarlink/issues/1333)).
- **Back up your texts and calls on your PC.** Turn on **Back up texts and calls** for a phone in
  **Settings › Messages** on the PC, and on the phone under that PC's **Backup**. The PC then keeps
  a copy of the phone's texts, picture messages and call history, encrypted on Windows and macOS,
  once a day while the phone is connected, keeping only what's new. It only reads: nothing on the
  phone changes. **Save as file** writes it all to one JSON file you can keep, and **Delete**
  removes it from the PC and turns the switch off. A backup stays when you unpair its phone, and
  Settings still lists it. Off by default on both devices. On Android it's in the GitHub build
  only: the Google Play and F-Droid builds don't have it. Thanks to [@farfromrefug](https://github.com/farfromrefug)
  for the plan ([#755](https://github.com/thtbee/nectarlink/issues/755)).
- **NectarLink on a server.** `nectarlink daemon` keeps a computer without a screen, like a Linux
  server, NAS or Raspberry Pi, online as a NectarLink device. Pair it from your phone or PC with
  `nectarlink pair`, send it files, and have it keep the text you send in a file or hand it to a
  command of yours. `nectarlink status`, `send`, `clip` and `ring` go through the running daemon.
  Your phone and PCs show it as a server with only what it can do, and phones never send it their
  notifications. Settings live in `node.toml`. The `.deb` and `.rpm` include the `nectarlink`
  command with systemd units for it, and it comes as its own download for x86_64 and 64-bit ARM
  Linux with glibc 2.39 or newer, without the desktop app. See [NectarLink on a
  Server](https://github.com/thtbee/nectarlink/blob/main/docs/guide/headless.md). Thanks to [@BraveMomo](https://github.com/BraveMomo) for asking
  ([#731](https://github.com/thtbee/nectarlink/issues/731)), and to
  [@localzet](https://github.com/localzet) for the ARM64 download
  ([#853](https://github.com/thtbee/nectarlink/pull/853),
  [#791](https://github.com/thtbee/nectarlink/issues/791)).
- **One Mac app for Apple silicon and Intel.** The Mac download is now
  `Nectarlink-<version>-macos-universal.dmg`, which runs on both, from macOS 14.4 on. Once
  NectarLink has an Apple Developer ID, the build signs and notarizes it, so macOS opens it
  without **Open Anyway**. Thanks to [@farfromrefug](https://github.com/farfromrefug)
  ([#484](https://github.com/thtbee/nectarlink/pull/484)).
- **Nectar Island in the Mac's menu bar.** On a Mac the Island lives in the menu bar, the way
  macOS shows its own Live Activities: NectarLink's icon shows a call's time, a transfer's
  percentage, or a small note while something plays, and a click opens the Island's card under
  it. A ringing call opens the card by itself, or rings as a notification when the icon can't be
  seen. It's on by default; switch off **Nectar Island** in **Settings › General** to turn it off,
  or pick **Floating** under **Island style** for the pill below the menu bar, which stays for
  anyone who had it on. The icon's menu has **Now playing** now too.
- **Mac notifications with buttons.** Notifications on a Mac come through macOS's own
  notification center now: a call rings with **Answer** and **Decline**, messages have **Reply**
  and the phone app's buttons, progress updates in place, and what the phone clears goes from the
  Mac too. They follow Focus. If macOS was told not to allow them, Home says so, and **Turn on**
  opens the setting. While Nectar Island shows a call where you can see it, it doesn't ring as a
  notification as well.
- **The phone as a webcam on a Mac.** The Mac app now carries the NectarLink Webcam camera
  extension, and **Set up** next to **Virtual camera add-on** installs it. macOS asks you to allow
  it once, in System Settings › General › Login Items & Extensions › Camera Extensions, and
  NectarLink says when it's waiting for that or why the install failed. Before, the phone's
  **Start webcam** had nothing to send to on a Mac. macOS only installs it from a signed app, so
  until NectarLink has an Apple Developer ID, **Set up** stays greyed out and says so. Thanks to
  [@farfromrefug](https://github.com/farfromrefug)
  ([#527](https://github.com/thtbee/nectarlink/pull/527)).
- **The desktop app on 64-bit ARM Linux.** NectarLink now comes as a `.deb`, `.rpm`, AppImage and
  tarball for 64-bit ARM Linux with glibc 2.39 or newer (Ubuntu 24.04 and later, Debian 13, Fedora
  40 and later). The one-line install picks them by itself, and the app updates itself as it does
  on Intel and AMD PCs. Thanks to [@User123456000](https://github.com/User123456000) for
  asking and [@localzet](https://github.com/localzet) for the ARM builds in CI
  ([#531](https://github.com/thtbee/nectarlink/pull/531), [#356](https://github.com/thtbee/nectarlink/issues/356)).
- **Post-quantum encryption for connections.** The link between your devices and LocalSend
  transfers now agree their keys with X25519MLKEM768, which pairs the usual X25519 with the
  post-quantum ML-KEM, so traffic recorded today stays private even if a quantum computer can one
  day break X25519. A device on 0.1.6 or older, or another LocalSend app without it, still
  connects as before.
- **Signed updates.** The feed that tells the apps which build to install is now signed with Ed25519
  and the post-quantum ML-DSA-65, and the PC and phone apps check both signatures against a key
  built into them before they trust it. Without that key, nobody can point your updates at another
  build, even someone who got into the project's GitHub releases. A feed whose signature doesn't
  hold shows as a failed check, never as "up to date". Each feed also says when it was signed: the
  apps refuse one older than the newest they've read, and one signed long ago (180 days on Stable,
  60 on Nightly) counts as no update known.
- **The phone app for Google Play and F-Droid.** Next to the app on GitHub, which stays as it is,
  the phone app now builds for Google Play and for F-Droid. The F-Droid build is the GitHub app
  without its own updater, since F-Droid updates it, and its anonymous daily count is off until
  you turn it on. The Google Play build leaves out what Play doesn't allow: it doesn't update
  itself or install apps sent from a PC, and phone storage on the PC uses the folders you pick.
  It says what it shares before Android asks for texts, calls, contacts, photos, notifications or
  your list of apps. With Elevated it never starts the camera or microphone without a tap on the
  phone, never skips Android's own prompt to share the screen, leaves one-time codes Android hides
  alone, turns Wireless debugging back on only if you ask it to, and doesn't let a PC stop, clear
  or turn off other apps. Uninstalling an app or
  deleting photos from the PC asks on the phone, and the PC says to confirm there.
  Neither build is in a store yet. Thanks to [@aihehye](https://github.com/aihehye) for the
  F-Droid build ([#630](https://github.com/thtbee/nectarlink/pull/630),
  [#344](https://github.com/thtbee/nectarlink/issues/344)).
- **NectarLink in French.** The phone and the PC apps speak French (Français). It's picked for you
  on a phone or PC set to French, or in Settings › General › Language on the PC and Settings ›
  Appearance › Language on the phone. Thanks to
  [@Marigo001](https://github.com/Marigo001) for asking
  ([#1335](https://github.com/thtbee/nectarlink/issues/1335)).
- **NectarLink in Traditional Chinese.** The phone and the PC apps speak Traditional Chinese
  (繁體中文), with Taiwan's terms. It's picked for you on a phone or PC set to Traditional
  Chinese (Taiwan, Hong Kong or Macau), or in Settings › General › Language on the PC and
  Settings › Appearance › Language on the phone. Thanks to
  [@GazCore](https://github.com/GazCore) for the whole translation
  ([#1097](https://github.com/thtbee/nectarlink/pull/1097)).
- **NectarLink in Korean.** The phone and the PC apps speak Korean (한국어). It's picked for you on a
  phone or PC set to Korean, or in Settings › General › Language on the PC and Settings ›
  Appearance › Language on the phone. Thanks to [@1awardjun](https://github.com/1awardjun)
  ([#1202](https://github.com/thtbee/nectarlink/pull/1202)).
- **NectarLink in Arabic.** The phone and the PC apps speak Arabic (العربية), laid out right to
  left. It's picked for you on a phone or PC set to Arabic, or in Settings › General › Language
  on the PC and Settings › Appearance › Language on the phone. On the PC the sidebar sits on the right and the pages, Settings, lists, menus and
  prompts follow. The touchpad's mouse buttons, the arrow keys, media controls, progress bars and
  the phone's own screen keep their left-to-right order. Thanks to
  [@salahadoroobi](https://github.com/salahadoroobi)
  ([#1192](https://github.com/thtbee/nectarlink/pull/1192)), and to
  [@kh2000629kh-oss](https://github.com/kh2000629kh-oss) for the clear report
  ([#1251](https://github.com/thtbee/nectarlink/issues/1251)).
- **A Simplified Chinese README.** Thanks to [@godmid](https://github.com/godmid)
  ([#1385](https://github.com/thtbee/nectarlink/pull/1385)).
- **Limits while your phone is away from the PC.** On the phone, under **Settings › Your devices**,
  pick a PC and choose what it gets only while the phone is near: its notifications, mirroring and
  control, and clipboard sync. Near means in the same room (by the PC's Bluetooth signal), on the
  same network, or at the desk. While you're away the PC's Home says notifications are held, and
  when you're back the feed fills in without pop-ups. Mirroring stops when you walk away, and **Find
  my phone** always works. When the phone can't tell, it says why, and **I'm at <PC>** counts as
  near for an hour. The PC can also run rules **When phone moves away** and **When phone comes
  back**, such as locking itself, never while someone is using it. Macs now send the Bluetooth
  signal too, so **Wake when PC is nearby** works with them. With a PC on an older version, the
  phone asks you to pick the same network first. It guards against a screen left unattended, not
  against someone relaying Bluetooth on purpose. Thanks to
  [@TheDaoOfCoding](https://github.com/TheDaoOfCoding) for asking
  ([#862](https://github.com/thtbee/nectarlink/issues/862)).
- **Swipe between the Desk clock, Deck and Remote.** On the phone, the Desk clock now has three
  pages you can swipe between, with small dots at the top. The tray's **Deck** and **Remote**
  buttons jump to those pages and Back returns to the clock. Under **Customize**, **Go back to the
  clock after** (Off, 45 s, 90 s or 3 min) slides back to the clock when you leave another page
  alone. It waits while you're typing, dragging or using the air mouse. Thanks to whoever sent the
  report ([#1356](https://github.com/thtbee/nectarlink/issues/1356)).
- **A calmer Desk clock, and charging limit alerts on Android.** At rest Desk clock shows only the
  time, as big as the screen allows, the date, one line with the phone's battery and the PC, and
  what the PC plays. A tap brings up one tray from the bottom with every control: the song and the
  PC's volume, **Remote**, **Deck**, **Lock PC** (hold it to lock, so a stray tap can't; while the
  PC is locked it's **Unlock PC**, with the same fingerprint check as elsewhere), **Night**,
  **Customize** and **Exit**; it slips away after 6 seconds. **Night** takes the screen as dim as it
  goes, by hand or by the light sensor, and everything lit moves a little each minute against
  burn-in. It follows your theme's colors and fonts and your 12 or 24 hour setting, works in
  landscape and on small phones, has **Stacked** digits in **Customize**, and opens with the PC
  asleep, offering **Wake**. **Battery limit alerts** (off until you turn them on, in **Settings ›
  Battery and background** or **Customize**) remind you to unplug at 80% and plug in at 20%, or the
  levels you pick, with **Snooze 15 min**, quiet at night. Android doesn't let apps stop charging,
  so they only remind. The phone sends its limits so your PCs alert at the same levels, and the PC's
  **Full charge target** now goes 75, 80, 85, 90 or 100%. On the PC, **Use USB debugging** now says
  Elevated also starts over Wireless debugging on the phone. Thanks to whoever sent the report
  ([#1219](https://github.com/thtbee/nectarlink/issues/1219)), and to the person who asked in
  [#1341](https://github.com/thtbee/nectarlink/issues/1341).
- **Unlock PC from the phone's Home screen in one tap.** A new 1x1 **Unlock PC** widget unlocks
  your PC, and the PC still asks for your fingerprint every time. With more than one PC, the first
  tap asks which one it's for. It says when the PC isn't connected or unlocking is off, and why
  the PC won't unlock. Thanks to the person who asked in
  [#1341](https://github.com/thtbee/nectarlink/issues/1341).
- **Turn the PC's screens off from the phone.** **Turn the screens off** on the Deck, or **Screen
  off** on the phone's **System & power** card, leaves the PC running with its screens off. Move the
  mouse or press a key to wake them. **Screen off** is off until you pick it in **Choose what it
  shows**. It works on Windows (not on PCs that sleep the Modern Standby way, where it would sleep
  the PC), on a Mac, and on Linux with X11, GNOME, KDE Plasma or niri. Thanks to Salme Bale on
  Discord, and to the person on Discord who asked for the Deck tile.
- **Zoom the PC's screen from the phone.** The PC remote's Touchpad has a small zoom pill in its
  corner: zoom the whole monitor in or out a step, or back to normal, for when you're too far away
  to read it. While it's zoomed, the view follows the pointer, so moving on the touchpad looks
  around. It uses the screen magnifier on Windows, and on Linux GNOME's Zoom or KDE Plasma's Zoom
  effect. The Deck has **Zoom in**, **Zoom out** and **Magnifier off** tiles too. Not on Mac yet.
  Thanks to Salme Bale on Discord for asking.
- **A mouse pointer on the PC's screen on your phone.** In full screen, **Mouse** puts a pointer
  on the picture: drag to move it, tap to click, hold then drag to select, two fingers to scroll
  or zoom. Pinch now always zooms the picture. Thanks to
  [@yiriyangguang](https://github.com/yiriyangguang) for the detailed ideas
  ([#775](https://github.com/thtbee/nectarlink/issues/775)).
- **Customize Screen controls and pin Deck actions on Android.** In **Control PC › Screen**, tap the
  edit button to rearrange or hide built-in controls, pin Deck actions, and optionally hide the
  touchpad, with separate per-PC layouts for normal and fullscreen views and a one-tap reset to
  defaults. Pinned actions stay linked to their Deck tiles even when tiles are added or removed.
  Thanks to [@vladikchi](https://github.com/vladikchi)
  ([#1145](https://github.com/thtbee/nectarlink/pull/1145),
  [#1144](https://github.com/thtbee/nectarlink/issues/1144)).
- **A scroll wheel beside the touchpad.** In **Control PC**, the Touchpad and Air mouse pads have a
  narrow strip at their right edge: drag it up or down to scroll the PC with one finger. TalkBack
  gets **Scroll up** and **Scroll down** actions on it. Thanks to
  [@m-uvex](https://github.com/m-uvex) ([#978](https://github.com/thtbee/nectarlink/pull/978)).
- **Hands-free Air mouse toggle.** In **Control PC › Air mouse**, **Keep aiming** below the pad
  keeps gyroscope aiming active without holding a finger down, so you can move the pointer and
  click **Left** and **Right** with one hand. Two-finger scrolling still pauses the pointer, and
  **Keep aiming** turns off on its own if you leave the app or lock the phone.
- **Play touch games with the keyboard.** With `Elevated`, the mirror window can map keys to taps
  and `W` `A` `S` `D` to an on-screen joystick, several at once, set up right on the picture and
  saved per app. Profiles can be shared as files. Idea from
  [@BraveMomo](https://github.com/BraveMomo)
  ([#739](https://github.com/thtbee/nectarlink/issues/739)).
- **Drag files out of the mirror onto your PC.** **Drag files to your PC** in a mirroring or
  app window's toolbar opens a tray with the phone's latest photos and videos, the newest files
  in its Download folder, and what it just shared with the PC. Drag one onto the desktop, a
  folder or an app. A file that isn't on the PC yet comes over first, with its progress on the
  tile, and the drag starts as soon as it's here. Files the phone shares while its window is
  open also show in a chip you can drag straight out. The screen-edge drop pill leaves all of
  these alone, so one let go over it isn't sent back to the phone. Dropping files from the PC
  onto the window still sends them to the phone. Thanks to [@aihehye](https://github.com/aihehye) for
  the idea ([Discussion #845](https://github.com/thtbee/nectarlink/discussions/845)).
- **Drop files on the edge of the screen.** On Windows, turn on **Screen-edge file drop** in
  Settings › Files and pick the left or right edge. Drag files from any window to that edge and
  a small pill slides out; drop them on it to send them to your phone, or hold Shift to send and
  open them there. It only comes out while a phone is connected, and never over fullscreen apps.
  Off by default. Thanks to [@aihehye](https://github.com/aihehye)
  ([#754](https://github.com/thtbee/nectarlink/pull/754)).
- **Share files to the phone beside the PC by dropping them at its edge.** On Windows, with a phone
  set **Beside this PC** in Settings › Control, drag files to that edge of the screen and drop them
  there. They go to the phone, the mouse goes over onto it where you dropped, and the phone opens
  its Share sheet once they arrive, to pick the chat or app for them. They're saved in Downloads
  too, and the notification has a **Share** button in case Android keeps the Share sheet from
  opening by itself. While a mouse button is held, the mouse no longer goes over the edge, so a drag
  stays on the PC.  Thanks to [@aihehye](https://github.com/aihehye)
  ([#881](https://github.com/thtbee/nectarlink/pull/881)).
- **The PC's cursor hides while the mouse is on the phone.** With a phone set **Beside this PC**
  on Windows, the PC's cursor no longer sits in the middle of the screen while you use the
  phone: it's out of sight, and when you come back it shows at the edge you return from, at the
  same height, instead of jumping there from the middle. The same goes for another PC beside
  this one. Turn off **Hide the PC pointer while it's on the phone** on the device's card in
  **Settings › Control** to keep it showing. Thanks to
  [@Masterlovsky](https://github.com/Masterlovsky) for asking
  ([Discussion #1329](https://github.com/thtbee/nectarlink/discussions/1329)).
- **Drop things onto the phone app to send them, and Send to PC from selected text.** In split
  screen or a floating window, drag text, a link, a picture or files from another app onto
  NectarLink's Home or a device's chat, and they go the way a share does: files start right away
  (you pick the PC when more than one is connected), and text and links ask first. Select text in
  any app and tap **Send to PC** in its menu: after the same quick question, it goes to your PCs'
  clipboards without leaving the app. Thanks to whoever sent the report
  ([#1237](https://github.com/thtbee/nectarlink/issues/1237)).
- **Text a group from the PC.** New message in Messages takes up to 20 people: add each from
  the suggestions, or type a number and press Enter or a comma, and remove one with its chip's
  button. They get one group text (MMS), so everyone sees the replies, and group conversations
  can be answered from the PC too. Needs NectarLink 0.1.7 on the phone. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for the recipient chips and
  [@Nillkerson](https://github.com/Nillkerson) for the idea
  ([#720](https://github.com/thtbee/nectarlink/issues/720),
  [#974](https://github.com/thtbee/nectarlink/pull/974)).
- **Mark unread and delete on the phone too.** With the `Elevated` helper running, Messages can
  change the phone's own messages. **Mark as unread** marks the conversation's latest text, or the
  messages you chose, unread on the phone when **Sync read state with the phone** is on (the
  setting that was **Mark texts read on the phone**, still off by default). Deleting asks every
  time: **Delete here and on the phone**, which can't be undone, or **Remove from this PC only**.
  A conversation is deleted on the phone only up to the newest text the PC showed, so one that
  just arrived stays. In the list, the badge now counts new texts, and a conversation that is
  only unread is shown bold. Some messaging apps keep their own read state and may not follow.
  Thanks to [@farfromrefug](https://github.com/farfromrefug)
  ([#751](https://github.com/thtbee/nectarlink/pull/751)).
- **Archive conversations and mark them read in Messages on the PC.** Right-click a conversation,
  or select several, for **Archive**: it moves to **Archived**, a folded section above the list,
  until you **Unarchive** it. Archiving is only on this PC; archived conversations still count in
  the badge and still notify. **Mark as read** shows when a conversation has something new, and
  follows **Sync read state with the phone** like **Mark all as read**. Thanks to
  [@m-uvex](https://github.com/m-uvex)
  ([#1189](https://github.com/thtbee/nectarlink/pull/1189)).
- **Mark all as read in Messages.** The check mark next to **Refresh** marks every conversation
  read on the PC, or only the ones the filter shows (SMS or one app), and clears the badges. With
  **Sync read state with the phone** on, the phone marks those texts read too. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for building it and to
  [@Del235](https://github.com/Del235) for asking
  ([#986](https://github.com/thtbee/nectarlink/issues/986)).
- **Keep Messages to SMS only when you want.** Turn off **Show chat apps in Messages** in
  Settings to hide mirrored Telegram, WhatsApp and other third-party chat-app threads from the
  Messages tab and its unread count while keeping SMS, RCS from your phone's SMS app, and all
  notifications. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#874](https://github.com/thtbee/nectarlink/pull/874), [#865](https://github.com/thtbee/nectarlink/issues/865)).
- **NectarLink as your texting app on Linux.** Pick NectarLink for SMS links in GNOME's
  **Settings › Apps › Default Apps** (or with `xdg-mime`), and clicking an `sms:` link opens
  **Messages** with a new text to that number, or your conversation with it if you have one.
  Text the link carries is in the box, waiting for you to send it. It starts on the phone you
  have open when that one can text from the PC, and if no phone can, NectarLink says so.
  Thanks to [@xmha97](https://github.com/xmha97) for asking
  ([#1057](https://github.com/thtbee/nectarlink/issues/1057)).
- **Choose when Nectar Island shows, and keep it small.** In **Settings › General**, **Island
  shows** picks **Always** (with nothing on, the pill shows your phone's name), **While
  something's on** (the default, as before) or **Briefly**, which shows it for a few seconds
  when a song, transfer or notification starts and then hides it until the next one; calls stay
  shown. **Small pill** keeps the Island small on Windows, macOS and Linux, without words or
  buttons, until you point at it. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1310](https://github.com/thtbee/nectarlink/issues/1310)).
- **Nectar Island keeps out of the way.** On Windows, when a window sits under the Island, the
  pill gets small and clicks go through it to the window, so the buttons at the top of that window
  keep working. Rest the pointer on it to bring it back. A new song, call, transfer or
  notification shows it for a few seconds, and it hides behind full-screen apps except for calls.
  **Keep out of the way** in Settings › General turns it off
  ([#949](https://github.com/thtbee/nectarlink/issues/949)).
- **Nectar Island at the bottom.** Put the Island at the bottom of the screen, just above the
  taskbar, so it stays off browser tabs and title bars. Pick **Bottom** under **Island edge** in
  **Settings › General**; Left, Center and Right work there too. Thanks to
  [@jed84](https://github.com/jed84) for asking
  ([#472](https://github.com/thtbee/nectarlink/issues/472)).
- **Dismiss the media pill from Nectar Island.** Hover the media pill and click **×**, or
  middle-click the pill, to hide that playback session from Nectar Island without pausing it.
  It stays hidden through brief pauses and comes back when a different player starts, the session
  closes, or playback resumes after more than five minutes paused, while calls, transfers and
  notifications keep showing. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#889](https://github.com/thtbee/nectarlink/pull/889), [#876](https://github.com/thtbee/nectarlink/issues/876)).
- **Hide a live transfer from Nectar Island without cancelling it.** Clicking **×** on an active
  transfer in Nectar Island now asks whether to **Hide from Island** (letting the transfer keep
  running in the background) or **Cancel transfer**. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#962](https://github.com/thtbee/nectarlink/pull/962)).
- **A tray icon just for what's playing, on Windows and Linux.** Turn on **Media tray icon** in
  **Settings › General** for a second tray icon beside NectarLink's own. Its tooltip says what's
  playing and where, on the phone or this PC, and the icon shows Play or Pause. Click it to play or
  pause, middle-click for the next track, middle double-click for the previous one, or right-click
  for **Previous**, **Play** or **Pause**, **Next** and **Open Now playing**. Each click can do
  something else instead, from the same list as the main tray icon. With nothing playing, Play
  resumes the player you last played, paused or skipped from NectarLink, or picked in **Now
  playing**, instead of another paused app; a player that starts playing still takes over. On
  Windows, resting the pointer on it opens **Now playing** beside it, with the artwork and controls,
  and **Media icon hover** turns that back into a tooltip. It goes away when nothing plays, unless
  you turn on **Keep it when nothing plays**. Thanks to [@jed84](https://github.com/jed84) for
  asking ([#911](https://github.com/thtbee/nectarlink/issues/911),
  [#1067](https://github.com/thtbee/nectarlink/issues/1067),
  [#1083](https://github.com/thtbee/nectarlink/issues/1083),
  [#1100](https://github.com/thtbee/nectarlink/issues/1100),
  [#1241](https://github.com/thtbee/nectarlink/issues/1241)).
- **Choose what each click on the tray icon does.** Left-click, double-click, middle-click and
  middle double-click can each open NectarLink, show or hide its window, open the Command palette,
  jump to Messages, Calls, Notifications, Photos, Apps or Deck, show Now playing or the Shelf, play
  or pause, open Send files, show the phone's screen, or do nothing; on Windows a click can open the
  tray menu too. The list also has **Previous track**, **Next track** and **Open the player's app**,
  which brings the app playing on this PC to the front on Windows, or opens **Now playing** for a
  phone. Set them in **Settings › General**. A double-click never runs the single click's action as
  well, or runs it twice, and one click only waits for a second when the two do different things. A
  middle double-click works on Windows 11 too, where the taskbar doesn't always pass the second
  press on. Thanks to [@jed84](https://github.com/jed84) for the idea and
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for the window, palette and page
  actions and the middle double-click ([#914](https://github.com/thtbee/nectarlink/issues/914),
  [#992](https://github.com/thtbee/nectarlink/pull/992)), and to [@jed84](https://github.com/jed84)
  for reporting [#1157](https://github.com/thtbee/nectarlink/issues/1157).
- **Now playing layouts, bottom active player and optional Open app button.** In **Settings › Sound
  and media**, **Now playing layout** picks whether Now playing on Home and in the tray flyout opens
  in **Compact**, **Controls** (extra skip buttons and progress bar without the volume slider), or
  **Full** (expanded, with the volume bar). **Active player at bottom** moves the active player
  below the other players in the all-players list so its buttons sit closer to a bottom taskbar, and
  **Show Open app button** lets you hide the header button while keeping clicks on the cover, title
  and artist opening the player app. Ideas from [@jed84](https://github.com/jed84)
  ([#1105](https://github.com/thtbee/nectarlink/issues/1105),
  [#1106](https://github.com/thtbee/nectarlink/issues/1106),
  [#1109](https://github.com/thtbee/nectarlink/issues/1109)), and to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1151](https://github.com/thtbee/nectarlink/pull/1151)).
- **Every player in one list.** Now playing on Home and in the tray flyout can list all the
  players on the PC and the phone at once: click the list button on the card, then click a
  player to bring it to the top, or play and pause it right from the list. A second player on
  the phone can be picked this way too. The card remembers which view you chose. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#869](https://github.com/thtbee/nectarlink/issues/869)).
- **Play one thing at a time.** Turn on **Play one at a time** in **Settings › Sound and media** and
  pressing Play on Now playing, in the tray flyout or on Nectar Island pauses whatever else is
  playing on the PC and your phones. It's off by default, so several players can still play
  together. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#867](https://github.com/thtbee/nectarlink/issues/867)).
- **Plain Now playing.** Turn on **Plain Now playing** in **Settings › Sound and media** for a calm
  card on Home and in the tray flyout: no glow from the artwork, only the app's own colors, with a
  touch of your accent color in the flyout. It's off by default. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#909](https://github.com/thtbee/nectarlink/issues/909)).
- **Player buttons in your order.** When several players run on the PC, their buttons on Now playing
  no longer have to shift as apps open and close: choose **A to Z** or **Custom** for **Player
  order** in **Settings › Sound and media**. With **Custom**, drag a button to where you want it, or
  press `Ctrl` with an arrow key, and the order is remembered. Thanks to
  [@jed84](https://github.com/jed84) for the idea
  ([#910](https://github.com/thtbee/nectarlink/issues/910)).
- **Jump to the app that's playing on this PC.** On Windows, click the artwork, the title or the
  open button of something playing on this PC, on Home or in the tray's Now playing, and the app
  that plays it (Spotify, a browser, a media player) comes to the front, or opens if it isn't
  running. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) and
  [@jed84](https://github.com/jed84) ([#875](https://github.com/thtbee/nectarlink/pull/875),
  [#868](https://github.com/thtbee/nectarlink/issues/868)).
- **Choose where it plays, for the phone's and the PC's media.** On the phone, every player in
  Now playing has a **Plays on** row that opens one sheet: a PC's player can go to any of that
  PC's outputs or to the phone, and the phone's own player to its speaker, Android's switcher
  for headphones and Bluetooth, or a PC. Now playing also shows for a single PC player, so the
  PC's card no longer repeats it. Thanks to [@doodoobug-dot](https://github.com/doodoobug-dot)
  for the design ([#838](https://github.com/thtbee/nectarlink/issues/838)).
- **Choose what PC media does during a call.** **Media during calls** in **Settings › Calls**
  takes the place of Pause media during calls: **Pause**, as before, **Lower the volume** or
  **Nothing**. Lowering turns this PC's volume down to a quarter and puts it back where it was
  when the call ends, or at the next start after a crash; a volume you change during the call is
  kept. If the call's sound moves to this PC, the volume comes back and the media pauses instead.
  **Not for calls my phone keeps quiet**, on by default, leaves your media playing while a call
  rings that Do Not Disturb or a ringer on vibrate or silent keeps quiet on the phone, until you
  answer it. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1090](https://github.com/thtbee/nectarlink/issues/1090)).
- **Pause or quiet PC media while a phone notification sounds.** **Media during notification
  sounds** in **Settings › Notifications** pauses the media playing on this PC, or turns its volume
  down to a quarter, while a notification makes a sound on your phone, and puts it back a moment
  after the last one. It's **Nothing** by default. Notifications that arrive silently, that Do Not
  Disturb holds back or that come while the phone is on vibrate or silent leave the media alone,
  and so do they during a call. The phone needs Android 10 or later and this version of NectarLink.
  Thanks to [@aihehye](https://github.com/aihehye), and to [@jed84](https://github.com/jed84) for
  asking ([#1234](https://github.com/thtbee/nectarlink/pull/1234),
  [#1090](https://github.com/thtbee/nectarlink/issues/1090)).
- **The PC goes quiet while a phone plays its sound.** On Windows, while **Stream PC audio to
  phone**, **Play on phone** or **Sound on phone** sends the PC's sound to a phone, the PC's own
  speakers are muted so you don't hear it twice. They come back as they were when the sound
  stops, the phone disconnects or NectarLink quits, and at the next start after a crash. Speakers
  you had muted stay muted. If you're updating from 0.1.6, your mute setting for **Play on phone**
  now applies to **Stream PC audio to phone** too. Turn off **Mute this PC while a phone plays its
  sound**, now in **Settings › Sound and media**, to keep both playing. On Linux it covers Play on phone and Sound
  on phone, as before. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1082](https://github.com/thtbee/nectarlink/issues/1082)).
- **Sound on phone while viewing the PC's screen.** Viewing the PC's screen from the phone used
  to come without sound. Turn on **Sound on phone** under the picture and the PC's sound plays on
  the phone too, the way Play on phone sends it, until you leave the screen view. The PC mutes
  its own speakers meanwhile if **Mute this PC while a phone plays its sound** is on there, as it
  does for Play on phone. Off by default and remembered; the PC needs this version too.
- **Mirroring with sound keeps the phone's speaker quiet.** While the phone's screen and sound
  play on the PC, the phone stays silent if its own speaker would play them. With earbuds, USB
  audio or a Bluetooth speaker connected it plays as usual, and its volume comes back when the
  sound is turned off or mirroring ends. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#871](https://github.com/thtbee/nectarlink/pull/871), [#732](https://github.com/thtbee/nectarlink/issues/732)).
- **Set the PC's volume from the phone's sound banner.** While the phone's sound plays on the PC,
  the banner on Home has a **Volume** slider next to **Stop**, so an app that takes the volume
  buttons no longer leaves you without a control. It sets the same level as the PC's **Phone
  sound volume** and Android's cast volume, and the chevron folds it away. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#884](https://github.com/thtbee/nectarlink/pull/884),
  [#882](https://github.com/thtbee/nectarlink/issues/882)).
- **Keep PC media out of the phone's notifications.** Turn off **Show PC media in notifications**
  in the phone's **Settings › Sound and media**. **Now playing** and the widgets still work, and
  the volume buttons stop controlling the PC while it's off. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1012](https://github.com/thtbee/nectarlink/pull/1012)).
- **What's playing as your Discord status.** Turn on **Show what's playing in Discord** in
  **Settings › Sound and media** and Discord shows "Listening to" with the title, the artist and the
  time of what's playing on your phone or this PC. It goes through the Discord app on the PC, picks
  it up when Discord starts later, and clears when playback pauses or stops. Nothing shows for apps
  you hide in **Settings › Notifications** or while the PC is locked. Thanks to
  [@RajStartsHere](https://github.com/RajStartsHere) for asking
  ([#925](https://github.com/thtbee/nectarlink/issues/925)), and to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1140](https://github.com/thtbee/nectarlink/pull/1140)).
- **Silencing a call's ring on the phone or the PC silences it on both.** Press the phone's
  volume key while a call rings and the PC stops ringing too, keeping the call on screen to answer
  or decline. **Silence** on the PC's call pop-up or on Nectar Island stops the phone's ringer
  too: through Android itself where NectarLink may, with `Elevated` as a press of the volume key,
  or otherwise by muting the ring for that call. Other PCs connected to the phone stop ringing as
  well.
- **More sources for the webcam.** In PC **Settings › Camera**, **Source** picks what
  **NectarLink Webcam** shows: the phone's camera as before, the phone's screen (from an open mirror
  window, or a screen share of its own; any phone that can be mirrored works), a video file on the
  PC played on a loop (Windows), or a PC window (Windows and Linux on X11). Thanks to whoever sent
  the idea ([#1351](https://github.com/thtbee/nectarlink/issues/1351)).
- **Phone as webcam on Windows 10.** Windows 10 has no virtual cameras, so the add-on now sets
  up **NectarLink Webcam** as a DirectShow camera there, with the same **Set up** and **Remove**
  in **Settings › Camera**. It offers 720p or 1080p and shows in 64-bit apps that find cameras
  through DirectShow; Windows 11 keeps the Media Foundation camera. Thanks to
  [@coolmorimer](https://github.com/coolmorimer)
  ([#816](https://github.com/thtbee/nectarlink/pull/816)).
- **The phone's camera in its own window.** **Open in a window** on the **Phone as webcam** tile,
  or on the webcam card on Home, shows the camera in a window you can move, resize and keep on
  top. It keeps the picture's shape as you resize it, turns it a quarter at a time and switches
  between the front and back cameras. It shows the same picture the webcam sends, so a video call
  keeps its camera while the window is open. If the camera wasn't on, the window starts it, and
  closing the window stops it again. Thanks to [@jamsun](https://github.com/jamsun) for asking
  ([Discussion #941](https://github.com/thtbee/nectarlink/discussions/941),
  [#857](https://github.com/thtbee/nectarlink/issues/857)).
- **Look after your phone's apps from the PC.** With Elevated, right-click an app in **Apps** to
  open its App info on the phone, force stop it, clear its storage, or turn it off and on again.
  Clearing and turning apps off or on also needs **Manage apps from this PC** on the phone, off by
  default, and both ask again before anything is lost. Turned-off apps show faded so you can turn
  them on later. Apps the phone needs, such as System UI, the home screen and the keyboard, are
  left alone. It works on Android Go phones too, which can't open apps in windows, and dropping
  `.apk` files on **Apps** sends them to the phone to install. Thanks to
  [@mdziczkowski](https://github.com/mdziczkowski)
  ([#762](https://github.com/thtbee/nectarlink/issues/762)).
- **See every app on the phone, and remove preinstalled ones.** With Elevated, **System apps** on
  the PC's **Apps** page lists every app on the phone, including the ones it came with and ones
  without an icon, each with its package name and whether it's off or removed. **Remove** takes a
  preinstalled app away for you and **Restore** brings it back, and **Uninstall** can now keep an
  app's data on the phone, so installing it again picks up where you left off. These need **Manage
  apps from this PC** on the phone. Thanks to [@mdziczkowski](https://github.com/mdziczkowski)
  ([#762](https://github.com/thtbee/nectarlink/issues/762)).
- **Work and cloned apps in their own windows.** With `Elevated` on the phone, the Apps drawer, Apps
  page and Command Palette also list the apps in the phone's work profile and its cloned or twin
  apps, each with its own icon, recents and window position, while the profile is on and unlocked,
  also on older Android releases and on Honor's App Twin. Private Space, Samsung Secure Folder,
  locked or paused profiles, guests and other users stay out. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#849](https://github.com/thtbee/nectarlink/pull/849),
  [#841](https://github.com/thtbee/nectarlink/issues/841)), to [@sirok1](https://github.com/sirok1)
  for asking, and to [@aihehye](https://github.com/aihehye)
  ([#1096](https://github.com/thtbee/nectarlink/issues/1096),
  [#896](https://github.com/thtbee/nectarlink/issues/896)).
- **A clicked notification opens on its own screen in the app window.** With `Elevated` on
  Android 12 or newer, clicking a phone notification on your PC opens its app window on that
  conversation or screen instead of the app's start screen. If the app's window is already open,
  the notification opens there and the window comes to the front. A notification that a tap on
  the phone would clear is cleared there too. When the app can't open it in the window, the
  window shows the app as before. Thanks to [@aihehye](https://github.com/aihehye)
  ([#879](https://github.com/thtbee/nectarlink/pull/879),
  [#878](https://github.com/thtbee/nectarlink/discussions/878)).
- **Control a HarmonyOS phone's mirrored screen through HDC.** On HarmonyOS 5 and later, where
  NectarLink's app can't control the phone, turn on **Control with HDC (HarmonyOS)** for it in
  **Settings › Control**, pick Huawei's `hdc` program and the phone (on a cable or by its
  wireless debugging address), and click **Test**. Clicks, the wheel, Back, Home and typing then
  reach the phone. It's slow, about a fifth of a second per tap, and a drag happens when you let
  go. Off by default; NectarLink never downloads `hdc`. Thanks to
  [@g1331](https://github.com/g1331) for the idea and the measurements
  ([#541](https://github.com/thtbee/nectarlink/issues/541)).
- **Turn NectarLink on and off from Quick Settings.** Add the **NectarLink** tile to your phone's
  Quick Settings. Tapping it does what **Quit NectarLink** does, and tapping it again starts
  NectarLink as opening the app would. It shows whether NectarLink is running, and **Connected**
  while a PC is. Long-press it to open the app.
- **Quit NectarLink, on the phone and on the PC.** On the phone, **Settings › Help and about ›
  Quit NectarLink** stops NectarLink until you open it again, from its icon or by sharing
  something to it, so your PCs stop getting its calls, messages and notifications. On the PC,
  quit from the foot of **Settings › General**, the tray, a right-click on Nectar Island, the
  Command Palette, or Ctrl+Q (Cmd+Q on a Mac). It only asks first when quitting would stop
  something, like a file still sending, a call, screen sharing or the phone's webcam, and says
  what. Thanks to [@w-rakeeb](https://github.com/w-rakeeb)
  ([#815](https://github.com/thtbee/nectarlink/pull/815),
  [#814](https://github.com/thtbee/nectarlink/issues/814)).
- **Choose what closing the window does.** **When closing the window** in Settings › General keeps
  NectarLink in the tray or quits it, and takes the place of the Stay in system tray switch with
  the same setting. On a new install, the first close after pairing a phone asks which you want
  ([#814](https://github.com/thtbee/nectarlink/issues/814)).
- **Pin your devices to the sidebar.** With several phones or PCs paired, pin the ones you use
  most from the device list in the sidebar, or with **Pin to the sidebar** in **Settings ›
  Devices**. They stay in the sidebar in your order, each showing whether it's connected and
  what's new on it, and one click switches to it. Drag them to reorder, or use `Ctrl+Shift+Up`
  and `Ctrl+Shift+Down`. In a shorter window they drop their names to fit, and the rest are under
  **More**. Thanks to [@jed84](https://github.com/jed84) for the idea
  ([#873](https://github.com/thtbee/nectarlink/issues/873)).
- **Long device names on two lines in the sidebar.** A pinned device's name that doesn't fit on
  one line wraps onto a second when there's room, then ends with an ellipsis. Short names look
  as they did, and the whole name is in the tooltip. Thanks to
  [@jed84](https://github.com/jed84) for asking
  ([#1066](https://github.com/thtbee/nectarlink/issues/1066)).
- **Switch phones from any page.** With more than one device paired, Home, Notifications,
  Messages, Calls, Photos and Apps show the same row of device pills at the top, so you can
  switch without going back to Home. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) and
  [@jed84](https://github.com/jed84) for the idea
  ([#913](https://github.com/thtbee/nectarlink/issues/913),
  [#975](https://github.com/thtbee/nectarlink/pull/975)).
- **Quick actions with names at the Small size.** On the PC's Home, Small Quick actions show each
  action as an icon with its name under it, all the same size in one row, like the phone's
  toggles in Phone controls. What's running, such as mirroring or the webcam, is lit. When the
  card is too narrow for them all, they fold onto a second row. Thanks to
  [@jed84](https://github.com/jed84) for asking
  ([#1084](https://github.com/thtbee/nectarlink/issues/1084)).
- **Your phone's wallpaper on the PC's Home.** In **Settings › Appearance › Phone picture**, the
  phone picture on Home can show the theme's look as before, each phone's own home-screen wallpaper,
  or a picture you pick on the PC. The phone sends a small copy only to a paired PC that asks, and
  again when you change it. It needs NectarLink 0.1.7 on the phone and **Photos** on for it. On
  Android 13 and later the phone needs **All files access** to read its wallpaper, so the Google
  Play version can't send it there. Samsung's wallpapers made from Gallery photos show too. The
  battery ring stays readable on any picture, and a new one fades in. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1120](https://github.com/thtbee/nectarlink/pull/1120),
  [#1147](https://github.com/thtbee/nectarlink/pull/1147)), and to whoever sent the report
  ([#1260](https://github.com/thtbee/nectarlink/issues/1260)).
- **The Notifications badge counts what's new.** The badge on **Notifications** in the left rail
  counts what came since you last looked, instead of everything still on the phone, so it goes
  away when you open **Notifications** or a notification, here or from its pop-up, and stays away
  after a restart. **Settings › Notifications › Badge counts** brings back the count of
  everything on the phone. Thanks to [@yiriyangguang](https://github.com/yiriyangguang) for
  asking ([#1104](https://github.com/thtbee/nectarlink/issues/1104)).
- **App icons and Remove in the per-app notification list.** In **Settings › Notifications**,
  each phone app shows its own icon instead of its first letter, also after NectarLink restarts.
  Right-click an app you no longer have, or press `Shift+F10` on it, and choose **Remove from
  list** to take it off with its rule; if it sends a notification again, it comes back as a new
  entry. The **Battery alerts** row now says what it always did: battery alerts still come when a
  phone's notifications are off. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1063](https://github.com/thtbee/nectarlink/issues/1063),
  [#1072](https://github.com/thtbee/nectarlink/issues/1072),
  [#1064](https://github.com/thtbee/nectarlink/issues/1064)).
- **A switch for the notification sound.** Turn off **Notification sound** in **Settings ›
  Notifications** and notifications on the PC pop up without a sound. Calls still ring. It's on
  by default. Thanks to [@heiandbaicat](https://github.com/heiandbaicat)
  ([#1102](https://github.com/thtbee/nectarlink/issues/1102)).
- **Optional notification when a phone disconnects.** Turn on **Disconnect alerts** in
  **Settings › Notifications** (off by default) to get a desktop notification when a connected
  phone disconnects and stays offline for 5 seconds. Short reconnect blips and quitting
  NectarLink stay quiet, and reconnecting clears the alert. Thanks to
  [@jiaotashidiyangwangxingkong](https://github.com/jiaotashidiyangwangxingkong) for asking
  ([#1245](https://github.com/thtbee/nectarlink/issues/1245)).
- **Right-click menu for notes and files in Chat.** Right-clicking a note on the PC Chat page
  (or pressing and holding on a touch screen) now opens a menu with **Copy text**, **Edit** (for
  notes this PC sent), and **Delete**, matching the hover buttons and confirmation prompt for
  deleting a single note. Files in Chat also open their actions on right-click. Thanks to
  [@jed84](https://github.com/jed84)
  ([#1302](https://github.com/thtbee/nectarlink/issues/1302)).
- **Clear a chat, and let old chat notes go on their own.** **Clear chat** at the top of a chat
  on the PC deletes its notes on this PC. Files you sent each other stay, and the other device
  keeps its copy. **Delete chat notes after** in **Settings › Storage and privacy** deletes notes
  older than a day, a week or 30 days, and it's off until you pick one. A shorter period asks
  first and says how many notes go. Thanks to [@aihehye](https://github.com/aihehye), and to
  [@jed84](https://github.com/jed84) for asking
  ([#1235](https://github.com/thtbee/nectarlink/pull/1235),
  [#1195](https://github.com/thtbee/nectarlink/issues/1195)).
- **Browse the phone's folders when adding a synced folder.** In **Settings › Files › Synced
  folders**, **Add folder** now has **Browse the phone's folders**: open any folder on the phone
  and click **Use this folder**, instead of typing its path. The one-tap folders and the path box
  are still there. Thanks to [@SharafatKarim](https://github.com/SharafatKarim) for asking
  ([#1358](https://github.com/thtbee/nectarlink/issues/1358)).
- **Choose how often synced folders check for changes.** In **Settings › Files**, **Check synced
  folders every** lets you pick 15 s, 30 s, 1 min (the default), 5 min or 15 min on the PC. Anything
  under 10 minutes slows down to every 10 minutes while nothing changes, so it doesn't drain the
  phone's battery, while still watching the PC's folders at your chosen pace. Thanks to
  [@Marigo001](https://github.com/Marigo001) for asking
  ([#1335](https://github.com/thtbee/nectarlink/issues/1335)).
- **Photos copy progress stays open with Show files.** When saving or moving photos on the desktop
  **Photos** page finishes, the progress card stays on screen showing how many photos were copied
  until you close it, with a **Show files** button that opens the folder with the saved files
  selected (on Linux, where the file manager supports it; on GNOME, Files opens the folder once with
  the first photo selected). A copy that stops or fails says so on the card, which also stays until
  you close it. Thanks to [@doodoobug-dot](https://github.com/doodoobug-dot) for asking
  ([#1342](https://github.com/thtbee/nectarlink/issues/1342)).
- **Copy and move phone photos from the PC.** Copy several originals into File Explorer on
  Windows. Save large selections in batches with progress, or use **Move** to save the
  originals and then send them to the phone's trash (Android 11 or later, with All files
  access). Right-click a photo, or press `Shift+F10`, for the same actions. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#860](https://github.com/thtbee/nectarlink/pull/860)).
- **Photo thumbnails can go when the phone does.** Turn on **Clear photo thumbnails when
  disconnected** in Settings › Storage and privacy and the PC removes a phone's cached photo
  thumbnails and previews as soon as it disconnects, and any left from last time when NectarLink
  starts, for a PC other people use. Off by default. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) and
  [@NotOnepiecePlease](https://github.com/NotOnepiecePlease) ([#844](https://github.com/thtbee/nectarlink/pull/844),
  [#802](https://github.com/thtbee/nectarlink/issues/802)).
- **Enter sends messages everywhere the PC types on the phone, in more apps.** The option in
  **Settings › Screen** now also works in **Type on phone** on Home and with the PC's mouse over the
  screen edge on the phone: Enter presses the app's Send, and Shift+Enter or Ctrl+Enter makes a new
  line. Assist now finds Send buttons by their id as well as their label, so WhatsApp, Messages,
  Signal and most chat apps work in any language, and it knows Send in more languages for apps
  without ids, like Telegram. It still needs Assist on the phone. Thanks to
  [@jed84](https://github.com/jed84) ([#1191](https://github.com/thtbee/nectarlink/issues/1191)).
- **Hide the phone's on-screen keyboard while typing from your PC.** While `Assist` is running on
  the phone (including with **Assist only while a PC uses the phone**), Android keeps its on-screen
  keyboard out of the way while you type on the phone from your PC, through **Type on phone**,
  screen mirroring, or the mouse over the screen edge. It comes back as soon as typing stops, the
  mirror closes, the connection drops, Assist stops, or after 30 seconds without PC keys. Turn it
  off under **Settings › Screen and control › Hide the phone's keyboard while typing from your PC**
  on the phone. Thanks to [@Marigo001](https://github.com/Marigo001) for asking
  ([#921](https://github.com/thtbee/nectarlink/issues/921),
  [#892](https://github.com/thtbee/nectarlink/issues/892)).
- **Sync what you copied before opening the phone app, with Elevated.** When NectarLink starts on
  your phone or the Elevated helper connects and clipboard sharing is on, it reads the current clip
  through the helper once and sends it if it's newer than what was last synced, without looping
  clips that already synced. Tapping **Send clipboard** with Elevated running also falls back to
  the helper when the phone (such as HyperOS) hides an earlier clip from the app. Without Elevated,
  nothing changes. Thanks to [@HenryTaoTao](https://github.com/HenryTaoTao) for reporting
  ([#1315](https://github.com/thtbee/nectarlink/issues/1315)).
- **Pause other apps' accessibility services for banking apps.** Under **Pause for banking apps**,
  **Choose services** lets you pick accessibility services from other apps that a banking app
  objects to. NectarLink turns them off while the banking app is open and back on, in the same
  order, when you leave, and also after a crash or a restart. It lists every service of an app you
  installed, dictation, motion sickness and call recording ones included, also while they're off;
  screen readers, switch access and other services people rely on are never offered. Off until you
  pick some. Needs Elevated running, **Run in the background** and Android 12 or later. Not in the
  Google Play build. Thanks to [@UmarAlMukhtar](https://github.com/UmarAlMukhtar)
  ([#1236](https://github.com/thtbee/nectarlink/pull/1236)), and to
  [@jed84](https://github.com/jed84) for asking
  ([#1187](https://github.com/thtbee/nectarlink/issues/1187)).
- **Keep Assist listed in Android's Accessibility settings.** While Assist is off, NectarLink hides
  it from Android so banking apps don't see it. If that gets in the way of turning it on, as on some
  Samsung phones, turn on **Keep Assist in Android's Accessibility list** in **Settings › Power
  and permissions**. Not in the Google Play build, which always lists it.
  Thanks to [@Marigo001](https://github.com/Marigo001)
  ([#892](https://github.com/thtbee/nectarlink/issues/892)).
- **Update notifications on the phone, hourly Nightly checks, and Update always installs the newest build.**
  On the GitHub phone app with **Install updates automatically** off, a quiet notification
  ("NectarLink <version> is available") now lets you know once per version when an update is out,
  with its own **Update available** notification category in Android settings; tapping it opens
  the update card in **Settings › Help and about**. Both the PC and phone apps now check every hour
  on **Nightly** (instead of every 2 hours on PC and every 6 hours on the phone), and tapping
  **Update** on either app re-checks the signed update list first so it always installs the newest
  build instead of an older remembered one. Thanks to randoom on Discord for asking.
- **One-time codes don't linger, and a shortcut types the latest one.** A code copied
  automatically now comes off the PC's clipboard after 45 seconds, unless anything was copied
  since; turn off **Clear copied codes** to keep it. On Linux that needs a Wayland desktop such
  as KDE Plasma or Sway. On Windows, turn on **Type latest code**
  under **Shortcuts and rules** (`Ctrl+Alt+O`, or keys of your own) and it types the newest code
  from the last 2 minutes into the field you're in, without the clipboard. Thanks to
  [@aihehye](https://github.com/aihehye) for the idea
  ([Discussion #744](https://github.com/thtbee/nectarlink/discussions/744)).
- **Open a link on another PC.** A paired PC's page on Home has **Open a link**, with the copied
  link or address filled in, and it opens in that PC's browser. That PC can turn it off with **Open
  links from this PC** in Settings › Files. The Shelf and text shared to a PC no longer say phone
  when they're going to a PC. Thanks to [@BraveMomo](https://github.com/BraveMomo)
  ([#731](https://github.com/thtbee/nectarlink/issues/731)) and
  [@ManuZhu0728](https://github.com/ManuZhu0728)
  ([#432](https://github.com/thtbee/nectarlink/discussions/432)).
- **Your phone in the Noctalia panel, through the local API.** The local API (level 2) now
  reads a phone's switches and sessions, and its Messages, Calls, Photos and Apps and the Deck a
  page at a time, and acts on them: send a text or reply, dial, answer a call, fetch a photo, open
  an app, run a tile, change Do Not Disturb, the ringer or Wi-Fi, stop a ring, start screen
  mirroring or the webcam, and type on the phone. Call history and photos need **Notifications
  and messages**, as messages do, and each action runs once, never again by itself. It's what
  [@vladikchi](https://github.com/vladikchi)'s
  [NectarLink plugin for Noctalia](https://github.com/vladikchi/nectarlink-plugins) uses, so the
  plugin no longer needs a modified NectarLink. The guide has a page for Niri and Noctalia.
  Thanks to [@vladikchi](https://github.com/vladikchi) for the plugin and the write-ups
  ([D511](https://github.com/thtbee/nectarlink/discussions/511)).
- **The Island, Shelf and laser dot dock on Wayland desktops with layer-shell.** On KDE Plasma,
  Sway, Hyprland, Niri and other compositors with layer-shell, a build with LayerShellQt (the Nix
  package, or one built from source with it) places them as on X11, and Settings offers the
  Island's edge and position there. GNOME and X11 stay as they are. Thanks to
  [@Konakonai](https://github.com/Konakonai) ([#1185](https://github.com/thtbee/nectarlink/pull/1185)).
- **Switch between monitors when viewing a Linux PC on Wayland.** Pick several monitors in the
  system's screen sharing dialog, then move between them from the phone with the **Screen** button
  or a three-finger swipe, as on Windows. Taps and scrolls land on the monitor shown, and the
  dialog stays closed while you switch. After updating, the dialog asks once more which monitors to
  share. Thanks to [@vladikchi](https://github.com/vladikchi), and to
  [@nagargit](https://github.com/nagargit) for the report
  ([#780](https://github.com/thtbee/nectarlink/pull/780),
  [#885](https://github.com/thtbee/nectarlink/issues/885)).
- **Show received files in your own file manager on the phone.** A received file's notification
  has **Show in folder**, and Android **Settings › Files and photos › Show received files in**
  picks the app it opens: `Download/Nectarlink`, or the folder the PC sent, opens there. The
  Timeline's **Show in folder** uses it too. Until you pick one, it's Android's Downloads list.
  Thanks to [@yibanm](https://github.com/yibanm)
  ([#1162](https://github.com/thtbee/nectarlink/issues/1162)).
- **Search Chinese names by pinyin.** The Apps page, the Apps drawer, Calls, Messages and the
  Command Palette find Chinese app names, contacts and conversations by their pinyin, in full or
  by initials (`weixin` or `wx` finds 微信), with every reading of a character, so `zsyh` finds
  招商银行 ([#857](https://github.com/thtbee/nectarlink/issues/857)).
- **Pick the app's font, text size and Island size.** **Settings › Appearance › Font** uses the
  theme's font, the system's, or any font on the PC that has your language's letters, such as
  Microsoft YaHei UI or Noto Sans SC, each listed once and drawn upright. **Text size** makes text
  larger without making the rest of the app bigger, on top of App size. **Text** (Windows and Linux)
  chooses between sharp text lined up with the screen's pixels and smooth text with exact letter
  shapes. Under **Settings › General**, Nectar Island can be smaller or larger than the rest of the
  app. Thanks to [@Lusty1455](https://github.com/Lusty1455) and [@jcfun](https://github.com/jcfun)
  ([#733](https://github.com/thtbee/nectarlink/issues/733),
  [#785](https://github.com/thtbee/nectarlink/issues/785)), and to the NectarLink community on
  Discord for the reports.
- **Pick Fluent's backdrop.** The Fluent theme can show Mica, Mica Alt (more of your wallpaper's
  color), Acrylic or no backdrop, in **Settings › Appearance**, as Windows 11 draws them for its own
  apps. Mica stays the default.
- **Pure black for Hive.** In Dark mode, Hive now offers **Pure black (AMOLED)** in
  **Settings › Appearance** on both apps, with its own warm blacks under the honey. Cards get a
  thin honey edge, the comb is quieter and nothing glows. Hive Dark and Wax look as before.
- **A richer Glass theme.** Glass now sets its frosted sidebar and title bar apart from a raised
  glass sheet for the content, with crisp edges and soft reflections on cards, pills, buttons,
  switches, the sidebar, dialogs and toasts. It adds no extra blur, so it stays light to draw, and
  the other themes draw none of it. A switch that's off sits in a darker well, so it stands out on
  light Glass cards.
- **Sharper tray icon, and icons on one size scale on the PC.** The app keeps the icons you
  know, on Home and everywhere else, and each size has its own place on one scale. A few
  controls that are newer than those icons (undo, redo and moving cards while you arrange Home,
  the camera window's buttons, game keys in the mirror window, pop out) use Material Symbols
  icons. Scan document shows the same scanner icon on Home, in Photos, in Settings and in the
  command palette, and the buttons on Nectar Island and in the tray's Now playing are bigger
  targets. The tray icon is drawn for the taskbar's own display scale and follows high contrast
  themes, and the .exe has an icon for every size Windows asks for. On Linux, the packages bring
  the icon at every size and put the one-color tray icon where panels look for it. In Settings,
  Photos, Deck, Refresh, Scan document, the Features guide and Shortcuts and rules have the
  same icons as everywhere else; the rest of Settings keeps the icons it has today.
- **One icon set across the Android app.** Every screen, widget and Quick Settings tile on the phone
  now uses Material Symbols Rounded with the same metaphors as the PC app (paper-plane send,
  dashboard Deck, Material gear and USB), filled icons for selected tabs, active toggles and
  playback controls, and right-to-left mirroring for directional icons. The notification icon and
  themed monochrome launcher icon now keep a clear gap around the center drop.
- **Home says when you're connected through USB tethering.** With the phone's USB tethering on,
  the connection can go over it instead of `adb`; Home on the PC then says **USB network**, and
  the phone says **On a USB network**, instead of Wi-Fi. Thanks to
  [@BraveMomo](https://github.com/BraveMomo) for the idea
  ([#726](https://github.com/thtbee/nectarlink/issues/726)).
- **Test the connection.** In **Connection Doctor**, **Test the connection** shows how the PC
  reaches each connected phone: the way it's connected, the round trip, and the speed each way.
  It takes about five seconds, and leaves out the speed through a relay so it doesn't use mobile
  data. `nectarlink link-test` does the same from the command line
  ([#726](https://github.com/thtbee/nectarlink/issues/726)).
- **Battery alerts on the phone for your other devices.** When a paired laptop, phone or tablet
  drops to 15% unplugged, the phone shows a notification, the way the PC already does for the
  phone's battery, and again when one is fully charged. Each is said once, and again only after the
  battery has moved on. Turn them off with the **Device battery** notification category in Android's
  settings. Thanks to Ari Knight on Discord for asking, and to [@jed84](https://github.com/jed84)
  ([#1098](https://github.com/thtbee/nectarlink/issues/1098)).
- **The daily count tells installs apart.** So we can see how many installs there are, the daily
  count now carries a random ID made only for it. It isn't linked to the device or to you, goes
  nowhere else (never in a problem report), and reinstalling makes a new one. It's sent only while
  the count is on, and turning the count off deletes it. The report service keeps it only as a
  keyed hash, for 30 days. See [Privacy and Security](https://github.com/thtbee/nectarlink/blob/main/docs/guide/privacy-and-security.md).
- **Help page for Wake when PC is nearby.** Added a dedicated guide page
  ([Wake when PC is nearby](https://github.com/thtbee/nectarlink/blob/main/docs/guide/wake-when-nearby.md)) covering what the Android Companion
  Device setting wakes, what the phone and PC need, battery and privacy details, how to turn it
  off, and troubleshooting, linked from the Settings reference and the guide. Thanks to
  [@jed84](https://github.com/jed84) for asking
  ([#1311](https://github.com/thtbee/nectarlink/issues/1311)).
- **The Settings sidebar fits short windows.** Its sections sit a little closer together, a
  scrollbar shows when they don't all fit, and the section you open, or move to with Tab, scrolls
  into view. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1158](https://github.com/thtbee/nectarlink/issues/1158)).

### Changed

- **The phone's sound on the PC uses a tenth of the data.** With **Phone sound** on, or while
  mirroring, the phone now sends its sound as Opus, about 16 KB/s instead of 190 KB/s, so it
  stays smooth over a slow connection or the relay. It needs Android 10 or later and both apps
  updated; with an older app on either side the sound goes uncompressed as before. Thanks to
  [@liqianlong441](https://github.com/liqianlong441) for reporting the stutter
  ([#1043](https://github.com/thtbee/nectarlink/issues/1043)).
- **Fewer questions when the phone app starts, and clearer ones when they come.** The phone now
  asks for notifications and local network access when they're first needed, such as pairing or
  Elevated setup, instead of all at once at launch. Texts and calls no longer need Contacts:
  Contacts is asked separately, and without it you see numbers instead of names. Before the PC
  shows the phone's screen with sound, the phone says the sound playing on the phone goes too,
  not the microphone. **Open Developer options** on Home explains Elevated first, and turning
  Elevated off forgets your answer. The daily count switch is now called **Send a daily count**,
  and the first count waits a full day
  ([#1413](https://github.com/thtbee/nectarlink/pull/1413)).
- **Bluetooth when there's no network is simpler to set up.** On each device it's one switch:
  turning it on asks for the Nearby devices permission on the phone and turns Bluetooth on, and
  the line under it says where the link stands: waiting for the other device, connected, or
  what's missing, with a button to fix it. When the phone and PC aren't paired over Bluetooth yet,
  **Pair over Bluetooth** opens Bluetooth settings to pair them. After the link drops, or
  Bluetooth comes back on, the PC tries again within seconds instead of waiting up to 5 minutes,
  and the activity log notes each change, so a report shows what happened.
- **Smaller downloads and installs.** The PC downloads are packed tighter: the Windows installers,
  the Mac disk image and the .rpm are about a third smaller, and the .deb and tarball a little
  smaller. Windows setup takes a few seconds longer to unpack. The apps also leave out the parts of
  Qt they never load: unused looks for Qt's controls, Qt's developer tools and their type files, and
  the plugins for Qt's own networking, which the app doesn't use. The Windows app also leaves out
  the Microsoft runtime libraries nothing loads, and the notices print a license text several
  libraries share once, instead of once for each.
- **Type to search as soon as the Shelf opens.** Opening the Shelf from the tray or its shortcut
  puts the cursor in its search field, so you can start typing right away. A Shelf that opens
  without taking focus, over a full-screen app or at the screen's edge, still leaves your typing
  where it was. Thanks to [@jed84](https://github.com/jed84) for asking
  ([#1390](https://github.com/thtbee/nectarlink/issues/1390)).
- **NectarLink's Quick Settings tiles carry its mark.** The NectarLink, Send clipboard and USB only
  tiles now show the NectarLink mark together with what each does, instead of a plain power,
  clipboard or USB symbol. Thanks to the person on Discord who asked.
- **Spanish reads more consistently.** New and changed Spanish text since the last review uses
  the same words as the rest of the app, such as "aplicación" and "emparejar". Thanks to
  [@KevinL50-sysadmin](https://github.com/KevinL50-sysadmin)
  ([#1336](https://github.com/thtbee/nectarlink/pull/1336)).

### Fixed

- **The phone's Connected notification shows after the first setup.** The phone pairs before
  it asks to show notifications, so Android dropped the notification and it only appeared after
  the app restarted. It now shows as soon as notifications are allowed.
- **Two fingers scroll the PC again on the phone's view of its screen.** Dragging two fingers on
  the picture, in full screen or not, in Touch or Mouse mode, now scrolls the PC under the pointer.
  It was taken for a pinch every time, so nothing scrolled. Spreading or pinching still zooms the
  picture. Thanks to [@krakotay](https://github.com/krakotay) on Discord for the report.
- **Closing an app window no longer changes the phone's display size.** On some phones, an LG G8X
  on Android 12 among them, the phone's own screen got a different display size each time an app
  window closed, or when you zoomed one. The phone now checks its own screen around every change to
  an app window's zoom. If its screen changed anyway, the phone puts it back as it was and app
  windows zoom by resizing only from then on. A window you never zoomed now leaves the phone's
  display settings alone when it closes. If an earlier version changed your display size, set it
  back in the phone's **Settings › Display › Display size**. Thanks to
  [@HowLinw](https://github.com/HowLinw)
  ([#1421](https://github.com/thtbee/nectarlink/issues/1421),
  [#1425](https://github.com/thtbee/nectarlink/issues/1425)).
- **A phone whose screen is off while mirroring no longer gets stuck dark.** With `Elevated`,
  touching the phone or pressing a volume key lights its screen, and it stays on until the mirror
  and app windows close or you turn it off again from the PC. Pressing the power button puts the
  phone to sleep as before, and now it wakes with its screen on. The phone also lights for a call
  or an alarm, and when the connection to the PC drops. The toolbar's **Turn phone screen off**
  button now lasts only while the windows are open: to start every mirroring with the screen off,
  turn on **Keep phone screen off** in the phone's **Screen** settings on the PC, and the window
  then says why the screen is dark. If the screen has been starting off since you clicked the
  button, turn that setting off. Thanks to the person on Discord who reported it
  ([#1424](https://github.com/thtbee/nectarlink/issues/1424)).
- **The PC app no longer crashes now and then while a phone is connected.** Checking whether the
  PC's Wi-Fi and Bluetooth were on, for the phone's Deck, started a part of Windows and stopped it
  again each time. When that stopped it altogether, the radios' link to Windows pointed at code that
  was gone, and the next check crashed the app. It now stays started for as long as the app runs.
  The crash reports with the new details made this one findable. Thanks to everyone who sent them
  ([#1099](https://github.com/thtbee/nectarlink/issues/1099),
  [#1221](https://github.com/thtbee/nectarlink/issues/1221)).
- **Fewer sudden closes on Windows when closing to the tray, resizing a mirror, or dragging out of
  the Shelf.** Freeing memory after closing to the tray now trims only the app's main memory pool
  instead of going through every one, which could damage memory or crash inside Windows
  ([#1178](https://github.com/thtbee/nectarlink/issues/1178),
  [#1259](https://github.com/thtbee/nectarlink/issues/1259)). Mirror windows no longer crash when
  resized or closed while their picture is missing or going away
  ([#1050](https://github.com/thtbee/nectarlink/issues/1050)). Dragging a clip out of the Shelf now
  waits for the click to finish before the drag starts, as Photos and the mirror's drag tray do
  ([#1354](https://github.com/thtbee/nectarlink/issues/1354)). Crash reports from Windows also catch
  more kinds of crash, and a new report for a crash already reported is no longer dropped when it
  shows more of where it happened. Thanks to everyone who sent crash reports.
- **Turning Elevated off gives back what it granted.** Its helper gave NectarLink permissions,
  such as changing secure settings, reading the clipboard in the background and sharing the screen
  without Android's prompt, and they stayed after you turned Elevated off. Now they go back to
  Android's rule before the helper stops. Do Not Disturb access, Modify system settings and usage
  access stay if you had given them yourself.
- **Keys no longer get stuck on Windows when you move the pointer to another device.** If you hold
  Shift on the PC and let go over the phone, Windows now sees you let go.
- **You can resize the window from any edge or corner on Windows 10.** Only the top edge and
  top corners worked before.
- **The window stays opaque on Windows 11 21H2.** It could turn black or show the desktop through
  it because that version of Windows can't draw the backdrop NectarLink asks for.
- **The PC app opens without waiting for a network drive.** If received files go to a network
  folder that's offline, the app no longer hangs at startup while the PC tries to reach it.
- **Photo backup keeps your latest settings and progress.** Changing a setting just as a photo
  finished copying could put back the older settings.
- **On Mac, sending a command to the running app no longer opens its main window.**
- **On Mac, stopping the PC's sound no longer risks closing the app** when macOS stops the stream
  at the same moment.
- **Folder Sync checks again before replacing a file or sending it to the Recycle Bin.** If you
  edited a file while the folder was syncing, the PC keeps your copy beside the phone's, or skips
  the removal.
- **A photo that stops copying to another drive no longer leaves a half-saved file behind.**
- **When you switch calls on the phone, the PC shows the other caller's number and name.**
- **You still get a missed call alert if the PC couldn't decline a call and the caller hung up.**
- **Starting a text from Contacts or search keeps your read messages marked as read.** A recipient
  with a name instead of a number now shows up in the new message too.
- **Messages shrinks large pictures you paste into a text,** as it does when you pick a file.
- **Enter waits for the last letters you typed** before pressing Send on the phone
  ([#1191](https://github.com/thtbee/nectarlink/issues/1191)).
- **The Windows key works on its own** when you control a Windows or Linux PC.
- **Pushing the mouse against the screen edge three times switches devices** even when Windows
  reports slightly different positions past the edge.
- **The pointer no longer jumps across the phone** as it leaves the edge of a Windows screen.
- **Deck says why a switch won't work** when it runs a command and the PC has commands turned off.
- **Recent calls keeps your place** when older calls load.
- **Settings search leaves out options that only exist on another operating system.**
- **Opening a search result in Settings no longer leaves a blank gap** at the bottom of the page.
- **Long hints fit inside text fields.**
- **The setup guide, Linux's Bluetooth call messages and the Deck tile action in automations show
  in your language.**
- **On Mac, starting NectarLink at login no longer opens its window,** and macOS can now ask for
  permission when you lock your Mac from the phone.
- **A Mac no longer sends copied text straight back** to the phone it came from, also when you focus
  a phone window.
- **Two copies arriving together on Wayland no longer stop clipboard sharing.**
- **On Linux, bringing the window forward no longer waits for the notification settings.**
- **Linux tarball installs reopen after an update** even when the program file was already replaced.
- **Windows setup can update the AI agent helper while an app is using it.**
- **The USB only tile shows its saved setting** even before NectarLink starts.
- **The Power Menu widget no longer closes** while NectarLink loads your PCs.
- **Android shortcuts open the right PC screen** even when a chat is open.
- **Screen recordings over 4 GB with the phone's sound play properly on Linux and Mac.** The saved
  file pointed at the wrong place for the sound once it was that big.
- **Turning the phone or resizing a shared app window while recording no longer spoils the
  recording.** The recording now stops there and saves what it has, so the file plays. Before, the
  saved file could not be played from the start.
- **Mirroring the phone over a slow connection no longer fills it with full pictures after a
  hiccup.** The phone asked for a fresh full picture for every frame that couldn't be sent, and some
  phones then sent one after another. It now asks at most twice a second, like the PC does.
- **The PC's screen on the phone no longer smears after the phone falls behind for a moment.** When
  frames had to be skipped, the ones after them were shown anyway and the picture broke up until the
  next full frame. The phone now asks the PC for a full frame and waits for it.
- **A mirrored phone screen on Windows no longer stops one step short when the phone goes still.**
  The last picture before a still screen could be skipped if the window was drawing at that moment,
  so the window showed the one before it until something changed.
- **Phones without a hardware HEVC encoder share their screen in H.264 again.** They could pick
  Android's software HEVC encoder, which made the mirror slow and used a lot of battery. A phone also
  only offers to show the PC's screen in HEVC when it can decode it in hardware.
- **On Linux, the PC's volume and mute say when they couldn't be changed.** Setting them from the
  phone reported success even when the sound system didn't take it, and the PC could then forget to
  unmute or restore its speakers later.
- **The phone's media volume comes back after its sound played on the PC, even if Android refused
  the first try.** The volume to give back was forgotten before it was put back, so one refusal left
  the phone silent. It's now kept and tried again.
- **The PC's sound on the phone plays at the right speed with an output set above 96 kHz on
  Windows.** With a 192 kHz DAC it played slow and low, and parts went missing. Windows now converts
  it to 48 kHz for the phone.
- **The phone's sound keeps playing on Windows after you switch the PC's output more than five
  times.** Each switch used up one of five tries for the whole session, and after the fifth the sound
  stopped for good until it was started again.
- **The PC app carries on when Windows won't start another thread.** Saving what you've read,
  making clipboard previews, media commands, update checks and a few other jobs each started a
  thread in a way that closed the whole app if Windows refused one, as it does when the PC is short
  of memory. Now only that one job is skipped. A Bluetooth link the app didn't end up using no
  longer waits for it forever, and a crash like this now notes how many threads and how much memory
  the app held, so the report shows whether NectarLink or the PC ran short
  ([#1222](https://github.com/thtbee/nectarlink/issues/1222)).
- **The phone app no longer closes when it starts in the background.** Started without the app open,
  to reconnect for one, its connection service asked Android for a foreground start, which ends the
  app if the service isn't in the foreground within a few seconds. On a busy phone, or with battery
  optimization or battery saver on, it sometimes wasn't. Where Android allows it, that service and
  the ones for mirroring, call audio, the microphone, the voice recorder and the webcam now start
  the ordinary way and then enter the foreground, so there's no such deadline. Only wakes that need
  it still ask for a foreground start: the phone starting up, an update, a paired PC coming near and
  the Quick Settings tile. If one still runs out of time, the crash report names the service. Thanks
  to whoever sent the reports ([#1111](https://github.com/thtbee/nectarlink/issues/1111),
  [#1364](https://github.com/thtbee/nectarlink/issues/1364),
  [#1350](https://github.com/thtbee/nectarlink/issues/1350)).
- **The phone app no longer crashes on a clipboard suggestion or a notification from the PC.** Where
  Android gave back nothing in place of a notification service or a tap action, the app closed. It
  now carries on, and a background job that fails is noted in the log under its name instead of
  closing the app. Thanks to whoever sent the report
  ([#1116](https://github.com/thtbee/nectarlink/issues/1116)).
- **Mirroring, the microphone and the webcam no longer crash the phone app when Android won't start
  them.** Android 12 and later can refuse to start their service while NectarLink is in the
  background. The phone now says when mirroring can't start, and the PC hears that the microphone or
  webcam didn't, instead of the app stopping. You can then try again, and Android turning down a
  pause, resume or stop no longer closes the app either. Thanks to
  [@aihehye](https://github.com/aihehye) ([#793](https://github.com/thtbee/nectarlink/pull/793)).
- **The phone app no longer crashes when Android gives it notification access back in the
  background.** It could close with an error when Android reconnected notification access after
  stopping the app, or when a PC woke it over USB after **Quit**. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for the fix
  ([#980](https://github.com/thtbee/nectarlink/issues/980)).
- **A PC waking the phone over USB, or Play on phone starting, can't crash the phone app.** Android
  could end the app when a start like these didn't become a foreground service in time. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1213](https://github.com/thtbee/nectarlink/pull/1213)).
- **No crash on Android 12 when a paired PC comes near.** On Android 12 the phone app crashed
  when Android said a paired PC had appeared or gone
  ([#959](https://github.com/thtbee/nectarlink/issues/959),
  [#960](https://github.com/thtbee/nectarlink/issues/960)).
- **The phone no longer crashes when a Wireless debugging pairing fails while Do Not Disturb is
  on.** Since 0.1.6, a wrong pairing code or a pairing dialog that couldn't be found closed the
  app under Do Not Disturb or Bedtime mode. The note about Do Not Disturb now shows once, when you
  ask for the code ([#899](https://github.com/thtbee/nectarlink/issues/899)).
- **The phone no longer crashes on Home when a PC lists the same player twice.** A Windows PC on
  0.1.6 sends every window of one player, such as two browser windows playing, under one name,
  and Now playing on Home couldn't tell them apart. Tapping **Load more** twice in the timeline
  could do the same. Thanks to whoever sent the reports
  ([#907](https://github.com/thtbee/nectarlink/issues/907),
  [#918](https://github.com/thtbee/nectarlink/issues/918),
  [#1262](https://github.com/thtbee/nectarlink/issues/1262),
  [#1345](https://github.com/thtbee/nectarlink/issues/1345)).
- **Dragging a photo out of Photos no longer crashes on the first try.** The drag now starts once
  the click is done, can't start twice, and carries a small thumbnail instead of loading the full
  photo first ([#1143](https://github.com/thtbee/nectarlink/issues/1143)).
- **Linux startup no longer hangs when a media player has cover art ready.** A background job
  reading a player's cover art as NectarLink started could take the place of the app's main thread
  and leave the window stuck closed on Wayland. The main thread is now set up first. Thanks to
  [@vladikchi](https://github.com/vladikchi)
  ([#1142](https://github.com/thtbee/nectarlink/pull/1142)).
- **Linux: no crash when screen sharing ends.** Stopping a share of the PC's screen to the phone
  on Wayland could crash part of the app as it let go of the screen sharing session
  ([#933](https://github.com/thtbee/nectarlink/issues/933)).
- **NectarLink installs and starts on Windows N editions.** Windows N and KN editions come
  without Windows' media components, and both the installer and the app stopped with
  "mfplat.dll was not found". NectarLink now starts without them, and the mirror window says
  to add the **Media Feature Pack**, which mirroring, screen sharing, recordings and the phone
  webcam need ([#883](https://github.com/thtbee/nectarlink/issues/883)).
- **The phone app no longer crashes drawing the air mouse pad when it's very small.** In split screen or on the first layout, its aim dot was kept in an empty range, which threw. Thanks to whoever sent the report ([#1244](https://github.com/thtbee/nectarlink/issues/1244)).
- **No crash on Android when the phone's notification service is missing.** Pairing notifications
  now check for it first. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1134](https://github.com/thtbee/nectarlink/pull/1134),
  [#1127](https://github.com/thtbee/nectarlink/issues/1127)).
- **The PC looks for the phone again when Wi-Fi keeps failing.** After waking from hibernate,
  a PC could keep failing to reach the phone over Wi-Fi until a USB cable was plugged in. When
  several tries in a row time out, it now searches the network again on its own. Thanks to
  [@Del235](https://github.com/Del235) for reporting it.
- **A phone connected only over Bluetooth stays connected when you use it.** Each time the phone
  or the PC saw a network change, which with no network happens often (the phone's screen coming
  on is one), a quick check gave up before the slow Bluetooth link could answer and closed it. That
  check now leaves a Bluetooth link alone, so quick settings like the flashlight work over it. What
  needs Wi-Fi or a cable (mirroring, the webcam, photos) now says so instead of asking you to update
  the phone's app, and files and copied pictures wait for a network instead of being tried over
  Bluetooth. Thanks to the reporter of [#1220](https://github.com/thtbee/nectarlink/issues/1220).
- **A PC on the phone's hotspot stays connected.** It kept closing the connection every few
  seconds when it reached the phone at its mobile data address, which on the phone's own hotspot
  still goes straight to the phone. A phone that is the PC's router now counts as on this network,
  whichever of its addresses is used ([#945](https://github.com/thtbee/nectarlink/issues/945)).
- **The Connection Doctor no longer blames the router when the PC is on the phone's hotspot.** If the
  PC couldn't reach a phone whose hotspot it was on, it said the router was blocking direct
  connections (AP isolation), but there the phone is the router. It now says the PC is on the
  phone's hotspot and points at what on the PC can get in the way, such as a hotspot the PC shares
  itself. Thanks to the reporter of [#1418](https://github.com/thtbee/nectarlink/issues/1418).
- **Connections stay up when another network comes up on the PC or phone.** When a network
  appeared, such as the PC's own Mobile Hotspot, NectarLink pinged every connected device and closed
  the connection to any that didn't answer within 2 seconds, though nothing it used had changed. A
  change that only adds a network now leaves working connections alone. One that takes a network
  away still checks them. Thanks to the reporter of [#1418](https://github.com/thtbee/nectarlink/issues/1418).
- **Home says Hotspot when the PC is on the phone's hotspot.** The link showed the phone's own
  mobile network, such as 5G, though the PC was connected directly over the phone's hotspot.
  Thanks to the person who asked in [#1351](https://github.com/thtbee/nectarlink/issues/1351).
- **A PC on the phone's hotspot finds the phone again on Android 15 and newer.** Android now lists
  the phone's own hotspot among its networks, which hid it from NectarLink's search, so the phone
  announced itself on mobile data and a laptop on its hotspot never saw it. Thanks to
  [@bttglc](https://github.com/bttglc) ([#1258](https://github.com/thtbee/nectarlink/pull/1258)).
- **The phone reconnects on its own after a force close or a Wi-Fi change while offline.** It could
  miss a Wi-Fi change when no PC was connected, miss the PC showing up on the local network, or drop
  a wake that came in while it was already trying, and then wait for its next retry. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1052](https://github.com/thtbee/nectarlink/pull/1052)).
- **The phone notices when the PC's app restarts.** When NectarLink restarted on the PC, or was
  updated, the PC connected again with no disconnect in between, and the phone took it for the
  same connection: voice recordings waiting for that PC stayed waiting, and a PC updated
  meanwhile wasn't offered notes, until the PC disconnected for real. The phone now counts a
  new connection as one, whichever way it comes.
- **A connected phone is left alone between real changes.** The PC took every small change in
  the connection's response time for the phone connecting again, so while a phone stayed
  connected it kept asking it for its texts, call log and photos, refreshed Home and Messages,
  and ran "When phone connects" automations again. Now that happens when the phone connects,
  including after its app restarts, and Home and Messages also refresh when it moves between
  Wi-Fi, cable, Bluetooth and the internet. "When phone connects" no longer runs on such a move,
  so leaving home with the phone doesn't set it off. Related to the idle battery use reported
  in [#852](https://github.com/thtbee/nectarlink/issues/852).
- **A connected phone and PC send much less while nothing is happening.** The PC no longer reads the
  phone's texts, calls and Home again each time the connection moves between Wi-Fi and the internet,
  which on an unsteady link was every few seconds. A notification that keeps updating, like a
  download's progress, no longer sends its picture and avatars again with every update when they
  haven't changed (with the PC on this version too), and its silent updates go at most every 2
  seconds.
- **An idle Android phone wakes up and sends much less in the background.** With Connect over mobile
  data on, the phone published its relay address again on every screen on and off, and when that
  failed it tried again every few seconds all day. It now keeps one publisher, publishes only when
  the address changes, and waits longer after each failure, up to 15 minutes. A connection that
  keeps dropping a minute or two in now waits longer before each redial instead of reconnecting and
  sending everything again at once. The phone also ignores network updates that only renew an IPv6
  address (each one re-checked every connection and woke Elevated), doesn't send a notification
  again when an app reposts it unchanged,  doesn't resend its features to the PC when they didn't
  change, and lets go of the pairing screen's fast discovery and multicast lock when that screen is
  left open in the background ([#800](https://github.com/thtbee/nectarlink/issues/800)).
- **An idle phone with Connect over mobile data on uses less battery at home.** It checked its
  internet connection against every relay every 20 to 26 seconds, with a new connection to each
  one, even while its PCs were connected over Wi-Fi. While every PC it keeps connected is on the
  local network, it now checks only against the relay it uses, which stays ready for when you
  leave. The "authentication failed" lines in the phone's log came from these checks and go
  away with them ([#852](https://github.com/thtbee/nectarlink/issues/852)).
- **A device stops sending the same update over and over.** When now playing, quick settings,
  the wallpaper or the notification list goes out to a device unchanged more than four times in
  ten seconds, further copies wait until something changes, so a loop between devices can't keep
  the link busy. The detailed log also says once a minute what each connection carried, by kind
  of message and size only, to trace steady traffic at idle.
- **The PC app wakes up far less while nothing is happening.** With no phone online it no longer
  checks the battery, folder sync, the Bluetooth beacon, media players, radios and the lock screen
  every few seconds; each waits for a phone to come online or for something to change. An idle
  virtual camera no longer redraws its card 30 times a second, the device and transfer lists
  update only what changed, and sending many files or receiving a phone's conversations takes
  fewer steps.
- **The PC app draws less while music plays or nothing moves.** The Nectar Island's equalizer
  moves 30 times a second instead of at the screen's rate, the Island no longer repaints on its own
  while the main window is drawing, and its check for what's under it no longer holds up the
  window. The Try Hive card's comb holds still after 10 seconds without the pointer moving, a webcam
  preview scrolled out of sight stops taking pictures, and a phone app window no longer blurs every
  frame for a resize that isn't happening.
- **Mirroring on Linux holds up better.** With parts of two FFmpeg versions installed, the software
  decoder could crash; it now uses libraries from the same version. An incomplete NVIDIA driver no
  longer stops the app from trying the PC's other graphics cards, and one bad video packet no
  longer makes it give up on the graphics card for the rest of the session.
- **Linux no longer wakes the graphics card at startup.** NectarLink used to open a hardware video
  decoder (and on some PCs an encoder) as it started, just to check what the GPU can do, which kept a
  laptop's NVIDIA GPU awake for the whole run. It now asks a short-lived helper process once,
  remembers the answer until the drivers or NectarLink change, and uses H.264 until that first answer
  is in. Thanks to [@Lusty1455](https://github.com/Lusty1455)
  ([#1179](https://github.com/thtbee/nectarlink/issues/1179)).
- **The phone keeps its Wi-Fi awake while files move.** A file sent to the phone over Wi-Fi could
  crawl at 1 to 4 MB/s, with round trips of 100 to 300 ms, the sign of a phone's Wi-Fi in power
  save. The phone now keeps Wi-Fi out of power save, and itself awake,
  for as long as a file moves to or from a PC or a LocalSend device, and lets go when the last one
  ends. A transfer over a USB cable, Bluetooth or mobile data doesn't change anything. Android 14
  and later allow this only while NectarLink is open on the phone's screen, so a big file goes
  fastest with the app open.
- **The phone's sound on the PC no longer uses the network while nothing plays.** It sent raw
  sound all the time, about 1.6 Mbit/s even in silence. Now it sends only while there is sound.
  Thanks to randoom on Discord for spotting it.
- **Your device's name is no longer announced to everyone on the network.** NectarLink put the
  device's name (like "Bee's Galaxy S24") in its local network announcement all the time, so anyone
  on the same Wi-Fi, at a café say, could see it. Now the name goes out only while a pairing screen
  is open. Pairing nearby works as before, with the pairing screen open on both devices; a device
  without its pairing screen open no longer shows in the other's list of nearby devices, since it
  couldn't be paired with anyway.
- **A call that ended doesn't stay on the PC.** If the phone missed the end of a call, or the phone
  and PC lost their link during one and got it back, Home and Nectar Island could keep showing the
  call, and **Hang up** did nothing. The phone now tells the PC it has no call when they reconnect,
  and **Hang up** clears a call the phone no longer has. When the phone really can't hang up, the PC
  says to end the call on the phone. A call still going on keeps working as before, and tapping call
  twice no longer dials twice. Thanks to [@yibanm](https://github.com/yibanm) for telling us
  ([#1348](https://github.com/thtbee/nectarlink/issues/1348)), and to the person who reported
  [#1405](https://github.com/thtbee/nectarlink/issues/1405).
- **A call whose sound moved to a PC comes back to the phone as soon as the link drops.** It
  stayed silent for about 15 seconds before. The phone now takes the call sound back the moment the
  PC goes offline, or when the PC's microphone stops arriving. Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#1208](https://github.com/thtbee/nectarlink/pull/1208)).
- **A phone call's audio comes back to the phone if carrying it to the PC can't start.** When
  Android refused to start it, the call's audio stayed taken from the phone with nothing to hand it
  back. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1320](https://github.com/thtbee/nectarlink/pull/1320)).
- **Moving a call's sound to the PC no longer flips straight back on phones that cut it off.** On
  some phones (a TECNO Spark 30 Pro, for one), **On PC** during a real call sent the sound back to
  the phone at once, while **Test call audio** worked. When the phone refuses or drops the way
  NectarLink first reaches the call, it now tries the other ways Android has, also in the middle of
  a call, and goes by whether the call is still on rather than whether the sound stopped. If none
  keeps working, the sound goes back to the phone and the PC says why instead of flipping back
  without a word ([#1183](https://github.com/thtbee/nectarlink/issues/1183)). On phones that hide
  the call from NectarLink's helper once its sound moves, it no longer goes back after a second
  ([#1290](https://github.com/thtbee/nectarlink/issues/1290)), nor when the first way it reaches
  the call stops: it tries the others first. If the phone still won't let the sound move, the call
  stays on the phone, both the phone and the PC say why, and **On PC** doesn't flip back again for
  that call. Thanks to [@HaulerRadial](https://github.com/HaulerRadial) for testing each fix
  ([#1343](https://github.com/thtbee/nectarlink/issues/1343)). When it does go back, the phone's
  and the PC's logs now say which way to the call's sound failed and how, however Elevated was
  started, so a problem report shows why
  ([#1428](https://github.com/thtbee/nectarlink/issues/1428),
  [#1429](https://github.com/thtbee/nectarlink/issues/1429)).
- **Calls follow the phone's Do Not Disturb on the PC.** With **Follow phone Do not disturb** on,
  notifications stayed quiet but phone calls and calls in apps like Telegram still popped up on the
  PC. Now a call your phone's Do Not Disturb keeps quiet doesn't pop up on the PC either, and its
  missed call goes to your missed calls without a pop-up; a call the phone lets ring through, such
  as a starred contact or a repeat caller if you allow those, still shows. Home still shows a call
  that's ringing ([#1058](https://github.com/thtbee/nectarlink/issues/1058)).
- **A browser using the microphone no longer shows as a call.** Firefox and the browsers built
  on it, such as Fennec, show "Microphone is on" while a page uses the microphone or camera,
  and the PC took that for an incoming call, then logged a missed call when it went away. A
  call in another app now needs real signs of a call, such as ringing on the lock screen, call
  buttons or a call timer, and one that never rang isn't logged as missed. Thanks to
  [@boussaidii](https://github.com/boussaidii) ([#930](https://github.com/thtbee/nectarlink/issues/930)).
- **Talk through this PC says when a phone is too old for it.** Moving a call's sound to the PC
  needs Android 13. On an older phone the switch in **Settings › Calls** now says so, instead of
  looking on while it can't work
  ([#970](https://github.com/thtbee/nectarlink/issues/970)).
- **Calls from a withheld number show in Recent calls.** The phone left them out of the list it
  sent the PC. They now show as "Unknown caller", without a Text button. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1073](https://github.com/thtbee/nectarlink/pull/1073)).
- **Calling apps with long account ids show up in the PC's SIM choice.** A phone account id over
  64 bytes made the phone's whole SIM list fail on the PC; such ids now get a short stable id
  instead. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird).
- **Long call numbers arrive whole.** SIP addresses and other numbers over 64 bytes were cut short
  in the PC's call window. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird).
- **Clear all on the PC clears every notification on the phone.** The PC sent one request per
  notification all at once, and the phone turned most of them away as too many at once, so a long
  list came back after clearing it. Clearing an app, Clear all and clearing Windows' notification
  centre now send them a few at a time. Thanks to [@csustjohnny](https://github.com/csustjohnny)
  ([#1209](https://github.com/thtbee/nectarlink/issues/1209)).
- **Silent notification updates no longer pop up again on the PC.** When an app such as Telegram
  quietly updates a notification it set to alert only once, the PC and Nectar Island no longer alert
  again, and the phone keeps the notification's own time instead of the time of the update. Thanks
  to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1136](https://github.com/thtbee/nectarlink/pull/1136),
  [#1124](https://github.com/thtbee/nectarlink/issues/1124)).
- **WeChat notifications reach the PC.** WeChat marks its notifications as not for other devices,
  which Android means for watches, and the phone kept every one of them back. They now go to the PC
  like any other app's, and hiding WeChat on the PC still keeps them on the phone
  ([#1216](https://github.com/thtbee/nectarlink/issues/1216)).
- **Mark as read on a phone notification clears it reliably.** The phone still finds the right Mark
  as read button after an app updates or reorders its notification buttons, won't fire a Reply
  button with no text, and clears the notification shortly after if the app leaves it up. On
  Windows, clicking Mark as read on a notification pop-up while a reply draft is typed no longer
  sends it as a reply; on Linux, clicking a pop-up's action button no longer dismisses the
  notification before the action runs.
- **Nectar Island alerts reliably on updated chat notifications and ignores Live Updates and quiet
  apps.** Follow-up messages that update an existing notification in place (such as active chat
  threads) now wake and re-peek Nectar Island even when the total feed count stays the same, while
  incoming Live Updates, quiet apps, reconnect snapshots, and Undo restores no longer flash blank or
  stale notification toasts. Clearing the last regular notification also dismisses the Island toast
  right away even if a Live Update is still active. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1132](https://github.com/thtbee/nectarlink/pull/1132)).
- **Messages shows more names and fewer missing texts.** The phone now finds a texter's contact
  however the number is written (with or without the country code, or stored as `tel:` or `sip:`
  by the messaging app), includes work-profile contacts where the phone lets them show, and looks
  up senders who text from an email address. Conversations whose people weren't in the phone's
  address list are no longer left out, and picture messages whose text the phone keeps in a file
  show that text instead of coming up empty
  ([#1198](https://github.com/thtbee/nectarlink/issues/1198)).
- **Messages stays responsive while a large photo is prepared for MMS.** You can keep typing
  while it gets the photo ready.
- **Two picture messages sent at the same moment stay separate on Android.** Each now gets a file of
  its own on the phone. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1129](https://github.com/thtbee/nectarlink/pull/1129)).
- **The phone app posts its notifications again only when they change.** The connection
  notification was posted again whenever anything about the connection changed, even when it
  said the same thing, PC media each time the PC sent an update about what plays, and a
  transfer's progress up to five times a second. On some phones each post brings the status bar
  down over a full-screen game. Each is now posted only when what it shows changes, a transfer's
  progress about once a second, and a PC that drops for a moment and comes back within a few
  seconds changes nothing. A notification from the PC that keeps updating, such as a download,
  sounds once. Thanks to [@liqianlong441](https://github.com/liqianlong441)
  ([#1101](https://github.com/thtbee/nectarlink/issues/1101)).
- **Nectar Island keeps notifications and finished transfers up while you point at them.** Hovering
  a notification or finished-transfer banner on Nectar Island holds it open until your pointer
  leaves, instead of dismissing it mid-read. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1117](https://github.com/thtbee/nectarlink/pull/1117)).
- **Nectar Island is readable with a light app theme.** With the app in light mode, the dark
  Island drew its icons, progress rings and percentages in the light theme's deep accent, which
  barely showed on the dark pill. It uses the dark theme's accent now. To have the Island turn
  light with the app, set **Settings › General › Island look** to **Like the app**.
- **No black box around Nectar Island on Windows.** On some Windows PCs the clear space around the
  pill showed as a black rectangle or a thick black ring, most of all in light mode. The Island's
  window is now cut to the pill itself, so nothing around it can show.
- **Nectar Island has smooth edges on Windows.** The Island's rounded edge and its outline
  looked stepped, most of all at 125% to 175% display scaling, and Windows redrew the whole
  Island on every frame of its grow and shrink animation. Its edge is now smooth at any scale,
  and the animation no longer makes those extra redraws. Thanks to
  [@yibanm](https://github.com/yibanm) for telling us
  ([#1349](https://github.com/thtbee/nectarlink/issues/1349)).
- **Changing Nectar Island's position no longer clips the pill.** Switching **Island position**
  between Left, Center and Right while the pill was showing widened it to its expanded size while
  keeping the collapsed clip region, cutting off one end until hovered. The pill now keeps its size
  and slides smoothly to the new position. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#961](https://github.com/thtbee/nectarlink/pull/961)).
- **Nectar Island and other windows keep updating after closing the main window on Windows.**
  After the PC was locked, asleep or switched displays, closing the main window to the tray could
  leave the Island, phone windows, the Shelf or the tray flyout stuck on their last frame, so the
  Island showed an empty dark pill when hovered. The Island also crossfades between its small and
  large views without a blank frame, and switches at once when animations are off in Windows.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) for the fix.
- **Closed player windows no longer stay in Now playing.** Closing one of several windows of the
  same media player (such as MPC-BE) on Windows now removes its session from the Now playing
  controller, the tray flyout, and paired phones, and keeps each open window's controls distinct.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) and [@jed84](https://github.com/jed84)
  ([#897](https://github.com/thtbee/nectarlink/pull/897), [#870](https://github.com/thtbee/nectarlink/issues/870)).
- **Now playing's buttons stay put between players.** A player that shows no progress bar, such
  as some movie players, made the card shorter, so in the tray's flyout and on Home the buttons
  moved when you switched between it and, say, Spotify. The card now keeps the bar's room either
  way. Thanks to [@jed84](https://github.com/jed84) and
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#864](https://github.com/thtbee/nectarlink/issues/864),
  [#872](https://github.com/thtbee/nectarlink/pull/872)).
- **A narrow Now playing never cuts off its Phone / PC switch.** With every button showing in its
  header, the switch was cut off under them. When it gets tight, **Play on phone** and the artwork
  colours button now step aside first. Thanks to [@liqianlong441](https://github.com/liqianlong441)
  ([#1207](https://github.com/thtbee/nectarlink/issues/1207)).
- **Now playing on Home matches its card.** Both inside the phone card and as a card of its own,
  the player no longer paints a second, slightly darker card inside it, in every theme. Thanks to
  [@jed84](https://github.com/jed84)
  ([#1172](https://github.com/thtbee/nectarlink/issues/1172)).
- **Play or pause, Open the player's app and Play one at a time work with Spotifast and AIMP
  again.** Play or pause on the media icon, in the menu and from the tray now asks the player
  whether it plays before choosing, and tries the player's own play and pause toggle when it
  doesn't take Play or Pause, so a second press no longer pauses again. After any command the PC
  reads its players again shortly, so the media icon and the progress bar follow a player that
  doesn't say it paused, and the bar stops where it paused. Play one at a time also pauses a
  player that plays without having said so. Open the player's app now finds a player hiding in
  the notification area and shows its window again, or starts it again so the running copy comes
  up. Thanks to [@jed84](https://github.com/jed84) for reporting
  ([#1157](https://github.com/thtbee/nectarlink/issues/1157),
  [#1105](https://github.com/thtbee/nectarlink/issues/1105)).
- **The phone card's offline buttons no longer sit on Now playing.** With the phone offline and
  something playing, **Stop reconnecting** and **Troubleshoot** ran out of their narrow column into
  the player, so neither could be read or clicked. They now get a row of their own under the
  phone's picture, and a label too long for it ends in "…". Thanks to
  [@jed84](https://github.com/jed84) for reporting
  [#1366](https://github.com/thtbee/nectarlink/issues/1366).
- **The connection line on Home's phone card stays in its column.** A long one, like
  "Bluetooth: notifications, texts and calls", ran under Now playing beside it. It now ends in
  "…" before it.
- **The PC's screen fills the phone in portrait.** On the phone's Screen page, the picture no
  longer sits between black bars. The touchpad under it gets the extra room, and zooming in
  fills the whole card. Thanks to [@lsgrrd](https://github.com/lsgrrd) for the fix.
- **Sharing an HDR screen looks right on the phone.** With Windows HDR on, sharing the PC screen
  no longer looks too bright on the phone. Thanks to the person on Discord who reported it.
- **Control PC › Screen works in Game Mode.** On Bazzite and other Gamescope sessions (Steam's Game
  Mode), the phone showed a black screen with only the cursor, and taps on it did nothing on the PC.
  The PC now shares what Gamescope shows, straight from PipeWire, and taps and moves go through a
  virtual pointer Gamescope reads like a real mouse, with the PC's pointer drawn into the picture
  while it moves. Input needs access to `/dev/uinput`, as the touchpad already does. Desktop Mode is
  as before. Thanks to Salme Bale on Discord for the reports.
- **Portrait monitors stream upright to Android.** Sharing a rotated Windows monitor with the phone
  no longer shows it sideways and squeezed, and the pointer lines up in both views. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#906](https://github.com/thtbee/nectarlink/pull/906),
  [#905](https://github.com/thtbee/nectarlink/issues/905)).
- **Sharing the PC's screen no longer stalls on some graphics chips.** On some PCs the phone
  showed nothing for a long time, or nothing at all, when sharing the PC's screen: the PC
  waited on the graphics chip's video encoder in a way it doesn't answer, then tried the same
  encoder again. The PC now drives these encoders the way Windows documents, moves on at once
  from one that fails, and remembers on that PC an encoder that keeps failing, so the next
  share doesn't wait for it. Thanks to the reporters of
  [#903](https://github.com/thtbee/nectarlink/issues/903) and [#116](https://github.com/thtbee/nectarlink/issues/116).
- **Sharing the PC's screen steps around a video encoder that crashed the app.** When the
  graphics chip's own H.264 or H.265 encoder crashed NectarLink while it showed the PC's screen on
  a phone (one of AMD's did), the next share used the same encoder and could crash again. The PC
  now notes the encoder while it's in use, and when the last run crashed inside it, skips it from
  then on and uses another one or the PC's processor, and says so in the log. It's tried again
  after two weeks or a driver update. Thanks to whoever sent the report
  ([#1282](https://github.com/thtbee/nectarlink/issues/1282)).
- **Controlling a Windows PC comes back after a UAC prompt or lock screen.** While Windows shows
  its secure desktop (a User Account Control prompt, Ctrl+Alt+Del or the lock screen), NectarLink
  cannot view or control it, so the phone now holds the last picture with a note explaining why
  instead of dropping into a blank capture. Once you answer the prompt or unlock the PC, screen
  sharing restarts with a fresh frame and any held mouse button or app switcher state is released
  so taps and keys work again without restarting the session. Thanks to
  [@boussaidii](https://github.com/boussaidii) for reporting it
  ([#1110](https://github.com/thtbee/nectarlink/issues/1110)).
- **Mirroring starts on phones and tablets whose encoder can't take the full size.** A Galaxy Tab
  A9+ couldn't mirror at Balanced, since its 1920 x 1200 screen is more than its H.264 encoder
  takes. The picture is now scaled down to the largest size the encoder takes, keeping its shape,
  for the screen and for app windows. Thanks to [@BOSS791](https://github.com/BOSS791)
  ([#1225](https://github.com/thtbee/nectarlink/issues/1225)).
- **The logs say why screen mirroring ended, and which side ended it.** When the phone's screen
  stopped showing on the PC, neither the phone's log nor the PC's said why, so a mirror that drops
  when a notification comes in couldn't be traced. Both now give the reason, and the PC's log notes
  video it couldn't decode. Thanks to [@princemalikxp](https://github.com/princemalikxp) for the
  reports ([#1113](https://github.com/thtbee/nectarlink/issues/1113)).
- **Mirroring with Elevated doesn't ask for approval on the phone after Phone sound.** With
  **Phone sound on this PC** playing, starting screen mirroring could show Android's
  screen-capture prompt and wait there, even with Elevated running, until mirroring was turned
  off and on: the PC's stop for the sound and its request for the screen could cross. The PC
  now asks for the screen once the sound has stopped, and the phone takes over from a session
  for the same PC instead of asking ([#893](https://github.com/thtbee/nectarlink/issues/893),
  [#894](https://github.com/thtbee/nectarlink/issues/894)).
- **Opening a phone app on the PC no longer shows Android's "Start recording or casting" prompt.**
  App windows bring the phone's sound with them, and where Elevated can't record it (Android 17,
  for one), the phone asked for screen capture to get it another way, every time a window opened.
  App windows now carry on without sound instead. A PC still on 0.1.6 gets the prompt at most once
  every two minutes. Thanks to [@canersin](https://github.com/canersin)
  ([#1061](https://github.com/thtbee/nectarlink/issues/1061)).
- **Keep phone screen off works for app windows on Android 14 and later.** Opening an app from
  the PC's Apps list turns the phone's screen off when the setting is on, and the app window's
  toolbar can turn it off or back on. Keep phone awake isn't in those windows, since their apps
  keep running while the phone sleeps. Thanks to whoever sent the report, and to
  [@aihehye](https://github.com/aihehye) for the fix
  ([#1161](https://github.com/thtbee/nectarlink/issues/1161)).
- **Keep phone screen off turns the screen off, not just darker.** On Android 14 and newer,
  Elevated could turn the phone's screen off only the first time it was asked. Mirroring asks
  twice as it starts, so the second time it turned the brightness down instead, and on Android 16
  the screen came back on, dim. It now turns the screen off every time. Android 16 also turns the
  screen back on when the brightness changes by itself, so Elevated turns it off again, until you
  press the phone's power button. Thanks to [@isaacsa51](https://github.com/isaacsa51)
  ([#1264](https://github.com/thtbee/nectarlink/issues/1264)).
- **Turn phone screen off keeps the mirror moving on rooted ColorOS phones.** On an OPPO Find X9
  Pro the picture froze while the phone's screen was off, and the panel's power call could end
  Elevated altogether. Elevated now tries that call in a separate process first, never turns the
  whole display off while the screen is mirrored, and where it can write the backlight turns that
  off instead, putting it back when the screen comes on or the mirror ends. Thanks to
  [@CeChang256](https://github.com/CeChang256)
  ([#1314](https://github.com/thtbee/nectarlink/issues/1314)).
- **The phone's screen lights up again after Turn phone screen off.** On an OPPO Find X9 Pro the
  screen stayed black when the mirror ended or you turned it back on from the PC, until you moved
  the brightness slider. The phone never saw the panel go off, so it didn't send the brightness
  again. Elevated now sends it again whenever it turns the screen back on, without touching the
  display, so the mirror keeps moving. Where the backlight still reads 0 after that, as on
  ColorOS 16, Elevated turns the display off and on once to light it. Thanks to
  [@CeChang256](https://github.com/CeChang256) for the report and the fix
  ([#1314](https://github.com/thtbee/nectarlink/issues/1314)).
- **Turn phone screen off works again when mirroring on Android 14 and older.** Since 0.1.6 it did
  nothing when the mirror came from Android's screen capture rather than Elevated's own display, as
  it does on some phones. Elevated turns off only the panel, so the picture keeps moving, and the
  screen goes dark again as it did in 0.1.5. Thanks to [@gamikcs](https://github.com/gamikcs)
  ([#1298](https://github.com/thtbee/nectarlink/issues/1298)).
- **An app window opened on a locked phone starts, or says to unlock the phone.** The phone now
  wakes first, with its own screen kept dark, when the window's display would be asleep, so the
  app can come up. Where the phone still won't start the app until it's unlocked, the window ends
  after 10 seconds saying so, instead of the PC saying only that the app didn't open
  ([#1221](https://github.com/thtbee/nectarlink/issues/1221)).
- **App windows take clicks again on a locked Xiaomi, Redmi or POCO phone.** HyperOS puts an app
  window to sleep along with the phone, so clicks and scrolls in it did nothing until the phone was
  unlocked, while typing still worked. Now a click or scroll in a window wakes the phone first, its
  screen staying dark, and the click lands. A window you only watch doesn't wake it, and phones whose
  windows keep working while they sleep aren't woken for them. Thanks to
  [@MedAICodes](https://github.com/MedAICodes) ([#528](https://github.com/thtbee/nectarlink/issues/528),
  [#801](https://github.com/thtbee/nectarlink/pull/801)).
- **The first click in an app window after a pause goes through.** With an app window open, the
  phone's screen dimmed after its timeout, and on Xiaomi's HyperOS the first click after that only
  lit it up again. Input to an app window now counts as a touch on the phone first, so the click
  lands. Thanks to [@MedAICodes](https://github.com/MedAICodes) for reporting it
  ([#528](https://github.com/thtbee/nectarlink/issues/528)).
- **An app in its own window no longer flips between portrait and landscape.** Maximizing the
  window of an app that only runs upright made the picture switch shape about four times a
  second. The phone turned the app's display to the app's shape, then read Android's old answer
  and turned it straight back. It now turns once per size, and the PC window stops following an
  app that keeps turning back. Thanks to [@Masterlovsky](https://github.com/Masterlovsky)
  ([#1040](https://github.com/thtbee/nectarlink/issues/1040)).
- **Taps from the PC reach a Xiaomi phone through Assist when Elevated can't deliver them.** On
  Xiaomi, Redmi and POCO phones without **USB debugging (Security settings)**, the phone refused
  every tap and key Elevated sent, and the mirror kept sending them there even with Assist on, so
  nothing you did on the PC reached the phone. Once the phone refuses one, the rest go through
  Assist until Elevated starts again. Thanks to whoever sent the report
  ([#1288](https://github.com/thtbee/nectarlink/issues/1288)).
- **Typing with an input method in phone windows holds up better.** When Assist can't put a word
  from your PC's input method (Chinese pinyin, say) into the phone's text box, Elevated now pastes
  it in, so it isn't lost. The word you're still spelling shows over the picture, and the keys
  that spell and pick it stay on the PC. Thanks to [@3195035550](https://github.com/3195035550)
  ([#1249](https://github.com/thtbee/nectarlink/issues/1249)).
- **Typing a password from the PC types the password.** Without `Elevated`, typing into a
  password box on a mirrored phone could put the box's dots in it instead of what you typed, so
  the sign-in failed. In a password box that already holds text you didn't type from the PC,
  select all first.
- **The buttons on the PC's screen stop covering its bottom edge on the phone.** Tapping the
  picture no longer brings them back; a small handle at the top edge does, and more phones get
  them beside the picture. The keys row in full screen is slimmer and closes with the phone's
  keyboard ([#775](https://github.com/thtbee/nectarlink/issues/775)).
- **Phone sound on this PC starts with Elevated running instead of failing.** When one try through
  Elevated came back empty, often because the last session hadn't let go of the phone's sound yet,
  the phone stopped using Elevated until it restarted, and after asking once it turned every later
  request down. The PC then blamed the phone's notifications. The phone now tries Elevated again
  before asking and no longer turns requests down after asking once, and the PC says what
  happened. Thanks to [@ewrert](https://github.com/ewrert)
  ([#1327](https://github.com/thtbee/nectarlink/issues/1327)).
- **The phone stays quiet while its sound plays on the PC, even if its volume was already at 0.**
  Turning the phone's volume up afterwards made it play aloud beside the PC, and the volume buttons
  didn't come back to the PC. Now they do, and the phone goes quiet again
  ([#1043](https://github.com/thtbee/nectarlink/issues/1043)).
- **The phone's volume buttons stay on the PC while its sound plays there.** When an app on the
  phone started or resumed playing, its volume buttons went back to the phone's own volume, with
  Elevated too. Now they come back to the PC's playback level. Thanks to
  [@liqianlong441](https://github.com/liqianlong441) ([#1043](https://github.com/thtbee/nectarlink/issues/1043)).
- **The phone's volume buttons start at the PC's Phone sound volume.** When the phone's sound
  started playing on the PC, its volume buttons showed 100%, or an old level if the slider moved
  while nothing played, until a moment later. The PC now tells the phone its level first. Thanks
  to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1002](https://github.com/thtbee/nectarlink/pull/1002)).
- **Phone as speaker plays each sound once with FxSound and other mixers.** With **Phone as
  speaker** and **Phone sound on PC** both on, a program that plays every app's sound again,
  like FxSound or Voicemeeter, made the phone get it twice. NectarLink now takes back out what
  such programs replay. An app playing to another output, a headset say, is left out of what
  the phone gets too. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#281](https://github.com/thtbee/nectarlink/issues/281), [#848](https://github.com/thtbee/nectarlink/pull/848)).
- **Phone as speaker and the phone's sound on Linux say why they can't play.** When the program
  NectarLink records or plays sound with (parec or pw-record; pacat, pw-play or aplay) ended right
  away, it was started again and again with nothing said, and the next one wasn't tried. Now the
  next one takes over. When none can record, Phone as speaker turns off and the PC says what to
  install (pulseaudio-utils or pipewire-bin), as it does when nothing can play the phone's sound,
  and the Connection Doctor checks for them. Thanks to whoever sent the report
  ([#1263](https://github.com/thtbee/nectarlink/issues/1263)).
- **Phone as microphone says why other apps can't hear it yet.** On Windows it plays into a virtual
  audio cable when there is one, and into the speakers when there isn't, where apps don't see a
  microphone. While it's live into speakers, Settings now says a cable such as VB-CABLE is what
  apps need, and the guide walks through it
  ([#1215](https://github.com/thtbee/nectarlink/issues/1215)).
- **Sharing several pictures or files to the PC sends all of them.** The share screen closed while
  the files were still opening, and Android took back NectarLink's access to the rest with it, so a
  share of three pictures could arrive as two. It now waits until they're open. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1252](https://github.com/thtbee/nectarlink/pull/1252)).
- **Sharing to NectarLink when it isn't running no longer says no PC is connected.** From the
  Share sheet, Direct Share or a map link, the share read the list of PCs before the app had
  loaded it. It now waits for the app to start first. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1332](https://github.com/thtbee/nectarlink/pull/1332)).
- **A clip that didn't reach the PC goes again, and no longer pushes Home down.** On Android, a
  clip whose send failed is sent once more by itself while the PC is connected, if it's under
  5 minutes old and nothing newer went to that PC; otherwise it's dropped, and older queued clips
  for the same PC go too. One that still fails has **Resend** and **Dismiss**. Waiting clips now
  show in a small notice above the bottom bar instead of a card in the list, so the buttons on
  Home stay where they are. Thanks to [@jed84](https://github.com/jed84) for reporting
  ([#1197](https://github.com/thtbee/nectarlink/issues/1197)).
- **What you copy on the PC reaches the phone's clipboard while it's plugged in with Elevated on.**
  The phone counted those copies as written even when Elevated hadn't put them on its clipboard,
  which happened often over USB. It now waits for Elevated to say the copy is there, and puts it
  on the clipboard itself when it isn't. Thanks to [@Masterlovsky](https://github.com/Masterlovsky)
  for narrowing it down to USB ([#1049](https://github.com/thtbee/nectarlink/issues/1049)).
- **No more duplicate entries in clipboard history.** Multi-line clips with Windows (`\r\n`) and
  Android or browser (`\n`) line endings, legacy image entries without a stored hash, and clips
  edited to match an existing clip could leave duplicates in history. They now match as one entry,
  and any duplicates already saved on disk are cleaned up when the app starts. Thanks to
  [@jed84](https://github.com/jed84) for reporting
  ([#1293](https://github.com/thtbee/nectarlink/issues/1293)).
- **Clipboard history names the right device when you have several.** A clip copied on one
  device went to each of your other devices in turn and kept only the name of the last one, and
  the Shelf showed that name on its own, so a clip copied on this PC could show a phone it never
  came from. A clip now names every device one copy went to, and the Shelf says **From** or
  **Sent to** before the name, as Home and the phone already do. Thanks to
  [@jed84](https://github.com/jed84) ([#1280](https://github.com/thtbee/nectarlink/issues/1280)).
- **Clipboard history no longer replaces your saved clips and pins after a failed read.** It tries
  the read again.
- **Pasting a copied phone photo on Linux sends far less data.** Copy on the Photos page turned a
  JPEG photo into a full-size PNG, often tens of megabytes, and some apps froze pulling it through
  the clipboard. The clipboard now also offers the original JPEG, so apps that take JPEG get the
  photo several times smaller at full quality, and apps that only take PNG still get the PNG. For
  those, **Make copied photos smaller for apps that only take PNG** in **Settings › Clipboard** (off
  by default) scales the PNG to at most 2048 px on its longest side. Thanks to
  [@UmarAlMukhtar](https://github.com/UmarAlMukhtar) for telling us and for the option
  ([#1352](https://github.com/thtbee/nectarlink/issues/1352)).
- **Many clips in a row no longer pile up work on the phone.** Each clip from the PC made the phone
  reload its whole clipboard history and timeline, and a fast run of clips started those reloads
  all at once, each with its own copy of the list. They now run one at a time, with one more at the
  end if anything changed meanwhile ([#1217](https://github.com/thtbee/nectarlink/issues/1217)).
- **A file coming in no longer gets stuck on screen with buttons that do nothing.** When the sender
  paused and then went away, or the connection dropped part way, Resume and Cancel on the receiving
  device could stop working and the transfer stayed there for good. Cancel now always clears it and
  removes what had arrived, and Resume can be tried again
  ([#1055](https://github.com/thtbee/nectarlink/issues/1055)).
- **A big file cut off partway can still be resumed after the app restarts.** At start, the app
  cleared partly received files older than an hour by the age of the transfer's folder, which
  doesn't change while a file is written. A file that took over an hour lost what had arrived,
  even if it was cut off a minute before. It now goes by when the file was last written. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1007](https://github.com/thtbee/nectarlink/pull/1007)).
- **Files over 10 GB send from the PC.** A single file bigger than 10 GB was refused with
  "Queue is full", although NectarLink reads a file sent from the PC from where it is and keeps
  no copy. Only the copies it keeps while they wait (files shared from the phone, clipboard
  images) still count toward the 10 GB.
- **The phone's folders in File Explorer no longer crowd out everything else.** When File
  Explorer or another app went through the phone's folders on the PC, or files kept changing on
  the phone, the PC asked for one folder after another without waiting. The phone worked on up to
  32 of them at once and turned away everything past that, an app window's list of apps, the call
  log and photos too. The PC now reads at most four of a phone's folders at a time, and a folder
  that keeps changing is read once more after the changes rather than once for each. The phone
  keeps room for everything else, whatever version the PC runs. Thanks to whoever sent the report
  ([#1283](https://github.com/thtbee/nectarlink/issues/1283)).
- **No more folder re-listing after reconnecting.** With many phone folders open on the PC, the
  phone reported a folder as changed whenever it stopped watching it, so the PC listed it again
  and the next folder was pushed out, over and over. Only real changes are reported now.
- **Safe saves work on the phone's storage on Linux and macOS.** Apps that save by writing a
  copy beside the file and renaming it over the file, like KeePassXC and anything using Qt's
  QSaveFile, failed there: the phone refused to rename onto a file that already existed. On
  Linux the save could also hang for seconds when the phone reported a change in that folder
  during it. The rename now replaces the file, as on a disk (a folder is never replaced), and
  a file deleted while it was still open no longer comes back when it's closed. Needs 0.1.7 on
  the phone too. Thanks to [@EMAXD178](https://github.com/EMAXD178)
  ([#948](https://github.com/thtbee/nectarlink/issues/948)).
- **Phone folders mounted on Linux keep the rest of a file you write part of.** Writing into part of
  a file on the phone no longer blanks what was around it, and removing a folder that isn't empty
  now fails, as on a disk, instead of deleting what's in it. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1138](https://github.com/thtbee/nectarlink/pull/1138),
  [#1130](https://github.com/thtbee/nectarlink/pull/1130)).
- **Moving phone files to another folder works in folders picked on the phone.** In folders shared
  through Android's folder picker, moving a file or folder into another one now moves it, instead of
  only renaming it where it was. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1131](https://github.com/thtbee/nectarlink/pull/1131)).
- **Folder sync finds a phone folder typed from the storage root.** A phone folder typed the way
  Android file managers show it, such as `/storage/emulated/0/Download` or `/sdcard/Download`, was
  looked for inside the phone's storage at `storage/emulated/0/Download`, so **Sync now** said it
  couldn't read the folder while **Files** browsed it fine. The PC now takes the storage root off,
  for new folders and for ones already set up. Thanks to [@yibanm](https://github.com/yibanm)
  ([#1166](https://github.com/thtbee/nectarlink/issues/1166)).
- **Folder sync forgets a removed folder for good.** Removing or changing a folder while it syncs
  no longer brings back its old sync history.
- **Photo backup stops downloading a photo it can't save over and over.** When an item couldn't be
  saved, the backup asked the phone for it again straight away, for as long as it kept failing,
  using data and battery with nothing to show for it. An item that fails now waits, a minute at
  first and longer each time up to six hours, while the others carry on, and after a few tries one
  notice says some items couldn't be saved. A photo whose size changed after the phone listed it
  (edited since, say) is now saved instead of counting as a failure.
- **Photos without a taken date sort by when they were saved.** Some phones store an unknown
  taken date as zero, which put those photos at January 1970 in the PC's gallery. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird).
- **Playing a video from Photos no longer shows a photo-format notice.** After a video opened in
  your video player, the viewer behind it said the photo's format can't be shown at full size.
  Thanks to [@SolomonNumb1](https://github.com/SolomonNumb1)
  ([#916](https://github.com/thtbee/nectarlink/pull/916)).
- **A click beside the photo viewer's arrows stays in the viewer.** Clicking just past the
  previous or next arrow in Photos no longer closes the photo and opens whichever album sat behind
  it, and clicks and scrolls in a chat's picture viewer stay in it too. Thanks to [@SolomonNumb1](https://github.com/SolomonNumb1)
  ([#915](https://github.com/thtbee/nectarlink/pull/915)).
- **Photos Delete resets if you don't confirm.** After clicking **Delete** (or pressing `Delete`
  in the photo viewer), the **Move to the phone's trash?** prompt now resets after 5 seconds or on
  Escape, and announces the confirmation step to screen readers
  ([#734](https://github.com/thtbee/nectarlink/issues/734)).
- **Send files on Home always opens a file picker or says why it can't.** On some Windows 11 PCs
  the click did nothing and wrote nothing to the log. When Windows' picker doesn't show, or one
  that never appeared still counts as open, the app now opens its own picker instead, says so when
  no picker opens at all, and logs every try. Thanks to [@ewrert](https://github.com/ewrert)
  ([#1328](https://github.com/thtbee/nectarlink/issues/1328)).
- **Choosing a folder for received files or recordings says why when it can't.** A pick that
  couldn't be used could leave the folder as it was without a word. The picker now opens in the
  folder used now, a place that isn't a folder on the PC (such as **Home** in Windows' picker)
  gets a message, and a recordings folder that can't take files is turned down like one for
  received files. Thanks to [@heiandbaicat](https://github.com/heiandbaicat)
  ([#1102](https://github.com/thtbee/nectarlink/issues/1102)).
- **A received file no longer lands on a broken shortcut in Downloads.** A shortcut (symlink)
  whose target was gone counted as a free name, so a file could replace it or be written where it
  pointed. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1331](https://github.com/thtbee/nectarlink/pull/1331)).
- **Received folders whose cleaned-up names match stay separate.** Two sent folders that only
  differ in characters the receiving system can't store no longer merge into one folder, at the
  top level or inside one; the later one gets a numbered name instead. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird).
- **Saving to a Windows PC's shared folders works whatever the sending app calls the upload.** An
  app talking to NectarLink directly could name an upload with characters Windows doesn't allow
  in file names, like `:` or `?`, and the save failed. NectarLink's own apps weren't affected.
  Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1006](https://github.com/thtbee/nectarlink/pull/1006)).
- **A file offer that asks to open on arrival must be one file.** The protocol allows opening on
  arrival only for a single file, not several, a folder or a recording, and the app now refuses
  any other offer that asks for it, as the protocol says. Such an offer never opened anything
  before either. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1008](https://github.com/thtbee/nectarlink/pull/1008)).
- **Deleting or renaming a link in a folder you share with the phone acts on the link.** It acted
  on what the link points to instead. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1316](https://github.com/thtbee/nectarlink/pull/1316)).
- **Revoking phone storage or away-mode file access stops running file streams.** Turning off
  storage access or remote file access now cancels active reads and writes right away instead of
  letting an already-started stream finish. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1141](https://github.com/thtbee/nectarlink/pull/1141)).
- **A huge image on the phone's clipboard, or a huge notification icon from a PC, can't run the
  phone app out of memory.** A small HEIC or WebP file can be tens of thousands of pixels across,
  and the phone read it at full size. It now reads such images at a size that fits. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1069](https://github.com/thtbee/nectarlink/pull/1069),
  [#1071](https://github.com/thtbee/nectarlink/pull/1071)).
- **Unlock with phone keeps working after NectarLink updates or restarts while the PC is
  locked.** The lock screen asked for the password first, as after a Windows restart. Now only
  a Windows restart, or signing in again, asks for your password once. The update from 0.1.6
  still asks once, because 0.1.6 doesn't know to remember it.
- **Unlock with phone no longer counts a phone that can't unlock as a refusal.** A phone with
  unlocking turned off, or one that's away from the network, used to end the try without asking
  your other phones, and five of them locked unlocking for 15 minutes. Now the lock screen goes
  on to your next phone, and only a real "no" on the phone counts.
- **Turning off Unlock with phone reaches the other device later.** Turning it off on the phone,
  or on the PC, or removing a user from it, now reaches the other one the next time they connect,
  so the lock screen stops asking a phone that can't unlock it any more.
- **Unlock PC on the phone says why it didn't work.** Tapping **Unlock PC** always said to lock
  the PC and connect to the same network, whatever stopped it. Now the phone says what it was:
  unlocking is off, the phone isn't on the PC's network, the PC isn't locked, the PC needs your
  password once since NectarLink started there, the account isn't set up for this phone, or an
  unlock is already on its way. The PC's reasons need 0.1.7 on the PC too. Thanks to
  [@Vonarian](https://github.com/Vonarian)
  ([#981](https://github.com/thtbee/nectarlink/issues/981)).
- **The unlock prompt stays up on the phone's lock screen.** When a PC asked to be unlocked while
  the phone was locked, the fingerprint prompt flashed and went away, so it only worked with the
  phone unlocked first. It now shows over the lock screen and turns the screen on. If a phone's
  lock screen still closes it, the phone asks to be unlocked and then shows the prompt again.
  Thanks to [@SKBotNL](https://github.com/SKBotNL) ([#929](https://github.com/thtbee/nectarlink/issues/929)).
- **A prompt the phone closed by itself no longer counts as a "no".** Five refusals in 15
  minutes pause Unlock with phone, and an unlock prompt the phone's lock screen or system took
  away counted as one, so a few of them could pause it while nobody said no. Now only
  **Cancel**, too many wrong fingers or no answer at all count. Over the lock screen the prompt
  also names just the PC, and the account only once the phone is unlocked. Thanks to
  [@SKBotNL](https://github.com/SKBotNL) ([#929](https://github.com/thtbee/nectarlink/issues/929)).
- **Unlock with phone accepts a Microsoft account's password.** Windows often refuses that
  password for a network logon but accepts it for an interactive one; setup now tries both before
  saying it is wrong. Thanks to [@MakeTheNewHistory](https://github.com/MakeTheNewHistory) for
  finding the cause and to [@TheFootlessBird](https://github.com/TheFootlessBird) for the fix
  ([#887](https://github.com/thtbee/nectarlink/issues/887)).
- **Unlock this PC password setup no longer submits on an empty Enter press or keeps a stale
  status.** Pressing Enter with an empty Windows password field now does nothing instead of sending
  an empty password check, and toggling Unlock off and back on after setting it up keeps its setup
  state in sync. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1119](https://github.com/thtbee/nectarlink/pull/1119)).
- **The PC's lock screen says why it can't reach NectarLink.** The unlock tile said "NectarLink
  isn't running for this account" for every problem. It now says when NectarLink is busy, runs under
  another account, or isn't the installed copy, and writes the failing step to the Application event
  log under **NectarLink Unlock**. A busy connection is tried again instead of failing at once.
  Event Viewer now shows those entries cleanly, without the "description cannot be found" text in
  front, and uninstalling removes their registration. Thanks to
  [@DDOneApps](https://github.com/DDOneApps) for the report
  ([#1357](https://github.com/thtbee/nectarlink/issues/1357)).
- **Locking the PC from the phone says when it didn't work.** The phone used to show the PC as
  locked even when Windows didn't lock it. The PC now checks that the lock screen came up, tries
  once more another way if it didn't, and tells the phone when it couldn't lock. A policy that turns
  locking off is respected and reported
  ([#1160](https://github.com/thtbee/nectarlink/issues/1160)).
- **Wake when PC is nearby after sleep on Windows.** When Windows stopped the PC's Bluetooth
  signal, after sleep or with Bluetooth turned off and on, it stayed off for up to 15 minutes, so
  the phone didn't notice the PC. It's back within a few seconds now.
- **Wake PC works on more networks, and says when it couldn't send.** Wake PC also sends the
  wake signal straight to the PC's address, so it works on routers and mesh systems that drop
  broadcasts, and sends it over the phone's Wi-Fi even when a VPN or mobile data is in charge.
  When nothing could be sent, the phone tells you instead of waiting for a PC that was never
  asked. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#928](https://github.com/thtbee/nectarlink/pull/928), [#923](https://github.com/thtbee/nectarlink/issues/923)).
- **Beside this PC works again with Elevated on.** Since 0.1.6, moving the PC's mouse over the
  edge onto a phone with Elevated running was refused ("the operation was denied"): the
  phone took the PC for another PC asking to control it, and wanted its remote input switch,
  which is for PCs. The phone goes by its mirroring switch for that PC again
  ([#895](https://github.com/thtbee/nectarlink/issues/895)).
- **The PC's mouse comes back at the edge, and keeps up on the phone beside it.** Back from the
  phone, the cursor on Windows could land in the middle of the screen instead of at the edge, at
  the height it left the phone. Going over, the phone's pointer first showed in its top corner and
  then jumped to the edge, sometimes short of it, and fast moves could leave it off from where the
  PC had it. The phone sent some moves faster than Android took them in, and Android dropped
  them. The pointer now shows right on the edge facing the PC, at the height the mouse left, no
  moves are lost on the way, and the cursor comes back where you'd expect. Thanks to the Discord
  user who recorded it.
- **The PC's mouse stays on an Android 15 phone or tablet beside it.** Android 15 speeds a mouse up
  and has no way to turn that off, so the pointer could jump to the edge and the mouse went
  straight back to the PC. The phone now evens out the speeding up itself, so the pointer moves as
  far as the PC's mouse does, and one stray jump to the edge just after coming in no longer sends
  it back. Thanks to [@BOSS791](https://github.com/BOSS791) for tracing it
  ([#1225](https://github.com/thtbee/nectarlink/issues/1225)).
- **The PC's mouse stays on a phone beside it until you bring it back.** With **Beside this PC**,
  on a phone that can't tell the PC where its pointer is (Android 13 and older), the mouse came
  back to the PC as soon as it moved a little towards the PC's side, anywhere on the phone's
  screen, so the phone's pointer kept showing and going. It now comes back at the edge facing the
  PC, or with Ctrl+Alt+Esc. While the mouse is on the phone, the PC also puts its own cursor back
  in place if something moves it, which could send the phone's pointer off to one side whichever
  way the mouse moved. Thanks to [@Marigo001](https://github.com/Marigo001)
  ([#892](https://github.com/thtbee/nectarlink/issues/892)).
- **The PC's mouse stays on a tablet until its pointer reaches the edge.** On Android 13 and
  older, Android speeds the pointer up when the mouse moves fast, and the PC's count of it fell
  behind: after a quick move onto a tablet, the mouse could come back to the PC with the pointer
  still far from the edge. The PC now allows for that and brings the mouse back only once the
  pointer is at the edge facing the PC; if it doesn't come back at once, push a little more.
  Thanks to [@Marigo001](https://github.com/Marigo001)
  ([#892](https://github.com/thtbee/nectarlink/issues/892)).
- **A laptop's touchpad scrolls the phone once the mouse is over on it.** With the PC's mouse
  on the phone beside it, a wheel scrolled the phone but two fingers on a precision touchpad
  scrolled the PC instead. Thanks to [@Masterlovsky](https://github.com/Masterlovsky)
  ([#1329](https://github.com/thtbee/nectarlink/discussions/1329)).
- **Banking apps no longer see NectarLink's accessibility helper while Assist is off.** Android
  showed every app the helper as installed even when it was turned off, and some banking apps, mBank
  among them, refuse to log in while an app from outside the Play Store has one. NectarLink now
  hides it from Android whenever Assist is off, including while Pause or **Assist only while a PC
  uses the phone** keeps it off, and lists it again just before it's needed. To turn Assist on,
  start from NectarLink: it opens Android's Accessibility settings once Android lists Assist again,
  and Assist stays listed for 2 minutes after you come back to NectarLink or leave it, as when
  allowing restricted settings on a Samsung phone. Thanks to [@jed84](https://github.com/jed84)
  ([#931](https://github.com/thtbee/nectarlink/issues/931)), and to
  [@Marigo001](https://github.com/Marigo001)
  ([#892](https://github.com/thtbee/nectarlink/issues/892)).
- **Elevated stays on the USB cable when Wi-Fi comes on.** With the phone plugged into the PC and
  Elevated started over USB, turning Wi-Fi on (on the phone or the PC) could end the helper the PC
  had started, and a phone also set up for Wireless debugging then moved there and kept starting
  over. The PC now keeps the helper running for as long as the phone is plugged in, the phone asks
  the PC before Wireless debugging whenever a cable is in, and a helper that keeps ending is
  started again less and less often instead of every two seconds. Thanks to
  [@stottelisha](https://github.com/stottelisha)
  ([#1272](https://github.com/thtbee/nectarlink/issues/1272)).
- **Elevated through Shizuku keeps running when Android closes the phone app in the background.**
  Shizuku ended the helper along with NectarLink, and the app Android started again couldn't start
  it until it was opened, since Shizuku only reaches an app that comes to the front. Shizuku now
  keeps the helper running and the app picks it back up by itself. Turning Elevated off still
  stops it, and an update replaces it. Thanks to whoever sent the report
  ([#1246](https://github.com/thtbee/nectarlink/issues/1246)).
- **Elevated through root says why it didn't start, and finds more root managers.** Magisk older
  than 26 can't give the shell user its groups, so the helper it started couldn't open its
  connection, and the phone only said root wasn't allowed. It now says to update Magisk, or to use
  Wireless debugging. NectarLink also finds `su` where a root manager put it off the usual path,
  and a warning the root manager prints no longer reads as a refusal. Thanks to
  [@maxwellhouse102](https://github.com/maxwellhouse102) for reporting it
  ([#1250](https://github.com/thtbee/nectarlink/issues/1250)).
- **Elevated starts on phones without an IPv6 loopback.** On some phones, such as a Xiaomi on
  Android 11, the helper couldn't listen on `::1` and every way of starting Elevated failed with
  "can't listen". It now falls back to `127.0.0.1`, and the app finds it there. Thanks to
  [@maxwellhouse102](https://github.com/maxwellhouse102)
  ([#1250](https://github.com/thtbee/nectarlink/issues/1250)).
- **Bluetooth links reach NectarLink on the phone.** When the PC opened a Bluetooth link, the
  phone passed it on to an address the app wasn't listening on, so the link dropped at once. It
  now goes to the right one.
- **Elevated no longer says it's running when it isn't.** Mostly after an update, Elevated could
  show as running while none of it worked, until it was turned off and on again. While it runs,
  the phone app now checks that it still answers, and when it doesn't, starts it again or shows
  Try again. Thanks to [@MedAICodes](https://github.com/MedAICodes) for reporting it
  ([#528](https://github.com/thtbee/nectarlink/issues/528)).
- **No more "Allow wireless debugging on this network?" over and over.** On a Wi-Fi network
  Android hadn't been told to always allow, Elevated kept turning Wireless debugging back on, so
  the prompt came back a few seconds after each Cancel, even with Developer options off. Elevated
  now only turns it on for networks where it has worked before, and takes Cancel or switching it
  off as a no for that network. It never turns it on while Developer options are off, and it
  starts with the connection service rather than whenever Android wakes the app
  ([#922](https://github.com/thtbee/nectarlink/discussions/922)).
- **Start Elevated over wireless `adb connect` while keeping Wi-Fi.** A paired phone connected
  over Wi-Fi whose PC also reaches it with `adb connect` (such as `adb tcpip` on a home network)
  can have its Elevated helper started through that adb connection without moving mirroring,
  audio or file transfers off NectarLink's Wi-Fi session. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#944](https://github.com/thtbee/nectarlink/pull/944), [#877](https://github.com/thtbee/nectarlink/issues/877)).
- **Unpairing a phone stops the Elevated helper the PC started on it over USB.** It kept running
  while the cable stayed in.
- **Pairing over a USB cable is hardened.** Before it pairs with a phone over the cable without
  pairing mode, the PC now checks through adb that it is talking to the phone's NectarLink. A PC
  on 0.1.6 still pairs with the new phone over USB, with the phone's pairing screen open.
- **USB only explains what it's waiting for.** With a cable plugged in, the phone points you
  to USB debugging or the PC. Connection Doctor now tells you if the PC's USB tools are missing
  or **Use USB debugging** is off, even when Wi-Fi works
  ([#1370](https://github.com/thtbee/nectarlink/issues/1370)).
- **The Connection Doctor says when reconnecting is off.** After **Disconnect** or **Stop
  reconnecting**, on the PC or on the phone, it could blame the router (AP isolation) for a phone
  that wasn't connecting. It now says which side has reconnecting off and where to turn it back on
  ([#964](https://github.com/thtbee/nectarlink/issues/964)).
- **Pause for banking apps turns everything back on when NectarLink stops.** If the pause had
  turned off Developer options, debugging or Assist, stopping the service, quitting, or going idle
  in USB only mode now turns them back on.
- **The phone's screen stays awake only as long as it should.** It could go to sleep while showing
  the PC's screen, or stay awake after you went back to Home. It now stays awake until the last
  screen that needs it closes.
- **The PC's screen on the phone keeps using the phone's video chip.** Rotating the phone or
  switching apps while watching it could leave the phone decoding in software, slower and warmer,
  for the rest of the session.
- **With "Ask before sharing my screen" on, the phone always asks.** If NectarLink was open on the
  phone when a PC asked for its screen, and Elevated had let it share without Android's own prompt,
  sharing started without asking. It now shows Allow or Cancel first. Thanks to whoever sent the
  report ([#1420](https://github.com/thtbee/nectarlink/issues/1420)).
- **With Elevated, mirroring starts without a tap on Android 13 and older too.** There Elevated
  can't capture the screen itself unless it was started with root, so every mirror waited for a tap
  on a notification, even with "Ask before sharing my screen" off. Elevated now opens Android's
  screen sharing itself, which it already lets start without Android's prompt, and the mirror
  starts on its own. While the phone is locked, the notification still waits for you. With
  NectarLink open and asking off, a mirror request no longer shows Allow or Cancel first. The
  Google Play build asks as before. Thanks to whoever sent the report
  ([#1435](https://github.com/thtbee/nectarlink/issues/1435)).
- **No camera question right after pairing.** As the phone's pairing screen closed after pairing by
  link or nearby, it showed the code scanner for a moment, and the scanner asked for the camera. The
  camera is now asked only when you scan a code.
- **Pairing on Android 17 says when local network access is off.** Without Android 17's local network
  permission no PC can be reached, and pairing only said to check both were on the same network.
  It now explains why and offers **Allow**, and a phone's report says whether it's on
  ([#1204](https://github.com/thtbee/nectarlink/issues/1204)).
- **Pause for banking apps says when it couldn't pause.** If Android refused to turn off one of
  the settings, the pause stopped there and left the rest on, yet still said it had paused. Each
  setting is now turned off on its own, so one refusal doesn't keep debugging on, and the
  settings card says when something stayed on. The card also says when **Run in the
  background** is off, which the pause needs, and what it can't switch off, such as root or apps
  from outside the Play Store. Since many banking apps check as they start, before NectarLink
  can see them, the card and the pause notification point to the app's shortcut, which pauses
  first. Thanks to [@jed84](https://github.com/jed84) ([#931](https://github.com/thtbee/nectarlink/issues/931)).
- **Pause for banking apps offers Assist only while a PC uses the phone.** The first time you add a
  banking app to Pause with `Elevated` set up, an inline card offers to turn on **Assist only while
  a PC uses the phone** (**Turn on** / **Not now**) so the accessibility helper stays off between
  sessions. It never turns itself on, asks only once per device, and can still be changed later in
  Settings. Thanks to [@jed84](https://github.com/jed84)
  ([#931](https://github.com/thtbee/nectarlink/issues/931)).
- **A click in Apps no longer opens an app's menu instead of the app.** Once Elevated stopped on
  the phone, the phone still offered to look after its apps, so **Apps** kept listing them and a
  click opened the app's menu (App info, Force stop and so on) rather than the app. The phone now
  offers that only while Elevated runs. When apps can't open in windows, **Apps** says why above
  the list, and right-click still opens the menu. Thanks to
  [@MedAICodes](https://github.com/MedAICodes) for reporting it
  ([#528](https://github.com/thtbee/nectarlink/issues/528)).
- **You see when an AI agent asks for your OK.** The notification that an agent is waiting for
  you to allow or deny something never showed on Windows or Linux, so the request could time out
  unseen. It now shows and stays on screen on Windows (with **Open** and **Dismiss** buttons) and
  Linux until you act on it, and goes away on its own once you answer or the request ends. Allowing
  and denying stay in NectarLink's confirmation window. Thanks to
  [@Masterlovsky](https://github.com/Masterlovsky) for telling us
  ([Discussion #1347](https://github.com/thtbee/nectarlink/discussions/1347)).
- **AI agents reach NectarLink when its usual port is taken.** Agent access only ever tried
  port 53321, which another app can hold and which Hyper-V, WSL or Docker can reserve on Windows.
  When it couldn't have it, agent access stayed off without a word, and `nectarlink-agent` said
  NectarLink wasn't running. It now takes another free port when 53321 is taken, and agents find
  it by themselves. When something does go wrong, `nectarlink-agent` says which it is:
  NectarLink isn't running, agent access is off, or agent access couldn't start, with the reason.
  Thanks to [@bhabani-rath](https://github.com/bhabani-rath)
  ([#1277](https://github.com/thtbee/nectarlink/issues/1277)).
- **An AI agent started before NectarLink finds it once NectarLink opens.** `nectarlink-agent mcp`
  looked for NectarLink only when the agent started, so one started before NectarLink, or before
  agent access was on, kept saying so until the agent was restarted, and one started before
  NectarLink moved to another port kept calling the old one. It now looks again for every call,
  and `nectarlink-agent events` does after a dropped connection.
- **AI agents see your phones' notification history.** They read the history this PC keeps, only
  for the devices they may use and whose notifications they may see, and without apps you set to
  Hidden, which also stay out of the events they wait for. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1318](https://github.com/thtbee/nectarlink/pull/1318)).
- **Agents no longer see or act on chats and notifications from apps set to Hidden.** Reading chats,
  replying, and dismissing or acting on notifications all skipped the Hidden rule, and events still
  passed those apps along. Chats also follow the phone's notifications toggle now, as they do in the
  app. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1330](https://github.com/thtbee/nectarlink/pull/1330),
  [#1214](https://github.com/thtbee/nectarlink/pull/1214)).
- **AI agents don't see one-time codes written with a dash, on their own, or several in one message.**
  Codes like 482-913, a copied code on its own, a second code in the same message and codes in long
  text are hidden from agents now, while balances, dates, prices and phone or order numbers beside
  them stay. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1210](https://github.com/thtbee/nectarlink/pull/1210)).
- **AI agents limited to some devices stay within them.** The device list, transfers, Timeline
  search, clipboard history and the events agents wait for now keep to the devices an agent may use
  and to what each allows: transfers only with **Files** on, clips only with clipboard sharing on,
  and chat notes in Timeline search only when the agent may read messages. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1212](https://github.com/thtbee/nectarlink/pull/1212),
  [#1148](https://github.com/thtbee/nectarlink/pull/1148)).
- **What you change for an AI agent while it waits for your OK counts.** Pausing it, giving it a
  new key, taking a permission away or turning on read-only while its approval window is open
  now stops the action, even if you then approve it. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird).
- **An AI agent can't use your approval after its two minutes are up.** An approval the agent
  never came back for stayed usable, so it could run the action hours after you said yes. Now it
  ends with the approval window. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1004](https://github.com/thtbee/nectarlink/pull/1004)).
- **The local API sends only to the phone it's asked to.** A `device` that matched no paired
  phone used to go to the first online one instead. Now nothing is sent, the PC's clipboard is
  left alone, and the answer says the phone isn't there. Ringing and the camera say so too when
  no phone is paired, and the camera opens on the phone named rather than the first one online.
  Thanks to [@vladikchi](https://github.com/vladikchi)
  ([D511](https://github.com/thtbee/nectarlink/discussions/511)).
- **Turning Media off ends a Play on phone offer.** A PC could keep an offer it was given before
  Media was turned off for it. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#1211](https://github.com/thtbee/nectarlink/pull/1211)).
- **Proximity notices when the last Bluetooth reading goes stale.** A phone already away now
  shows "not heard" (or "can't tell" when the PC can't send its beacon) once its last weak
  reading is too old, instead of keeping the old reason. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird).
- **Opening or saving a file on the phone from the PC asks "Allow once?" when the phone can't tell
  if it's near.** With **Mirroring and control only while I'm near** on, only browsing a folder
  asked; opening a file on the phone's drive on the PC, a synced folder or a save to the phone was
  refused. Now they ask too. The phone shows one question for that PC at a time, and after **Not
  now** it asks that PC nothing for two minutes. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1003](https://github.com/thtbee/nectarlink/pull/1003)).
- **Clipboard sync stays paused for a phone that's away.** It started again after the app fell
  behind and caught up. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1322](https://github.com/thtbee/nectarlink/pull/1322)).
- **Connected devices come first among the cards on the phone's Home.** With two or more paired
  devices, the cards you swipe through now start with the connected ones, the one connected
  longest first, then the rest as before. The card you're looking at stays in view when another
  device connects or disconnects. Thanks to [@kedar284](https://github.com/kedar284)
  ([#651](https://github.com/thtbee/nectarlink/issues/651)).
- **Folding a section on the phone's Home closes in one move.** Folding Sound and media, System
  or another section of a PC's card closed the gap below it with a second jump after the fold
  ([#952](https://github.com/thtbee/nectarlink/issues/952)).
- **The Home title on the phone is never cut short.** When the title and its buttons don't fit,
  as with Polish, **Guide**, **What's new**, **Pair another PC** and then **Edit** move into a
  **More options** menu until it fits. Thanks to [@jed84](https://github.com/jed84)
  ([#1173](https://github.com/thtbee/nectarlink/issues/1173)).
- **Stop looking after says what Never means.** The choice is now **Never stop**, after **4
  hours**, and the description says the phone then keeps looking. Thanks to
  [@jed84](https://github.com/jed84) ([#1176](https://github.com/thtbee/nectarlink/issues/1176)).
- **Steps for keeping NectarLink running on Infinix, Tecno and itel phones.** These phones freeze
  apps a few seconds after you leave them, which drops the PC, and NectarLink had no advice for
  them. Its power settings and Home now show what to turn on there, starting with a NectarLink
  widget on the Home screen, which XOS leaves running, and the button opens Phone Master's
  auto-start list when the phone has it. Thanks to [@Pejoll](https://github.com/Pejoll)
  ([#1317](https://github.com/thtbee/nectarlink/issues/1317)).
- **Battery settings on the phone opens a screen that works.** Tapping **Battery settings** now
  tries each phone maker's battery screen in turn and moves on to the next, or to App info, when one
  can't be opened, instead of skipping screens that work or doing nothing. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1121](https://github.com/thtbee/nectarlink/pull/1121)).
- **Every app on the phone has its icon in the PC's list of phone apps.** On a phone with a few
  hundred apps, the ones at the end of the list (all the apps with Chinese names, for one) came
  without an icon, since all the icons together went over what one answer holds. The phone now
  draws the biggest icons a little smaller so they all fit, draws an icon too detailed for 48
  pixels smaller still instead of leaving it out, and shows Android's standard app icon for one
  it can't draw at all ([#1223](https://github.com/thtbee/nectarlink/issues/1223)).
- **HarmonyOS phones say why the PC can't control them.** On HarmonyOS 5 and later the mirror
  window now says HarmonyOS doesn't let NectarLink control the phone, instead of asking you to
  turn on **Control from your PC**. The phone's Settings say the same, and problem reports note
  which HarmonyOS the phone runs. Thanks to [@g1331](https://github.com/g1331) for the report
  ([#541](https://github.com/thtbee/nectarlink/issues/541)).
- **Screen sharing and other Android prompts no longer leave a blank card in Recents.** The phone's
  small screens for allowing screen sharing, starting the microphone or a PC's request, opening an
  app with Pause for banking apps, pairing codes, the widget menu, ringing and the unlock prompt now
  stay out of Recents and leave nothing behind when they close. Thanks to
  [@HenryTaoTao](https://github.com/HenryTaoTao) for reporting
  ([#1170](https://github.com/thtbee/nectarlink/issues/1170)).
- **Tapping Send clipboard on Android no longer flashes or leaves a blank card in Recents.** Home
  now sends the clipboard without opening another screen, and sending from the Quick Settings tile,
  a notification or a widget leaves nothing in Recents. Thanks to
  [@HenryTaoTao](https://github.com/HenryTaoTao) for reporting
  ([#1146](https://github.com/thtbee/nectarlink/issues/1146)).
- **The Send clipboard tile opens NectarLink on a long press and says when no PC is connected.**
  Long-pressing it in Quick Settings opens the app, and it reads **Not connected** under its name
  while no PC is (Android 10+). Thanks to [@m-uvex](https://github.com/m-uvex)
  ([#1194](https://github.com/thtbee/nectarlink/pull/1194)).
- **Sharing to the PC asks in the phone's own style.** Sharing text or a link to the PC, or
  checking a Linux unlock key, showed a dialog in Android's oldest look. It follows the phone's
  current style now, light or dark with the phone
  ([#957](https://github.com/thtbee/nectarlink/issues/957)).
- **Contacts show all their numbers.** The phone sent at most 8 numbers per contact; it now sends
  up to 16, as many as the PC takes. Thanks to [@TheFootlessBird](https://github.com/TheFootlessBird).
- **A file or picture waiting to send over Bluetooth no longer reads as if the phone were
  away.** Bluetooth carries only light messages, so Home now says it waits for Wi-Fi or a cable
  instead of "Waiting for" the connected phone.
- **Notify phone in the mirror window now shows up on the phone.** It posts a notification that
  opens NectarLink's power settings, where you turn on control from your PC, at most once every 30
  seconds however often you click. The hint in the mirror window also stays up longer and wraps onto
  more lines instead of being cut off in a narrow window. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1312](https://github.com/thtbee/nectarlink/issues/1312)).
- **Large requests for messages, contacts, call history and backups no longer pile up on the
  phone.**
- **Switching pages on the PC is quicker and smoother.** A page you've opened stays ready while
  the window is open, so going back to it is instant and it keeps your place. The switch fades
  from one page to the next instead of popping in, and Settings and Home get ready in the
  background once the window is open. Closing the window to the tray still lets them go, so
  NectarLink uses no more memory in the tray.
- **Settings opens without a pause.** Opening it built all 22 sections, and every sheet in them,
  before it showed anything. It now builds the section you open and fills in the others in the
  background, a little each frame. Search and links to a setting still find everything, and each
  sheet is built the first time it opens.
- **Smoother wheel and touchpad scrolling on the PC.** A notch of the mouse wheel now scrolls as far
  as Windows' **Lines to scroll at a time** setting says (three lines by default, about what a
  browser scrolls), settles sooner, and glides on whole pixels so text stays sharp as it moves. A
  fast spin no longer races far past where you stopped, and a glide that reaches the end of a list
  finishes smoothly instead of snapping there. A precision touchpad moves the view once a frame, so
  it no longer stutters. The wheel now glides all of a Messages conversation and a Chat, where parts
  of them scrolled in steps. Contacts in Calls, archived conversations, the clipboard history, the
  features guide, the setup walkthrough, the apps sheet and the Wi-Fi network and log sheets in
  Settings get a scrollbar and the same scrolling. Once a smaller scroll area under the pointer,
  like a prompt box, the Now playing list or a list in a sheet, reaches its end, the wheel goes on
  scrolling the page around it.
- **Switches on the PC move the moment you click them.** A switch now slides over on the click, a
  key or a drag, and stays there while the change is saved or the phone answers, instead of waiting
  and then jumping. A device's switches in Settings no longer flash or lose the keyboard focus as
  they change, and neither do the folder sync, automation and relay switches. If a change doesn't go
  through, the switch slides back and says why. With reduced motion on, it moves at once and only
  its color fades. Home's phone toggles fade between on and off too. A click anywhere on an Island
  trigger chip turns it on or off once.
- **A setting saved on the PC no longer undoes another one saved at the same moment.** Keeping a
  phone's screen off, the call microphone, Play on phone, the webcam and microphone choices and a
  few others now take their turn with every other settings change.
- **A click in a window over the PC's Home stays in that window.** In **Choose what it shows…**
  for a Home card, and the other windows that open over a page, a click on a check box, the window
  or the dimmed area around it also reached the Home button underneath, which did its own thing.
  Now only the window gets the click. The command palette and the device menu keep their clicks,
  and the scrolling over them, to themselves too. Thanks to whoever sent the report
  ([#1309](https://github.com/thtbee/nectarlink/issues/1309)), and to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1319](https://github.com/thtbee/nectarlink/pull/1319)).
- **Clicks at the top of a sheet or the device menu stay in it on Windows.** In a short window, a
  tall sheet or the device menu reaches up into the top bar, and a click on its top rows moved the
  window instead of picking what was there.
- **The top of the PC window has proper breathing room.** The logo tile, page title, top bar buttons,
  side rail and page content sit a little lower so the logo no longer crowds the top edge of the
  window, and the rail tightens cleanly in short windows so Settings stays clear of the pair button.
- **More room in the sidebar.** The sidebar is a little wider, so labels such as Notifications
  no longer sit against the window's edge, and its pages spread out when the window is tall
  enough. Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#912](https://github.com/thtbee/nectarlink/issues/912),
  [#973](https://github.com/thtbee/nectarlink/pull/973)).
- **Dialog buttons no longer clip their glow or shadow at the sheet edge.** Primary buttons along
  the right or bottom edge of a modal sheet (such as **Allow** on the PC control prompt) had their
  Hive halo, Graphite shadow, and focus ring cut flat by the sheet's scroll area. Modal sheets now
  keep breathing room inside the clip while keeping the same card padding. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1115](https://github.com/thtbee/nectarlink/pull/1115)).
- **Settings' Color row fits every phone.** With several phones, or a long phone name, their
  color pills ran past the edge of Appearance. They now wrap onto more lines, and a very long name
  ends in "…". Thanks to [@jed84](https://github.com/jed84) for reporting it
  ([#1065](https://github.com/thtbee/nectarlink/issues/1065)).
- **Progress rings on the PC turn again.** A progress ring, like the one on **Test the connection**,
  now turns by itself instead of waiting for something else on screen to change. Thanks to
  [@Del235](https://github.com/Del235) for reporting
  ([#1182](https://github.com/thtbee/nectarlink/issues/1182)).
- **Fluent rail badges, icons and default text rendering.** On the sidebar in Fluent (and Glass),
  notification count badges no longer draw an opaque cutout ring that stood out against the hover
  highlight and translucent backdrop. Switching to Fluent keeps sidebar icons at the same size as
  the other themes instead of shrinking them, and **Text › Automatic** now uses **Sharp** in
  Fluent on Windows below 150% scale while keeping **Smooth** on the other themes. Thanks to
  [@Deliond](https://github.com/Deliond)
  ([#1155](https://github.com/thtbee/nectarlink/issues/1155)).
- **Chinese and Japanese text looks clean at 150% scale and above on Windows.** With **Text** on
  Automatic, Chinese and Japanese always used Windows' own renderer, which at 150% drew characters
  rough, with coloured edges, most visibly on dark themes. From 150% Automatic now uses Smooth.
  Below it, it still uses Sharp, which keeps small characters crisp. Thanks to
  [@yibanm](https://github.com/yibanm) ([#1163](https://github.com/thtbee/nectarlink/issues/1163)).
- **Phone apps in name order for Chinese too.** Apps with Chinese names are sorted by their
  pinyin among the others, the way the phone's launcher lists them, instead of after all the
  Latin names in no clear order ([#857](https://github.com/thtbee/nectarlink/issues/857)).
- **Typing Chinese into a search box.** The grey hint no longer sits on top of what the input
  method is composing, in every search and text box, and full-width letters match
  ([#857](https://github.com/thtbee/nectarlink/issues/857)).
- **Chinese and Japanese text.** On Linux and macOS, characters take the right regional forms
  for the app's language, from the system's Chinese or Japanese font. Headings and labels in
  Chinese, Japanese or Korean are no longer squeezed together or spread apart by Latin
  letter spacing ([#857](https://github.com/thtbee/nectarlink/issues/857)).
- **More of the PC app in your language.** The Command Palette's labels and page commands, the
  taskbar Jump List, the mirror window's notices, some Messages and Calls errors, the installer's
  steps, Continuity Camera's messages, transfer labels, queue errors, Deck messages and a few others
  were still in English ([#803](https://github.com/thtbee/nectarlink/issues/803),
  [#856](https://github.com/thtbee/nectarlink/issues/856)).
- **Better keyboard navigation and screen-reader labels on desktop.** Added screen-reader labels and
  actions to Nectar Island's call and media buttons, the phone nickname and Local API port fields,
  and the Now Playing source dots (which now also work from the keyboard). Pressing `Tab` or
  `Shift+Tab` in the Camera window wakes and focuses its auto-hiding toolbar, custom buttons and
  tabs in the Features Guide are keyboard-focusable and operable, and app icons in the excluded
  clipboard apps dialog load asynchronously.
- **Tab and Shift+Tab stay in the open dialog.** Closing it returns focus to the control you used to
  open it.
- **Home loads cards only for the selected device,** and Notifications filters by phone and search
  before drawing the list.
- **Deck keeps the tile you're dragging in place** when the volume or playback state changes.
- **Continuity Camera keeps your photo, crop and scan settings** when you turn the phone.
- **On Linux, screenshot and remote control prompts time out,** and large album covers and slow
  video thumbnails no longer hold up other previews.
- **The Paired banner in PC setup follows your theme** instead of always turning green.
- **The phone picture on Home draws a round front camera on more phones.** Some phones report
  their camera hole as a plain box, and the picture drew that box as a tall rectangle. It now
  draws the round camera in the middle of it
  ([#1273](https://github.com/thtbee/nectarlink/issues/1273)).
- **The phone picture on Home lines its status icons up with the camera.** The signal and Wi-Fi
  icons followed the box Android reports around the camera rather than the camera drawn from its
  real shape, and never went above a fixed line, so with a camera close to the top of the screen
  they sat below it. They now sit on the camera's centre line, a little smaller when the camera is
  very close to the top. Thanks to whoever sent the report
  ([#1273](https://github.com/thtbee/nectarlink/issues/1273)).
- **The phone picture on the PC's Home stays the same size for wide screens, so the name stays
  readable.** An unfolded foldable or a landscape tablet drew a picture so wide that it squeezed
  the name and details beside it. Thanks to [@jed84](https://github.com/jed84)
  ([#917](https://github.com/thtbee/nectarlink/issues/917)).
- **The phone picture on Home follows the PC's theme, and Monochrome on Android sends grey instead
  of amber.** Picking Monochrome, or any other color preset, on the PC now colors the phone picture
  on Home to match the PC's theme instead of the phone's accent, and on Android, Monochrome with
  Wallpaper colors off now sends the PC its grey instead of falling back to honey amber.
- **Windows 11 backdrops in Fluent, Glass, Graphite and Bloom, plus Glass with AMOLED.** Turning on
  AMOLED with the Monochrome seed no longer leaks into Fluent or turns off Fluent's **Mica**, **Mica
  Alt** and **Acrylic** backdrops, and Fluent's page area no longer draws an extra tinted layer over
  its backdrop. **Glass** always keeps its translucent Desktop Acrylic backdrop, also when AMOLED
  mode deepens its dark tint, so the **Mica backdrop** switch is hidden while Glass is the theme.
  **Graphite** and **Bloom** let Mica show more clearly across both the title bar and content area
  while dimming the switch when pure-black AMOLED overrides it.
- **Shortcuts can use punctuation keys.** Settings ignored a punctuation key when you pressed it for
  a shortcut, and the PC couldn't have taken it anyway, so `` Ctrl+` `` couldn't open the Shelf. The
  Shelf, Command palette, Take photo, Scan document and Type latest code shortcuts now take
  `` ` ``, `-`, `=`, `[`, `]`, `\`, `;`, `'`, `,`, `.` and `/`, on Windows and on Linux. Thanks to
  [@jed84](https://github.com/jed84)
  ([#1281](https://github.com/thtbee/nectarlink/issues/1281)).
- **Qt's own file picker opens on Windows 11.** When Windows' file picker can't be used, the app
  draws Qt's instead, and on Windows 11 that one couldn't load: its look needed files the
  installer leaves out. It now uses one the app ships.
- **Typing in Chinese, Japanese or Korean works in the Linux downloads.** The .deb, .rpm,
  AppImage and tarball carry their own Qt, which was missing its input method plugins, so IBus
  and Fcitx 5 couldn't reach the app, and on X11 dead keys and the Compose key didn't work
  either. They're in now, and the app reaches Fcitx 5 the way IBus apps do.
- **Closing the window on a Linux desktop without a tray quits NectarLink.** On desktops that show
  notifications but have no tray, closing the window used to leave NectarLink running with no
  icon to bring it back ([#814](https://github.com/thtbee/nectarlink/issues/814)).
- **`install.sh --uninstall` asks for your password up front.** Removing a package asked for the
  sudo or doas password in the middle of a step, where the question could get lost and parts
  could stay behind. It now asks
  once at the start, and only when something outside your home folder is there to remove: a copy
  in your home folder comes off without it. `--version` takes only a release number, and on
  openSUSE, zypper skips the signature check for the NectarLink package alone, not for the
  packages it brings in with it.
- **The main window moves by its title bar again on Linux.** Since 0.1.6, dragging the top bar
  didn't move the window, and its top edge didn't resize it, on Wayland desktops such as GNOME (and
  on X11 too). Holding Super and dragging still worked. Thanks to
  [@doodoobug-dot](https://github.com/doodoobug-dot)
  ([#757](https://github.com/thtbee/nectarlink/issues/757)) and
  [@canersin](https://github.com/canersin)
  ([#1094](https://github.com/thtbee/nectarlink/issues/1094)), and to whoever sent the report on
  Ubuntu 24.04 ([#1263](https://github.com/thtbee/nectarlink/issues/1263)).
- **The laser pointer no longer opens a stray window on Linux with Wayland.** Wayland doesn't let
  an app put a window at a given spot, so the dot opened wherever the desktop placed it (tiled, on
  Hyprland) and never followed the phone. It stays off on Wayland for now; starting NectarLink with
  `QT_QPA_PLATFORM=xcb` shows it. Thanks to [@fadlullah07](https://github.com/fadlullah07) for
  working out why and confirming the workaround
  ([#1051](https://github.com/thtbee/nectarlink/issues/1051)).
- **The floating Nectar Island on a Mac stays out of the menu bar.** With **Island style** on
  **Floating**, the pill sits under the menu bar and the camera housing, even with the menu bar set
  to hide, and never over a menu. With **Alerts** on, a new phone notification shows in the pill or
  as a banner, not both. **This PC's players too** is gone from the Mac's Settings, where it did
  nothing.
- **Finding settings.** The guides and phone prompts now point to the sections where the
  switches live. The desk clock directions take you to the phone instead of the PC's Deck.
- **Mac controls.** Deck shows which actions you can test locally. Settings no longer offers
  global shortcuts, phone control of the Mac or pausing Mac players when a call comes in.
- **An older PC app keeps Deck pages, tiles and notification rules it doesn't recognize.** Those
  tiles stay inactive. Apps with an unknown rule use **Quiet** so you can still see their
  notifications in the feed.
- **On Windows, Send with NectarLink handles selections too long for the command line.** The sign-in
  screen skips accounts it can't read and keeps looking for yours.
- **Uninstalling on Windows removes shared registrations without clearing other users' data.**
- **Setup says why it can't update or remove NectarLink in a custom folder.** On Windows, when
  something in a custom installation folder stops an update or uninstall, setup now says so
  instead of waiting and failing without a reason. A chosen folder now stays locked after setup
  registers the Share package, and updates in a folder an older version left open now go through.
- **The webcam says when a restart is needed after an update.** On Windows, if other apps show a
  still picture after NectarLink updates, the webcam settings suggest restarting the PC.
- **Switching back to Stable clears the Nightly offer.** On the PC, a Nightly update that was
  waiting no longer installs after you switch to Stable.
- **Linux installs from AUR and other package managers no longer try to self-update with a
  tarball.** Copies owned by `pacman`, Flatpak, Nix, or other distro packages under `/usr` now
  leave updates to your package manager instead of unpacking a second copy into `/opt/nectarlink`
  and reporting a failed update ([#1094](https://github.com/thtbee/nectarlink/issues/1094)).
- **More reliable Phone as speaker, Local API, notification history, and presentation laser on desktop.**
  Phone as speaker now switches over to a phone that connects after capture starts and no longer
  stays stuck off if its capture thread fails to start or exits unexpectedly. Rapidly toggling or
  changing the Local automation API port no longer lets an earlier start finish out of order,
  delayed notification-history saves can no longer overwrite a cleared history file, and the
  presentation laser clears right away when its phone goes offline without disturbing another
  presenter (and no longer wakes media or agent refreshes while moving). Mirror refreshes also skip
  rebuilding unchanged phone app lists.
- **Linux and macOS reliability fixes.** On Linux, clipboard sync on Wayland recovers when the
  desktop's clipboard connection drops, the clipboard and the updater no longer leave helper
  programs stuck when they fail or take too long, the virtual camera skips copying frames that
  didn't change, typing through X11 lets go of the display when its input extension is missing, and
  a Bluetooth link that fails to start stops waiting at once. On macOS, helper programs are cleaned
  up without holding up the window, and a rare race at first launch fails instead of saving data
  with a Keychain key that was never stored.
- **Steadier syncing, safer backups, and a PowerToys clipboard fix.** A request the other device
  can't read now gets an answer at once instead of leaving the sender waiting, copied pictures that
  don't arrive time out, the send queue no longer sends an item again when saving that it went
  fails, removing a device paired twice is undone if it fails, and a texts and calls backup checks
  its format before writing and is set up in one step. Saving phone files through AI agent actions,
  big folder lists, and clipboard and notification sync use less memory, and the artwork kept for
  each player has a limit. The PowerToys Run extension no longer empties the clipboard when it can't
  read from the local API.
- **Chat image thumbnails on Android 8 and 9, and smoother phone playback, webcam and QR scanning.**
  Chat pictures show thumbnails on Android 8 and 9 instead of failing a size check. Opening the
  phone app no longer tries 4K webcam encoders while the screen waits, zooming the webcam no longer
  rebuilds its notification and preview frame on every step, and the webcam cleans up its video
  drawing properly. Play on phone lets go of its video at once when the phone turns, Voice Recorder
  gets playback ready in the background and lets go of the player on errors, the mirror's sound
  capture stops promptly while it retries, and the phone stops watching storage folders when no PC
  is connected. Pause for banking apps loads the chosen apps' icons in the background, and the QR
  scanner reuses its picture memory while it scans.
- **Brazilian Portuguese is picked on every Brazilian Portuguese phone.** A phone set to Portuguese
  (Brazil) with its own calendar or number style now gets it too, and switching languages can no
  longer make the phone app delete its newest crash records first.
- **Tighter media and SMS validation.** Photos, photo thumbnails and notification pictures check
  JPEG pixel dimensions before decoding, Android downsamples large contact and caller photos before
  allocating a bitmap, and SMS recipients reject control characters. Thanks to
  [@TheFootlessBird](https://github.com/TheFootlessBird)
  ([#1133](https://github.com/thtbee/nectarlink/pull/1133),
  [#1137](https://github.com/thtbee/nectarlink/pull/1137),
  [#1128](https://github.com/thtbee/nectarlink/pull/1128)).
- **File links with a user number in front can't get past the phone's blocked list.** A link such as
  `0@sms` or `0@app.nectarlink.files` is now checked like the plain one before it's shared, copied
  or shown from a notification, and a blocked link on the clipboard is no longer sent on as text.
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1149](https://github.com/thtbee/nectarlink/pull/1149)).
- **The Linux and Mac downloads carry their licenses.** The .deb, .rpm, AppImage, tarball and Mac
  app now include NectarLink's license and the notices for everything they bundle (Qt, ICU, the
  Rust libraries, fonts and icons), as the Windows app always has.
- **The notices list the code inside Qt.** On every desktop app, the third-party notices now
  also name the libraries Qt itself is built with, such as libjpeg-turbo, libpng, HarfBuzz,
  FreeType, PCRE2 and zlib, with their copyright lines and licenses, taken from Qt's own list of
  what it contains.
- **The app shows only replies from the NectarLink team and from people who sent reports.** A
  report's conversation in the app, and its notification, also showed comments anyone on GitHub left
  on the issue. Someone used that to post a harmful command on reports. Other people's comments now
  stay on GitHub, behind the issue's link.
- **Update checks on Android can be turned off.** The GitHub build of the phone app checked for
  updates on its own with no way to stop it, though the privacy page said there was one. Settings ›
  Help and about now has **Check for updates automatically**, on by default. With it off, the phone
  only checks when you tap **Check for updates**, and doesn't install updates by itself.
- **The crash card says what a crash report holds.** It said the report had nothing personal in
  it, but a report also lists your devices' versions, systems and models, their checks and how
  features have been doing, and it becomes a public issue on GitHub. The card on the phone and the
  PC now says so.
- **Each paired device gets its own install ID, and only once pairing is confirmed.** The ID that
  lets a reinstalled phone or PC replace its old entry was the same for every device it paired
  with and went out before the code was confirmed. Now each device sees a different one, sent
  only after the pairing is approved. Pairing a reinstalled device with one on 0.1.6 or older
  can leave its old entry behind once, to remove by hand.
- **Detailed log notes tray clicks and this PC's media commands.** With **Detailed log** on, the
  log says which tray icon was clicked, how, and what it did, and how each media command and Open
  the player's app went for players on this PC, without titles, artists, window names or app IDs
  (a player shows as a short code).
- **A PC crash outside NectarLink's Rust code says where it happened.** Reports of those crashes
  named only the module, always at offset 0, because the offset was read from the wrong field of
  Windows' crash record. They now carry the real offset, and the app notes as it crashes which
  thread it was on, the last calls that led there (as module and offset) and, for a bad memory
  access, what it touched, so the build's symbols can name the code. Thanks to whoever sent the
  report ([#1099](https://github.com/thtbee/nectarlink/issues/1099)).
- **Crash reports from the phone say how its memory looked when it ran out.** When the app ran
  out of memory, the report said only that, so there was nothing to go on. It now notes how much
  memory the app had and used and how many threads and system connections it held, and, when it
  ran out while doing something for the PC, what that was
  ([#1054](https://github.com/thtbee/nectarlink/issues/1054)).
- **A crash report says which part of the PC app crashed when Qt called into it.** Those reports
  only said "panic in ffi function" and hid the rest, which is the name of the function in
  NectarLink's code. They keep that name now. Thanks to whoever sent the report
  ([#851](https://github.com/thtbee/nectarlink/issues/851)).
- **A report of the phone app not responding says where it hung.** It said "not responding" and
  nothing else. It now names the place in NectarLink's code the phone app was stuck in, and what
  Android was waiting for (a tap, a broadcast, a service). Thanks to whoever sent the report
  ([#946](https://github.com/thtbee/nectarlink/issues/946)).
- **Windows' errors from setting up the Share menu read correctly in the PC's log.** On Windows in
  another language, Russian for one, they came out garbled
  ([#1001](https://github.com/thtbee/nectarlink/issues/1001)).
- **`nectarlink-desktop --linux-unlock-enroll` says why it was refused.** It printed "the operation
  was denied" whether the switch was off on the PC or on the phone, or the two weren't on a direct
  connection. It now says which, and what to turn on. Thanks to
  [@lukee12zakk](https://github.com/lukee12zakk) ([#808](https://github.com/thtbee/nectarlink/issues/808)).
- **File names in file links stay out of the log and problem reports.** Folder and file names
  inside a `file://` link got past the log's path hiding. Thanks to
  [@nmnhut0208](https://github.com/nmnhut0208)
  ([#1321](https://github.com/thtbee/nectarlink/pull/1321)).
- **A damaged crash record can't hang or crash the phone app.** Reading a broken record of a native
  crash could loop forever, or fail while naming the code that crashed. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#1150](https://github.com/thtbee/nectarlink/pull/1150)).
- **Nix flake builds and runtime audio tools on recent `nixos-unstable`.** `flake.nix` now includes
  `aws-lc` and `sqlite` for system-library builds and wraps the desktop app with `pulseaudio` in
  `PATH` so `pactl` is available on PipeWire NixOS systems. Thanks to
  [@Konakonai](https://github.com/Konakonai)
  ([#1181](https://github.com/thtbee/nectarlink/pull/1181)).
- **Lower idle CPU and power use on Linux from the virtual camera and Deck.** The virtual camera
  stops writing its placeholder picture while no app has it open, and the Deck refreshes only when
  playback on the PC starts, pauses or stops, not on every track or position update. Thanks to
  [@Konakonai](https://github.com/Konakonai)
  ([#1171](https://github.com/thtbee/nectarlink/pull/1171)).
- **macOS mirror log tells the truth about hardware decoding, and big phone screens convert on
  several cores.** The log said `gpu=false` on every Mac because it was written before VideoToolbox
  had started; it now records the hardware state when the decoder actually starts. Phone-sized
  frames such as 864x1920 are now turned into the window's picture on several cores instead of one,
  which leaves more of each frame's time for decoding at 60 fps. Thanks to
  [@romzip](https://github.com/romzip) ([#1156](https://github.com/thtbee/nectarlink/issues/1156)).
- **Unplugging the USB cable or losing the Bluetooth link no longer leaves the phone shown as
  connected over Wi-Fi for a few seconds.** The connection that ran over the cable or link now
  closes straight away, and the app reconnects over whatever else reaches the phone.
- **A phone that moves between Wi-Fi and its USB tethering is shown on the right one.** The
  device page kept the old way of connecting when the round trip stayed about the same.
- **The PC's sound no longer fills a Bluetooth link.** With the phone reached only over Bluetooth,
  the PC kept sending its sound there, which the phone drops, and messages that do go over the
  link waited behind it.
- **A phone file an agent copies to the PC no longer leaves a hidden part file behind when the
  copy takes too long.** The `storage.save` action now removes it however the copy ends.
- **A photo fetched from the phone always shows as a photo in the Timeline.** One that arrived
  very quickly could be listed as a file.
- **Plugging in the USB cable while the phone is connected over Bluetooth moves the connection to
  the cable straight away.** The connection stayed on the closed Bluetooth link for several seconds
  while the phone was shown as connected over USB, and anything started then failed.
- **Listing a Windows PC's windows and screens to share no longer holds up the connection.** While
  the PC took their previews, up to two seconds, it read nothing else from the phone, and a network
  change then could close a working connection.
- **Phone storage on Android 10 asks for a folder instead of a dead end.** Android 10 has no
  all-files access to grant, so the button opened App info with nothing to turn on. It now opens
  Android's folder picker, as the Google Play build already did.
- **A mirror request from the PC opens on the phone when NectarLink is open, even with its
  notifications off.** It used to wait for a notification the phone wasn't allowed to show.
- **Replying to a problem report from its notification no longer freezes on a slow network.** The
  reply keeps sending after the notification lets go.

## 0.1.6 (2026-12-02)

Your devices can now chat with each other, two PCs can pair and share one mouse and keyboard, and
the phone's fingerprint can unlock a Windows or Linux PC. The Mac app comes as a DMG for Apple
silicon Macs, mirrors the phone, plays its sound, lets you talk on a phone call through the Mac and
adds the Mac's Contacts to the phone's. Mirroring gets fullscreen, new toolbar layouts and quality
and frame rate choices, uses much less CPU on Windows, and app windows keep running while the phone
sleeps. Calls can move to the PC's speakers and microphone (with a test for the sound), Messages on
the PC can delete, mark unread and select, and notifications get a page of their own. The phone gets
a Now playing card and new widgets, and Report a problem, AI agents and Bluetooth when there's no
network arrive. NectarLink now also speaks Spanish, Russian, Japanese, Polish, Vietnamese, Ukrainian,
Brazilian Portuguese and Indonesian.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.6-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-x64-setup.exe) | Windows | Windows 10 (2004+) or 11, 64-bit Intel or AMD (Phone as webcam needs Windows 11) |
| [Nectarlink-0.1.6-arm64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-arm64-setup.exe) | Windows on ARM | Windows 11 on ARM (Snapdragon) |
| [Nectarlink-0.1.6-macos-arm64.dmg](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-macos-arm64.dmg) | Mac (preview) | macOS 14 or newer, Apple silicon |
| [nectarlink_0.1.6_amd64.deb](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/nectarlink_0.1.6_amd64.deb) | Ubuntu, Debian | Ubuntu 24.04 or newer, Debian 13, 64-bit Intel or AMD |
| [nectarlink-0.1.6-1.x86_64.rpm](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/nectarlink-0.1.6-1.x86_64.rpm) | Fedora, openSUSE | Fedora 40 or newer, 64-bit Intel or AMD |
| [Nectarlink-0.1.6-x86_64.AppImage](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-x86_64.AppImage) | Other Linux | A distribution from 2024 or newer, 64-bit Intel or AMD |
| [Nectarlink-0.1.6-linux-x86_64.tar.gz](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-linux-x86_64.tar.gz) | Other Linux | As the AppImage |
| [Nectarlink-0.1.6-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-android.apk) | Android | Android 8.0 or newer |

All are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.6/SHA256SUMS.txt).
On Linux, `curl -fsSL https://github.com/thtbee/nectarlink/releases/latest/download/install.sh | sh`
picks the right one. Installed copies update themselves; the Mac app doesn't yet.

### New

- **Chat between your devices.** Type a note on the PC and it shows on the phone, and the other
  way round: a Chat card on the PC's Home and a Chat button on each device's card on the phone open
  it. The files, photos and recordings the two send each other show in it too, and its attach
  button sends more. Tap or click a picture and it opens over the chat, where it zooms and goes
  through the chat's other pictures; on the phone a video plays right there, and on the PC it opens
  in your video player. Notes stay on the two devices with the rest of the timeline; your own can be
  changed, and either side can delete one. Both devices need this version. Thanks to
  [@amir1376](https://github.com/amir1376) ([#698](https://github.com/thtbee/nectarlink/issues/698),
  [#752](https://github.com/thtbee/nectarlink/issues/752)), and to the reporter of
  [#766](https://github.com/thtbee/nectarlink/issues/766).
- **Two PCs work together.** Pair a PC with another PC, Windows, Mac or Linux, the
  same way as a phone: open the pairing screen on both and pick the other one. Home
  then shows that PC with Send files, Send clipboard and Ring PC, and what you copy on
  one goes to the other while Sync clipboard is on. No phone needed. Thanks to
  [@ManuZhu0728](https://github.com/ManuZhu0728)
  ([#432](https://github.com/thtbee/nectarlink/discussions/432)).
- **One mouse and keyboard for two PCs.** Set another paired PC **Beside this PC** on the left
  or right, and the mouse goes over that edge of the screen onto it, with the keyboard typing
  there, no phone needed. The other PC asks first. From Windows, to Windows or Linux. Thanks to
  [@ManuZhu0728](https://github.com/ManuZhu0728) ([#432](https://github.com/thtbee/nectarlink/discussions/432)).
- **Your PC's mouse on the phone, over the screen edge.** With the phone beside the monitor, set
  **Beside this PC** to Left or Right in Settings › Devices, and the mouse goes past that edge
  onto the phone, with a pointer of its own: click, scroll and type there, then move back, or
  press Ctrl+Alt+Esc. The mouse stays on the PC while a game or other app is in full screen or
  holds the cursor, comes back as soon as the phone's pointer reaches the edge, and a PC
  touchpad scrolls the phone smoothly. Windows, with Elevated on the phone, Android 13 and older
  included ([#107](https://github.com/thtbee/nectarlink/issues/107)).
- **Unlock the PC with your phone's fingerprint (Windows, Android 11+).** On the lock
  screen, pick NectarLink under Sign-in options, press the arrow and confirm with your
  fingerprint on the phone; allow NectarLink to display over other apps and the fingerprint
  prompt opens straight away instead of a notification to tap. Or tap **Unlock PC** on a
  Windows PC's card on the phone, or in the power menu of the PC at a glance widget
  ([#746](https://github.com/thtbee/nectarlink/issues/746)): it brings up the prompt for the
  lock screen without picking NectarLink on the PC first, for a phone the PC unlocks with
  already, on the same network, while the PC is locked. Off by default on both sides; turning it on asks for an administrator
  once and for your Windows password once, and setup says what's wrong when it can't finish (off
  on the phone, no fingerprint Android counts as strong, or off the PC's network). On phones whose
  StrongBox refuses the key, the phone keeps it in its regular secure storage instead, and when
  that refuses too, a notification on the phone says so. With several phones set up, the PC goes
  on to the next one on its network. The password is kept encrypted on the PC with a key only the
  phone holds, behind its fingerprint, and sealed so only the lock screen can read it, not apps
  running as you. Only for unlocking, not the first sign-in after a
  restart. Thanks to [@w-rakeeb](https://github.com/w-rakeeb) ([#565](https://github.com/thtbee/nectarlink/pull/565))
  ([#36](https://github.com/thtbee/nectarlink/pull/36), [#535](https://github.com/thtbee/nectarlink/issues/535),
  [#578](https://github.com/thtbee/nectarlink/issues/578), [#579](https://github.com/thtbee/nectarlink/issues/579)).
- **Unlock a Linux session with your phone's fingerprint.** An opt-in PAM service for a
  running graphical session: the lock screen asks the phone, you confirm with your
  fingerprint, and the password still works as before. Set up and revoked by the
  administrator ([docs](https://github.com/thtbee/nectarlink/blob/main/docs/guide/linux-phone-unlock.md)).
  On KDE Plasma, the module can also answer in the lock screen's `kde-fingerprint` service: when
  the screen locks while NectarLink runs, the phone asks for your fingerprint. The request lasts
  up to 30 seconds and Plasma doesn't ask again by itself, so wake the lock screen with a key or
  the mouse for a new one; your password always works. It's one line in the `kde-fingerprint` PAM
  file, see
  [Unlock a Linux session with your Android fingerprint](https://github.com/thtbee/nectarlink/blob/main/docs/guide/linux-phone-unlock.md#kde-plasma).
  Thanks to [@UmarAlMukhtar](https://github.com/UmarAlMukhtar)
  ([#494](https://github.com/thtbee/nectarlink/pull/494)) and [@SGSTAR01](https://github.com/SGSTAR01)
  ([#629](https://github.com/thtbee/nectarlink/issues/629)).
- **Talk through your PC.** During a call, **On PC** on the call card or in Nectar Island moves
  the call's sound to the PC: you hear the other person from its speakers or headphones and talk
  into its microphone, over NectarLink's own connection, without Bluetooth. It works on Windows
  and on the Mac, where macOS asks once to let NectarLink use the microphone. The phone shows a
  notification while the sound is on the PC, with **Back to phone** to move it back, and keeps
  its own call volume at the lowest until then. A call answered or dialed from the PC moves there
  on its own. Once moved, the sound stays on the PC until you hang up, also on phones that report
  the call differently after it moves (TECNO's, say). Settings › Camera & Audio › Microphone for
  calls picks the PC's microphone; on Windows, when the default communications microphone is off
  or missing it uses the default microphone, and when Windows' privacy settings keep NectarLink
  off the microphone it says so and where to turn it on. Needs Elevated on Android 13 or newer, on a phone whose maker lets
  apps reach the call's sound (a Pixel 7 does; the PC only shows On PC where the phone can).
  Thanks to [@rus152](https://github.com/rus152) ([#418](https://github.com/thtbee/nectarlink/pull/418)),
  [@farfromrefug](https://github.com/farfromrefug) ([#686](https://github.com/thtbee/nectarlink/pull/686),
  [#693](https://github.com/thtbee/nectarlink/pull/693)), [@znbaboy](https://github.com/znbaboy)
  ([#133](https://github.com/thtbee/nectarlink/issues/133)) and [@Tuna321](https://github.com/Tuna321)
  ([#663](https://github.com/thtbee/nectarlink/issues/663)); asked for in
  [#133](https://github.com/thtbee/nectarlink/issues/133)
  ([#637](https://github.com/thtbee/nectarlink/issues/637)).
- **Test call audio.** When someone on a call can't hear you properly, **Settings › Camera & Audio ›
  Calls through this PC › Test call audio** (Windows and macOS) opens a fake call, marked as a test,
  that runs the sound of a call with no call going on. With your phone connected, your microphone
  goes to the phone, plays on its speaker and comes back to this PC's output (the phone needs the
  app version with this; older ones, or no phone, get a 5-second record-and-play-back on this PC
  instead, and the test says which ran). It shows the microphone it records from, the level meter,
  clipping, how many pieces of sound were sent, dropped, late or lost, and the round trip. See
  [Testing the sound without a call](https://github.com/thtbee/nectarlink/blob/main/docs/guide/calls.md#testing-the-sound-without-a-call).
  Thanks to [@farfromrefug](https://github.com/farfromrefug) ([#693](https://github.com/thtbee/nectarlink/pull/693)).
- **The Mac preview does a lot more, and comes as a DMG.** Apple silicon Macs (macOS 14
  or newer) get one with Nightlies and releases. On a Mac, NectarLink now mirrors the phone's
  screen, records it to MP4, plays the phone's sound and microphone, sends the Mac's sound to the
  phone (with Screen Recording permission), shows the phone's storage in Finder, sets the
  Mac's volume instantly, and opens received files and recordings. It talks like a Mac app:
  the walkthrough and Settings say Start at login, the login Keychain and the menu bar, the
  network check says what it really checks, Send to and hotspot joining show as not on macOS
  yet, and Messages scrolls at the speed set in System Settings. It isn't signed with
  an Apple Developer ID yet, so macOS asks you to allow it once (see Getting started),
  and it doesn't update itself yet. Thanks to [@svkrvavilla](https://github.com/svkrvavilla)
  ([#410](https://github.com/thtbee/nectarlink/pull/410), [#411](https://github.com/thtbee/nectarlink/pull/411),
  [#412](https://github.com/thtbee/nectarlink/pull/412), [#413](https://github.com/thtbee/nectarlink/pull/413),
  [#414](https://github.com/thtbee/nectarlink/pull/414), [#415](https://github.com/thtbee/nectarlink/pull/415),
  [#416](https://github.com/thtbee/nectarlink/pull/416), [#417](https://github.com/thtbee/nectarlink/pull/417),
  [#419](https://github.com/thtbee/nectarlink/pull/419), [#426](https://github.com/thtbee/nectarlink/pull/426)),
  [@ManuZhu0728](https://github.com/ManuZhu0728) ([#431](https://github.com/thtbee/nectarlink/issues/431))
  and [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#809](https://github.com/thtbee/nectarlink/pull/809)).
- **The Mac app lives in the menu bar when its window is closed.** With **Stay in system tray**
  on, closing the window also takes NectarLink out of the Dock and Cmd+Tab, leaving the menu
  bar icon; opening it from there, or a ringing call, brings the Dock icon back. The menu bar
  icon is now one color, white or black to match the menu bar, as the Mac's own icons are;
  **Tray icon** in Settings › General turns the color tile back on (a Mac that already ran
  NectarLink moves to the one-color icon once). Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#685](https://github.com/thtbee/nectarlink/pull/685)).
- **Nectar Island on the Mac.** The pill for calls, transfers and new notifications sits just
  below the menu bar, on every Space, and stays when another app is in front or NectarLink has no
  window open. It doesn't show over full-screen apps. Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#687](https://github.com/thtbee/nectarlink/pull/687)).
- **The Mac's Contacts, next to the phone's.** A new **Also use the Mac's Contacts** setting
  (macOS asks once) adds the people only the Mac knows. A caller, a text or a call-log entry the
  phone has no name for shows the name and picture of the matching Mac contact, in the call
  notification, on Home and in Nectar Island, which now shows the caller's picture; the dialer and
  the new-message box list both together, one person once. The phone's own contacts stay asked of
  the phone, and conversations and the call log now pick up a contact added on the phone as soon
  as the phone says so. A new message's **To** field also finds a contact by digits however
  they're typed (`06 12`, `+33 6 12`). Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#711](https://github.com/thtbee/nectarlink/pull/711)).
- **The macOS app seals the device key in the login Keychain.** `identity.key`
  and the clipboard vault are now encrypted with a key held in the Keychain
  instead of sitting on disk in the clear, so a copy of the app's data folder
  can't act as this Mac. An existing key file is re-sealed in place on first
  launch and keeps its `DeviceId`, so no re-pairing is needed. Clipboard history
  and unsent queue items written by an earlier macOS build can't be opened with
  the new key, so they start empty once. Thanks to
  [@aydinoglucagan-sudo](https://github.com/aydinoglucagan-sudo).
- **Fullscreen for mirror windows.** Press F11, use the toolbar's fullscreen button, or double-click
  the bars around the picture; Esc leaves it and puts the window back as it was. In fullscreen the
  toolbar shows when the pointer reaches the top edge. Thanks to
  [@UmarAlMukhtar](https://github.com/UmarAlMukhtar) ([#724](https://github.com/thtbee/nectarlink/issues/724), [#765](https://github.com/thtbee/nectarlink/pull/765)).
- **A side bar or a compact toolbar for mirror windows.** Right-click the toolbar, or go to
  Settings › General › Toolbar layout, and pick **Side bar** to put its buttons down the window's
  left or right edge, or **Compact** to keep the ones used most and the rest behind **More**. Back,
  Home and Recent apps stay where they were. With **Toolbar beside the picture** on, the side bar
  gets a strip of its own and the window is wider instead of taller. Thanks to the reporter of
  [#729](https://github.com/thtbee/nectarlink/issues/729).
- **The mirroring toolbar can sit beside the picture.** **Settings › General › Toolbar beside
  the picture** gives it a strip of the window above or below the phone's picture, so it never
  covers the app's own buttons ([#549](https://github.com/thtbee/nectarlink/issues/549)).
- **Move the mirroring toolbar.** Drag it by its grip to any corner of a mirroring or app
  window, so it's off the app's own buttons (a menu in the top corner, say). It stays in
  that corner in every window. Ctrl+Shift+T still hides it. Thanks to
  [@s-shahriar](https://github.com/s-shahriar) ([#340](https://github.com/thtbee/nectarlink/issues/340)) and g3ck0 on Discord.
- **Hide the toolbar on mirroring and app windows.** Its new last button, or Ctrl+Shift+T,
  hides it in every window so it no longer covers the app's top corner; Ctrl+Shift+T or
  the new switch in Settings brings it back. Thanks to
  [@JohnDoeXA](https://github.com/JohnDoeXA)
  ([#475](https://github.com/thtbee/nectarlink/discussions/475)).
- **Back, Home and Recent apps buttons** in the mirror window's toolbar
  ([#192](https://github.com/thtbee/nectarlink/issues/192)).
- **Keep a mirror window on top.** A pin button in the window's controls keeps it above other
  windows. Thanks to [@Nebhay](https://github.com/Nebhay) ([#327](https://github.com/thtbee/nectarlink/pull/327)).
- **Mirroring on Windows uses much less CPU.** The phone's picture now stays on the graphics
  card from decoding to the screen, instead of being copied through the CPU for every frame.
  PCs that can't do that keep the old way. Thanks to [@aihehye](https://github.com/aihehye)
  ([#585](https://github.com/thtbee/nectarlink/pull/585)).
- **Mirror quality.** Balanced as before, Sharper for the phone's full resolution, or
  Smoother for weak Wi-Fi, in Settings › Camera & Audio on the PC. It's for the phone's
  screen and app windows (those stay at 1920 at most), and over the relay it stays
  Balanced ([#275](https://github.com/thtbee/nectarlink/issues/275)). **Adaptive** starts at
  Balanced, lowers the picture while this PC can't keep up (which is what froze mirroring on
  slower PCs), and goes back up once it has kept up for a while. App windows also stay closer to
  live when the PC falls behind ([#284](https://github.com/thtbee/nectarlink/pull/284)). Thanks to
  [@krakotay](https://github.com/krakotay), [@unaibenidorm](https://github.com/unaibenidorm) and
  [@marceleno1717](https://github.com/marceleno1717) ([#523](https://github.com/thtbee/nectarlink/issues/523),
  [#464](https://github.com/thtbee/nectarlink/issues/464)).
- **Choose the frame rate for mirroring.** Settings › Camera & Audio › Frame rate: 30, 60,
  90 or 120 for the phone's screen and app windows. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Keep the phone's screen off.** The toolbar's screen-off button now stays set for
  that phone, and Settings › Devices has the same switch, so mirroring and app
  windows start with the screen off, barely lighting it up
  ([#217](https://github.com/thtbee/nectarlink/issues/217)).
- **Turn the phone's screen from the PC.** A button on the phone's screen window turns the
  phone to landscape or back to portrait; it goes back to its own rotation when mirroring
  stops. Needs Elevated. Thanks to [@jed84](https://github.com/jed84) ([#473](https://github.com/thtbee/nectarlink/issues/473)).
- **Dark picture for apps with no dark mode.** The moon button on a mirroring or app
  window swaps light and dark in the picture, so a white map turns dark gray with its
  colors kept. It's remembered for each app.
- **Right-click can be a long press.** In mirroring and app windows, an option in Settings ›
  General makes right-click hold a finger down, for menus and selecting; Esc stays Back.
  Shift+click is a long press either way ([#341](https://github.com/thtbee/nectarlink/issues/341)).
- **Enter sends messages.** An option under Settings › General: in mirroring and app
  windows, Enter presses the app's Send and Ctrl+Enter makes a new line. In WhatsApp, Telegram
  and Messenger, whose message boxes ignore the keyboard's Send, it presses the app's Send
  button. It needs Assist on the phone, and both devices on this version. Thanks to
  [@s-shahriar](https://github.com/s-shahriar) for finding the last piece
  ([#220](https://github.com/thtbee/nectarlink/issues/220), [#346](https://github.com/thtbee/nectarlink/pull/346)).
- **A mirror says when the phone ignores your taps.** Xiaomi, Redmi and POCO phones refuse
  taps from the PC with Elevated until USB debugging (Security settings) is on. The phone
  now notices and the PC's window says what to turn on, instead of taps doing nothing.
- **App windows run while the phone sleeps.** With Elevated on Android 14 or newer,
  an app window gets a display of its own that keeps running when the phone's screen
  turns off or locks, including on Android 17, and opening one no longer wakes the
  phone. While a window is open, the phone has an app streaming link for the shell,
  removed with the last window; where it can't make one, windows wake the screen as
  before. Their toolbar no longer shows Keep phone awake, Turn phone screen off and
  Lock phone, and they no longer ask the phone for the first two. Text typed with an input
  method and anything pasted go to the window's own clipboard, and what's copied in a window
  goes on the phone's clipboard too, and from there to the PC. Where the window's display would
  sleep with the phone (a POCO F5 Pro on HyperOS, say), or HyperOS doesn't allow the virtual
  device at all, the phone stays awake for the window with its own screen dark and still
  locked, so clicks and typing keep working. Thanks to
  [@rus152](https://github.com/rus152) ([#365](https://github.com/thtbee/nectarlink/pull/365)),
  [@lianyanjiajia](https://github.com/lianyanjiajia) ([#713](https://github.com/thtbee/nectarlink/issues/713)),
  [@hoshimikey](https://github.com/hoshimikey) ([#789](https://github.com/thtbee/nectarlink/issues/789)) and
  [@MedAICodes](https://github.com/MedAICodes) ([#483](https://github.com/thtbee/nectarlink/issues/483))
  ([#528](https://github.com/thtbee/nectarlink/issues/528)).
- **App windows fit any shape, and say when they're catching up.** With Elevated, an app
  window's display now takes the window's exact size, so there are no bars beside the
  app. While you hold an edge on Windows, the window shows the app blurred under its
  icon, and the app is laid out once, when you let go. Thanks to
  [@rus152](https://github.com/rus152) ([#368](https://github.com/thtbee/nectarlink/pull/368)).
- **Flex mode for app windows.** A button in an app window's toolbar turns off fitting
  the app to the window, for apps that don't take odd shapes well: the app restarts at
  the phone's resolution and the window keeps that shape when resized. It's remembered
  for each app. Thanks to [@rus152](https://github.com/rus152) ([#369](https://github.com/thtbee/nectarlink/pull/369)).
- **Zoom an app window.** Ctrl + mouse wheel makes the app in a window draw bigger or
  smaller, from 50% to 200%, remembered for each app. The window is blurred with a
  spinner until the phone has drawn the app at its new size. Only the app window's own display is
  scaled, never the phone's screen, so zooming during a full screen mirror can't change the phone's
  own scaling. Thanks to [@rus152](https://github.com/rus152)
  ([#369](https://github.com/thtbee/nectarlink/pull/369)) and [@Tuna321](https://github.com/Tuna321)
  ([#660](https://github.com/thtbee/nectarlink/issues/660)).
- **A phone app on the PC's desktop.** Right-click an app on the Apps page (or press the
  Menu key) for Add to desktop on Windows, or Add to app menu on Linux: a shortcut with
  the app's own icon that opens it straight in an app window. Once an app has one, the same menu
  says **Remove from desktop** or **Remove from app menu**. Thanks to
  [@unaibenidorm](https://github.com/unaibenidorm) ([#370](https://github.com/thtbee/nectarlink/issues/370)).
- **Pin a phone app to the taskbar.** Pinning an app window's taskbar button now pins
  that app: the icon opens it in a window, starting NectarLink first if needed. Thanks to
  [@ososuosos](https://github.com/ososuosos)
  ([#465](https://github.com/thtbee/nectarlink/discussions/465)).
- **Pin apps to the top of Apps.** Right-click or long-press an app and choose **Pin to
  the top**; pinned apps get their own row above Recent, per phone. Thanks to [@jed84](https://github.com/jed84) ([#477](https://github.com/thtbee/nectarlink/issues/477)).
- **Install an app on the phone from the PC.** The download button on the PC's Apps page
  sends an app file (.apk) to the phone, whose notification then offers **Install**, which
  opens Android's installer. Thanks to [@w-rakeeb](https://github.com/w-rakeeb)
  ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Uninstall a phone app from the PC.** With Elevated, the same menu has Uninstall, which
  asks once more before it removes the app from the phone. NectarLink can't uninstall
  itself this way. Thanks to [@twistkan](https://github.com/twistkan)
  ([#349](https://github.com/thtbee/nectarlink/discussions/349)).
- **Install the phone app from the PC, over USB.** Settings › Install on a phone checks
  what's needed and walks you through the rest: it gets Android's USB tools from Google
  when the PC has none (checked against Google's checksum), helps turn on USB debugging,
  notices a missing USB driver on Windows, then installs and opens the newest phone app.
  When the phone refuses, it says why and what to do. For phones where Play Protect or
  the maker blocks installing from a browser. The adb it downloads also connects phones
  over a cable from then on.
- **Now playing on the phone.** One card on the phone's Home with every player on your PCs and
  on the phone, a page each to swipe through, with play and pause, previous and next, the
  position, and the volume and output of where it plays; **Output** switches the app that plays.
  Thanks to [@doodoobug-dot](https://github.com/doodoobug-dot) ([#536](https://github.com/thtbee/nectarlink/issues/536)).
- **The full PC media controls on the phone's Home.** What the PC plays shows its artwork,
  Previous as well as Play and Next, and a bar to see and move where it is, like the PC's
  own Home. Thanks to [@doodoobug-dot](https://github.com/doodoobug-dot) ([#399](https://github.com/thtbee/nectarlink/issues/399)).
- **Pick which of the PC's players Now playing controls.** With several players running on the PC,
  their names sit in a row on the PC's Now playing card: click one to control it. Thanks to
  [@jed84](https://github.com/jed84) ([#665](https://github.com/thtbee/nectarlink/issues/665)).
- **Now playing shows the time you want.** The time on the right of Now playing on the PC's Home
  can show what's left, the whole length, or both: click it to switch, or pick in Settings ›
  General. Thanks to [@jed84](https://github.com/jed84) ([#658](https://github.com/thtbee/nectarlink/issues/658)).
- **Now playing from the tray icon.** Right-click the tray icon and pick **Now playing** for a
  small flyout beside it with the same track, controls and player switcher as Home's card. In
  **Settings › General** you can also choose what left-click, middle-click, hover and the mouse wheel
  over the icon do: open the flyout, play or pause, or change the volume. Hover and the wheel are
  Windows only, and nothing changes until you pick something. Thanks to
  [@jed84](https://github.com/jed84) ([#657](https://github.com/thtbee/nectarlink/issues/657)).
- **New home-screen widgets on the phone.** Four of them, in the app's Bloom style, light and
  dark: **PC at a glance** (connected or not, battery or when it was last seen, Ring, and
  Wake when it's off), **Now playing** (what plays on the PC, with its controls), **Quick
  actions** (send the clipboard or files, ring the PC) and **From your PC** (the last clip,
  to copy again, and the last file, to open). The power button opens a menu with Lock,
  Sleep, Hibernate and Shut down, named the way the PC's OS names them (Suspend and Power
  off on Linux), and only what that PC allows. With more than one PC, each widget can show
  a different one, and its buttons act on that one. The old PC widget becomes PC at a glance by
  itself.
- **Swipe between your devices on the phone's Home.** With two or more paired devices, their cards
  sit side by side, PCs first: swipe to go from one to the next, with dots for where you are.
  Thanks to [@kedar284](https://github.com/kedar284) ([#651](https://github.com/thtbee/nectarlink/issues/651)).
- **Use your phone as a touchpad and keyboard for your tablet.** A paired tablet (or another phone)
  with Elevated shows **Control** on its card on the phone's Home: the touchpad moves a pointer on
  the tablet, clicks and scrolls, and the keyboard types there, any language and emoji included.
  The tablet asks the first time; **Let it control this device** in its Settings › Devices turns
  it off again. Thanks to [@kedar284](https://github.com/kedar284) ([#651](https://github.com/thtbee/nectarlink/issues/651)).
- **Fold the sections of a PC's card on the phone.** Tap a section's title on Home (Screen, Camera
  & Input, Quick Transfer & Clipboard, System & Power) to fold it away; the phone remembers, on
  every PC's card. Thanks to [@yiriyangguang](https://github.com/yiriyangguang) ([#659](https://github.com/thtbee/nectarlink/issues/659)).
- **Your own color for the Home card.** On the phone, **Settings › Appearance › Home card
  color** sets the color of the PC's card on Home, in any theme: one of the presets or any
  hex color, with the text kept readable on it. **Follow theme** goes back to the theme's
  own. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb)
  ([#501](https://github.com/thtbee/nectarlink/pull/501)).
- **Shut down, restart or hibernate a PC from the phone.** Shut down sits next to Lock and Sleep
  on the phone's Home, for Windows and Linux PCs, with **Restart** next to it on Windows, and they
  ask before they do anything. It's the normal shutdown: an app with unsaved work can still stop
  it. **Hibernate** shows for a PC that can hibernate: on Windows, while hibernation is turned on.
  Thanks to [@unamed666](https://github.com/unamed666) for the idea ([#372](https://github.com/thtbee/nectarlink/discussions/372)),
  [@w-rakeeb](https://github.com/w-rakeeb) ([#574](https://github.com/thtbee/nectarlink/issues/574)) and
  [@atilazz](https://github.com/atilazz) for the idea ([#355](https://github.com/thtbee/nectarlink/issues/355)).
- **The PC's Wi-Fi and Bluetooth on the phone.** The PC's card on Home and the top of Deck
  show whether they're on, and a tap switches them. Turning Wi-Fi off asks first, since the
  phone may reach the PC over it. Windows and Linux. Thanks to
  [@M-P-A](https://github.com/M-P-A) ([#636](https://github.com/thtbee/nectarlink/issues/636)).
- **Turn the phone's location on and off from the PC.** With Elevated on, **Phone controls** on
  the PC's Home has a **Location** switch next to Wi-Fi and Bluetooth. Both devices need this
  version ([#746](https://github.com/thtbee/nectarlink/issues/746)).
- **Switch the PC's audio output from the phone.** Tap the device under Volume on the
  phone, then pick another output, like speakers or headphones. Windows and Linux.
- **The phone's sound has its own volume on the PC.** **Phone sound on this PC** on the PC's
  Home has a slider for how loud it plays there, apart from the PC's own volume, and it applies
  to a mirrored phone's sound too. While the phone's sound plays on the PC, the phone's volume
  keys move that slider instead of turning the phone's speaker back up, and the phone's volume
  panel shows it ([#577](https://github.com/thtbee/nectarlink/issues/577)).
- **Play the phone's sound on the PC from the phone, and bring it back.** **Play phone sound on
  the PC**, on the phone's Home, asks the PC to start it, the same as turning it on from the PC.
  While it plays, that PC's card says **Play the sound on the phone again** instead of starting
  it once more. Thanks to [@doodoobug-dot](https://github.com/doodoobug-dot)
  ([#398](https://github.com/thtbee/nectarlink/issues/398), [#521](https://github.com/thtbee/nectarlink/issues/521)).
- **A sound buffer for phone sound on the PC, and PC sound on the phone.** Low (what it
  always was), Medium or High, in **Settings › Camera & Audio** on the PC and in Settings on
  the phone: a bigger buffer rides out a busy Wi-Fi, with a little more delay.
  Thanks to [@NeilTheFisher](https://github.com/NeilTheFisher) ([#321](https://github.com/thtbee/nectarlink/issues/321)).
- **Report a problem.** **Settings › Connection & About › Report a problem** on the PC (and at
  the bottom of the Connection Doctor) puts what you say went wrong together with what helps
  find the cause: versions, the Doctor's checks, how features have been doing, recent crashes
  and the recent log. You read the whole report first and can leave any part out. **Send**
  files it as an issue for you, no GitHub account needed; **Open on GitHub** fills in a new
  issue and copies the report to paste into it. The phone has its own **Report a problem** in
  Settings, and each app asks the other for its details; the other device's log is added only
  when you tap **Share** on it. Crashes from Android restarting itself, which say nothing about
  NectarLink, are left out ([#788](https://github.com/thtbee/nectarlink/issues/788)). The
  phone's checks say whether Assist and Elevated are on, which decides whether the PC can tap
  and type on it ([#696](https://github.com/thtbee/nectarlink/issues/696)).
- **Read and answer replies to your reports in the app.** When someone answers a problem report
  you sent, or closes it, a notification shows what they wrote, and you can reply right in it.
  **Your reports**, in Settings under Report a problem on the PC and on the phone's Report a
  problem screen, shows each report with its answers and a field to reply, without a GitHub
  account. Crash reports from the crash card are followed too, and a closed report stays in the
  list.
- **After a crash**, both apps show a small card offering to send a crash report (where in
  NectarLink it happened and the versions, never the log), once per crash. When a newer version
  already fixes it, the card offers the update instead. **Don't ask about crashes** turns it
  off.
- **A detailed log and a log viewer, to find out why something doesn't connect.** In **Settings ›
  Connection & About**, **Detailed log** also logs what the USB cable, the connection and a
  call's sound do, step by step, and **View the log** shows the end of the log as it goes, with a
  filter box, **Copy** and **Open folder**. The log stays free of names, numbers, messages, files
  and addresses. A phone on a cable that adb shows but NectarLink doesn't reconnect to can now be
  followed from the plug to the tunnel's hello. Thanks to [@farfromrefug](https://github.com/farfromrefug)
  ([#710](https://github.com/thtbee/nectarlink/pull/710)).
- **An anonymous daily count, which you can turn off.** Once a day each app sends its version,
  platform and device model, and how features did, with no ID
  ([what's sent](https://github.com/thtbee/nectarlink/blob/main/docs/guide/privacy-and-security.md)).
  **Send an anonymous daily count** in Settings, under Storage & Privacy on the PC and About on the
  phone, stops it; on a PC,
  `NECTARLINK_NO_DAILY_COUNT=1` turns it off for packagers
  ([#534](https://github.com/thtbee/nectarlink/issues/534)). Crashes are recorded on both apps
  now, and the phone keeps its own small log.
- **AI agents can use NectarLink.** Claude Code, Claude Desktop, Codex, Cursor, Gemini CLI,
  VS Code and other AI assistants on the PC can read notifications and texts, send files and
  messages, control media, look at and copy photos, work with the phone's files, change its
  quick settings, open phone apps on the PC, press Deck tiles, wake or power off PCs, and
  follow what happens as it happens, through MCP or the `nectarlink-agent` command (the Nix flake
  builds it too, thanks to [@m-uvex](https://github.com/m-uvex),
  [#787](https://github.com/thtbee/nectarlink/pull/787)). Off by default: in
  **Settings › AI agents**, name the agent, choose what it may do, then copy the
  prompt it shows into your agent, which adds NectarLink to its own settings and checks that it
  works; the card says **Connected** once it has. **Set up by hand** has the MCP settings, the
  commands and the HTTP request; NectarLink doesn't edit other apps' settings files itself.
  **Permissions** changes what each agent may do, area by area. Sending a text, replying,
  calling, deleting or shutting down always waits for your OK in NectarLink, and one OK allows
  the action once. Agents can't send login files or password vaults, and every agent's activity
  is listed there ([docs](https://github.com/thtbee/nectarlink/blob/main/docs/guide/ai-agents.md)).
- **Notifications and messages in the local API.** With **Notifications and messages** on
  under Local automation API in **Settings › Connection & About** (off by default),
  `GET /v1/notifications` and `GET /v1/messages` give tools the phone's notifications and
  conversations with their unread counts, so a Start menu panel or a Stream Deck button can show
  them. Apps hidden in NectarLink stay hidden. Thanks to [@windcom-acd](https://github.com/windcom-acd)
  ([#441](https://github.com/thtbee/nectarlink/issues/441)).
- **Stay connected over Bluetooth when there's no network (Windows, Linux, Android).**
  Pair the phone and the PC in the system's Bluetooth settings once, then turn on
  **Bluetooth when there's no network** on both (Settings › Connection & About on the PC,
  Settings on the phone). With no Wi-Fi, data or cable between them, they keep
  notifications, texts, calls (without their sound), clipboard text and quick settings
  going over Bluetooth, and switch back to Wi-Fi when it's there. Thanks to
  [@unaibenidorm](https://github.com/unaibenidorm) ([#313](https://github.com/thtbee/nectarlink/issues/313))
  and [@lukee12zakk](https://github.com/lukee12zakk) ([#182](https://github.com/thtbee/nectarlink/issues/182)).
- **USB only (phone).** **Settings › Devices › USB only**, or a **USB only** Quick Settings
  tile, makes the phone reach PCs only through a USB cable: no dialing or accepting over
  Wi-Fi, mobile data or relays, no local discovery or LocalSend, and the multicast lock is
  released. Other connections close when you turn it on. It's silent while no PC is on the
  cable: the app stops and shows no notification. Plug the cable in and the PC (with USB
  debugging allowed) starts the app through adb, even when the PC app was started with the
  cable already in; the usual notification shows while connected. Asked for in
  [#481](https://github.com/thtbee/nectarlink/discussions/481). Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#546](https://github.com/thtbee/nectarlink/pull/546)).
- **A switch for USB debugging on the PC.** Settings › Connection & About › Use USB
  debugging (on by default) can turn off everything NectarLink does over a USB cable, so a
  phone plugged in for something else is never asked to allow USB debugging. Wi-Fi works as
  usual; it applies when NectarLink restarts. Thanks to
  [@unaibenidorm](https://github.com/unaibenidorm)
  ([#439](https://github.com/thtbee/nectarlink/issues/439)).
- **Look for PCs only where they are, and stop after a while.** In the phone's Settings,
  under Connect over mobile data: **Only on networks where a PC was found** keeps the
  phone from looking for your PCs on other Wi-Fi, and **Stop looking after** 15 minutes, 1
  hour or 4 hours with no PC reachable stops it until the network changes or you open
  NectarLink. A PC can still reach the phone either way. Thanks to
  [@ThePharaohArt](https://github.com/ThePharaohArt)
  ([#397](https://github.com/thtbee/nectarlink/issues/397)).
- **Choose and check relay servers.** Settings on the PC and the phone lists the relay
  servers used away from home, shows which one each device goes through, checks how fast
  they answer, and takes your own. Thanks to [@krakotay](https://github.com/krakotay)
  ([#324](https://github.com/thtbee/nectarlink/pull/324)).
- **Pick the network interface relays use, on Linux.** Settings › Connection & About can
  send relay connections through one interface, like the one past a VPN that's always on.
  Every address is tried, so one that can't be set up on that interface (IPv6, say) doesn't
  stop the IPv4 one. Thanks to [@krakotay](https://github.com/krakotay)
  ([#331](https://github.com/thtbee/nectarlink/pull/331)) and [@localzet](https://github.com/localzet)
  ([#396](https://github.com/thtbee/nectarlink/pull/396)).
- **Keep NectarLink out of screen shares.** On Windows, **Hide from screen sharing** in Settings ›
  Storage & Privacy keeps its windows, mirrored phone screens and pop-ups out of screen shares and
  screenshots, while you still see them. Thanks to [@aihehye](https://github.com/aihehye) ([#768](https://github.com/thtbee/nectarlink/pull/768)).
- **Sharing the PC's screen to the phone is lighter on Windows.** The screen is captured,
  converted and encoded on the graphics card, without a copy through the CPU for each frame.
  PCs that can't do that keep the old way. The PC's pointer shows in the picture and follows the
  mouse even when nothing else on the screen moves. Thanks to [@aihehye](https://github.com/aihehye)
  ([#593](https://github.com/thtbee/nectarlink/pull/593), [#781](https://github.com/thtbee/nectarlink/issues/781)).
- **Pick which of the PC's screens the phone shows.** With more than one screen on the PC,
  the PC screen view on the phone has a **Screen** button that moves to the next one, and
  taps land there. Windows only for now. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Swipe between the PC's screens on the phone.** In the PC screen view, swipe sideways with
  three fingers to go to the PC's next or previous screen. The picture follows your fingers, the
  next screen slides in beside it, and a small bar at the top shows which screen you're on. One
  finger still points and two fingers still scroll, zoom and right-click; a quick tap with three
  fingers no longer right-clicks. The **Screen** button works as before, and in touchpad mode
  three fingers stay with Windows. Two quick swipes in a row go straight to the screen they end
  on, without a glimpse of the one passed. Like the Screen button, it's Windows only for now.
  Thanks to [@vladikchi](https://github.com/vladikchi) for the idea.
- **Pinch to zoom on the PC's screen.** In Control PC › Screen, two fingers zoom in up
  to 5x and move around while zoomed, and a tap still lands where you see it. Two fingers
  moving together still scroll, and a double tap shows the whole screen again
  ([#351](https://github.com/thtbee/nectarlink/issues/351)).
- **Typing on the PC's screen goes over as you type.** Each letter reaches the PC right
  away, like a keyboard, instead of after Send; the button presses Enter
  ([#351](https://github.com/thtbee/nectarlink/issues/351)).
- **A touchpad in full screen.** Control PC's Screen tab, in full screen, has a **Touchpad**
  button: the whole screen then moves the PC's pointer like a laptop's touchpad (tap to click,
  two fingers to scroll or right-click) instead of pointing straight at things
  ([#306](https://github.com/thtbee/nectarlink/issues/306)).
- **Full-screen controls beside the picture.** In landscape, the controls sit in the black
  space on both sides of the PC's screen instead of over it, always shown, with Esc, Copy,
  Paste, Switch window and Undo added. They're one size and shape on both sides, and their
  labels shrink to fit instead of breaking mid-word with a large font.
- **More keys in full screen on a phone held upright.** Esc, Copy, Paste, Switch window and
  Undo join the row of buttons that shows on a tap, like the side buttons in landscape.
  Thanks to [@cxigit](https://github.com/cxigit) ([#306](https://github.com/thtbee/nectarlink/issues/306)).
- **Touchpad gestures from the phone.** The phone's touchpad does what a laptop's does: pinch
  to zoom, three fingers up for Task View and down for the desktop, three fingers sideways
  through the app switcher, four fingers sideways between virtual desktops, and three- and
  four-finger taps for Search and notifications. On Windows and Linux.
- **A bigger touchpad in landscape.** Control PC's Touchpad takes the phone's screen
  when it's sideways, with its buttons underneath. **More** brings the rest back.
- **Scroll with the air mouse.** Drag two fingers on the air pad to scroll, up and down
  or sideways, the same as on the touchpad. The pointer holds still while you scroll.
  Thanks to [@w-rakeeb](https://github.com/w-rakeeb)
  ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Your phone as a game controller.** Tap the controller button in Control PC and the
  phone turns into a gamepad: two sticks, a d-pad, A B X Y, bumpers, triggers, Back, Home
  and Start. The PC gets an Xbox controller that games see like a real one, one per phone.
  On Windows it needs the free ViGEmBus driver on the PC (the Gamepad tells you if it's
  missing); on Linux it works as is. Not on macOS yet. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb)
  ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Deck macros, and Restart and Shut down tiles.** A **Macro** tile runs up to 16 actions in a
  row, with a wait of up to 10 seconds after each. **Restart PC** and **Shut down PC** tiles
  ask on the phone first. A macro with a shell command needs **Run Deck shell commands**, like a
  command tile ([#490](https://github.com/thtbee/nectarlink/issues/490)).
- **On / off tiles in Deck.** One tile with two actions, one to turn something on and one to
  turn it off, run in turn with each press. The tile on the phone stays lit while it's on, like
  the mute tiles, and the PC remembers it after a restart. Thanks to
  [@M-P-A](https://github.com/M-P-A) ([#640](https://github.com/thtbee/nectarlink/issues/640)).
- **Your own pictures on Deck tiles.** In a tile's editor on the PC, **Choose…** next to **Picture**
  takes any image and shows it instead of the icon, on the PC's Deck page and on the phone.
  Thanks to [@hichamb1](https://github.com/hichamb1) and [@riyaddl](https://github.com/riyaddl) ([#490](https://github.com/thtbee/nectarlink/issues/490)).
- **Make Desk clock yours.** **Customize** on Desk clock picks the background (black,
  graphite or your accent color), the clock's font (mono, sans or serif) and what it shows:
  seconds, the date, the PC's media and volume, and the battery of the phone and the PC.
  Thanks to [@xo4x4ww](https://github.com/xo4x4ww)
  ([#380](https://github.com/thtbee/nectarlink/discussions/380)).
- **The device you're on, and badges, on the PC's left rail.** The device the pages show sits
  at the bottom of the rail, with a dot for whether it's connected; click it to pick another
  (or pair a new one). **Messages** shows how many texts came in that you haven't read on the
  PC, and **Calls** how many calls were missed. A conversation's texts stop counting when you
  open it, and missed calls when you open **Calls**; chats from apps hidden on the PC don't
  count. When other devices have something waiting, the device button shows their total, and
  the list that opens shows each device's own number. Only what arrives after a phone first
  shows here counts, so a phone's older unread texts, which only its own messaging app can
  clear, don't leave a number up. Thanks to [@farfromrefug](https://github.com/farfromrefug)
  ([#552](https://github.com/thtbee/nectarlink/pull/552)) and [@jed84](https://github.com/jed84)
  ([#700](https://github.com/thtbee/nectarlink/issues/700)).
- **Delete, mark unread and select conversations and messages.** Right-click a conversation (or
  press and hold on a touch screen) in Messages for **Mark as unread** and **Delete**. A message
  has **Copy text**, **Mark conversation as unread** and **Delete message** in its own menu, and
  the open conversation has **Mark as unread** and **Delete** in its **More** menu. **Select** (or
  Ctrl+click, Cmd+click on a Mac) picks several, Shift+click a range, **Esc** lets go, and a toolbar
  shows how many with what to do with them. This is on the PC only: the phone keeps every
  conversation and message. A deleted conversation shows again, with only what is newer, when a
  text arrives. Thanks to [@farfromrefug](https://github.com/farfromrefug) ([#750](https://github.com/thtbee/nectarlink/pull/750)).
- **Attach a photo or file from the phone to a text.** The attach button in Messages now asks
  where from: **From this computer** opens the file dialog as before, **From the phone** opens a
  picker with a **Photos** tab (the phone's gallery, newest first, with thumbnails) and a **Files**
  tab (its folders). The one you pick is brought to the PC and staged exactly like a file chosen
  here. It needs the phone's photos, or its storage turned on for this PC; the entry is missing
  otherwise. A picture too big for a message (a phone photo, mostly) is now shrunk to fit one,
  from the phone or from this PC, instead of being refused. Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#712](https://github.com/thtbee/nectarlink/pull/712)).
- **Copy, save and share a picture from a conversation.** The picture viewer in Messages has
  **Copy image**, **Save as…** and, on Windows and on a Mac, **Share** (the system's share sheet).
  Thanks to [@farfromrefug](https://github.com/farfromrefug) ([#750](https://github.com/thtbee/nectarlink/pull/750)).
- **Mark texts read on the phone.** **Settings › General › Mark texts read on the phone** (off
  by default) marks an SMS conversation read on the phone too when you read it on the PC, so
  the phone's unread count and notification match instead of keeping texts you've already read
  as unread. It presses the messaging app's own **Mark as read** button on the conversation's
  notification (so the app's own state and notification follow), and dismisses the notification
  when the app has no such button. With **Elevated** it also marks the texts read in the phone's
  messages directly: its helper allows itself the SMS write app-op for that one change and puts
  it back to the mode it had. Thanks to [@farfromrefug](https://github.com/farfromrefug)
  ([#553](https://github.com/thtbee/nectarlink/pull/553)).
- **Pick the SIM a text goes out on.** On a dual-SIM phone, the box you type in shows
  which SIM sends it (SIM 1, SIM 2); click it to switch. A conversation starts on the SIM its
  last message used, a new one on the phone's default, and a SIM you pick stays for that
  conversation. Needs the phone's Phone permission. Thanks to [@jed84](https://github.com/jed84) ([#474](https://github.com/thtbee/nectarlink/issues/474)).
- **An app you hide on the PC stays on the phone.** Its notifications and chats aren't sent to
  that PC at all any more, not only hidden there, and showing the app again brings them back.
  Thanks to [@jed84](https://github.com/jed84) and [@aihehye](https://github.com/aihehye)
  ([#701](https://github.com/thtbee/nectarlink/issues/701), [#704](https://github.com/thtbee/nectarlink/pull/704)).
- **WhatsApp calls from the PC.** On the PC's Calls page, pick **WhatsApp** (or WhatsApp
  Business) under **Call with**, and the call to that contact starts in WhatsApp on the
  phone, straight away when Android allows it: with **Display over other apps** allowed for
  NectarLink, or with the PC set up as the phone's companion device. On a locked phone, or if
  Android still blocks it, a notification on the phone starts it with a tap. Thanks to
  [@kedar284](https://github.com/kedar284) ([#434](https://github.com/thtbee/nectarlink/issues/434)).
- **Calls from WhatsApp and other apps show on the PC.** When a WhatsApp, Signal,
  Messenger or Telegram call rings on the phone, the PC shows it like a phone call, with
  the caller and the app's name, in the banner, Nectar Island and the call card. Decline
  and End press the app's own buttons on the phone, and the PC's volume buttons
  set the call's volume; the sound stays on the phone. Needs notification access. Thanks
  to [@s-shahriar](https://github.com/s-shahriar)
  ([#434](https://github.com/thtbee/nectarlink/issues/434)).
- **Phone number links open in NectarLink.** Click a phone number on the PC (a `tel:` link
  in a browser, an email or another app) and pick NectarLink in the list Windows shows: the
  Calls page opens with the number filled in, ready for you to press **Call**. NectarLink
  doesn't make itself the default. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb)
  ([#509](https://github.com/thtbee/nectarlink/issues/509)).
- **Select photos with a box.** In Photos on the PC, while you're selecting, drag from a photo
  to draw a box: everything it covers is added, and the grid scrolls when you reach its edge.
  Ctrl or Shift and a drag does it any time; dragging a selected photo still drags it out
  ([#587](https://github.com/thtbee/nectarlink/issues/587)).
- **Delete a photo from the viewer.** On the PC, the opened photo or video has a **Delete**
  button, and the Delete key works too. It asks first, like Delete in the grid, moves the photo
  to the phone's trash and shows the next one, so you can look closely before deciding
  ([#734](https://github.com/thtbee/nectarlink/issues/734)).
- **Zoom into a photo on the PC.** In the Photos viewer the mouse wheel zooms around the
  pointer, a double click goes between fitting the window and a close look, and a zoomed photo
  can be dragged around. It shows the full photo, so screenshots stay sharp up close
  ([#587](https://github.com/thtbee/nectarlink/issues/587)).
- **Select a whole day of photos.** On the PC's Photos page, click the day at the top of
  the grid to select everything from that day; click it again to clear it. Thanks to
  [@Dipen425](https://github.com/Dipen425) ([#388](https://github.com/thtbee/nectarlink/issues/388)).
- **Each day of Photos starts a row of its own, and the scrollbar shows the date.** Hold
  or hover the scrollbar on the PC's Photos page to see the day you're at, and drag it
  there. Thanks to [@Dipen425](https://github.com/Dipen425)
  ([#388](https://github.com/thtbee/nectarlink/issues/388)) and
  [@w-rakeeb](https://github.com/w-rakeeb) ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Share photos and videos from the PC.** The Photos page's **Share** button, for a selection and
  in the viewer, opens the system's share sheet on Windows and the share menu on macOS
  ([#174](https://github.com/thtbee/nectarlink/issues/174)).
- **Scrollbars.** Long pages on the PC (Home, Settings, Timeline, Messages, Photos, Calls,
  Apps, Deck) and sheets show a thin scrollbar while they scroll or when the pointer is near
  their edge; drag it, or click to jump. Thanks to [@Dipen425](https://github.com/Dipen425)
  ([#387](https://github.com/thtbee/nectarlink/issues/387)).
- **Send with NectarLink in the first level of File Explorer's menu.** Right-click files or
  folders and choose **Send to *your phone* with NectarLink**, or **Send with NectarLink** and
  then a phone when you have more than one: on Windows 11 that's without **Show more options**.
  Like the Share sheet, it needs NectarLink's package registered, which Windows allows with
  Developer Mode on; **Send to** stays where it was. Thanks to
  [@FlootingDream](https://github.com/FlootingDream) ([#451](https://github.com/thtbee/nectarlink/issues/451)).
- **Choose where the PC saves received files.** **Save received files in** under Settings › Files &
  Sync picks the folder, `Downloads\Nectarlink` by default. If it isn't there when a file comes in,
  the file goes to `Downloads\Nectarlink` and NectarLink says so once. Thanks to the reporter of
  [#766](https://github.com/thtbee/nectarlink/issues/766).
- **More ways to sync a folder.** A synced folder can now go one way from the PC to the
  phone. Phone to PC can also remove from the PC what you delete on the phone: only
  files it synced and that haven't changed on the PC, and they go to the Recycle Bin. Both
  ways has the same option, so a deletion on either side goes across
  ([#243](https://github.com/thtbee/nectarlink/issues/243)). You can also pick several phone
  folders at once, keep each folder's name inside the PC folder you choose, edit a synced folder
  after adding it, and see a notification with progress while files go across. Thanks to
  [@znbaboy](https://github.com/znbaboy) ([#491](https://github.com/thtbee/nectarlink/issues/491)).
- **Sync on Wi-Fi only.** A switch in Settings › Files & Sync on the PC holds folder sync
  and photo backup back while the phone is away, so they don't use its mobile data
  ([#244](https://github.com/thtbee/nectarlink/issues/244)).
- **Share and accept the clipboard separately, per device.** In the phone's Settings, under
  each paired device: **Share my clipboard with it** decides whether what you copy goes
  there by itself (with Elevated on), and **Accept its clipboard** whether what it copies
  lands on this phone. Both are on, so nothing changes unless you turn one off. Thanks to
  [@FlootingDream](https://github.com/FlootingDream)
  ([#453](https://github.com/thtbee/nectarlink/issues/453)).
- **Copy screenshots to the PC.** Turn on **Copy screenshots to PC** in the phone's
  clipboard settings and each new screenshot goes to the clipboard of the connected PCs you
  share your clipboard with, ready to paste. It's off by default and needs full photo
  access. On Windows, images from the phone now show in Win+V history but stay out of cloud
  clipboard sync. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb)
  ([#508](https://github.com/thtbee/nectarlink/pull/508)).
- **Sync copied passwords.** An opt-in switch on the phone and the PC sends what password
  managers mark private. It's marked private on the other side too, leaves that clipboard
  after a minute, and never goes into history, the Timeline or the offline queue
  ([#272](https://github.com/thtbee/nectarlink/issues/272)).
- **See all of a copied text in the Timeline.** A clipboard entry with more than its
  first line gets a **Show all** arrow that opens the whole text right in the entry,
  where you can select and copy just the part you need. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb)
  ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **A Notifications page in the side rail.** Click **Notifications** right under **Home** (or
  **See all** on Home's Notifications card) to scan and dismiss active notifications from your
  paired phones in one place, with a badge on the rail icon. Groups fold by app, with search, a
  phone filter when several phones are paired, inline reply, copy text, a confirmation before
  **Clear all**, and arrow-key and `Delete` navigation. Thanks to
  [@ravibaskaran](https://github.com/ravibaskaran) ([#749](https://github.com/thtbee/nectarlink/issues/749)).
- **Copy a notification's text.** On the PC's Home, a notification's **...** menu has
  **Copy text** and **Copy title and text**, and shows the whole text, where any part of it can
  be selected and copied with Ctrl+C. Thanks to [@korry73](https://github.com/korry73)
  ([#526](https://github.com/thtbee/nectarlink/issues/526)).
- **Pause phone notifications.** From the tray, Home or the command palette, for when
  you're presenting or sharing your screen. They still collect on Home
  ([#218](https://github.com/thtbee/nectarlink/issues/218)). **Keep pop-ups paused after a
  restart**, in Settings › Notifications, makes **Pause pop-ups** last until you resume them.
  Thanks to [@w-rakeeb](https://github.com/w-rakeeb) ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Quiet while this PC is locked.** A setting under Notifications: no pop-ups while it's
  locked, on Windows, Linux and macOS. **Don't receive while this PC is locked** is stricter:
  the phone sends nothing until you unlock, then Home catches up with what's still on the phone
  ([#219](https://github.com/thtbee/nectarlink/issues/219)). Thanks to
  [@aydinoglucagan-sudo](https://github.com/aydinoglucagan-sudo) for making it work on macOS.
- **Choose how long notification history stays.** Settings › Storage & Privacy › Keep
  notification history for: 1 day (as before), 3 days, 1 week or 30 days. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Choose when the battery counts as low.** **Settings › General › Low battery at**
  picks 5, 10, 15, 20 or 30%; the alert comes once, and again only after charging or
  climbing 10 points. Thanks to [@jed84](https://github.com/jed84) ([#478](https://github.com/thtbee/nectarlink/issues/478)).
- **Pick the sound for Ring.** When a PC rings your phone to find it, the phone can play any alarm
  sound or ringtone: **Ring sound** in the phone's Settings › Notifications. It stays loud and
  plays on silent, as before. When the phone rings a PC, the PC can play a sound file you pick:
  **Ring sound** in Settings › Camera & Audio, with a button to hear it. Both go back to the
  default sound if the one you picked is gone.
- **Choose where the Island sits, and show this PC's players on it.** **Island
  position** puts it at the left, center or right of the top of the screen (not on Wayland, where
  you drag the pill instead). **This PC's players too** adds music and videos playing on the PC
  (Spotify, a browser, any player in the system's media controls); with more than one playing, a
  button on the Island switches between them. Thanks to [@jed84](https://github.com/jed84) ([#472](https://github.com/thtbee/nectarlink/issues/472)).
- **A light Island, and which app a notification is from.** **Island look** keeps it dark
  or follows the app's light or dark look, and a new notification shows the app's icon,
  who it's from and the app's name instead of a bell and a count.
  Thanks to [@2218084076](https://github.com/2218084076) ([#325](https://github.com/thtbee/nectarlink/issues/325)).
- **A paused song stays on the Island** with Play for five minutes, so you can start it
  again from there. Thanks to [@Konakonai](https://github.com/Konakonai) ([#516](https://github.com/thtbee/nectarlink/issues/516)).
- **The torch can turn on with the webcam.** Settings › Camera & Audio on the PC: Torch on
  with the back camera turns the phone's torch on each time the webcam starts with the back
  camera. Thanks to [@jerrywoo96](https://github.com/jerrywoo96) ([#353](https://github.com/thtbee/nectarlink/issues/353)).
- **Ask before sharing your screen, per PC.** In the phone's Settings, under each PC:
  with it on, that PC's requests to see your screen always wait for your tap, even when
  Elevated could share it at once. Off by default, so nothing changes unless you turn it on.
- **Assist only while a PC uses the phone.** With Elevated set up, a switch in the phone's
  Settings › Permissions › Control from your PC keeps the accessibility service off until a PC
  shows the phone, opens an app window or types on it, and turns it off again shortly after. For
  apps that crash or refuse to open while an accessibility service is on, like InstaPay.
  Thanks to [@Devhoss](https://github.com/Devhoss) ([#400](https://github.com/thtbee/nectarlink/issues/400)).
- **Hide NectarLink from recent apps.** A switch in the phone's Settings › Permissions ›
  Background & battery keeps it off the recent apps screen, so clearing that screen can't close
  it by accident on phones where that stops apps. Thanks to [@FlootingDream](https://github.com/FlootingDream)
  ([#409](https://github.com/thtbee/nectarlink/issues/409)).
- **Pick how Elevated starts.** When Shizuku is installed or the phone is rooted, Elevated's
  settings on the phone let you choose Wireless debugging, Shizuku or root
  ([#110](https://github.com/thtbee/nectarlink/issues/110)).
- **Choose whether Elevated turns Wireless debugging on by itself.** It does by default, on
  any Wi-Fi, so Elevated keeps working; turn it off in Elevated's settings to switch it on
  yourself in Developer options.
- **Nectarlink Services for rooted phones and custom ROMs (experimental).** A separate
  community add-on, [nectarlink-services](https://github.com/isaiahscape/nectarlink-services),
  installed as a system app through a
  [KernelSU or Magisk module](https://github.com/isaiahscape/nectarlink-module), gives the
  phone app what Elevated does without Wireless debugging, Shizuku or a root prompt each
  time. NectarLink uses it only after checking its signature, version and what it offers;
  phones without it are unchanged. It's built and looked after by
  [@isaiahscape](https://github.com/isaiahscape), not by NectarLink
  ([#517](https://github.com/thtbee/nectarlink/pull/517)).
- **Give your PC and phone a name of their own.** In Settings › General on the PC (**This PC's
  name**) and Settings › Devices on the phone (**This phone's name**). Paired devices show it at once;
  leave it empty to go back to the computer's or Android's name. Thanks to
  [@zubair1511983](https://github.com/zubair1511983) ([#648](https://github.com/thtbee/nectarlink/issues/648)).
- **Search in Settings**, on the PC and the phone: type part of a setting's name and pick
  it to go straight there. Thanks to [@unaibenidorm](https://github.com/unaibenidorm) ([#522](https://github.com/thtbee/nectarlink/issues/522)).
- **New settings say so.** After an update, the settings it added have a **New** pill, and so
  does their section in the PC's Settings, until you've looked at that section. A new install
  starts without them. Thanks to [@jed84](https://github.com/jed84) ([#656](https://github.com/thtbee/nectarlink/issues/656)).
- **Updates get their own place in PC Settings.** **Settings › Updates** has the version, the
  check and when it last happened, automatic checks and installs, the channel and What's new.
  Connection & About keeps the version, logs and reporting a problem
  ([#558](https://github.com/thtbee/nectarlink/issues/558)).
- **What's new, in the app.** The sparkle button at the top of the PC app, and on the
  phone's Home, lists what changed since you last looked, in short points by category,
  with a link to the full release notes. A dot on it means something new arrived with an
  update. Thanks to
  [@zzz1465720680](https://github.com/zzz1465720680)
  ([#461](https://github.com/thtbee/nectarlink/issues/461), [#594](https://github.com/thtbee/nectarlink/issues/594)).
- **Fluent theme.** The PC app can look like Windows 11's own apps: Mica, Segoe UI Variable,
  WinUI's toggles, buttons and navigation, and your Windows accent color. Pick it in
  Settings › Appearance ([#295](https://github.com/thtbee/nectarlink/issues/295)).
- **App size.** Settings › Appearance makes the PC app bigger, up to 150%, after a
  restart ([#221](https://github.com/thtbee/nectarlink/issues/221),
  [#260](https://github.com/thtbee/nectarlink/issues/260)).
- **A one-color tray icon.** **Settings › General › Tray icon** shows the NectarLink mark in
  white or black to match the taskbar on Windows, and switches when the taskbar does. It works
  on Linux too, where desktops that recolor tray icons, like KDE Plasma, show it in the panel's
  colors. Thanks to [@jed84](https://github.com/jed84) ([#479](https://github.com/thtbee/nectarlink/issues/479),
  [#555](https://github.com/thtbee/nectarlink/issues/555)).
- **The AppImage tells AppImage managers where its updates are.** It carries update information
  for AppImageUpdate, and each release comes with a `.zsync` file, so tools like AppManager and
  AppImageUpdate find and download only what changed. Releases follow releases; Nightlies keep
  updating through NectarLink itself. Thanks to [@xmha97](https://github.com/xmha97) and [@shuvashish76](https://github.com/shuvashish76)
  ([#672](https://github.com/thtbee/nectarlink/issues/672)).
- **A setup video.** The README shows the whole setup in 74 seconds: installing the phone app,
  pairing by QR code, Assist and Elevated. Thanks to [@aihehye](https://github.com/aihehye) ([#641](https://github.com/thtbee/nectarlink/discussions/641)).
- **A Community section, with the Discord server.** **Settings › Community**, on the phone and the
  PC, has the [Discord server](https://discord.gg/AA2Dp8PYqf), news on X, the code on GitHub and
  **Support NectarLink**, for helping to keep it going, side by side. The "Enjoying NectarLink?"
  prompt has a Support button next to Star on GitHub; it only opens the page when you tap it.
  Now and then after an update, a small ask to come chat on Discord appears too: at most once a
  month, three times in all, and never again after you join.
- **Spanish.** NectarLink is available in Spanish on Android and Windows.
  Thanks to José María Garcia Dominguez, and to
  [@KevinL50-sysadmin](https://github.com/KevinL50-sysadmin) for review passes on it
  ([#348](https://github.com/thtbee/nectarlink/pull/348), [#402](https://github.com/thtbee/nectarlink/pull/402),
  [#438](https://github.com/thtbee/nectarlink/pull/438), [#480](https://github.com/thtbee/nectarlink/pull/480),
  [#547](https://github.com/thtbee/nectarlink/pull/547), [#858](https://github.com/thtbee/nectarlink/pull/858)).
- **Russian.** NectarLink speaks Русский on the phone and the PC. Language (Settings ›
  Appearance on the phone, Settings › General on the PC) picks it, or the system language does.
  Thanks to [@krakotay](https://github.com/krakotay) for reviewing it
  ([#343](https://github.com/thtbee/nectarlink/issues/343)), and to
  [@localzet](https://github.com/localzet) for more natural wording on the phone
  ([#361](https://github.com/thtbee/nectarlink/pull/361)).
- **Japanese.** NectarLink speaks 日本語 on the phone and the PC. Language (Settings ›
  Appearance on the phone, Settings › General on the PC) picks it, or the system language does.
  Thanks to [@sho9029](https://github.com/sho9029)
  ([#437](https://github.com/thtbee/nectarlink/pull/437)).
- **Brazilian Portuguese.** The Android and PC apps speak Brazilian Portuguese
  (Português (Brasil)): pick it in Settings, or they follow the system's language.
  Thanks to [@AlphaOrionisWKG](https://github.com/AlphaOrionisWKG), and to
  [@AlphaOrionisBetelgeuse](https://github.com/AlphaOrionisBetelgeuse) for a polish pass
  ([#375](https://github.com/thtbee/nectarlink/pull/375)).
- **Polish.** The Android and Windows apps can now run in Polish, offered by their
  language pickers or followed from the system language. Thanks to
  [@erykosky](https://github.com/erykosky) ([#253](https://github.com/thtbee/nectarlink/pull/253)).
- **Vietnamese.** NectarLink speaks Tiếng Việt now: on the Android phone and
  the Windows PC, every screen is translated. Language (Settings › Appearance on the
  phone, Settings › General on the PC) picks it, or the system language does. Thanks to
  [@wuwenhou](https://github.com/wuwenhou).
- **Ukrainian.** NectarLink speaks Українська on the phone and the PC. Language (Settings ›
  Appearance on the phone, Settings › General on the PC) picks it, or the system language does.
  Thanks to [@Lik1ch](https://github.com/Lik1ch).
- **Indonesian.** The app on the phone and on the PC now speak Indonesian (Bahasa Indonesia).
  Thanks to [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin)
  ([#811](https://github.com/thtbee/nectarlink/pull/811), [#823](https://github.com/thtbee/nectarlink/pull/823),
  [#824](https://github.com/thtbee/nectarlink/pull/824), [#828](https://github.com/thtbee/nectarlink/pull/828),
  [#831](https://github.com/thtbee/nectarlink/pull/831), [#833](https://github.com/thtbee/nectarlink/pull/833),
  [#835](https://github.com/thtbee/nectarlink/pull/835), [#836](https://github.com/thtbee/nectarlink/pull/836),
  [#839](https://github.com/thtbee/nectarlink/pull/839)).

### Fixed

- **The phone wakes up less while it sits idle.** A PC no longer tells the phone every 30 seconds
  that you're using it unless the phone's **Quiet while you use the PC** is on, and then only
  when that changes; the phone also stops being quiet when every PC disconnects. While the
  phone's screen is off, LocalSend announces it every 5 minutes instead of every 10 seconds
  ([#852](https://github.com/thtbee/nectarlink/issues/852)).
- **The PC's call notification is in the app's language.** Its buttons (Answer, Decline, Silence,
  Mute, Speaker, End) and the line under the caller stayed in English. So did a few other
  notification buttons and lines, such as Accept and Decline on a file someone wants to send, Save
  and Copy on a new photo, Cancel on a send and Update on a new version
  ([#856](https://github.com/thtbee/nectarlink/issues/856)).
- **A phone crash around calls on some phones.** On some phones (an Honor with Android 16 among
  them) Android's list of calls could fail when NectarLink read it, and the app closed; it now
  treats that as no call ([#861](https://github.com/thtbee/nectarlink/issues/861)).
- **Typing on a mirrored phone stays in the field it's meant for.** Letters typed right after Tab
  or Enter could bring the last field's text along, so a user name landed in the password box or
  a sent chat message came back, and with Elevated on, an accented letter could erase the letters
  typed just before it. The phone now keeps what it just typed only for that same field, and lets
  go of it as soon as anything else changes the field.
- **A photo deleted far down the Photos page leaves the list.** One past the first 120 stayed on
  screen after the phone had deleted it, and deleting it again said the phone needed All files
  access. It now goes as soon as the phone has deleted it, from the grid or the viewer.
- **A PC's finished task stays quiet when its notifications are off.** With a PC's notifications
  turned off on the phone, a task it watched still popped up a "finished" notification when it
  ended. Now its end only takes down the "running" one.
- **Links to addresses with letters like ü open.** An `http://` link such as `http://bücher.de`
  was refused as not a web link when the phone sent it to the PC or you opened it again from the
  Timeline.
- **Two files with the same name arriving at once are both kept.** A transfer, a LocalSend upload
  and a Continuity Camera photo each picked a free name in Downloads on their own, so two
  finishing at the same moment with the same name could end with one replacing the other. They
  now take turns.
- **Files dropped on a mirror window go to that window's phone.** With two mirror windows open,
  a drop onto the one that wasn't active could send the files to the other phone, and links or
  text dropped there were taken too. Now only files are taken, by an online window, with a
  highlight while you drag. Thanks to [@aihehye](https://github.com/aihehye)
  ([#847](https://github.com/thtbee/nectarlink/pull/847)).
- **Unlock with phone says when NectarLink isn't in Program Files.** Windows loads its sign-in
  part only from there, so on a copy installed in another folder the switch asked for an
  administrator and then failed with "Windows didn't allow it". The row now says it needs the
  default folder and its switch stays off, with no prompt
  ([#783](https://github.com/thtbee/nectarlink/issues/783)).
- **An app window that can't open says why.** When the phone couldn't start the app, its
  window only said the app closed. The phone now passes on what Android said went wrong (for
  example that the app's main screen doesn't exist), and the window on the PC shows it. Thanks to [@mdziczkowski](https://github.com/mdziczkowski)
  ([#760](https://github.com/thtbee/nectarlink/issues/760)).
- **Wireless debugging's pairing code can be typed in the app too.** On some tablets, like a
  Xiaomi Pad 5 on MIUI 13, the notification's **Enter code** showed no field to type in, so
  Elevated couldn't be set up over Wi-Fi. The notification now also has **Type in app**, and
  Settings has **Type the code**: a small box that opens beside Settings in split screen, where
  the pairing code stays up ([#669](https://github.com/thtbee/nectarlink/issues/669)).
- **The touchpad moves a tablet's pointer as fast as a PC's.** The phone's moves were turned into
  the same number of pixels on the tablet, so on a bigger screen they covered less of it, and the
  tablet's own pointer speed setting was cancelled out. A move now crosses as much of the tablet's
  screen as of a PC's, and both the phone's **Touchpad speed** and the tablet's pointer speed
  count. Thanks to [@kedar284](https://github.com/kedar284) ([#651](https://github.com/thtbee/nectarlink/issues/651)).
- **The Keep phone screen off switch in Settings shows what's set and turns off again.** It
  always looked off and didn't move when clicked, while each click still saved it as on, so the
  phone's screen kept going off for mirroring and app windows with no way to undo it there. Thanks
  to [@Deliond](https://github.com/Deliond) ([#664](https://github.com/thtbee/nectarlink/issues/664),
  [#616](https://github.com/thtbee/nectarlink/issues/616)).
- **The PC's sound controls on the phone's Home have a section of their own.** What the PC
  plays, its volume, the microphone and the phone's sound on the PC sat between two sections
  with no title, so they looked like part of the one above, more so when it was folded. They're
  now under **Sound & Media**, which folds like the others, and the PC's Wi-Fi and Bluetooth
  switches moved to **System & Power** ([#770](https://github.com/thtbee/nectarlink/issues/770)).
- **The phone app no longer closes when the Timeline grows while it's open.** New entries arriving,
  or **Load more**, could make the list look up a day heading that hadn't been worked out yet, and
  the app crashed ([#699](https://github.com/thtbee/nectarlink/issues/699)).
- **The Connection Doctor on Windows no longer warns about Tailscale without an exit node.** It
  flagged any VPN adapter that was up, though one that only carries its own network, like
  Tailscale with no exit node, leaves the phone's path to the PC alone. Now it warns only about
  a VPN that takes the internet traffic. Thanks to [@scropion86](https://github.com/scropion86)
  ([#774](https://github.com/thtbee/nectarlink/issues/774)).
- **Typing on a tablet from the phone keeps its clipboard clean.** A word picked from the phone
  keyboard's suggestions went through the tablet's clipboard to be pasted, so every suggestion
  showed up there. Plain text is now typed letter by letter; only text that can't be typed that
  way, like emoji, is still pasted ([#651](https://github.com/thtbee/nectarlink/issues/651)).
- **The PC and the phone stay connected on networks with global IPv6 or public addresses.** On
  a home network where the ISP gives out IPv6 (common in India), or an office or university network
  numbered from a public range, the PC took the connection for one over the internet and closed it
  seconds after it opened, again and again. Addresses inside the PC's own networks now count as
  local, and pairing codes include them ([#774](https://github.com/thtbee/nectarlink/issues/774),
  [#779](https://github.com/thtbee/nectarlink/issues/779), [#796](https://github.com/thtbee/nectarlink/issues/796)).
- **The PC reconnects by itself on home networks numbered outside the usual private ranges.**
  After a restart without **Connect over mobile data**, it found the phone over mDNS but didn't
  count it as on the same network ([#131](https://github.com/thtbee/nectarlink/issues/131)).
- **A PC on the phone's own hotspot or USB tethering connects directly again.** With only mobile
  data, the phone took the link it shares with the laptop for no network at all: it stopped looking
  for its PCs, showed no network, and announced itself on mobile data, where the PC never heard it.
  So the two only met over the USB debugging tunnel or not at all. The phone now counts its hotspot
  and USB, Bluetooth or Ethernet tethering as a local network, looks for its PCs there, and lets them
  find it there. With only mobile data, Known networks only doesn't hold it back.
- **Pairing could fail over Tailscale on PCs with Hyper-V, WSL, Docker or VMware,** since their
  adapters could push the Tailscale address out of the pairing code.
- **NectarLink starts even when the network isn't up yet at sign-in.** Starting with
  Windows while the network was still coming up could stop it with "Service 'mdns'
  error" until it was started again. It now starts without finding phones on the network
  and turns that on as soon as it can. Thanks to [@AdamB2023](https://github.com/AdamB2023)
  ([#466](https://github.com/thtbee/nectarlink/issues/466)).
- **The phone stops trying to reach PCs when it can't.** With no Wi-Fi, Ethernet or VPN,
  and Connect over mobile data off, it no longer dials every two minutes in the background:
  it waits until a network comes back, which saves battery away from home, and its
  notification says it's waiting for Wi-Fi. A USB cable to the PC still connects. Thanks to [@ThePharaohArt](https://github.com/ThePharaohArt)
  ([#397](https://github.com/thtbee/nectarlink/issues/397)).
- **A phone on a cable comes back sooner after its connection stalls.** When the session over the
  USB cable stopped answering, the cable's tunnel itself was left open, and the PC kept dialing
  into it for a minute or more, or for good, while adb still showed the phone. The tunnel is now
  closed with the dead session, and a new one opens within seconds. Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#709](https://github.com/thtbee/nectarlink/pull/709)).
- **USB connects after a restart without starting adb yourself.** When no adb server is
  running, NectarLink starts one, using the adb from Android Studio's SDK folder or your
  `PATH`, and tries again every minute until one answers. The Connection Doctor says whether
  adb is running, with a Start adb button, or missing. Thanks to
  [@Asofwar](https://github.com/Asofwar) ([#360](https://github.com/thtbee/nectarlink/pull/360), [#322](https://github.com/thtbee/nectarlink/issues/322)).
- **USB with adb on another port.** When `ANDROID_ADB_SERVER_PORT` is set, the PC now looks for
  phones on that port everywhere, Connection Doctor included, instead of only on 5037. After it
  starts adb, it looks for a phone right away instead of up to 2 seconds later. Thanks to
  [@UnnamedPeople-Chin](https://github.com/UnnamedPeople-Chin) ([#843](https://github.com/thtbee/nectarlink/pull/843)).
- **A phone connected to the PC's `adb` over Wi-Fi no longer shows as USB,** or sends
  everything through that slower route ([#275](https://github.com/thtbee/nectarlink/issues/275)).
- **Pairing over a USB cable needs a computer on adb.** The phone now pairs over its USB
  connection without pairing mode only when the computer reached it through adb, and after a
  pairing over USB is declined or fails, it needs pairing mode for a few minutes. With a PC still
  on 0.1.5 or older, plugging in no longer pairs by itself: pair by QR code or the 6-digit code
  instead, or update the PC.
- **Pairing from the PC's list of nearby phones works.** Picking a phone there said it
  couldn't reach the phone, because the phone only took pairing it started itself. While
  its pairing screen is open, the phone now accepts it from either side.
- **Pair nearby** no longer keeps listing a device you've just paired, and when the other
  device isn't on its pairing screen it says to open it, instead of "Couldn't reach the PC".
  A PC's page shows its transfers too. Thanks to [@krakotay](https://github.com/krakotay)
  ([#514](https://github.com/thtbee/nectarlink/issues/514), [#515](https://github.com/thtbee/nectarlink/issues/515)).
- **Cancelling pairing always stops it,** even at the last moment, and a pairing code
  pairs one device.
- **Pairing fits a phone held sideways.** In landscape or a short window, the QR scanner, the code
  and the list of nearby PCs ran off the screen; wide windows now show two panes and short ones
  scroll. Thanks to [@aihehye](https://github.com/aihehye) ([#529](https://github.com/thtbee/nectarlink/issues/529), [#690](https://github.com/thtbee/nectarlink/pull/690)).
- **Stop reconnecting stops at once.** Right after turning it on, a device could still dial
  once, and the other side showed it connected for a moment. The other side also no
  longer flashes it as connected each time it tries to reach a device that has stopped.
- **The PC stays on the phone you picked when its list reorders.** When a phone paired
  earlier came back online and moved up the list, a page open for another phone could
  act on the one that took its place, such as taking a photo with the wrong phone.
- **A failure in one of the phone's answers to the PC no longer takes the connection down.**
  It's caught and kept for problem reports with where it happened. The answers that protect the
  phone's key no longer turn an unexpected error into a crash either: the core gets an error it
  handles, like the other answers ([#597](https://github.com/thtbee/nectarlink/issues/597),
  [#846](https://github.com/thtbee/nectarlink/issues/846)).
- **Transfers, rings and pairing catch up when the app falls behind.** In a very busy
  moment the app can miss some of what happens; a transfer could then stay "receiving", a
  ring stay on screen or pairing wait forever. The app now gets what it missed.
- **The Windows app connects sooner after it starts.** Checking whether the graphics card
  decodes H.265 no longer holds up the start; it's offered to phones once the check is done.
  Thanks to [@aihehye](https://github.com/aihehye) ([#539](https://github.com/thtbee/nectarlink/pull/539)).
- **WireGuard tunnels no longer fill the Linux log with mDNS errors.** Interfaces that
  can't multicast are skipped. Thanks to [@c4g7-dev](https://github.com/c4g7-dev)
  ([#337](https://github.com/thtbee/nectarlink/pull/337)).
- **Waking a PC through another device says when no packet went out**, instead of
  reporting success. Thanks to [@localzet](https://github.com/localzet) ([#385](https://github.com/thtbee/nectarlink/pull/385)).
- **The PC's Doctor no longer warns about a VPN for Windows' own tunnels** (Teredo,
  IP-HTTPS, 6to4, ISATAP) or a PPPoE internet connection, and when it does warn, it names the
  adapter it means. Thanks to [@Tuna321](https://github.com/Tuna321)
  ([#662](https://github.com/thtbee/nectarlink/issues/662)).
- **The mirror keeps moving with the phone's screen off.** With Elevated on Android 15 and newer,
  Turn phone screen off turned the built-in display itself off, so the mirror stopped on its last
  picture; now only the panel goes dark and the display keeps running behind it, as scrcpy does.
  When the mirror runs through screen capture instead of Elevated, the screen no longer goes dark
  and the phone just stays awake. On Android 16, setting the brightness to 0 right after could wake
  the screen again, dim but lit; it now stays off. Thanks to
  [@yiriyangguang](https://github.com/yiriyangguang) ([#683](https://github.com/thtbee/nectarlink/issues/683),
  [#520](https://github.com/thtbee/nectarlink/issues/520), [#217](https://github.com/thtbee/nectarlink/issues/217)).
- **A maximized or full-screen mirror window stays that way when the phone turns.** Only the
  picture turns inside it now; before, the window jumped to a new size and lost its maximized state.
  Thanks to [@UmarAlMukhtar](https://github.com/UmarAlMukhtar) ([#736](https://github.com/thtbee/nectarlink/issues/736), [#753](https://github.com/thtbee/nectarlink/pull/753)).
- **The phone's screen window keeps the phone's shape, and its size.** Resizing it no
  longer leaves black bars: a moment after, it fits the phone's shape again. It opens
  at the size you left it, also when the phone turns. Thanks to
  [@MikeWilliams-UK](https://github.com/MikeWilliams-UK) ([#358](https://github.com/thtbee/nectarlink/issues/358)).
- **The mirror's toolbar no longer stays over the app.** It stayed up the whole time the
  phone's screen was off or a recording ran, covering the app's top bar. It now shows only
  when you point at it, and a small badge shows recording and the screen being off
  ([#340](https://github.com/thtbee/nectarlink/issues/340)).
- **Resizing a window is smooth on Windows.** Dragging the edge of an app window, the
  mirror or the main window often froze for a second at a time. Thanks to
  [@rus152](https://github.com/rus152) ([#367](https://github.com/thtbee/nectarlink/pull/367)).
- **Mirroring with Elevated on phones that can't share their sound from it.** On some
  phones (Android 17 on MagicOS) capturing the phone's sound failed in a way that stopped
  Elevated altogether, so mirroring asked for screen-capture consent and root was asked for
  again. Now the screen still mirrors without a prompt, just without the phone's sound.
  Thanks to [@yiriyangguang](https://github.com/yiriyangguang)
  ([#518](https://github.com/thtbee/nectarlink/issues/518)).
- **App windows open with Elevated on ROMs that treat their display as screen sharing.**
  Some Android 13 ROMs refused the display an app window draws into, because the shell
  user only has the screen capture permission from Android 14, and fell back to the
  screen sharing prompt. NectarLink now makes a private display there, which needs no
  such permission. Thanks to [@Rajdave69](https://github.com/Rajdave69) ([#136](https://github.com/thtbee/nectarlink/issues/136)).
- **App windows aren't offered on phones that can't run apps on another display** (some Android
  Go phones), instead of opening the app on the phone's own screen
  ([#635](https://github.com/thtbee/nectarlink/issues/635)).
- **Recording a mirror saves on Windows when the phone streams H.265.** It stopped with
  "required headers were not provided", since the recording was written as H.264. On
  Linux, an H.265 mirror says it can't be recorded yet instead of failing at the end.
  Thanks to [@znbaboy](https://github.com/znbaboy) ([#393](https://github.com/thtbee/nectarlink/issues/393)).
- **A PC's gamepad works in phone games.** Playing on a mirrored phone with a controller
  on the PC, the phone read its buttons in the wrong order (B left the game, others did
  nothing) and had forward and back the wrong way round. Buttons, sticks, triggers and the
  D-pad now arrive as the phone expects. Thanks to
  [@unamed666](https://github.com/unamed666)
  ([#433](https://github.com/thtbee/nectarlink/discussions/433)).
- **A mirrored phone could scroll by itself from a Linux PC.** The app took any joystick
  device for a game controller, a laptop's motion sensor too, and sent its tilt to the
  phone as a held stick. Only real controllers count now
  ([#332](https://github.com/thtbee/nectarlink/issues/332)).
- **Pressing Enter or Backspace from the PC threw some apps back to their first
  screen,** Snapchat's camera for one. With Elevated these keys went through a
  virtual USB keyboard, and adding one can make Android restart an app. They're
  now sent like any other typed key, and the phone's own keyboard is no longer
  hidden after you press one.
- **Quitting the PC app with a mirror open no longer crashes it on the way out,** nor, on
  Linux, quitting or logging out with a phone's screen or an app window open.
- **A cut-off video stream counts as an error, not a clean end.** Phone screen, webcam
  and microphone streams also reject a packet length that doesn't fit before using it.
  Thanks to [@localzet](https://github.com/localzet) ([#362](https://github.com/thtbee/nectarlink/pull/362)).
- **Viewing the PC's screen on the phone starts cleanly every time.** Reopening the viewer, or coming
  back to it, could reuse a screen picked in an earlier session that the PC no longer has, and a
  stop could arrive after the next start. Thanks to [@vladikchi](https://github.com/vladikchi) ([#778](https://github.com/thtbee/nectarlink/pull/778)).
- **Sharing a Linux PC's screen with the phone takes much less CPU on Wayland.** The picture is
  scaled down on the graphics card before it's read back, and on a PC whose displays are all on
  NVIDIA, it's encoded there too, without coming through the CPU at all. If that can't start, the
  usual capture takes over. Thanks to [@vladikchi](https://github.com/vladikchi) ([#742](https://github.com/thtbee/nectarlink/pull/742)).
- **A Linux PC that starts before its desktop portal can still share its screen.** On a session
  where NectarLink started first (seen on COSMIC), phones were told sharing wasn't supported until
  NectarLink restarted. Thanks to [@krakotay](https://github.com/krakotay) ([#743](https://github.com/thtbee/nectarlink/pull/743)).
- **Showing the PC's screen no longer closes the app on Wayland.** Without GStreamer's
  PipeWire plugin, a Wayland session fell back to X11 capture, which some compositors
  answer with an error that ended the app. The phone now says sharing failed instead
  ([#548](https://github.com/thtbee/nectarlink/issues/548)).
- **Showing the PC's screen on Wayland is steadier.** Stopping it no longer panics during
  cleanup, and when the OpenGL capture stalls or comes out black it tries the plain PipeWire
  path again on a fresh connection. Thanks to [@krakotay](https://github.com/krakotay)
  ([#540](https://github.com/thtbee/nectarlink/pull/540)).
- **Sharing the PC's screen on Wayland recovers when the desktop doesn't answer.**
  Starting it while the desktop was locked (on COSMIC, say) left the phone on
  Connecting, and every later try got stuck behind the first. Each try now waits up to
  20 seconds for the screen sharing permission and then lets go, and the phone says
  sharing failed and offers to reconnect. Thanks to [@krakotay](https://github.com/krakotay)
  ([#403](https://github.com/thtbee/nectarlink/pull/403)).
- **On Linux with Wayland, the PC remembers which screen you picked to share,** so Control PC
  doesn't ask again each time NectarLink restarts.
- **Text from the phone types correctly in Windows apps such as Notepad.** It could come out as
  one letter repeated ("ttttt" for "great", "tttttt" for "or not"), most often with voice typing,
  or lose or double letters when voice typing rewrote a phrase. The PC now types letters your
  keyboard layout has with its keys, slowly enough for Notepad to read every character
  ([#52](https://github.com/thtbee/nectarlink/issues/52)).
- **The phone's box for typing on the PC grows to four lines,** and you can select and edit
  anywhere in it ([#52](https://github.com/thtbee/nectarlink/issues/52)).
- **With the phone's keyboard open in Remote, a strip of touchpad stays above it** when
  there's room, so you can move the pointer without closing the keyboard
  ([#52](https://github.com/thtbee/nectarlink/issues/52)).
- **Type on phone shows what you've typed** instead of only the last key, which looked
  like it took one letter, and says to tap a text box on the phone first
  ([#116](https://github.com/thtbee/nectarlink/issues/116)).
- **A drag on the touchpad never leaves the PC's mouse button held**, even if the screen
  is left midway.
- **Faster sharing.** Big files move up to about 75% faster once going, a transfer starts two to
  three times sooner (files are hashed on several threads, and phone files while they're copied),
  the USB cable's tunnel carries about twice as much, and a copied text or link no longer waits
  for a file transfer to the same device to finish.
- **A file transfer resumed after a pause no longer fails** with "a file got shorter while
  sending", or reads from the wrong place in the file, when the paused attempt's reader was
  still going.
- **Sharing a link or text to the PC from another app asks first.** The phone shows what's shared
  and which PC it goes to, and sends it once you tap **Open** or **Send**. Files you share still go
  at once. Each device also has its own switch for opening links from the other, in
  **Settings › Devices**.
- **Documents the PC hands off no longer open by themselves on the phone.** Tap **Open** on the
  notification, or turn on **Open files shared from the PC** in Settings › Permissions › Photos and
  videos to have them open as they arrive, like the PC's own setting.
- **Links from the PC open with the phone's notifications off.** With NectarLink open they
  open at once; otherwise they come as a notification and never open over what you're doing.
- **The share sheet says "Send with NectarLink".** It said "Send to PC", but it sends to
  whichever paired device is connected, another phone included. Each device still shows
  by name next to it. Thanks to [@FlootingDream](https://github.com/FlootingDream)
  ([#458](https://github.com/thtbee/nectarlink/issues/458)).
- **Sending to a LocalSend device no longer says it's offline.** It wasn't a paired device, so the
  PC and the phone said "offline, will send when it's back" though the files were going out.
- **LocalSend receiving holds up better on a busy or unfriendly network.** One device
  can no longer crowd out the others or fill the list of LocalSend devices.
- **Cancelling a LocalSend receive ends it at once,** also when you accepted it and the
  sender hasn't started: it could stay "receiving". A cancel at the last
  moment is no longer reported as received, a file that fails to save to another drive
  leaves no broken copy, and a write error at the very end now fails the file.
- **Saving a file to the phone from the PC twice at once can't mix the two.** The second
  is turned away instead of writing into the same unfinished file.
- **A file saved from the PC over one on the phone's SD card is never left half
  written** when saving fails; the old one stays as it was.
- **Show in folder opens the right folder when a file's path has a space in it,** instead of
  Documents or the Desktop ([#264](https://github.com/thtbee/nectarlink/issues/264)).
- **Phone storage in File Explorer catches up with the phone.** Files deleted on the phone kept
  showing. Every folder already open in File Explorer is now read again when the phone connects,
  so files deleted on the phone while it was away, or before the app started, go from the PC
  too. Files you added on the PC that haven't reached the phone stay
  ([#328](https://github.com/thtbee/nectarlink/issues/328)).
- **Deleting a downloaded file in phone storage failed.** Sending it to the Recycle Bin said
  "The cloud operation was unsuccessful" and still deleted it on the phone. It now goes to
  the Recycle Bin and leaves the phone, and a file is only deleted on the phone once Windows
  has really deleted it ([#328](https://github.com/thtbee/nectarlink/issues/328)).
- **Folders in the phone's folder in File Explorer can be deleted.** Explorer moves a folder to the
  Recycle Bin, and NectarLink turned that down, so the folder stayed. Now it leaves the phone and
  goes to the Recycle Bin as plain files you can open or restore, which go back to the phone.
  Files only on the phone are deleted for good, as before. Explorer's test before a move to the
  Recycle Bin no longer deletes a folder's files on the phone when the move then fails. Thanks to
  the reporter of [#786](https://github.com/thtbee/nectarlink/issues/786).
- **File Explorer no longer waits on a phone folder with an odd file name, and NectarLink always
  quits.** Android allows names Windows can't store, such as `aux.c` or `a:b.txt`; one of them made
  the whole folder's listing fail, and Explorer waited about a minute for an answer that never came.
  Those names are left out now, and a listing that still fails is answered at once. If quitting
  hangs, NectarLink now ends after 10 seconds instead of staying open, which kept the next start
  out and could hold up Explorer, and the log says which step hung. Thanks to
  [@marceleno1717](https://github.com/marceleno1717) ([#463](https://github.com/thtbee/nectarlink/issues/463)).
- **The PC app does less in the background while a phone is connected.** The phone's folder in
  File Explorer was set up again on every connection update, about every 15 seconds, and when
  that failed it was retried just as often. Now it's only when the phone connects or
  disconnects, and a failure waits a minute, then longer.
- **NectarLink starts on Windows installs without `cldapi.dll`.** Some trimmed Windows
  builds remove the Cloud Files API, and the app stopped with "cldapi.dll was not found".
  It now starts there, with the phone folders in File Explorer off. Thanks to
  [@Akbardaging](https://github.com/Akbardaging) ([#499](https://github.com/thtbee/nectarlink/issues/499)).
- **Folder sync is quicker with many files.** Comparing a big folder no longer slows down
  with the square of its file count. Thanks to [@aihehye](https://github.com/aihehye)
  ([#537](https://github.com/thtbee/nectarlink/pull/537)).
- **Folder sync stops copying the same files every minute.** A folder pair that nothing had
  changed could keep showing "Syncing with your phone" while the app said the folders were up to
  date. A phone that can't keep a copy's date, a folder or name spelled with other capitals or
  accents on one side, and a copy that kept failing each made the same files look new on every
  pass. Sync now remembers each side's own date, matches names the way both file systems do, and
  waits longer before trying a failing copy again. The notification only shows once a file has
  gone across, and Sync now says when files couldn't be copied. Files Windows keeps for itself,
  such as `desktop.ini` and a music player's hidden album art, stay on the PC. Two files on one
  side whose names differ only that way are left alone, so removing a deleted file can't take the
  other with it. An edit made on the phone just as a pass finishes still comes to the PC, and the
  PC's version of a file edited on both sides is never replaced unless its conflict copy was made.
  That holds for a file never synced before, too, and for one whose name was shared for a while:
  the newer date no longer wins on its own. A conflict copy is only made when the two copies really
  differ, so pairing folders that already match makes none, and a second conflict on the same day
  no longer replaces the first one's copy. Once only one file is left under a name that was shared,
  it's compared byte for byte with the other side before anything is removed or replaced, and a
  file edited on the PC while it's being compared waits for the next pass. Syncing one way to the
  phone, the PC's copy is sent across once instead, so an edit that kept the file's size isn't
  missed.
- **Switches under Photo backup could miss a click** while photos were copying.
  Each copied file rebuilt the row.
- **Photos load faster.** The phone makes thumbnails several at a time and only reads one page
  of its gallery per request, and the PC asks for more than one batch at once, visible photos
  before album covers. Going back to Photos no longer reloads everything. Thanks to
  [@aihehye](https://github.com/aihehye) ([#583](https://github.com/thtbee/nectarlink/pull/583)).
- **Photos on the PC no longer slows the whole app down with thousands of photos.** Each
  thumbnail that arrived made the PC rebuild the entire gallery, so with a large library
  everything lagged while the grid filled in. Thanks to
  [@w-rakeeb](https://github.com/w-rakeeb) ([#442](https://github.com/thtbee/nectarlink/issues/442)).
- **Photos loads more than the first page.** Dragging the scrollbar to the bottom stopped short
  of it, and a first page that didn't fill the window never asked for more, so some galleries
  showed only their first 80 photos. Thanks to [@aihehye](https://github.com/aihehye)
  ([#533](https://github.com/thtbee/nectarlink/issues/533), [#588](https://github.com/thtbee/nectarlink/pull/588)).
- **Photos taken sideways show upright.** Photos that store their rotation as a flag, as many
  phones do, showed on their side in Photos on the PC. Thanks to
  [@svenvdmeer](https://github.com/svenvdmeer)
  ([#559](https://github.com/thtbee/nectarlink/issues/559)).
- **HEIC photos show full size in the Photos viewer.** The PC can't read HEIC itself, so the
  viewer stayed empty. The phone now makes a JPEG of such a photo for the viewer (Android 9 and
  newer), while Copy, Save, Share, Open in Photos and dragging out still get the original. With a
  phone app from before this version, the viewer shows the photo's preview and says that Open in
  Photos shows it in full. Thanks to [@svenvdmeer](https://github.com/svenvdmeer)
  ([#559](https://github.com/thtbee/nectarlink/issues/559)).
- **Clicking Play on a phone video in Photos more than once downloads it once.** The button shows
  that it's fetching and waits. Thanks to [@SolomonNumb1](https://github.com/SolomonNumb1)
  ([#666](https://github.com/thtbee/nectarlink/pull/666)).
- **Deleting photos from the PC counts what the phone deleted correctly**, and a phone
  can't claim more than were asked for. Thanks to [@localzet](https://github.com/localzet) ([#395](https://github.com/thtbee/nectarlink/pull/395)).
- **Handoff spots videos and maps in links with a port**, like `youtube.com:443`, and
  keeps a Vimeo time right, even in a link that already had one. Thanks to
  [@localzet](https://github.com/localzet) ([#391](https://github.com/thtbee/nectarlink/pull/391),
  [#405](https://github.com/thtbee/nectarlink/pull/405)).
- **NectarLink leaves the Windows clipboard alone when it isn't sending it.** It read every copy,
  whole screenshots included, even with clipboard sharing off, and could keep Snipping Tool from
  saving a screenshot. With sharing on, it now waits for an app that writes in steps to finish,
  waits longer each time the clipboard is busy, never copies an image too big for the phone, and
  the Shelf reads only the copied text, once per copy. Thanks to [@Snoopiam](https://github.com/Snoopiam) ([#688](https://github.com/thtbee/nectarlink/issues/688)).
- **A clipboard picture that couldn't be previewed no longer keeps a CPU core busy.** The PC
  tried to make its preview again and again, hundreds of times a second, for as long as it ran.
  Thanks to [@leeefun](https://github.com/leeefun) ([#730](https://github.com/thtbee/nectarlink/issues/730)).
- **Copy and paste on the phone works with Elevated on** for phones where it pasted nothing in
  every app (a Xiaomi with HyperOS). Elevated only watches the clipboard while some device takes
  the phone's copies by itself, so with **Share my clipboard with it** off for every device, it
  doesn't touch the clipboard. Thanks to [@golip37](https://github.com/golip37)
  ([#655](https://github.com/thtbee/nectarlink/issues/655)).
- **The phone's clipboard setting says Elevated is on however it was started,** and takes
  you to Elevated's settings ([#110](https://github.com/thtbee/nectarlink/issues/110)).
- **On GNOME with Wayland, text copied on the phone is no longer replaced** by what was on the
  PC's clipboard once NectarLink got focus.
- **A phone asks before it plays the PC's sound.** Use phone as speaker, turned on from a phone,
  sent everything the PC played, calls included, to that phone without a word on the PC. The first
  time a phone asks, the PC now asks you, and remembers a phone you allow.
- **Sound between the phone and the PC stutters less on a busy Wi-Fi.** The phone's sound on the PC
  played a gap at every Wi-Fi delay longer than its buffer, again and again; when it keeps
  stalling, the PC now waits for more sound before playing on, up to 300 ms, and goes back to the
  buffer setting once it's steady. The phone as the PC's speaker threw away the sound that arrived
  in a burst after a delay and then ran dry at the next one; it now keeps up to three buffers and
  gathers a whole buffer again after running dry. Both say in their logs how often it happened.
  Thanks to [@crazyfinger](https://github.com/crazyfinger) ([#624](https://github.com/thtbee/nectarlink/issues/624),
  [#600](https://github.com/thtbee/nectarlink/issues/600)).
- **Phone as speaker no longer plays the PC's sound twice or loops into distortion.** Together
  with the phone's sound on the PC (or a mirror with sound), it could loop into loud distortion
  on Windows, and it could play the PC's sound twice on the phone. The PC's sound sent to the
  phone now leaves out NectarLink's own while NectarLink is playing a phone's sound, and the
  phone doesn't send the PC's sound back with its own
  ([#281](https://github.com/thtbee/nectarlink/issues/281)).
- **Phone sound on this PC turned itself off after a second** on phones that refuse
  Elevated's sound capture. The phone now asks you instead, as it does without
  Elevated ([#228](https://github.com/thtbee/nectarlink/issues/228)).
- **Phone sound through Elevated is no longer almost silent on the PC.** It has a volume of
  its own that starts low, so NectarLink now turns it up
  ([#94](https://github.com/thtbee/nectarlink/issues/94)).
- **Phone sound on this PC keeps the phone awake** and its Wi-Fi out of power saving, as
  mirroring already did. With only the sound going, neither was held
  ([#94](https://github.com/thtbee/nectarlink/issues/94)).
- **With two phones connected, Phone sound on this PC plays the phone selected on Home,** not
  the first one. Thanks to [@krakotay](https://github.com/krakotay).
- **Windows shows its volume pop-up when the phone's volume buttons change the PC's volume.** With
  **Volume buttons control your PC** on, the buttons now press the PC's own volume keys, so the
  volume shows on screen as it does for a key on the PC. The volume slider on the phone still sets
  the level quietly. Thanks to [@Deliond](https://github.com/Deliond) ([#643](https://github.com/thtbee/nectarlink/issues/643)).
- **The phone's volume buttons work for the phone while it plays something itself,** with
  **Volume buttons control your PC** on and the PC playing too. They went to the PC, so the phone's
  own volume couldn't be changed. Thanks to [@Deliond](https://github.com/Deliond)
  ([#643](https://github.com/thtbee/nectarlink/issues/643)).
- **The PC's volume no longer jumps to full when an app opens on some phones** (HyperOS) while
  the phone's volume buttons control the PC. A sudden jump up that isn't from the buttons or the
  volume panel is left alone; turning it down always works
  ([#643](https://github.com/thtbee/nectarlink/issues/643)).
- **The PC's volume slider works on phones that ignore the normal request,** like iQOO on
  FuntouchOS, when Elevated is on ([#266](https://github.com/thtbee/nectarlink/issues/266),
  [#192](https://github.com/thtbee/nectarlink/issues/192)).
- **The phone's list of the PC's audio outputs scrolls,** so a PC with many of them shows them
  all.
- **A phone's music no longer comes back to the phones from a Windows PC.** The PC shows a phone's
  media in Windows' media controls, and could then send it on to phones as if it played on the PC,
  showing on the phone that plays it and on any other. Thanks to
  [@FlootingDream](https://github.com/FlootingDream) ([#653](https://github.com/thtbee/nectarlink/issues/653)).
- **A paired phone's music stays on that phone.** When two phones were paired, music
  playing on one showed up in the other's media controls. Only a PC's players show there
  now ([#454](https://github.com/thtbee/nectarlink/issues/454)).
- **The phone's seek bar for what the PC plays stays put.** It disappeared whenever a
  player on the PC dropped its timeline for a moment, around play and pause, and while
  the phone was locked or asleep and the PC's player stopped reporting it for a while
  during playback. Thanks to
  [@znbaboy](https://github.com/znbaboy) ([#392](https://github.com/thtbee/nectarlink/issues/392)).
- **The PC app's album art cache no longer grows without limit.** It kept every cover of everything
  played on the PC (166 MB after a month on one PC), and now keeps the newest 90.
- **The caller's photo stays on a call's notifications** once it's answered, and on a missed call,
  not only while it rings. Thanks to [@c4g7-dev](https://github.com/c4g7-dev) ([#694](https://github.com/thtbee/nectarlink/pull/694)).
- **"Call with" didn't show for phones with two SIMs.** On newer Android the phone
  couldn't list its SIMs, so the PC never offered the choice
  ([#334](https://github.com/thtbee/nectarlink/issues/334)).
- **The dial pad's Call with options stay inside the card.** With two SIMs and WhatsApp, the last
  option ran past the card's edge; they now wrap onto another line when they don't fit.
- **A phone number clicked on Linux opens the dialer.** It was sent to the phone as a link
  instead, unlike on Windows ([#611](https://github.com/thtbee/nectarlink/issues/611)).
- **A voice recording keeps going after the phone's sound system restarts,** instead of
  recording silence to the end, and the phone's microphone on a PC ends rather than
  hang when the microphone stops answering.
- **The phone as a webcam recovers when Android takes its video encoder away.** It
  starts it again, or ends the stream, instead of leaving the PC a frozen picture.
- **The phone's webcam preview cut off a portrait picture,** though the PC got all
  of it. The preview now shows what's being sent.
- **The flashlight works from the PC while the phone is a webcam.** The phone's camera is busy then,
  so the flashlight button now switches the webcam's own torch, and shows it, instead of failing.
  The button also follows the webcam starting and stopping, so it never shows a torch that's off
  as on. Thanks to [@jerrywoo96](https://github.com/jerrywoo96) ([#353](https://github.com/thtbee/nectarlink/issues/353)).
- **The virtual camera rests on Linux.** With the phone's camera off, NectarLink Webcam kept
  redrawing its placeholder, using about a third of a CPU core; it now draws it once. Thanks
  to [@vladikchi](https://github.com/vladikchi)
  ([#566](https://github.com/thtbee/nectarlink/pull/566)).
- **The webcam on Linux sends the resolution you pick.** The virtual camera always ran at 720p,
  so 1080p and 4K were scaled down. It now uses the size chosen in Camera & Audio. A change made
  while an app has the camera open applies once that app closes it, and a size the camera turns
  down is tried again half a minute later. Thanks to
  [@pa-philos](https://github.com/pa-philos) ([#830](https://github.com/thtbee/nectarlink/issues/830)).
- **A text sent from the PC stays in the conversation** until the phone lists it. Some phones
  store a sent text late or not at all, and it vanished from the PC though it had gone out.
- **What you type in Messages on the PC stays when you go to another page.** A half
  written text came back empty after a look at Calls or Settings; it now waits in its
  conversation until you send it or clear it.
- **A first text to someone new that fails to send comes back to the box,** with the
  number and the picture, instead of being lost.
- **A chat reply from the PC that fails says "Not sent".** It said "Sending…" for good,
  then vanished.
- **Pictures and files attach to texts on Linux and macOS.** Picking one turned its path
  into a relative one, so nothing was attached.
- **A text's notification opens the conversation.** Clicking a text message's notification on
  the PC brings up NectarLink on that phone's Messages page, with the conversation open at the
  message, ringed for a moment. This works wherever a notification reports its click: Windows
  and Linux now, and macOS once its notifications do. Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#551](https://github.com/thtbee/nectarlink/pull/551)).
- **Messages stays where you were.** Conversations open at the latest message, every time: on the
  first sync, when you open one again, and after you send a message, which no longer jumps
  somewhere else. Choosing an unread conversation low in the list no longer sends the list back to
  the top, and opening a conversation no longer makes its messages blink and jump while it loads:
  it opens at its newest message once, and older messages loaded above, a picture arriving or a new
  text don't move what you are reading. A picture in a conversation now shows in a frame of one
  size (cropped to it; **click it** to see it whole). Thanks to
  [@farfromrefug](https://github.com/farfromrefug) ([#750](https://github.com/thtbee/nectarlink/pull/750)).
- **Messages no longer lists empty conversations.** Conversations with no texts left in them
  (cleared ones, or chats that were only ever RCS) showed on the PC as empty threads. Thanks to
  [@jed84](https://github.com/jed84) ([#167](https://github.com/thtbee/nectarlink/issues/167)).
- **Copying a message or a phone number** from Messages or Calls says **Copied to clipboard.**
- **A link in a text or a chat note only opens web pages.** A crafted message could make its link
  point somewhere else, such as a file on the PC, and open it with one click.
- **Notifications you clear on the PC stay cleared** when NectarLink starts again. The phone sends
  what it still shows on reconnect, and cleared ones came back. A new post from the same app shows
  as usual.
- **The PC's notifications on the phone can be cleared.** One cleared on the phone came back, as
  the PC never heard of it, and an automation's notice said `call_ringing → pause_pc_media`. It
  now reads like Settings (Pause PC media, When phone rings) and goes away after a few seconds.
  Thanks to [@Del235](https://github.com/Del235) ([#705](https://github.com/thtbee/nectarlink/issues/705)).
- **The phone sounds and vibrates for notifications while you use the PC.** It used to
  silence them whenever you were active on a paired PC. That's now a choice, off by
  default: Quiet while you use the PC, in the phone's Settings › Notifications, and it
  only applies while the PC shows the phone's notifications. Thanks to
  [@sbstn87](https://github.com/sbstn87) ([#384](https://github.com/thtbee/nectarlink/issues/384))
  and [@krilok](https://github.com/krilok) ([#407](https://github.com/thtbee/nectarlink/issues/407)).
- **The Open and Show in folder buttons on the PC's notifications are in your language** for
  received files, recordings and screenshots, not always in English. Thanks to
  [@yiriyangguang](https://github.com/yiriyangguang) ([#659](https://github.com/thtbee/nectarlink/issues/659)).
- **The Island shows the first notification after NectarLink starts.** It only noticed
  notifications from the second one on.
- **Nectar Island's progress bar moves while music plays,** instead of only when the phone
  sends an update.
- **The Nectar Island keeps animating** (the scrolling title and the equalizer) after the main
  window is closed to the tray ([#225](https://github.com/thtbee/nectarlink/pull/225)). Thanks to
  [@HaqmuinDox](https://github.com/HaqmuinDox).
- **The Shelf and Nectar Island couldn't be moved on Wayland,** where apps can't
  place their own windows. Drag the Shelf by its header, or the Island by the pill. The Island
  now keeps the spot you dragged it to for 10 minutes after it goes quiet, instead of going back
  to where the desktop put it after a song was paused and played again.
- **On GNOME with Wayland, Nectar Island stays on top** if you have the PiP on top extension.
- **Nectar Island no longer blocks clicks around the pill.** The clear room it keeps for the open
  pill took clicks meant for the app under it, even with the pill closed. Now only the pill does.
  Thanks to [@ZiYan416](https://github.com/ZiYan416) ([#840](https://github.com/thtbee/nectarlink/issues/840)).
- **The PC widget's Wake button fits a small widget** instead of being cut off at the bottom.
- **A laptop's battery now shows on the phone**: on the PC's card, in the PC widget and on the
  Desk clock. The phone could show it, but the PC never sent it. Thanks to
  [@M-P-A](https://github.com/M-P-A) ([#636](https://github.com/thtbee/nectarlink/issues/636)).
- **Sleep from the phone works on more laptops.** Laptops that sleep the Modern Standby way
  ignored it; the screen now goes off as with the power button, and Windows takes them into
  standby ([#542](https://github.com/thtbee/nectarlink/issues/542)).
- **Large fonts squeezed a PC's status on Home.** "Offline · seen …" was squeezed into a
  letter-wide column beside Wake; the buttons now move to a line of their own instead.
- **The phone on PC Home has a round camera.** Phones that report their camera hole as a box
  from the top edge showed a square tab there. It's now drawn round, and the signal and Wi-Fi
  icons line up with it ([#618](https://github.com/thtbee/nectarlink/issues/618)).
- **Deck tiles and page names show in the phone's language** unless you renamed them
  ([#209](https://github.com/thtbee/nectarlink/issues/209)).
- **A crash that could close the app on Deck** (likeliest as the PC connected or the phone was
  plugged in) is fixed, along with the same mistake on Desk clock and Control PC. Thanks to
  everyone who sent the report
  ([#550](https://github.com/thtbee/nectarlink/issues/550), [#589](https://github.com/thtbee/nectarlink/issues/589),
  [#671](https://github.com/thtbee/nectarlink/issues/671)).
- **Find device stops everywhere.** The button on the device that started the alarm resets when
  it's stopped on the other one, and a phone shows a full-screen Stop. PC playback also reaches
  every connected phone, in order. Thanks to [@krakotay](https://github.com/krakotay) ([#326](https://github.com/thtbee/nectarlink/pull/326)).
- **Renaming a phone on the PC shows the new name everywhere at once.** Some labels kept
  the old one until something else changed.
- **The PC app opens faster, and both apps are smaller.** The window shows in about 0.3 s
  instead of 0.6 s (the icon, Jump List and What's new check no longer hold it up), the Windows
  installer is 2 MB smaller, and the phone app is about 9 MB smaller. On x86_64 Chromebooks that
  also run Android ARM apps, the phone app starts again: it carried no core for that kind of chip.
- **Less work in the tray.** Storage sizes for Settings are only counted while Settings is
  open, not on every new clipboard item, text or photo. Thanks to
  [@aihehye](https://github.com/aihehye) ([#538](https://github.com/thtbee/nectarlink/pull/538)).
- **Less CPU on a PC whose graphics driver isn't working.** Windows then draws the app
  in software, where the moving honeycomb costs real CPU; it now keeps still there, and
  the log names the graphics adapter in use. Thanks to
  [@donsenilo1968](https://github.com/donsenilo1968)
  ([#456](https://github.com/thtbee/nectarlink/discussions/456)).
- **The PC's log keeps your details out and stays small.** It no longer writes your Windows
  user name inside folder paths, network addresses (only their kind, like "home network"),
  or values it doesn't know are safe. It also keeps to about 2 MB while NectarLink runs,
  where it used to grow until the next start. Logs from earlier versions are deleted once.
- **A feature Windows 10 can't run says it needs Windows 11** instead of only *Unavailable*, such
  as Phone as webcam, and one that needs a newer Android says which version.
- **Chinese, Japanese and Korean text on Windows is easier to read.** It uses Windows' own UI
  fonts: Microsoft YaHei UI for Chinese (or the matching font for Traditional Chinese, Japanese
  and Korean) instead of a serif font like SimSun, and it's drawn with Windows' own text
  renderer, which is crisper at small sizes. Thanks to [@ManuZhu0728](https://github.com/ManuZhu0728)
  ([#390](https://github.com/thtbee/nectarlink/issues/390)) and
  [@zzz1465720680](https://github.com/zzz1465720680) ([#460](https://github.com/thtbee/nectarlink/issues/460)).
- **Following the system's language, the PC app no longer opens in German** (or another language
  further down Windows' list) when English came first
  ([#280](https://github.com/thtbee/nectarlink/issues/280)).
- **The Theme picker in Settings › Appearance no longer sits over its label.**
- **The tray icon's menu is dark when Windows is.** It stayed light in dark mode. Thanks to
  [@BraveMomo](https://github.com/BraveMomo) ([#740](https://github.com/thtbee/nectarlink/issues/740)).
- **A second title bar no longer covers the top of the window on Windows 11 23H2**
  ([#227](https://github.com/thtbee/nectarlink/issues/227),
  [#209](https://github.com/thtbee/nectarlink/issues/209)).
- **The taskbar shows the NectarLink icon from the moment the app opens,** not a generic one
  ([#258](https://github.com/thtbee/nectarlink/issues/258)).
- **One NectarLink in the Start menu.** The helper that puts NectarLink in Windows' Share
  menu no longer adds a second entry ([#544](https://github.com/thtbee/nectarlink/issues/544)).
- **NectarLink stays in the Windows Share sheet after updating itself with Developer Mode on.**
  It dropped out without a word; it now asks once for admin rights to register again, and logs
  why it isn't in the Share sheet otherwise ([#84](https://github.com/thtbee/nectarlink/issues/84)).
- **Settings shows which Full charge target is selected**
  ([#260](https://github.com/thtbee/nectarlink/issues/260)).
- **Setup works on Windows that can't show the admin prompt.** Some Windows installs have
  lost "Run as administrator" for programs. Setup then said it needed your permission as if
  you'd said no; it now shows Windows' real reason, and started from an administrator
  prompt it installs without asking again ([#364](https://github.com/thtbee/nectarlink/discussions/364)).
- **On Windows, NectarLink opens again by itself after an automatic update.** It closed for the
  update and stayed closed until you opened it. This takes effect from the update after
  the one that has this fix.
- **Updates keep your answers to Windows Firewall's prompt.** Setup replaced its own firewall rule by
  the name Nectarlink, and the rules Windows makes when you answer its prompt are named NectarLink,
  so an update could take those with it and the prompt came back. Setup's rule now has a name of its
  own, NectarLink phone connections, and only uninstalling removes the prompt's rules. Thanks to
  [@jed84](https://github.com/jed84) ([#782](https://github.com/thtbee/nectarlink/issues/782)).
- **Windows shows the update channel that really applies.** Where updates install for
  every account on the PC, they all follow one channel, the last one picked; Settings
  now shows that one and says so, instead of each account setting it back at start.
- **Turning off automatic installs on Windows covers the update task too.** With **Install updates
  automatically** off, the task installs nothing and **Update** asks for an administrator. However
  it's started, the task only installs an official build for the PC's channel that is newer than
  the one installed.
- **Windows updates that ask for administrator rights check the download more safely.**
- **The shared update folder can't be turned against the PC.** On an install for all users, a
  standard user could swap `C:\ProgramData\Nectarlink` for a link to another folder, and the next
  update would give every user write access there. The folder, and the downloads folder in it, can
  no longer be replaced, and setup and uninstall never follow a link in their place.
- **Security fixes from a review:** the shared Windows update folder is used only for NectarLink's
  own installers, crash records leave out text a panic quoted, a Deck command tile is checked
  against the phone's permission as it runs, and on Linux, sms: and mms: links are no longer sent
  to the phone as copied text, and NectarLink no longer asks to open them.
- **The PC's Bluetooth beacon is only on when a phone needs it, and no longer identifies the PC.**
  It's broadcast while a paired phone has **Wake when PC is nearby** set up, and what it carries
  changes every 15 minutes, so only your paired phones recognise it. Setting it up again needs this
  version on the phone.
- **The invitation to try Hive comes back less often.** It returned after every update, so every
  few days on Nightly; now only when a new release line arrives, such as 0.2.
- **Linux updates start the new version.** After a .deb or .rpm update the app closed and
  didn't come back. Without curl, downloading an update hung.
- **Settings shows only update options that work.** Linux no longer offers installing
  updates by itself (it asks for your password each time).
- **Linux packages always carry every language.** The .deb, .rpm, tarball and AppImage
  now build the translations for each language offered in Settings themselves, so a
  package can't go out missing one or carrying an old one. Thanks to
  [@hvenanc](https://github.com/hvenanc)
  ([#333](https://github.com/thtbee/nectarlink/pull/333)).
- **The Linux install script stops at a missing option value.** `--version` or `--package`
  with nothing after it no longer takes the next option as its value, or quietly falls back
  to the defaults. Thanks to [@dani3lsamir](https://github.com/dani3lsamir)
  ([#617](https://github.com/thtbee/nectarlink/pull/617)).
- **The Linux app no longer crashes a few seconds after it starts.** When the window was busy
  loading, a clipboard check could give up waiting and then still run later, writing over
  memory it no longer owned. Thanks to [@aorizondo](https://github.com/aorizondo) for finding it
  and the fix ([#612](https://github.com/thtbee/nectarlink/issues/612)).
- **The Linux app starts on Wayland with PipeWire capture installed.** Checking for the screen
  capture portal stopped the app's background service at start, so it stayed on the loading
  screen. Thanks to [@krakotay](https://github.com/krakotay)
  ([#598](https://github.com/thtbee/nectarlink/issues/598), [#595](https://github.com/thtbee/nectarlink/pull/595)).
- **The PC app stays usable in a small tiled window.** Tiling window managers such as Hyprland
  and Sway can make the window smaller than it's meant to go, and the top bar, Home's cards
  and Settings' categories overlapped or ran off the edge. Below that size the app now scrolls,
  and Settings' categories wrap, while the title bar still moves and resizes the window. Thanks
  to [@Lik1ch](https://github.com/Lik1ch) ([#607](https://github.com/thtbee/nectarlink/pull/607)),
  and to the reporter of [#757](https://github.com/thtbee/nectarlink/issues/757).
- **Linux file pickers are the desktop's own.** Send files and the other file dialogs use the
  desktop portal when no Qt theme is set, so COSMIC, GNOME and others show their usual picker
  with sorting by date and size. Thanks to [@krakotay](https://github.com/krakotay)
  ([#545](https://github.com/thtbee/nectarlink/pull/545)).
- **NectarLink starts quietly in KDE Plasma.** Plasma opened its shortcut settings at
  every start, since NectarLink asked for its global shortcuts each time (twice); it now
  asks only when Plasma doesn't have them yet, or when you change one. And Plasma's
  session restore no longer reopens NectarLink's window at login: Start at login starts
  it, in the tray. Thanks to [@sbstn87](https://github.com/sbstn87) ([#383](https://github.com/thtbee/nectarlink/issues/383)).
- **On Linux, starting at login opened the window.** The app is started minimized there, but
  the window never saw that. Thanks to [@c4g7-dev](https://github.com/c4g7-dev) for finding
  why ([#336](https://github.com/thtbee/nectarlink/issues/336)).
- **On Wayland the dock showed a gear and "nectarlink-desktop"** instead of
  NectarLink's icon and name.
- **Niri** (Linux): typing from the phone uses the keyboard layout that's active right now;
  the Nectar Island hides when it has nothing to show, rather than catching clicks; and the
  PC's screen on the phone falls back to OpenGL capture when the GPU's frames don't come
  through (NVIDIA). Thanks to [@vladikchi](https://github.com/vladikchi)
  ([D511](https://github.com/thtbee/nectarlink/discussions/511)).
- **Mirroring and the webcam on NixOS.** The Nix package now keeps the video decoder and
  the other libraries NectarLink loads at run time, and builds against the FFmpeg version
  it supports, so a phone's screen and camera show again instead of "This PC can't decode
  the phone camera's video". Thanks to [@Konakonai](https://github.com/Konakonai)
  ([#512](https://github.com/thtbee/nectarlink/pull/512),
  [#519](https://github.com/thtbee/nectarlink/issues/519)).
- **NectarLink's data on Linux and macOS is readable by you only.** The data folder and
  database took the system default, which on many Linux systems lets other accounts on
  the same computer read them.
- **The phone app no longer crashes on start with battery saver on.** On some phones (Xiaomi
  with battery saver, say) Android stopped the background service before it could show its
  notification, and closed the app for it. Thanks to [@aihehye](https://github.com/aihehye)
  ([#628](https://github.com/thtbee/nectarlink/issues/628), [#638](https://github.com/thtbee/nectarlink/pull/638)).
- **The phone app shows what went wrong when its core can't start,** instead of closing at every
  launch.
- **The phone uses less battery while its screen is off.** It announces itself on the network every
  5 minutes instead of every 30 seconds then, and still answers the PC at once; overnight, the app
  used about half as much CPU time. Thanks to [@aihehye](https://github.com/aihehye) ([#697](https://github.com/thtbee/nectarlink/pull/697)).
- **Less battery on the phone while it's connected.** A quiet connection no longer sends
  pings of its own every 15 seconds on top of the connection's keepalives; it only checks
  when nothing has arrived for a while, and a PC that's gone still shows as offline as
  quickly as before. A small change in the round-trip time also no longer redoes the
  work of a new connection, and the banking pause sleeps when no apps are chosen. Thanks
  to [@Roxxust](https://github.com/Roxxust) ([#145](https://github.com/thtbee/nectarlink/issues/145)).
- **Two fewer things wake the phone for nothing.** Pause for banking apps, while it waits for its
  permissions, and the phone's volume slider on Home no longer check every few seconds; Android tells
  them when something changes. Thanks to [@aihehye](https://github.com/aihehye) ([#769](https://github.com/thtbee/nectarlink/pull/769)).
- **The phone's check for banking apps keeps its slow pace once the screen turns off**, instead
  of looking once more straight away after a recent unlock. Thanks to
  [@aihehye](https://github.com/aihehye) ([#592](https://github.com/thtbee/nectarlink/pull/592)).
- **The phone's screen sleeps when nothing is happening.** After viewing a PC's screen,
  the phone never slept again while NectarLink was open. The touchpad, Deck and Desk now
  keep it on for 10 minutes after the last touch (Deck and Desk stay on while charging),
  the PC's screen while it shows, and the webcam while it streams.
- **A video from the PC lets the phone's screen sleep once paused or finished.**
- **A PC task's "running" notification goes away when you unpair that PC,** or when it
  has been away for half an hour.
- **Switching the phone's update channel during a check no longer offers the old
  channel's build,** or installs it by itself.
- **The phone's hotspot switch works from the PC with Elevated** on current Android. It tried
  shell commands that Android doesn't have, so nothing happened; it now asks Android's tethering
  service, as Settings does. Thanks to [@johnzhang0707](https://github.com/johnzhang0707)
  ([#615](https://github.com/thtbee/nectarlink/issues/615)).
- **The wireless debugging code shows during Do Not Disturb.** Elevated setup's code
  notification can come through Do Not Disturb, and while it's on the app says to turn it
  off until pairing is done ([#496](https://github.com/thtbee/nectarlink/issues/496)).
- **Elevated's pairing notification says to swipe it down for Enter code,** which phones that
  keep it collapsed hide ([#305](https://github.com/thtbee/nectarlink/issues/305)).
- **Elevated pairs on Android 17 with the right code.** Another app listening on the phone
  could make it say the code didn't work
  ([#94](https://github.com/thtbee/nectarlink/issues/94)).
- **Starting Elevated on Android 17 no longer overloads the phone.** Looking for wireless
  debugging connected to every local port, which could make other apps fail.
- **Elevated starts on phones and networks where Wireless debugging can't be looked up:** it's
  tried on the phone itself instead of waiting forever
  ([#147](https://github.com/thtbee/nectarlink/issues/147)).
- **Elevated starts through root.** Magisk and KernelSU gave the shell user none of its
  groups, so the helper couldn't open its connection. NectarLink now asks for them.
  Thanks to [@SA-SUJON](https://github.com/SA-SUJON) ([#366](https://github.com/thtbee/nectarlink/issues/366)).
- **Elevated offers Use root on phones rooted with KernelSU or APatch.** Those show root only to
  apps they already allow; NectarLink now also looks for their manager app
  ([#291](https://github.com/thtbee/nectarlink/issues/291)).
- **Shizuku forks work for Elevated.** Elevated offered Shizuku only when Shizuku's own
  app was installed. It now also offers it when a fork under another name is running
  ([#452](https://github.com/thtbee/nectarlink/issues/452)).
- **Elevated uses less battery while it can't reach Wireless debugging.** It tries less
  often as time goes on, and right away when Wi-Fi or Wireless debugging changes.
- **Elevated makes sure it's talking to its own helper** before it sends it anything.
- **The Elevated card on the phone is titled Elevated.** That's the name the guide, the setup and
  every hint use. It was titled "Real touch and keys", so people looking for Elevated couldn't
  find it ([#136](https://github.com/thtbee/nectarlink/issues/136)).
- **The Linux updater's tests cover ARM64 packages**, a first step towards Linux ARM64 builds
  ([#356](https://github.com/thtbee/nectarlink/issues/356)). Thanks to
  [@localzet](https://github.com/localzet) ([#363](https://github.com/thtbee/nectarlink/pull/363)).
- **The Linux install tests fail when they should**: uninstalling, and a damaged package
  being refused for its checksum. Thanks to [@localzet](https://github.com/localzet) ([#386](https://github.com/thtbee/nectarlink/pull/386)).
- **Pairing a phone again after unpairing is covered by tests**, also when one side
  forgot the other while it was away. Thanks to [@localzet](https://github.com/localzet) ([#406](https://github.com/thtbee/nectarlink/pull/406)).

## 0.1.5 (2026-11-05)

The PC app on Linux and on Windows on ARM, Phone as microphone, Play on
phone, your phone's sound on the PC, a Nightly channel, and the fixes for
what people reported since 0.1.4.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.5-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/Nectarlink-0.1.5-x64-setup.exe) | Windows | Windows 10 (2004+) or 11, 64-bit Intel or AMD (Phone as webcam needs Windows 11) |
| [Nectarlink-0.1.5-arm64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/Nectarlink-0.1.5-arm64-setup.exe) | Windows on ARM | Windows 11 on ARM (Snapdragon) |
| [nectarlink_0.1.5_amd64.deb](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/nectarlink_0.1.5_amd64.deb) | Ubuntu, Debian | Ubuntu 24.04 or newer, Debian 13, 64-bit Intel or AMD |
| [nectarlink-0.1.5-1.x86_64.rpm](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/nectarlink-0.1.5-1.x86_64.rpm) | Fedora, openSUSE | Fedora 40 or newer, 64-bit Intel or AMD |
| [Nectarlink-0.1.5-x86_64.AppImage](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/Nectarlink-0.1.5-x86_64.AppImage) | Other Linux | A distribution from 2024 or newer, 64-bit Intel or AMD |
| [Nectarlink-0.1.5-linux-x86_64.tar.gz](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/Nectarlink-0.1.5-linux-x86_64.tar.gz) | Other Linux | As the AppImage |
| [Nectarlink-0.1.5-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/Nectarlink-0.1.5-android.apk) | Android | Android 8.0 or newer |

All are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.5/SHA256SUMS.txt).
On Linux, `curl -fsSL https://github.com/thtbee/nectarlink/releases/latest/download/install.sh | sh`
picks the right one. Installed copies update themselves.

### New

- **Nix flake.** `nix run` starts the PC app on Linux, and `nix develop` gives a
  development shell. Thanks to [@m-uvex](https://github.com/m-uvex)
  ([#173](https://github.com/thtbee/nectarlink/pull/173)).
- **Delete photos from the PC.** Select them on the Photos page and they go to
  the phone's trash, where you can still restore them. It needs All files
  access on the phone
  ([#174](https://github.com/thtbee/nectarlink/issues/174)).
- **SD cards in File Explorer.** With All files access, an SD card or USB
  drive in the phone shows as a folder of its own (such as **SD card**)
  beside the internal storage's folders. Before Android 11, Android lets
  apps only read SD cards
  ([D#149](https://github.com/thtbee/nectarlink/discussions/149)).
- **Turkish.** The Android and PC apps speak Turkish (Türkçe): pick it in
  Settings, or they follow the system's language. Thanks to
  [@sedatdagg](https://github.com/sedatdagg).
- **Your phone's sound on the PC, without mirroring.** **Phone sound on this
  PC** on Home plays what the phone plays through the PC's speakers or
  headphones, with no mirror window. With Elevated it starts right away;
  otherwise the phone asks once, as for mirroring. The phone goes quiet
  meanwhile and its media volume comes back after
  ([#94](https://github.com/thtbee/nectarlink/issues/94)).
- **Sharing your PC's screen with the phone uses H.265** when both sides
  can, and H.264 otherwise. Thanks to [@AS8148](https://github.com/AS8148)
  ([#66](https://github.com/thtbee/nectarlink/pull/66)).
- **Hardware video for screen sharing on Linux.** With FFmpeg 6 to 9
  installed, sharing the PC's screen and showing a shared screen use the
  GPU (VAAPI, NVIDIA or Intel QSV) and fall back to software H.264 when it
  can't. Thanks to [@AS8148](https://github.com/AS8148)
  ([#67](https://github.com/thtbee/nectarlink/pull/67)).
- **Elevated over USB.** Plug the phone into the PC with USB debugging
  allowed and Elevated starts by itself, without setting up Wireless
  debugging. It runs while the cable is in, and needs Android's `adb` running on the PC
  (Google's platform-tools, then `adb start-server`). The PC only starts NectarLink's
  own helper, on the phone that asked
  ([#70](https://github.com/thtbee/nectarlink/issues/70)).
- **Mirroring wakes the phone's screen.** With Elevated, starting mirroring
  from the PC turns the phone's screen on if it's off, so the phone can stay
  in a pocket; a locked phone shows its lock screen in the window
  ([#82](https://github.com/thtbee/nectarlink/issues/82)).
- **Watch the PC and move its pointer at once.** Control PC's Screen tab
  on the phone has a touchpad under the PC's screen (it hides in full
  screen). Thanks to [@waytoo-average](https://github.com/waytoo-average)
  ([#104](https://github.com/thtbee/nectarlink/pull/104)).
- **Call or text a copied number from the command palette.** Copy a phone
  number anywhere, open the palette with its shortcut, and Call and Text
  for that number are at the top
  ([#83](https://github.com/thtbee/nectarlink/issues/83)).
- **Connect over Tailscale.** With Tailscale on the phone and the PC, they
  reach each other directly through it from different networks, without
  relays. Pair once while Tailscale is up on both. On
  Windows, mark the Tailscale network Private so the firewall lets it in
  (`docs/technical/tailscale.md` has the command). Thanks to
  [@waytoo-average](https://github.com/waytoo-average)
  ([#105](https://github.com/thtbee/nectarlink/pull/105)).
- **A native installer for Windows on ARM** (Snapdragon PCs):
  `Nectarlink-<version>-arm64-setup.exe`, next to the x64 one. Thanks to
  [@HosseinDianati](https://github.com/HosseinDianati)
  ([#14](https://github.com/thtbee/nectarlink/pull/14)).
- **Elevated through Shizuku.** If you use Shizuku, **Use Shizuku** in
  Elevated's settings starts it through Shizuku instead of NectarLink's own
  Wireless debugging pairing, so it keeps working away from Wi-Fi while
  Shizuku runs. Shizuku asks once whether NectarLink may use it. The helper
  still runs as the shell user, never as root
  ([#110](https://github.com/thtbee/nectarlink/issues/110)).
- **Pick the SIM for a call from the PC.** On a phone with two SIMs, the
  Calls page has **Call with** under the dial pad. It starts on the phone's
  default SIM for calls and remembers your pick for each phone. Before,
  the phone's own SIM prompt came up and the call didn't go out ([#112](https://github.com/thtbee/nectarlink/issues/112)).
- **Battery alerts for phones that stop charging at 80%.** Settings has a
  **Full charge target**: at **80% (Protect battery)**, the PC tells you the
  phone is charged when it reaches 80% on the charger. Thanks to
  [@Armone0](https://github.com/Armone0)
  ([#98](https://github.com/thtbee/nectarlink/pull/98)).
- **Nicknames for your phones on the PC.** **Set nickname** on Home names a
  paired phone for this PC only; leave it blank to use the phone's own name.
  Thanks to [@Armone0](https://github.com/Armone0)
  ([#98](https://github.com/thtbee/nectarlink/pull/98)).
- **The PC app on Linux**, for Ubuntu 24.04 or newer, Debian 13, Fedora 40
  or newer and other distributions from 2024 on, as a `.deb`, an `.rpm`,
  an AppImage or a tarball. It does what the Windows app does: notifications with
  replies, messages and calls, the clipboard, files, your phone's storage
  in the file manager, photos, media controls, mirroring and phone apps in
  windows, your PC's screen on the phone, the phone as webcam and
  microphone, and the phone as touchpad and keyboard. It works on GNOME
  and KDE, on Wayland and X11, and updates itself. A few features need a
  package or a permission first; the Connection Doctor says which. GNOME on
  Wayland doesn't give background apps the clipboard, so there it syncs only
  while NectarLink's window has focus. Thanks
  to Jochen Kirstätter for the port
  ([#34](https://github.com/thtbee/nectarlink/pull/34),
  [#38](https://github.com/thtbee/nectarlink/pull/38),
  [#41](https://github.com/thtbee/nectarlink/pull/41),
  [#42](https://github.com/thtbee/nectarlink/pull/42),
  [#43](https://github.com/thtbee/nectarlink/pull/43),
  [#44](https://github.com/thtbee/nectarlink/pull/44)).
- **One command installs NectarLink on Linux** with everything it needs,
  showing each step:
  `curl -fsSL https://github.com/thtbee/nectarlink/releases/latest/download/install.sh | sh`.
  It picks the package for your system, checks it against the release's
  sums, installs it with its dependencies, and sets up the phone as webcam,
  the phone as keyboard and mouse, and the firewall for your local network.
  `--uninstall` removes it all again.
- **The PC app on macOS, as a preview.** It builds and runs on macOS 14
  and later with pairing, files and folders, the photos browser,
  Continuity Camera, calls and SMS, the phone's toggles and volume,
  clipboard text both ways (items password managers mark private are
  never sent), photos copied on the phone, and notifications. Screen
  mirroring, recordings, PC audio, phone storage and the virtual camera
  aren't there yet, and phones show them as unavailable. Thanks to
  saivinay1805 ([#24](https://github.com/thtbee/nectarlink/pull/24)).
- **Play on phone.** A switch on Home, under Phone as speaker (and a button
  on the PC's media card), moves what plays on the PC to your phone. The
  switch waits, greyed out, until a video plays. Streaming services that protect their video
  (Netflix, Prime Video, JioHotstar, Disney+ and others) open in their
  app on the phone and the PC pauses. Anything else streams from the PC
  as it plays, picture and sound, so your browser's ad blocker still
  works on YouTube: the phone shows just the video, even with other
  windows over it on the PC, in Chrome, Edge, Firefox, Zen and other
  browsers. A video file playing in VLC, Media Player or another desktop
  player plays on the phone itself, read from the PC at its full quality,
  from where the PC was; the PC pauses. Tap the notification on the phone
  to watch.
  The PC mutes its speakers while you watch and turns them back on after
  (**Settings › Camera & Audio** to keep them on).
  Scripts can do the same through the local API
  (`POST /v1/play-on-phone`).
- **Phone as microphone.** In **Settings › Camera & Audio**, Start asks
  your phone for its microphone; tap Start there and the PC plays it into
  an output of your choice. With a virtual audio cable such as VB-CABLE
  installed, NectarLink plays into it by itself, and its other end is a
  microphone Discord, Zoom, OBS or Teams can pick
  ([#7](https://github.com/thtbee/nectarlink/issues/7)). A microphone of
  NectarLink's own, without the cable, needs an audio driver and comes
  later. A volume slider sets how loud it plays, and the phone evens out a
  quiet voice where it can. The request also shows on the phone's Home,
  with Start and Not now, so it's seen with notifications off; Not now
  tells the PC, which stops waiting, and so does a request left unanswered
  for two minutes. It can also be started from the phone: **Use phone as
microphone** sits under Use phone as speaker on Home. While it's on, Home
has a Stop button. Choosing another
  output on the PC moves the sound there right away, and **Use this phone
  as a microphone** in the phone's Settings, for each PC, turns asking off
  for that PC. Thanks to Jochen Kirstätter for finding the gaps.
- **Photo backup.** In **Settings › Files & Sync**, turn on Photo backup
  for a phone and new photos from every album are copied into a folder on
  the PC (Pictures\NectarLink\<phone> unless you choose another), filed by
  year and month, with videos if you want them. It only needs the phone's
  photos permission, copies one item at a time so a lost connection costs
  at most one file, and never deletes anything, on the PC or the phone.
  Backed-up items don't fill the Timeline.
- **Instant Hotspot joins the hotspot too.** In **Settings › Devices**,
  choose the phone's hotspot from the Wi-Fi networks this PC has saved.
  When Instant Hotspot on Home turns the phone's hotspot on, the PC joins
  it by itself. Windows keeps the password; NectarLink never sees it.
- **Turn off the background connection.** In the phone's **Settings ›
  Background & battery**, or with **Turn off** on its notification. NectarLink
  then connects only while the app is open, and the notification goes
  away. Mirroring, file transfers, the webcam and the mic still finish
  before it disconnects. Thanks to Abinanthan
  ([#22](https://github.com/thtbee/nectarlink/pull/22)).
- **Pair a phone with a tablet (or another phone).** In NectarLink's
  pairing screen, **Pair a phone or tablet instead** shows a code to scan
  from the other device. Once paired, each shows the other on Home with its
  battery, Ring, Send files and Send clipboard, and a phone's notifications
  show on the tablet; dismiss one there and it goes on the phone too.
- **The Windows app follows the system language**, and speaks Simplified
  Chinese, by [@zzz1465720680](https://github.com/zzz1465720680)
  ([#16](https://github.com/thtbee/nectarlink/pull/16),
  [#17](https://github.com/thtbee/nectarlink/pull/17)), or the language
  you pick in **Settings › General**. Its messages, errors and the
  Features guide are translated too, with the timeline's wording from
  [@zzz1465720680](https://github.com/zzz1465720680)
  ([#18](https://github.com/thtbee/nectarlink/pull/18)).
- **Disconnect from a device without unpairing it.** **Disconnect** on
  Home (**Stop reconnecting** while it isn't connected) keeps a phone or PC
  disconnected, even after a restart, until you tap **Reconnect**
  ([#48](https://github.com/thtbee/nectarlink/issues/48)).
- **The phone's volume buttons control your PC** while it plays music or
  video, in 4% steps, as with KDE Connect. When the phone plays something
  itself, or the PC is paused, they work on the phone as usual. Turn it off
  in the phone's **Settings › Control your PC**.
- **App windows bring the phone's sound to the PC.** It starts with the
  first app window and stops with the last, and the phone goes quiet
  meanwhile. The speaker button in any app window mutes it
  ([#121](https://github.com/thtbee/nectarlink/issues/121)).
- **Start the camera and microphone without asking.** For a PC you trust,
  turn it on under that PC in the phone's **Settings › PCs**: its webcam
  and microphone requests start right away, even with the screen off,
  with no tap. Needs Elevated; it's off by default
  ([#132](https://github.com/thtbee/nectarlink/issues/132)).
- **A Nightly channel.** Pick **Stable** or **Nightly** under Updates in
  Settings, on the PC and on the phone. Nightly gets a build of the latest
  code every couple of hours when it changes, each named for a flower
  ("Golden Lavender"), and releases too; Stable gets releases. Back on
  Stable, a nightly stays until the next release is newer.
- **Updates arrive sooner and cost less.** The apps read a small file per
  channel instead of GitHub's release list, and an unchanged one is a few
  hundred bytes. The PC checks every 12 hours on Stable and every 2 hours on
  Nightly (twice as long on battery), and tells your phone when there's a new
  build, so the phone hardly checks on its own.

### Changed

- **Less battery in the background.** The phone app wakes the radio far
  less often: connection checks are spaced out, looking for nearby devices
  slows down outside pairing, the phone stops listening for nearby devices
  while its screen is off, and it no longer asks the router to open ports
  on a home network. It also retries a missing PC less often, and right away
  when you unlock the phone. In our tests it sent and received about 85%
  fewer packets with the screen off. With the screen off, a PC that has just
  started can take up to two minutes to show the phone as connected.
- **Windows 10 looks right.** The window no longer shows Windows 10's own
  title bar over NectarLink's, Snap and resizing work, and the caption
  buttons show. Phone as webcam still needs Windows 11. Thanks to
  [@waytoo-average](https://github.com/waytoo-average)
  ([#103](https://github.com/thtbee/nectarlink/pull/103)).
- **Send to your phone from more Linux file managers.** Right-click files
  or folders in Nemo (Cinnamon) or Thunar (XFCE) as well as GNOME Files,
  Dolphin and Caja, and folders now work in all of them
  ([#49](https://github.com/thtbee/nectarlink/issues/49)).
- **Smaller Linux installs.** The app no longer needs the ffmpeg program:
  recordings add the phone's audio themselves. ffmpeg, the webcam driver
  and NetworkManager are only suggested now; the one-command install still
  adds the webcam driver. Thanks to
  [@jochenkirstaetter](https://github.com/jochenkirstaetter)
  ([#156](https://github.com/thtbee/nectarlink/pull/156)).
- **Setup on Windows asks about the desktop shortcut and the folder.**
  Untick **Add a desktop shortcut** to skip it. Updates leave it as you
  had it, so one you deleted no longer comes back. **Change** next to
  **Installs in** puts NectarLink on another drive or folder instead of
  Program Files, and updates go there too. Setup locks the folder like
  Program Files. If a folder above it can be changed without
  administrator rights, updates there ask for your permission each time
  ([#102](https://github.com/thtbee/nectarlink/issues/102)).
- **Files received on Windows are marked as from another device,** the way
  a browser marks a download, so Windows checks a program with SmartScreen
  before it runs and Office opens documents in Protected View.
- **Pause for banking apps uses less battery.** While the screen is off,
  the phone checks the app in front every 15 seconds instead of several
  times a second, and checks again as soon as the screen turns on. By
  [@alexfoxtm](https://github.com/alexfoxtm)
  ([#61](https://github.com/thtbee/nectarlink/pull/61)).
- **The phone app starts about twice as fast right after an update.**
  Android compiles an app installed outside the Play Store only during
  idle maintenance, often days later. With Elevated set up, NectarLink
  asks for that compile a couple of minutes after each update.
- **Mirroring and control from the PC use less CPU.** Each mirrored frame
  takes about 14% less work to draw, and permission checks for every
  touch and message are read from memory instead of the database.
- **4K for Phone as webcam shows on the PC only when the phone can stream
  it.** The PC offered 4K for every phone and camera; picked for one that
  can't, the stream stayed at 1080p and the choice moved back. The phone
  now says what the camera in use can do, and the PC's choices follow it,
  also when you switch cameras.
- **The phone's apps show at once.** The list of apps to open in windows
  was fetched with every icon each time it opened. The PC now keeps the
  last list, also for the next start, and refreshes it in the background;
  the phone keeps the icons it already drew.
- **The PC's window opens where you left it.** It comes back on the same
  monitor, at the same size and place, and maximized if it was. If that
  monitor is gone or smaller, it fits the window on screen. Thanks to
  Jochen Kirstätter ([#26](https://github.com/thtbee/nectarlink/issues/26)).

### Fixed

- **A nightly install stays on Nightly after taking a release.** One that never had its channel picked would quietly move to Stable. The channel is now remembered from the first run.
- **The Screen tab kept streaming the PC's screen after you left the app.** It carried on using data and the PC's CPU with the phone on something else or locked. It now stops when you leave and picks up when you come back.
- **Files on a slow connection, such as over a relay, kept dropping the connection and could fail with "Transfer failed after 5 attempts".** The sender only waited 30 seconds for the other device to confirm a file, however much of it was still on its way, and NectarLink's regular check on the connection closed connections that were working but full. Both now wait while data is still moving, and a transfer that's making progress no longer runs out of attempts.
- **The Screen tab lagged further and further behind on a slow connection, such as over a relay.** The PC sent more video than the link could carry and it queued on the way, so what you did showed up seconds later, and eventually the stream stopped. The phone now reports what has arrived, and the PC holds video back and lowers the bitrate to what the link carries. In a test at 700 kbit/s, frames that reached 16 seconds old now stay around half a second old. Mirroring your phone to the PC gets the same limit on delay. Both devices need this version.
- **A file resumed over a shaky connection could fail its integrity check.** When a connection dropped and came straight back, the old and new attempts could both write to the same partial file. They now take turns, and a resumed file is checked as it is on disk before it's saved.
- **Phone as webcam on phones whose encoder has no low latency mode.** The camera opened and closed again, because the encoder refused to start. NectarLink now starts it without that mode. Thanks to [@i5alidx](https://github.com/i5alidx) for finding the cause ([#202](https://github.com/thtbee/nectarlink/issues/202)).
- **The Connection Doctor could say NectarLink isn't allowed through Windows Firewall** when it was. It couldn't read any firewall rule, so it never saw the one allowing NectarLink, and its **Allow** button seemed to fail too. Thanks to [@Codlight](https://github.com/Codlight) for sticking with this ([#160](https://github.com/thtbee/nectarlink/discussions/160)).
- **Clips waiting to send are protected.** Text, images and links waiting for a device to come online were readable in the app's database, and stayed after you cleared your history. They're now encrypted like clipboard history (on Windows and Android), removed when they expire, and removed when you clear clipboard history or everything.
- **Connect over mobile data takes effect right away, both ways.** It used to need a restart: turned on, it did nothing until then, and turned off, it kept publishing your device's addresses until then. Your device's name is also no longer published. After turning it off, one idle connection to the relay, carrying nothing, stays until the next restart.
- **Delete works on any number of photos.** More than 24 at once used to hide the button.
- **Scrolling up in a conversation on the PC.** With messages of different lengths, the wheel pulled you back to the bottom.
- **Pause for banking apps could leave NectarLink's accessibility service on.**
  Android can store the service's name in a short form, and Pause didn't
  recognise it, so it turned debugging off but not the service, and banking
  apps that check for it still refused to open
  ([#147](https://github.com/thtbee/nectarlink/issues/147)).
- **A USB connection that stopped answering recovers by itself.** Before, the
  phone stayed offline until you replugged the cable. Thanks to
  [@TheGeekyM](https://github.com/TheGeekyM)
  ([#191](https://github.com/thtbee/nectarlink/pull/191)).
- **Phone storage on Linux says why it can't list files,** such as Permission
  denied when storage access isn't granted on the phone, instead of an
  input/output error. Thanks to [@TheGeekyM](https://github.com/TheGeekyM), who
  also wrote up how the mount works
  ([#185](https://github.com/thtbee/nectarlink/pull/185),
  [#186](https://github.com/thtbee/nectarlink/pull/186)).
- **Messages on the PC.** A conversation opens at the latest message and stays
  there as pictures load and after you send, one you read lately opens at once,
  and one you've read here stops showing as unread. The phone keeps its own
  count unless NectarLink is its default SMS app
  ([#176](https://github.com/thtbee/nectarlink/issues/176)).
- **Mirroring: lock the phone, and keep its sound on it.** A **Lock phone**
  button in the mirror window, and taps from the PC now reach the phone as
  finger touches, so a launcher's double tap can see them
  ([#153](https://github.com/thtbee/nectarlink/issues/153)). **Play the sound
  on the phone** gives the sound back to the phone, not just mutes it here
  ([#178](https://github.com/thtbee/nectarlink/issues/178)).
- **Unpairing a phone clears what the PC kept from it.** Its messages, call
  log, contacts, photo thumbnails and opened photos, and its transfers in the
  list. Files you saved stay, and so do the Timeline and clipboard history.
- **Nectar Island said "Transfer complete" when a transfer failed or was
  cancelled.** A failed one now says so, and a cancelled one says nothing. A
  paused one keeps showing its name and progress.
- **Add-on, Off and Connect over mobile data labels did nothing when clicked.**
  They open the right page of Settings.
- **The setup walkthrough's Connection Doctor step** showed no results, and its
  Messages switch didn't turn Messages on.
- **Mirror windows came back on the wrong monitor** when it sits left of or
  above the main one.
- **The Instant Hotspot button stayed on** when the phone couldn't turn its
  hotspot on.
- **A custom install folder** that's a link to somewhere else is refused, and
  sharing to NectarLink from other Windows apps keeps working after an update.

- **Pairing said "Couldn't reach the PC" on PCs with Hyper-V, WSL or a
  VPN.** Their virtual network adapters could fill the pairing code and
  leave out the PC's Wi-Fi or Ethernet address, and the PC listened for
  nearby phones only on one of those adapters. The code now lists the
  address the PC uses to reach your network first, and the PC looks for
  phones on all of its networks. Thanks to
  [@samsarajr](https://github.com/samsarajr) for the packet capture that
  found it ([#148](https://github.com/thtbee/nectarlink/issues/148)).
- **Your paired phone no longer shows twice on Home.** NectarLink on the
  phone also answers LocalSend, so it was listed under LocalSend nearby as
  well, with a second Send files. Paired devices are left out of that list,
  on the PC and on the phone.
- **App windows stayed empty when the phone's screen was off.** Android
  started their display asleep too, so the app never drew. Opening one now
  wakes the phone's screen first, as mirroring does
  ([#152](https://github.com/thtbee/nectarlink/issues/152)).
- **A transfer paused and quickly resumed on the receiving device could stay
  paused on the sending one** for good. It now carries on.
- **App windows failed with "invalid mirroring options"** after Keep
  phone awake or Turn phone screen off was turned on in any mirror window,
  until the PC app restarted. Both settings now reach app windows once
  they open ([#124](https://github.com/thtbee/nectarlink/issues/124)).
- **Turn phone screen off while mirroring left the screen on,** only
  dimmed, on recent Android. It now turns the panel off, on Android 15 and
  later through the system's own call for it, while the mirrored screen or
  app windows keep running
  ([#122](https://github.com/thtbee/nectarlink/issues/122)).
- **An app window could freeze on its last picture** when the PC fell
  behind decoding: it now shows a new picture at least five times a second
  even then, and the log says when nothing could be shown
  ([#125](https://github.com/thtbee/nectarlink/issues/125)).
- **A home network numbered outside the private ranges** (such as
  192.1.1.0/24) only connected with Connect over mobile data on. A
  device's address counts as this network when it announces itself there,
  and Connection Doctor names the address instead of blaming AP isolation
  ([#131](https://github.com/thtbee/nectarlink/issues/131)).
- **The Apps page showed "android:11"** on phones older than Android 11.
  It now says app windows need Android 11 or newer
  ([#134](https://github.com/thtbee/nectarlink/issues/134)).
- **A landscape-only app or game in an app window came out sideways,**
  and taps landed in the wrong place. The window now turns to the app's
  shape, so the picture is upright and taps land where you click
  ([#126](https://github.com/thtbee/nectarlink/issues/126)).
- **Clear all on the PC cleared ongoing notifications too** (a timer, a
  battery monitor), which the phone keeps, so they vanished from the PC
  until the app next updated them. They now stay, without a dismiss
  button, as on the phone.
- **The build docs registered the virtual camera with `regsvr32`,** which
  can't work. They now use the app's `--register-vcam`, and say why a
  debug build's camera fails to start. Thanks to
  [@Parth412100](https://github.com/Parth412100)
  ([#117](https://github.com/thtbee/nectarlink/pull/117)).
- **Add folder in Synced folders only ever added DCIM to Pictures.** It now
  asks which folder on the phone (with shortcuts for Camera, Screenshots,
  Download and others), where it goes on the PC, and whether to sync one
  way or both ways. Sync now also says when the phone hasn't let the PC
  into its files, instead of "Folders are up to date"
  ([#111](https://github.com/thtbee/nectarlink/issues/111)).
- **Screen readers couldn't open a step of the first-run walkthrough** from
  its step dots on the PC. Pressing one now goes to that step.
- **Typing on the phone from the PC with a non-US keyboard.** Characters
  typed with AltGr (@ and € on a French or German keyboard, say) were
  dropped in the mirror window and in Type on phone. Ctrl+C, Ctrl+X and
  Ctrl+A now copy, cut and select all on the phone, too; what you copy
  there reaches the PC with the clipboard
  ([#107](https://github.com/thtbee/nectarlink/issues/107)).
- **A big phone folder showed only part of its files** in File Explorer (a
  camera folder of thousands of photos, say). Folders now come in pages, so
  every file shows, and listing one no longer holds up the connection.
- **A transfer too big for the receiving drive started anyway** and failed
  partway. The receiver now checks the space first and the sender says
  there isn't enough.
- **The phone's keyboard didn't open after typing from the PC.** With
  Elevated, the PC's keys reach the phone through a virtual keyboard that
  stayed connected, so Android hid the on-screen keyboard in every app. It
  now goes away 10 seconds after the last key from the PC
  ([#93](https://github.com/thtbee/nectarlink/issues/93)).
- **Renaming the phone reached the PC only after the app restarted.** It
  now shows on the PC right away ([#87](https://github.com/thtbee/nectarlink/issues/87)).
- **The phone's folder in File Explorer said the network was unavailable**
  when the phone had turned it away. It now says access is denied, and a
  notification on the PC says what to turn on ([#88](https://github.com/thtbee/nectarlink/issues/88)).
- **The phone rang twice during a call** while Phone as speaker was on:
  the PC's ringtone was played on the phone as well.
- **NectarLink never appeared in the Windows Share sheet,** even with
  Developer Mode on, because its package didn't register. It does now,
  and if Windows refuses it, `sparse-package.log` in the install folder
  says why ([#84](https://github.com/thtbee/nectarlink/issues/84)).
- **An update could keep the old Phone as webcam driver.** While Windows'
  camera service has it loaded, the file can't be replaced, and setup
  quietly kept the old one, even after a restart. Setup now moves it
  aside, so the new one takes over by the next restart at the latest.
  Uninstalling removes it at the next restart instead of leaving it
  behind.
- **The Calls page showed "PC call audio connected"** on Windows, sometimes
  with a headset's name. Windows doesn't let apps carry a phone call's
  audio, so the panel is gone there; call audio stays on the phone
  ([#86](https://github.com/thtbee/nectarlink/issues/86)).
- **A Phone Status widget was listed for the Widgets board** but never
  showed anything. It's removed until a working one is built
  ([#85](https://github.com/thtbee/nectarlink/issues/85)).
- **Find my phone could ring too quietly to hear** when the alarm volume
  was low. It now rings at full alarm volume and puts your volume back
  afterwards, even if the app is closed mid-ring. Do Not Disturb still
  decides whether it sounds. By [@alexfoxtm](https://github.com/alexfoxtm)
  ([#56](https://github.com/thtbee/nectarlink/issues/56),
  [#58](https://github.com/thtbee/nectarlink/pull/58)).
- **Call controls on the PC went to the wrong call** when a second call
  came in during one: hanging up or holding from the PC acted on the
  waiting call. They now stay on the call in progress. By
  [@alexfoxtm](https://github.com/alexfoxtm)
  ([#59](https://github.com/thtbee/nectarlink/pull/59)).
- **A resumed transfer showed as paused** on the sending side until the
  other device answered.
- **The phone forgot how to wake the PC** when the PC's network dropped,
  as it does going to sleep: the PC told phones it had no wake addresses
  and they deleted the ones they had. With no network adapter up, the PC
  now leaves them alone.
- **A file saved from the PC's shared folders could be cut short** and
  still land in Downloads as if it were whole, if the file changed or the
  PC stopped answering partway. The phone now saves it only once every
  byte has arrived.
- **Wake when PC is nearby** never found the PC: the Windows app didn't
  start its Bluetooth beacon, and the phone looked for the wrong bytes in
  it. Both are fixed, and the Linux app broadcasts the beacon too
  ([#47](https://github.com/thtbee/nectarlink/issues/47)).
- **Typing on the PC from the phone lost letters** when voice typing
  rewrote what it had typed: the PC turned away the burst of backspaces
  as too fast. The PC now takes typing at full speed, and the phone
  resends anything an older PC turns away
  ([#52](https://github.com/thtbee/nectarlink/issues/52)).
- **The Windows app could stay closed after updating itself** if a newer version
  had come out since it last checked, leaving the phone offline.
- **Phone as webcam never showed up in other apps.** Windows couldn't
  start NectarLink's camera, though Settings said it was ready. It now
  appears as **NectarLink Webcam** in Zoom, Teams, OBS, the Camera app
  and others. Frames also stay on the graphics card on the way, and the
  phone sends H.265 when the PC can decode it, with H.264 otherwise.
  Thanks to [@AS8148](https://github.com/AS8148)
  ([#51](https://github.com/thtbee/nectarlink/pull/51)).
- **A file being sent from the PC showed up twice on Home**, once under
  Waiting to send with a bar that kept flickering, and again under
  Transfers. Each file now has one row with one smooth bar that shows
  the percent, sizes, speed and time left.
- With NectarLink in two profiles on one phone (a work profile, or a
  cloned app), only one of them could connect over USB, and the PC kept
  offering to pair the other. Each profile now connects over USB, and the
  phone's name says which one it is, such as "Pixel 9a (Work)"
  ([#25](https://github.com/thtbee/nectarlink/issues/25)).
- Plugging the phone in while it's connected over Wi-Fi moves the
  connection to USB sooner, and reconnecting after the phone restarts no
  longer tries a stale USB address first. PC audio sent to the phone
  drops a moment of sound under load rather than holding up everything
  else. Thanks to Jochen Kirstätter
  ([#23](https://github.com/thtbee/nectarlink/pull/23)).
- Copying text on the phone that also carried a link to a file sent the
  wrong thing to the PC, or treated it as an image. The text now comes
  through as text, and files that aren't images aren't sent as images.
  Thanks to Jochen Kirstätter
  ([#27](https://github.com/thtbee/nectarlink/issues/27)).
- The Timeline showed thumbnails only for photos saved from the phone,
  and some of those came out empty. Images you send or receive now get
  one too, files without one get an icon for their type, and Copy works
  for them. Thanks to Jochen Kirstätter
  ([#28](https://github.com/thtbee/nectarlink/issues/28)).
- Turning on LocalSend closed the Windows app.
- Play on phone froze on the phone when the player's window was
  minimized, and showed the whole screen when it couldn't find the
  window. A minimized player now goes back behind your other windows and
  keeps playing on the phone; a window it can't find stops Play on phone
  instead of showing your screen.
- Browsing the PC's files from the phone showed nothing. It works with
  **Your PC in your pocket** on, and says what to do when it can't list a
  folder.
- Samsung's Camera, and other apps that check their screen's shape,
  crashed in an app window. App windows now always have a common screen
  shape.
- With several app windows open, the phone could drop its connection to
  the PC for a moment and every window had to start again. Messages that
  keep the connection alive now go ahead of the video.
- The "sharing your screen" bar had no background.
- The PC's log filled with network adapter warnings and kept only a few
  hours.
- From an audit by [@kunal4060](https://github.com/kunal4060)
  ([#72](https://github.com/thtbee/nectarlink/pull/72) to
  [#79](https://github.com/thtbee/nectarlink/pull/79)):
  - **Text typed in one conversation could be sent in another**: the
    message box kept it when you switched. Each conversation now keeps its
    own draft.
  - LocalSend uploads now have to be the size you accepted, and a peer's
    certificate has to match its fingerprint.
  - On Windows, a phone file named like `C:notes.txt` could be saved
    outside its folder by folder sync or Continuity Camera.
  - Phone as speaker now needs the phone's Media permission, and the PC's
    sound waits for the phone that asked instead of moving to another one.
  - A paired device can no longer take over another device's pairing by
    reporting its install ID.
  - Deleting a folder sync or automation rule could delete another rule
    too.
  - Two phones with the same name shared one folder in File Explorer;
    turning one off deleted the other's. A phone's name with letters like
    "İ" could crash the app there.
  - Renaming a file on the phone or PC from the other device no longer
    replaces a file that already has that name, and the trash keeps both
    files of the same name.
  - Silencing a call from the PC could leave the phone's ringer muted if
    the app was stopped mid-call. Keypad tones sent from the PC were too
    short to register.
  - Elevated could start again after the background connection was
    turned off.
  - Reinstalling from the Linux tarball could overwrite the app with its
    launcher script, and Linux updates now only use the same kind of
    package as the one installed.
  - Updates are only downloaded from this project's GitHub releases.
  - Settings and the local API token are readable only by you on Linux and
    macOS.
  - Smaller fixes: device names are cleaned and capped, SVGs are no longer
    opened on arrival, notification history and phone artwork are capped,
    chat history isn't cleared by a message stamped in the future, a busy
    database no longer cancels a queued send, the Shelf says when a send
    is only queued, and Find my phone on the PC shows ringing for the
    whole minute.

## 0.1.4 (2026-10-17)

Steadier connections, Pause for banking apps, Simplified Chinese on Android,
and the fixes for what people ran into in the first days after launch.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.4-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.4/Nectarlink-0.1.4-x64-setup.exe) | Windows | Windows 11, 64-bit (Windows 10 works, without Phone as webcam) |
| [Nectarlink-0.1.4-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.4/Nectarlink-0.1.4-android.apk) | Android | Android 8.0 or newer |

Both are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.4/SHA256SUMS.txt).
Installed copies update themselves.

### New

- **Pause for banking apps.** Many banking apps won't open while Developer
  options, debugging or an accessibility service is on. Choose them in
  **Settings › Control from your PC**: while one is open, NectarLink turns
  those off, and turns back on exactly what was on when you leave, even after
  a crash or a restart. A shortcut can pause first for apps that check as
  they open.
- **Simplified Chinese** for the Android app, by
  [@zzz1465720680](https://github.com/zzz1465720680)
  ([#13](https://github.com/thtbee/nectarlink/pull/13)). It follows the
  phone's language.
- **Turn the phone's screen off from an app window**, as screen mirroring
  could: the phone stays awake with its screen dark, and the apps keep
  running on the PC. **Keep phone awake** works there too.
- **Root as a way to set up Elevated.** On a rooted phone (Magisk, KernelSU
  or APatch), **Use root** in Elevated setup starts it without pairing
  Wireless debugging, and it comes back by itself after a restart or away
  from Wi-Fi. It runs with the same permissions as through Wireless
  debugging.
- **Installing past Google Play Protect.** The install guide and
  troubleshooting explain what to do when Play Protect blocks the APK with
  no **Install anyway** button, as it now does in India and many other
  countries, by [@eren-998](https://github.com/eren-998)
  ([#11](https://github.com/thtbee/nectarlink/pull/11)). The README points
  there from the downloads.

### Changed

- **Root is only used when you choose it.** On a rooted phone, NectarLink
  asked for root every time it started and ran its Elevated helper as root.
  Now nothing asks for root unless you pick **Use root**, and the helper runs
  as the shell user either way.
- The apps say "PC" instead of "Windows PC".

### Fixed

- **Far fewer disconnects.** As the phone app opened, two of its startup
  calls could race and start the phone's connection twice, with one
  identity. The two took the PC from each other every few seconds: windows
  and mirroring dropped or couldn't start, and the PC showed the phone
  connecting over and over. It now starts once.
- **Windows 10.** NectarLink and its installer start on Windows 10. They
  failed right away with "Entry Point Not Found" because the Windows 11-only
  virtual camera was required at startup. On Windows 10, everything works
  except Phone as webcam, which needs Windows 11.
- **Phone sound never falls back to the microphone.** On a phone that blocks
  capturing what it plays, Elevated recorded the microphone instead and sent
  it to the PC as the phone's sound. It now sends no sound.
- **Mirroring with Elevated starts without asking on the phone.** Starting it
  failed on the phone (it opened the helper's stream on the main thread,
  which Android refuses), so it fell back to asking you to share the screen.
- **Screen mirroring and app windows use the GPU.** They decode on the PC's
  GPU when it has one, and in software when it doesn't or if the GPU fails
  mid-stream, and convert pictures on several cores. Large phone screens and
  several app windows stay smooth with less CPU.
- **App windows and mirroring stay up.**
  - With an app open in a window on the PC, the phone went to sleep after its
    screen timeout, which stopped the app and froze the window. While a
    window is open, the phone now stays awake with its screen dimmed, and
    sleeps as usual once the last window closes.
  - While it streams, the phone keeps its Wi-Fi and processor awake, so it
    stays on the network with its screen off.
  - If the connection to the PC dropped or was replaced just as you opened an
    app window or the phone's screen, the phone gave up at once with
    "Offline". It now waits up to 10 seconds for the connection to come back.
- **Phone as webcam in 4K is smooth.** The PC decoded and converted each 4K
  frame in about 47 ms, over the 33 ms a frame has at 30 fps, so frames were
  dropped. It now decodes on the GPU when there is one and converts on several
  cores, about 19 ms a frame
  ([#6](https://github.com/thtbee/nectarlink/issues/6)).
- **Webcam resolution.** The resolution buttons on the PC and the phone
  follow what's actually streaming, whichever side changed it; held upright,
  the phone's showed none selected. 4K is offered only when the camera in
  use can output it, so switching to a front camera without 4K drops to
  1080p.
- **Typing and pasting into the phone's screen and app windows.**
  - The emoji panel (**Win+.**) and input methods for Chinese and other
    languages work while you control the phone. Only plain key presses got
    through before.
  - **Win+V** pastes. Windows marks an item picked from clipboard history as
    one for clipboard watchers to skip, and NectarLink skipped it even when
    you asked to paste it.
  - Pasting is instant instead of typing out a letter at a time, and a pasted
    line break no longer presses Enter, which sent chat messages early.
- **Typing on the PC from the phone works like a normal keyboard.** In
  Control PC, Backspace deletes, the symbols page stays open for more than one
  symbol, autocorrect and suggestions work, and letters no longer come out
  jumbled.
- **No "copied" pop-up on the phone for copies made on the PC.** With
  Elevated on, text from the PC goes on the phone's clipboard without the
  copy toast or preview Android and One UI show for every copy. Without
  Elevated, Android doesn't let an app avoid it.
- **Calls show who is calling.** An answered call lost the contact name on
  the PC, and calls made on the phone showed "Unknown caller". The name now
  stays for the whole call, the number comes from Android's call service when
  its broadcast has none, and a number not in contacts shows as the number.
- **Old calls and notifications no longer come back** after the PC sleeps or
  restarts. A call whose end the phone never recorded rang again on every
  reconnect; it now counts as over after 90 seconds of ringing. Notifications
  you clear on the PC stay cleared when the phone resends its list (on
  reconnect or Refresh), even when the phone can't remove them, as with missed
  calls and alarms. A new post from the same app shows as usual.
- Android: the app no longer crashes when you turn off notification access or
  force stop it, or when Phone as webcam's preview comes back (the same fix
  covers the QR scanner and Continuity Camera).
- Android: changing the theme in Settings no longer jumps back to Home
  ([#8](https://github.com/thtbee/nectarlink/issues/8)).
- Android: on Hive, the category chips at the top of Settings and the
  Home/Settings bar are solid, so the honeycomb and the list no longer show
  through them.
- Windows: button tooltips, such as **Pause** on the media card, show next to
  their button again instead of in the window's top-left corner.
- Pausing a transfer on the receiving device just as its last bytes arrived
  left the sending device waiting, showing it as still sending. Both now show
  it paused.

### Thanks

To [@zzz1465720680](https://github.com/zzz1465720680) for the Simplified
Chinese translation and the reports in
[#6](https://github.com/thtbee/nectarlink/issues/6) and
[#8](https://github.com/thtbee/nectarlink/issues/8),
[@eren-998](https://github.com/eren-998) for the Play Protect guide,
[@jochenkirstaetter](https://github.com/jochenkirstaetter) for testing on a
Pixel and the Linux port in progress, and everyone who reported problems on
GitHub and X.

## 0.1.3 (2026-10-15)

Hive, a new theme for both apps, and updates to the Windows app that work on
slow or unsteady connections and show how far they are.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.3-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.3/Nectarlink-0.1.3-x64-setup.exe) | Windows | Windows 11, 64-bit |
| [Nectarlink-0.1.3-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.3/Nectarlink-0.1.3-android.apk) | Android | Android 8.0 or newer |

Both are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.3/SHA256SUMS.txt).
Installed copies update themselves. If **Update** in 0.1.2 or earlier closes
NectarLink and nothing happens, install this version from the link above
once; updates after it work from the app.

### New

- **Hive**, a theme for the Windows and Android apps: honey on charcoal in
  dark mode and on warm wax in light mode, with a living honeycomb behind the
  whole app. The comb grows from the logo, breathes slowly, and sends a soft
  pulse of light outward every few seconds, the same on the PC and the phone.
  On the PC the phone on Home shows it too. Its colors are fixed, so the
  wallpaper, artwork and phone color options are hidden while it's on.
  - Choose it in **Settings › Appearance**, or from the **Try Hive** card on
    Home. Dismissed, the card returns only after an update or a reinstall.
  - **Animated comb** (on by default) turns the motion off. The comb also
    holds still with reduced motion or battery saver on, and while the app
    isn't in front.
  - Light on resources: one GPU shader draws the comb, updated about 30
    times a second and only while the window is in front. On Android 12 and
    older, a still comb breathes.
- The installer and uninstaller share Hive's comb.

### Fixed

- **Updating the Windows app.** Clicking **Update** closed NectarLink right
  away, and the download that followed in the background could time out on a
  slow connection to GitHub's download server. The update then failed with no
  sign of it, and NectarLink reopened only minutes later. Now NectarLink stays
  open while it downloads, shows the progress in **Settings › Connection &
  About**, resumes a download that was cut off, and closes only once the
  update is downloaded and checked. If an update doesn't install, NectarLink
  reopens and says so.
- Slow responses from GitHub no longer fail update checks or downloads: the
  Windows app waits longer and tries again.
- Album art no longer goes blank on the Windows app's Home media card after
  the track changes or the card switches between the phone and this PC. The
  same fix covers rounded images in notifications, calls, messages and the
  shelf.
- Elevated on Android reconnects by itself after Wi-Fi drops or changes. It
  used to stay on **Try again** until tapped, even with Wireless debugging
  back on. Now it starts again as soon as Wireless debugging is on, and keeps
  trying while the phone is on Wi-Fi.

## 0.1.2 (2026-10-15)

A smoother update on both devices, and the phone reconnects on its own after
an update or a restart.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.2-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.2/Nectarlink-0.1.2-x64-setup.exe) | Windows | Windows 11, 64-bit |
| [Nectarlink-0.1.2-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.2/Nectarlink-0.1.2-android.apk) | Android | Android 8.0 or newer |

Both are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.2/SHA256SUMS.txt).
Installed copies update themselves.

### Fixed

- **The phone reconnects after an update or a restart.** Android closes an
  app while it updates, and nothing brought NectarLink's connection back until
  the app was opened again, so the PC showed the phone as gone. The connection
  now comes back on its own, after an update and after the phone restarts. A
  notification says the update is done; tapping it opens the app.
- **Check for updates in the phone's Settings shows what it found**: that
  NectarLink is up to date, or the update with its **Update** button and
  progress, or why it couldn't check. Before, the button greyed out and nothing
  appeared.
- **Allowing installs continues the update.** When Android first asks to let
  NectarLink install updates, coming back from that screen now carries on with
  the update instead of staying on **Allow**.
- **Phone downloads resume.** A dropped or changed connection no longer fails
  the update: the download waits for the network and continues where it
  stopped, also after the app restarts. Progress shows the size downloaded.
- **Updates keep going in the background.** Leaving the screen no longer stops
  a phone update that's downloading. Saying no to Android's install prompt
  leaves the update ready to install instead of reporting an error.
- **The PC app comes to the front after updating.** It reopened behind other
  windows; now it comes forward and a notification says it's updated. The same
  fix brings the window forward when NectarLink is opened while already
  running.

## 0.1.1 (2026-10-15)

Fewer steps when sharing from the phone, clearer setup on phones that hold
back permissions, and Graphite as the phone's default look.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.1-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.1/Nectarlink-0.1.1-x64-setup.exe) | Windows | Windows 11, 64-bit |
| [Nectarlink-0.1.1-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.1/Nectarlink-0.1.1-android.apk) | Android | Android 8.0 or newer |

Both are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.1/SHA256SUMS.txt).
Installed copies update themselves.

### Changed

- **Sharing from the phone sends right away.** Choosing NectarLink in the
  Android share sheet starts the transfer immediately, with no Flick to send
  card or Undo countdown. With more than one PC connected, you pick one first.
  Progress shows in a notification with a **Cancel** button, followed by a
  **Sent to** confirmation that clears itself.
- **Files shared from the phone no longer open on the PC by themselves.** A
  shared photo or document is saved to `Downloads\Nectarlink` and announced in
  a notification. To have it open in its default app as it arrives, turn on
  **Settings › Files & Sync › Open files shared from the phone** (off by
  default).
- **Graphite is the phone app's default theme**, in light or dark to match the
  phone. Bloom and Glass remain in **Settings › Appearance**, and a theme you
  already picked stays as it is. The Windows app is unchanged.

### Fixed

- **Restricted settings during phone setup.** On Android 13 and newer, an app
  installed from a file can't get notification access or the accessibility
  service, and on Android 15 and newer the SMS permission, until the user
  allows restricted settings. When that happens, setup now explains it and
  offers **Open app info**: tap ⋮, then **Allow restricted settings**, and
  come back to grant.
- **Manage buttons in phone setup.** For a permission that's already granted,
  **Manage** now opens the screen where it can be changed: notification access,
  App info, All files access or Accessibility. Before, it did nothing.
- Release notes on GitHub keep their paragraphs instead of breaking at every
  line of the changelog.

## 0.1.0 "Pollen" (2026-10-14)

The first public release of NectarLink: the Windows app, the Android app and
the `nectarlink` command-line client. NectarLink connects an Android phone and
a Windows 11 PC directly over your network or a USB cable, end-to-end
encrypted, with no account and no cloud service.

### Downloads

| Download | For | Needs |
|---|---|---|
| [Nectarlink-0.1.0-x64-setup.exe](https://github.com/thtbee/nectarlink/releases/download/v0.1.0/Nectarlink-0.1.0-x64-setup.exe) | Windows | Windows 11, 64-bit |
| [Nectarlink-0.1.0-android.apk](https://github.com/thtbee/nectarlink/releases/download/v0.1.0/Nectarlink-0.1.0-android.apk) | Android | Android 8.0 or newer |

Both are listed with their SHA-256 hashes in [SHA256SUMS.txt](https://github.com/thtbee/nectarlink/releases/download/v0.1.0/SHA256SUMS.txt).

The Android app is signed with the project's release key. The Windows
installer isn't code-signed yet, so SmartScreen asks once: choose **More
info**, then **Run anyway**.

### Setup and pairing

- **Installer.** A setup window of its own, light or dark to match Windows.
  One click installs, with one administrator prompt. Setup adds the Windows
  Firewall rule for local connections, Start menu and desktop shortcuts,
  **Send to** in File Explorer and the update task, and starts NectarLink
  with Windows. **What this installs** on the
  first screen lists all of it. The last screen shows a QR code that opens the
  Android app's download page.
- **Uninstaller.** Removes everything setup added, along with the app's
  settings and pairings on the PC. Files you received and voice recordings
  stay where they were saved.
- **First-run walkthrough** in both apps: a privacy summary, installing the
  phone app, pairing, choosing what to share, and an optional PC check
  (notifications, Start with Windows, firewall). It resumes where you left off
  and can be reopened from Settings.
- **Features Guide** in both apps: every feature, whether it works with your
  paired phone right now, what would enable it, and a **Show me** button that
  goes to its control.
- **Pairing** by QR code (from the NectarLink app or any camera app), by
  picking a nearby device and comparing a 6-digit code, or automatically over
  a USB cable. Pairing links opened from other apps ask before pairing.
- **Power levels** on Android:
  - **Standard**: ordinary Android permissions.
  - **Assist**: adds the accessibility service, so the PC's mouse and
    keyboard can tap, swipe and type on the phone.
  - **Elevated**: a one-time Wireless debugging setup, no root. Adds real
    touch and key input, phone apps in their own windows, background clipboard
    sync, one-time codes on Android 15 and newer, Wi-Fi and Bluetooth
    switches, and in-call mute, hold and speaker.
- **Connection Doctor** in both apps: checks the firewall rule, the network
  profile, VPN routing, Wi-Fi client isolation and Android battery
  restrictions, and fixes what it can.

### Notifications

- The phone's notifications on the PC, as Windows popups and in a live feed
  on Home, grouped by app and conversation.
- Inline replies and notification actions from the PC.
- Dismissed on one device, dismissed on the other.
- Live Updates: progress bars, timers, deliveries and rides, kept current.
- One-time codes are detected and get a **Copy code** button. They are never
  kept in clipboard history.
- Pictures attached to notifications, such as photos in chat messages.
- Dismissed notification history, per-app mute rules and notification
  profiles.
- Optional: the PC's own notifications forwarded to the phone.

### Messages

- SMS and MMS conversations on the PC: read, reply, send pictures and start
  new conversations, with contact search.
- Chats from RCS, WhatsApp, Telegram, Signal and other messaging apps in the
  same inbox, answered through each app's own reply.
- Open conversations update as new texts arrive.

### Calls

- An incoming call banner on the PC with caller ID: answer, decline, or
  decline with a text message.
- Hang up from the PC. With Elevated: mute, hold, speakerphone and the keypad.
- Call any number or contact through the phone from the PC dialer.
- Recent calls and contacts.
- Call audio stays on the phone (see Known limitations).

### Clipboard

- Copy on one device and paste on the other: plain text, formatted text,
  images and copied files.
- On the phone: the **Send clipboard** Quick Settings tile, the share sheet
  and the home-screen widget. With Elevated, copies on the phone reach the PC
  in the background.
- Context chips on the PC for what was copied, such as **Open** for a link.
- Optional history of the last 50 items, encrypted on disk.
- Passwords from password managers are never sent, and anything Android marks
  as sensitive stays on the phone.

### Files and photos

- Files and folders in both directions at Wi-Fi speed. Transfers can be
  paused, resume after a dropped connection, and are verified with BLAKE3.
- **Send to** in File Explorer, drag and drop, and the share sheet on the
  phone.
- **Waiting to send**: files, clipboard items, links and alerts sent while
  the other device is offline are delivered in order when it reconnects.
- The phone's storage in File Explorer, and the PC's files from the phone.
- Folder sync between the phone and the PC.
- LocalSend compatibility, to send to and receive from LocalSend devices.
- Photos: the phone's camera roll, screenshots and albums on the PC, with
  full-resolution viewing, saving several at once, dragging into other apps,
  and alerts for new photos and screenshots.

### Screen mirroring and app windows

- The phone's screen in a window on the PC at up to 60 frames per second
  (H.264, H.265 or AV1, hardware decoded), with the phone's sound.
- Control it with the PC's mouse and keyboard (Assist or Elevated).
- Screenshots and MP4 recordings; keep the phone awake, or turn its screen off
  while mirroring.
- **Apps**: open any phone app in a window of its own on the PC, with its own
  taskbar icon, running beside whatever the phone shows (Elevated, Android 11
  and newer).
- Desktop mode (Samsung DeX and Android desktop mode) in a PC window.
- The PC's screen on the phone.

### Your PC from the phone

- Touchpad, air mouse, keyboard with a modifier bar, voice typing, and a
  presentation remote with a laser pointer.
- **Deck**: a grid of buttons for the PC (media, shortcuts, apps, commands and
  OBS Studio), with live volume and mute.
- Lock, sleep and wake the PC, including Wake-on-LAN.
- **Desk clock**: a stand display for the phone on a charger or desk stand,
  with the time, the PC's media and quick actions.

### Camera and sound

- **Phone as a webcam** through the NectarLink Webcam virtual camera, in
  Zoom, Teams, Meet, OBS and the Camera app, at up to 4K where the phone
  supports it, with lens and zoom controls.
- **Continuity Camera**: take a photo or scan a document with the phone, with
  corner cropping and a black-and-white mode, and have it on the PC's
  clipboard.
- **Phone as a speaker** for the PC's sound.
- **Voice recorder**: record on the phone with timestamped markers and save
  to the PC as M4A, MP3, WAV or FLAC.

### Across both devices

- **Handoff**: links, map locations, videos at the same timestamp, and
  documents open on the other device.
- Media controls in both directions.
- **Type on phone**: type into the phone with the PC's keyboard, without
  mirroring.
- Phone controls on PC Home: Do Not Disturb, ringer, volume, flashlight,
  brightness, Wi-Fi and Bluetooth.
- Battery levels and low-battery alerts, and **Find my device** to ring the
  phone.
- **Timeline**: a searchable history of everything that moved between your
  devices.

### On the PC

- Three themes, **Bloom**, **Glass** and **Graphite**, each in light and dark.
  The accent color can follow the desktop wallpaper, the album art of what's
  playing, or the paired phone's colors, or be one of five presets.
- **Command Palette** (`Ctrl+Alt+Space`) for every action, from any app.
- **Shelf** (`Ctrl+Alt+S`): a slide-out panel with the phone's latest photo,
  screenshot, clipboard item and recent files, plus Flick to send.
- **Nectar Island**: an optional pill at the top of the screen for calls,
  transfers, media, timers and alerts.
- The system tray and a taskbar Jump List.
- Automations: trigger-action rules, and `nectarlink notify-when` for an
  alert on the phone when a long task finishes.
- An opt-in local HTTP API on `127.0.0.1` with a bearer token, and a PowerToys
  Command Palette extension.
- Keyboard navigation and screen reader labels throughout.

### On the phone

- Material You colors from the wallpaper, in light and dark.
- A home-screen widget and a Quick Settings tile.
- A foreground service keeps the connection, with battery settings explained
  per manufacturer.

### Command-line client

`nectarlink` pairs (`pair`, `join`, `nearby`), lists and unpairs devices,
shows what works with a device (`caps`) and what it may do (`toggle`,
`toggles`), sends files and clipboard content, rings a device, controls
media, acts on notifications, and can stand in for a phone (`--as-phone`) for
testing. It builds on Windows and Linux.

### Privacy and security

- Local-first: devices connect directly over the local network or USB.
  Nothing passes through a NectarLink server, and there is no account.
- Every connection is QUIC with TLS 1.3, authenticated with Ed25519 device
  keys exchanged at pairing. Keys are protected by Windows DPAPI and the
  Android Keystore.
- Each paired device has its own feature switches. Remote control of the PC,
  shell commands and access to the phone's storage are off until you allow
  them.
- **Connect over mobile data** (off by default) keeps paired devices connected
  across networks through relays that carry only encrypted traffic.
- The only other internet traffic is the update check against GitHub
  Releases, which can be turned off.

### Updates

- Both apps check GitHub Releases once a day and verify every download
  against `SHA256SUMS.txt`. The Android app also refuses an APK not signed
  with its own key.
- **Install updates automatically** is on by default. On Windows, updates
  install through a system task once nobody has used the PC for 10 minutes and
  nothing is in progress, with no administrator prompt. Both settings can be
  turned off.

### Known limitations

- Call audio stays on the phone: Android doesn't let apps capture cellular
  call audio, and Windows reserves its Bluetooth hands-free API for its own
  apps.
- Without Elevated, Android doesn't let apps read the clipboard in the
  background. Use the Quick Settings tile, the share sheet or the widget.
- Chats from messaging apps show messages that arrive while connected. Older
  history and new chats need the app itself, for example in an app window.
- Apps that protect their screens, such as banking and streaming apps, show
  black when mirrored.
- The Windows Share sheet and the Widgets board need package identity from a
  signed installer. **Send to** in File Explorer and the Shelf work on every
  install.
- Wake-on-LAN from shutdown usually needs a wired connection.
- Windows adds its own copy button to some code notifications, so a popup can
  show two.

See [Known limitations](https://github.com/thtbee/nectarlink/blob/main/docs/guide/known-limitations.md) for the details.
