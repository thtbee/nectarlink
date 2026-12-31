# Photos

The **Photos** page on your PC gives you instant access to your phone's camera roll, screenshots, and albums without plugging in a cable or uploading your gallery to a cloud photo service. You can browse thumbnails grouped by day, inspect full-resolution photos, drag images straight into File Explorer or desktop editing apps, and get notified on your PC the moment you take a new photo or screenshot on your phone.

<p align="center">
  <img src="images/photos-page.png" alt="Photos page on Windows showing the phone's camera roll and albums" width="760">
</p>

## What You Need

| Requirement | Details |
| :--- | :--- |
| **Android Permission** | **Photos and videos on your PC** (`READ_MEDIA_IMAGES` and `READ_MEDIA_VIDEO` on Android 13+, or `READ_EXTERNAL_STORAGE` on Android 12 and earlier) in **Settings › Files and photos**. On Android 14+, you can grant full access (**Allow all**) or pick specific photos. On Android 10 and later it also covers the place a photo was taken (`ACCESS_MEDIA_LOCATION`), so copies on your PC keep it; Android asks for both in one question. |
| **Android Power Level** | `Standard` (works out of the box with no accessibility or developer setup). |
| **Per-Device Toggle** | **Photos** (enabled by default in **Settings › Photos** on the PC). |
| **Network** | Local network, USB cable, or **Connect over mobile data**. |

## Step-by-Step Use

### Browsing Your Camera Roll, Screenshots, and Albums

1. Click **Photos** in the left navigation bar on your PC.
2. Use the album filter pills at the top (**All**, **Camera**, **Screenshots**, or any custom album from your phone's `MediaStore`) to narrow the grid.
3. Photos are grouped chronologically by day. As you scroll, NectarLink streams lightweight thumbnails from your phone and caches them locally so scrolling stays responsive even across galleries with 10,000+ photos.
4. Additionally, the **Home** screen and the slide-out `Shelf` edge panel (`Ctrl+Alt+S`) always show quick cards for your phone's **Latest photo** and **Latest screenshot**.

The **Files** choice at the top of the left column shows the phone's folders instead, with all its files, not only photos: see [Browsing the Phone's Files in NectarLink](files-and-transfers.md#browsing-the-phones-files-in-nectarlink).

### Viewing Full-Resolution Photos

1. Click any thumbnail in the **Photos** grid to open the full-resolution viewer inside NectarLink.
2. NectarLink streams the original, uncompressed image file from your phone on demand. A photo in a format the PC can't show, such as HEIC on Windows and Linux, comes as a JPEG the phone makes for the viewer (Android 9 and newer); Copy, Save, Share, Open in Photos and dragging out still use the original.
3. Use the **Left** and **Right** arrow keys on your keyboard to step through your gallery, or press **Escape** to return to the grid.
4. From the viewer toolbar, you can:
   - Open **More** and pick **Rotate left** (`Ctrl+L` or `[`) or **Rotate right** (`Ctrl+R` or `]`) to turn a photo in 90° steps. Rotation is view-only and resets when you move to another photo; files on your phone are never modified. When you **Save**, **Move** or **Copy** a rotated JPEG to your PC, NectarLink applies the rotation losslessly via its EXIF orientation tag (and rotates the pasted clipboard image); other formats are saved untouched.
   - Click **Copy** (`Ctrl+C`) to copy the full-resolution image onto your Windows clipboard so you can paste it into any document, chat app, or image editor.
   - Click **Save** (`Ctrl+S`) to save the original file to the folder chosen in **Settings › Files › Save received files in** (`Downloads\Nectarlink` by default), or pick another folder.
   - Open **More** for **Open in Photos** (the downloaded original in the default Windows photo viewer), **Save to folder…** and **Move** (saves it to this PC, then moves the original to the phone's trash).
   - Click **Share** to send it on with the system's share sheet (Windows and macOS).
   - Click **Delete** (or press `Delete`), then **Move to the phone's trash?** (or `Delete` again) to delete the photo you're looking at. The viewer goes on to the next one.

### Playing Videos

A video plays right in the viewer, read from the phone as it goes. Nothing is copied to the PC first or left there after. Open it and click the play button, or **Play video**.

| Key | What it does |
|---|---|
| `Space`, or a click on the picture | Play or pause |
| `Left` / `Right` | 5 seconds back or forward |
| `Page Up` / `Page Down` | The previous or next photo or video |
| `F11`, or a double click | Full screen; `Esc` leaves it |

The bar under the picture has the time bar, the volume and mute. HDR videos show in normal colors. Slow motion plays at the speed it's saved in.

- **More** (`⋯`) › **Open in the default player** copies the video to the PC and opens it in your own player, as before. **Save** keeps a copy.
- On Windows, videos in HEVC (H.265), which many phones film in, need Microsoft's **HEVC Video Extensions** from the Microsoft Store. On Linux it goes by your distribution's FFmpeg: some leave HEVC out, and AV1 needs dav1d in it or a graphics card that decodes AV1. A video with surround sound, or sound other than AAC, doesn't play in the viewer there. When a video can't play, the viewer says so and has a button, **Open in the default player**.
- When the connection is too slow for the video, it waits for more and says so. Over the internet, a 4K video rarely plays without breaks: save it instead. A phone that's connected over Bluetooth only can't send a video: it needs Wi-Fi or a cable.
- It pauses when a call pauses your PC's media (**Settings › Calls**), and when you go to another page.
- An iPhone's videos play while NectarLink is open on it; it doesn't lock itself meanwhile. One that's only in iCloud comes to the iPhone first, which can take a while. An edited video plays with its edits.
- Both apps need version 0.1.8. With an older phone app, **Play video** opens the default player.

### Dragging Photos Out to File Explorer or Apps

You do not need to click Save before using a photo in another Windows program:

1. Point at any photo tile on the **Photos** page, on the **Home** screen, or inside the slide-out `Shelf`.
2. Click and drag the photo directly onto your Windows Desktop, into a File Explorer folder, or into an open app (such as PowerPoint, Photoshop, Figma, Slack, or your web browser).
3. NectarLink stages the full-resolution file with its original sanitized filename (for example, `IMG_20261012_091500.jpg`) so the receiving app gets the real file immediately.

### Copying, Saving and Moving Multiple Photos

1. Use the selection check mark or hold `Shift` or `Ctrl` while clicking to select up to **500** items. Right-click a selected item or press `Shift+F10` to open the Photos menu.
2. On Windows, use **Copy** (`Ctrl+C`) to paste the original files into File Explorer. A supported single image can also paste into an image editor. Copy keeps the phone originals.
3. Use **Save** to keep the originals on your PC, in the folder shown at the top of the page (click it to choose another), or **Save to folder…** under **More** (`⋯`) or in the Photos menu to choose a destination once. NectarLink fetches up to 200 items at a time and shows progress in the bottom-right card. When copying ends, the card stays open until you close it. It shows how many photos were copied, or how far a copy got if it stopped, and a **Show files** button that opens the folder with the copied files selected (on Linux, when the file manager supports selecting). If part of a batch cannot be saved to the chosen folder, the result reports what was saved and what remains.
4. Use **Move** to save originals to the displayed destination and send them to the phone's trash. Move requires Android 11 or newer, an up-to-date NectarLink app, **All files access** (the Google Play version asks on the phone instead), and that NectarLink may read the place photos were taken. While it can't, the copies would lose that place, so nothing is copied or moved. NectarLink saves and verifies the destination before asking the phone to trash any originals.

### Photos from an iPhone

- An iPhone answers only while NectarLink is open on it. When it's asleep, the photos seen before stay on the page; open NectarLink on the iPhone to load more. A save that was running waits and goes on by itself.
- **Photo backup** copies an iPhone's photos too: while NectarLink is open there, when you tap **Back up now** in its **Settings › Photo backup**, and at times while the iPhone charges. The iPhone decides when that is, and some days it isn't at all. The PC goes on where it stopped, so a large library takes a few visits, and no photo is copied twice. Photos kept in iCloud are fetched first. Photos stay in the format the iPhone took them in, and with **Include videos** the moving part of a Live Photo is kept beside it.
- If you let NectarLink see only some of your photos, the page says so. **Choose more** asks the iPhone to show its list of photos.
- iPhones take photos as HEIC, which many Windows apps don't open. **Settings › Photos › Save iPhone photos as JPEG** (off by default) has the iPhone make a JPEG of the same size, with its date and place, when you save one. With it off, **Save as JPEG** is in the Photos menu for HEIC photos. **Move** always keeps the original file.

### Deleting Photos from Your PC

1. Select one or more photos or videos as above.
2. Click **Delete** (or press `Delete`), then click **Move to the phone's trash?** (or press `Delete` again) to confirm. `Ctrl+A` selects everything loaded.

Or delete the one open in the viewer with its **Delete** button or the `Delete` key, which asks the same way. If you don't confirm within 5 seconds, or press `Escape`, the button resets.

They go to the phone's trash, where you can still restore them, and leave your PC's view. This needs Android 11 or newer and **All files access** for NectarLink, since otherwise Android asks on the phone for each batch.

### New Photo and Screenshot Alerts on Your PC

Whenever you take a new photo or capture a screenshot on your phone while connected:

1. Your phone's `MediaStore` observer detects the new capture immediately and notifies your PC.
2. A notification with a live thumbnail preview pops up on your PC (and updates the **Latest photo** / **Latest screenshot** slots on Home and in the `Shelf`), with one-click buttons to **Copy** the image to your clipboard or **Save** it to disk.

## What the Options Do

- **Photos toggle** (`Settings › Photos` on PC, default: **On**): Allows your PC to browse the phone's gallery and receive new photo/screenshot notifications.
- **Photos and videos on your PC** (`Settings › Files and photos` on Android): Manages Android's media permission. If you picked only some photos (Android 14 and later), tap **Allow all** here to see your whole gallery on the PC.
- **Photo thumbnails** (`Settings › Storage and privacy` on PC and `Settings › Storage and privacy` on Android): Shows the number and disk size of cached thumbnails on the PC (kept for up to 30 days) and temporary camera captures on the phone (kept for up to 24 hours), with a **Clear** button to remove the cache at any time.

## Data and Privacy

- **On-demand reading**: Unless you turn on **Photo backup** (**Settings › Photos**), NectarLink never copies your photo library in the background. Your phone reads photo metadata and thumbnails directly from Android's `MediaStore` only when you open the **Photos** page (or for the single latest photo/screenshot on Home), and full-resolution originals are transferred only when you view, copy, drag, or save a specific photo.
- **Local cache retention**: Thumbnail previews downloaded to your PC are stored in `%LOCALAPPDATA%\Nectarlink\cache\photos-thumbs\` and automatically purged after **30 days**, and replaced when the photo is edited on the phone. Copies made for dragging a photo or a clipboard picture out, in `%LOCALAPPDATA%\Nectarlink\cache\dragged\`, go after an hour, when NectarLink quits and when you clear your history. Clicking **Clear** next to **Photo thumbnails** in **Settings › Storage and privacy** wipes all cached thumbnails on your PC without affecting any photos on your phone or any files you saved to `Downloads`.

## Limits

- **The place a photo was taken**: Android 10 and later removes it from what an app reads unless the app may see it. Phone apps before 0.1.8 didn't ask for that, so what they copied, moved or backed up to your PC has no place in it, unless the phone had **All files access** on Android 14 or later. After the update, open NectarLink on the phone once: if you had allowed all photos, Android adds it without a question (the Google Play version tells you about it first). If **Photos and videos on your PC** in the phone's settings then still shows **Allow** or **Allow all**, tap it. Photos backed up before stay as they are. To get them with their place, choose an empty folder for **Photo backup** and use **Back up everything again**; in the old folder you'd get a second copy beside each.
- **Pictures you share or attach on the phone** go as Android hands them over. Photos picked with **Photos and videos** in a chat come from Android's photo picker, which always leaves the place out. To send one with its place, attach it with **Files**, or copy it from the **Photos** page on the PC.
- **Android 14+ Partial Photo Access**: If you pick only some photos when Android asks, NectarLink sees only those. **Photos and videos on your PC** in the phone's settings then says **Only some photos are shared**, with **Allow all**.
- **Cloud-Only Backed-Up Photos**: NectarLink reads photos stored locally on your phone's storage (`MediaStore`). Older photos that have been deleted from your phone's local storage by a cloud backup service (such as Google Photos "Free up space") are not on the device and will not appear unless downloaded back to the phone.
