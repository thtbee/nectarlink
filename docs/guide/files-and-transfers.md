# Files and Transfers

NectarLink transfers files and folders between your phone and PC at full local Wi-Fi or USB speed. Every file you send from one device to another can be paused and resumed, goes on after a dropped connection, is checked with BLAKE3 when it arrives, and waits in a queue while the other device is asleep or out of reach. Files you fetch from the other device (in the Files view, a synced folder, or when you browse the PC from the phone) have to start over when the connection drops. You can also mount your phone's storage directly inside Windows File Explorer, browse your PC's folders from your phone, set up automatic folder sync, and share files with nearby LocalSend devices.

<p align="center">
  <img src="images/files-localsend.png" alt="File transfers and LocalSend in NectarLink for Windows" width="760">
</p>

## What You Need

| Feature | Requirements |
| :--- | :--- |
| **Send files and folders (both ways)** | `Standard` power level. **Files** toggle enabled in PC **Settings › Files** (on by default). No special Android permission is required to send files you pick or share, or to save incoming files into `Download/Nectarlink`. |
| **The phone's files in NectarLink (Files view)** | Per-PC **Browse this phone's storage** toggle turned on in Android **Settings › <PC>** (off by default), and **All files access** or **Selected folders only** in Android **Settings › Files and photos**. The Files view uses the same switches as File Explorer and shows which one is missing. |
| **Phone storage in Windows File Explorer** | Windows 11 (Cloud Files API). Per-PC **Browse this phone's storage** toggle turned on in Android **Settings › <PC>** (off by default) and **Show the phone in File Explorer** (`storage`) toggle turned on in PC **Settings › Files** (off by default). On Android, grant either **All files access** or pick specific folders under **Selected folders only**. |
| **Browse PC files from phone ("Your PC in your pocket")** | **Your PC in your pocket** turned on in PC **Settings › Files** (off by default) and **See this PC's folders** (`pc_folders`, off by default) turned on for that phone there. If connected over **Connect over mobile data** (relay), **Remote PC file access** (`remote_files`, off by default) must also be enabled for that phone. |
| **Synced folders (One-way or Two-way)** | Same storage access on the phone (`All files access` or selected folders) plus a configured folder sync rule in PC **Settings › Files › Synced folders**. |
| **LocalSend compatibility** | **LocalSend on local network** turned on in PC **Settings › Files** or Android **Settings › Files and photos › LocalSend** (off by default). Requires both devices to be on the same Wi-Fi LAN. |
| **Share by QR code** | The PC app on Windows, Linux or macOS. The other device needs only a browser and the same network as the PC. Nothing to turn on, and no pairing. |

## Step-by-Step Use

### Sending Files and Folders from PC to Phone

You can send files or entire folders from your PC using any of these entry points:

1. **Drag and drop**: Drag files or folders onto the NectarLink main window, onto the slide-out `Shelf` edge panel (`Ctrl+Alt+S`), or onto an open `mirror` window.
2. **Screen-edge drop** (Windows): Turn on **Screen-edge file drop** in **Settings › Files** (off by default) and pick the left or right **Drop edge**. Then drag files or folders from any window to that edge of the screen: a small pill slides out saying **Drop to send to *your phone***. Drop them on it to send them, or hold `Shift` as you drop to send them and open them on the phone. It only works while a phone is connected, and it doesn't come out over a fullscreen app or game. Files dragged out of a mirror window, including the ones the phone just shared, aren't sent back. When a phone is set beside the PC on the same side (Settings › Control), files dropped at that edge go to it for its Share sheet instead (see [Your PC's mouse on the phone](input-and-control.md#your-pcs-mouse-on-the-phone-over-the-screen-edge-windows)).
3. **Home screen button**: Click **Send files** on the PC Home screen and pick files or folders.
4. **File Explorer `Send to` menu**: Right-click any file or folder in Windows File Explorer, choose **Send to**, and click your phone's name (or another paired PC's).
   Where NectarLink's package is registered (see [Limits](#limits) below), the menu's first level also has **Send to *your phone* with NectarLink**, or **Send with NectarLink** and a list of your phones when you have more than one, so on Windows 11 it's there without **Show more options**.
   For large selections this menu passes the paths in a temporary file. Windows removes it when Explorer and the app close their copies of the file.
   On Linux, right-click files or folders and choose **Send to *your phone* (NectarLink)**: under **Scripts** in GNOME Files, and in the menu itself in Dolphin, Nemo, Thunar and Caja (Caja needs the `caja-actions` package).
5. **Command Palette or CLI**: Press `Ctrl+Alt+Space` and choose **Hand off document to phone** to open one there right away, or run `nectarlink send <path>` in a terminal.

Received files on your phone are saved to `Download/Nectarlink` (preserving subfolder structure when you send a folder).

On Android 8 and 9 that's only so once NectarLink has the storage permission, which comes with **All files access**. Without it, they go to NectarLink's own folder, `Android/data/app.nectarlink/files/Download/Nectarlink`, and **Android deletes that folder when you uninstall NectarLink**. To keep them, pick a folder under **Save received files in**, which needs no permission, or copy them somewhere else first. Files already there stay there.

To save them somewhere else, tap **Save received files in** in Android **Settings › Files and photos** and pick a folder with Android's own picker, on the phone or on an SD card. The change counts from the next transfer on: one that's running finishes where it started, and files you already have stay where they are. **Reset** under it goes back to `Download/Nectarlink`. Android 11 and later don't let you pick the whole phone storage, the `Download` folder itself or `Android/data`; a folder inside `Download` or `Documents` works. On an SD card, in most other folders and on Android 10 and earlier, files are received inside NectarLink first and then copied there, so for a moment they need room on the phone too.

When the folder can't be used, because the card is out, full, or the folder is gone, files go to `Download/Nectarlink` instead. The first notification after that says so, and so does the setting for as long as the folder can't be reached.

The phone's notification for them has **Show in folder**, and tapping it after a folder came opens that folder. To have that open in your own file manager, pick it in Android **Settings › Files and photos › Show received files in**: the list has the apps on the phone that can show a folder. NectarLink remembers the app and opens `Download/Nectarlink`, the folder you picked for received files, or the folder you sent, in it. **Show in folder** on a received file in the Timeline uses it too. Until you pick one, or if that app is uninstalled, it's Android's Downloads list, or for files saved in a folder you picked, the phone's own file manager.

### Sending Files and Folders from Phone to PC

1. **From any Android app**: Tap **Share**, then tap your PC's Direct Share target at the top of the Android share sheet (or tap **NectarLink**). The transfer starts right away; with more than one PC connected, you pick one first. Its progress shows in a notification with a **Cancel** button, followed by a **Sent to** confirmation.

   The share sheet's short row lists the apps you share to most, so NectarLink may not be in it the first time. Tap **More** (**Apps** on Samsung phones) and pick **NectarLink**. After that, Android usually shows it in the row.

   ![NectarLink in the share sheet's full list of apps](images/android-share-more.png)

   ![NectarLink in the share sheet's short row after the first share](images/android-share-row.png)
2. **From the NectarLink app**: Open NectarLink on your phone and on Home tap **Send files** or **Send a folder** under **Send**.
3. **By dragging, in split screen or a floating window**: Drag text, a link, a picture or files from another app onto NectarLink's Home or a device's chat. A highlight shows where they'll go, and once you let go they're sent the way a share is: files start right away (you pick the PC when more than one is connected), and text or a link asks first. Dropped on a chat, they go to that device.
4. **Out of a mirror window**: Click **Drag files to your PC** in a mirroring or app window's toolbar and drag a file from the phone's latest photos, its `Download` folder, or what it just shared, straight onto your desktop, a folder or an app. A file that isn't on the PC yet comes over first, with its progress on the tile. See [Dragging Files from the Mirror onto Your PC](mirroring.md#dragging-files-from-the-mirror-onto-your-pc).

Received files on your PC are saved to `Downloads\Nectarlink` unless you choose another folder under **Save received files in** in **Settings › Files** (a file with the same name already there gets a numeric suffix instead of being overwritten). If the folder you chose isn't there or can't take files, say on a drive that's unplugged, files go to `Downloads\Nectarlink` and NectarLink tells you once. A file that's already partly received finishes in the folder it started in. If **Copy received files** is enabled in **Settings › Files**, small received files are also placed on your Windows clipboard so you can paste them anywhere with `Ctrl+V`. Files shared from another app on the phone are only saved.

### Pictures and Videos in the Chat

The chat between two devices shows the files, photos and recordings they sent each other. A picture shows large in the chat, and a tap or click opens it over the chat:

- **On the PC**, the scroll wheel or a double click zooms, dragging moves a zoomed picture, the arrow keys go to the chat's other pictures, and Esc goes back. **Copy**, **Open in app** and **Save as…** sit at the top. A video shows a play button and plays in your usual video player. Other files open in their own app, as before.
- **On the phone**, pinch or double tap to zoom and swipe to the next or previous picture; **Share** and **Open with** sit at the top. A video plays right in the chat with Android's own controls.

Hover a note on the PC (or right-click it, or press and hold on a touch screen) to copy its text, edit a note this PC sent, or delete that single note after confirming. On the phone, tap a message for the same. A long press there, or right-clicking or hovering a file on the PC, still offers Open, Show in folder or Share, and Remove from chat.

To copy a whole note on the phone, tap the small copy button beside its time. For a part of one, pick **Select text** in its menu; on the PC, select it with the mouse and press `Ctrl+C`. **Copy** in a phone's chat notification, or **Copy text** in the PC's, copies the newest note without opening the chat.

#### While the Other Device Is Away

You can write notes while the other device isn't connected. They show in the chat at once, with a small clock beside the time, and go out in the order you wrote them when it connects, also after a restart of either app. Until then you can still change or delete them. A note that hasn't gone out is never deleted by **Delete chat notes after**.

Files, photos and recordings that wait show in the chat too, where you added them, each with **Cancel**. Several sent together are listed, three at first, and you can cancel one while the others still go. Once they're on their way, **Cancel** stops them all. One that couldn't be sent says why and offers to try again. They're the same items as in [Waiting to send](#offline-queue-and-the-waiting-to-send-panel).

- If NectarLink on the other device is too old for notes, the ones that waited say **Not sent**. Update it there and pick **Try again** (**Retry** on the phone), or delete them.
- When you remove a device, the notes that waited for it stay in the chat as **Not sent**, and don't go out by themselves if you pair it again. A phone paired again after a reinstall still gets them.

**Clear chat**, in the PC's title bar or a chat's **⋮** on the phone, deletes all of the chat's notes on that device, and the ones that still wait aren't sent. Files stay, and the other device keeps its copy. To let old notes go on their own, pick a period under **Delete chat notes after** in the PC's **Settings › Storage and privacy**. Clearing the Timeline leaves chats alone.

### Browsing the Phone's Files in NectarLink

The **Photos** page has a **Files** view of the phone's storage, on Windows, Linux and macOS alike:

1. On your phone, allow **All files access** (or pick folders under **Selected folders only**) in **Settings › Files and photos**, then turn on **Browse this phone's storage** on your PC's page in **Settings › Your devices**. If something is missing, the Files view says what and where.
2. On your PC, click **Photos** in the left navigation bar, then pick **Files** at the top of the left column. NectarLink remembers the view until it quits.
3. **Places** on the left lead to the phone's storage and its usual folders (**Download**, **Documents**, **DCIM**, **Pictures**, **Movies**, **Music**, the ones it has). The path bar at the top shows where you are and goes back up, and so do **Backspace** and `Alt+Up`. When a path is too long for it, the folder you're in stays in view and the folders before it fold into **…**, which lists them. Click the empty part of the path bar, press `Ctrl+L` or choose **Go to path** under **More** to type or paste a path, such as `/DCIM/Camera` (`/sdcard/...` and `/storage/emulated/0/...` work too), then press `Enter`. If the phone has no folder there, the folder shown stays and a note says so. The copy button in the field, and **Copy path** under **More**, copy the path of the folder shown.
4. Each folder lists its folders first, then its files with their size and the date they changed. Photos and videos show small thumbnails in place of their file icons as rows scroll into view over a direct Wi-Fi or USB link (skipped while relayed or away). Click a column head (**Name**, **Modified**, **Size**) or **Sort** to sort; clicking it again turns the order round. **Search this folder** (the magnifier, or `Ctrl+F`) shows only the names with what you type in them. Hidden files and Android's own folders (`Android`, `LOST.DIR`) stay out of sight until you choose **Show hidden files** under **More**.
5. Click a row to pick it, `Ctrl`+click to add or remove one, `Shift`+click to pick a run, `Ctrl+A` for all. With the keyboard, the arrow keys move and pick, `Space` adds or removes, `Enter` opens, `F2` renames and `Delete` deletes. Right-click a row for the same actions.

What you can do with what's picked:

- **Open**: double-click a file (or press `Enter`) to open it in the PC's app for it. NectarLink brings a copy over first, with a progress bar and **Stop**, and marks it as from another device the way a browser marks a download, so Windows checks it and Office opens it in Protected View. The copy is read only, so an app you edit it in offers to save it somewhere else: to change a file on the phone, open it in the phone's folder in File Explorer instead, or save it to the PC and send it back. Documents, pictures, sound, video and plain text open from here. Anything else, such as a file that could run a program (`.exe`, `.msi`, `.bat`, `.ps1`, `.sh` and the like) or an archive, has to be saved to the PC first. A file over 4 GB doesn't open from here either; save it instead. The copies are deleted when NectarLink quits, or the next time it starts.
- **Save to PC** saves files and whole folders to the folder received files go to (`Downloads\Nectarlink` unless you chose another in **Settings › Files**); **Save to folder…**, under **More** (`⋯`), asks where. A name already there gets a number. One Save takes up to 10,000 files, 16 folders deep.
- **Drag to the PC**: drag files and folders from the list to the desktop, a folder in File Explorer (Finder, or your file manager on Linux) or an app that takes files. Dragging a row that's picked takes everything picked; dragging one that isn't takes that row. Once the pointer leaves the list, NectarLink brings them over, with a progress bar and **Stop**, and marks them as from another device as **Save to PC** does (moving a row within the list brings nothing over). If you're still holding the mouse button when they arrive, the drag goes on under the pointer; if you let go, a note says they're ready and the next drag takes them at once. They're copies: the phone keeps its files. One drag takes up to 10,000 files, 16 folders deep. If the PC hasn't room for them and 64 MB to spare, NectarLink says so and brings nothing over. What was brought over is deleted an hour later, or when NectarLink quits. Dropped back on the list, they aren't sent to the phone again.
- **Add files**, or dragging files and folders from the PC onto the list, sends them to the folder shown. A name the folder already has gets a number, so nothing on the phone is replaced.
- **Rename** and **New folder** (under **More**) ask for the name, and say so if the folder already has it.
- **Move to…** moves what's picked to another folder on the phone: open that folder (from **Places**, the path bar, or a typed path), then click **Move here** in the bar that shows, or **Cancel**. A name the folder already has gets a number. The phone does the move itself, so nothing goes through the PC; it can't move between the phone's storage and an SD card. There's no copy on the phone yet: save to the PC and add the files again instead.
- **Delete** asks first, like Delete on the Photos page: its button turns into **Move to the phone's trash?** when everything picked is a photo, video or song, and into **Delete for good?** otherwise. Press it again within 5 seconds to go ahead. Photos, videos and music go to the phone's trash on Android 11 and later with **All files access**. Other files and folders are deleted for good. When the phone has no trash for something you sent there (Android 10 and earlier, or **Selected folders only**), a bar asks whether to **Delete for good** or **Keep** it.

One of Open, Save, a drag to the PC, sending, moving and deleting runs at a time; a bar at the bottom shows how far it got, with **Stop**. What's done before Stop stays done.

When the phone disconnects, the folder stays on screen as it was, with a note, and nothing can be changed until it's back. When something changes in the folder on the phone, the list follows with **All files access**; with **Selected folders only**, click **Refresh**.

### Pausing, Resuming, and Verifying Transfers

- **Manual Pause and Resume**: While a large file is transferring, click **Pause** in the **Transfers** card on either the PC or the phone to pause the stream at the current byte offset, and click **Resume** whenever you are ready to continue.
- **Automatic Resume on Reconnect**: Incoming files are written to a staging `.part` file in a hidden `.nectarlink-incoming` folder inside the destination save folder (falling back to NectarLink's own data folder if the destination isn't writable), so only the destination drive needs free space and the final save is an instant rename. Phones with Android 8 to 10 receive in the app's own storage first and then copy the file, to `Download/Nectarlink` on Android 10 and to the folder [described above](#sending-files-and-folders-from-pc-to-phone) on Android 8 and 9. If your Wi-Fi drops or you unplug a USB cable mid-transfer, NectarLink keeps the partial bytes and automatically resumes from the exact byte offset when the connection returns. Changing **Save received files in** mid-transfer leaves transfers already under way finishing in the folder where they started. A transfer that never continues is removed after 7 days, or sooner when the drive has no room for a new one.
- **BLAKE3 Integrity Check**: Every file transfer computes a full-file cryptographic **BLAKE3** hash. The receiver verifies the hash before moving the completed `.part` file to its final destination. If a single byte fails verification, the file is never committed as complete.

### Offline Queue and the `Waiting to send` Panel

When you send files, folders, clipboard items, links, `Handoff` documents, or `notify-when` alerts while your other device is offline, NectarLink does not fail the action. Instead, it queues the item reliably:

1. A confirmation toast lets you know the target device is offline and that your item will be sent automatically when it reconnects, with an **Undo** button.
2. On the PC, the sync button at the top right shows how many items wait, and a click opens **Waiting to send**. On the phone, a **Waiting to send** card shows on Home. Both list each item with its name, device, size and status (waiting, sending with progress, failed with the reason, or expired). The system tray tooltip and `Nectar Island` also say how many items wait.
3. The queue is stored in SQLite (`send_queue` table) and **survives app restarts and system reboots** on both platforms, holding up to 200 items. Files sent from the PC, and files or folders picked on the phone with **Send files** or **Send a folder**, are read by reference where they live using persisted permissions, so they take no extra storage and have no 10 GiB copy cap. Items shared through temporary grants that Android can't re-read later (such as some third-party share sheets) and clipboard images are copied while they wait, up to **10 GiB** at a time. If a selection exceeds a queue limit, NectarLink refuses it right away without copying and shows a persistent, translated message with how much was picked and what the limit is.
4. Queued files are referenced by path and checked before sending (`mtime` and byte size). A file you changed while it waited goes as it is now. If one was deleted, NectarLink stops that item, says which file is missing, and lets you retry or remove it.
5. **Automatic Expiry**: To prevent stale actions from running days later, queued items expire by type:
   - Photo and scan requests: **2 minutes**
   - Links and task alerts: **24 hours**
   - Clipboard items: **1 day**, or what you chose under **Keep trying to send to offline devices for** in **Settings › Clipboard**
   - Files and folders: **7 days**
6. **Cancelling**: Click **Cancel** next to any single item or **Cancel all**. Cancelling a transfer that is already in progress stops it on both sides and deletes any `.part` staging file on the receiver.
7. As soon as the target device reconnects, queued items go automatically in the order they were queued. Files and folders go one after another, while clipboard items, links and alerts go alongside them in their own order, so a large file never holds up a copied text. Links never repeat: a link sent while the device is offline waits in the queue and opens once when it reconnects, while one that already went out before a connection dropped is not sent a second time. A waiting link that went out but got no answer shows as failed in the queue: send it again if it didn't open.

### Mounting Phone Storage in Windows File Explorer

You can browse your phone's internal storage or selected folders directly inside Windows File Explorer as if it were a local folder:

1. On your phone, open **Settings › Files and photos** and either allow **All files access** or tap **Add folder** next to **Selected folders only** to pick specific folders with Android's Storage Access Framework picker.
2. Still on your phone, open your PC in **Settings › Your devices** and turn on **Browse this phone's storage** for your PC.
3. On your PC, open **Settings › Files** and turn on **Show the phone in File Explorer** on your phone's card (or click **Open** next to it). The first time your PC connects to phone storage, your phone also shows a confirmation prompt if storage access was not enabled yet.
4. Windows mounts your phone under `%USERPROFILE%\Nectarlink\<Phone name>` using the native Windows Cloud Files API (`cfapi`).
5. Browse folders at local speed using lightweight file placeholders. Photos and videos show real thumbnails on demand without downloading the full files on a standard install (in Program Files or another admin-protected folder) while NectarLink is running normally (not as administrator) on a direct Wi-Fi or USB connection. It shares NectarLink's disk thumbnail cache with the in-app **Files** view (Windows may also keep its own copies in its thumbnail cache, like it does for any folder), falls back quickly to file icons when NectarLink isn't running, and shows icons if the phone is offline, away, on a relayed link, or doesn't answer in a few seconds. Files opened from there don't get the mark Windows puts on downloads, so it doesn't warn before it runs a program from the phone: open only programs you trust. When you double-click a file to open it, Windows downloads its contents on demand with native progress bars and sync status icons. You can drag new files into the folder to upload them to your phone, create folders, rename files, and delete files and folders (on Android 11+, deleted media files move to the phone's trash rather than being permanently erased). On the PC, what you delete that was already downloaded goes to the Recycle Bin as ordinary files, and restoring it sends it back to the phone. Files that were only on the phone don't go to the Recycle Bin.
6. A file you save there goes to the phone right away. If the phone is away, it waits on the PC and goes as soon as the phone is back; a notification says how many files wait. A file edited on the phone shows its new version, and downloads again when you open it, unless you chose **Always keep on this device** for it. If a file changed on both, both are kept: the PC's version gets a name of its own beside the phone's, such as `notes (conflict-20261222-DESKTOP).txt`. The same goes for a file you put there while the phone got another one of that name: the phone's is never replaced by one that wasn't made from it. Two files that hold exactly the same count as one, up to 2 GB.
7. With **All files access**, an SD card or USB drive in the phone shows as a folder of its own (such as **SD card**) next to the internal storage's folders. Before Android 11, Android lets apps only read SD cards, so files there can be opened but not changed. With **Selected folders only**, pick a folder on the SD card in Android's picker instead.

### Mounting Phone Storage on Linux

On Linux, NectarLink mounts your phone's storage as a folder you can open in any file manager:

1. Do steps 1 and 2 of the Windows instructions above on your phone (allow **All files access** or pick folders, then turn on **Browse this phone's storage** for your PC).
2. On your PC, open **Settings › Files** and turn on **Show the phone in the file manager** (`storage`, off by default) on your phone's card.

   ![The File manager integration toggle and Open button for a paired phone](images/linux-file-manager-integration.png)

3. NectarLink mounts the phone at `~/Nectarlink/<Phone name>` using FUSE, and adds a **<Phone name> (NectarLink)** bookmark for file managers that read GTK bookmarks (`~/.config/gtk-3.0/bookmarks`) or KDE places (`~/.local/share/user-places.xbel`).

The mount needs `/dev/fuse` and the `fusermount3` (or `fusermount`) helper, which usually come with your distribution's FUSE package. If they are missing, NectarLink logs `FUSE mount unavailable` and the folder stays empty.

Large files are copied in the background, so the folder keeps working meanwhile. A file that can't reach the phone when it's closed, or when the folder goes away, is kept in the folder for received files, and a notification says so. If NectarLink ends before that, as in a crash, it does so when it starts again. When you copy files to a phone that's full, your file manager says which ones didn't fit, and they aren't kept a second time. While the phone isn't mounted, nothing can be saved in its folder. Phones ignore letter case, so `Readme.txt` and `readme.txt` are one file there and your file manager asks before replacing it. The free space a file manager shows for the phone isn't the phone's own, so check on the phone before copying something very large.

If the folder opens but listing it fails with **Permission denied**, the phone has not allowed storage access: repeat step 1. The mount belongs to your user, so run `ls` and other tools as yourself rather than with `sudo`.

### Mounting Phone Storage on a Mac

Do steps 1 and 2 of the Windows instructions on your phone, then turn on **Show the phone in Finder** on your phone's card in **Settings › Files**. The phone shows in Finder at `~/Nectarlink/<Phone name>`.

A folder you eject in Finder comes back the next time the phone connects, or at once with **Open** on the phone's card. Files opened from it are checked by macOS the way downloads are. Files Finder keeps for itself (`.DS_Store`, and names starting with `._`) don't go to the phone, and ones already on its card aren't shown. If NectarLink ends unexpectedly, the folder stays in Finder without answering until NectarLink starts again.

### Browsing PC Files from Your Phone ("Your PC in your pocket")

1. On your PC, open **Settings › Files** and turn on **Your PC in your pocket**, then turn on **See this PC's folders** (`pc_folders`) on your phone's card there. Each device has its own switch. **Open this PC's folders** in setup turns on both.
2. If you want to browse PC files while away from home over mobile data (**Connect over mobile data**), also turn on **Remote PC file access** (`remote_files`) on that phone's card in **Settings › Files**.
3. On your phone, tap **Browse PC files** under **Send** on Home to browse your PC's shared folders (`Downloads`, `Documents`, `Desktop` and `Pictures`) and download files to your phone. The folders are read only: to put a file on the PC, send it. A download that's cut off waits up to 10 minutes for the PC and goes on where it was, unless the file changed meanwhile.

### Automatic Folder Sync

To keep a phone folder (such as `DCIM/Camera` or a notes directory) synchronized with a folder on your PC:

1. On your PC, open **Settings › Files** and scroll to the **Synced folders** card.
2. Click **Add folder** and pick one or more folders on the phone. Nothing is picked at first, and **Add** turns on once a folder is. DCIM/Camera, Screenshots, Download and others are one tap away. For any other folder, click **Browse the phone's folders**, open the folder you want and click **Use this folder** (you can pick several this way), or type its path, such as `WhatsApp/Media`. Browsing needs **Browse this phone's storage** on for this PC on the phone, and the phone connected. Then choose where they go on the PC. If you pick a folder there, **Keep each folder's name** puts each phone folder in a folder of its own name inside it. It's off at first when one folder goes **PC to phone**, so the PC folder you picked is the one that's copied. Two folders with the same name get their parent's name too: `WhatsApp/Media` and `Telegram/Media` become `WhatsApp Media` and `Telegram Media`.
3. Choose which way it goes. Subfolders up to 3 levels deep are included.
   - **Phone to PC**: New and changed files on the phone are copied to the PC. Nothing on the PC goes to the phone.
   - **PC to phone**: New and changed files on the PC are copied to the phone. Nothing on the phone comes to the PC, and nothing is deleted. A phone folder that doesn't exist yet is made the first time.
   - **Both ways**: Changes on either side are copied to the other. When a file changed on both sides between syncs, both versions are kept as a conflict copy.
   - No way of syncing writes over a version it hasn't copied. With **Phone to PC**, a file you edited on the PC stays as it is; when the phone's changes too, the phone's takes its place and yours is kept beside it as `name (conflict-<date>-<PC>)`. **PC to phone** does the same for a file edited on the phone. A different file that already had the name is kept the same way.
   - Two synced folders can't share a folder, on the PC or on the phone, or sit inside one another, unless both go **Phone to PC**: their files would mix, and a file deleted in one would be deleted in the other. Folders added by an earlier version that do are paused, and their rows say so until you give each its own folder or change the direction.
4. Deleting a file doesn't carry across unless you turn on **Also remove deleted files** (Both ways) or **Also remove from the PC** (Phone to PC) for the folder. Then a synced file deleted on one side leaves the other too. On the PC it goes to the Recycle Bin (the Trash on a Mac or Linux). A file the bin can't take, such as one on a network drive or most USB sticks, stays where it is, and the folder's row in Settings says so. On the phone, photos and videos go to its trash where Android has one, and **other files are deleted for good**. While a folder on one side can't be read, its files are left alone on both sides, and deletions wait until it can be read again. When a synced folder is suddenly empty, or many of its files go missing at once, nothing is deleted on the other side. With **Both ways** the files are copied back, and one that can't be copied yet stays where it still is. The same goes for the first sync after an update from 0.1.7 or older, after the phone was paired anew, and when the folder on the PC isn't the one it was, such as on a new disk: what's missing on one side comes back once, also a file you deleted just before.
5. To leave generated files or folders out of the sync, enter **Ignore patterns** (one gitignore-style pattern per line, relative to the synced folder root), or click preset chips such as **Build output**, **Temp and caches**, **OS junk**, or **Version control**:
   - Glob and directory patterns work just like `.gitignore`: `*.tmp` skips `.tmp` files anywhere in the folder, `node_modules/` skips a directory of that name at any depth, `/build` skips only `build` at the synced folder's root, and `build/**` skips everything under `build`.
   - Prefix a pattern with `!` to re-include a match (for example `*.userdb*` with `!*.userdb.txt`, or `build/**` with `!build/keep.me`).
   - **Include dotfiles** is off by default, skipping files and folders whose names start with a dot (such as `.git` or `.env`). Turn it on to sync all dotfiles not matched by an ignore pattern, or leave it off and opt specific dotfiles or dot-folders back in with `!` patterns (such as `!.env`, `!.rime.yaml`, `!.config/settings.json`, or `!.rime/`).
   - Both sides apply the same rules automatically because the PC evaluates them against both the local folder and the phone's storage listing, so existing phone versions work without needing an update. Capital and small letters count as the same.
   - **A file that becomes ignored is never deleted on the other side**: even with **Also remove deleted files** enabled, newly ignored files stay untouched on both devices and simply stop syncing.
6. Every synced file streams to a temporary `.nectarlink.part` file and verifies its byte length and **BLAKE3** hash before replacing the destination file. If the connection drops in the middle of a file from the phone, the copy goes on from there when the phone is back within two minutes. Rules run on the schedule set in **Check synced folders every** (default **1 min**; choices are **5 s**, **15 s**, **30 s**, **1 min**, **5 min**, or **15 min**) while there's something to copy, counted from the end of one check to the start of the next. Intervals shorter than 10 minutes back off while nothing changes, down to every 10 minutes, to save phone battery while still watching this PC's folders at the chosen pace. A change in a synced folder on either side, a phone connecting, or opening **Settings › Files** brings them back to the chosen interval. **5 s** uses more of the phone's battery, as each check lists the whole folder there. Folders that take the phone long to list are checked less often (up to 2 minutes apart), and so are all of them while the phone's battery saver is on (once a minute at most). Click **Sync now** to run all enabled rules immediately, **Edit** to change a rule, or toggle individual rules on and off. A folder's row says when something needs you, such as a drive that isn't connected, files changed on both sides, or a phone that isn't paired any more (**Edit** lets you pick another). With **Sync on Wi-Fi only** on, folder sync and photo backup wait while the phone is away from home, so they don't use its mobile data.

A file from the phone that doesn't fit on the PC's drive, with 64 MB to spare, isn't copied. Smaller ones still are, the folder's row says how many wait, and they come over once there's room.

NectarLink's own temporary `.nectarlink.part` files, conflict copies, symlinks, and Windows' own hidden system files (`desktop.ini`, `Thumbs.db`) stay excluded regardless of ignore patterns or **Include dotfiles**.

### LocalSend Compatibility

NectarLink includes a built-in LocalSend v2.1 client and server so you can exchange files with any nearby phone, tablet, Mac, Linux machine, or Windows PC running the LocalSend app without pairing:

1. Turn on **LocalSend on local network** in **Settings › Files** on your PC or **Settings › Files and photos › LocalSend** on your phone.
2. Nearby LocalSend devices on the same Wi-Fi network (UDP multicast `224.0.0.167:53317` and TCP port `53317`) appear automatically in NectarLink's LocalSend list, and your device appears in theirs.
3. Because LocalSend is an unauthenticated LAN protocol, **every incoming LocalSend transfer requires your explicit approval** (`Accept` or `Decline`) before a single byte is written to disk.

Your paired devices aren't in the LocalSend list, even with LocalSend on at both ends. They already send to each other through NectarLink, which is encrypted end to end and keeps transfers going after a dropped connection, so a second entry for the same device would only get in the way. When a paired device is near and answers LocalSend, the **LocalSend nearby** card on Home says so. Send to it from its own device card instead.

A LocalSend device that stops answering, for example because its LocalSend app was closed, drops off the list. NectarLink checks a device that has been quiet for a minute, and right after a send to it fails. A device that still answers stays listed, however rarely it announces itself.

### Share by QR Code

To swap files, folders or text with a phone or computer that doesn't have NectarLink, such as a friend's phone, share them by QR code. The other device opens a page in its browser; it needs no app and no pairing.

1. On the PC, open the device list in the sidebar and pick **Share by QR code**, or search for it in the command palette.
2. Turn on **Let them send files to this PC** if the other device may send files back (it starts off each time), then click **Choose files**, **Folder** or **Text**. **Text** opens a box to type or paste into, then **Share text**. To only take files, turn it on and click **Only receive**.
3. Scan the code with the other device's camera, or open the link under it in a browser on the same network. **Copy link** copies it. If the PC is on more than one network, **Try another address** shows the link for the next one.
4. The page lists the files to download, and has **Choose files** (or drop files on it) to send files to the PC. A folder downloads as one ZIP file of everything in it, under the folder's name, which the phone's Files app opens; it isn't compressed, so the browser shows how far along it is. If a file in the folder changes or goes while the ZIP downloads, the download fails; download it again. Text shows on the page as it was written, with **Copy**. Browsers don't let a plain-HTTP page copy on every phone: when one won't, the page selects the text so you can copy it from the browser's menu. Files sent to the PC are saved in the folder for received files (**Save received files in**), under a new name if one is taken. The sheet shows each download and upload as it goes, with **Open** and **Show in folder** for what arrived.
5. **Add files**, **Folder** and **Text** share more, and the cross next to an item stops sharing it. **Stop sharing** ends the link and anything still moving through it.

The link works for 10 minutes; **More time** gives it another 10 minutes from then. While someone is still sending files to the PC, it stays open by itself until 3 minutes after the last one, up to an hour in all; the sheet shows the time left. When it ends, downloads and uploads already under way finish, the page says the share has ended, and **Share again** makes a new link for the same files, folders and text.

On Windows, if the PC is on a network Windows calls public, or its firewall doesn't let NectarLink in (as with a portable copy that was never allowed), the sheet says other devices may not be able to open the link, and **Connection Doctor** shows what to change.

## What the Options Do

- **File Explorer Send to** (**File manager Send to** on Linux; `Settings › Files` on PC, default: **On**): Adds paired phones and PCs to the right-click `Send to` menu in Windows File Explorer, and to the menu's first level where NectarLink's package is registered, or to the right-click menu of GNOME Files, Dolphin, Nemo, Thunar and Caja on Linux.
- **Save received files in** (`Settings › Files` on PC, default: `Downloads\Nectarlink`): The folder files from your devices are saved in. **Choose folder** picks another one, starting in the folder used now, and **Reset to default** goes back. A folder that can't take files, or a place in the picker that isn't a folder on the PC (such as **Home** or **Gallery** in Windows' picker), isn't saved: NectarLink says why and keeps the folder it had. Mirror screenshots and recordings stay in `Downloads\Nectarlink`.
- **Screen-edge file drop** (`Settings › Files` on PC, Windows only, default: **Off**): Dragging files to the **Drop edge** of the screen (left or right, default right) slides out a pill that sends them to your phone when you drop them on it; hold `Shift` to also open them on the phone.
- **Your PC in your pocket** (`Settings › Files` on PC, default: **Off**): Lets the devices with **See this PC's folders** on browse and download from your PC's user folders (`Downloads`, `Documents`, `Desktop`, `Pictures`). They can't change anything there.
- **LocalSend on local network** (`Settings › Files` on PC and `Settings › Files and photos › LocalSend` on Android, default: **Off**): Enables un-paired LAN file sharing with LocalSend devices.
- **Synced folders** (`Settings › Files` on PC): Manages one-way and two-way folder synchronization rules.
- **Check synced folders every** (`Settings › Files` on PC, default: **1 min**): Sets how often this PC checks synced folders while connected (**5 s**, **15 s**, **30 s**, **1 min**, **5 min**, or **15 min**). Shorter intervals slow down to every 10 minutes while nothing changes to save phone battery, and give way to big folders and the phone's battery saver. **5 s** uses more of the phone's battery.
- **Show received files in** (`Settings › Files and photos` on Android, default: **Android's Downloads**): The file manager that **Show in folder** opens on the phone, from a received file's notification or the Timeline.
- **Copy received files** (`Settings › Files` on PC, default: **On**): Places small incoming files from your paired devices on the Windows clipboard for immediate `Ctrl+V` pasting. Files from a LocalSend device aren't put there.
- **Transfer history** (`Settings › Storage and privacy` on PC and `Settings › Storage and privacy` on Android): Clears the record of completed transfers without deleting any saved files in your `Downloads` folder.

## Data and Privacy

- **Where data travels**: All transfers between paired devices use end-to-end encrypted QUIC streams. LocalSend transfers stay on your local network and use HTTPS, except with a device whose LocalSend has encryption turned off: NectarLink asks each time before it sends to one, and says when files come from a device that isn't paired.
- **The Files view and Explorer thumbnails**: Lists folders only when you open them and keeps listings in memory, never on disk. Photo and video thumbnails (for both the in-app Files view and Windows File Explorer) are cached under NectarLink's cache folder under hashed names with a size cap (cleared on disconnect if you enabled clearing photo thumbnails on disconnect, or when you unpair the phone). Windows may also keep its own copies of File Explorer thumbnails in its per-user thumbnail cache, like it does for any folder. Open's copies sit in NectarLink's own cache folder until it quits, and file names are never logged.
- **Path sandboxing**: Both NectarLink's paired storage provider and the LocalSend receiver strictly sanitize all file paths and filenames, rejecting `..` parent traversal, drive prefixes, reserved Windows device names (`CON`, `NUL`, `COM1`), and symlink escapes outside the shared root.
- **Where data stays**: Received files stay in `Downloads\Nectarlink` (or the folder you chose) on Windows and `Download/Nectarlink` (or the folder you picked) on Android. Clearing **Transfer history** or **Timeline** only removes the log entries; your downloaded files on disk are never touched.

- **Share by QR code**: The PC serves the page itself, on your local network only: there's no outside website and no relay, and only devices on one of the PC's own networks can open it. The link holds a random 128-bit code, so a device on the network can't guess it, and it stops working after 10 minutes or when you stop sharing. The page uses plain HTTP, because browsers would warn about the certificate a PC can make for itself. Someone on the same network who can watch its traffic could see the files, so share this way on networks you trust. The PC listens only on the addresses the link shows. A file sent to the PC is written to a hidden `.nectarlink-incoming` folder in your received-files folder until it has all arrived (falling back to NectarLink's data folder if that isn't writable), and is turned down when the destination drive doesn't have room for it plus 64 MB to spare. A shared folder's ZIP is made from the folder as it is when the download starts: links and shortcuts to places outside it aren't followed, so nothing outside the folder goes, and files that can't be read are left out. Text shared shows only on that page, with the same code and time limit.

## Limits

- **Sharing with several devices**: what you share to NectarLink from Windows' Share or with `nectarlink --share` goes to the one device that's connected, or the only one paired. With more to choose from, NectarLink opens and asks which one, and sends nothing until you pick.
- **Windows Share Sheet Target (`windows.shareTarget`)**: Sending files via drag-and-drop, File Explorer's right-click **Send to** menu, the Explorer context menu, the `Shelf`, and `nectarlink --share` works on all standard Windows installs. Appearances inside the system-wide Windows 11 `Win+Share` popup sheet, and the **Send with NectarLink** entry in the first level of File Explorer's right-click menu, require NectarLink's sparse package manifest to be registered with a trusted code-signing certificate or Windows Developer Mode enabled.
- **Windows File Explorer thumbnails**: Needs the standard NectarLink install (in `Program Files` or another admin-protected folder) and NectarLink running normally (not as administrator). File Explorer falls back quickly to file icons when NectarLink isn't running, and shows icons if the phone doesn't answer in a few seconds.
- **Queue Bounds**: The offline `Waiting to send` queue holds up to **200 items** across all devices. Files sent from the PC and files or folders picked on the phone with **Send files** or **Send a folder** are read by reference at send time and can be any size; only copies NectarLink has to hold while they wait (temporary share grants that can't be persisted, non-seekable streams, and clipboard images) count toward the **10 GiB** staging limit (and **32 MiB** per clipboard image, as for one that's sent right away). Live interactive features (screen mirroring, webcam, remote input, and ringing a device) are never queued because they only make sense while the device is online.
- **Screen-edge drop**: Windows only. It waits for a phone to be connected and goes to the phone you have open in NectarLink, or another connected one. It stays hidden while something is fullscreen on any screen (a game, a video, a presentation), so leave fullscreen first.
- **Speed with the phone's screen off**: While a file moves over Wi-Fi, the phone keeps its Wi-Fi out of power save. Android 14 and later allow that only while NectarLink is open on the phone's screen. With the screen off, or another app in front, the phone's Wi-Fi can go into power save, round trips grow to 100 ms or more, and a big transfer can slow to a few MB/s. For the fastest transfer of a big file, keep NectarLink open on the phone, or use a USB cable.
- **Share by QR code**: One share at a time, and it lasts while its sheet is open. A folder with more than 100,000 files and folders in it isn't shared, and the sheet says so, as it does for anything that can't be read. One text takes up to 64 KB (about 65,000 letters in English, or 21,000 characters in Chinese or Japanese); the box says when it's full. Folders and text go one way, to the other device; it sends files back, not folders. One share takes up to 64 GB of files sent to the PC. Windows Firewall lets the other device in on private networks; on a network Windows calls public, it blocks the link.
- **Folder Sync Depth**: Recursive folder sync traverses up to 3 levels of subdirectories inside each configured folder pair.
