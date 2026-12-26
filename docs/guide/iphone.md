# NectarLink on iPhone

The iPhone app links your iPhone and your PC directly, like the Android app: files, photos, links and text both ways, a touchpad and keyboard for the PC, your Deck, the PC's screen, a document scanner, and lock and wake from Control Center.

> **Not out yet.** There's nothing to install today. This page describes the app as it stands in the project, so it can still change before the first release.

One thing is different from Android, and it explains most of this page: **iOS stops an app a few seconds after you leave it.** NectarLink is connected while it's open on your iPhone. The rest of the time your PC shows the iPhone as **Asleep** and keeps what you send it. Open NectarLink and it all arrives.

## What You Need

- An iPhone with **iOS 26** or newer. [Showing the iPhone's screen on the PC](#showing-your-iphones-screen-on-the-pc) needs **iOS 27**.
- NectarLink on a PC with Windows, Linux or macOS, up to date. An older one doesn't know that an iPhone sleeps, and says it's gone. See [Getting Started](getting-started.md).
- Both on the same Wi-Fi or local network, at least to pair.

## Pairing

1. On the PC, open NectarLink and choose **Pair a phone** on Home, or **Pair a new device** in **Settings › Devices** when you already have one.
2. On the iPhone, open NectarLink and tap **Pair a PC**.
3. iOS asks whether NectarLink may find devices on your local network. Tap **Allow**: without it the app can't reach your PC.
4. Scan the code on the PC. That's all.

No camera, or it's quicker without: tap your PC under **PCs nearby**. Both screens then show six digits. If they're the same, tap **They match** on the iPhone and confirm on the PC. If they aren't, tap **They don't**, and nothing is paired.

Scanning the code with the iPhone's Camera app works too. NectarLink opens, asks first, and then has you compare the six digits.

A USB cable doesn't connect an iPhone to NectarLink. It's always the network.

You can pair several PCs. With more than one, tap the PC at the top of Home to switch.

## What Works, and When

| Feature | When it works |
| :--- | :--- |
| **Send files, photos, links and copied text to the PC** | Any time you open the app. If the PC is off, they wait on the iPhone. |
| **Get files, links and copied text from the PC** | When NectarLink is open. Until then the PC keeps them: files and links for **two weeks**, copied text and pictures for **a day**. |
| **Touchpad, air mouse, keyboard, slides, gamepad, Deck** | While the app is open |
| **The PC's sound, music and power** | While the app is open |
| **The PC's screen** | While the app is open and both are on the same network |
| **Lock, wake and ring the PC, press a Deck tile, send the clipboard** | Also from Control Center, the Lock Screen, the Action button and Shortcuts |
| **Your photos and contacts on the PC** | While the app is open, and only after you turn each one on |
| **Your iPhone's screen on the PC** | From when you start it until you stop it, also outside the app |
| **Notifications, calls and music on the PC** | [Over Bluetooth](#notifications-calls-and-music-on-the-pc), without the app |

## Sending to the PC

- **From NectarLink**: **Send files** and **Send photos** on Home.
- **From any other app**: tap **Share** and choose **NectarLink**. If it says **Ready. Open NectarLink to send.**, open the app and it goes.
- **What you copied**: tap **Paste** beside **Send clipboard** on Home. iOS lets an app read the clipboard only when you tap Paste, so nothing you copy is ever sent by itself.

**Large files go on when you leave the app.** iOS shows the progress and a way to stop it. Two things end it early: swiping NectarLink away in the app switcher, and iOS itself, which can take the time back at any moment. Nothing is lost then: open NectarLink and it goes on where it was.

Photos are sent as they are, at full size. A Live Photo goes as a photo; to send its video too, turn on **Send Live Photos with their video** in **Settings › Files and history**.

## Getting Things From the PC

Send from the PC as you would to any phone ([Files and Transfers](files-and-transfers.md)). While the iPhone is asleep, the PC says so and lists what's waiting under **Waiting to send**.

Files land in **Received files** on Home, and in Apple's **Files** app under **On My iPhone › NectarLink › Received**. Copied text goes to the iPhone's clipboard. A link shows a card with **Open**: it doesn't open by itself.

To receive something large, keep NectarLink open, or tap **Keep receiving** and leave.

## Controlling the PC

Open **Remote** for the touchpad, the air mouse, the keyboard with dictation, and the slides with a laser pointer. The gamepad is behind the button at the top right; on Windows it needs the free ViGEmBus driver, and the app tells you when it's missing. **Deck** on Home has the tiles you set up on the PC, and **Controls** has the sound, what's playing, Wi-Fi and the power menu. With more than one sound output on the PC, tap **Plays on** there to choose one, or to change one's own volume.

The PC asks before it lets a phone control it. Answer it there, or allow it in the PC's **Settings › Control**.

A Mac has no Deck. See [Input and Control](input-and-control.md) for what each part does.

## Seeing the PC's Screen

**PC screen** on Home shows a Windows or Linux PC's screen on the iPhone. Touch it directly, or switch to a pointer with a touchpad under the picture. You can pick another screen, a single window or the PC's webcam, and how sharp and how smooth the picture is. The PC asks the first time.

Turn the iPhone sideways for a picture that fills the screen.

This works only while the iPhone is on the same network as the PC. A private network such as Tailscale counts too. Away from it, the page says so, and the picture comes back by itself once both are on one network again.

## Showing Your iPhone's Screen on the PC

This needs iOS 27 or newer. Tap **Show my screen** on the PC's page, or ask from the PC. Each time, NectarLink says what the PC will see, and then Apple's own window asks what to share. Nothing starts without that tap.

The PC sees everything on your screen until you stop, also codes and passwords you type. Stop it in NectarLink or in the status bar. The PC can only watch: iOS lets no app tap or type for someone else.

## Unlocking the PC With Face ID

Once it's set up, your iPhone unlocks a **Windows** or **Linux** PC with Face ID or Touch ID.

1. On the PC, turn on **Unlock this PC with the phone** in **Settings › Lock, unlock and wake**. On Linux, follow [Linux Phone Unlock](linux-phone-unlock.md).
2. On the iPhone, open the PC's page in **Settings** and turn on **Unlock it with Face ID**. Compare what both show, and confirm.

At the lock screen, open NectarLink on the iPhone and tap **Unlock**. It asks for Face ID every time. The key is made in the iPhone's Secure Enclave and can't leave it. If you change Face ID or Touch ID on the iPhone, the key stops working, and you turn this on again.

## Your Photos and Contacts on the PC

Both are **off** until you turn them on in **Settings › Photos on the PC** and **Settings › Contacts on the PC**. iOS then asks what NectarLink may see. You can let it see only the photos you pick.

The PC can look only while NectarLink is open on the iPhone. Deleting a photo from the PC asks on the iPhone each time. [Photos](photos.md#photos-from-an-iphone) has the PC's side, with saving as JPEG.

## Notifications, Calls and Music on the PC

iOS lets no app read another app's notifications. It does give them to a computer it's paired with over Bluetooth, and NectarLink on Windows and Linux can use that. This is a **preview**. It works without the app being open, and takes about five minutes to set up.

The steps are in [An iPhone's Notifications](notifications.md#an-iphones-notifications), and in the app on the PC's page under **iPhone over Bluetooth**.

## Control Center, the Action Button and Shortcuts

NectarLink has buttons to lock, wake or ring a PC, to press a Deck tile, and to send what you copied.

- **Control Center**: open it, touch and hold an empty spot, tap **Add a Control** and search for NectarLink. Pick a button, then the PC it's for.
- **Action button**: in the iPhone's **Settings › Action Button**, swipe to **Controls** or **Shortcut** and pick one from NectarLink.
- **Shortcuts and Siri**: send text, files or a link, lock or wake the PC, in your own shortcuts and automations.

On the Lock Screen they work after Face ID. **Send clipboard** opens NectarLink, because iOS lets only an open app read the clipboard, and iOS may ask whether it may paste.

## Also in the App

- **Scan**: turns paper into one PDF and sends it to the PC.
- **Chat**: notes to yourself, on both screens. What you write while the PC is away waits on the iPhone, with a clock on it, and goes out when the PC is back. Files that wait are in the chat too: cancel all of them, or one by one while none has gone out.
- **Timeline** and **Clipboard history**: what went back and forth, kept encrypted on the iPhone. Search it, pin it, send it again.
- **Desk clock**: a clock for the iPhone on its stand, with a to-do list, reminders and what the PC plays.
- **Watch**: what plays on the PC, played on the iPhone when you send it from there.

## Away From Home

Turn on **Connect away from home** in the iPhone's **Settings › Connection** and **Connect over mobile data** in the PC's. The two then reach each other over the internet, encrypted from one to the other. Both are off by default. Large files can use up your data plan.

**PC screen** doesn't work this way: it needs the same network as the PC, or a private one such as Tailscale.

## What iPhone Doesn't Allow

These aren't missing by choice, and no setting turns them on:

- Staying connected in the background.
- Sending what you copy by itself.
- Reading or answering your texts, and reading or answering other apps' notifications. Bluetooth shows notifications, without replies.
- Putting a call's sound on the PC.
- Controlling the iPhone from the PC, or opening its apps there.
- Changing the iPhone's Wi-Fi, Bluetooth, sound or other settings from the PC.

Other limits are in [Known Limitations](known-limitations.md#with-an-iphone).

## Where Your Data Stays

- Everything goes straight between your iPhone and your PC, encrypted. There's no account and no cloud.
- The app collects nothing about you. It has no daily count and no advertising.
- History and keys stay on this iPhone. They aren't in its backups, so **a new iPhone has to be paired again**, also after you move everything over.
- A problem report is public and goes only when you tap **Send**, after you've read all of it.

More in [Privacy and Security](privacy-and-security.md#on-an-iphone).

## If Something Doesn't Work

Open **Settings › Connection Doctor** on the iPhone. It checks Wi-Fi, the permission for your local network, whether the PC is there and answers, and whether the versions fit, and offers the fix. The usual cases are in [Troubleshooting](troubleshooting.md#11-iphone).
