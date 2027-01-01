# Troubleshooting

If your phone and PC cannot find each other, disconnect when your phone screen turns off, or have trouble with a specific feature, follow the steps on this page.

## 1. Run the `Connection Doctor` First

NectarLink checks for what most often keeps devices apart, on Windows, Linux and macOS, and fixes what it can.

1. On your PC, open **Settings › Connection**.
2. Next to **Connection Doctor**, click **Check**.
3. The `Connection Doctor` inspects these things and shows plain-language results with action buttons:
   - **Windows or Linux Firewall**: Checks whether `nectarlink-desktop` is allowed to receive incoming UDP (QUIC) and mDNS packets (Windows Firewall on Windows, or `ufw` / `firewalld` on Linux). If a firewall rule is missing or blocked, click **Allow** to add the rule (requires Administrator / Polkit approval). On Windows the rule covers private and domain networks, never public ones. On Linux it lets in home networks only (`192.168.x.x`, `10.x.x.x` and `172.16.x.x` to `172.31.x.x`), and with `firewalld` it goes in the zone of the network you're on. On another network, as at many universities, the row says so and names the port: if you trust that network, open the port for it yourself with **Open settings**. When the firewall can't be read, as with rules of your own in `iptables`, or on a Mac, there's no row for it: check there yourself that NectarLink is let in.
   - **Network Profile (`Public` vs. `Private` on Windows)**: Windows 11 often marks home Wi-Fi networks as **Public** by default, which blocks local device discovery and incoming connections. If your home Wi-Fi is set to **Public**, switch it to **Private** in **Windows Settings › Network & internet › Wi-Fi › `<Your Network>` properties › Network profile type**. The pairing screen has a button for it too: **Set to Private** names the network, asks you first, and then Windows asks for an administrator. It counts for every app on the PC, so leave a network you share with strangers as it is.
   - **What features need (Linux)**: Whether your phone can control this PC, use its gamepad and pen, and show its screen, whether the virtual camera is set up, and whether phone storage can be mounted (`fusermount3`) and the programs that play and record sound are installed. Each row says what's missing.
   - **Local Network (macOS)**: Whether macOS lets NectarLink find devices on your network. If it doesn't, no phone is found: click **Open settings** and turn on NectarLink under **Local Network**.
   - **Active VPN Interfaces**: Full-tunnel corporate or privacy VPNs often route local subnet traffic (`192.168.x.x` / `10.x.x.x`) into the VPN tunnel so your PC and phone cannot reach each other directly. Enable **Split tunneling** (or "Allow LAN traffic") in your VPN client's settings, or connect your phone over a USB cable (`On USB`), or turn on **Connect over mobile data** on both devices.
   - **Suspected Wi-Fi AP Isolation (Guest / Campus Wi-Fi)**: If your PC can hear your phone's multicast mDNS broadcasts (seen within the last 2 minutes) but every direct QUIC connection attempt times out, your Wi-Fi router has **AP Isolation** (Client Isolation) turned on. AP Isolation is common on hotel, campus, cafe, and "Guest" Wi-Fi networks. To connect on an isolated Wi-Fi network, either switch both devices to your main home Wi-Fi SSID, plug in a USB cable, or turn on **Connect over mobile data** on both devices.
   - **The phone stopped answering**: If the PC hears the phone on the network but can't connect, and it has been connected to the phone at that address before, the router isn't what's in the way. The Doctor shows **`<phone>` is on this network but stopped answering**: the phone has most likely put NectarLink to sleep. Open NectarLink on the phone, and let it run in the background in the phone's battery settings (the Doctor lists the steps for your phone's maker).
   - **Connected over the internet, not directly**: With **Connect over mobile data** on, a phone the PC can't reach directly connects through a relay on the internet, which is slower, the camera and mirroring most of all. That's normal while you're out. If the phone is beside the PC, connect both to the same Wi-Fi (not a guest network) and turn off any VPN on either one.
   - **On the phone's hotspot but can't reach it**: When the PC is on the phone's own hotspot, the phone is the router, so AP isolation can't be what keeps them apart, and the Doctor shows **This PC is on `<phone>`'s hotspot but can't reach it** instead. Another network on the PC can get in the way, such as Windows' **Mobile hotspot** sharing the PC's connection. Turn it off, or connect with a USB cable.
   - **Reconnecting turned off**: After **Disconnect** or **Stop reconnecting**, the two stay apart on purpose, and the network isn't what's in the way. If it was used on the PC, the Doctor shows **Not reconnecting to `<phone>`**: select **Reconnect** on Home. If it was used on the phone, the PC still reaches the phone but is turned away, and the Doctor shows **`<phone>` is turning this PC away**: on the phone, tap **Reconnect** for this PC.
   - **Only over Bluetooth**: With **Bluetooth only** on for a phone, the Doctor shows **`<phone>` connects only over Bluetooth** while it's away, and checks nothing about the network for it. Keep it near with Bluetooth on, or turn **Bluetooth only** off: on the PC on its card in **Settings › Devices**, on the phone on the PC's page. If it's off on one and still on on the other, turn it off there too.
   - **Removed on the other device**: If you removed the PC on the phone (or the phone on the PC) while the two were apart, the other one shows **Removed on `<device>`. Pair again or remove it.** and stops trying to connect. Its settings and history stay until you pair again or remove it there too.

### Pairing says the PC can't be reached

**On a Mac,** look first in **System Settings › Privacy & Security › Local Network**: NectarLink has to be on there. If macOS's question was answered with **Don't Allow**, no phone is found. The Connection Doctor says so, and **Open settings** beside it goes there. After you turn it on, quit NectarLink and open it again if no phone shows up.

The phone keeps trying for about 25 seconds, by every address in the code and whatever it finds on the network. If nothing answers, it says what that points at, and **Try again** uses the same code, so there's nothing to scan again:

- **This phone isn't on Wi-Fi**, or **on different networks**: tap **Wi-Fi settings** and connect the phone to the PC's network, not its guest network.
- **The PC doesn't let this phone in**: the PC's firewall is in the way. The PC's pairing screen says so too, and **Allow** there fixes it. On Windows this usually means the network is set to **Public**, where NectarLink's firewall rule never lets devices in: if it's your home or work network, click **Set to Private** there (or **Open settings**, and set it to **Private** yourself).
- **The PC didn't answer**: check the firewall with the `Connection Doctor`. If it's fine, the router keeps devices apart (AP isolation), or a VPN is in the way. A USB cable works in both cases.
- **Android blocks NectarLink's network**: an always-on VPN is off while **Block connections without VPN** is on, so no app gets a network. GrapheneOS turns both on by default. Tap **VPN settings**, then turn the VPN on, or tap the gear beside it and turn **Block connections without VPN** off.
- **This phone doesn't let NectarLink use the network**: on GrapheneOS, the app's **Network** permission is off, which stops the USB cable too. Tap **App info** and allow **Network** under **Permissions**.
- **Android asks before an app talks to devices on your network** (Android 17): tap **Allow**.

No shared Wi-Fi at all? Connect the PC to the phone's hotspot or USB tethering. The phone looks for paired PCs there even with only mobile data, and the connection stays between the two devices. On the hotspot, Home on the PC shows **Hotspot** for the phone and the phone shows **On your hotspot** for the PC, not the phone's mobile network; over USB tethering they show **USB network** and **On a USB network**.

**Test the connection**, below the checks, measures how the PC reaches each connected phone right now: the way it's connected, the round trip, and the speed each way. It takes about five seconds and sends at most 128 MiB each way. Through a relay (**Connect over mobile data**), or straight over the internet, it measures only the round trip: the speed test could use the phone's mobile data. A slow round trip or speed on Wi-Fi usually means a weak signal or a busy network; try the same test with a USB cable to compare. `nectarlink link-test` does the same from the command line, and `--over-relay` lets it test the speed through a relay or over the internet too.

## 2. Phone Disconnects When Its Screen Is Off (Per-OEM Battery Guides)

If NectarLink stays connected while the Android app is open on screen, but drops its connection a few minutes after you lock your phone (causing inline replies, notifications, or file transfers from your PC to wait or time out), Android or your phone manufacturer's battery manager is putting NectarLink to sleep.

### Step 1: Allow Standard Android Background Access

1. On your phone, open **NectarLink › Settings › Battery and background**.
2. Next to **Stay reachable in the background**, tap **Allow** and confirm Android's prompt to let NectarLink run without battery restrictions (`Unrestricted`).
3. Optional on Android 12 and newer: set up [Wake when PC is nearby](wake-when-nearby.md) in the same section so Android wakes NectarLink when your PC's Bluetooth beacon comes into range.

### Step 2: Apply Your Phone Brand's Extra Battery Setting

Several Android manufacturers add their own proprietary background task killers on top of standard Android. NectarLink detects your phone's manufacturer and shows the matching guide right inside **Settings › Battery and background** (tap **Battery settings** there to jump directly to the system screen):

| Phone Brand | Required Settings |
| :--- | :--- |
| **Samsung (One UI)** | 1. Open **Android Settings › Apps › NectarLink › Battery** and select **Unrestricted**.<br>2. Open **Android Settings › Device care › Battery › Background usage limits** and make sure NectarLink is not in **Sleeping apps** or **Deep sleeping apps** (add it to **Never auto sleeping apps**). |
| **Google Pixel** | Open **Android Settings › Apps › NectarLink › App battery usage**, tap **Allow background usage** (the row text itself, not just the toggle), and select **Unrestricted**. |
| **Xiaomi / Redmi / POCO (HyperOS / MIUI)** | 1. Open **Android Settings › Apps › Manage apps › NectarLink** and turn **Autostart** (or **Background autostart**) **On**.<br>2. Tap **Battery saver** and select **No restrictions**. |
| **OnePlus (OxygenOS)** | Open **Android Settings › Apps › App management › NectarLink › Battery usage** and turn on both **Allow background activity** and **Allow auto-launch**. |
| **Oppo / Realme (ColorOS / Realme UI)** | Open **Android Settings › Apps › App management › NectarLink › Battery usage** and turn on both **Allow background activity** and **Allow auto-launch**. |
| **Vivo / iQOO (Funtouch OS / OriginOS)** | Open **Android Settings › Apps › NectarLink › Battery**, select **Unrestricted** (or **High background power usage**), and enable **Autostart** in Background power consumption management. |
| **Huawei / Honor (EMUI)** | Open **Phone Manager (or System Optimizer) › App launch**, turn **Off** **Manage automatically** for NectarLink, and keep all three toggles (**Auto-launch**, **Secondary launch**, and **Run in background**) turned **On**. |
| **Infinix / Tecno / itel (XOS / HiOS / itel OS)** | 1. Open **Android Settings › Apps › NectarLink › Battery** and select **Unrestricted**.<br>2. Open **Android Settings › Battery › Power Consumption Ranking › NectarLink**, and under **Power Consumption Behavior Control** choose **No Restrictions** instead of **Intelligent Management**.<br>3. Turn on **Auto-start** in **Phone Master** if your phone has it (adding a NectarLink widget to your Home screen also keeps one of the phone's freezers away).<br>4. If it still disconnects with the screen off, set up `Elevated` (Step 3). |

**On ColorOS 17, those switches may not be enough.** An Oppo phone with both on, unrestricted battery use and NectarLink's accessibility service on still stopped NectarLink about 3 seconds after its screen went off ([#1722](https://github.com/offhive/nectarlink/issues/1722)). The phone's system log then has a line with `OplusHansManager`, `freeze` and `LcdOff`. We know of no setting, and no command `Elevated` could run, that reliably prevents it: ColorOS decides inside the system which apps it leaves alone. If NectarLink still shows as offline after you turn the screen on, open it on the phone.

If your phone closes NectarLink in the background three times in a week although it's **Unrestricted**, Home on the phone says **Your phone keeps closing NectarLink** and opens the maker's own setting. That's worked out on the phone and sent nowhere.

### Step 3: Automatic Recovery With `Elevated`

If your phone still closes NectarLink in the background after the battery settings above (common on ColorOS, OxygenOS, and HyperOS), `Elevated` can bring it back for you. While `Elevated` is set up and running (through Wireless debugging, Shizuku, or root) and **Run in the background** is on, its shell helper watches for NectarLink's connection service closing unexpectedly and starts it again, waiting longer each time (5 seconds, 30 seconds, 2 minutes, then every 10 minutes) and stopping after 10 tries in a row so it never drains your battery.

You can turn this off in **NectarLink › Settings › Power and permissions › Elevated › Bring NectarLink back if the phone closes it** (on by default once `Elevated` is set up). Quitting NectarLink, turning off **Run in the background**, or using **Force stop** in Android Settings leaves NectarLink closed. So does **Stop** in Android's list of active apps (Android 13 and later), with or without `Elevated`: NectarLink then stays off until you open it, share something to it, or tap one of its tiles or widgets. Restarting the phone or plugging it into a PC doesn't start it. Without `Elevated`, NectarLink relies on Android's battery settings above: with battery use set to **Unrestricted**, it also looks about every 15 minutes whether its connection still runs, and starts it again if the phone closed it. That never wakes the phone, so one that sleeps does it once its screen is on.

**On Infinix, Tecno and itel phones with Android 14 or later, `Elevated` also keeps NectarLink from being frozen.** Some of them (HiOS 14.5 on a Tecno, for one) freeze it about 14 seconds after the screen goes off, even with a widget and battery use set to **Unrestricted**, and the PC then shows the phone as disconnected until you turn its screen on ([#1784](https://github.com/offhive/nectarlink/issues/1784)). While `Elevated` is running, **Run in the background** is on and a device is paired, it puts NectarLink on the list of apps the phone's own freezer leaves alone, and checks that each time the screen goes off. If the phone doesn't take that, it asks Android every 10 seconds with the screen off to leave NectarLink unfrozen. It never wakes the phone for either. Quitting NectarLink, or turning off **Run in the background** or `Elevated`, takes it off that list again, unless you had put it there yourself. On Android 13 and earlier `Elevated` doesn't do this, so the settings in Step 2 are all there is.

## 3. Android Sideloading: Play Protect Blocks and Android 13+ "Restricted Settings"

### Google Play Protect Blocks the APK Without an "Install anyway" Button

When you download `Nectarlink-<version>-android.apk` in a mobile browser, Google Play Protect may show a prompt:

- **If "More details" is shown**: Tap **More details › Install anyway**.
- **If there is no "Install anyway" button (only "OK")**: Google Play Protect's **Enhanced Fraud Protection**, on in 185 markets including India, automatically blocks browser-sideloaded APKs that declare `READ_SMS`, `BIND_NOTIFICATION_LISTENER_SERVICE`, or `BIND_ACCESSIBILITY_SERVICE` in `AndroidManifest.xml`. To install:
  1. **Option A (On phone)**: Open **Google Play Store**, tap your **profile icon** (top right) › **Play Protect** › **Settings** (gear icon), and temporarily toggle off **Scan apps with Play Protect** (choose **Pause**). Install `Nectarlink-<version>-android.apk`, then turn **Scan apps with Play Protect** back on.
  2. **Option B (Over USB from PC)**: Open **Settings › Install on a phone** on the PC and connect the phone with a cable. It takes you through USB debugging and installs NectarLink for you.

### Android 13+ "Restricted Settings" (Grayed-Out Notification or Accessibility Switch)

On Android 13 and newer, if you install an APK downloaded from a browser or GitHub Releases, Android disables the **Notification access** and **Accessibility** switches until you explicitly allow restricted settings for that app:

1. Tap **Allow** on **Show notifications on your PC**, or under **Assist** in **Settings › Power and permissions**, in NectarLink so Android sees that you tried to turn it on once.
2. Return to NectarLink's **Settings › Power and permissions** and tap **App info** (or open **Android Settings › Apps › NectarLink**).
3. Tap the **three-dot menu** in the top-right corner of the App info screen and tap **Allow restricted settings**.
4. Authenticate with your fingerprint, face, or PIN.
5. Go back to NectarLink and tap **Allow** again. The switch can now be turned on normally.

### GitHub Is Slow or Doesn't Open

The same files are on the project's own address, `downloads.nectarlink.org`. Pick yours under **GitHub slow or not opening?** on [nectarlink.org/download](https://nectarlink.org/download#mirror). They match the release's `SHA256SUMS.txt`, which is there too.

The PC and phone apps get their updates from there first, and in 0.1.8 when GitHub doesn't answer. So does the install command for Linux. If its address on GitHub doesn't open either, run this one (from 0.1.8 on):

```bash
curl -fsSL https://downloads.nectarlink.org/install.sh | sh
```

## 4. Troubleshooting `Elevated` (Wireless Debugging)

### The 6-Digit Pairing Code Notification Does Not Appear or Fails

- **Keep the code dialog open on screen**: Android invalidates the 6-digit Wireless Debugging pairing code the moment you navigate away from the **Pair device with pairing code** dialog. Keep that dialog visible on screen, pull down your notification shade over it, tap **Enter code** on NectarLink's notification, and type the 6 digits there.
- **No field appears when you tap Enter code**: Some phones and tablets (Xiaomi Pad 5 on MIUI 13, for one) don't show the notification's reply field. Tap **Type in app** on the notification, or **Type the code** in NectarLink's **Settings › Power and permissions**. On a tablet, keep Settings beside NectarLink in split screen (**Open Settings beside this** does that where Android can), since the code goes away when Settings is covered.
- **Make sure Wi-Fi is connected**: Android's built-in Wireless Debugging only runs while connected to a Wi-Fi network.
- **If the phone says "The phone forgot NectarLink's pairing"**: If you tapped **Forget all** under Paired devices in Android's Wireless Debugging settings, open NectarLink's **Settings › Power and permissions** and tap **Set up** to pair Wireless Debugging again.

### `Elevated` Stops When the Wi-Fi Drops

Android turns Wireless debugging off whenever the phone leaves its Wi-Fi or joins another. If **USB debugging** is off too, it then stops everything debugging started, `Elevated` included, and copied text no longer goes to your PC by itself.

Turn on **Keep Elevated on without Wi-Fi** in **Settings › Power and permissions**. It turns on USB debugging, and `Elevated` then goes on over mobile data or another network. No cable is needed. A PC you plug the phone into still has to be allowed on the phone before it can use debugging.

`Elevated` still needs Wi-Fi to start again after:

- a phone restart
- a pause for a banking app
- a NectarLink update
- on some phones, a change of what USB is used for, such as file transfer

If the switch doesn't stay on, the phone blocks USB debugging: on a Samsung phone, turn off **Auto Blocker** first. **Shizuku** and root don't need this switch.

### `Elevated` Stops After Turning Developer Options Off

- If you turn the master **Developer options** switch off in Android Settings, Android stops Wireless Debugging and terminates the `Elevated` shell helper. Keep **Developer options** turned on if you use `Elevated` features. When you reboot your phone or reconnect to Wi-Fi with Developer options on, NectarLink turns Wireless debugging back on and restarts `Elevated` by itself, as long as **Turn Wireless debugging back on** is on (the default) in **Settings › Power and permissions**. With it off, turn Wireless debugging on yourself in Developer options.

### A Banking App Won't Open

Many banking apps refuse to run while **Developer options**, USB or Wireless Debugging, or an accessibility service is on, all of which `Elevated` and Assist use. NectarLink can switch them off while those apps are open:

1. Open **Settings › Power and permissions › Pause for banking apps** and tap **Choose apps**.
2. Pick your banking and payment apps. NectarLink needs `Elevated` set up once, and usage access (tap **Allow** if it asks), to see which app is open.
3. Open a banking app as usual. NectarLink turns off Developer options, debugging and its accessibility service while it's open, and turns back on exactly what was on when you leave. A notification shows while it's paused, with **Turn back on**.

Whenever Assist is off, whether you turned it off, Pause did, or **Assist only while a PC uses the phone** did, NectarLink also hides its accessibility service from Android, so other apps don't see it installed. To turn Assist on again, start from NectarLink (**Assist** in **Settings › Power and permissions**): Android's Accessibility settings list it only after NectarLink opens them. It stays listed for 2 minutes after you come back to NectarLink, in case you're on your way back there (allowing restricted settings on a Samsung phone goes through App info). If it still goes missing on your phone, turn on **Keep Assist in Android's Accessibility list** in the same section: it then stays listed, and banking apps can see it.

If it still refuses, open it from a shortcut first. NectarLink only notices a banking app once it's on screen, and many check as they start, before that. Tap **Add shortcut** next to the app and open it from that home screen shortcut: NectarLink pauses first, then opens the app. If NectarLink paused for an app you opened another way, its notification says so too.

The pause runs in NectarLink's background service. With **Run in the background** off, NectarLink can't see a banking app open, and the shortcut opens it without pausing; the card says so. Turn it on in **Settings › Battery and background**.

In the GitHub and F-Droid builds, on Android 12 and later, Pause can also turn off accessibility services from other apps that a banking app objects to. Tap **Choose services** under **Pause other accessibility services** and pick them; the card lists the ones it pauses. NectarLink turns them off while the banking app is open and back on, in the same order, when you leave, and also after a crash or a restart. Screen readers, switch access and other services people rely on are never offered. The list shows the services of apps you installed, on or off, and leaves out ones that come with the phone, speak, play sounds, drive a braille display, explore the screen by touch, read the phone's keys, or say they're an accessibility tool. It needs `Elevated` running and **Run in the background** on, and nothing is paused until you pick a service.

If the card says Android kept some settings on, or didn't let NectarLink turn them off, a banking app may still see them. Turn off **Developer options** and Assist by hand before you open it.

Some apps only mind the accessibility service, and crash or close even when opened from the app drawer. With `Elevated` set up, turn on **Assist only while a PC uses the phone** in the same section: Assist is then on only while a PC shows the phone's screen, an app window, or types on it, and off again about 15 seconds after. That's all `Elevated` still needs Assist for (pressing Send in chat apps, and typing letters outside the basic Latin set). The first time you add a banking app to Pause with `Elevated` ready, NectarLink also offers to turn this on with **Turn on** / **Not now** (never on its own, and only once on that phone; you can still change the switch in Settings later).

Some banking apps also check things the pause can't switch off, and NectarLink can't change those:

- A phone that is or was ever rooted (on Samsung phones, a tripped Knox flag), or Shizuku.
- Apps installed from outside the Play Store that could control the screen, record it or draw over other apps, which can include NectarLink itself while it runs.
- Known remote-control or screen-sharing apps being installed at all, even when switched off.

## 5. Troubleshooting USB Auto-Pair and `On USB` Transport

If plugging your phone into your PC with a USB cable does not trigger USB auto-pair or switch your connection to `On USB`:

1. **Check the USB cable**: Use a USB cable that carries data (some charging-only cables lack data wires).
2. **Enable USB debugging on the phone**: Open **Android Settings › Developer options** and turn on **USB debugging**.
3. **Approve the RSA key prompt on the phone**: Wake your phone screen when plugging it into the PC, check **Always allow from this computer**, and tap **Allow** on Android's **Allow USB debugging?** dialog.
4. **Check Connection Doctor on the PC**, even if Wi-Fi works. If **Use USB debugging** is off, turn it on in **Settings › Connection** and restart NectarLink. Install Android's USB tools from **Settings › Install on a phone** if they're missing. If `adb` isn't running, choose **Start adb** in the Doctor. With `adb` running, the Doctor also says when the phone hasn't allowed this PC yet, when Windows has no driver for it, or when there's no phone on a cable. With **USB only** on, Home on the phone tells you whether it's waiting for a cable, USB debugging or the PC.
5. **Declined or failed a moment ago**: after a pairing over USB is declined or fails, the phone pairs over USB only with its pairing screen open for a few minutes. Open **Pair with your PC** on the phone and plug the cable in again. A PC on NectarLink 0.1.6 or older needs that pairing screen open every time, so update it or pair by QR code.

### Home says `USB network`

The phone's **USB tethering** is on, and the connection goes over it rather than through `adb`. It's the same cable, so nothing needs fixing. A few things to know while it's on:

- Android's USB tethering shares the phone's mobile data with the PC, and the PC may send its own internet traffic through the phone. Turn it off on the phone when you don't need it.
- Windows usually marks the tethering network as **Public**, and the Connection Doctor may suggest making it Private. NectarLink still connects over it (the PC dials the phone), so you can leave it Public.
- Pairing over USB, `Elevated` over USB and installing the phone app from the PC still need USB debugging.
- A Mac shows the tethering as an ordinary network, since macOS doesn't say which networks are USB.

## 6. Troubleshooting Screen Mirroring and Audio

### Mirroring Is View-Only (Mouse Clicks Do Nothing)

- At the `Standard` power level, Android does not allow apps to inject touch or key events into other apps. To control your phone with your PC mouse and keyboard during mirroring, turn on **`Assist`** or **`Elevated`** in **Settings › Power and permissions** on your phone.
- **On Xiaomi, Redmi and POCO phones with `Elevated`:** if the picture works but clicks and typing do nothing, and no banner asks you to turn on control, open **Developer options** and turn on **USB debugging (Security settings)**. The phone blocks simulated input without it.

### Mirror Window Shows a Black Screen

- If the whole mirror window stays black only while a specific app (such as a banking app, password manager, or DRM video player) is open on your phone, that app sets Android's `FLAG_SECURE` window flag to block screen capture. Switching back to your phone's home screen restores the image immediately.

### NectarLink Runs Without Your Graphics Card (Linux)

When the graphics driver doesn't work, NectarLink closes once, opens again by itself and draws everything with the processor. That happens after a driver update without a restart, in a session without a graphics card, or when it starts before the desktop is ready. `Connection Doctor` then has a row that says so, and it's in the report under `drawing`.

It's slower then, and plainer: pictures have square corners, there's no blur or honeycomb, your wallpaper isn't on the phone on Home, and **Dark picture** isn't offered in app windows. The next time you open NectarLink it uses the graphics card again. If the row comes back, restart the PC, then look at the driver.

### "Needs Windows' Media Feature Pack" on Windows N Editions

Windows N and KN editions (for example Windows 11 Pro N or Enterprise N LTSC) come without Windows' media components. NectarLink starts and connects without them, but showing the phone's video (mirroring and app windows), sharing the PC's screen, recordings and the phone webcam need them. Add them in **Settings › System › Optional features › View features**: search for **Media Feature Pack**, install it, and restart the PC.

### No Sound on PC During Screen Mirroring

- Make sure your phone is running **Android 10 or newer** (earlier Android versions do not support internal audio capture).
- Check that the speaker icon in the `mirror` window toolbar on your PC is not muted, and that your phone's media volume is turned up.
- Note that some Android apps explicitly block third-party `AudioPlaybackCapture` in their manifest (see [Known Limitations](known-limitations.md)).

## 7. Troubleshooting Phone as Webcam (`NectarLink Webcam`)

### `NectarLink Webcam` Does Not Appear in Zoom, Teams, Meet, or OBS

1. Open NectarLink on your PC and go to **Settings › Camera**.
2. Check the **Virtual camera add-on** row. If it shows **Set up** instead of **Ready**, click **Set up** and approve the Windows Administrator prompt. If it says that NectarLink has to be installed for everyone, click **Install for everyone…** first.
3. Close the app you want to use the camera in (Zoom, Teams, OBS or your browser) and open it again, so it reads its list of cameras again.
4. On Windows 10, the camera only shows in 64-bit apps that find cameras through DirectShow. A 32-bit app, or one that only looks for Media Foundation cameras, such as Windows' own Camera app, won't list it.

### Clicking "Start webcam" on the PC Stays on "Starting camera"

- A PC has to ask before it uses your phone's camera, unless **Start the camera and microphone without asking** is on for that PC. Look at your phone and tap the **`<PC>` wants to use your camera** notification (or open NectarLink on your phone and tap **Webcam › Start webcam**).

### The Phone's Camera Doesn't Start When an App Opens the Webcam

1. In PC **Settings › Camera**, check that **Start when an app opens the camera** is on, **Source** is **Camera**, and the chosen phone is connected.
2. Look at the phone: unless you let this PC start its camera without asking, it waits for a tap on the request.
3. If you updated NectarLink while an app had a camera open, restart your PC. Windows can keep the previous version's camera loaded then, and one from before 0.1.8 can't tell NectarLink that it's in use. The camera itself still works when you start it by hand.
4. After you stop the webcam or decline the request, close the camera in the app and open it again.

### The Phone's Microphone Doesn't Start When an App Opens It

1. In PC **Settings › Sound and media**, check that **Start when an app opens the microphone** is on, and that **Output** is a virtual audio cable or virtual microphone.
2. In the app, pick the microphone at the other end: **NectarLink Microphone** or **CABLE Output** with VB-CABLE, `NectarLink Phone Microphone` on Linux.
3. Check that the phone is connected over a network or a cable, and look at it: unless you let this PC start its microphone without asking, it waits for a tap on the request.
4. After you stop the microphone or decline the request, close it in the app and open it again.

## 8. NectarLink on the PC Says It Can't Open Its Key

Each device has a key of its own, and Windows and macOS keep it locked to your account. When someone else resets your Windows password (with a rescue tool, or from another administrator account), or NectarLink's data folder comes from another computer, the system can't open that key any more, and NectarLink says so instead of starting.

- **Try again** helps if the system was only busy, or if you've just allowed NectarLink to use your Mac's Keychain.
- **Start with a new key** starts over. Your settings, folders and history stay, except clipboard history the system can't open either: a new one starts then. Your phones see a new PC, so pair each of them again, and set up unlocking with your phone again if you use it. Copied text and links that were waiting to be sent are dropped.

The old key isn't deleted: it stays in NectarLink's data folder as `identity-<number>.old`.

### NectarLink Says Its Database Was Damaged

The database holds your paired devices, their switches and the Timeline. If a power cut or a failing disk damages it, NectarLink starts with a new one and tells you what it could keep: usually your devices, sometimes only the copy from before the last update, and at worst nothing, so you pair them again. Unlocking the PC with a phone always has to be set up again. The damaged file stays in the data folder for 30 days as `nectarlink.db.damaged-<number>`.

### Going Back to an Older Version

An update can change the database so that older versions can't use it. The PC app keeps a copy from before the last such update for 30 days, without the chats from your phone's apps. It's removed earlier when you unpair a device or use **Clear everything**.

**On Windows, for 14 days after an update**, use **Settings › Updates › Go back**. A new version that fails to start three times goes back by itself. Both work from the first update after 0.1.9.

**To 0.1.9 or later** there's nothing to do by hand otherwise: install the older version. If it can use the newer database, it does. Settings it doesn't know stay in its settings file and are back once you update again; new options inside a rule, a list or a device's settings can be lost. Otherwise it goes back to its copy and says so. What changed since the update isn't there then, and what was waiting to be sent is paused under **Waiting to send**, so nothing goes out twice. A device you unpaired and a switch you turned off since stay that way. The newer database stays in the data folder for 30 days as `nectarlink.db.newer-<number>`.

**To 0.1.8 or 0.1.7**, by hand. If another PC uses a [virtual monitor](pc-to-pc.md#as-a-monitor) of this one, first turn off **Turn off the extra monitor when it isn't used** in **Settings › Screen**: these versions can't turn it on again. Going back to 0.1.7, first, if you use these:

- **This PC's key** on Linux: turn it off and start NectarLink once more. 0.1.7 can't open the key while it's in the keyring, and doesn't connect.
- Synced folders with **Ignore patterns**: turn them off. 0.1.7 doesn't know the patterns and copies those files too.

Then:

1. Quit NectarLink from its tray icon.
2. Open its data folder: `%LOCALAPPDATA%\Nectarlink` on Windows, `~/.local/share/Nectarlink` on Linux, `~/Library/Application Support/Nectarlink` on a Mac.
3. Move `nectarlink.db`, `nectarlink.db-wal` and `nectarlink.db-shm` somewhere else (the last two may not be there). Without a file `nectarlink.db.v18` beside them, 0.1.8 can use them as they are: leave them and go on with step 5. Going back to 0.1.7, also move `clipboard_history.enc` and the folder `clipboard_images`: 0.1.7 can't open them, and wouldn't keep new copies while they're there.
4. Rename `nectarlink.db.v18` to `nectarlink.db` for 0.1.8, or `nectarlink.db.v12` for 0.1.7.
5. Install the older version, and turn off automatic updates there.

Devices you paired after the update have to be paired again. Conversations you archived, marked unread or deleted only on the PC show as if you hadn't, the numbers of new texts and notifications start over, and **Activity** doesn't say which numbers, links or files an agent's action was about. All of that is there again once you update.

Back on 0.1.8 or 0.1.7, what's new in 0.1.9 is gone, also after you update again: app groups, the commands in lists of adb commands, which apps have **Pop-ups that stay**, and what you chose in settings that are new. On Linux, the phones' folders are in `~/Nectarlink` again. Files that were still being sent can end as **Cancelled**: before you go back, let them finish, or send them again afterwards.

Back on 0.1.7:

- Switches are as they were before the update. If you turned one off for a device since, such as **Remote mouse, keyboard and Deck**, turn it off again.
- What was waiting to be sent when you updated waits again, and can go out twice. Remove it under **Waiting to send** if it was sent since.
- In a folder synced **Both ways**, a file deleted on one side just before you went back can come back from the other.
- Clipboard history starts empty, with its limits and incognito mode at their defaults.
- Photo backup, if it's on, looks at all your photos again and copies them once more. Photos still in its folder under their own names aren't doubled. Ones you deleted, renamed or moved come back.
- Rules made for one phone run for any phone there. Check them in **Settings › Shortcuts and rules**.
- At most one device stays beside your PC, and only at the left or right. Set the others up again after you update.

The phone can stay on 0.1.8: it works with a PC on 0.1.7. Android doesn't install an older version over a newer one, and removing the app means pairing again.

## 9. NectarLink Says It Stopped or Reopened Itself

Windows shares some memory among all programs and drivers. When it runs out, Windows refuses new work to every program, and
NectarLink loses the connection to your phones for good. NectarLink then saves your settings, finishes recordings and opens itself
again, in the tray or with its window, wherever it was. A notification says so, and your phones reconnect on their own.

If it happens again within 30 minutes, or Windows still has nothing to give when it opens again, NectarLink stays open and says **NectarLink stopped**. Click **Reopen** when you're ready.

The same shows when NectarLink can't start at all for lack of it. Started with the PC, it tries for a quarter of a minute first, and then a notification says so.

When it keeps happening, something on the PC uses that memory up, often a VPN, firewall, antivirus or network driver:

1. Restart the PC. That clears it for now.
2. If it comes back, open Task Manager and look at **Performance › Memory › Non-paged pool**. Several gigabytes is far too much.
3. Update the PC's network driver, VPN and antivirus, or turn them off one at a time to find the one.

You can also [send a report](#10-reporting-a-problem). It says how many handles and how much of that memory NectarLink and the whole
PC used, in numbers only.

## 10. Reporting a Problem

On your PC, open **Settings › Help and about** and click **Report a problem** (also at the bottom of the `Connection Doctor`). Pick what it's about, say what happened, and NectarLink adds what helps us find the cause: app and system versions, the PC's graphics card and driver, what the Doctor checked, how features have been doing, recent crashes and the recent activity log. You see the whole report before anything leaves your PC, and you can leave any part out. **Send** files it as an issue for you and tells you its number, with no GitHub account needed; if the PC is offline, it goes out by itself later. **Open on GitHub** opens a new issue with the short parts filled in and copies the report to paste into it. Reports are public on GitHub.

The report holds no names, messages, files, numbers or addresses from NectarLink: the log is written that way from the start ([privacy](privacy-and-security.md)). **Open logs**, next to the version in the same section, opens the log folder itself. For a problem that comes and goes, such as a phone on a USB cable that doesn't come back, turn on **Detailed log** and use **View the log** (both in **Settings › Connection**) to see each step as it happens, then include the log in the report.

If NectarLink's window stops responding on Windows, leave it open for 20 seconds before you close it. NectarLink then notes in its log which part of the app or of Windows it waits for. Open it again and send a report.

## 11. iPhone

On the iPhone, **Settings › Connection Doctor** checks the usual causes and offers the fix.

### The PC says the iPhone is asleep

That's normal. iOS stops NectarLink a few seconds after you leave it. Open it on the iPhone, and it connects by itself. If you've just opened it and the PC still says so, wait a few seconds, then run the Connection Doctor.

### Something I sent from the PC hasn't arrived

Open NectarLink on the iPhone. Files and links wait on the PC for two weeks, copied text and pictures for a day. The PC has to be on and connected for them to go. After that time the PC says what ran out, with **Send again**.

### The iPhone can't find or reach the PC

- **"NectarLink can't see your network"**: open the iPhone's **Settings › Apps › NectarLink** and turn on **Local Network**.
- **Another Wi-Fi**: both have to be on the same one, and not on a guest network, which keeps devices apart.
- **The PC is there but doesn't let the iPhone in**: that's its firewall. Run the [Connection Doctor on the PC](#1-run-the-connection-doctor-first).
- **A VPN**, on either one, can get in the way. Turn it off to try.

### A large file stopped when I left the app

Don't swipe NectarLink away in the app switcher: that ends the transfer. iOS can also stop it. Open NectarLink again and it goes on where it was. For something very large, keep the app open.

### Send clipboard does nothing

Tap **Paste** when iOS asks. If you chose **Don't Allow** once, open the iPhone's **Settings › Apps › NectarLink › Paste from Other Apps** and choose **Ask** or **Allow**.

### Wake doesn't start the PC

The iPhone has to be on the same network as the PC, and Wake-on-LAN has to be on in the PC's BIOS and for its network adapter. It works best over a cable ([more](known-limitations.md)).

### Notifications over Bluetooth stopped

On the iPhone, open **Settings › Bluetooth**, tap **ⓘ** next to the PC and check that **Share System Notifications** is on. If it is and nothing comes, choose **Forget This Device** there and pair again from the PC's **Settings › Devices**. If Phone Link runs on the PC, close it.

### After moving to a new iPhone

Pair the PC again. The keys stay on the old iPhone on purpose.
