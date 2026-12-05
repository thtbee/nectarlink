# Privacy and Security

NectarLink is built so that your personal data stays on your own devices under your direct control. There is no user account, no cloud database and no advertising SDK. The only usage data is an anonymous daily count (see below). Every connection between your phone and your PC is mutually authenticated and encrypted end to end.

For a line-by-line engineering audit of every network, IPC, shared-memory, and filesystem boundary, see [`docs/SECURITY-REVIEW.md`](../SECURITY-REVIEW.md).

## 1. Device Identity Keys

When NectarLink starts for the first time on your PC or Android phone, it generates a persistent 256-bit **Ed25519** cryptographic identity keypair:

- **How devices are identified**: Every device is addressed by its 32-byte Ed25519 public key (`DeviceId`), never by an IP address, hostname, or email address.
- **How your private key is protected at rest**:
  - On **Windows**, `identity.key` is encrypted using the Windows Data Protection API (**DPAPI** via `CryptProtectData` with `CRYPTPROTECT_UI_FORBIDDEN` and entropy `b"nectarlink/identity/v1"`), tied to your Windows user account credentials (not hardware-backed).
  - On **Android**, `identity.key` is encrypted by a non-exportable **AES-256-GCM** key (`nectarlink.identity.v1`) inside the **Android Keystore**, which may be hardware-backed depending on your phone.
  - On **macOS**, `identity.key` is sealed with **AES-256-GCM** using a 256-bit key kept in your **login Keychain** (`app.nectarlink.identity`). A copy of the app's data folder alone can't act as this Mac. Removing that Keychain item makes the key unreadable, and the app then creates a new identity that has to pair again.
  - On **Linux**, `identity.key` isn't encrypted yet. It's protected by file permissions (`0600`), so only your user can read it, but anything running as you can, and so can anyone who reads the disk. Full-disk encryption covers the second case.

## 2. Cryptographic Pairing (Out-of-Band Secret and 6-Digit SAS)

An unknown device on your Wi-Fi network can never read your notifications, clipboard, or files. Devices only communicate after completing a mutual pairing ceremony (`ALPN = "nectarlink-pair/0"`):

- **QR Code Pairing**: When you display a pairing QR code on your PC, NectarLink generates a one-time 128-bit random secret (`s`, encoded in URL-safe base64) that expires after 5 minutes and is invalidated after use or after 5 failed attempts. Scanning that QR code proves your phone observed the secret out of band by computing `HMAC-SHA256(s, "nectarlink-pair-v0" || idA || idB)` over both devices' Ed25519 public keys (`idA` for the initiator and `idB` for the responder).
- **Nearby and USB 6-Digit Code Pairing**: When you pair without a camera (via **Pair nearby** or **USB auto-pair**), both devices establish a TLS 1.3 session, exchange SHA-256 commitments to 128-bit random nonces (`nA` and `nB`), and derive a 6-digit Short Authentication String (**SAS**) using **HMAC-SHA256** (`uint32_be(HMAC-SHA256(nA || nB, "nectarlink-sas-v0" || idA || idB)[0..4]) mod 1,000,000`). If an attacker on an untrusted Wi-Fi network attempted a man-in-the-middle attack, the public keys in the SAS calculation would not match on both sides. Nothing is paired until you confirm **Codes match** on both devices.

- **Pairing links opened from outside the app**: A `nectarlink://pair` link that reaches the phone from a web page, another app, or the system camera never pairs on its own. The phone asks first, naming the PC, and pairs only after you tap **Pair**.

<p align="center">
  <img src="images/pair-link-prompt.png" alt="The phone asking Pair with Bee? after a pairing link was opened" width="360">
</p>

Once paired, each device saves the peer's Ed25519 public key in its local SQLite trust store (`peers` table).

**Install ID**: Each device also shares a 32-character install ID with the devices it pairs with. It is a salted BLAKE3 hash of the Android ID on the phone, or the Windows machine GUID or Linux machine ID on the PC, so the underlying identifier is never sent. It is used for one thing: when you reset and re-pair the same device, the old entry is replaced instead of left behind. Two different devices with the same name are never merged.

## 3. End-to-End Encrypted Connections (QUIC + TLS 1.3)

Every post-pairing session (`ALPN = "nectarlink/0"`) runs over **QUIC** (via `iroh`) with **TLS 1.3** mutual authentication:

- **Mutual verification**: Both the phone and the PC verify the peer's Ed25519 signature during the TLS 1.3 handshake and immediately drop any connection whose public key is not in the local `peers` table.
- **USB tunnel encryption**: Even when connected over a USB cable (`On USB`), NectarLink runs the exact same TLS 1.3 end-to-end encrypted QUIC protocol over the local loopback bridge.
- **Strict wire bounds**: Every protocol message is length-prefixed CBOR capped at 1 MiB before memory allocation (`MAX_FRAME_LEN`), preventing malformed frames from exhausting memory.

## 4. Network Connections and Automatic Update Checks

### Local-First Device Communication

- **Local network by default**: By default, NectarLink discovers your paired devices on the local network using mDNS and connects directly over LAN IPv4/IPv6 or a USB cable (`127.0.0.1:53319` over `adb forward`). No device-to-device data leaves your local network unless you turn on **Connect over mobile data**.
- **What counts as local**: private addresses (such as `192.168.x.x`), link-local and Tailscale addresses, and also addresses inside a network the device itself is on, such as a home network with global IPv6 or an office numbered from public IPv4. Ranges wider than /16 for IPv4 or /48 for IPv6 never count.
- **Phone hotspot**: a PC on the phone's own hotspot or USB tethering is on the same local network. The phone looks for paired PCs there even when its only other connection is mobile data. A device whose router is the other paired device (a PC on the phone's hotspot) counts every direct path to it as local, its mobile data addresses included: on the hotspot, packets to them go straight to the phone.
- **Bluetooth (opt-in)**: with **Bluetooth when there's no network** on, on both devices, a PC also paired in the system's Bluetooth settings reaches the phone over a Bluetooth RFCOMM link when nothing else works. It carries the same encrypted session, only for light messages, and only between devices already paired in NectarLink. A network or cable replaces it as soon as one works.
- **Opt-in **Connect over mobile data** (`away_mode`, off by default on both PC and Android)**: If you turn on **Connect over mobile data** in **Settings › Connection** on the PC and **Settings › Devices** on Android, NectarLink maintains your connection when your phone is on LTE/5G or a different Wi-Fi network.
- **What it publishes**: While it's on, your device publishes its network addresses to `iroh`'s public address service under its public key, so your other device can find it. Your device's name isn't included.
- **Turning it off**: It takes effect right away. Publishing and looking up stop, connections that aren't on your local network or USB close, and no relay carries anything more. One idle connection to the relay stays open, carrying nothing, until NectarLink next restarts.
- **End-to-end encryption over relays**: When a direct UDP hole-punch cannot be established while **Connect over mobile data** is enabled, encrypted QUIC packets are forwarded through an `iroh` relay. Because TLS 1.3 terminates exclusively inside your phone and your PC using your paired Ed25519 keys, a relay only sees opaque encrypted UDP datagrams and can never decrypt your messages, notifications, clipboard, or files.
- **Extra protection for remote storage**: Even if you have enabled **Show the phone in File Explorer** (`storage`) on your home Wi-Fi, NectarLink blocks storage browsing over a relay connection unless you also explicitly enable **Remote PC file access** (`remote_files`, off by default) in **Settings › Files**.

### Automatic Update Checks

To keep your installation current without an app store, installed copies check this project's GitHub repository over HTTPS. Each check sends only a `User-Agent` such as `Nectarlink/<version> (Windows)`, with no personal or device information.

- **What's fetched**: your channel's feed, `https://raw.githubusercontent.com/thtbee/nectarlink/channels/<stable|nightly>.sig.json`. It's signed twice, with Ed25519 and the post-quantum ML-DSA-65, and the apps check both against a key built into them, so only the project's own release workflows can say what to install. A download is only accepted from this repository's own release files, and only if its SHA-256 matches the signed feed.
- **How often on the PC**: 30 seconds after startup, then every 12 hours on Stable or every 2 hours on Nightly.
- **How often on Android**: at most once a day on Stable or every 6 hours on Nightly, in the background and when the app comes to the front, and when you tap **Check for updates**. A paired device can tell another that a build is out, which only starts the same check sooner. It can't name a file.
- **Installing on Windows**: with **Install updates automatically** on (the default), the update runs at a quiet moment, or when you click **Update**. The installer registers a Windows task, **Nectarlink Update**, that runs the update as SYSTEM so no administrator prompt is needed. Whoever starts it, it fetches the release itself and installs only an official build for the PC's update channel that is newer than the installed one and matches its published SHA-256. It writes what it did to `update.log` in the install folder.
- **Turning automatic installs off on Windows**: when an account turns **Install updates automatically** off, the task installs nothing until that same account turns it on again (or an administrator does); **Update** asks for an administrator in the meantime. On a shared PC, another account turning it on doesn't undo your choice. The channel the task follows, `update-channel` in `C:\ProgramData\Nectarlink`, is one setting for the PC and only ever reads `stable` or `nightly`. The most either can do is install, or not install, an official release that is newer than the one installed.
- **Installing on Android**: a newer APK is downloaded, checked and installed. Android only installs it over NectarLink if it carries the same signature, so only official builds can update the app.
- **Installing on Linux**: an install only takes its own kind of file, such as a `.deb` for a `.deb` install.

Turn either setting off in **Settings › Updates** on the PC, or **Settings › Features & Data › About** on Android.

### The Google Play and F-Droid builds

The phone app also comes from Google Play and F-Droid ([the three builds](../technical/app-stores.md)).
Neither checks for updates or downloads anything from GitHub: the store updates it.

- **F-Droid** is otherwise the GitHub app, except that its daily count starts **off**.
- **Google Play** says what it shares before Android asks for each permission (texts, calls,
  contacts, photos, notifications, and the list of your apps, which it sends to PCs only once you
  allow it). It doesn't give itself Android 15's access to one-time codes in notifications, doesn't
  write the phone's messages, never starts the camera or microphone for a PC without a tap on the
  phone, and asks on the phone before uninstalling an app or deleting photos a PC asked for.
  **Settings › About** links the privacy policy, nectarlink.org/privacy.

### Network Connections NectarLink Makes

| Connection / Activity | Protocol & Destination | Default State | How to Control or Disable |
| :--- | :--- | :--- | :--- |
| **Paired device discovery & session** | mDNS (`_nectarlink._udp.local`) and direct QUIC + TLS 1.3 UDP on your local LAN | **On** (LAN only) | Unpair devices in **Settings › Devices** or quit NectarLink |
| **USB wired transport (`On USB`)** | QUIC + TLS 1.3 over loopback TCP (`127.0.0.1:5037` ADB host, or the port in `ANDROID_ADB_SERVER_PORT`, to `127.0.0.1:53319` on device) | **On** when USB debugging is active | Unplug the USB cable or turn off USB debugging on the phone |
| **Automatic update check (PC)** | HTTPS `GET` of the channel feed on `raw.githubusercontent.com` (see above); downloads the update from this repository's releases when a newer one exists | **On** on installed copies | Turn off **Settings › Updates › Check for updates** |
| **Automatic / manual update check (Android)** | The same feed over HTTPS (see above); downloads the `.apk` from this repository's releases when a newer one exists | **On** in release builds | Turn off **Settings › Features & Data › About › Check for updates** |
| **Daily count** | Once a day, an HTTPS `POST` to NectarLink's report service ([`tools/report-worker`](../../tools/report-worker/README.md)) of the app's version and channel, the platform and OS version, the phone's maker and model, and how many times each feature worked or failed the day before (counts and outcome codes only). No ID, no names, nothing you typed or shared. The service adds it to daily totals and throws the report away; it keeps no address | **On** | Turn off **Settings › Storage and privacy › Send an anonymous daily count** (PC) or **Settings › Features & Data › About › Send an anonymous daily count** (Android). Packagers can turn it off for everyone on a PC with the environment variable `NECTARLINK_NO_DAILY_COUNT=1` |
| **Report a problem › Send** | HTTPS `POST` of the report you read on screen, and nothing else, to NectarLink's report service (a Cloudflare Worker, [`tools/report-worker`](../../tools/report-worker/README.md)), which files it as a public issue in this repository. The service keeps no address or account: reports per sender per day are counted by a hash with a salt that's deleted the next day. Afterwards, at most the last 5 reports are followed for 30 days at the update check: a queued one asks the service which issue it became, and a filed one reads its issue's public comments from GitHub's API to tell you about answers. Each report carries the hash of a random key that stays on the device, so you can reply from **Your reports** without a GitHub account; the service checks the key and posts your reply on the issue, where it's public like the report | Only when you click **Send** | Use **Open on GitHub** instead, or don't send |
| **Your reports › Send** (a reply) | HTTPS `POST` of your reply text and the report's key to the report service, which posts the text on the report's issue. At most 10 a day per report | Only when you send a reply | Don't reply, or reply on GitHub |
| **Crash card: known crashes** | When the crash card appears after a crash, an HTTPS `GET` of `https://raw.githubusercontent.com/thtbee/nectarlink/main/.github/known-crashes.json`, a short list of crashes that newer versions fix. Nothing about the crash or the device is sent: the comparison happens on the device. If a newer version fixes this crash, the card offers **Update** instead of **Send** | Once each time the card appears | Click **Don't ask about crashes** on the card |
| **Crash card › Send** | HTTPS `POST` of a crash report to the report service, as for **Report a problem**: where in NectarLink's code it crashed, the app and OS versions of this device and of the paired devices it knows, its checks and feature health. Never the activity log. It's filed as a public issue labelled `crash`, or counted on the open issue for the same crash, and followed like any report. **Look first** opens it in the report form so you can read it before sending | Only when you click **Send** on the card | Click **Not now** or **Don't ask about crashes** |
| **Install on a phone (PC)** | While **Settings › Install on a phone** is open, the update feed (see above), to show which phone app it would install. **Download from Google** fetches `https://dl.google.com/android/repository/repository2-3.xml`, then Google's platform-tools archive from `https://dl.google.com/android/repository/`, checked against the SHA-1 Google lists. **Install** or **Update** downloads the phone app from this repository's releases, checked against its SHA-256 | Only while the page is open, and downloads only when you click | Don't open the page. A PC that already has `adb` never downloads Google's tools |
| **Connect over mobile data** (`away_mode`) | `iroh` DNS/Pkarr lookup and end-to-end TLS 1.3 encrypted QUIC relay servers | **Off** on both PC and Android | Toggle **Settings › Connection › Connect over mobile data** (PC) and **Settings › Devices › Connect over mobile data** (Android) |
| **Voice typing** | Android's speech recognizer on your phone, which may send what you say to its provider (usually Google) | Only while you tap or hold **Dictate** | Don't use **Dictate** |
| **LocalSend discovery & transfer** | UDP multicast `224.0.0.167:53317` and HTTPS/HTTP TCP `53317` (local network only) | **Off** on both PC and Android | Toggle **Settings › Files › LocalSend on local network** (PC) or **Settings › Features & Data › LocalSend** (Android) |
| **Discord status (PC)** | The Discord app's local pipe on this PC (`\\.\pipe\discord-ipc-0` to `9` on Windows, a `discord-ipc-0` to `9` socket in the runtime or temporary folder on Linux and macOS). NectarLink connects to nothing else; Discord's own client then shows the title, the artist and the time of what's playing to people who can see your status | **Off** | Turn off **Settings › Sound and media › Show what's playing in Discord** |
| **Local automation API (PC)** | Loopback HTTP on `127.0.0.1:53320` (never bound to LAN interfaces) | **Off** | Toggle **Settings › Connection › Local automation API** |
| **Bluetooth beacon (PC)** | A Bluetooth LE broadcast (company ID `0xFFFF`) of `NCTR\x02` and an 8-byte tag. The tag is a keyed BLAKE3 hash of the current 15-minute window, keyed by a random secret the PC gives only to its paired phones, so it changes every 15 minutes and says nothing about the PC to anyone else. Removing a phone makes a new secret. | **On** only while a paired phone has **Wake when PC is nearby** set up or is setting it up, or a phone on 0.1.5 or older is paired (it may still rely on the beacon; this lasts one release), or a phone connected on the same network judges whether it's near by it (a **When you're away** limit with **In the same room** or **At the desk**, or a **When phone moves away** rule on the PC). A Mac sends the tag as a service UUID made the same way, since macOS doesn't allow manufacturer data | Turn off **Wake when PC is nearby** and the **When you're away** limits on the phone, or Bluetooth on the PC |

## 5. Per-Device Feature Toggles and Explicit Consent Prompts

Pairing a device does not give it unrestricted access to everything. You control individual per-device feature switches, each in its feature's section of **Settings** (see [Settings Reference](settings.md#pc-app-settings)), and sensitive capabilities require explicit user consent:

| Capability | Default State | Consent and Visibility Controls |
| :--- | :--- | :--- |
| **Reverse Mirroring** (`Share PC screen to phone`) | **Off** | Prompts on the PC screen (**Not now**, **Allow**, **Allow for this device**) when requested from a phone; shows a persistent **Sharing this PC's screen with `<Phone>`** top banner with a one-click **Stop sharing** button while active. |
| **Remote Input to PC** (`Remote mouse, keyboard & Deck`) | **Off** | Prompts on the PC the first time a paired phone asks to move the cursor or send keys. |
| **Deck Shell Commands** (`Run Deck shell commands`) | **Off** | Separate per-phone toggle that must be manually enabled in PC Settings before any `Deck` command tile can run. |
| **File Explorer Storage** (`Show the phone in File Explorer`) | **Off** on both PC and phone | Must be turned on per device, with an explicit prompt on the phone and support for sharing only specific folders (**Selected folders only**). |
| **Phone Screen Mirroring** (`Screen mirroring`) | **On** | Android prompts before sharing at `Standard`/`Assist`, and shows a persistent notification with a **Stop** button (or **Close all** for `app window` sessions) on the phone while active. |
| **Deleting Photos from the PC** | **On** with `photos` | Needs **All files access** on the phone. A PC you've paired can move photos to the phone's trash without a prompt on the phone, and they stay restorable there. Turn off `photos` for that PC to prevent it. |
| **Phone's Wallpaper on Home** | **Off** (the PC shows the theme's look) | Only after you choose **Phone's wallpaper** in the PC's **Settings › Appearance › Phone picture**. Goes with `photos`: with Photos off for a PC on the phone, or for the phone on the PC, no wallpaper is sent and the PC deletes the one it kept. |
| **Phone as Webcam, Phone as Microphone & Continuity Camera** | **On** | Starting them from the PC posts a notification on the phone requiring a physical tap on the phone before the camera opens, plus a persistent **Stop** notification and Android's green camera dot. The one exception is a PC you chose for **Start the camera and microphone without asking** on the phone (`Elevated`, off by default): its webcam and microphone requests start right away. |
| **Type on Phone from PC** | Requires `Assist` or `Elevated` | Shows a persistent **Typing from `<PC>`** banner on the phone with a one-tap **Stop typing** button. |
| **Opening Links** (`Open links from this phone`) | **On** | Each side has its own switch per device: **Open links from this phone** on the PC and **Open its links here** on the phone, and **Open links from this PC** for another paired PC. With it off, a link from that device doesn't open and the sender is told why. |
| **Sharing to the PC from Another App** | Files go at once; text and links ask | Any app on the phone can open NectarLink's share screen, not only the share sheet. Files you share go straight to the PC. A shared link, map location or text shows what it is and which PC it goes to, and goes only after you tap **Open** or **Send**. |
| **Documents Handed Off to the Phone** | **Off** | A photo or document the PC hands off opens by itself on the phone only with **Open files shared from the PC** on (Android) or **Open files shared from the phone** on (PC). Otherwise it's saved and its notification offers **Open**. |
| **LocalSend** (`LocalSend on local network`) | **Off** | Every incoming file offer from a nearby LocalSend device requires explicit user approval (**Accept** / **Decline**) before any bytes are written. |
| **Forward PC Notifications / Stream PC Audio / Share PC Folders** | **Off** | All three PC-to-phone sharing features are off by default and can only be enabled locally on the PC. |

## 6. How the `Elevated` Shell Helper Is Secured

If you choose to enable the `Elevated` power level on Android, NectarLink starts its companion helper (`app.nectarlink.android.elevated.InputServer` via `app_process`) running as Android's `shell` user (`UID 2000`) through Wireless Debugging or USB `adb`.

To ensure no other app on your phone can abuse this helper:

1. **Loopback Binding and 192-Bit Per-Session Token Authentication**: Because Android SELinux blocks regular apps from connecting to `shell`-owned Unix domain sockets, `InputServer` binds exclusively to a loopback TCP socket (`127.0.0.1:<ephemeral_port>`) and requires a 24-byte (48-hex-character) `SecureRandom` secret token on the first line of every connection. The token is generated fresh by the NectarLink app when launching the helper and verified in constant time (`MessageDigest.isEqual`); any unauthenticated connection is closed immediately before reading a command.
2. **Fixed Commands and a Strict Allowlist**: Commands sent over the socket are fixed verbs dispatched directly to Android APIs (`IInputManager`, `IClipboard`, `/dev/uhid` and others). The one that runs a shell command, `C`, only accepts an explicit list: expanding the notification shade, Wi-Fi, Bluetooth, hotspot, brightness `0..255`, and the grants NectarLink needs for itself. Arbitrary shell commands are rejected.

## 7. Local Data Storage, Encryption, and Retention

All cached data stays inside your local profile directory (`%LOCALAPPDATA%\Nectarlink` on Windows, `~/.local/share/Nectarlink` on Linux and the app's private data folder on Android):

| Data Store | How It Is Stored | Default Retention |
| :--- | :--- | :--- |
| **Clipboard History** | Encrypted at rest in `clipboard_history.enc` (`NLCB\x01` header) and `clipboard_images/<id>.enc` (`NLCI\x01` header) directly using the platform `KeyProtector` (**Windows DPAPI** on Windows, **Android Keystore AES-256-GCM** on Android; not sealed on Linux, where only file permissions protect it). Passwords marked sensitive by password managers and one-time verification codes (OTPs) are never saved, and passwords are sent only if you turn on **Sync copied passwords**. | **7 days**, up to 50 items / 128 MB |
| **Notification History (PC)** | Stored locally in `notification-history.json` (and per-app rules in `notification-rules.json`) with cached images in `cache\images\`. One-time verification codes are excluded. Not duplicated on the phone. | **1 day** by default, or 3 days, 1 week or 30 days as chosen; up to 300 items a day, at most 3,000 |
| **Cross-Device `Timeline`** | Stored locally in `nectarlink.db`. Clipboard items in `Timeline` reference `clipboard_history.enc` by ID so clip text is never stored in plain text in SQLite. | **90 days** (configurable to `30d`, `90d`, `1y`, or up to `5,000` items) |
| **Cached Messages (PC)** | Cached in `nectarlink.db` and `cache\images\` for fast inbox loading. Temporary MMS staging files on Android are deleted within 5 minutes. | **90 days** on PC |
| **Photo Thumbnails (PC)** | Cached in `cache\photos-thumbs\`. Full-resolution photos are only fetched on demand. Temporary Continuity Camera captures on Android are deleted within 24 hours. Turn on **Settings › Storage and privacy › Clear photo thumbnails when disconnected** to remove cached thumbnails as soon as a phone disconnects and on startup before any phone connects. | **30 days** on PC, or **until disconnect** if enabled |
| **Offline `Waiting to send` Queue** | Stored in `nectarlink.db` (`send_queue` table). Copied text and images, links and task alerts are sealed with the platform `KeyProtector`, like clipboard history (not on Linux, which has none yet). File names are stored as they are, and files are referenced by path rather than duplicated. | Camera requests: **2m**; Links/Clips/Alerts: **24h**, then removed; Files: **7d**. Clearing clipboard history removes waiting clips. **Clear everything...** also removes waiting links and alerts, and leaves files you chose to send. |
| **OBS Studio Password (PC)** | Saved in `desktop-settings.json` only after you enter it in **Settings › Control › OBS Studio**, encrypted with **Windows DPAPI** for your Windows account (on Linux, protected by file permissions only). Used only to sign in to OBS's WebSocket server on this PC (`127.0.0.1`). | Until you remove it |
| **Activity Log** | On the PC, `logs\nectarlink.log` and `nectarlink.1.log`, at most 1 MB each; on the phone, the same two files of at most 256 KB in its private `diag/logs` folder. It never leaves the device unless you send it. Written private by design: only fields known to hold codes, counts and short device IDs are written, others show as `<hidden>`; your folders appear as `<home>`, `<data>` and so on; network addresses appear only as their kind (`lan-v4:53319`, `public-v4`). | The newest 2 MB (512 KB on the phone) |
| **Crash Records** | `diag\crashes\` (on the phone, its private `diag/crashes`), one small file per crash: where in NectarLink's code it happened, the fixed part of the error message (never the values in it), the version and the time. After a crash Rust didn't see, what Windows recorded for it (the module, the offset into it and the exception code) and what NectarLink noted as it crashed: the thread's name, where in each module the last 16 calls were (module names and offsets, never memory contents or addresses), and for a bad memory access whether it read, wrote or ran code and in which module, or how far past a null pointer. That note is `diag\native-crash.txt` until the next start turns it into a record. On the phone, a Java or Kotlin crash keeps only the exception's kind, where in NectarLink's code it happened and the top frames of what caused it, with line numbers (names from the code, never values), and the app's version code; when the app ran out of memory, also how much it had and used and how many threads and system connections it held (numbers only); Android's own notes on how the app ended (Android 11+) add native crashes, "not responding", and how often Android ended it in the background. `diag\run.json` notes whether the PC's last run quit normally. Never sent anywhere by itself: after a crash, a card asks whether to send a report (see the network table above). | The newest 5 |
| **Phone Picture (PC)** | With **Settings › Appearance › Phone picture** set to **Phone's wallpaper**, each phone's wallpaper as a small JPEG (360 by 780 pixels at most) in `cache\wallpapers\`. The phone sends it only to a paired PC that asks, over the encrypted connection, and only while **Photos** is on for that PC. A custom picture is a copy in `phone-picture\`. | A phone's wallpaper: until it's unpaired, **Photos** for it is turned off, or another choice is made. The custom picture: until another is picked |
| **Media Artwork Lookup** | Extracted from the local media session (Windows GSMTC, Linux MPRIS or Android `MediaSession`) and cached locally on disk. | Local session cache |

You can clear any individual store or click **Clear everything...** at any time in **Settings › Storage and privacy** on the PC or **Settings › Features & Data › Data & storage** on Android.

## 8. What "Away from the PC" Protects Against

A phone can hold its notifications, refuse mirroring and control, and pause clipboard sync while it's away from a PC (see [Notifications](notifications.md#holding-notifications-while-youre-away-from-the-pc)). The phone does the measuring and the refusing; the PC only broadcasts its signal and shows what the phone says. Signal readings stay on the phone, and the phone broadcasts nothing.

It protects against casual access: someone at a PC you walked away from doesn't see your notifications or open your phone's screen. It doesn't protect against a targeted attacker with radio equipment. A live Bluetooth relay next to your phone makes it think it's near the PC, and nothing at the Bluetooth level can tell, because desktop PCs can't measure distance precisely. Bluetooth signal strength also varies with pockets, walls and bodies, so the limits wait 30 seconds before counting you as away. Phone unlock keeps its own biometric check either way.

## 9. Keeping NectarLink Out of Screen Shares

On Windows 10 version 2004 and newer, **Settings › Storage and privacy › Hide from screen sharing** (off by default) keeps NectarLink's windows, mirrored phone screens, app windows and pop-ups out of screen shares, recordings and screenshots, while you still see them on your monitor. Zoom, Teams, Meet, Discord and OBS then show nothing where those windows are. It covers sharing the PC's screen with your phone too: NectarLink's own windows stay dark there.
