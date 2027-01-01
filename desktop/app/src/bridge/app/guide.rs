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
             Your phone and PC talk directly over your network or a USB cable. With Connect over mobile data on, encrypted traffic can go through a relay when you're away. Update checks ask downloads.nectarlink.org, then GitHub. Turn them off in Settings › Updates › Check for updates.\n\n\
             What NectarLink sends\n\
             - Once a day, a count: the app's version, your system, how often each feature worked, and a random number made only for this count. The phone app sends its own, with the phone's model. No names, messages, files or addresses. Turn it off with Send a daily count in Settings › Storage and privacy.\n\
             - A problem report, only when you make one. You see all of it before it's sent.\n\n\
             End-to-end encrypted\n\
             Every connection uses QUIC with TLS 1.3, and Ed25519 device certificates checked when you pair. Windows, macOS and Android protect the device's key. On Linux it's a file that only your account can read, or your keyring encrypts it, if you turn that on.\n\n\
             You choose for each device\n\
             “See this PC's folders”, “Remote mouse, keyboard and Deck” and “Share PC screen to phone” are off for each device until you turn them on."
            ),
        ),
        "notifications" => (
            tr!("Guide", "Notifications"),
            tr!(
                "Guide",
                "They also show on Home and as pop-ups on your PC. You can use their buttons, dismiss many at once, and undo that.\n\n\
             Where to find it\n\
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
                "Chats from apps such as WhatsApp, Signal and Telegram need Notification access on the phone.\n\n\
             In the command palette (Ctrl+K), type Text and a contact's name."
            ),
        ),
        "calls" => (
            tr!("Guide", "Calls"),
            tr!(
                "Guide",
                "During a call, Home and Nectar Island have its buttons too.\n\n\
             Mute, speaker, hold and keypad need Elevated and Android 12 or newer. On phones that allow it, with Android 13 or newer, the call's sound can move to this PC."
            ),
        ),
        "clipboard" => (
            tr!("Guide", "Clipboard"),
            tr!(
                "Guide",
                "Keeps an encrypted history for as long as you choose in Settings › Clipboard. You can pin clips, and links, phone numbers, addresses and tracking codes get buttons.\n\n\
             PC to phone works whenever the phone is connected. Phone to PC in the background needs Elevated on Android 10 and newer. Without it, tap the Send clipboard tile, or Send clipboard in the app."
            ),
        ),
        "transfers" => (
            tr!("Guide", "Send files"),
            tr!(
                "Guide",
                "You can also drop files anywhere on the window, or right-click them in Windows File Explorer and choose Send to.\n\n\
             The sync button at the top right shows what waits for the phone."
            ),
        ),
        "photos" => (
            tr!("Guide", "Photos"),
            tr!(
                "Guide",
                "Photos show without copying them all first. You can open them in full size and save them.\n\n\
             The Shelf has the latest photo and screenshot."
            ),
        ),
        "mirroring" => (
            tr!("Guide", "Screen mirroring"),
            tr!(
                "Guide",
                "What it needs\n\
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
                "Start it in NectarLink on your phone. This PC asks first, unless Share PC screen to phone is turned on for the phone."
            ),
        ),
        "webcam" => (
            tr!("Guide", "Phone as webcam"),
            tr!(
                "Guide",
                "Uses the front or back camera, at up to 4K. You can also start it in Settings › Camera, where the virtual camera add-on is."
            ),
        ),
        "speaker" => (
            tr!("Guide", "Phone as speaker"),
            tr!(
                "Guide",
                "Plays through the phone's speaker or headphones. The phone needs to be on Wi-Fi or USB."
            ),
        ),
        "recordings" => {
            (tr!("Guide", "Voice recorder"), tr!("Guide", "To record, tap Home › Record on your phone."))
        }
        "remote-input" => (
            tr!("Guide", "Remote input"),
            tr!("Guide", "If Remote mouse, keyboard and Deck is off for the phone, this PC asks first."),
        ),
        "phone-controls" => (
            tr!("Guide", "Phone controls"),
            tr!(
                "Guide",
                "Find phone makes it ring.\n\n\
             Do Not Disturb needs its access on the phone. Wi-Fi and Bluetooth need Elevated on newer Android versions."
            ),
        ),
        "shelf" => (
            tr!("Guide", "Shelf"),
            tr!(
                "Guide",
                "Set it up in Settings › Clipboard. The latest photo and screenshot need the Photos permission on the phone."
            ),
        ),
        "timeline" => (
            tr!("Guide", "Timeline"),
            tr!("Guide", "Home has it too. Choose how long it's kept in Settings › Storage and privacy."),
        ),
        "wol" => (
            tr!("Guide", "Wake PC"),
            tr!(
                "Guide",
                "Works from sleep, or when the PC is off. On your phone, it's Home › Wake while the PC is offline.\n\n\
             Turn on Wake-on-LAN in Windows Device Manager and BIOS/UEFI. A network cable works best."
            ),
        ),
        "folder-sync" => (
            tr!("Guide", "Synced folders"),
            tr!(
                "Guide",
                "Your phone can also open folders of this PC: Settings › Files › Your PC in your pocket."
            ),
        ),
        // The overview.
        _ => (
            tr!("Guide", "NectarLink overview"),
            tr!(
                "Guide",
                "NectarLink links your Android phone and your PC directly, over your network or a USB cable.\n\n\
             How it works\n\
             - Devices find each other over Wi-Fi (mDNS) or a USB cable (adb) and connect over QUIC (TLS 1.3).\n\
             - Each device has its own Ed25519 key, and both sides check it on every connection.\n\
             - There's no account and no cloud. A daily count of how often each feature worked, without your name or anything of yours in it, is on in most builds. Turn it off in Settings › Storage and privacy."
            ),
        ),
    };
    (title, body)
}
