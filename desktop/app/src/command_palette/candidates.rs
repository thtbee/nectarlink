// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

use std::collections::HashMap;

use nectarlink_core::{ClipboardHistoryEntry, HandoffLink, PhoneToggles, TimelineEntry};

/// A paired phone as the palette lists it: its place in the device list,
/// its ID, its name, and whether it is online.
pub(super) type PaletteDevice = (usize, DeviceId, String, bool);

/// Everything the candidates are built from, read from the running app when
/// the palette opens ([`read_inputs`]).
pub(super) struct PaletteInputs {
    pub settings: Settings,
    pub devices: Vec<PaletteDevice>,
    /// What an iPhone among them can't do: its actions aren't offered.
    pub ruled_out: HashSet<(DeviceId, &'static str)>,
    pub toggles: HashMap<DeviceId, PhoneToggles>,
    pub wake_subtitle: String,
    /// The phone the quick commands are for ([`primary_device`]).
    pub primary: Option<PaletteDevice>,
    pub shelf_open: bool,
    /// A link or place on the clipboard to hand off to the phone.
    pub handoff: Option<HandoffLink>,
    pub notifications_paused: bool,
    /// Nectar Island is currently hidden and can be brought back early.
    pub island_hidden: bool,
    /// NectarLink's own pop-ups are up, for the keyboard to go to.
    pub own_popups: bool,
    /// The primary phone is being typed on with this PC's keyboard.
    pub typing_active: bool,
    /// A phone's camera is this PC's webcam, or is being asked to be.
    pub webcam_streaming: bool,
    /// One for each of `devices`, in the same order.
    pub device_lists: Vec<DeviceLists>,
    /// Clipboard history and the newest timeline entries, while the core runs.
    pub recent: Option<(Vec<ClipboardHistoryEntry>, Vec<TimelineEntry>)>,
    /// The text on the clipboard, or empty.
    pub clip: String,
}

/// A phone's conversations, contacts and mirrorable apps, as the palette
/// offers them.
pub(super) struct DeviceLists {
    pub recipients: Vec<(String, String, String)>,
    pub contacts: Vec<(String, String)>,
    pub apps: Vec<(String, String, Option<String>)>,
}

/// Builds the full set of searchable Command Palette candidates synchronously
/// from in-memory state and local SQLite.
pub(super) fn build_candidates() -> Vec<PaletteCandidate> {
    let inputs = read_inputs();
    let settings = setting_candidates(crate::settings_index::targets(!inputs.devices.is_empty()));
    let mut all = candidates(inputs);
    all.extend(settings);
    all
}

/// How a setting's ID starts: the whole ID is the link that opens it.
pub(super) const SETTING_PREFIX: &str = "settings:";

/// Settings' sections and rows. They're only there for a search
/// ([`rank_folded`]), never in the list the palette opens with.
pub(super) fn setting_candidates(targets: Vec<crate::settings_index::Target>) -> Vec<PaletteCandidate> {
    let category = crate::i18n::translate("SettingsPage", "Settings");
    targets
        .into_iter()
        .map(|target| PaletteCandidate {
            id: target.link,
            title: target.title,
            subtitle: target.subtitle,
            category: category.clone(),
            icon: "settings".into(),
            badge: String::new(),
            shortcut: String::new(),
            keywords: target.words,
            base_boost: if target.is_section { SECTION_BOOST } else { SETTING_BOOST },
        })
        .collect()
}

/// Under the pages', so a page comes before the settings about it.
pub(super) const SECTION_BOOST: i64 = 45;
const SETTING_BOOST: i64 = 40;

/// Reads what the candidates are built from, in the order building them
/// has always read it.
fn read_inputs() -> PaletteInputs {
    let settings = (*crate::settings::saved(&core_host::host().data_dir)).clone();
    let (devices, toggles_map, wake_subtitle) = core_host::host().hub.read(|s| {
        let devs: Vec<(usize, DeviceId, String, bool)> = s
            .devices
            .iter()
            .enumerate()
            .map(|(idx, d)| {
                let name = s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone());
                (idx, d.id, name, matches!(d.link, LinkState::Online { .. }))
            })
            .collect();
        let wake_sub = match s.wake.primary() {
            Some(a) if s.wake.state_str() == "enabled" => tr!("CommandPalette", "Ready on %1", a.label),
            Some(a) if s.wake.state_str() == "disabled" => {
                tr!("CommandPalette", "Wake-on-LAN is off on %1", a.label)
            }
            Some(a) => tr!("CommandPalette", "Can't tell whether Wake-on-LAN is on for %1", a.label),
            None => tr!("CommandPalette", "Check Wake-on-LAN status in Settings"),
        };
        (devs, s.toggles.clone(), wake_sub)
    });

    let ruled_out = core_host::host().hub.read(|s| {
        let features = ACTION_FEATURES.iter().map(|(_, feature)| *feature);
        devices
            .iter()
            .flat_map(|(_, id, ..)| features.clone().map(move |feature| (*id, feature)))
            .filter(|(id, feature)| s.rules_out(id, feature))
            .collect()
    });
    let preferred = with_state(|s| s.preferred_device);
    let primary = primary_device(&devices, preferred);
    let shelf_open = crate::bridge::clipboard_overlays::is_shelf_open();
    let handoff = crate::links::handoff_from_clipboard();
    let notifications_paused = crate::notifications::paused();
    let island_hidden = crate::bridge::app::is_island_hidden();
    let own_popups = crate::own_popups::any();
    let (typing_active, webcam_streaming) = match &primary {
        Some((_, dev_id, _, _)) => (
            crate::mirror::keyboard_device() == Some(*dev_id),
            matches!(
                crate::webcam::phase(),
                crate::webcam::Phase::Asking { .. } | crate::webcam::Phase::Streaming { .. }
            ),
        ),
        None => (false, false),
    };
    let device_lists = devices
        .iter()
        .map(|(_, dev_id, _, _)| DeviceLists {
            recipients: crate::messages::palette_recipients(*dev_id),
            contacts: crate::calls::palette_contacts(*dev_id),
            apps: crate::mirror::palette_apps(*dev_id),
        })
        .collect();
    let recent = core_host::node().map(|node| {
        let clips = node.clipboard_history(None);
        let timeline_entries = node
            .timeline_page(&nectarlink_core::TimelineQuery {
                limit: 20,
                ..nectarlink_core::TimelineQuery::default()
            })
            .map(|p| p.entries)
            .unwrap_or_default();
        (clips, timeline_entries)
    });
    let clip = match crate::platform::clipboard::read() {
        crate::platform::clipboard::Clip::Text { text, .. } => text,
        _ => String::new(),
    };
    PaletteInputs {
        settings,
        devices,
        ruled_out,
        toggles: toggles_map,
        wake_subtitle,
        primary,
        shelf_open,
        handoff,
        notifications_paused,
        island_hidden,
        own_popups,
        typing_active,
        webcam_streaming,
        device_lists,
        recent,
        clip,
    }
}

/// The phone the quick commands are for: the preferred phone while online,
/// else the first one online, else the preferred one, else the first.
pub(super) fn primary_device(
    devices: &[PaletteDevice],
    preferred: Option<DeviceId>,
) -> Option<PaletteDevice> {
    preferred
        .and_then(|pref| devices.iter().find(|(_, id, _, online)| *id == pref && *online))
        .or_else(|| devices.iter().find(|(_, _, _, online)| *online))
        .or_else(|| preferred.and_then(|pref| devices.iter().find(|(_, id, _, _)| *id == pref)))
        .or_else(|| devices.first())
        .cloned()
}

/// Builds the candidates from `inputs`, in this order: the primary phone's
/// quick commands, the Shelf and Continuity Camera, pausing notifications and
/// handing off a copied link, the primary phone's other actions, the other
/// phones' actions, this PC's actions, the primary phone's quick toggles,
/// each phone's conversations, contacts and apps, the pages, recent clips and
/// files, and last the calls and texts for a copied phone number.
pub(super) fn candidates(inputs: PaletteInputs) -> Vec<PaletteCandidate> {
    let PaletteInputs {
        settings,
        devices,
        ruled_out,
        toggles,
        wake_subtitle,
        primary,
        shelf_open,
        handoff,
        notifications_paused,
        island_hidden,
        own_popups,
        typing_active,
        webcam_streaming,
        device_lists,
        recent,
        clip,
    } = inputs;
    let multi = devices.len() > 1;

    let mut out = Vec::with_capacity(128);
    if let Some(primary) = &primary {
        push_primary_quick_actions(&mut out, primary);
    }
    push_shelf_and_continuity_actions(&mut out, &settings, shelf_open);
    push_pause_and_handoff_actions(&mut out, handoff, notifications_paused, island_hidden);
    if own_popups {
        // The keyboard's way to them: their window never takes it by itself.
        out.push(PaletteCandidate {
            id: "action:own_popups".into(),
            title: tr!("CommandPalette", "Go to the pop-ups"),
            subtitle: String::new(),
            category: tr!("CommandPalette", "Actions"),
            icon: "bell".into(),
            badge: String::new(),
            shortcut: String::new(),
            keywords: "pop-ups notifications reply dismiss keyboard focus".into(),
            base_boost: 93,
        });
    }
    if let Some(primary) = &primary {
        push_primary_device_actions(&mut out, primary, typing_active, webcam_streaming);
    }
    if multi {
        push_other_device_actions(&mut out, &devices, &primary);
    }
    push_pc_actions(&mut out, wake_subtitle, primary.is_some());
    if let Some(primary) = &primary {
        push_primary_toggles(&mut out, primary, toggles.get(&primary.1));
    }
    for (device, lists) in devices.iter().zip(device_lists) {
        push_device_people_and_apps(&mut out, device, lists);
    }
    push_navigation(&mut out, &devices, multi, settings.adb_commands);
    if let Some((clips, timeline_entries)) = recent {
        push_recent_clips(&mut out, clips);
        push_recent_files(&mut out, timeline_entries);
    }

    let from_clipboard = clipboard_number_candidates(&out, &clip);
    out.extend(from_clipboard);
    out.retain(|c| !is_ruled_out(&c.id, &devices, &ruled_out));
    out
}

/// The feature each action needs on the phone, by the start of its ID. The
/// phone's ID follows; without one it's for whichever phone can.
pub(super) const ACTION_FEATURES: &[(&str, &str)] = &[
    ("action:open_last_photo:", "files.recent_photos"),
    ("action:record_voice:", "files.recordings"),
    ("action:mirror_screen:", "mirroring.view"),
    ("action:type_on_phone:", "mirroring.control"),
    ("action:webcam:", "camera.webcam"),
    ("action:phone_storage:", "files.storage"),
    ("action:continuity_photo", "camera.continuity"),
    ("action:continuity_scan", "camera.continuity"),
    ("action:pause_notifications", "notifications.mirror"),
    ("toggle:", "toggles.volume"),
    ("mirror_app:", "mirroring.app_windows"),
    ("text_thread:", "messages.sms"),
    ("text_contact:", "messages.sms"),
    ("call_contact:", "calls.dial"),
];

/// Whether `id` is an action no phone of its own can do: the one it names, or
/// all of them when it names none.
fn is_ruled_out(id: &str, devices: &[PaletteDevice], ruled_out: &HashSet<(DeviceId, &'static str)>) -> bool {
    let Some((rest, feature)) =
        ACTION_FEATURES.iter().find_map(|(start, feature)| Some((id.strip_prefix(start)?, *feature)))
    else {
        return false;
    };
    if rest.is_empty() {
        return !devices.is_empty() && devices.iter().all(|(_, id, ..)| ruled_out.contains(&(*id, feature)));
    }
    let named = rest.split(':').next().and_then(|id| id.parse::<DeviceId>().ok());
    named.is_some_and(|id| ruled_out.contains(&(id, feature)))
}

/// The badge of a phone that isn't connected.
fn away_badge(device: &DeviceId, name: &str) -> String {
    if crate::sleepers::asleep(device).is_some() {
        tr!("CommandPalette", "%1 (asleep)", name)
    } else {
        tr!("CommandPalette", "%1 (offline)", name)
    }
}

/// Step 1: the primary phone's quick commands ("Send clipboard", "Find phone",
/// "Open last photo", "Open voice recordings").
fn push_primary_quick_actions(out: &mut Vec<PaletteCandidate>, primary: &PaletteDevice) {
    let &(_, dev_id, ref dev_name, online) = primary;
    let status_badge = if online { dev_name.clone() } else { away_badge(&dev_id, dev_name) };
    out.push(PaletteCandidate {
        id: format!("action:send_clipboard:{dev_id}"),
        title: tr!("CommandPalette", "Send clipboard"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "clipboard".into(),
        badge: status_badge.clone(),
        shortcut: String::new(),
        keywords: format!("send clipboard copy paste share text image {dev_name}"),
        base_boost: 95,
    });
    out.push(PaletteCandidate {
        id: format!("action:ring:{dev_id}"),
        title: tr!("CommandPalette", "Find phone"),
        subtitle: tr!("CommandPalette", "Rings at full volume"),
        category: tr!("CommandPalette", "Actions"),
        icon: "ring".into(),
        badge: status_badge.clone(),
        shortcut: String::new(),
        keywords: format!("find my phone ring locate alarm lost {dev_name}"),
        base_boost: 92,
    });
    out.push(PaletteCandidate {
        id: format!("action:open_last_photo:{dev_id}"),
        title: tr!("CommandPalette", "Open last photo"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "photo".into(),
        badge: status_badge.clone(),
        shortcut: String::new(),
        keywords: format!("open last photo latest picture image camera screenshot {dev_name}"),
        base_boost: 90,
    });
    out.push(PaletteCandidate {
        id: format!("action:record_voice:{dev_id}"),
        title: tr!("CommandPalette", "Open voice recordings"),
        subtitle: dev_name.clone(),
        category: tr!("CommandPalette", "Actions"),
        icon: "mic".into(),
        badge: status_badge.clone(),
        shortcut: String::new(),
        keywords: format!("record voice audio memo note microphone recordings {dev_name}"),
        base_boost: 84,
    });
    out.push(PaletteCandidate {
        id: format!("action:wifi_share:{dev_id}"),
        title: tr!("CommandPalette", "Share a Wi-Fi network"),
        subtitle: tr!("CommandPalette", "Give %1 a network this PC knows", dev_name),
        category: tr!("CommandPalette", "Actions"),
        icon: "wifi".into(),
        badge: status_badge.clone(),
        shortcut: String::new(),
        keywords: format!("share send wifi wi-fi wlan network password {dev_name}"),
        base_boost: 61,
    });
}

/// Shelf & Continuity Camera actions (global hotkeys shown as badges/shortcuts).
fn push_shelf_and_continuity_actions(out: &mut Vec<PaletteCandidate>, settings: &Settings, shelf_open: bool) {
    out.push(PaletteCandidate {
        id: "action:toggle_shelf".into(),
        title: if shelf_open {
            tr!("CommandPalette", "Hide Shelf")
        } else {
            tr!("CommandPalette", "Open Shelf")
        },
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "folder".into(),
        badge: tr!("CommandPalette", "Shelf"),
        shortcut: settings.shelf_hotkey.clone(),
        keywords: format!(
            "shelf panel edge drop zone latest photo screenshot clipboard recent files drag {}",
            tr!(
                "CommandPalette",
                "Slide-out edge panel with latest photo, screenshot, clipboard, and recent files"
            )
        ),
        base_boost: 91,
    });
    out.push(PaletteCandidate {
        id: "action:continuity_photo".into(),
        title: tr!("CommandPalette", "Take photo with phone"),
        subtitle: tr!("CommandPalette", "Pastes into the window you're in"),
        category: tr!("CommandPalette", "Actions"),
        icon: "camera".into(),
        badge: tr!("CommandPalette", "Camera"),
        shortcut: settings.continuity_photo_hotkey.clone(),
        keywords: "take photo with phone continuity camera capture picture paste".into(),
        base_boost: 88,
    });
    out.push(PaletteCandidate {
        id: "action:continuity_scan".into(),
        title: tr!("CommandPalette", "Scan document with phone"),
        subtitle: tr!("CommandPalette", "Pastes into the window you're in"),
        category: tr!("CommandPalette", "Actions"),
        icon: "scan".into(),
        badge: tr!("CommandPalette", "Camera"),
        shortcut: settings.continuity_scan_hotkey.clone(),
        keywords: "scan document with phone continuity camera receipt paper pdf paste".into(),
        base_boost: 86,
    });
}

/// Pausing phone notifications, and handing off a link or place on the
/// clipboard to the phone.
fn push_pause_and_handoff_actions(
    out: &mut Vec<PaletteCandidate>,
    handoff: Option<HandoffLink>,
    notifications_paused: bool,
    island_hidden: bool,
) {
    let (link_title, link_sub, link_badge, link_keywords) = match handoff {
        Some(h) => match h.kind {
            nectarlink_core::HandoffKind::MapLocation => (
                tr!("CommandPalette", "Open copied location in Maps on phone"),
                h.label,
                tr!("CommandPalette", "Handoff · Map"),
                "open copied link map location address directions geo handoff phone".to_owned(),
            ),
            nectarlink_core::HandoffKind::VideoLink => (
                tr!("CommandPalette", "Continue copied video on phone"),
                h.label,
                tr!("CommandPalette", "Handoff · Video"),
                "open copied link video youtube timestamp watch continue handoff phone".to_owned(),
            ),
            nectarlink_core::HandoffKind::WebLink => (
                tr!("CommandPalette", "Open copied link on phone"),
                h.label,
                tr!("CommandPalette", "Handoff"),
                "open copied link url browser web share handoff phone".to_owned(),
            ),
        },
        None => (
            tr!("CommandPalette", "Open copied link on phone"),
            tr!("CommandPalette", "A link, video or place you copied"),
            tr!("CommandPalette", "Handoff"),
            "open copied link url browser web video youtube map address handoff phone".to_owned(),
        ),
    };
    out.push(PaletteCandidate {
        id: "action:pause_notifications".into(),
        title: if notifications_paused {
            tr!("CommandPalette", "Resume phone notifications")
        } else {
            tr!("CommandPalette", "Pause phone notifications")
        },
        subtitle: if notifications_paused {
            String::new()
        } else {
            tr!("CommandPalette", "They still collect on Home.")
        },
        category: tr!("CommandPalette", "Actions"),
        icon: "bell".into(),
        badge: String::new(),
        shortcut: String::new(),
        keywords: "pause resume mute quiet silence notifications pop-ups presenting screen sharing".into(),
        base_boost: 60,
    });
    out.push(PaletteCandidate {
        id: "action:open_link".into(),
        title: link_title,
        subtitle: link_sub,
        category: tr!("CommandPalette", "Actions"),
        icon: "globe".into(),
        badge: link_badge,
        shortcut: String::new(),
        keywords: link_keywords,
        base_boost: 78,
    });
    if island_hidden {
        out.push(PaletteCandidate {
            id: "action:show_island".into(),
            title: tr!("CommandPalette", "Show Nectar Island"),
            subtitle: String::new(),
            category: tr!("CommandPalette", "Actions"),
            icon: "island".into(),
            badge: String::new(),
            shortcut: String::new(),
            keywords: "show nectar island unhide pill restore".into(),
            base_boost: 82,
        });
    }
}

/// The primary phone's other actions: mirroring, typing, the webcam, handing
/// off a document and browsing its storage.
fn push_primary_device_actions(
    out: &mut Vec<PaletteCandidate>,
    primary: &PaletteDevice,
    typing_active: bool,
    webcam_streaming: bool,
) {
    let &(_, dev_id, ref dev_name, _) = primary;
    out.push(PaletteCandidate {
        id: format!("action:mirror_screen:{dev_id}"),
        title: tr!("CommandPalette", "Mirror phone screen"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "mirror".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("mirror phone screen cast display stream {dev_name}"),
        base_boost: 80,
    });
    out.push(PaletteCandidate {
        id: format!("action:type_on_phone:{dev_id}"),
        title: if typing_active {
            tr!("CommandPalette", "Stop typing on phone")
        } else {
            tr!("CommandPalette", "Type on phone with PC keyboard")
        },
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "keyboard".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("type on phone keyboard input text without mirroring {dev_name}"),
        base_boost: 79,
    });
    out.push(PaletteCandidate {
        id: format!("action:webcam:{dev_id}"),
        title: if webcam_streaming {
            tr!("CommandPalette", "Stop phone webcam")
        } else {
            tr!("CommandPalette", "Use phone as webcam")
        },
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "video".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("webcam camera video stream call zoom teams {dev_name}"),
        base_boost: 76,
    });
    out.push(PaletteCandidate {
        id: format!("action:handoff_file:{dev_id}"),
        title: tr!("CommandPalette", "Hand off document to phone"),
        subtitle: dev_name.clone(),
        category: tr!("CommandPalette", "Actions"),
        icon: "send".into(),
        badge: tr!("CommandPalette", "Handoff · Doc"),
        shortcut: String::new(),
        keywords: format!("hand off handoff document file open pdf doc txt send {dev_name}"),
        base_boost: 77,
    });
    out.push(PaletteCandidate {
        id: format!("action:phone_storage:{dev_id}"),
        title: if cfg!(windows) {
            tr!("CommandPalette", "Browse phone storage in File Explorer")
        } else if cfg!(target_os = "macos") {
            tr!("CommandPalette", "Browse phone storage in Finder")
        } else {
            tr!("CommandPalette", "Browse phone storage in your file manager")
        },
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "folder".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("browse phone storage files explorer folder drive {dev_name}"),
        base_boost: 74,
    });
}

/// Additional per-phone actions when multiple phones are paired.
fn push_other_device_actions(
    out: &mut Vec<PaletteCandidate>,
    devices: &[PaletteDevice],
    primary: &Option<PaletteDevice>,
) {
    let primary_id = primary.as_ref().map(|(_, id, _, _)| *id);
    for (_, dev_id, dev_name, online) in devices {
        if Some(*dev_id) == primary_id {
            continue;
        }
        let badge = if *online { dev_name.clone() } else { away_badge(dev_id, dev_name) };
        out.push(PaletteCandidate {
            id: format!("action:send_clipboard:{dev_id}"),
            title: tr!("CommandPalette", "Send clipboard to %1", dev_name),
            subtitle: String::new(),
            category: tr!("CommandPalette", "Actions"),
            icon: "clipboard".into(),
            badge: badge.clone(),
            shortcut: String::new(),
            keywords: format!("send clipboard copy paste {dev_name}"),
            base_boost: 68,
        });
        out.push(PaletteCandidate {
            id: format!("action:ring:{dev_id}"),
            title: tr!("CommandPalette", "Find %1", dev_name),
            subtitle: tr!("CommandPalette", "Rings at full volume"),
            category: tr!("CommandPalette", "Actions"),
            icon: "ring".into(),
            badge: badge.clone(),
            shortcut: String::new(),
            keywords: format!("find my phone ring locate {dev_name}"),
            base_boost: 66,
        });
        out.push(PaletteCandidate {
            id: format!("action:open_last_photo:{dev_id}"),
            title: tr!("CommandPalette", "Open last photo from %1", dev_name),
            subtitle: String::new(),
            category: tr!("CommandPalette", "Actions"),
            icon: "photo".into(),
            badge,
            shortcut: String::new(),
            keywords: format!("open last photo latest picture {dev_name}"),
            base_boost: 65,
        });
    }
}

/// Wake PC, Sync now, Connection Doctor, Share by QR code, Pair a new phone,
/// the guides, Customize Home (with a phone), and Quit.
fn push_pc_actions(out: &mut Vec<PaletteCandidate>, wake_subtitle: String, has_primary: bool) {
    out.push(PaletteCandidate {
        id: "action:wake_pc".into(),
        title: tr!("CommandPalette", "Wake PC"),
        subtitle: wake_subtitle,
        category: tr!("CommandPalette", "Actions"),
        icon: "power".into(),
        badge: tr!("CommandPalette", "Wake-on-LAN"),
        shortcut: String::new(),
        keywords: "wake pc wake on lan wol power magic packet sleep".into(),
        base_boost: 72,
    });
    out.push(PaletteCandidate {
        id: "action:sync_now".into(),
        title: tr!("CommandPalette", "Sync now"),
        subtitle: tr!("CommandPalette", "Reconnect and refresh"),
        category: tr!("CommandPalette", "Actions"),
        icon: "refresh".into(),
        badge: String::new(),
        shortcut: String::new(),
        keywords: "sync now reconnect refresh devices status".into(),
        base_boost: 70,
    });
    out.push(PaletteCandidate {
        id: "action:doctor".into(),
        title: tr!("CommandPalette", "Connection Doctor"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "bolt".into(),
        badge: String::new(),
        shortcut: String::new(),
        keywords: format!(
            "connection doctor diagnose troubleshoot firewall network fix repair {}",
            tr!("CommandPalette", "Diagnose and fix firewall, discovery, or network issues")
        ),
        base_boost: 68,
    });
    out.push(PaletteCandidate {
        id: "action:web_share".into(),
        title: tr!("CommandPalette", "Share by QR code"),
        subtitle: tr!("CommandPalette", "Files and text, to any browser nearby"),
        category: tr!("CommandPalette", "Actions"),
        icon: "qr".into(),
        badge: String::new(),
        shortcut: String::new(),
        keywords: "share qr code browser send receive files link nearby localsend web".into(),
        base_boost: 66,
    });
    out.push(PaletteCandidate {
        id: "action:pair".into(),
        title: tr!("CommandPalette", "Pair a new phone"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "plus".into(),
        badge: String::new(),
        shortcut: String::new(),
        keywords: format!(
            "pair new phone add device qr code link connect {}",
            tr!("CommandPalette", "Show QR code and pairing code to link another phone")
        ),
        base_boost: 64,
    });
    out.push(PaletteCandidate {
        id: "action:features_guide".into(),
        title: tr!("CommandPalette", "Features guide"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "book".into(),
        badge: tr!("CommandPalette", "Guide"),
        shortcut: String::new(),
        keywords: format!(
            "features guide help documentation handbook how to capabilities show me {}",
            tr!("CommandPalette", "Browse every feature, live capability status, and where to find them")
        ),
        base_boost: 67,
    });
    out.push(PaletteCandidate {
        id: "action:setup_walkthrough".into(),
        title: tr!("CommandPalette", "Setup walkthrough"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Actions"),
        icon: "compass".into(),
        badge: tr!("CommandPalette", "Setup"),
        shortcut: String::new(),
        keywords: "setup walkthrough onboarding welcome guide tour start first run".into(),
        base_boost: 63,
    });
    if has_primary {
        out.push(PaletteCandidate {
            id: "action:customize_home".into(),
            title: tr!("CommandPalette", "Customize Home"),
            subtitle: String::new(),
            category: tr!("CommandPalette", "Actions"),
            icon: "edit".into(),
            badge: String::new(),
            shortcut: "Ctrl+E".into(),
            keywords: format!(
                "customize home arrange layout cards edit move resize hide add dashboard {}",
                tr!("CommandPalette", "Move, resize, hide or add the cards on Home")
            ),
            base_boost: 62,
        });
    }
    out.push(quit_candidate());
}

/// Step 2: quick Toggles for the primary phone.
fn push_primary_toggles(
    out: &mut Vec<PaletteCandidate>,
    primary: &PaletteDevice,
    cur: Option<&PhoneToggles>,
) {
    let &(_, dev_id, ref dev_name, _) = primary;
    let on_off = |on: bool| if on { tr!("CommandPalette", "On") } else { tr!("CommandPalette", "Off") };
    let dnd_badge = cur.map(|t| on_off(t.dnd)).unwrap_or_default();
    let flash_badge = cur.and_then(|t| t.flashlight).map(on_off).unwrap_or_default();
    let wifi_badge = cur.map(|t| on_off(t.wifi)).unwrap_or_default();
    let bt_badge = cur.map(|t| on_off(t.bluetooth)).unwrap_or_default();

    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:dnd"),
        title: tr!("CommandPalette", "Toggle Do Not Disturb"),
        subtitle: dev_name.clone(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "moon".into(),
        badge: dnd_badge,
        shortcut: String::new(),
        keywords: format!("toggle dnd do not disturb quiet silence {dev_name}"),
        base_boost: 62,
    });
    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:flashlight"),
        title: tr!("CommandPalette", "Toggle Flashlight"),
        subtitle: dev_name.clone(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "flashlight".into(),
        badge: flash_badge,
        shortcut: String::new(),
        keywords: format!("toggle flashlight torch light lamp {dev_name}"),
        base_boost: 61,
    });
    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:ringer:{}", nectarlink_core::ringer_modes::RING),
        title: tr!("CommandPalette", "Ringer: Sound"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "speaker".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("ringer sound normal unmute ringtone {dev_name}"),
        base_boost: 56,
    });
    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:ringer:vibrate"),
        title: tr!("CommandPalette", "Ringer: Vibrate"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "ring".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("ringer vibrate haptic {dev_name}"),
        base_boost: 55,
    });
    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:ringer:silent"),
        title: tr!("CommandPalette", "Ringer: Silent"),
        subtitle: String::new(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "soundOff".into(),
        badge: dev_name.clone(),
        shortcut: String::new(),
        keywords: format!("ringer silent mute quiet {dev_name}"),
        base_boost: 55,
    });
    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:wifi"),
        title: tr!("CommandPalette", "Toggle Wi-Fi"),
        subtitle: dev_name.clone(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "wifi".into(),
        badge: wifi_badge,
        shortcut: String::new(),
        keywords: format!("toggle wifi wireless network {dev_name}"),
        base_boost: 54,
    });
    out.push(PaletteCandidate {
        id: format!("toggle:{dev_id}:bluetooth"),
        title: tr!("CommandPalette", "Toggle Bluetooth"),
        subtitle: dev_name.clone(),
        category: tr!("CommandPalette", "Quick Toggles"),
        icon: "bluetooth".into(),
        badge: bt_badge,
        shortcut: String::new(),
        keywords: format!("toggle bluetooth bt {dev_name}"),
        base_boost: 54,
    });
}

/// Step 3: a phone's contacts and conversations ("Text <contact>", "Call
/// <contact>") and its apps ("Mirror <app>").
fn push_device_people_and_apps(out: &mut Vec<PaletteCandidate>, device: &PaletteDevice, lists: DeviceLists) {
    let (_, dev_id, dev_name, _) = device;
    let DeviceLists { recipients, contacts, apps } = lists;
    let mut seen_text = HashSet::new();
    for (title, sub, thread_id) in recipients {
        let clean = title.trim();
        if clean.is_empty() {
            continue;
        }
        let key = fold(clean);
        if !seen_text.insert(key) {
            continue;
        }
        let sub_text = if sub.trim().is_empty() || sub.trim() == clean {
            String::new()
        } else {
            format!("{sub} · {dev_name}")
        };
        out.push(PaletteCandidate {
            id: format!("text_thread:{dev_id}:{thread_id}"),
            title: tr!("CommandPalette", "Text %1", clean),
            subtitle: sub_text,
            category: tr!("CommandPalette", "Messages"),
            icon: "messages".into(),
            badge: dev_name.clone(),
            shortcut: String::new(),
            keywords: format!("text message sms chat reply {clean} {sub} {dev_name}"),
            base_boost: 60,
        });
    }

    let mut seen_call = HashSet::new();
    for (name, number) in contacts {
        let clean_name = name.trim();
        let clean_num = number.trim();
        if clean_name.is_empty() || clean_num.is_empty() {
            continue;
        }
        let text_key = fold(clean_name);
        if seen_text.insert(text_key) {
            out.push(PaletteCandidate {
                id: format!("text_contact:{dev_id}:{clean_num}\t{clean_name}"),
                title: tr!("CommandPalette", "Text %1", clean_name),
                subtitle: format!("{clean_num} · {dev_name}"),
                category: tr!("CommandPalette", "Messages"),
                icon: "messages".into(),
                badge: dev_name.clone(),
                shortcut: String::new(),
                keywords: format!("text message sms chat {clean_name} {clean_num} {dev_name}"),
                base_boost: 52,
            });
        }
        let call_key = format!("{}|{}", fold(clean_name), clean_num);
        if seen_call.insert(call_key) {
            let subtitle =
                if clean_name == clean_num { String::new() } else { format!("{clean_num} · {dev_name}") };
            out.push(PaletteCandidate {
                id: format!("call_contact:{dev_id}:{clean_num}"),
                title: tr!("CommandPalette", "Call %1", clean_name),
                subtitle,
                category: tr!("CommandPalette", "Calls"),
                icon: "call".into(),
                badge: dev_name.clone(),
                shortcut: String::new(),
                keywords: format!("call dial phone ring {clean_name} {clean_num} {dev_name}"),
                base_boost: 58,
            });
        }
    }

    for (idx, (pkg, label, profile_kind)) in apps.into_iter().enumerate() {
        let boost = if idx < 5 { 57 } else { 48 };
        let (_, user_id) = nectarlink_core::parse_app_key(&pkg).unwrap_or((pkg.as_str(), None));
        let badge = match (profile_kind.as_deref(), user_id) {
            (Some("work"), Some(_)) => tr!("CommandPalette", "%1 · Work", dev_name),
            (_, Some(_)) => tr!("CommandPalette", "%1 · Clone", dev_name),
            _ => dev_name.clone(),
        };
        out.push(PaletteCandidate {
            id: format!("mirror_app:{dev_id}:{pkg}\t{label}"),
            title: tr!("CommandPalette", "Mirror %1", label),
            subtitle: String::new(),
            category: tr!("CommandPalette", "Mirror Apps"),
            icon: "mirror".into(),
            badge,
            shortcut: String::new(),
            keywords: format!("mirror app open launch window {label} {pkg} {dev_name}"),
            base_boost: boost,
        });
    }
}

/// Step 4: navigation pages, and with more than one phone, switching between them.
fn push_navigation(
    out: &mut Vec<PaletteCandidate>,
    devices: &[PaletteDevice],
    multi: bool,
    adb_commands: bool,
) {
    // Each has what's on it as words to find it by, in the app's language. The
    // English title is there too, so English words find a page in any language.
    let nav_pages = [
        (
            "home",
            "Go to Home",
            tr!("CommandPalette", "Go to Home"),
            tr!("CommandPalette", "Device status, quick toggles, transfers, and notifications"),
            "home",
        ),
        (
            "notifications",
            "Go to Notifications",
            tr!("CommandPalette", "Go to Notifications"),
            tr!("CommandPalette", "Current phone notifications, inline replies, and actions"),
            "bell",
        ),
        (
            "chat",
            "Go to Chat",
            tr!("CommandPalette", "Go to Chat"),
            tr!("CommandPalette", "Notes and files between your devices"),
            "messages",
        ),
        (
            "messages",
            "Go to Messages",
            tr!("CommandPalette", "Go to Messages"),
            tr!("CommandPalette", "SMS, MMS, RCS, and chat conversations"),
            "messages",
        ),
        (
            "calls",
            "Go to Calls",
            tr!("CommandPalette", "Go to Calls"),
            tr!("CommandPalette", "Call history, contacts, and dialpad"),
            "call",
        ),
        (
            "photos",
            "Go to Photos",
            tr!("CommandPalette", "Go to Photos"),
            tr!("CommandPalette", "Recent photos, screenshots, and videos from your phone"),
            "photo",
        ),
        (
            "apps",
            "Go to Apps and Mirroring",
            tr!("CommandPalette", "Go to Apps and Mirroring"),
            tr!("CommandPalette", "Mirror your phone screen or open individual apps"),
            "apps",
        ),
        (
            "deck",
            "Go to Deck",
            tr!("CommandPalette", "Go to Deck"),
            tr!("CommandPalette", "Your tiles"),
            "deck",
        ),
        (
            "timeline",
            "Go to Timeline",
            tr!("CommandPalette", "Go to Timeline"),
            tr!(
                "CommandPalette",
                "Files, photos, clips, links and recordings that went between your devices"
            ),
            "history",
        ),
        (
            "guide",
            "Go to Features guide",
            tr!("CommandPalette", "Go to Features guide"),
            tr!("CommandPalette", "Searchable guide to every feature, status badge, and shortcut"),
            "book",
        ),
        (
            "settings",
            "Go to Settings",
            tr!("CommandPalette", "Go to Settings"),
            tr!("CommandPalette", "Appearance, hotkeys, webcam, recordings, and permissions"),
            "settings",
        ),
    ];
    // Only while the user has turned adb commands on (#1733).
    let adb = adb_commands.then(|| {
        ("adb", "Go to adb commands", tr!("CommandPalette", "Go to adb commands"), String::new(), "terminal")
    });
    for (page, english, title, words, icon) in nav_pages.into_iter().chain(adb) {
        out.push(PaletteCandidate {
            id: format!("nav:{page}"),
            title,
            subtitle: String::new(),
            category: tr!("CommandPalette", "Navigation"),
            icon: icon.into(),
            badge: tr!("CommandPalette", "Page"),
            shortcut: String::new(),
            keywords: format!("navigate go to open page {page} {english} {words}"),
            base_boost: 50,
        });
    }
    if multi {
        for (idx, _, dev_name, online) in devices {
            out.push(PaletteCandidate {
                id: format!("nav_device:{idx}"),
                title: tr!("CommandPalette", "Switch to %1", dev_name),
                subtitle: if *online {
                    tr!("CommandPalette", "Connected")
                } else {
                    tr!("CommandPalette", "Offline")
                },
                category: tr!("CommandPalette", "Navigation"),
                icon: "phone".into(),
                badge: tr!("CommandPalette", "Device"),
                shortcut: String::new(),
                keywords: format!("switch device phone {dev_name}"),
                base_boost: 49,
            });
        }
    }
}

/// Step 5: recent clipboard items from local SQLite.
fn push_recent_clips(out: &mut Vec<PaletteCandidate>, clips: Vec<ClipboardHistoryEntry>) {
    for entry in clips.into_iter().take(10) {
        let preview: String = match entry.kind {
            ClipboardItemKind::Text => {
                let single_line: String =
                    entry.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
                let mut chars = single_line.chars();
                let head: String = chars.by_ref().take(60).collect();
                if chars.next().is_some() { format!("{head}…") } else { head }
            }
            ClipboardItemKind::Image => tr!("CommandPalette", "Copied image"),
        };
        if preview.is_empty() {
            continue;
        }
        out.push(PaletteCandidate {
            id: format!("clip_copy:{}", entry.id),
            title: tr!("CommandPalette", "Copy: %1", preview),
            subtitle: tr!("CommandPalette", "From %1", entry.device_name),
            category: tr!("CommandPalette", "Clipboard"),
            icon: "copy".into(),
            badge: if entry.pinned { tr!("CommandPalette", "Pinned") } else { String::new() },
            shortcut: String::new(),
            keywords: format!("clipboard history copy paste {preview} {}", entry.device_name),
            base_boost: if entry.pinned { 46 } else { 40 },
        });
    }
}

/// Step 5: recent timeline files from local SQLite. Whether each is still there
/// is found out when it's opened: a folder on a drive that's asleep can take
/// seconds to say, and the palette would wait for it.
fn push_recent_files(out: &mut Vec<PaletteCandidate>, timeline_entries: Vec<TimelineEntry>) {
    for item in timeline_entries.into_iter().take(12) {
        let target = item.target.lines().next().unwrap_or("").trim();
        if target.is_empty() {
            continue;
        }
        let icon = match item.kind {
            TimelineKind::Photo => "photo",
            TimelineKind::Recording => "mic",
            TimelineKind::File => "folder",
            _ => continue,
        };
        out.push(PaletteCandidate {
            id: format!("timeline_open:{target}"),
            title: tr!("CommandPalette", "Open %1", item.title),
            subtitle: if item.detail.trim().is_empty() {
                item.device_name.clone()
            } else {
                format!("{} · {}", item.detail, item.device_name)
            },
            category: tr!("CommandPalette", "Recent Activity"),
            icon: icon.into(),
            badge: match item.kind {
                TimelineKind::Photo => tr!("CommandPalette", "Photo"),
                TimelineKind::Recording => tr!("CommandPalette", "Recording"),
                _ => tr!("CommandPalette", "File"),
            },
            shortcut: String::new(),
            keywords: format!("open recent file timeline {} {}", item.title, item.device_name),
            base_boost: 42,
        });
    }
}

/// "Call" and "Text" for a phone number on the clipboard, at the top of the
/// list: copy a number anywhere, open the palette with its shortcut, press
/// Enter (#83). Nothing when the clipboard holds no number or no phone is paired.
pub(super) fn clipboard_number_candidates(
    candidates: &[PaletteCandidate],
    clip: &str,
) -> Vec<PaletteCandidate> {
    let Some(number) = nectarlink_core::classify_clip(clip)
        .filter(|s| s.kind == nectarlink_core::ClipKind::PhoneNumber)
        .map(|s| s.target)
    else {
        return Vec::new();
    };
    let Some(dev_id) = candidates.iter().find_map(|c| {
        c.id.strip_prefix("action:send_clipboard:")
            .or_else(|| c.id.strip_prefix("action:ring:"))
            .map(str::to_owned)
    }) else {
        return Vec::new();
    };
    vec![
        PaletteCandidate {
            id: format!("call_contact:{dev_id}:{number}"),
            title: tr!("CommandPalette", "Call %1", number),
            subtitle: tr!("CommandPalette", "Copied number"),
            category: tr!("CommandPalette", "Calls"),
            icon: "call".into(),
            badge: tr!("CommandPalette", "Dial"),
            shortcut: String::new(),
            keywords: "clipboard copied".into(),
            base_boost: CLIPBOARD_BOOST,
        },
        PaletteCandidate {
            id: format!("text_contact:{dev_id}:{number}\t{number}"),
            title: tr!("CommandPalette", "Text %1", number),
            subtitle: tr!("CommandPalette", "Copied number"),
            category: tr!("CommandPalette", "Messages"),
            icon: "messages".into(),
            badge: tr!("CommandPalette", "New"),
            shortcut: String::new(),
            keywords: "clipboard copied".into(),
            base_boost: CLIPBOARD_BOOST - 1,
        },
    ]
}

/// Quit NectarLink (#814). Last on an empty search, so it never sits above
/// the everyday actions; "quit", "exit" and the like find it first.
pub(super) fn quit_candidate() -> PaletteCandidate {
    PaletteCandidate {
        id: "action:quit".into(),
        title: tr!("CommandPalette", "Quit NectarLink"),
        subtitle: tr!("CommandPalette", "Also stops it in the background"),
        category: tr!("CommandPalette", "Actions"),
        icon: "power".into(),
        badge: String::new(),
        shortcut: if cfg!(target_os = "macos") { "⌘Q" } else { "Ctrl+Q" }.into(),
        keywords: "quit exit close stop shut down end".into(),
        base_boost: 1,
    }
}
