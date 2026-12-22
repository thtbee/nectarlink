// SPDX-License-Identifier: GPL-3.0-or-later
//! The guide's pages for the reader: from the repository in debug builds,
//! else the built-in text.

use super::*;

/// The guide's Markdown from the repository, in debug builds only, so a
/// change shows without a rebuild. Releases don't ship these files: any
/// found beside the app or in the folder it started from could be anyone's,
/// so they use the built-in text.
pub(super) fn find_guide_file_on_disk(file_stem: &str) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let safe: String = file_stem
        .trim()
        .trim_end_matches(".md")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe.is_empty() {
        return None;
    }
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
    let text =
        std::fs::read_to_string(repo_root.join("docs").join("guide").join(format!("{safe}.md"))).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

pub(super) fn load_guide_doc_content(raw_key: &str) -> (String, String) {
    let key = raw_key.trim().trim_end_matches(".md").to_ascii_lowercase();
    let top_level_title = match key.as_str() {
        "overview" => Some(tr!("Guide", "NectarLink overview")),
        "setup" => Some(tr!("Guide", "Install and first-time setup")),
        "features" => Some(tr!("Guide", "Features reference")),
        "permissions" => Some(tr!("Guide", "Android permissions and why each is optional")),
        "elevated" => Some(tr!("Guide", "Elevated and Assist modes")),
        "troubleshooting" => Some(tr!("Guide", "Troubleshooting and Connection Doctor")),
        "privacy" => Some(tr!("Guide", "Privacy and security")),
        _ => None,
    };
    if let Some(title) = top_level_title
        && let Some(disk_md) = find_guide_file_on_disk(&key)
    {
        return (title, disk_md);
    }

    let (title, body) = match key.as_str() {
        "overview" => (
            tr!("Guide", "NectarLink overview"),
            tr!(
                "Guide",
                "NectarLink links your Android phone and your PC directly on your local network or over a USB cable.\n\n\
             How it works\n\
             - Devices discover each other over local Wi-Fi (mDNS) or a USB cable (adb) and connect over QUIC (TLS 1.3).\n\
             - Every connection is mutually authenticated using Ed25519 device keys generated on each device.\n\
             - There is no user account and no cloud database. A daily count of how often each feature worked, without your name or anything of yours in it, is on in most builds; turn it off in Settings › Storage and privacy.\n\n\
             Capability tiers on Android\n\
             - Standard mode: Works right after installation with standard Android permissions.\n\
             - Elevated mode (optional): Uses Wireless debugging (set up once in the phone app) or root for phone apps in their own windows, mirroring without the screen capture prompt, and more phone controls.\n\
             - Assist mode (optional): Uses the Android Accessibility service only when you enable Remote input so your PC mouse and keyboard can control the phone."
            ),
        ),
        "setup" => (
            tr!("Guide", "Install and first-time setup"),
            tr!(
                "Guide",
                "1. Install NectarLink on your PC (Windows, Mac or Linux) and your Android phone (Android 8.0 or newer).\n\
             2. Connect both devices to the same Wi-Fi network, or plug your phone into your PC with a USB cable.\n\
             3. Open the Pair step in the setup walkthrough, or click + (Pair a new device) at the bottom of the left rail.\n\
             4. Scan the QR code from the NectarLink Android app, or select your phone from the nearby devices list and confirm that the 6-digit code matches on both screens.\n\
             5. Choose which features to share for that phone and grant only the Android permissions you want to use."
            ),
        ),
        "permissions" => (
            tr!("Guide", "Android permissions and why each is optional"),
            tr!(
                "Guide",
                "NectarLink never asks for every permission up front. Each feature works independently:\n\n\
             - Notification Access: Required only if you want phone notifications, inline replies, and notification-backed chat threads on your PC.\n\
             - SMS and Contacts: Required only if you want to read and send SMS/MMS messages or look up contact names on your PC.\n\
             - Phone and Call Log: Required only if you want incoming call alerts, call history, or dialing from your PC.\n\
             - Media and Photos: Required only if you want the Photos gallery, Shelf latest photo, or folder sync.\n\
             - Camera and Microphone: Required only while streaming your phone as a webcam, taking a Continuity Camera shot, or recording a voice note."
            ),
        ),
        "elevated" => (
            tr!("Guide", "Elevated and Assist modes"),
            tr!(
                "Guide",
                "Most NectarLink features work in Standard mode with regular Android permissions. Two optional modes unlock deeper system integration:\n\n\
             Elevated mode (Wireless debugging or root)\n\
             - Captures the phone screen without showing the Android cast confirmation prompt every time.\n\
             - Streams individual phone apps in separate desktop windows (virtual displays).\n\
             - Controls additional system quick toggles.\n\n\
             Assist mode (Android Accessibility Service)\n\
             - Injects mouse clicks, scrolling, and touch gestures when you control your phone from your PC.\n\
             - To type, it reads the text field you're typing in and finds the Send button. It only acts on what you do on the PC, and doesn't collect or share what's on your screen."
            ),
        ),
        "troubleshooting" => (
            tr!("Guide", "Troubleshooting and Connection Doctor"),
            tr!(
                "Guide",
                "If your phone and PC do not see each other:\n\n\
             1. Open Connection Doctor from Settings › Connection or the Command Palette.\n\
             2. Check that your Wi-Fi network profile in Windows is set to Private rather than Public, or click Fix in Connection Doctor to allow NectarLink through Windows Firewall.\n\
             3. Verify that both devices are on the same subnet and that guest Wi-Fi client isolation is turned off on your router.\n\
             4. You can also connect over a USB cable with USB debugging enabled; NectarLink automatically sets up a local tunnel."
            ),
        ),
        "privacy" => (
            tr!("Guide", "Privacy and security"),
            tr!(
                "Guide",
                "Local by default\n\
             Your phone and PC talk directly over your local network or USB cable. When Connect over mobile data is on, encrypted traffic can use a relay when away from home. Automatic update checks contact GitHub Releases and can be turned off in Settings › Updates › Check for updates.\n\n\
             What NectarLink sends\n\
             - Once a day, a count: the app's version, your system, how often each feature worked, and a random number made only for counting installs. The phone app sends its own, with the phone's model. No names, messages, files or addresses. Turn it off with Send a daily count in Settings › Storage and privacy.\n\
             - A problem report, only when you make one. You see all of it before it's sent.\n\n\
             End-to-end encrypted\n\
             Every connection uses QUIC with TLS 1.3 and Ed25519 device certificates verified during pairing. Windows, macOS and Android protect the device's key. On Linux it's a file that only your account can read.\n\n\
             Per-device sharing controls\n\
             Sensitive capabilities such as Share PC folders, Remote input, and Reverse PC screen mirroring are turned off by default for each paired device until you turn them on."
            ),
        ),
        "notifications" => (
            tr!("Guide", "Notifications"),
            tr!(
                "Guide",
                "What it does\n\
             Mirrors your phone notifications to the Home feed and Windows notification pop-ups. You can reply inline to messages, click action buttons, dismiss individual notifications or groups, and undo a recent dismissal.\n\n\
             Where to find it\n\
             - Home › Notifications.\n\
             - Settings › Notifications for per-app rules (Show, No pop-ups, or Hide) and Do Not Disturb sync.\n\
             - Settings › Clipboard › Copy one-time codes.\n\n\
             What it needs\n\
             - Notification Access permission enabled for NectarLink on your Android phone.\n\
             - The per-device Notifications toggle enabled on your PC."
            ),
        ),
        "messages" => (
            tr!("Guide", "Messages"),
            tr!(
                "Guide",
                "What it does\n\
             Lets you read and send SMS and MMS conversations, plus reply to notification-backed chat threads from messaging apps such as WhatsApp, Signal, and Telegram.\n\n\
             Where to find it\n\
             - Left navigation rail › Messages.\n\
             - Command Palette (Ctrl+K) › type Text followed by a contact name.\n\n\
             What it needs\n\
             - SMS and Contacts permissions on your phone for SMS/MMS threads.\n\
             - Notification Access on your phone for messaging app conversations."
            ),
        ),
        "calls" => (
            tr!("Guide", "Calls"),
            tr!(
                "Guide",
                "What it does\n\
             Shows incoming and active phone calls on your PC with Answer, Silence and Decline, plus browsable call history, contacts, and a dialpad.\n\n\
             Where to find it\n\
             - Left navigation rail › Calls.\n\
             - Incoming call banner on Home and Nectar Island.\n\n\
             What it needs\n\
             - Phone, Call Log, and Contacts permissions on your Android phone.\n\
             - Elevated mode on Android 12+ for mute, speakerphone, hold, and keypad controls. On phones that allow it, with Android 13+, the call's sound can move to this PC."
            ),
        ),
        "clipboard" => (
            tr!("Guide", "Clipboard"),
            tr!(
                "Guide",
                "What it does\n\
             Shares copied text, rich HTML/RTF text, images, and small copied file sets between your PC and phone. Keeps an encrypted local history, as long as you choose in Settings › Clipboard, with pinning and smart context chips for links, phone numbers, addresses, and tracking codes.\n\n\
             Where to find it\n\
             - Home › Send clipboard.\n\
             - Settings › Clipboard › Sync clipboard.\n\n\
             What it needs\n\
             - Automatic PC-to-phone clipboard send works whenever your phone is connected.\n\
             - Background phone-to-PC clipboard sync on Android 10+ uses notifications, the NectarLink quick tile, or Elevated mode."
            ),
        ),
        "transfers" => (
            tr!("Guide", "Send files"),
            tr!(
                "Guide",
                "What it does\n\
             Sends files, folders, links, and text between your phone and PC at local network speed. If your phone is offline when you send, NectarLink places the item in the Waiting to send queue and delivers it automatically as soon as your phone reconnects.\n\n\
             Where to find it\n\
             - Home › Send files button, or drop files anywhere on the window. The sync button at the top right shows what waits to be sent.\n\
             - Windows File Explorer › right-click › Send to.\n\n\
             What it needs\n\
             - Paired phone and the per-device Files toggle enabled."
            ),
        ),
        "photos" => (
            tr!("Guide", "Photos"),
            tr!(
                "Guide",
                "What it does\n\
             Browses recent photos, camera shots, and screenshots on your phone without copying your entire library first. You can view full-resolution images, copy them to the clipboard, save them to disk, or drag them directly into other Windows apps.\n\n\
             Where to find it\n\
             - Left navigation rail › Photos.\n\
             - Shelf › Latest photo and screenshot.\n\n\
             What it needs\n\
             - Photos and Media permission granted on your Android phone."
            ),
        ),
        "mirroring" => (
            tr!("Guide", "Screen mirroring"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your phone screen into a low-latency desktop window with hardware-accelerated decoding, or opens individual Android apps in their own windows on your PC.\n\n\
             Where to find it\n\
             - Left navigation rail › Apps.\n\
             - Home › Mirror screen quick action.\n\n\
             What it needs\n\
             - Standard mode mirrors the full phone screen after you tap Start now on Android's screen capture prompt.\n\
             - Elevated mode (Wireless debugging or root) skips the prompt and unlocks individual app windows.\n\
             - Assist mode or Elevated mode lets you click, scroll, and type inside the mirrored window."
            ),
        ),
        "pc-mirror" => (
            tr!("Guide", "Share PC screen"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your PC's screen to your phone so you can view your desktop from across the room and use your phone as a trackpad or laser pointer.\n\n\
             Where to find it\n\
             - Started from the NectarLink app on your phone.\n\
             - Settings › Screen › Share PC screen to phone.\n\n\
             What it needs\n\
             - The per-device Share PC screen to phone switch on your PC, or one-time approval when your phone requests to view your screen."
            ),
        ),
        "webcam" => (
            tr!("Guide", "Phone as webcam"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your phone camera into the NectarLink Virtual Camera on Windows so Zoom, Teams, Meet, Discord, and OBS can use your phone's rear or front camera at up to 4K.\n\n\
             Where to find it\n\
             - Home › Phone as webcam.\n\
             - Settings › Camera › Start webcam.\n\n\
             What it needs\n\
             - Camera permission on your phone.\n\
             - For other apps to see it: Virtual camera add-on in Settings › Camera."
            ),
        ),
        "continuity-camera" => (
            tr!("Guide", "Take photo with phone"),
            tr!(
                "Guide",
                "What it does\n\
             Triggers your phone camera from any Windows app to snap a photo or scan a document, then copies the result to the Windows clipboard and pastes it into the active window.\n\n\
             Where to find it\n\
             - Home › Take photo.\n\n\
             What it needs\n\
             - Camera permission on your phone."
            ),
        ),
        "speaker" => (
            tr!("Guide", "Phone as speaker"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your PC system audio to your connected phone in real time over the encrypted connection so you can listen through your phone speakers or headphones.\n\n\
             Where to find it\n\
             - Home › Phone as speaker.\n\
             - Settings › Sound and media › Stream PC audio to phone.\n\n\
             What it needs\n\
             - Paired phone connected over local Wi-Fi or USB."
            ),
        ),
        "recordings" => (
            tr!("Guide", "Voice recorder"),
            tr!(
                "Guide",
                "What it does\n\
             Receives voice notes recorded on your phone and saves them to your PC in your chosen audio format (M4A, MP3, WAV, or FLAC).\n\n\
             Where to find it\n\
             - On your phone: Home › Record.\n\
             - Settings › Files › Voice recordings.\n\n\
             What it needs\n\
             - Microphone permission on your phone when recording a voice note."
            ),
        ),
        "deck" => (
            tr!("Guide", "Deck"),
            tr!(
                "Guide",
                "What it does\n\
             Syncs media playback between your phone and PC, switches Windows audio output and microphone devices, and turns your phone into a customizable grid of shortcut tiles, macros, and volume sliders.\n\n\
             Where to find it\n\
             - Left navigation rail › Deck.\n\n\
             What it needs\n\
             - Paired phone over any active connection."
            ),
        ),
        "remote-input" => (
            tr!("Guide", "Remote input"),
            tr!(
                "Guide",
                "What it does\n\
             Lets your phone act as a wireless trackpad, keyboard, presentation clicker, and on-screen laser pointer for your PC.\n\n\
             Where to find it\n\
             - On your phone: Home › Control PC.\n\
             - Settings › Control › Remote mouse, keyboard and Deck.\n\n\
             What it needs\n\
             - The per-device Remote mouse, keyboard and Deck switch on your PC (or approved from the one-time prompt when your phone requests control)."
            ),
        ),
        "type-on-phone" => (
            tr!("Guide", "Type on phone"),
            tr!(
                "Guide",
                "What it does\n\
             Forwards keystrokes and pasted text from your PC keyboard directly to your phone without needing to mirror the phone screen.\n\n\
             Where to find it\n\
             - Home › Type on phone.\n\
             - Command Palette › Type on phone with PC keyboard.\n\n\
             What it needs\n\
             - Assist mode (Accessibility service) or Elevated mode on your phone."
            ),
        ),
        "phone-controls" => (
            tr!("Guide", "Phone controls"),
            tr!(
                "Guide",
                "What it does\n\
             Controls your phone's Do Not Disturb mode, ringer mode (Sound, Vibrate, Silent), flashlight, media volume, screen brightness, Wi-Fi, Bluetooth, and Find phone ring from your PC.\n\n\
             Where to find it\n\
             - Home › Phone controls and Find phone.\n\
             - Command Palette.\n\n\
             What it needs\n\
             - Volume, flashlight, and Find phone work in Standard mode; Do Not Disturb requires Notification Policy access; Wi-Fi and Bluetooth toggles use Elevated mode on newer Android versions."
            ),
        ),
        "shelf" => (
            tr!("Guide", "Shelf"),
            tr!(
                "Guide",
                "What it does\n\
             Clipboard history, photos and files. On Windows, you can open the Shelf from the left or right screen edge.\n\n\
             Where to find it\n\
             - Command Palette › Open Shelf.\n\
             - Settings › Clipboard › Shelf.\n\n\
             What it needs\n\
             - Paired phone; Photos permission on your phone for the latest photo and screenshot tiles."
            ),
        ),
        "nectar-island" => (
            tr!("Guide", "Nectar Island"),
            tr!(
                "Guide",
                "What it does\n\
             Displays a compact pill at the top center of your primary monitor for incoming calls, live file transfer progress, media playback, and optional notification previews.\n\n\
             Where to find it\n\
             - Settings › General › Nectar Island.\n\n\
             What it needs\n\
             - Turn on Nectar Island in Settings › General and pick which events should appear."
            ),
        ),
        "timeline" => (
            tr!("Guide", "Timeline"),
            tr!(
                "Guide",
                "What it does\n\
             Provides a unified, searchable chronological feed of files, photos, clipboard items, links, chat notes, and voice recordings shared between your phone and PC.\n\n\
             Where to find it\n\
             - Top bar › Timeline.\n\
             - Home › Timeline.\n\n\
             What it needs\n\
             - Works automatically for all paired devices; retention period can be adjusted in Settings › Storage and privacy."
            ),
        ),
        "command-palette" => (
            tr!("Guide", "Command palette"),
            tr!(
                "Guide",
                "What it does\n\
             Opens a keyboard-first search bar over actions, contacts, message threads, mirrorable apps, phone quick toggles, clipboard history, and navigation pages.\n\n\
             Where to find it\n\
             - Ctrl+K.\n\
             - Commands in the top bar.\n\n\
             What it needs\n\
             - Works at any time with zero background memory cost when closed."
            ),
        ),
        "handoff" => (
            tr!("Guide", "Handoff"),
            tr!(
                "Guide",
                "What it does\n\
             Sends web links, video links with their current playback timestamp, map coordinates or street addresses, and documents to your phone so they open immediately in the right app.\n\n\
             Where to find it\n\
             - Command Palette › Open copied link on phone and Hand off document to phone.\n\n\
             What it needs\n\
             - Paired phone; works online or queues automatically when your phone is offline."
            ),
        ),
        "wol" => (
            tr!("Guide", "Wake PC"),
            tr!(
                "Guide",
                "What it does\n\
             Lets your paired phone wake this PC from sleep or soft power-off over your local network using a Wake-on-LAN packet.\n\n\
             Where to find it\n\
             - Settings › Lock, unlock and wake › Wake from your phone.\n\
             - On your phone: Home › Wake, shown while the PC is offline.\n\n\
             What it needs\n\
             - A network adapter with Wake-on-LAN enabled in Windows Device Manager and BIOS/UEFI (wired Ethernet is most reliable)."
            ),
        ),
        "folder-sync" => (
            tr!("Guide", "Share PC folders"),
            tr!(
                "Guide",
                "What it does\n\
             Keeps selected folders on your phone (such as DCIM/Camera or Download) and folders on your PC in sync in one-way or two-way mode, and lets your phone browse shared PC folders.\n\n\
             Where to find it\n\
             - Settings › Files › Synced folders.\n\
             - Settings › Files › Your PC in your pocket.\n\n\
             What it needs\n\
             - Files and media access on your phone and at least one folder sync rule configured in Settings."
            ),
        ),
        "automations" => (
            tr!("Guide", "Automations"),
            tr!(
                "Guide",
                "What it does\n\
             Runs automatic trigger-action rules such as locking your PC when your phone disconnects or moves away, or pausing media when a call arrives.\n\n\
             Where to find it\n\
             - Settings › Shortcuts and rules › Trigger-action rules.\n\n\
             What it needs\n\
             - Add and turn on one or more rules there."
            ),
        ),
        "localsend" => (
            tr!("Guide", "LocalSend"),
            tr!(
                "Guide",
                "What it does\n\
             Discovers and exchanges files with nearby devices running LocalSend v2 on your local network without requiring pairing.\n\n\
             Where to find it\n\
             - Home › LocalSend nearby, while LocalSend is on.\n\
             - Settings › Files › LocalSend on local network.\n\n\
             What it needs\n\
             - LocalSend on local network turned on in Settings › Files, and both devices on the same local network."
            ),
        ),
        "local-api" => (
            tr!("Guide", "Local HTTP API"),
            tr!(
                "Guide",
                "What it does\n\
             Exposes an opt-in localhost HTTP/JSON API on 127.0.0.1 (default port 53320) protected by a bearer token so scripts, CLI tools, and Stream Deck plugins can trigger NectarLink actions.\n\n\
             Where to find it\n\
             - Settings › Connection › Local automation API.\n\n\
             What it needs\n\
             - Turn on Local automation API in Settings › Connection and read the bearer token from api-token.json."
            ),
        ),
        "doctor" => (
            tr!("Guide", "Connection Doctor"),
            tr!(
                "Guide",
                "What it does\n\
             Inspects Windows Firewall rules, network profile type (Private vs Public), UDP discovery sockets, and paired phone reachability, and offers one-click fixes.\n\n\
             Where to find it\n\
             - Settings › Connection › Connection Doctor.\n\
             - Command Palette › Connection Doctor.\n\n\
             What it needs\n\
             - Always available on your PC."
            ),
        ),
        _ => (
            tr!("Guide", "Features guide"),
            tr!(
                "Guide",
                "Select any feature card in the Features guide to inspect its live status, jump directly to its control with Show me, or read how it works and what permissions it uses."
            ),
        ),
    };
    (title, body)
}
