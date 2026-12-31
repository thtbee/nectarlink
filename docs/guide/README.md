# NectarLink User Guide

NectarLink connects your Android phone and your PC directly over your local network: notifications, messages, calls, clipboard, files, photos, screen mirroring, camera, sound and input. The PC app runs on Windows, Linux and macOS (preview). An [iPhone app](iphone.md) is on its way.

<p align="center">
  <img src="images/home-bloom.png" alt="Home in NectarLink for Windows, Bloom theme" width="760">
</p>

Each page covers one area: what it does, what it needs, how to use it, where your data stays and the limits. How NectarLink is built is in the [technical documentation](../technical/README.md).

## Table of Contents

### Setup and Foundations

- [Getting Started](getting-started.md): System requirements, installing on Windows, Linux, macOS and Android, the first-run walkthrough, pairing methods (QR code, 6-digit nearby code, USB auto-pair), and choosing an Android power level (`Standard`, `Assist`, or `Elevated`).
- [NectarLink on iPhone](iphone.md): What the iPhone app does and when, pairing, sending both ways, unlocking the PC with Face ID, Control Center, and what iOS doesn't allow. Not out yet.
- [Wake when PC is nearby](wake-when-nearby.md): How Android's Companion Device association wakes NectarLink when your PC's Bluetooth beacon is in range, what it needs, battery and privacy, and how to turn it off.
- [Linux Phone Unlock](linux-phone-unlock.md) covers biometric enrollment and setup for Linux-PAM screen lockers, with an Android phone or an iPhone.
- [Niri and Noctalia](niri-and-noctalia.md): what works on the Niri compositor and what to set up, and the community plugin for the Noctalia shell.
- [Two PCs Together](pc-to-pc.md): Pairing two PCs with each other and what they do without a phone: files, the clipboard, links, ringing, Send to and one mouse and keyboard.
- [NectarLink on a Server](headless.md): Running `nectarlink daemon` on a server or NAS without a screen: pairing it, sending it files and text, its settings file, and systemd units.

### Everyday Features

- [Home](home.md): The cards on the PC's Home, the phone card, arranging the cards for each phone, the keyboard, and going back to the default. The phone's own Home is in [Settings](settings.md#customizing-home-on-android).
- [Notifications](notifications.md): Live notification feed, Windows popups, inline replies, action buttons, Live Updates and timers, one-time verification code detection, per-app rules, and forwarding PC notifications to your phone.
- [Messages](messages.md): SMS and MMS conversations, Unified Conversations from chat apps (`MessagingStyle` and `RemoteInput`), image attachments, contact search, and one-time codes.
- [Calls](calls.md): Incoming call banners on your PC, answering or declining calls, placing calls from the PC dialer or contacts, call history, `Elevated` in-call controls, and talking through the PC.
- [Clipboard](clipboard.md): Sharing plain text, HTML, images, and copied files between PC and phone, Quick Settings tile and share sheet sending, `Elevated` automatic background sync, smart context chips, encrypted 50-item history, and automatic exclusion of passwords and one-time codes.
- [Files and Transfers](files-and-transfers.md): Sending files and folders both ways, drag and drop, File Explorer `Send to` integration, pause and resume, BLAKE3 integrity verification, what waits to be sent while a device is offline, mounting phone storage in File Explorer, looking through the PC's folders from your phone (off until you turn it on for each device, read only), folder sync, and LocalSend compatibility.
- [Sharing a Wi-Fi Network](wifi.md): Giving a paired phone or PC one Wi-Fi network without typing its password again, what each system asks, and what happens to the password.
- [Photos](photos.md): Browsing the phone camera roll, screenshots, and albums on your PC, full-resolution inspection, dragging photos directly into File Explorer or desktop apps, and new photo alerts.

### Screen, Camera, Audio, and Input

- [Mirroring and App Windows](mirroring.md): Mirroring your phone screen at up to 120 fps (H.264 or H.265), forwarding phone audio, taking screenshots and MP4 recordings, keeping the phone awake or turning its physical screen off, remote touch and keyboard input (`Assist` and `Elevated`), opening individual phone apps in their own `app window`, reverse mirroring your PC screen to your phone, and seeing one of your phones on another phone or tablet.
- [Cameras and Audio](cameras-and-audio.md): Using your phone as a webcam (`NectarLink Webcam` virtual camera add-on), lens and zoom controls, taking photos and scanning documents with the phone, with corner crop and black-and-white enhancement, using your phone as a low-latency wireless speaker for PC audio, and recording voice notes with timestamped markers.
- [Input and Control](input-and-control.md): Controlling your PC from your phone (touchpad, gyroscope air mouse, keyboard with modifier bar, voice dictation, presentation remote with laser pointer), typing on your phone from your PC keyboard, the `Deck` macro pad, phone system controls on PC Home, Desk clock stand display with charging limit alerts, Lock, Sleep, and Wake-on-LAN actions, and running `adb` commands on the phone.
- [Desktop Surfaces and Automation](desktop-surfaces.md): The slide-out `Shelf` edge panel, `Nectar Island` on-screen activity pill, the searchable cross-device `Timeline`, the global `Command Palette` (`Ctrl+Alt+Space`), rich `Handoff` for links, maps, videos, and documents, `notify-when` task completion alerts, trigger-action automations, the local HTTP API, and the command-line client.
- [AI agents](ai-agents.md): Let Claude Code, Codex, Cursor and other AI assistants on your PC use NectarLink, with the permissions you choose and your approval for anything sensitive.

### Configuration, Privacy, and Support

- [Settings Reference](settings.md): Every setting in the PC app (all 22 sections) and the Android app explained one by one.
- [Privacy and Security](privacy-and-security.md): Plain-language overview of Ed25519 device identity keys, cryptographic pairing, QUIC TLS 1.3 end-to-end encryption, local-first networking, automatic update checks, opt-in **Connect over mobile data**, what each device may do on the PC and on the phone, consent prompts, and local data retention.
- [Troubleshooting](troubleshooting.md): Running the `Connection Doctor`, resolving firewall, public network, VPN, and Wi-Fi AP isolation issues, configuring per-OEM Android battery settings, and fixing `Elevated` Wireless Debugging, USB transport, audio, and virtual camera issues.
- [Frequently Asked Questions (FAQ)](faq.md): Direct answers to common questions about accounts, networks, battery usage, multiple devices, and platform support.
- [Known Limitations](known-limitations.md): What Windows, Linux, macOS, Android and the hardware don't allow, and what to do instead.

## Glossary

NectarLink uses consistent terms across the PC app, the Android app, and this guide:

| Term | Definition |
| :--- | :--- |
| `pair` | The one-time cryptographic ceremony that links a phone and a PC. Pairing exchanges Ed25519 public keys and verifies a shared secret via a QR code token or a 6-digit confirmation code. |
| `paired device` | A phone or PC that has completed pairing and is stored in your local trust store. Only a `paired device` can open an encrypted NectarLink session with your device. |
| `Standard` | The default Android power level. It uses ordinary Android runtime permissions and notification listener access, requiring no accessibility service and no developer options. |
| `Assist` | The second Android power level. It adds NectarLink's Android Accessibility Service (**Assist** under **Power and permissions**) so your PC mouse and keyboard, or your other phone or tablet, can tap, swipe, scroll, and type during screen mirroring without developer setup. |
| `Elevated` | The third Android power level (**Elevated** under **Power and permissions**). It uses Android's built-in Wireless Debugging (or USB `adb`, Shizuku or root) to run a local shell helper (`UID 2000`, no root). It enables real-time touch dragging, gamepad input, `app window` streaming, automatic background phone-to-PC clipboard sync, sensitive notification OTP detection on Android 15+, Wi-Fi and Bluetooth toggles, and in-call mute/hold/speaker controls. |
| `mirror` | A live video and audio stream of your phone's primary screen inside a dedicated window on your PC (or, with **Share PC screen to phone**, your PC's screen on your phone). |
| `app window` | A single Android application streamed to its own independent window on your PC using an Android virtual display (`Elevated` on Android 11+), running alongside whatever is on the phone's physical screen. |
| `Deck` | A customizable button grid on your phone that acts as a macro pad and live audio controller for your PC. |
| `Shelf` | A slide-out edge panel on your PC (`Ctrl+Alt+S`) that holds your phone's latest photo, latest screenshot, current clipboard item, and recent files for quick drag-and-drop sharing without stealing window focus. |
| `Timeline` | A searchable local history of what moved between your devices: files, clipboard items, links, saved photos, voice recordings, chat notes, and mirroring or webcam sessions. |
| `island` (**Nectar Island**) | An optional compact pill at the top or bottom of your PC monitor that displays live phone calls, file transfer progress, media playback, timers, and alerts. |
| `Waiting to send` | What you sent while the other device was offline: files, clipboard items, links and task alerts. They go in order as soon as it reconnects. On the PC they're behind the sync button at the top right, on the phone in a card on Home. |
| `Command Palette` | A keyboard-driven launcher on your PC (`Ctrl+Alt+Space`) for running any NectarLink action, sending text or files, starting mirroring, or jumping to settings from any application. |
| `Connection Doctor` | A diagnostic tool in the PC app (**Settings › Connection › Connection Doctor**) and Android app that checks firewall rules, network profile type, VPN routing, Wi-Fi AP isolation, and Android background battery restrictions. |
| **Connect over mobile data** | An opt-in setting (**Settings › Connection** on both devices, off by default) that allows paired devices to stay connected across different networks (such as LTE/5G and home broadband) using end-to-end encrypted relay packets when a direct LAN path is unavailable. |
| `Handoff` | Sending an active web link, map location (`geo:` URI), video link with its current playback timestamp, or document to a paired device so it opens immediately in the default application on the receiving side. |
