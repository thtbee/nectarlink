// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The settings themselves. A new row in Settings gets a line here, in its
//! section's place; `tests.rs` says which one is missing.
//!
//! `words` are what people type for a row that isn't in its title, in phrases
//! with commas between them. Nobody sees them, but they're translated, so
//! each language can have its own. `english` is for names and terms that are
//! the same everywhere, or not worth translating: English finds a row in any
//! language. Leave both out when the title says it all.

use super::{LINUX, MAC, Section, Setting, WINDOWS, noop, row, section};

pub(super) const SECTIONS: &[Section] = &[
    section("devices", "Devices", "Paired devices, this PC's name and hotspots")
        .words(noop!("SettingsSearch", "unpair, remove phone, forget device, disconnect")),
    section("permissions", "Permissions", "What your devices and this PC allow")
        .english("access, allow, Assist, Elevated, Shizuku"),
    section("install_phone", "Install on a phone", "The phone app, over a USB cable")
        .english("APK, Android app, set up phone"),
    section("calls", "Calls", "Answer and place calls on this PC"),
    section("messages", "Messages", "Texts and chats, read and reply").english("SMS, texts, RCS"),
    section("notifications", "Notifications", "Both ways, quiet times and battery alerts")
        .words(noop!("SettingsSearch", "pop-ups, banners, alerts")),
    section("photos", "Photos", "Recent photos and backup")
        .words(noop!("SettingsSearch", "pictures, gallery, camera roll")),
    section("files", "Files", "Both ways, folder sync and sending")
        .words(noop!("SettingsSearch", "transfers, share files, downloads")),
    section("clipboard", "Clipboard", "Copy on one device, paste on another")
        .words(noop!("SettingsSearch", "copy and paste")),
    section("screen", "Screen", "Mirroring, app windows and sharing this PC")
        .words(noop!("SettingsSearch", "mirroring, cast, screen share")),
    section("camera", "Camera", "Webcam, photos and scans")
        .words(noop!("SettingsSearch", "webcam, video calls, Zoom, Teams")),
    section("sound", "Sound and media", "Media controls, phone sound and the microphone")
        .words(noop!("SettingsSearch", "audio, music, speakers, volume")),
    section("control", "Control", "Both ways: mouse, keyboard and Deck")
        .words(noop!("SettingsSearch", "mouse, keyboard, remote control, touchpad")),
    section("lock_wake", "Lock, unlock and wake", "From your phone, with your fingerprint")
        .words(noop!("SettingsSearch", "fingerprint, sign in, sleep, Wake-on-LAN")),
    section("appearance", "Appearance", "Theme, mode, size and layout").english("look, design, personalize"),
    section("general", "General", "Language, startup, tray and Nectar Island"),
    section("shortcuts", "Shortcuts and rules", "Hotkeys and automations")
        .words(noop!("SettingsSearch", "hotkeys, keyboard shortcuts, key bindings, automation")),
    section("agents", "AI agents", "Assistants that use your devices")
        .english("MCP, Claude, ChatGPT, assistant"),
    section("storage", "Storage and privacy", "History, caches and what leaves this PC")
        .words(noop!("SettingsSearch", "disk space, data, delete")),
    section("connection", "Connection", "Doctor, network, API and logs")
        .words(noop!("SettingsSearch", "Wi-Fi, internet, firewall, can't connect")),
    section("updates", "Updates", "Checks, channel and what's new").english("new version, upgrade"),
    section("help", "Help and about", "Report a problem, guides and community")
        .english("support, contact, version"),
];

const PC: u8 = WINDOWS | LINUX;

pub(super) const SETTINGS: &[Setting] = &[
    // ---- Devices ----
    row("devices", "Pin to the sidebar").with_device(),
    row("devices", "Join this phone's hotspot")
        .with_device()
        .words(noop!("SettingsSearch", "tethering, mobile hotspot, share internet")),
    row("devices", "Share Wi-Fi").with_device().english("WLAN, WPA, password"),
    row("devices", "Bluetooth only").with_device().on(PC).english("no Wi-Fi, without internet"),
    row("devices", "Mirroring and control: only while near").with_device(),
    row("devices", "Pair a new device")
        .words(noop!("SettingsSearch", "add phone, connect phone, QR code, new device")),
    row("devices", "This PC's name").words(noop!("SettingsSearch", "rename computer, device name")),
    // ---- Permissions ----
    row("permissions", "Power level").from("PermissionsSection").with_device(),
    // ---- Calls ----
    row("calls", "Talk through this PC")
        .with_device()
        .words(noop!("SettingsSearch", "call audio, headset, speakerphone")),
    row("calls", "Contacts").with_device().words(noop!("SettingsSearch", "address book, phone book")),
    row("calls", "Media during calls").from("CallMediaRows").english("pause music, lower volume"),
    row("calls", "Not for calls my phone keeps quiet")
        .from("CallMediaRows")
        .words(noop!("SettingsSearch", "DND, silent, focus"))
        .english("vibrate"),
    row("calls", "Microphone for calls").on(WINDOWS | MAC),
    row("calls", "Speaker for calls")
        .on(WINDOWS | MAC)
        .words(noop!("SettingsSearch", "call audio, headset, speakerphone")),
    row("calls", "Test call audio"),
    row("calls", "Also use the Mac's Contacts").on(MAC).english("names, pictures, suggestions"),
    // ---- Messages ----
    row("messages", "Back up texts and calls").with_device().english("SMS backup, export messages"),
    row("messages", "Back up contacts").with_device().english("vCard, export contacts"),
    row("messages", "Sync read state with the phone").words(noop!("SettingsSearch", "mark as read, unread")),
    row("messages", "Show chat apps in Messages").english("WhatsApp, Telegram, Signal"),
    row("messages", "Texts and calls backup")
        .key("texts-backup")
        .with_device()
        .english("SMS backup, export messages"),
    row("messages", "Contacts backup").key("contacts-backup").with_device().english("vCard, export contacts"),
    // ---- Notifications ----
    row("notifications", "Quiet while this PC is locked"),
    row("notifications", "Don't receive while this PC is locked"),
    row("notifications", "Notification sound").words(noop!("SettingsSearch", "mute, silent, ringtone")),
    row("notifications", "Pop-ups that stay")
        .key("own-popups")
        .english("own pop-up, longer, until closed, popup time, duration"),
    row("notifications", "How long they stay").on(PC).english("pop-up time, duration, until closed"),
    row("notifications", "Media during notification sounds").english("pause music, lower volume"),
    row("notifications", "Don't receive while your phone is away"),
    row("notifications", "Keep pop-ups paused after a restart"),
    row("notifications", "Follow the phone's Do Not Disturb")
        .words(noop!("SettingsSearch", "DND, silent, focus")),
    row("notifications", "Open texts and calls here"),
    row("notifications", "Badge counts").english("unread, number, red dot"),
    row("notifications", "Badge on the app icon").english("unread, number, red dot"),
    row("notifications", "Quiet hours").on(WINDOWS).words(noop!("SettingsSearch", "DND, silent, focus")),
    row("notifications", "Forward PC notifications"),
    row("notifications", "Battery alerts")
        .words(noop!("SettingsSearch", "charging, low battery, full battery")),
    row("notifications", "Low battery at"),
    row("notifications", "Full charge target"),
    row("notifications", "Disconnect alerts").english("connection lost"),
    // ---- Photos ----
    row("photos", "Photo backup").words(noop!("SettingsSearch", "camera upload, sync photos")),
    row("photos", "Back up everything again").with_device(),
    row("photos", "Include videos").with_device(),
    // ---- Files ----
    row("files", "Show the phone in File Explorer")
        .on(WINDOWS)
        .with_device()
        .words(noop!("SettingsSearch", "drive, browse phone storage")),
    row("files", "Show the phone in Finder")
        .on(MAC)
        .with_device()
        .words(noop!("SettingsSearch", "drive, browse phone storage")),
    row("files", "Show the phone in the file manager")
        .on(LINUX)
        .with_device()
        .words(noop!("SettingsSearch", "drive, browse phone storage")),
    row("files", "Voice recordings").english("voice memo, recorder"),
    row("files", "Open links from this phone").with_device().english("web page, browser"),
    row("files", "Open links from this PC").with_device(),
    row("files", "See this PC's folders").with_device(),
    row("files", "Remote PC file access").with_device(),
    row("files", "File Explorer Send to")
        .on(WINDOWS)
        .words(noop!("SettingsSearch", "right-click menu, context menu")),
    row("files", "File manager Send to")
        .on(LINUX)
        .words(noop!("SettingsSearch", "right-click menu, context menu")),
    row("files", "Finder Send to").on(MAC).words(noop!("SettingsSearch", "right-click menu, context menu")),
    row("files", "Screen-edge file drop").english("drag and drop"),
    row("files", "Drop edge").on(WINDOWS),
    row("files", "Save received files in").words(noop!("SettingsSearch", "download folder, save location")),
    row("files", "Show the phones' folders in")
        .on(LINUX)
        .words(noop!("SettingsSearch", "drive, browse phone storage")),
    row("files", "Open files shared from the phone"),
    row("files", "Copy received files"),
    row("files", "LocalSend on local network").english("AirDrop, nearby share"),
    row("files", "Synced folders").english("folder sync, two-way"),
    row("files", "Check synced folders every"),
    row("files", "Sync on Wi-Fi only").words(noop!("SettingsSearch", "mobile data, save data")),
    row("files", "Your PC in your pocket").english("shared folders, browse this PC"),
    // ---- Clipboard ----
    row("clipboard", "Sync clipboard").words(noop!("SettingsSearch", "copy and paste")),
    row("clipboard", "Keep trying to send to offline devices for"),
    row("clipboard", "Clipboard follows control").english("send clipboard to phone"),
    row("clipboard", "Suggest clipboard actions"),
    row("clipboard", "Copy one-time codes").english("OTP, 2FA, verification code"),
    row("clipboard", "Clear copied codes").english("OTP, 2FA, verification code"),
    row("clipboard", "Sync copied passwords").on(PC),
    row("clipboard", "Smaller photos for apps that need PNG").on(LINUX).english("JPEG, picture size"),
    row("clipboard", "Incognito mode").english("private, pause history"),
    row("clipboard", "Move a copied item to the top"),
    row("clipboard", "Maximum saved clips"),
    row("clipboard", "Keep clipboard history for"),
    row("clipboard", "Apps kept out of clipboard history").from("ClipboardExcludedAppsRow").on(WINDOWS),
    row("clipboard", "Paste clip on double-click").english("restore clipboard"),
    row("clipboard", "Close Shelf after copying"),
    row("clipboard", "Close Shelf after leaving it"),
    row("clipboard", "Show which device each clip came from"),
    row("clipboard", "Open Shelf at screen edge").on(WINDOWS),
    row("clipboard", "Screen edge").on(WINDOWS),
    row("clipboard", "Trigger position").on(WINDOWS),
    row("clipboard", "Trigger height").on(WINDOWS),
    row("clipboard", "Trigger thickness").on(WINDOWS),
    row("clipboard", "Edge indicator").on(WINDOWS),
    // ---- Screen ----
    row("screen", "Screen mirroring")
        .with_device()
        .words(noop!("SettingsSearch", "cast, scrcpy, phone screen")),
    row("screen", "Share PC screen to phone").on(PC).with_device(),
    row("screen", "Share this PC's screen").on(PC).with_device(),
    row("screen", "Keep phone screen off").with_device(),
    row("screen", "Mirror quality").words(noop!("SettingsSearch", "resolution, bitrate, blurry")),
    row("screen", "Frame rate").english("FPS, smooth, lag"),
    row("screen", "Enter sends messages"),
    row("screen", "Right-click is a long press"),
    row("screen", "Real mouse in apps").english("hover, right-click, pointer"),
    row("screen", "Phone's desktop in a window").with_device().english("Samsung DeX, desktop mode"),
    row("screen", "Toolbar in mirroring and app windows"),
    row("screen", "Toolbar layout"),
    row("screen", "Toolbar beside the picture"),
    row("screen", "Resolution").on(PC),
    row("screen", "Frame rate").key("pc-screen-frame-rate").on(PC).english("FPS, smooth, lag"),
    row("screen", "Choose the shared screens again").on(LINUX).english("Wayland"),
    row("screen", "Turn off the extra monitor when it isn't used")
        .on(WINDOWS)
        .english("virtual display, second screen, VDD"),
    // ---- Camera ----
    row("camera", "Webcam").with_device(),
    row("camera", "Share PC webcam to phone").on(LINUX).with_device(),
    row("camera", "Virtual camera add-on"),
    row("camera", "Source"),
    row("camera", "Phone").with_device(),
    row("camera", "Video file"),
    row("camera", "Window"),
    row("camera", "Mirror image").english("flip camera"),
    row("camera", "Resolution"),
    row("camera", "Flashlight on with the back camera").english("torch, light"),
    row("camera", "Start when an app opens the camera").on(WINDOWS),
    // ---- Sound and media ----
    row("sound", "Media controls").with_device().english("play, pause, music, Spotify"),
    row("sound", "Phone as microphone").english("mic, voice"),
    row("sound", "Phone").with_device(),
    row("sound", "Start when an app opens the microphone").on(PC),
    row("sound", "Now playing time"),
    row("sound", "Play one at a time").english("pause music"),
    row("sound", "Plain Now playing").english("album art, cover"),
    row("sound", "Player order").on(PC),
    row("sound", "Now playing layout"),
    row("sound", "Skip by").english("seek, rewind, fast forward, seconds"),
    row("sound", "Active player at bottom"),
    row("sound", "Show Open app button"),
    row("sound", "Stream PC audio to phone")
        .words(noop!("SettingsSearch", "phone as speaker, headphones"))
        .english("listen"),
    row("sound", "Boost sound for phone speakers").words(noop!("SettingsSearch", "louder, volume")),
    row("sound", "Mute this PC while a phone plays its sound").on(PC),
    row("sound", "Phone sound buffer").words(noop!("SettingsSearch", "audio delay, latency, stutter")),
    row("sound", "Microphone for other apps")
        .on(WINDOWS)
        .english("VB-CABLE, virtual microphone, input level"),
    row("sound", "Microphone volume").english("mic, louder"),
    row("sound", "Ring sound").words(noop!("SettingsSearch", "ringtone, find phone")),
    row("sound", "Show what's playing in Discord")
        .from("DiscordPresenceRow")
        .english("Rich Presence, status"),
    row("sound", "Show the song's cover").from("DiscordPresenceRow"),
    // ---- Control ----
    row("control", "Remote mouse, keyboard and Deck")
        .on(PC)
        .with_device()
        .words(noop!("SettingsSearch", "touchpad, remote control")),
    row("control", "Remote mouse and keyboard")
        .on(MAC)
        .with_device()
        .words(noop!("SettingsSearch", "touchpad, remote control")),
    row("control", "Run Deck shell commands").on(PC).with_device().english("terminal, script"),
    row("control", "Phone controls").with_device(),
    row("control", "Answer administrator prompts from the phone")
        .on(WINDOWS)
        .with_device()
        .english("UAC, admin"),
    row("control", "Beside this PC").on(WINDOWS | MAC).with_device().words(noop!(
        "SettingsSearch",
        "share mouse, second screen, Universal Control, monitors, crossing zone"
    )),
    row("control", "Zone height").on(WINDOWS | MAC).with_device(),
    row("control", "Zone width").on(WINDOWS | MAC).with_device(),
    row("control", "Edge delay").on(WINDOWS | MAC).with_device(),
    row("control", "Keys on that Mac").on(WINDOWS).with_device(),
    row("control", "Drag with left button to scroll").on(WINDOWS | MAC).with_device(),
    row("control", "Keys on that PC").on(MAC).with_device(),
    row("control", "Hide the PC pointer while it's on the phone").on(WINDOWS | MAC).with_device(),
    row("control", "Hide this PC's pointer while it's on that PC").on(WINDOWS | MAC).with_device(),
    row("control", "Keep the mouse on this PC")
        .on(WINDOWS | MAC)
        .with_device()
        .english("local mode, lock mouse"),
    row("control", "Mouse and keyboard permission").on(MAC).english("Accessibility"),
    row("control", "OBS Studio").english("streaming, recording"),
    // ---- Lock, unlock and wake ----
    row("lock_wake", "Lock, sleep and wake PC").with_device(),
    row("lock_wake", "Unlock this PC with the phone")
        .on(PC)
        .with_device()
        .words(noop!("SettingsSearch", "fingerprint, sign in, password"))
        .english("Microsoft account, PIN, Windows Hello"),
    row("lock_wake", "Wake from your phone")
        .on(PC)
        .words(noop!("SettingsSearch", "Wake-on-LAN, WoL, turn on PC")),
    // ---- Appearance ----
    row("appearance", "Theme")
        .choices(&["Hive", "Bloom", "Glass", "Graphite", "Fluent"])
        .words(noop!("SettingsSearch", "skin, style, look")),
    row("appearance", "Mode")
        .choices(&["Light", "Dark"])
        .words(noop!("SettingsSearch", "dark mode, light mode, dark theme, night mode")),
    row("appearance", "App size").words(noop!("SettingsSearch", "zoom, scale, bigger, DPI")),
    row("appearance", "Text size").words(noop!("SettingsSearch", "font size, bigger text, larger")),
    row("appearance", "Font").english("typeface"),
    row("appearance", "Text").on(PC).choices(&["Sharp", "Smooth"]).english("ClearType, blurry text"),
    row("appearance", "Reduce motion").words(noop!("SettingsSearch", "animations, effects")),
    row("appearance", "Match the screen's refresh rate").english("animations, Hz, 120 Hz, smooth"),
    row("appearance", "System title bar").on(LINUX).english("window decorations, KWin, close button"),
    row("appearance", "Color").words(noop!("SettingsSearch", "accent color, wallpaper color")),
    row("appearance", "Phone picture").from("PhonePictureRow").english("device image, wallpaper"),
    row("appearance", "Backdrop").on(WINDOWS).english("transparency, blur, acrylic"),
    row("appearance", "Animated comb"),
    row("appearance", "Pure black (AMOLED)").english("OLED, black theme"),
    row("appearance", "Mica backdrop").on(WINDOWS).english("transparency, blur, acrylic"),
    row("appearance", "Settings layout").choices(&["Sidebar", "One page"]),
    row("appearance", "Home layout").english("cards, customize Home, widgets"),
    row("appearance", "Sidebar pages").words(noop!("SettingsSearch", "hide page, reorder pages, menu")),
    // ---- General ----
    row("general", "Language").words(noop!("SettingsSearch", "translation, change language")),
    row("general", "Start with Windows")
        .on(WINDOWS)
        .words(noop!("SettingsSearch", "autostart, startup, boot")),
    row("general", "Start at login")
        .on(MAC | LINUX)
        .words(noop!("SettingsSearch", "autostart, startup, boot")),
    row("general", "When closing the window")
        .from("CloseChoiceRow")
        .words(noop!("SettingsSearch", "minimize to tray, run in background")),
    row("general", "Hide tray icon").on(PC).english("system tray, notification area"),
    row("general", "Hide menu bar icon").on(MAC),
    row("general", "Tray icon").english("system tray, notification area"),
    row("general", "Tray left-click").from("TrayClickRows").on(PC),
    row("general", "Tray double-click").from("TrayClickRows").on(PC),
    row("general", "Tray middle-click").from("TrayClickRows").on(PC),
    row("general", "Tray middle double-click").from("TrayClickRows").on(PC),
    row("general", "Tray hover").on(WINDOWS).english("tooltip, Now playing"),
    row("general", "Tray mouse wheel").on(WINDOWS).english("scroll, volume"),
    row("general", "Media tray icon").from("MediaTrayRows").on(PC).english("Now playing, music"),
    row("general", "Keep it when nothing plays").from("MediaTrayRows").on(PC),
    row("general", "Media icon hover").from("MediaTrayRows").on(WINDOWS).english("tooltip, Now playing"),
    row("general", "Media icon mouse wheel")
        .from("MediaTrayRows")
        .on(PC)
        .english("scroll, seek, rewind, fast forward"),
    row("general", "Media icon left-click").from("TrayClickRows").on(PC),
    row("general", "Media icon double-click").from("TrayClickRows").on(PC),
    row("general", "Media icon middle-click").from("TrayClickRows").on(PC),
    row("general", "Media icon middle double-click").from("TrayClickRows").on(PC),
    row("general", "Nectar Island").english("Dynamic Island, pill, overlay"),
    row("general", "Island style").key("island-style").on(MAC),
    row("general", "Island shows").key("island-show"),
    row("general", "Island triggers").english("alerts, media, calls, transfers"),
    row("general", "Island edge"),
    row("general", "Island position"),
    row("general", "Keep out of the way"),
    row("general", "Island look"),
    row("general", "Island size"),
    row("general", "Small pill"),
    row("general", "This PC's players too").on(PC),
    row("general", "Settings file")
        .words(noop!("SettingsSearch", "export, import, backup, restore, move to another PC")),
    // ---- Shortcuts and rules ----
    row("shortcuts", "Command palette").on(PC).english("hotkey, quick search"),
    row("shortcuts", "Shelf").on(PC),
    row("shortcuts", "Take photo").on(PC),
    row("shortcuts", "Scan document").on(PC),
    row("shortcuts", "Type latest code").on(PC).english("OTP, 2FA, verification code"),
    row("shortcuts", "Lock phone").on(PC),
    row("shortcuts", "Mouse to the phone and back").on(WINDOWS).with_device(),
    row("shortcuts", "Beside this PC: left").on(WINDOWS).with_device(),
    row("shortcuts", "Beside this PC: right").on(WINDOWS).with_device(),
    row("shortcuts", "Beside this PC: top").on(WINDOWS).with_device(),
    row("shortcuts", "Keep the mouse on this PC").on(WINDOWS).with_device(),
    row("shortcuts", "In the phone's screen and app windows").english("Logitech, mouse buttons"),
    row("shortcuts", "Back on the phone"),
    row("shortcuts", "Home on the phone"),
    row("shortcuts", "Recent apps on the phone"),
    row("shortcuts", "Notifications on the phone"),
    row("shortcuts", "Automations")
        .words(noop!("SettingsSearch", "automation, routines, when phone leaves"))
        .english("trigger-action rules, when this then that"),
    // ---- AI agents ----
    row("agents", "Let AI agents use NectarLink")
        .from("AgentsSection")
        .english("MCP, Claude, ChatGPT, assistant"),
    row("agents", "Read-only for every agent").from("AgentsSection"),
    row("agents", "Folders agents can send files from").from("AgentsSection"),
    // ---- Storage and privacy ----
    row("storage", "Hide from screen sharing").english("screenshots, screen capture"),
    row("storage", "Send a daily count")
        .words(noop!("SettingsSearch", "telemetry, analytics, tracking, usage data")),
    row("storage", "This PC's key").english("encryption, keyring"),
    row("storage", "Start empty").english("clear history, delete history, wipe"),
    row("storage", "What to clear"),
    row("storage", "Clipboard history"),
    row("storage", "Notification history").english("alerts"),
    row("storage", "Keep notification history for"),
    row("storage", "Timeline").english("cross-device timeline, recent activity"),
    row("storage", "Delete chat notes after"),
    row("storage", "Cached messages").words(noop!("SettingsSearch", "clear cache, free up space")),
    row("storage", "Photo thumbnails").words(noop!("SettingsSearch", "clear cache, free up space")),
    row("storage", "Phone files opened on this PC")
        .on(WINDOWS)
        .words(noop!("SettingsSearch", "clear cache, free up space")),
    row("storage", "Transfer history"),
    row("storage", "Clear photo thumbnails when disconnected"),
    row("storage", "Clear all local history and caches")
        .words(noop!("SettingsSearch", "clear cache, delete everything, reset")),
    // ---- Connection ----
    row("connection", "Connection Doctor")
        .words(noop!("SettingsSearch", "troubleshoot, firewall, can't connect, VPN")),
    row("connection", "Connect over mobile data").words(noop!("SettingsSearch", "remote, internet, LTE, 5G")),
    row("connection", "Use USB debugging").english("adb, cable, wireless debugging"),
    row("connection", "adb commands"),
    row("connection", "Bluetooth when there's no network").on(PC).english("offline, without Wi-Fi"),
    row("connection", "Network interface").on(LINUX).english("Ethernet, adapter, VPN"),
    row("connection", "Relay servers"),
    row("connection", "Local automation API").english("HTTP, scripts, developer, token"),
    row("connection", "Notifications and messages"),
    row("connection", "Detailed log").english("debug, logging"),
    row("connection", "View the log"),
    // ---- Updates ----
    row("updates", "Last update").on(WINDOWS).english("go back, downgrade, previous version"),
    row("updates", "What's new").words(noop!("SettingsSearch", "changelog, release notes")),
    row("updates", "Check for updates").english("new version, upgrade"),
    row("updates", "Update channel").choices(&["Stable", "Nightly"]).english("beta"),
    row("updates", "Install updates automatically").english("auto-update"),
    // ---- Help and about ----
    row("help", "Report a problem").words(noop!("SettingsSearch", "bug, feedback, not working")),
    row("help", "Your reports"),
    row("help", "Setup walkthrough").english("tutorial, first steps, tour"),
    row("help", "Features guide").english("manual, how to"),
    row("help", "Discord").english("community, chat"),
    row("help", "GitHub").english("source code, issues"),
    row("help", "Support NectarLink").words(noop!("SettingsSearch", "donate, sponsor")),
];
