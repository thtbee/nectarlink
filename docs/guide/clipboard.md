# Clipboard

NectarLink shares your clipboard between your PC and your Android phone. Copy plain text, rich HTML text, an image, or a file on one device and paste it on the other, with smart action chips for links and addresses, an optional encrypted 50-item clipboard history, and automatic filtering for passwords and one-time verification codes.

<p align="center">
  <img src="images/clipboard-autopaste.png" alt="Clipboard sync and smart context chips in NectarLink" width="760">
</p>

## What You Need

| Requirement | Details |
| :--- | :--- |
| **Android Permissions** | No special permission is needed for PC-to-phone clipboard sync or manual phone-to-PC sending. |
| **Android Power Level** | `Standard` for automatic PC-to-phone sync and one-tap phone-to-PC sending (via Quick Settings tile, share sheet, widget, or app button). `Elevated` enables **automatic background phone-to-PC clipboard sync** whenever you copy text or an image in any Android app. |
| **Per-Device Toggle** | **Clipboard** (enabled by default in **Settings › Clipboard** on the PC). |
| **Network** | Local network, USB cable, or **Connect over mobile data**. If the target device is offline, your latest clipboard send waits in the pending queue (replacing any older queued clip for that device) and arrives automatically on reconnect. On the PC, waiting sends show as a count badge on the top-right sync icon; click it to see queued items per device or cancel them, and choose how long clips wait under **Settings › Clipboard › Keep trying to send to offline devices for** (**Never**, **1 hour**, **1 day**, **1 week**, or **Until sent**; default **1 day**). Expired clips are dropped automatically. On the phone, a waiting clip shows in a small notice just above the bottom bar, so nothing on Home moves. If it doesn't get through, the phone tries once more while the PC is connected, as long as the clip is under 5 minutes old and you haven't copied anything newer to that PC since; otherwise it's dropped. A clip that still fails shows **Resend** and **Dismiss**. |

## Step-by-Step Use

### Copying on Your PC to Paste on Your Phone

1. On your PC, copy any plain text, formatted HTML text, or image (`Ctrl+C`, right-click **Copy**, or `Win+Shift+S` screen snip; `Cmd+C` or `Ctrl+Shift+Cmd+4` on a Mac).
2. With **Sync clipboard** turned on in **Settings › Clipboard** (the default), NectarLink sends the copied content to your connected phone, and to other PCs paired with this one, automatically in the background.
3. On your phone, tap **Paste** in any text field or image editor.
4. For copied images, Android shows a silent notification with a **Save** button to keep a copy in `Pictures/Nectarlink` (so you can attach or share it in apps that do not support pasting images), or you can turn on **Save copied images automatically** in **Settings › Clipboard**.
5. You can also send your current PC clipboard manually at any time by clicking **Send clipboard** on the PC Home screen or running **Send clipboard to phone** in the `Command Palette` (`Ctrl+Alt+Space`).

On a Mac, a copied picture goes as a PNG. When there's text with it, as with a table or a part of a web page, the text goes instead. A copied file's icon isn't sent, nor anything an app marks as private or temporary.

### Copying on Your Phone to Paste on Your PC

Android 10 and newer block background apps from reading the system clipboard unless they run with shell privileges. NectarLink gives you two ways to send your phone's clipboard to your PC:

- **Automatic in the background (with `Elevated`)**: Once you enable `Elevated` (via Wireless Debugging in **Settings › Power and permissions** or **Settings › Clipboard › Background sync**), NectarLink's local shell helper listens for clipboard changes and sends copied text and images to your PC automatically as soon as you tap **Copy** in any app. Copied images up to 20 MB sync automatically (converted to PNG if needed); larger images are skipped with a notice, and screenshots already sent by **Copy screenshots to PC** aren't sent twice. When NectarLink starts or the helper connects with clipboard sharing on, it also reads the current clip once through the helper and sends it if it's newer than what was last synced, so text copied before opening the app still comes through (including on phones such as HyperOS that hide earlier clips from apps). Manual **Send clipboard** also falls back to the helper when the phone hides the current clip from the app.
  Away from Wi-Fi, Android stops `Elevated` unless **Keep Elevated on without Wi-Fi** is on in **Settings › Power and permissions** ([more](troubleshooting.md#elevated-stops-when-the-wi-fi-drops)).
- **One-tap manual send (at `Standard` or `Assist`)**: Without `Elevated`, you can send what you copied on your phone using any of these quick surfaces:
  1. **Quick Settings tile**: Pull down your phone's notification shade and tap the **Send clipboard** tile. Android doesn't add it by itself, so add it once: swipe down twice from the top of the screen, tap **Edit** (a pencil on many phones) and drag **Send clipboard** to your active tiles. On Android 10 and newer it reads **Not connected** under its name while no PC is, and long-pressing it opens NectarLink.
  2. **Android share sheet**: Select text or an image in any app, tap **Share**, and choose **Send to PC** (or tap your PC's Direct Share icon).
  3. **Home screen widget**: Tap **Send clipboard** on the NectarLink **Quick actions** widget on your Android home screen.
  4. **Inside the NectarLink app**: Tap **Send clipboard** on the Android Home screen (or in the persistent connection notification).
  5. **Text selection menu**: Select text in any app and tap **Send to PC** in the menu that pops up over it (on some phones it's under **⋮** or **More**). NectarLink asks once, as it does for shared text, then the text goes to your connected PCs' clipboards without copying it first, and you stay in the app. A link is offered to open on your PC instead. If none is connected, it waits and goes when your PC connects.

### Copying and Pasting Files (`Ctrl+C` / `Ctrl+V`)

NectarLink bridges Windows file clipboard drops (`CF_HDROP`) with file transfers:

- **PC to phone**: If you copy one or more files in Windows File Explorer (`Ctrl+C`) and click **Send clipboard** in NectarLink, those files are transferred straight to your phone.
- **Phone to PC**: When **Copy received files** is enabled in **Settings › Files** (the default), small files and photos you send from your phone to your PC are saved to the folder chosen in **Settings › Files › Save received files in** (`Downloads\Nectarlink` by default) and automatically placed onto your Windows clipboard as file drops so you can press `Ctrl+V` straight into an email, chat window, document, or folder.

### Smart Context Chips

When a text clip arrives from a paired device and matches a recognizable pattern, NectarLink displays a context chip on the confirmation banner so you can act on it with one click or tap:

| Detected Content | Context Chip Action |
| :--- | :--- |
| **Web URL (`https://...`)** | **Open**: Opens the link in your default web browser. |
| **Street Address or Coordinates** | **Open in Maps**: Opens the address in your default maps app. |
| **Phone Number** | **Call**: Opens the number in the NectarLink dialer (on PC) or phone dialer (on Android). |
| **Parcel Tracking Number** (UPS, FedEx, USPS, DHL) | **Track**: Opens the carrier tracking page for that package. |
| **Email Address** | **Email**: Starts a new email to that address in your default mail client. |

You can turn these suggestions off at any time in **Settings › Clipboard › Suggest clipboard actions** on the PC or **Settings › Clipboard › Suggest actions for copied text** on Android.

### Using Clipboard History

Desktop and Android keep optional encrypted local **Clipboard history** for text and image clips shared between your devices: the 50 most recent, plus any you pin.

If the app can't read the saved history, it leaves the file and pins alone and tries again the next time you use history. It doesn't record new clips until it can read your settings and saved clips.

1. Open **Clipboard history** from the Home screen (or `Timeline` / `Shelf` on PC).
2. Search clips by text, filter by source device, click **Copy** to place any earlier clip back on your active clipboard (or double-click an item in the `Shelf` to paste it straight into the active window and restore your previous text clipboard; falls back to copying only on Wayland or on macOS without the [mouse and keyboard permission](input-and-control.md#allow-it-on-a-mac)), or click **Pin** so an important snippet is never pushed out when new clips arrive. On the phone, tap a clip to copy it again. The rest is in its **⋮**: pin, delete, and **Save** for a picture, which puts a copy in `Pictures/Nectarlink`. Text that looks like a password or a code is hidden until you tap it.
3. Click **Delete** on an individual item or **Clear history** (on the phone in the page's **⋮**, and it asks first) to wipe all stored clips.
4. On the PC, the `Shelf` (`Ctrl+Alt+S`) shows the same history: click a clip that's cut short to read all of it in place, drag pinned clips into the order you want, edit a text clip, or use **Clear history** to remove unpinned clips from a time range. **Clear all history** asks before deleting saved clips, including pins. See [Desktop surfaces](desktop-surfaces.md).

## What the Options Do

### On Windows

- **Sync clipboard** (`Settings › Clipboard`, default: **On**): Automatically sends text and images copied on the PC to connected phones and paired PCs.
- **Keep trying to send to offline devices for** (`Settings › Clipboard`, default: **1 day**): How long clipboard items wait for an offline device before they are dropped (**Never**, **1 hour**, **1 day**, **1 week**, or **Until sent**). Changing it to a shorter time or **Never** drops clips that have already expired.
- **Copy one-time codes** (`Settings › Clipboard`, default: **Off**): Automatically copies verification codes detected in phone notifications and SMS messages to the PC clipboard.
- **Clear copied codes** (`Settings › Clipboard`, default: **On**): Removes an automatically copied code from the clipboard after 45 seconds, but only if nothing was copied since, not even the same code again. On Linux this needs a Wayland desktop that lets apps use the clipboard in the background, such as KDE Plasma or Sway; elsewhere the code stays.
- **Copy received files** (`Settings › Files`, default: **On**): Places newly received files onto the Windows file clipboard (`CF_HDROP`) so they are ready to paste with `Ctrl+V`.
- **Suggest clipboard actions** (`Settings › Clipboard`, default: **On**): Shows context chips (**Open**, **Open in Maps**, **Call**, **Track**, **Email**) when matching text arrives.
- **Incognito mode** (the Shelf's header or `Settings › Clipboard`, default: **Off**): Stops this PC saving new clips to its history, and to `Timeline`, even a clip that waited in the queue and goes after incognito ends. Clipboard sync carries on, and the Shelf shows a line while it's on. It's for this PC: your phone keeps its own history of the clips it gets.
  - Turning it on from the Shelf asks for how long: **For 15 minutes**, **For 1 hour**, or **Until I turn it off**. With a time, the Shelf's line and the switch in Settings say how many minutes are left, and incognito ends by itself when the time is up, even if NectarLink was closed or the PC restarted meanwhile. You can still turn it off sooner. The switch in Settings turns it on until you turn it off.
- **Move a copied item to the top** (`Settings › Clipboard`, default: **On**): When you copy something that is already in your clipboard history, moves that entry to the top of your recent clips and updates its time instead of leaving it where it was. Turn it off to keep items in their original spot. Pinned clips always stay in their pinned order.
- **Maximum saved clips** and **Keep clipboard history for** (`Settings › Clipboard`, default: **50** and **1 week**): How many recent clips the PC keeps (pinned clips don't count) and how long an unpinned clip stays, from an hour to forever. When a tighter limit would delete saved clips, the app asks first and says how many.
- **Apps kept out of clipboard history** (`Settings › Clipboard`, default: empty): Lets you list Windows apps whose copies stay out of clipboard history. Each listed app can be set to **Excluded** (never saved to clipboard history and never sent to other devices) or **History only** (never saved to clipboard history on either device, while the latest copy still syncs). A newly added app starts as **Excluded**. Pick from apps currently running with windows or browse for a `.exe` file. Windows only, because Linux, macOS, and Android 10+ do not reliably report which app made a copy.
- **Make copied photos smaller for apps that only take PNG** (`Settings › Clipboard`, Linux only, default: **Off**): When copying a photo on Linux, NectarLink offers the original JPEG first and a PNG alongside it. Turning this on shrinks only the `image/png` copy to at most 2048 px on its longest side so apps that only request PNG (including some XWayland apps) don't stall on huge uncompressed PNG transfers. Apps that take JPEG still get the original photo.
- **Clipboard history** (`Settings › Storage and privacy`, default: **On**): Stores synced clips (50 recent clips for 7 days by default, and up to 128 MB of images) in an encrypted local file, with a one-click **Clear** button.

### On Android

- **Background sync** (`Settings › Clipboard`): Guides you through enabling Wireless Debugging (`Elevated`) so phone-to-PC clipboard sync runs automatically in the background.
- **Save copied images automatically** (`Settings › Clipboard`, default: **Off**): Saves images copied from paired devices to `Pictures/Nectarlink` automatically (no storage permission needed on Android 10 and newer), so they appear in Photos and any app's photo picker. When off, you can still save any image from its notification, **Clipboard history**, or `Timeline`.
- **Suggest actions for copied text** (`Settings › Clipboard`, default: **On**): Shows context chips when text arrives from your PC.
- **Clipboard history** (`Settings › Storage and privacy`, default: **On**): Toggles the encrypted 50-item local history on your phone and lets you clear it.
- **Clipboard sync only while I'm near** (`Settings › <PC> › When you're away`, default: **Off**): Automatic clipboard sync with that PC pauses both ways while the phone is away from it. Sending a copy yourself still works.

## Data and Privacy

- **Automatic exclusion of passwords and one-time codes**:
  - Any clipboard item marked private or sensitive by a password manager (`ExcludeClipboardContentFromMonitorProcessing` / `CloudClipboard` format flags on Windows, or `ClipDescription.EXTRA_IS_SENSITIVE` on Android 13+) is ignored by default: it isn't sent, and it's **never** saved in clipboard history. Turn on **Sync copied passwords** (off by default) to send it anyway; it then leaves the other device's clipboard after a minute, on a phone where Android allows it, and still isn't kept in history. Without `Elevated`, Android lets NectarLink check the phone's clipboard only while it's in front; otherwise the password stays there until something else is copied.
  - On Windows, any app you add to **Apps kept out of clipboard history** (`Settings › Clipboard`) is matched by the clipboard owner's executable file name (case-insensitive). Apps set to **Excluded** are never saved to clipboard history and never sent to your other devices. Apps set to **History only** stay out of clipboard history on both the PC and the receiving device while still syncing the latest copy. Content marked private by a password manager or Windows is handled as private even when it comes from a **History only** app: never saved to history, and sent only with **Sync copied passwords** on. An **Excluded** app's copies are never sent, private or not. Apps that don't set a clipboard owner window cannot be identified and are not excluded.
  - One-time verification codes (OTPs) are never written to clipboard history or `Timeline`, and an OTP auto-copied on your PC is never echoed back to your phone.
- **At-rest encryption**: When **Clipboard history** is enabled, your saved clips (`clipboard_history.enc` with `NLCB\x01` header) and clipboard images (`clipboard_images/<id>.enc` with `NLCI\x01` header) are encrypted at rest with a random AES-256-GCM key, kept in `clipboard_history.key` and itself sealed by the platform `KeyProtector`: **Windows DPAPI** (`CryptProtectData`, tied to your Windows user account) on the PC and the **Android Keystore** (`AES-256-GCM`, which may be hardware-backed) on Android.
- **Retention**: Unpinned clipboard history entries expire automatically after **7 days** by default; on the PC, `Settings › Clipboard` changes how long. Expired clips leave `Timeline` too. In `Timeline`, clipboard entries reference the encrypted history item by ID so clip content is never stored in plain text inside SQLite.

## Limits

- **Android Background Clipboard Restriction without `Elevated`**: On Android 10 and newer, only the foreground app or the active input method (keyboard) can read the system clipboard. Unless `Elevated` is active, phone-to-PC clipboard sharing requires tapping the Quick Settings tile, share sheet, widget, or in-app button.
- **Clip Size Caps**: Individual text clips are capped at 512 KiB on the wire and clipboard images are capped at 32 MiB (`clip::MAX_IMAGE_BYTES`) during live sync (20 MiB for automatic phone-to-PC background image sync, with a notice when an image is larger, and 16 MiB per image in local history) so an accidental huge copy never stalls your connection. For larger images or files, use [Files and Transfers](files-and-transfers.md).
