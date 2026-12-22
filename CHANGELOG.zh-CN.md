# 更新内容（简体中文）

The lines of What's new in Simplified Chinese. Write the Chinese under its
English line, indented by two spaces, as plain text on one line: no `**`,
backticks or links, no full stop, and at most 48 characters. Leave the English
line as it is; the apps find the Chinese by it. A line without Chinese shows
in English. Names of features and settings are the ones the app shows in
Chinese ([docs/translating.md](docs/translating.md)). The whole entry behind a
line is in [CHANGELOG.md](CHANGELOG.md).

`python .github/scripts/whats_new_zh.py --update` adds the lines that are
missing.

## 0.1.8

### New

- What's new is in Simplified Chinese
- Setup on the phone moves on by itself
- A calmer Home
- Choose what each PC can use on your phone
- Answer, silence or decline a ringing call from Home and Calls
  可在首页和通话页接听、拒接来电或关闭铃声
- Animations move at your screen's refresh rate
- Choose what to share while you set up
- Smaller phone updates
- A new Home on the phone
- The Timeline and Clipboard history have pages of their own on the phone
  手机上的 Timeline 和剪贴板历史记录有了各自的页面
- Swipe back on the phone to see where you're going
- Make your own trigger-action rules
- Limit an AI agent to the devices you choose
- Hide pages from the sidebar
  可在侧边栏中隐藏页面
- Reduce motion inside NectarLink
  可单独为 NectarLink 减弱动态效果
- Hide the tray icon
  可隐藏托盘图标
- Move an app's voice chat to your PC
- Open a text or call from the notification list in NectarLink
- Your PC's mouse and keyboard can go over to a Mac
- Reorder the page buttons in the sidebar
- Use a controller attached to your phone on the PC, and hide on-screen controls
- Bring NectarLink back if your phone closes it in the background
- Drag with the left mouse button to scroll the phone's screen
- Choose how long to push against the screen edge before the mouse moves over
- Choose where along the screen edge the mouse crosses to a device beside this PC
- Rotate photos in the PC photo viewer
- A right-click menu on Nectar Island
- Images you copy on your phone sync to your PC automatically
- Pause phone media when its sound stops playing on the PC
- Ignore patterns and dotfile control for synced folders
- Pending sends move to the top-right sync icon, with an offline retry limit
- Send a Shelf clip to any device from a pinned Send button or per-device drop zones
- Double-click a Shelf clip to paste it straight into the active window
- Save copied images on your phone
- See what's waiting on the app's icon
- See your PC's webcam on your phone
- Start the webcam and switch its source from Home
- Share folders and text by QR code
- Drag files and folders out of the phone's Files view
- Share the PC's screen to the phone at 1440p and 90 fps
- Reorder pinned clips in every Shelf filter
- Collapse and expand the Shelf's Pinned section
- Hide apps from the Apps page
- Incognito for a while
- Export and import your settings

### Changed

- The call card says why there's no On PC button
- Fewer questions on the phone
- Going back to 0.1.7 needs a copy of your data
- Choose which devices see this PC's folders
- Files from your phone open read only
- NectarLink asks which device gets what you share from another app
- Questions from your devices come one at a time
- Your PC always shows when a phone is viewing its screen or webcam
- Pairing from a link compares a code on both devices
- While you're away from a PC, new texts, calls and photos stay on your phone too
- Click a Deck tile to run it
- The mirror window has one short toolbar
- Bloom's surfaces are easier to tell apart
- The Messages badge counts conversations
- The sound boost for phone speakers is a setting
- NectarLink lets go of the memory of large pages
- New installs start with the Bloom theme
- Trigger-action rules can be for one phone
- Lock on disconnect waits
- NectarLink asks before sending to a LocalSend device without encryption
- A device that removed yours now says so
- The lock screen tile speaks all the app's languages
- The Shelf uses pointing-hand and grab cursors for clips and pin handles
- Updated background battery steps for Infinix, Tecno and itel phones
- The PC's screen on the phone has its controls as icons under the picture

### Fixed

- Closing a mirror window on Windows no longer clicks what's under it
- On Linux and macOS, NectarLink keeps running when the terminal it was started from closes
- Accented letters typed in a phone's window stay in order
- "Ask before sharing my screen" stays on for a PC you pair again
- Renaming a phone no longer starts a second photo backup folder
- Started without a display on Linux, the app says so
- The press highlight on the phone's Home cards has room around the title
- Files in a phone's folder that Windows calls corrupt are made again
- With Flex mode off, app windows use the phone's own size and density
- USB only takes hold at once when it's on only on the phone
- With two PCs connected, the phone's Home shows the same one at every start
- A phone near its PC moves off Bluetooth right away
- Folder sync never overwrites or deletes a file it couldn't check
- Synced folders that would mix are refused or paused
- A reinstalled phone keeps its synced folders and photo backup
- Files stay on the PC when there's no Recycle Bin for them
- Dragging a photo out gives the full photo
- Sound and the call microphone carry on
- Find my PC is heard on a muted PC
- Recording a mirrored phone goes on in a second file when you turn it
- The volume buttons change the phone's loudness while it's the PC's speaker
- Copying the same text again sends it again
- A game controller drives the phone only while its window is in front
- With a phone beside the PC, keys follow the keyboard layout in use
- The device you pick on the PC stays selected
- The camera window says when the picture stopped and why
- Keys held while your PC hangs no longer all run when it's back
- A recording on the phone survives the app being closed
- Closing a PC video right after seeking no longer freezes the phone app
- The volume buttons turn slides only in Presentation
- Unplugging headphones mutes the PC's sound on your phone
- A photo or scan your PC didn't get is kept on the phone
- Your PC stops waiting when you decline its webcam request
- The phone's rotation and speaker volume come back after mirroring
- Another paired PC is no longer taken for your phone
- Files saved in a phone's folder in File Explorer always reach the phone
- Deleting in Files needs a second press of its own
- The phone's folder keeps answering during big copies on Linux
- Elevated starts more reliably
- Touches and keys from your PC keep working
- Saying no to a permission stays a no
- Saving over a file in a folder you picked on the phone keeps the old file
- The phone says when a received file can't be saved to Downloads
- Phone updates wait for Wi-Fi and a quiet moment
- With the screen off, your phone looks less often for a PC that's off
- Files you get from your PC show their progress and can be cancelled
- Files another app shares through NectarLink are saved on the PC
- Widget buttons are easier to tap
- Shortcuts from your phone press the right key on a Mac
- A Mac checks that it really locked
- The Mac app follows the system while it runs
- NectarLink says when macOS keeps it from reading what you copy
- Copied pictures and screenshots are much smaller on Linux and Mac
- Pictures with #, % or ? in their name show again
- Problem reports kept for later are really sent
- Report a problem keeps what you're writing
- Your reports shows the team's answers and your own replies
- Share by QR code says when nothing is shared
- Clearing the Timeline no longer deletes chat messages
- Files can be attached in a chat with a connected PC
- NectarLink connects right away on Linux PCs without Bluetooth
- On Wayland, Settings shows your desktop's own shortcut keys
- Replies go to the right chat
- Big transfers resume without starting over
- Copying a large picture no longer freezes the window
- QR code links stay open while files are still coming
- One broken file no longer stops a LocalSend transfer
- Text backups ask again for pictures they missed
- Find phone in the tray no longer rings another PC
- If the system can't open this PC's key
- An update that can't be installed no longer reopens the app again and again
- Instant Hotspot works on Windows 11 with location turned off
- Start with Windows shows as off
- A phone app's desktop shortcut no longer replaces the PC's own
- Unmuting a phone brings back its own volume
- Setup says so when a file was in use
- Files show as pictures only when they are
- Apps opens at the top again
- Phone notifications reach your PC again on phones that don't connect NectarLink's notification access
- Control PC's touchpad no longer stops moving the pointer until the phone app restarts
- The PC app no longer crashes on Windows when a file picker opens a second time
- The phone app no longer runs out of memory after you copy pictures
- The media tray icon has a menu of its own on Linux
- Start at login works on Hyprland, sway and other Linux window managers
- NectarLink uses less memory on Linux
- Nectar Island works on Hyprland without layer-shell
- Messages shows which SIM a text goes out on by name
- One device leaving no longer cuts off another device's control of the PC
- A link you send to a paired device opens once
- The Linux installer adds the libraries Qt needs to open a window
- App windows now match your PC's display scaling and window pixels
- The phone's Desk clock reads correctly in Arabic, Hebrew, Persian and Urdu
- Mirroring your phone's screen no longer raises the phone's own volume to 100%
- LocalSend nearby explains missing paired devices and drops devices that are gone
- Typing with an input method and pasting into app windows work while the phone is locked
- A cancelled transfer stays cancelled
- Answers to a problem report you sent keep reaching the app
- Nectar Island stays centred after a screen size change
- The phone's pointer no longer freezes and flies around when crossing over on phones that can't report where it is
- Paused players stay switchable on Nectar Island
- Agents can copy big phone files to the PC
- The phone app no longer stops responding when mobile signal changes on some phones
- Problem-report logs keep useful activity instead of repeating network warnings
- Unplugging a USB cable while on Wi-Fi keeps the connection up
- Problem reports reach us on networks that block Cloudflare's workers.dev
- Clean text in the Fluent sidebar over Mica and Acrylic
- The phone entry in the sidebar stays visible in short windows
- Large phone file selections send without hitting the 10 GB copy cap, and queue refusals stay visible
- Incoming transfers and Photos saves check free space on the save folder's drive
- The Mac virtual camera shows the phone's video, full-frame in portrait
- Nectar Island stays in its place during calls
- App windows say when the phone refuses their taps
- Typing from the PC into a text box that won't take Assist's text pastes it instead
- The Wireless debugging pairing notification stays on its own
- Call sound on PC holds on more phones
- Another try for the PC's mic in calls on MediaTek phones
- The phone app no longer closes when a Bluetooth link drops as it opens
- The screen comes back at its brightness on ColorOS after Turn phone screen off
- Folder sync updates files on the phone again
- The phone app no longer closes over an unusual notification
- Clicks on the PC's taskbar from the phone
- Home shows how a device is connected right away
- Phone notifications keep their icons, and stay on the phone once you walk away
- Phone screen mirroring no longer stays frozen after using the phone's own screen recorder
- Screen mirroring no longer asks to continue when asking is off and Elevated is running
- Home remembers which device you picked
- The phone says when the PC is on its hotspot
- Fewer sudden closes on Windows while sharing the PC's screen with NVIDIA graphics
- Type on phone no longer keeps the placeholder
- Open and Show in folder work for photos saved to your gallery folder
- AI agents can't pin or delete clips they aren't allowed to see
- Folder sync stays inside the synced folder
- Stopping a mirror with Elevated stays stopped
- Elevated connects again after pairing on Android 17
- Esc closes only what's on top
- The phone's webcam state stays right after you stop or switch it
- Live notifications keep their pace
- Saving files from the phone never overwrites or writes through a link
- Crash reports say more
- On Linux laptops, the NVIDIA graphics card can stay asleep while you use the webcam, mirroring or screen sharing
- Copying a file from the phone's storage notices when the file changed
- Phone notifications for transfers, links and PC media show even before NectarLink's service starts
- Files queued over Bluetooth wait for Wi-Fi or a cable instead of failing
- Phone folders whose name has a | in it stay listed
- The queue count leaves out a file that's already sending
- Agents can search text and chat conversations
- PC media plays again after a call more reliably
- A text sent from the PC goes into the conversation its number already has
