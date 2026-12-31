# Frequently Asked Questions (FAQ)

## General and Accounts

### Do I need to create an account or sign in to use NectarLink?

No. NectarLink has no user accounts, no sign-in screens, and no cloud servers. Each device generates its own cryptographic Ed25519 identity key locally on first launch, and you link your devices directly by scanning a QR code or comparing a 6-digit code.

### Is NectarLink free and open source?

Yes. The desktop and Android apps, the CLI and the MCP server are licensed under [GPL-3.0-or-later](../../LICENSES/GPL-3.0-or-later.txt) (with an app-store distribution exception), the shared Rust core crates are licensed under [MPL-2.0](../../LICENSES/MPL-2.0.txt), and the protocol specifications and documentation are licensed under [CC BY 4.0](../../LICENSES/CC-BY-4.0.txt). There are no paid tiers, subscriptions, or advertisements.

### Does NectarLink only work with Samsung or Pixel phones?

No. NectarLink works with any Android phone or tablet running Android 8.0 (API 26) or newer, regardless of manufacturer (Samsung, Google Pixel, Xiaomi, OnePlus, Motorola, Sony, Nothing, Asus, Oppo, Realme, Vivo, Huawei, and others).

### Does NectarLink work with an iPhone?

An iPhone app is being built and isn't out yet. It sends files, photos, links and text both ways, controls the PC, and unlocks it with Face ID. iOS stops an app when you leave it, so the PC keeps what you send until you open NectarLink on the iPhone. [NectarLink on iPhone](iphone.md) has the details.

## Networking and Connectivity

### Do my phone and PC have to be on the same Wi-Fi network?

By default, yes: NectarLink connects directly over your local network (Wi-Fi or Ethernet) or over a USB data cable (`On USB`). If you want your phone and PC to stay connected when you leave home on mobile data (LTE/5G) or use a separate Wi-Fi network, turn on **Connect over mobile data** in **Settings › Connection** on your PC and **Settings › Connection** on your phone.

### Does my data pass through a server when I use **Connect over mobile data**?

When **Connect over mobile data** is turned on and a direct peer-to-peer UDP path cannot be established between your networks, encrypted QUIC packets are forwarded through an `iroh` relay. Because the TLS 1.3 session is encrypted end to end between your phone's key and your PC's key, the relay only forwards opaque encrypted packets and can never read your notifications, messages, clipboard, or files. When your devices are on the same local network or connected by USB, all device-to-device traffic goes straight between them without leaving your local network (by default, installed copies also check `downloads.nectarlink.org`, with GitHub behind it, over HTTPS for app updates, which you can turn off on the PC in **Settings › Updates**, and most send a daily count, which you can turn off too; see [Privacy and Security](privacy-and-security.md)).

### Can I use NectarLink without Wi-Fi at all, using only a USB cable?

Yes. USB needs Android's `adb` on the PC: **Settings › Install on a phone** can download it for you. When NectarLink starts and no adb server is running, it starts one, so a restart needs nothing from you. Then enable **USB debugging** in your phone's Developer options and plug your phone into your PC with a USB data cable. NectarLink automatically detects the USB connection, lets you pair with a 6-digit confirmation code, and runs your entire encrypted session (`On USB`) over the cable.

### What happens if I send a file or copy a link while my other device is asleep or offline?

It is not lost. NectarLink places files, folders, clipboard sends, `Handoff` links, and `notify-when` task alerts into a persistent `Waiting to send` queue stored in SQLite. You can see and cancel them behind the sync button at the top right on the PC, and in **Waiting to send** on the phone's Home, and they are delivered automatically in order as soon as the other device reconnects.

### Can I pair multiple phones with one PC, or one phone with multiple PCs?

Yes. You can pair two or more phones (for example, a personal phone and a work phone, or a phone and an Android tablet) with the same PC, and you can pair your phone with both a desktop PC and a laptop. Connected devices appear first in the device switcher on Home, and each feature's section of PC **Settings** lets you configure it independently for each paired device.

### Does NectarLink only work between a phone and a PC?

No. Two PCs pair with each other and send files, the clipboard and links, ring each other, and share one mouse and keyboard, with no phone needed. See [Two PCs Together](pc-to-pc.md). A Linux server or NAS without a screen can join too, to take files and text from your phone and PCs: see [NectarLink on a Server](headless.md).

## Power Levels and Permissions

### Do I need to root my phone to use NectarLink?

No. Every everyday feature works at the default `Standard` power level using normal Android permissions, and advanced features (`Elevated`) use Android's own Wireless Debugging, which runs a small helper as the shell user (`UID 2000`).

If your phone is already rooted (Magisk, KernelSU or APatch), you can pick **Root** under **Start it with** when setting up Elevated, then tap **Set up**. NectarLink then starts the same helper through root, still as the shell user with the same permissions, so it needs no pairing and comes back by itself after a restart or away from Wi-Fi. NectarLink never asks for root unless you choose this. Magisk needs version 26 or newer: older versions start the helper without the shell user's groups, so it can't open its connection, and NectarLink says so.

If you already use [Shizuku](https://shizuku.rikka.app/), you can pick **Shizuku** under **Start it with** instead (it shows when Shizuku's app is installed). Shizuku asks once whether NectarLink may use it; after that Elevated starts through Shizuku whenever it runs, with no pairing of its own, and keeps working away from Wi-Fi. The helper is the same and runs as the shell user. That also holds when Shizuku itself was started with root: the helper runs as the shell user, with that user's groups only. If your phone gives NectarLink no way to switch to the shell user, it says so: start Shizuku through Wireless debugging then, or pick **Root**. After a restart, start Shizuku again, then open NectarLink once: Shizuku only tells apps it's running when they come to the front, and Elevated starts as soon as it hears. If Android closes NectarLink in the background, Shizuku keeps the helper running and NectarLink picks it back up when it starts again, without waiting to be opened. Turning Elevated off stops the helper too.

[Shevery](https://github.com/HmnDev-Tech/shevery) works the same way from 0.1.9: with it on the phone, **Start it with** offers **Shevery**. It needs no Compatibility Stubs for that. NectarLink offers it only when the app is signed with Shevery's own certificate. A copy under another name, such as its Stealth version, is offered as **Shizuku**, and only while it runs.

### Why does Android 13+ gray out the Notification access or Accessibility switch ("Restricted settings")?

Android 13 and newer block sideloaded APKs (apps installed outside an app store) from turning on Notification Listener or Accessibility services until you confirm in **App info**. Open **Android Settings › Apps › NectarLink**, tap the three-dot menu in the top-right corner, tap **Allow restricted settings**, verify with your fingerprint or PIN, and then return to NectarLink to turn the switch on.

### How do I hide the small NectarLink button that floats on my phone's screen?

That button is Android's accessibility shortcut, not something NectarLink asks for. Since Android 12, Android may add it for any accessibility service you turn on, and Assist doesn't need it. To hide it, open **NectarLink: control from your devices** in Android's **Accessibility** settings (on a Samsung phone, under **Installed apps**) and turn off **NectarLink: control from your devices shortcut**. Leave **Use NectarLink: control from your devices** on, and Assist keeps working. On Android 14 and newer, you can also drag the button to **Remove** at the bottom of the screen.

### Do I have to re-pair Wireless Debugging (`Elevated`) every time I reboot my phone?

No. You only enter the 6-digit Wireless Debugging pairing code once during initial setup. After that, whenever your phone reboots or reconnects to Wi-Fi, NectarLink automatically turns Wireless Debugging back on and starts the `Elevated` helper in the background by itself. In the Google Play version, first switch on **Turn Wireless debugging back on** in Settings.

### Can I use NectarLink if I do not want to grant SMS, Call, or Photo permissions?

Yes. Every Android permission is optional, and NectarLink's capability matrix adapts the user interface to show only what you have enabled. For example, if you only want clipboard sync, file transfers, and screen mirroring, you can skip SMS, Calls, Contacts, and Photos permissions completely.

## Battery, Memory, and Performance

### How much battery does NectarLink use on my phone?

Connected and idle, NectarLink keeps one connection open and wakes only when something happens. On your local network, with the phone's screen off, the two check on each other about every 50 seconds, or every 5 while something on the PC waits for the phone to disconnect (a rule, **Disconnect alerts** or **Clear photo thumbnails when disconnected**). We haven't measured the drain on enough phones to give a number: Android's battery screen shows it for yours. Mirroring and **Phone as webcam** use the video encoder, and more battery, only while they run.

### Does NectarLink work on Linux or Windows 7?

Linux, yes, from 0.1.5: Ubuntu 24.04 or newer, Debian 13, Fedora 40 or newer and other distributions from 2024 on, on 64-bit Intel or AMD, and on 64-bit ARM from 0.1.7. See [Getting Started](getting-started.md) and what's different in [Known Limitations](known-limitations.md#on-linux). Windows needs Windows 10 version 2004 or newer, so Windows 7 and 8 aren't supported. The Mac app, a preview, needs macOS 14.4 or newer.

### How much RAM and CPU does the Windows app use in the background?

In the system tray, about 14 MB of working set (54 MB private) and no measurable CPU while idle. When you close the window with **Keep in tray**, NectarLink lets go of it and its pictures. While the window is open, large pages such as Settings and Photos are let go a few minutes after you leave them. The numbers and how they were measured are in [Performance budgets](../technical/performance-budgets.md).

## Privacy and Data Management

### Does NectarLink send my clipboard when I copy a password from my password manager?

No. Password managers on both Windows (such as 1Password, Bitwarden, and KeePassXC) and Android 13+ mark copied passwords with system privacy flags (`ExcludeClipboardContentFromMonitorProcessing` on Windows and `ClipDescription.EXTRA_IS_SENSITIVE` on Android). NectarLink checks those flags before reading or sending the clipboard and skips any sensitive item, unless you turn on **Sync copied passwords** in **Settings › Clipboard**. One-time verification codes (OTPs) are also excluded from clipboard history and `Timeline`.

### How do I delete my local history or unpair a device?

- To wipe your local history and caches while keeping your paired devices and settings, open **Settings › Storage and privacy** on either device and click **Clear everything…** (or click **Clear** next to any individual category such as **Clipboard history**, **Notification history**, **Timeline**, **Cached messages**, or **Photo thumbnails**).
- To begin with an empty history each time NectarLink starts, turn on **Start empty** there. Each device has its own switch.
- To unpair a device, open **Settings › Devices** on the PC, or the device in **Settings › Your devices** on the phone, and click **Unpair**. Both devices remove each other from their trust store and drop any queued items for that peer.
