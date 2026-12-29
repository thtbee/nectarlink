// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        "elevated" => Some(tr!("Guide", "Elevated and Assist")),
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
                "NectarLink links your Android phone and your PC directly, over your network or a USB cable.\n\n\
             How it works\n\
             - Devices find each other over Wi-Fi (mDNS) or a USB cable (adb) and connect over QUIC (TLS 1.3).\n\
             - Each device has its own Ed25519 key, and both sides check it on every connection.\n\
             - There's no account and no cloud. A daily count of how often each feature worked, without your name or anything of yours in it, is on in most builds. Turn it off in Settings › Storage and privacy.\n\n\
             Power levels on Android\n\
             - Standard: works right away with regular Android permissions.\n\
             - Elevated (optional): uses Wireless debugging or root for phone apps in their own windows, mirroring without Android's prompt, and more phone controls.\n\
             - Assist (optional): uses Android's Accessibility service, once you turn it on, so your PC's mouse and keyboard can control the phone."
            ),
        ),
        "setup" => (
            tr!("Guide", "Install and first-time setup"),
            tr!(
                "Guide",
                "1. Install NectarLink on your PC (Windows, Mac or Linux) and your Android phone (Android 8.0 or newer).\n\
             2. Connect both to the same Wi-Fi, or plug the phone into the PC with a USB cable.\n\
             3. On the PC, click + (Pair a new device) at the bottom of the left rail.\n\
             4. Scan the QR code with NectarLink on the phone. Or pick your phone from the nearby devices and check that both screens show the same 6-digit code.\n\
             5. Choose what to share with that phone, and allow only the Android permissions you want to use."
            ),
        ),
        "permissions" => (
            tr!("Guide", "Android permissions and why each is optional"),
            tr!(
                "Guide",
                "Allow only what you want to use:\n\n\
             - Notification access: phone notifications, replies, and chats from notifications on your PC.\n\
             - SMS and Contacts: reading and sending texts and picture messages, and contact names.\n\
             - Phone and Call log: incoming calls, call history and dialing.\n\
             - Media and Photos: Photos, the Shelf's latest photo, and folder sync.\n\
             - Camera and Microphone: only while the phone is a webcam, takes a photo for the PC, or records a voice note."
            ),
        ),
        "elevated" => (
            tr!("Guide", "Elevated and Assist"),
            tr!(
                "Guide",
                "Most features work with regular Android permissions. Two optional extras do more:\n\n\
             Elevated (Wireless debugging or root)\n\
             - Mirrors the screen without Android's prompt each time.\n\
             - Opens phone apps in their own windows on the PC.\n\
             - Turns the phone's Wi-Fi and Bluetooth on and off.\n\n\
             Assist (Android Accessibility service)\n\
             - Clicks, scrolls and makes gestures when you control the phone from your PC.\n\
             - To type, it reads the text field you're typing in and finds the Send button. It only acts on what you do on the PC, and doesn't collect or share what's on your screen."
            ),
        ),
        "troubleshooting" => (
            tr!("Guide", "Troubleshooting and Connection Doctor"),
            tr!(
                "Guide",
                "If your phone and PC don't see each other:\n\n\
             1. Open Connection Doctor from Settings › Connection or the command palette, and click Allow if the firewall blocks NectarLink.\n\
             2. In Windows, set your Wi-Fi network to Private, not Public.\n\
             3. Put both on the same network, not a guest Wi-Fi, and turn off client isolation in the router.\n\
             4. Or connect with a USB cable, with USB debugging on."
            ),
        ),
        "privacy" => (
            tr!("Guide", "Privacy and security"),
            tr!(
                "Guide",
                "Local by default\n\
             Your phone and PC talk directly over your network or a USB cable. With Connect over mobile data on, encrypted traffic can go through a relay when you're away. Update checks contact GitHub Releases. Turn them off in Settings › Updates › Check for updates.\n\n\
             What NectarLink sends\n\
             - Once a day, a count: the app's version, your system, how often each feature worked, and a random number made only for counting installs. The phone app sends its own, with the phone's model. No names, messages, files or addresses. Turn it off with Send a daily count in Settings › Storage and privacy.\n\
             - A problem report, only when you make one. You see all of it before it's sent.\n\n\
             End-to-end encrypted\n\
             Every connection uses QUIC with TLS 1.3, and Ed25519 device certificates checked when you pair. Windows, macOS and Android protect the device's key. On Linux it's a file that only your account can read.\n\n\
             You choose for each device\n\
             “See this PC's folders”, “Remote mouse, keyboard and Deck” and “Share PC screen to phone” are off for each device until you turn them on."
            ),
        ),
        "notifications" => (
            tr!("Guide", "Notifications"),
            tr!(
                "Guide",
                "Shows your phone's notifications on Home and as pop-ups on your PC. Reply, use their buttons, dismiss one or many, and undo that.\n\n\
             Where to find it\n\
             - Home › Notifications.\n\
             - Settings › Notifications for rules per app (Show, No pop-ups or Hide) and Do Not Disturb sync.\n\
             - Settings › Clipboard › Copy one-time codes.\n\n\
             What it needs\n\
             - Notification access for NectarLink on the phone.\n\
             - Notifications turned on for the phone on your PC."
            ),
        ),
        "messages" => (
            tr!("Guide", "Messages"),
            tr!(
                "Guide",
                "Reads and sends SMS and MMS, and replies to chats from apps such as WhatsApp, Signal and Telegram.\n\n\
             Where to find it\n\
             - Left rail › Messages.\n\
             - Command palette (Ctrl+K) › type Text and a contact's name.\n\n\
             What it needs\n\
             - SMS and Contacts permissions on the phone for SMS and MMS.\n\
             - Notification access on the phone for chats from other apps."
            ),
        ),
        "calls" => (
            tr!("Guide", "Calls"),
            tr!(
                "Guide",
                "Shows calls on your PC with Answer, Silence and Decline, plus call history, contacts and a dialpad.\n\n\
             Where to find it\n\
             - Left rail › Calls.\n\
             - During a call: Home and Nectar Island.\n\n\
             What it needs\n\
             - Phone, Call log and Contacts permissions on the phone.\n\
             - Elevated and Android 12 or newer for mute, speaker, hold and keypad. On phones that allow it, with Android 13 or newer, the call's sound can move to this PC."
            ),
        ),
        "clipboard" => (
            tr!("Guide", "Clipboard"),
            tr!(
                "Guide",
                "Shares copied text, images and small files between your PC and phone. Keeps an encrypted history for as long as you choose in Settings › Clipboard. You can pin clips, and links, phone numbers, addresses and tracking codes get buttons.\n\n\
             Where to find it\n\
             - Home › Send clipboard.\n\
             - Settings › Clipboard › Sync clipboard.\n\n\
             What it needs\n\
             - PC to phone works whenever the phone is connected.\n\
             - Phone to PC in the background needs Elevated on Android 10 and newer. Without it, tap the Send clipboard tile, or Send clipboard in the app."
            ),
        ),
        "transfers" => (
            tr!("Guide", "Send files"),
            tr!(
                "Guide",
                "Sends files, folders, links and text between your phone and PC. What you send while the phone is away goes when it's back.\n\n\
             Where to find it\n\
             - Home › Send files, or drop files anywhere on the window. The sync button at the top right shows what waits.\n\
             - Windows File Explorer › right-click › Send to.\n\n\
             What it needs\n\
             - Files turned on for the phone."
            ),
        ),
        "photos" => (
            tr!("Guide", "Photos"),
            tr!(
                "Guide",
                "Shows your phone's recent photos and screenshots without copying them all first. Open them in full size, copy or save them, or drag them into other apps.\n\n\
             Where to find it\n\
             - Left rail › Photos.\n\
             - Shelf › Latest photo and screenshot.\n\n\
             What it needs\n\
             - Photos and Media permission on the phone."
            ),
        ),
        "mirroring" => (
            tr!("Guide", "Screen mirroring"),
            tr!(
                "Guide",
                "Shows your phone's screen in a window on this PC, or opens single phone apps in their own windows.\n\n\
             Where to find it\n\
             - Left rail › Apps.\n\
             - Home › Mirror screen.\n\n\
             What it needs\n\
             - Without extras, the whole screen, after you tap Start now on Android's prompt.\n\
             - Elevated skips Android's prompt and opens single apps.\n\
             - A new phone asks first, until you tap Always allow this PC on it.\n\
             - Assist or Elevated to click, scroll and type in the window."
            ),
        ),
        "pc-mirror" => (
            tr!("Guide", "Share PC screen"),
            tr!(
                "Guide",
                "Shows this PC's screen on your phone, which can also be a touchpad or laser pointer.\n\n\
             Where to find it\n\
             - In NectarLink on your phone.\n\
             - Settings › Screen › Share PC screen to phone.\n\n\
             What it needs\n\
             - Share PC screen to phone turned on for the phone, or your OK when the PC asks."
            ),
        ),
        "webcam" => (
            tr!("Guide", "Phone as webcam"),
            tr!(
                "Guide",
                "Makes your phone's front or rear camera a webcam for Zoom, Teams, Meet, Discord and OBS, at up to 4K.\n\n\
             Where to find it\n\
             - Home › Phone as webcam.\n\
             - Settings › Camera › Start webcam.\n\n\
             What it needs\n\
             - Camera permission on the phone.\n\
             - For other apps to see it: Virtual camera add-on in Settings › Camera."
            ),
        ),
        "continuity-camera" => (
            tr!("Guide", "Take photo with phone"),
            tr!(
                "Guide",
                "Takes a photo or scans a document with your phone, copies it to this PC's clipboard and pastes it into the window you're in.\n\n\
             Where to find it\n\
             - Home › Take photo.\n\n\
             What it needs\n\
             - Camera permission on the phone."
            ),
        ),
        "speaker" => (
            tr!("Guide", "Phone as speaker"),
            tr!(
                "Guide",
                "Plays this PC's sound on your phone, through its speaker or headphones.\n\n\
             Where to find it\n\
             - Home › Phone as speaker.\n\
             - Settings › Sound and media › Stream PC audio to phone.\n\n\
             What it needs\n\
             - The phone connected over Wi-Fi or USB."
            ),
        ),
        "recordings" => (
            tr!("Guide", "Voice recorder"),
            tr!(
                "Guide",
                "Saves voice notes you record on your phone on this PC, as M4A, MP3, WAV or FLAC.\n\n\
             Where to find it\n\
             - On your phone: Home › Record.\n\
             - Settings › Files › Voice recordings.\n\n\
             What it needs\n\
             - Microphone permission on the phone."
            ),
        ),
        "deck" => (
            tr!("Guide", "Deck"),
            tr!(
                "Guide",
                "Turns your phone into a grid of tiles that do things on this PC: shortcuts, apps, media keys, text and macros. You can also change its volume and sound output there.\n\n\
             Where to find it\n\
             - Left rail › Deck.\n\n\
             What it needs\n\
             - A connected phone."
            ),
        ),
        "remote-input" => (
            tr!("Guide", "Remote input"),
            tr!(
                "Guide",
                "Makes your phone a touchpad, keyboard, presentation clicker and laser pointer for your PC.\n\n\
             Where to find it\n\
             - On your phone: Home › Control PC.\n\
             - Settings › Control › Remote mouse, keyboard and Deck.\n\n\
             What it needs\n\
             - Remote mouse, keyboard and Deck turned on for the phone, or your OK when the PC asks."
            ),
        ),
        "type-on-phone" => (
            tr!("Guide", "Type on phone"),
            tr!(
                "Guide",
                "Types on your phone with your PC's keyboard, without mirroring the screen.\n\n\
             Where to find it\n\
             - Home › Type on phone.\n\
             - Command palette › Type on phone with PC keyboard.\n\n\
             What it needs\n\
             - Assist or Elevated on the phone."
            ),
        ),
        "phone-controls" => (
            tr!("Guide", "Phone controls"),
            tr!(
                "Guide",
                "Changes the phone's Do Not Disturb, ringer, flashlight, volume, brightness, Wi-Fi and Bluetooth, and makes it ring.\n\n\
             Where to find it\n\
             - Home › Phone controls and Find phone.\n\
             - Command palette.\n\n\
             What it needs\n\
             - Do Not Disturb needs its access on the phone.\n\
             - Wi-Fi and Bluetooth need Elevated on newer Android versions."
            ),
        ),
        "shelf" => (
            tr!("Guide", "Shelf"),
            tr!(
                "Guide",
                "Clipboard history, photos and files. On Windows, it opens from the left or right screen edge.\n\n\
             Where to find it\n\
             - Command palette › Open Shelf.\n\
             - Settings › Clipboard › Shelf.\n\n\
             What it needs\n\
             - Photos permission on the phone for the latest photo and screenshot."
            ),
        ),
        "nectar-island" => (
            tr!("Guide", "Nectar Island"),
            tr!(
                "Guide",
                "Shows calls, transfers, media and, if you like, notifications in a small pill on your screen.\n\n\
             Where to find it\n\
             - Settings › General › Nectar Island.\n\n\
             What it needs\n\
             - Nectar Island turned on in Settings › General, where you choose what it shows."
            ),
        ),
        "timeline" => (
            tr!("Guide", "Timeline"),
            tr!(
                "Guide",
                "One searchable list of the files, photos, clips, links, chat notes and voice recordings that went between your devices.\n\n\
             Where to find it\n\
             - Top bar › Timeline.\n\
             - Home › Timeline.\n\n\
             What it needs\n\
             - Nothing. Choose how long it's kept in Settings › Storage and privacy."
            ),
        ),
        "command-palette" => (
            tr!("Guide", "Command palette"),
            tr!(
                "Guide",
                "Finds actions, settings, contacts, conversations, phone apps, phone controls, clips and pages from the keyboard.\n\n\
             Where to find it\n\
             - Ctrl+K.\n\
             - Commands in the top bar."
            ),
        ),
        "handoff" => (
            tr!("Guide", "Handoff"),
            tr!(
                "Guide",
                "Opens web links, videos at the same moment, places and documents from this PC on your phone.\n\n\
             Where to find it\n\
             - Command palette › Open copied link on phone and Hand off document to phone.\n\n\
             What it needs\n\
             - A paired phone. What you send while it's offline waits."
            ),
        ),
        "wol" => (
            tr!("Guide", "Wake PC"),
            tr!(
                "Guide",
                "Lets your phone wake this PC from sleep, or when it's off, over your network with Wake-on-LAN.\n\n\
             Where to find it\n\
             - Settings › Lock, unlock and wake › Wake from your phone.\n\
             - On your phone: Home › Wake, while the PC is offline.\n\n\
             What it needs\n\
             - A network adapter with Wake-on-LAN turned on in Windows Device Manager and BIOS/UEFI. A network cable works best."
            ),
        ),
        "folder-sync" => (
            tr!("Guide", "Share PC folders"),
            tr!(
                "Guide",
                "Keeps folders on your phone and your PC the same, one way or both ways, and lets your phone open PC folders you share.\n\n\
             Where to find it\n\
             - Settings › Files › Synced folders.\n\
             - Settings › Files › Your PC in your pocket.\n\n\
             What it needs\n\
             - Files and media access on the phone, and at least one synced folder."
            ),
        ),
        "automations" => (
            tr!("Guide", "Automations"),
            tr!(
                "Guide",
                "Runs rules, such as locking your PC when your phone disconnects or moves away, or pausing media when a call comes in.\n\n\
             Where to find it\n\
             - Settings › Shortcuts and rules › Automations.\n\n\
             What it needs\n\
             - At least one rule, turned on."
            ),
        ),
        "localsend" => (
            tr!("Guide", "LocalSend"),
            tr!(
                "Guide",
                "Exchanges files with nearby devices that run LocalSend v2, without pairing.\n\n\
             Where to find it\n\
             - Home › LocalSend nearby, while LocalSend is on.\n\
             - Settings › Files › LocalSend on local network.\n\n\
             What it needs\n\
             - LocalSend on local network turned on, and both devices on the same network."
            ),
        ),
        "local-api" => (
            tr!("Guide", "Local HTTP API"),
            tr!(
                "Guide",
                "A local HTTP/JSON API on 127.0.0.1 (port 53320 by default), so scripts, command-line tools and Stream Deck plugins can use NectarLink. It asks for a bearer token.\n\n\
             Where to find it\n\
             - Settings › Connection › Local automation API.\n\n\
             What it needs\n\
             - Local automation API turned on, and the token from api-token.json."
            ),
        ),
        "doctor" => (
            tr!("Guide", "Connection Doctor"),
            tr!(
                "Guide",
                "Checks the firewall, the network and whether your phone can be reached, and fixes what it can.\n\n\
             Where to find it\n\
             - Settings › Connection › Connection Doctor.\n\
             - Command palette › Connection Doctor."
            ),
        ),
        _ => (
            tr!("Guide", "Features guide"),
            tr!(
                "Guide",
                "Every feature has a card in the Features guide. It shows whether the feature is ready, and Show me opens its control."
            ),
        ),
    };
    (title, body)
}
