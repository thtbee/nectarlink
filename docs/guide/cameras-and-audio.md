# Cameras and Audio

NectarLink lets your PC use your phone's cameras and audio hardware in five ways: streaming your phone's camera as a Windows webcam (`NectarLink Webcam`), snapping photos or scanning documents straight into your PC clipboard (**Take photo** and **Scan document**), playing your PC's system audio through your phone (**Phone as speaker**), using your phone's microphone on the PC (**Phone as microphone**), and recording voice notes on your phone that land automatically on your PC (**Voice recorder**).

<p align="center">
  <img src="images/webcam-live.png" alt="Camera and Audio settings on Windows showing a live webcam preview from the phone" width="760">
</p>

## What You Need

| Feature | Requirements |
| :--- | :--- |
| **Phone as webcam** | `Standard` power level. Android **Camera** permission (`CAMERA`, requested when you start the webcam) for the phone's camera, or **Screen mirroring** on for **Phone screen**. **Webcam** switch on the phone's card in PC **Settings › Camera** (on by default). Local PC sources (**Video file**, **PC window**) work without a phone. To use the camera in other apps, click **Set up** next to **Virtual camera add-on** in PC **Settings › Camera** and approve the administrator prompt. |
| **PC webcam on the phone** | A Linux PC with a webcam. The PC asks the first time a phone wants it; **Share PC webcam to phone** on the phone's card in PC **Settings › Camera** (off by default) allows it from then on. Both apps need NectarLink 0.1.8 or later. |
| **Take photo** and **Scan document** | `Standard` power level. Android **Camera** permission. **Webcam** toggle enabled. |
| **Phone as speaker (Stream PC audio to phone)** | `Standard` power level. **Media controls** switch on the phone's card in PC **Settings › Sound and media** (on by default). |
| **Phone as microphone** | `Standard` power level. Android **Microphone** permission (`RECORD_AUDIO`, requested the first time). **Phone as microphone** switch on the phone's card in PC **Settings › Sound and media** (on by default). On Windows, a virtual audio cable such as VB-CABLE, so other apps can pick it as a microphone. |
| **Voice recorder** | `Standard` power level. Android **Microphone** permission (`RECORD_AUDIO`, requested when you start recording). **Voice recordings** switch on the phone's card in PC **Settings › Files** (on by default). |

## Step-by-Step Use

### 1. Using Your Phone as a Windows Webcam

Your phone's main camera sensor offers much better optics and low-light quality than a typical built-in laptop webcam.

#### One-Time Virtual Camera Add-On Setup

You can preview your phone's camera inside NectarLink's **Settings › Camera** immediately. To make **NectarLink Webcam** appear as a camera in other apps, set up the add-on:

1. On your PC, open **Settings › Camera**.
2. Next to **Virtual camera add-on**, click **Set up** and approve the Windows User Account Control (UAC) administrator prompt.
3. The add-on status changes to **Ready** when the camera registers. Click **Remove** to unregister it.

On Windows 11 the camera is a Media Foundation virtual camera and offers up to 4K. Windows 10 has no virtual cameras, so there NectarLink Webcam is a DirectShow camera at 720p or 1080p: it shows in apps that list cameras through DirectShow, and only in 64-bit apps. 32-bit apps don't see it, and an app that only looks for Media Foundation cameras won't either.

On a Mac, the add-on is the **NectarLink Webcam** camera extension inside NectarLink.app. Install NectarLink in the Applications folder, click **Set up**, then turn on **NectarLink Webcam** in **System Settings › General › Login Items & Extensions › Camera Extensions** (**Open System Settings** takes you there). macOS only installs a camera extension from an app signed with an Apple Developer ID. The Mac preview isn't signed yet, so until it is, the row says so and **Set up** stays greyed out.

#### Starting and Controlling the Webcam Stream

1. Start the webcam from either side:
   - **From your phone**: Tap **Webcam** on the Android Home screen and tap **Start webcam**. While another phone is the webcam, it stays that, both the PC and the phone you started say so, and **Switch** on the PC's notification changes over. A phone the PC only asked by itself, for an app, gives way.
   - **From your PC**: Click **Phone as webcam** in the quick actions on the phone's Home, or open **Settings › Camera** and click **Start webcam**. The tile starts the source you chose last; its corner button (**Webcam source**) picks another and starts it, from the phone's camera or screen, a window on this PC, or a video file (see [Switching the source from Home](#switching-the-source-from-home)). For your privacy, **starting the webcam from the PC posts a confirmation request on your phone** (`<PC> wants to use your camera`) so your phone's camera never opens without your consent on the phone. To skip the tap for a PC you trust, turn on **Start the camera and microphone without asking** on that PC's page in the phone's **Settings › Your devices** (`Elevated`; off by default). Its webcam and microphone requests then start right away, even with the phone locked, and the **Stop** notification and Android's camera dot still show.
2. While streaming, you can adjust the webcam from either your phone or your PC:
   - **Source** (`Settings › Camera` on PC): Choose what feeds **NectarLink Webcam**:
     - **Camera**: Your phone's back or front camera (default).
     - **Phone screen**: Your phone's screen, as screen mirroring shows it (shown when **Webcam** and **Screen mirroring** are both on for that phone). If a mirror window is already open for that phone, the webcam uses it without asking on the phone again, and stopping the webcam leaves the window open. Otherwise the phone asks you to share its screen, as it does for mirroring. Opening a mirror window later moves the webcam onto that window.
     - **Video file**: Loops a local video file from your PC (Windows).
     - **PC window**: Captures an open desktop window (Windows, and Linux under X11). Pick a window from the list and click **Refresh** if you opened a new one.
   - **Camera lens** (**Camera** source only): Switch between **Back** and **Front** cameras.
   - **Resolution**: Choose **720p** (`1280 x 720`), **1080p** (`1920 x 1080`), or **4K** (`3840 x 2160` on phones whose camera sensor supports 4K at 30 fps, or for non-camera sources).
   - **Zoom** (**Camera** source only): Tap `1x` or `2x` presets or drag the continuous zoom slider on your phone.
   - **Flashlight** (**Camera** source only): Toggle the rear LED flash on or off for fill lighting.
   - **Mirror image**: Horizontally flip the video feed in PC **Settings › Camera**.
3. Open your video conferencing app and select **NectarLink Webcam** as your camera.

#### Starting with Your Apps

On Windows, the phone's camera can start by itself when an app opens **NectarLink Webcam**. Turn on **Start when an app opens the camera** in PC **Settings › Camera** (off by default).

- It starts once an app has had the camera open for about two seconds, so an app that only lists your cameras, or a page that looks at one for a moment, doesn't turn it on. Until the picture arrives, the app shows that the camera is starting.
- It stops about ten seconds after the last app closes the camera. Going from a call's lobby into the call doesn't restart it.
- **The phone still decides.** It shows the same request as **Start webcam**, and the camera starts when you tap it. For no tap at all, even with the phone locked, turn on **Start the camera and microphone without asking** for that PC on the phone (`Elevated`). If the screen doesn't open in time, with the phone in a pocket for example, the request stays on the phone for you to tap. The **Stop** notification and Android's camera dot show as always.
- When the phone loses its connection for a moment, its camera starts again as soon as it's back, as long as the app still has the camera open. If the phone asks first, it asks again.
- A webcam you started yourself isn't stopped. One you stop, on the PC or the phone, or a request you decline, isn't started again until the app closes the camera and opens it anew.
- It uses the phone chosen in **Settings › Camera**, while that phone is connected over a network or a cable and allows its camera. If it connects while the app is still waiting, the camera starts then. A phone screen, a video file or a window as the source still starts by hand.

#### Switching the Source from Home

Home has the quick controls; **Settings › Camera** keeps all of them.

- The **Phone as webcam** tile in the quick actions starts and stops the webcam. While it's off, the tile says which source it starts: the one you chose last (**Phone camera**, **Phone screen**, **Window: *title*** or **Video: *file***). If that source can't start from this phone (a window or video file with none picked yet, or the phone's screen on a phone that can't share it as a webcam), it starts the phone's camera and keeps your choice in Settings.
- The tile's corner button, **Webcam source**, opens a menu: **Phone camera**, **Phone screen** (when the phone can share its screen as a webcam), **A window on this PC…** (Windows, and Linux under X11), which lists the windows open now, and **Choose a video file…** (Windows), with the file you picked last above it. Picking one starts the webcam on it, or switches to it while the webcam runs. The menu also has **Open in a window** and **Webcam settings**. From the keyboard, `Tab` to the button and press `Space` or `Enter`: the arrow keys move through the menu, and focus goes back to the button when it closes.
- While the webcam runs, the **Webcam** card on Home shows it, with the same menu on its source button (such as **Phone camera**), next to **Back**/**Front**, the resolution and **Mirror**. A window or video file shows on the Home of every phone, since it belongs to none of them.
- A phone's camera or screen picked on a phone's Home comes from that phone.

#### The Camera in Its Own Window

To see the camera bigger than the preview on Home, click **Open in a window** (the small window icon) on the webcam card on Home, or choose it from the **Phone as webcam** tile's **Webcam source** menu. It's for the phone's camera or screen; with a window or video file streaming, the card doesn't offer it. The window shows the same picture apps get from **NectarLink Webcam**, so a video call keeps its camera while the window is open.

- Drag the picture to move the window, and drag its edges to resize it. It keeps the picture's shape.
- Point at the window to show its buttons: switch between the front and back cameras, turn the picture a quarter (`Ctrl+R`; only the window turns, not what apps see), keep it on top (on by default), minimize it, and close it. On macOS there's no minimize button.
- If the camera wasn't streaming, opening the window starts it, with the same request on the phone as **Start webcam**, and closing the window stops it. If it was already streaming, closing the window leaves it running. If the camera stops while the window is open, **Start camera** in the window starts it again.
- The window opens where you left it, at the same size. While it's minimized, the PC doesn't draw it.

#### The Other Way: Your PC's Webcam on Your Phone

On a Linux PC with a webcam, the phone can watch it, for example to check on a room while you're away. On your phone, tap **Webcam** on the PC's card, then pick **PC → Phone** at the top and tap **View PC webcam**. The first time, the PC asks **Allow <phone> to view this PC's webcam?**: **Allow once** lets it this time, **Allow for this device** turns on **Share PC webcam to phone** for that phone in PC **Settings › Camera**. This permission is separate from sharing the screen: a phone that may see the screen still asks for the webcam.

It's view only and without sound. The PC turns its camera on only while the phone shows it, and off when you tap **Stop viewing** or leave the screen. **Full screen** shows it bigger. The PC uses its first webcam, never **NectarLink Webcam** (your phone's own camera on the PC). If another app is using the webcam, the phone says the PC couldn't share it. Turning off **Share PC webcam to phone** stops a view that's on.

### 2. Take a Photo or Scan a Document

When you need to insert a photo of a physical object, whiteboard, or multi-corner receipt straight into a document on your PC:

1. On your PC, start it in any of three ways:
   - Press the global keyboard shortcut: **`Ctrl+Alt+C`** for **Take photo** or **`Ctrl+Alt+D`** for **Scan document** (both shortcuts are customizable in **Settings › Shortcuts and rules**).
   - Open the `Command Palette` (`Ctrl+Alt+Space`) and choose **Take photo with phone** or **Scan document with phone**.
   - Click **Take photo** or **Scan document** on Home (**Scan document** is in **Take photo**'s corner button).
2. Your phone receives a camera capture prompt (`<PC> wants to take a photo` or `<PC> wants to scan a document`). Tap the notification to open the capture screen.
3. **In Photo mode**: Frame your shot, tap **Capture photo**, inspect the preview, and tap **Use photo** (or **Retake**).
4. **In Scan mode**:
   - Capture the page or receipt.
   - Drag the four corner handles (**Adjust corners**) to match the edges of the document. NectarLink corrects the perspective geometry into a flat rectangle.
   - Toggle **Enhance document** to apply high-contrast black-and-white document enhancement for crisp, readable text.
   - You can turn the phone without losing your crop or edits. Tap **Send scan** when ready.
5. The captured photo or enhanced scan arrives on your PC in the folder chosen in **Settings › Files › Save received files in** (`Downloads\Nectarlink` by default) and is automatically placed onto your Windows clipboard so you can press `Ctrl+V` straight into Word, Notion, Slack, email, or any image editor.

### 3. Phone as Speaker: Listening to PC Audio on Your Phone

If your desktop PC lacks speakers, or you want to walk around the room while listening to your PC's music, video, or call audio through headphones plugged into your phone:

<p align="center">
  <img src="images/speaker-on.png" alt="Phone as speaker enabled on the PC Home screen" width="760">
</p>

1. Toggle **Phone as speaker** on from either side:
   - **On your PC**: Click **Speaker** in **Phone controls** on the Home screen, or turn on **Stream PC audio to phone** in **Settings › Sound and media**.
   - **On your phone**: Tap **Use phone as speaker** in the **Sound** card on the Android Home screen.
     The first time a phone asks, the PC asks you first, since everything it plays, calls included, would go to that phone: **Allow once** for this time, or **Allow for this device**.
2. Both switches stay synchronized in real time. Your PC captures system playback via Windows WASAPI loopback and streams it as uncompressed 16-bit PCM in small QUIC datagrams. The phone plays it through a regular media `AudioTrack`, so its own speaker tuning and sound effects still apply, and keeps about 40 ms buffered to absorb Wi-Fi jitter.
   - Audio goes to the phone that turned **Use phone as speaker** on. When you turn it on from the PC, it goes to the first connected phone.
   - Unplugging your headphones mutes the PC's sound on the phone, so it doesn't go on aloud. Tap **Play aloud** in the notification, or plug headphones in again, to hear it. Opening a player or the PC's screen with its sound plays it aloud again too.
   - On Linux, the PC records its sound with `parec` (in `pulseaudio-utils`) or `pw-record` (in `pipewire-bin`). If neither works, **Phone as speaker** turns off and the PC says what to install. The Connection Doctor checks for them too.
   - On Windows and Linux, your PC's own speakers go quiet while the phone plays its sound, so you don't hear it twice, and come back as they were when it stops, when the phone disconnects or when NectarLink quits. If NectarLink crashes meanwhile, they come back at its next start. Speakers you had muted stay muted. Turn off **Mute this PC while a phone plays its sound** in **Settings › Sound and media** to keep both playing. While a phone's sound or a call is heard on the PC through NectarLink, the PC's speakers are on, and for 5 seconds after. Your phone's volume buttons change the PC's level without turning its speakers on. If you unmute the PC yourself, it stays on until the sound stops or the phone disconnects.
   - Most Linux systems use PipeWire, where the speakers are muted. With PulseAudio 15 or later, muting would silence the phone too, so the sound goes to an output called **NectarLink** meanwhile. Choose another output to hear the PC again. With an older PulseAudio, or a virtual output as your default on PipeWire, the PC keeps playing: turn its volume down there. On a Mac it keeps playing too.
3. From the **Sound** card on your phone (or in `Deck`), you can also adjust your PC's master volume slider, toggle mute, and switch between your PC's connected audio output devices.

#### Your PC's sound outputs, from the phone

With more than one output on the PC, such as speakers and a headset, tap the output's name under the volume in the **Sound** card on Home or at the top of **Deck**. The list shows every output that's plugged in and turned on:

- **Tap one** to make it the PC's default. The PC's sound moves there.
- **Slide the volume under it** to change that output only, whether it's the default or not. The speaker icon beside it mutes it.

The same volumes are in **Where it plays**, which **Plays on** opens in **Now playing**. While the list is open it follows the PC: plug in a headset, or change the default or a volume there, and the phone shows it. While it's closed, nothing about the outputs is sent.

An output whose volume the PC can't change, such as many HDMI displays on a Mac, has no slider. Windows has no official way for apps to change the default output. If it refuses, the phone says the PC couldn't switch to that output, and the volumes still work.

Like the PC's volume, this needs **Lock, sleep and wake PC** (PC **Settings › Lock, unlock and wake**) or **Remote mouse, keyboard and Deck** (PC **Settings › Control**) on for that phone. With an older version of NectarLink on the PC, the list shows the outputs without their volumes.

#### The other way: your phone's sound on the PC

To hear what your phone plays (music, videos, app sounds) through your PC's speakers or headphones without opening a mirror window, turn on **Phone sound** in **Phone controls** on the PC's Home screen.

- If several phones are connected, select the phone’s tab on Home first. The toggle shows and controls that phone’s sound. Turning it on for another phone stops the previous phone’s sound.
- With `Elevated` it starts right away. Otherwise your phone asks first, as it does for mirroring: tap the notification, then allow it. Android's prompt talks about sharing your screen, but only the sound goes to the PC.
- It's the same sound mirroring sends: on Android 10 and newer, apps that allow their audio to be captured (most media and games). Calls aren't included.
- The sound goes compressed (Opus), about 16 KB/s instead of 190 KB/s, when both apps are 0.1.7 or later and the phone runs Android 10 or later. That keeps it smooth over a slow connection or the relay. With an older app on either side, it goes uncompressed as before.
- On Linux, the PC plays it with `pacat`, `pw-play` or `aplay` (in `pulseaudio-utils`, `pipewire-bin` or `alsa-utils`). With none of them, the PC says so and stops, rather than leave the phone sharing into nothing.
- Your phone goes quiet while its sound plays on the PC. Without `Elevated` it turns its media volume down to 0 and back up when you turn this off (if you turned the volume up yourself meanwhile, yours stays).
- When your phone's sound stops playing on the PC (turned off on the PC or the phone, or if the connection drops), NectarLink pauses media that was playing on the phone so it doesn't suddenly play from the phone's speaker, like unplugging headphones. Calls are not paused. Turn off **Pause when the sound stops playing on the PC** in the phone's **Settings › Sound and media** to let playback continue on the phone instead.
- Use **Volume** next to **Stop** in the phone's sharing banner to change the PC playback level. The chevron folds the slider, and the banner follows the PC's **Phone sound volume** slider and Android's cast volume.
- Opening the phone's mirror window takes over, since that brings the sound with the picture. Turn it off on the PC, or tap **Stop** on the phone.

### 4. Phone as Microphone

Your phone's microphone can stand in for a PC microphone in calls, recordings and games.

On Windows, set up a virtual audio cable once so other apps can hear the phone. In **Settings › Sound and media › Microphone for other apps**, choose **Set up**. NectarLink downloads [VB-CABLE](https://vb-audio.com/Cable/) from VB-Audio, checks that it's the package it knows and starts VB-Audio's setup. Approve the Windows administrator prompt, answer Windows if it asks about the driver, and restart your PC. If you already have the standard cable, choose **Manage** to use it.

- **VB-CABLE is donationware by VB-Audio**, and all donations are welcome. Using it at work needs a [license from VB-Audio](https://vb-audio.com/Services/licensing.htm).
- **Your speakers and microphone stay the default ones.** Windows can switch to the cable when it first appears, often after the restart. NectarLink switches back once, as long as it's running.
- **On Windows on ARM**, or if the download doesn't work, install VB-CABLE yourself from VB-Audio's website and restart your PC. NectarLink finds it.

1. On the PC, click **Mic** in **Phone controls** on the Home screen, or open **Settings › Sound and media** and click **Start** next to **Phone as microphone**.
2. On the phone, tap **Start** in the notification that asks. With **Start the camera and microphone without asking** on for that PC on its page in the phone's **Settings › Your devices** (`Elevated`), it starts right away. While it's on, the phone shows a notification with **Stop**.
3. Pick the phone in the app that should hear it:
   - **On Windows**, choose **NectarLink Microphone** in your call or recording app. Windows may add **(VB-Audio Virtual Cable)** or show **CABLE Output** or a name you chose. Check **Manage** for the current name. NectarLink sends the sound to **CABLE Input**. Keep your usual speakers as the Windows output because anything else sent to the cable goes to the microphone too. If the cable goes away while the microphone is on, NectarLink says so and plays into it again once it's back, never on your speakers instead.
   - **On Linux**, NectarLink adds a microphone named after your phone (`<phone> (NectarLink)`) through PipeWire or PulseAudio while it's on. Pick it in your app or in your desktop's sound settings. With [Starting the microphone with your apps](#starting-the-microphone-with-your-apps) on, it's always there, as `NectarLink Phone Microphone`.
4. Use **Microphone volume** to make it louder or quieter, and **Stop** on the PC or the phone to end it.

To remove a VB-CABLE that NectarLink installed, stop the microphone and choose **Manage › Remove VB-CABLE**. Confirm and approve the Windows administrator prompt, then restart. This removes the cable for every app on the PC, and the phone plays where it did before. One you installed yourself is removed in Windows **Settings › Apps › Installed apps**. Uninstalling NectarLink leaves VB-CABLE on the PC.

#### Starting the Microphone with Your Apps

On Windows and Linux, the phone's microphone can start by itself when an app opens the one it plays into: **NectarLink Microphone** or **CABLE Output** with VB-CABLE, or `NectarLink Phone Microphone` on Linux. Turn on **Start when an app opens the microphone** in PC **Settings › Sound and media** (off by default). It needs a virtual audio cable or virtual microphone as the **Output**, since apps can't record from speakers.

- It starts once an app has recorded for two to three seconds, so a page that only asks for permission doesn't turn it on. Until the phone's microphone is on, the app hears silence.
- It stops about ten seconds after the last app closes the microphone.
- **The phone still decides.** It shows the same request as **Start**, and the microphone starts when you tap it, or right away with **Start the camera and microphone without asking** on for that PC (`Elevated`). The **Stop** notification and Android's microphone dot show as always.
- When the phone loses its connection for a moment, its microphone starts again as soon as it's back, as long as the app still records. If the phone asks first, it asks again.
- A microphone you started yourself isn't stopped. One you stop, on the PC or the phone, or a request you decline, isn't started again until the app closes the microphone and opens it anew.
- It uses the phone chosen under **Phone** in **Settings › Sound and media**, or the one whose microphone you started last, and no other: while that phone is away, nothing starts. Until there is one, it's the first connected phone that allows its microphone. Bluetooth alone isn't enough.
- An app that listens all the time, such as voice control, keeps the phone's microphone on while it's set to this one. Pick another microphone in that app, or as the system's default. Windows' own sound settings can count as an app too while they show the microphone's level.

### 5. Voice Recorder: Record on Phone, Save on PC

Use your phone's microphone to record voice notes, interviews, or meeting memos that transfer straight to your PC in the audio format you prefer:

1. On your phone, tap **Record** on the Android Home screen and tap **Start recording**.
2. While recording, a live level meter shows your microphone input, and recording continues cleanly in a foreground service even if you turn your phone's screen off.
3. Tap **Pause** and **Resume** as needed. To flag an important moment while recording, type an optional label and tap **Add marker** to record a timestamped marker.
4. When you finish and tap **Send**:
   - If your PC is online, the recording transfers immediately and lands in your chosen recordings folder (`Downloads\Nectarlink` or `Documents\Nectarlink Recordings` by default).
   - If you chose **MP3**, **WAV**, or **FLAC** in PC **Settings › Files › Voice recordings** (instead of the default **M4A**), your PC automatically converts the audio file upon arrival.
   - If you added markers during the recording, NectarLink writes a companion `<filename>.markers.txt` file right beside the audio file listing every marker's timestamp and label.
   - If your PC is offline when you finish recording, the voice note stays saved on your phone and is sent automatically as soon as your PC reconnects.
   - If the app is closed while recording (Android ended it, or the battery ran out), the next start brings back what was recorded until then. It waits in the list; tap **Send** to send it.
   - **Delete** can be undone for a few seconds.

## What the Options Do

- **Stream PC audio to phone** (`Settings › Sound and media` on PC, default: **Off**): Streams real-time Windows system audio to your connected phone.
- **Pause when the sound stops playing on the PC** (`Settings › Sound and media` on phone, default: **On**): Pauses media playing on your phone when its sound stops playing on the PC or the connection drops, so it doesn't keep playing from the phone's speaker. Calls are not paused.
- **Mute this PC while a phone plays its sound** (`Settings › Sound and media` on PC, Windows and Linux, default: **On**): Mutes the PC's speakers while a phone plays its sound and puts them back afterwards. It applies to **Phone as speaker**, **Play on phone** and **Sound on phone**.
- **Boost sound for phone speakers** (`Settings › Sound and media` on PC, default: **Off**): More bass, treble and loudness in the PC's sound, for a phone's own speaker.
- **Media during calls** (`Settings › Calls` on PC, default: **Pause**): Pauses PC media, lowers this PC's volume, or does nothing while your phone rings or is in a call, and puts it back when the call ends. **Not for calls my phone keeps quiet** (default: **On**) leaves it alone while a call rings that Do Not Disturb, vibrate or silent keeps quiet on the phone.
- **Phone as microphone** (`Settings › Sound and media` on PC, and **Mic** in Home's **Phone controls**): **Start** asks the phone for its microphone. **Output** picks where its sound plays: a virtual audio cable's input (picked by itself when there is one), or speakers to listen in.
- **Microphone volume** (`Settings › Sound and media` on PC): How loud the phone's microphone plays. Phones come in quieter than a headset, so it starts at 150%.
- **Virtual camera add-on** (`Settings › Camera` on PC): Registers or removes the `NectarLink Webcam` virtual camera on Windows (Media Foundation on Windows 11, DirectShow on Windows 10), or on a Mac installs or removes the `NectarLink Webcam` camera extension (needs a signed copy of NectarLink). On Linux it loads the `v4l2loopback` driver with a `NectarLink Webcam`, now and at every start. If another app's virtual camera (OBS, for one) already uses the driver, NectarLink's is added beside it, or after a restart; NectarLink never feeds another app's camera.
- **Source** (`Settings › Camera` on PC, default: **Camera**): Picks what streams to `NectarLink Webcam`: **Camera**, **Phone screen** (when **Screen mirroring** is on for the selected phone), **Video file** (Windows), or **PC window** (Windows and Linux X11).
- **Phone** (`Settings › Camera` on PC, shown when multiple phones are paired and a phone source is selected): Selects which paired phone is used for the webcam.
- **Camera** (`Settings › Camera` on PC, default: **Back**, shown for **Camera** source): Selects the **Back** or **Front** phone lens.
- **Video file** (`Settings › Camera` on PC, shown for **Video file** source): Picks the local video file to loop into the webcam.
- **Window** (`Settings › Camera` on PC, shown for **PC window** source): Picks an open desktop window to stream, with a **Refresh** button to update the list.
- **Mirror image** (`Settings › Camera` on PC, default: **Off**): Flips the webcam video horizontally.
- **Resolution** (`Settings › Camera` on PC, default: **720p**): Selects **720p**, **1080p**, or **4K** (`2160p`) webcam output.
- **Voice recordings** (`Settings › Files` on PC, default format: **M4A**): Sets the destination folder (**Choose folder** / **Reset**; a folder that can't take files isn't saved, and NectarLink says why) and output format (**M4A**, **MP3**, **WAV**, or **FLAC**) for incoming voice recordings.
- **Take photo / Scan document shortcuts** (`Settings › Shortcuts and rules` on PC, defaults: `Ctrl+Alt+C` and `Ctrl+Alt+D`): Global shortcuts for a photo or a scan with the phone.

## Data and Privacy

- **Explicit camera consent on the phone**: A paired PC can never open your phone's camera unless you allowed it. Whenever you click **Start webcam** or ask for a photo or scan from the PC, your phone displays a notification requiring a physical tap on the phone before the camera opens, unless you turned on **Start the camera and microphone without asking** for that PC (webcam and microphone only). While streaming, Android's green camera privacy indicator and NectarLink's persistent **Streaming camera to `<PC>`** notification remain visible on your phone with a one-tap **Stop** button.
- **Shared memory isolation**: On Windows, decoded webcam frames are passed to the Media Foundation virtual camera DLL through shared memory. On Windows 11 each camera has its own, with a random name, that only your account and Windows' camera service can open. On Windows 10 it belongs to your sign-in session (`Local\NectarlinkVcamFrame_v2`). Frame sizes are checked against 3840 x 2160 before anything is copied, and other Windows accounts can't read the feed.
- **Temporary camera cache**: Temporary photos and scans on the phone are stored in the app's private cache and deleted automatically within 24 hours (or immediately via **Settings › Storage and privacy › Photo thumbnails and camera cache › Clear**).

## Limits

- **4K Webcam Hardware Support**: 4K (`3840 x 2160`) webcam streaming requires a phone camera sensor and hardware encoder that support 4K 30 fps output, plus sufficient Wi-Fi or USB bandwidth. If a phone camera only supports up to 1080p, it streams at its highest supported resolution.
- **8-Bit SDR Webcam Pipeline**: The webcam pipeline uses 8-bit SDR color (`NV12` / `RGB32` Media Foundation media types) for broad compatibility across Zoom, Teams, Meet, Chrome, and OBS; 10-bit HDR video is not used.
- **Platform availability for local webcam sources**: **Video file** works on Windows (via Media Foundation), not on Linux or macOS. **PC window** works on Windows and Linux X11 sessions (not Wayland or macOS yet). Individual browser tab capture is not built in; share the browser window with **PC window** instead.
- Windows asks for administrator approval when you register or remove the virtual camera add-on. The preview inside NectarLink runs with standard user permissions.
- **Requests expire**: If you trigger **Take photo** or **Scan document** while your phone is offline, the queued request expires after **2 minutes** so your phone does not unexpectedly prompt for a photo hours later.
