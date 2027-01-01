// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn sample_candidates() -> Vec<PaletteCandidate> {
    let dev = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
    vec![
        PaletteCandidate {
            id: format!("action:send_clipboard:{dev}"),
            title: "Send clipboard".into(),
            subtitle: String::new(),
            category: "Actions".into(),
            icon: "clipboard".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "send clipboard copy paste share text image Pixel 9".into(),
            base_boost: 95,
        },
        PaletteCandidate {
            id: format!("action:ring:{dev}"),
            title: "Find phone".into(),
            subtitle: "Rings at full volume".into(),
            category: "Actions".into(),
            icon: "ring".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "find my phone ring locate alarm lost Pixel 9".into(),
            base_boost: 92,
        },
        PaletteCandidate {
            id: format!("action:open_last_photo:{dev}"),
            title: "Open last photo".into(),
            subtitle: String::new(),
            category: "Actions".into(),
            icon: "photo".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "open last photo latest picture screenshot Pixel 9".into(),
            base_boost: 90,
        },
        PaletteCandidate {
            id: "action:toggle_shelf".into(),
            title: "Open Shelf".into(),
            subtitle: "Slide-out edge panel with latest photo, screenshot, clipboard, and recent files"
                .into(),
            category: "Actions".into(),
            icon: "folder".into(),
            badge: "Shelf".into(),
            shortcut: "Ctrl+Alt+S".into(),
            keywords: "shelf panel edge drop zone latest photo screenshot clipboard recent files drag".into(),
            base_boost: 91,
        },
        PaletteCandidate {
            id: "action:continuity_photo".into(),
            title: "Take photo with phone".into(),
            subtitle: "Pastes into the window you're in".into(),
            category: "Actions".into(),
            icon: "camera".into(),
            badge: "Camera".into(),
            shortcut: "Ctrl+Alt+C".into(),
            keywords: "take photo with phone continuity camera capture".into(),
            base_boost: 88,
        },
        PaletteCandidate {
            id: "action:continuity_scan".into(),
            title: "Scan document with phone".into(),
            subtitle: "Pastes into the window you're in".into(),
            category: "Actions".into(),
            icon: "scan".into(),
            badge: "Camera".into(),
            shortcut: "Ctrl+Alt+D".into(),
            keywords: "scan document with phone continuity camera receipt".into(),
            base_boost: 86,
        },
        PaletteCandidate {
            id: format!("action:record_voice:{dev}"),
            title: "Open voice recordings".into(),
            subtitle: "Pixel 9".into(),
            category: "Actions".into(),
            icon: "mic".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "record voice audio memo note recordings".into(),
            base_boost: 84,
        },
        PaletteCandidate {
            id: "action:wake_pc".into(),
            title: "Wake PC".into(),
            subtitle: "Ready on Ethernet".into(),
            category: "Actions".into(),
            icon: "power".into(),
            badge: "Wake-on-LAN".into(),
            shortcut: String::new(),
            keywords: "wake pc wake on lan wol power magic packet".into(),
            base_boost: 72,
        },
        PaletteCandidate {
            id: format!("text_contact:{dev}:+15550101\tAlice Rivera"),
            title: "Text Alice Rivera".into(),
            subtitle: "+15550101 · Pixel 9".into(),
            category: "Messages".into(),
            icon: "messages".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "text message sms chat Alice Rivera +15550101".into(),
            base_boost: 60,
        },
        PaletteCandidate {
            id: format!("call_contact:{dev}:+15550101"),
            title: "Call Alice Rivera".into(),
            subtitle: "+15550101 · Pixel 9".into(),
            category: "Calls".into(),
            icon: "call".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "call dial phone ring Alice Rivera +15550101".into(),
            base_boost: 58,
        },
        PaletteCandidate {
            id: format!("mirror_app:{dev}:com.whatsapp\tWhatsApp"),
            title: "Mirror WhatsApp".into(),
            subtitle: String::new(),
            category: "Mirror Apps".into(),
            icon: "mirror".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "mirror app open launch window WhatsApp com.whatsapp".into(),
            base_boost: 57,
        },
    ]
}

#[test]
fn fuzzy_search_ranks_all_planned_palette_commands() {
    let candidates = sample_candidates();

    let top = |q: &str| filter_and_rank(&candidates, q).first().unwrap().title.clone();
    assert_eq!(top("send clip"), "Send clipboard");
    assert_eq!(top("sndclp"), "Send clipboard");
    assert_eq!(top("find phone"), "Find phone");
    assert_eq!(top("text alice"), "Text Alice Rivera");
    assert_eq!(top("call alice"), "Call Alice Rivera");
    assert_eq!(top("last photo"), "Open last photo");
    assert_eq!(top("shelf"), "Open Shelf");
    assert_eq!(top("mirror whatsapp"), "Mirror WhatsApp");
    assert_eq!(top("record voice"), "Open voice recordings");
    assert_eq!(top("take photo"), "Take photo with phone");
    assert_eq!(top("scan doc"), "Scan document with phone");
    assert_eq!(top("wake pc"), "Wake PC");
}

#[test]
fn chinese_names_are_found_by_pinyin() {
    let mut candidates = sample_candidates();
    let chinese = [
        ("mirror_app:dev:com.tencent.mm\t微信", "Mirror 微信", "Mirror Apps", 57),
        ("mirror_app:dev:cmb.pb\t招商银行", "Mirror 招商银行", "Mirror Apps", 48),
        ("call_contact:dev:+8613800000000", "Call 王小明", "Calls", 58),
    ];
    for (id, title, category, boost) in chinese {
        candidates.push(PaletteCandidate {
            id: id.into(),
            title: title.into(),
            subtitle: "Pixel 9".into(),
            category: category.into(),
            icon: "mirror".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: format!("mirror app open launch window {title}"),
            base_boost: boost,
        });
    }

    let top = |q: &str| filter_and_rank(&candidates, q).first().unwrap().title.clone();
    assert_eq!(top("wx"), "Mirror 微信");
    assert_eq!(top("weixin"), "Mirror 微信");
    assert_eq!(top("mirror wx"), "Mirror 微信");
    assert_eq!(top("zsyh"), "Mirror 招商银行");
    assert_eq!(top("wxm"), "Call 王小明");
    // English queries still find English commands first.
    assert_eq!(top("wake pc"), "Wake PC");
    assert_eq!(top("mirror whatsapp"), "Mirror WhatsApp");
}

#[test]
fn names_are_found_in_lowercase_in_any_alphabet() {
    let mut candidates = sample_candidates();
    for name in ["Иван Петров", "Ángel Ruiz", "Ömer Kaya", "Łukasz Nowak"] {
        candidates.push(PaletteCandidate {
            id: format!("call_contact:dev:{name}"),
            title: format!("Call {name}"),
            subtitle: "Pixel 9".into(),
            category: "Calls".into(),
            icon: "call".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: format!("call dial phone ring {name}"),
            base_boost: 58,
        });
    }
    let top = |q: &str| filter_and_rank(&candidates, q).first().unwrap().title.clone();
    assert_eq!(top("иван"), "Call Иван Петров");
    assert_eq!(top("ángel"), "Call Ángel Ruiz");
    assert_eq!(top("ömer"), "Call Ömer Kaya");
    assert_eq!(top("łukasz"), "Call Łukasz Nowak");
}

#[test]
fn quit_is_found_by_name_and_never_leads_the_empty_list() {
    let mut candidates = sample_candidates();
    candidates.push(quit_candidate());
    for query in ["quit", "exit", "Quit NectarLink", "shut down"] {
        assert_eq!(filter_and_rank(&candidates, query)[0].id, "action:quit", "{query}");
    }
    let first = filter_and_rank(&candidates, "");
    assert_ne!(first[0].id, "action:quit");
    if let Some(pos) = first.iter().position(|c| c.id == "action:quit") {
        assert_eq!(pos, first.len() - 1, "Quit sits below every other action");
    }
}

#[test]
fn synthesizes_direct_text_and_call_actions_for_unlisted_numbers() {
    let candidates = sample_candidates();

    let text_res = filter_and_rank(&candidates, "Text +1 555 0199");
    assert_eq!(text_res[0].title, "Text +1 555 0199");
    assert!(text_res[0].id.starts_with("text_contact:"));

    let call_res = filter_and_rank(&candidates, "Call +1 555 0199");
    assert_eq!(call_res[0].title, "Call +1 555 0199");
    assert!(call_res[0].id.starts_with("call_contact:"));
}

#[test]
fn a_copied_number_is_offered_first() {
    let mut candidates = sample_candidates();
    let copied = clipboard_number_candidates(&candidates, "+1 (415) 555-0199");
    assert_eq!(copied.len(), 2);
    candidates.extend(copied);
    let first = filter_and_rank(&candidates, "");
    assert!(
        first[0].id.starts_with("call_contact:") && first[0].title.contains("4155550199"),
        "{}",
        first[0].title
    );
    assert!(first[1].id.starts_with("text_contact:"));

    assert!(clipboard_number_candidates(&sample_candidates(), "just some text").is_empty());
    assert!(clipboard_number_candidates(&[], "+1 (415) 555-0199").is_empty(), "no phone to call from");
}

#[test]
fn search_across_500_candidates_stays_fast() {
    let mut candidates = sample_candidates();
    let dev = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
    for i in 0..500 {
        candidates.push(PaletteCandidate {
            id: format!("call_contact:{dev}:+1555{i:04}"),
            title: format!("Call Contact Number {i}"),
            subtitle: format!("+1555{i:04} · Pixel 9"),
            category: "Calls".into(),
            icon: "call".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: format!("call contact {i} +1555{i:04}"),
            base_boost: 40,
        });
    }

    // The fastest of a few runs: one run can be slowed by whatever else the
    // machine (or a CI runner) is doing, which says nothing about the search.
    let mut fastest = std::time::Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let results = filter_and_rank(&candidates, "mirror whatsapp");
        fastest = fastest.min(start.elapsed());
        assert_eq!(results.first().map(|c| c.title.as_str()), Some("Mirror WhatsApp"));
    }
    // A few ms here in a debug build, 44 on a busy PC. The limit is far off:
    // it catches a search that grows out of hand, not a slow machine.
    assert!(
        fastest.as_millis() < 1_000,
        "expected < 1 s fuzzy search for 500+ candidates, took {} ms",
        fastest.as_millis()
    );
}

/// The sample commands, the pages the tests name, and Settings.
fn with_settings() -> Vec<PaletteCandidate> {
    let mut all = sample_candidates();
    let send = all[0].clone();
    for (page, title) in [("notifications", "Go to Notifications"), ("settings", "Go to Settings")] {
        all.push(PaletteCandidate {
            id: format!("nav:{page}"),
            title: title.into(),
            subtitle: String::new(),
            category: "Navigation".into(),
            badge: "Page".into(),
            keywords: format!("navigate go to open page {page} {title}"),
            base_boost: 50,
            ..send.clone()
        });
    }
    all.push(quit_candidate());
    all.extend(setting_candidates(crate::settings_index::targets(true)));
    all
}

#[test]
fn settings_are_found_and_open_on_their_row() {
    let all = with_settings();
    let top = |q: &str| filter_and_rank(&all, q).first().map(|c| c.id.clone()).unwrap_or_default();
    assert_eq!(top("dark mode"), "settings:appearance:Mode");
    assert_eq!(top("download folder"), "settings:files:Save received files in");
    assert_eq!(top("clipboard history"), "settings:storage:Clipboard history");
    assert_eq!(top("appearance"), "settings:appearance");
    assert_eq!(top("telemetry"), "settings:storage:Send a daily count");
    let found = filter_and_rank(&all, "dark mode");
    assert_eq!((found[0].subtitle.as_str(), found[0].category.as_str()), ("Appearance", "Settings"));
    assert_eq!(
        execute("settings:appearance:Mode"),
        Some(PaletteUiAction::OpenSetting { link: "settings:appearance:Mode".into() })
    );
}

#[test]
fn what_the_palette_does_comes_before_a_setting_that_fits_as_well() {
    let all = with_settings();
    let top = |q: &str| filter_and_rank(&all, q).first().map(|c| c.title.clone()).unwrap_or_default();
    for (query, title) in [
        ("notifications", "Go to Notifications"),
        ("settings", "Go to Settings"),
        ("send clipboard", "Send clipboard"),
        ("find phone", "Find phone"),
        ("wake pc", "Wake PC"),
        ("mirror whatsapp", "Mirror WhatsApp"),
        ("quit", "Quit NectarLink"),
    ] {
        let expected = all.iter().any(|c| c.title == title);
        assert!(expected, "{title} is there to be found");
        assert_eq!(top(query), title, "{query}");
    }
}

#[test]
fn settings_stay_out_of_the_list_the_palette_opens_with() {
    let shown = filter_and_rank(&with_settings(), "");
    assert!(!shown.is_empty() && shown.iter().all(|c| !c.id.starts_with(SETTING_PREFIX)));
}

/// The candidates for a given state, built by the same providers the open
/// palette uses (`build_candidates` itself needs the running app).
mod built {
    use super::*;
    use std::{
        collections::HashMap,
        path::{Path, PathBuf},
    };

    use nectarlink_core::{ClipboardHistoryEntry, HandoffKind, HandoffLink, PhoneToggles, TimelineEntry};

    fn phone(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn clip(id: &str, kind: ClipboardItemKind, text: &str, pinned: bool) -> ClipboardHistoryEntry {
        ClipboardHistoryEntry {
            id: id.into(),
            kind,
            text: text.into(),
            mime: None,
            device_name: "Pixel 9".into(),
            device_id: Some(phone(1)),
            incoming: true,
            timestamp: 1_700_000_000,
            pinned,
        }
    }

    fn timeline(kind: TimelineKind, title: &str, detail: &str, target: &Path) -> TimelineEntry {
        TimelineEntry {
            id: 1,
            kind,
            device_id: phone(1),
            device_name: "Pixel 9".into(),
            incoming: true,
            timestamp: 1_700_000_000,
            title: title.into(),
            detail: detail.into(),
            target: target.display().to_string(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: None,
            clip_available: false,
        }
    }

    /// A folder of its own, with a photo and a recording that are there.
    struct Files {
        dir: PathBuf,
        photo: PathBuf,
        recording: PathBuf,
    }

    impl Files {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nl-palette-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let photo = dir.join("beach.jpg");
            let recording = dir.join("memo.m4a");
            std::fs::write(&photo, b"jpg").unwrap();
            std::fs::write(&recording, b"m4a").unwrap();
            Self { dir, photo, recording }
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Two phones: Pixel 9 (preferred, online) with toggles, conversations,
    /// contacts and apps, and Galaxy Tab (offline) with nothing; clipboard
    /// history and timeline entries; a phone number on the clipboard.
    fn representative(files: &Files) -> PaletteInputs {
        let (a, b) = (phone(1), phone(2));
        let settings = Settings {
            shelf_hotkey: "Ctrl+Alt+S".into(),
            continuity_photo_hotkey: "Ctrl+Alt+C".into(),
            continuity_scan_hotkey: "Ctrl+Alt+D".into(),
            ..Settings::default()
        };
        let devices = vec![(0, a, "Pixel 9".to_owned(), true), (1, b, "Galaxy Tab".to_owned(), false)];
        let toggles = HashMap::from([(
            a,
            PhoneToggles {
                dnd: true,
                ringer: "ring".into(),
                flashlight: None,
                volume: 50,
                brightness: 50,
                wifi: true,
                bluetooth: false,
                location: None,
                ring_volume: None,
                notification_volume: None,
                alarm_volume: None,
                auto_brightness: None,
            },
        )]);
        let pixel = DeviceLists {
            recipients: vec![
                ("Alice Rivera".into(), "+15550101".into(), "t1".into()),
                // The same name again, in other case: offered once.
                ("alice rivera".into(), String::new(), "t2".into()),
                ("  ".into(), String::new(), "t3".into()),
                ("Mum".into(), "Mum".into(), "t4".into()),
            ],
            contacts: vec![
                // Already texted above: only the call is new.
                ("Alice Rivera".into(), "+15550101".into()),
                ("Bob".into(), "+15550102".into()),
                ("Bob".into(), "+15550102".into()),
                (String::new(), "+15550104".into()),
                ("+15550105".into(), "+15550105".into()),
            ],
            apps: vec![
                ("com.whatsapp".into(), "WhatsApp".into(), None),
                ("com.slack.10".into(), "Slack".into(), Some("work".into())),
                ("com.whatsapp.11".into(), "WhatsApp".into(), None),
                ("org.maps".into(), "Maps".into(), None),
                ("org.notes".into(), "Notes".into(), None),
                ("org.clock".into(), "Clock".into(), None),
            ],
        };
        let tab = DeviceLists { recipients: Vec::new(), contacts: Vec::new(), apps: Vec::new() };
        let clips = vec![
            clip("c1", ClipboardItemKind::Text, "first line\n\n  second line", false),
            clip("c2", ClipboardItemKind::Image, "", true),
            clip("c3", ClipboardItemKind::Text, "   ", false),
            clip("c4", ClipboardItemKind::Text, &"x".repeat(70), false),
        ];
        let entries = vec![
            timeline(TimelineKind::Photo, "beach.jpg", "2 MB", &files.photo),
            timeline(TimelineKind::File, "gone.pdf", "", &files.dir.join("gone.pdf")),
            timeline(TimelineKind::Clip, "text", "", &files.photo),
            timeline(TimelineKind::Recording, "memo.m4a", "", &files.recording),
        ];
        PaletteInputs {
            settings,
            primary: primary_device(&devices, Some(a)),
            devices,
            ruled_out: Default::default(),
            toggles,
            wake_subtitle: "Ready on Ethernet".into(),
            shelf_open: false,
            handoff: None,
            notifications_paused: false,
            island_hidden: false,
            own_popups: false,
            typing_active: false,
            webcam_streaming: false,
            device_lists: vec![pixel, tab],
            recent: Some((clips, entries)),
            clip: "+1 (415) 555-0199".into(),
        }
    }

    /// With an iPhone as the phone the commands are for, what it can't do is
    /// left out, and the other phone keeps all of its own.
    #[test]
    fn an_iphone_is_offered_only_what_it_does() {
        let files = Files::new("iphone");
        let whole = candidates(representative(&files));
        let mut inputs = representative(&files);
        let (iphone, tab) = (phone(1), phone(2));
        inputs.ruled_out = ACTION_FEATURES.iter().map(|(_, feature)| (iphone, *feature)).collect();
        let ids: Vec<String> = candidates(inputs).into_iter().map(|c| c.id).collect();
        for kept in ["action:send_clipboard:", "action:ring:", "action:handoff_file:"] {
            assert!(ids.contains(&format!("{kept}{iphone}")), "{kept}");
        }
        // The other phone can: what names no phone stays, and so does its own.
        for kept in ["action:continuity_photo".to_owned(), format!("action:open_last_photo:{tab}")] {
            assert!(ids.contains(&kept), "{kept}");
        }
        let left: Vec<&PaletteCandidate> = whole.iter().filter(|c| !ids.contains(&c.id)).collect();
        for start in ["action:mirror_screen:", "action:webcam:", "toggle:", "mirror_app:", "text_contact:"] {
            assert!(left.iter().any(|c| c.id.starts_with(start)), "{start} is offered");
        }
        assert!(left.iter().all(|c| c.id.contains(&iphone.to_string())), "only the iPhone's are left out");

        // The only phone there is: nothing for "the phone" either.
        let mut inputs = representative(&files);
        inputs.devices.truncate(1);
        inputs.device_lists.truncate(1);
        inputs.ruled_out = ACTION_FEATURES.iter().map(|(_, feature)| (iphone, *feature)).collect();
        let ids: Vec<String> = candidates(inputs).into_iter().map(|c| c.id).collect();
        assert!(!ids.iter().any(|id| id.starts_with("action:continuity_")), "{ids:?}");
        assert!(ids.contains(&"action:toggle_shelf".to_owned()));
    }

    fn summary(candidates: &[PaletteCandidate]) -> Vec<String> {
        candidates
            .iter()
            .map(|c| format!("{} | {} | {} | {} | {}", c.id, c.title, c.category, c.badge, c.base_boost))
            .collect()
    }

    #[test]
    fn a_representative_state_builds_these_candidates_in_this_order() {
        let files = Files::new("golden");
        let built = candidates(representative(&files));
        let (a, b) = (phone(1), phone(2));
        let x60 = "x".repeat(60);
        let photo = files.photo.display().to_string();
        let recording = files.recording.display().to_string();
        // Listed without looking at the disk; opening it says it's gone.
        let gone = files.dir.join("gone.pdf").display().to_string();
        let mut expected = vec![
            format!("action:send_clipboard:{a} | Send clipboard | Actions | Pixel 9 | 95"),
            format!("action:ring:{a} | Find phone | Actions | Pixel 9 | 92"),
            format!("action:open_last_photo:{a} | Open last photo | Actions | Pixel 9 | 90"),
            format!("action:record_voice:{a} | Open voice recordings | Actions | Pixel 9 | 84"),
            format!("action:wifi_share:{a} | Share a Wi-Fi network | Actions | Pixel 9 | 61"),
            "action:toggle_shelf | Open Shelf | Actions | Shelf | 91".to_owned(),
            "action:continuity_photo | Take photo with phone | Actions | Camera | 88".to_owned(),
            "action:continuity_scan | Scan document with phone | Actions | Camera | 86".to_owned(),
            "action:pause_notifications | Pause phone notifications | Actions |  | 60".to_owned(),
            "action:open_link | Open copied link on phone | Actions | Handoff | 78".to_owned(),
            format!("action:mirror_screen:{a} | Mirror phone screen | Actions | Pixel 9 | 80"),
            format!("action:type_on_phone:{a} | Type on phone with PC keyboard | Actions | Pixel 9 | 79"),
            format!("action:webcam:{a} | Use phone as webcam | Actions | Pixel 9 | 76"),
            format!("action:handoff_file:{a} | Hand off document to phone | Actions | Handoff · Doc | 77"),
            format!(
                "action:phone_storage:{a} | Browse phone storage in {} | Actions | Pixel 9 | 74",
                if cfg!(windows) {
                    "File Explorer"
                } else if cfg!(target_os = "macos") {
                    "Finder"
                } else {
                    "your file manager"
                }
            ),
            format!(
                "action:send_clipboard:{b} | Send clipboard to Galaxy Tab | Actions | Galaxy Tab (offline) | 68"
            ),
            format!("action:ring:{b} | Find Galaxy Tab | Actions | Galaxy Tab (offline) | 66"),
            format!(
                "action:open_last_photo:{b} | Open last photo from Galaxy Tab | Actions | Galaxy Tab (offline) | 65"
            ),
            "action:wake_pc | Wake PC | Actions | Wake-on-LAN | 72".to_owned(),
            "action:sync_now | Sync now | Actions |  | 70".to_owned(),
            "action:doctor | Connection Doctor | Actions |  | 68".to_owned(),
            "action:web_share | Share by QR code | Actions |  | 66".to_owned(),
            "action:pair | Pair a new phone | Actions |  | 64".to_owned(),
            "action:features_guide | Features guide | Actions | Guide | 67".to_owned(),
            "action:setup_walkthrough | Setup walkthrough | Actions | Setup | 63".to_owned(),
            "action:customize_home | Customize Home | Actions |  | 62".to_owned(),
            "action:quit | Quit NectarLink | Actions |  | 1".to_owned(),
            format!("toggle:{a}:dnd | Toggle Do Not Disturb | Quick Toggles | On | 62"),
            format!("toggle:{a}:flashlight | Toggle Flashlight | Quick Toggles |  | 61"),
            format!("toggle:{a}:ringer:ring | Ringer: Sound | Quick Toggles | Pixel 9 | 56"),
            format!("toggle:{a}:ringer:vibrate | Ringer: Vibrate | Quick Toggles | Pixel 9 | 55"),
            format!("toggle:{a}:ringer:silent | Ringer: Silent | Quick Toggles | Pixel 9 | 55"),
            format!("toggle:{a}:wifi | Toggle Wi-Fi | Quick Toggles | On | 54"),
            format!("toggle:{a}:bluetooth | Toggle Bluetooth | Quick Toggles | Off | 54"),
            format!("text_thread:{a}:t1 | Text Alice Rivera | Messages | Pixel 9 | 60"),
            format!("text_thread:{a}:t4 | Text Mum | Messages | Pixel 9 | 60"),
            format!("call_contact:{a}:+15550101 | Call Alice Rivera | Calls | Pixel 9 | 58"),
            format!("text_contact:{a}:+15550102\tBob | Text Bob | Messages | Pixel 9 | 52"),
            format!("call_contact:{a}:+15550102 | Call Bob | Calls | Pixel 9 | 58"),
            format!("text_contact:{a}:+15550105\t+15550105 | Text +15550105 | Messages | Pixel 9 | 52"),
            format!("call_contact:{a}:+15550105 | Call +15550105 | Calls | Pixel 9 | 58"),
            format!("mirror_app:{a}:com.whatsapp\tWhatsApp | Mirror WhatsApp | Mirror Apps | Pixel 9 | 57"),
            format!("mirror_app:{a}:com.slack.10\tSlack | Mirror Slack | Mirror Apps | Pixel 9 · Work | 57"),
            format!(
                "mirror_app:{a}:com.whatsapp.11\tWhatsApp | Mirror WhatsApp | Mirror Apps | Pixel 9 · Clone | 57"
            ),
            format!("mirror_app:{a}:org.maps\tMaps | Mirror Maps | Mirror Apps | Pixel 9 | 57"),
            format!("mirror_app:{a}:org.notes\tNotes | Mirror Notes | Mirror Apps | Pixel 9 | 57"),
            format!("mirror_app:{a}:org.clock\tClock | Mirror Clock | Mirror Apps | Pixel 9 | 48"),
        ];
        for (page, title) in [
            ("home", "Go to Home"),
            ("notifications", "Go to Notifications"),
            ("chat", "Go to Chat"),
            ("messages", "Go to Messages"),
            ("calls", "Go to Calls"),
            ("photos", "Go to Photos"),
            ("apps", "Go to Apps and Mirroring"),
            ("deck", "Go to Deck"),
            ("timeline", "Go to Timeline"),
            ("guide", "Go to Features guide"),
            ("settings", "Go to Settings"),
        ] {
            expected.push(format!("nav:{page} | {title} | Navigation | Page | 50"));
        }
        expected.extend([
            "nav_device:0 | Switch to Pixel 9 | Navigation | Device | 49".to_owned(),
            "nav_device:1 | Switch to Galaxy Tab | Navigation | Device | 49".to_owned(),
            "clip_copy:c1 | Copy: first line second line | Clipboard |  | 40".to_owned(),
            "clip_copy:c2 | Copy: Copied image | Clipboard | Pinned | 46".to_owned(),
            format!("clip_copy:c4 | Copy: {x60}… | Clipboard |  | 40"),
            format!("timeline_open:{photo} | Open beach.jpg | Recent Activity | Photo | 42"),
            format!("timeline_open:{gone} | Open gone.pdf | Recent Activity | File | 42"),
            format!("timeline_open:{recording} | Open memo.m4a | Recent Activity | Recording | 42"),
        ]);
        let summary = summary(&built);
        let (head, copied) = summary.split_at(summary.len() - 2);
        assert_eq!(head, expected);
        // Last, the copied number, on the primary phone.
        assert!(
            copied[0].starts_with(&format!("call_contact:{a}:")) && copied[0].contains("4155550199"),
            "{copied:?}"
        );
        assert!(copied[1].starts_with(&format!("text_contact:{a}:")), "{copied:?}");
        assert_eq!(built[built.len() - 2].base_boost, CLIPBOARD_BOOST);
    }

    #[test]
    fn the_details_each_provider_fills_in() {
        let files = Files::new("details");
        let built = candidates(representative(&files));
        let find = |id: &str| built.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id}"));
        let a = phone(1);

        let shelf = find("action:toggle_shelf");
        assert_eq!((shelf.icon.as_str(), shelf.shortcut.as_str()), ("folder", "Ctrl+Alt+S"));
        assert_eq!(find("action:continuity_photo").shortcut, "Ctrl+Alt+C");
        assert_eq!(find("action:continuity_scan").shortcut, "Ctrl+Alt+D");
        assert_eq!(find("action:wake_pc").subtitle, "Ready on Ethernet");
        let send = find(&format!("action:send_clipboard:{a}"));
        assert_eq!(send.subtitle, "", "its title says it");
        assert_eq!(send.keywords, "send clipboard copy paste share text image Pixel 9");
        assert_eq!(find(&format!("text_thread:{a}:t1")).subtitle, "+15550101 · Pixel 9");
        assert_eq!(find(&format!("text_thread:{a}:t4")).subtitle, "");
        assert_eq!(find(&format!("call_contact:{a}:+15550105")).subtitle, "");
        assert_eq!(find(&format!("call_contact:{a}:+15550102")).subtitle, "+15550102 · Pixel 9");
        let app = find(&format!("mirror_app:{a}:com.whatsapp\tWhatsApp"));
        assert_eq!(app.subtitle, "");
        assert_eq!(app.keywords, "mirror app open launch window WhatsApp com.whatsapp Pixel 9");
        let clip = find("clip_copy:c1");
        assert_eq!((clip.subtitle.as_str(), clip.icon.as_str()), ("From Pixel 9", "copy"));
        let photo = find(&format!("timeline_open:{}", files.photo.display()));
        assert_eq!((photo.subtitle.as_str(), photo.icon.as_str()), ("2 MB · Pixel 9", "photo"));
        let recording = find(&format!("timeline_open:{}", files.recording.display()));
        assert_eq!((recording.subtitle.as_str(), recording.icon.as_str()), ("Pixel 9", "mic"));
        assert_eq!(find("action:quit").shortcut, if cfg!(target_os = "macos") { "⌘Q" } else { "Ctrl+Q" });
    }

    #[test]
    fn what_is_switched_on_changes_the_titles() {
        let files = Files::new("switched");
        let a = phone(1);
        let mut inputs = representative(&files);
        inputs.shelf_open = true;
        inputs.notifications_paused = true;
        inputs.typing_active = true;
        inputs.webcam_streaming = true;
        inputs.handoff = Some(HandoffLink {
            kind: HandoffKind::VideoLink,
            url: "https://youtu.be/x?t=90".into(),
            label: "YouTube · 1:30".into(),
            timestamp_secs: Some(90),
            map_query: None,
        });
        inputs.devices[0].3 = false;
        inputs.primary = primary_device(&inputs.devices, Some(a));
        let built = candidates(inputs);
        let find = |id: &str| built.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id}"));

        assert_eq!(find("action:toggle_shelf").title, "Hide Shelf");
        assert_eq!(find("action:pause_notifications").title, "Resume phone notifications");
        assert_eq!(find(&format!("action:type_on_phone:{a}")).title, "Stop typing on phone");
        assert_eq!(find(&format!("action:webcam:{a}")).title, "Stop phone webcam");
        let link = find("action:open_link");
        assert_eq!(
            (link.title.as_str(), link.subtitle.as_str(), link.badge.as_str()),
            ("Continue copied video on phone", "YouTube · 1:30", "Handoff · Video")
        );
        // Both phones offline: the preferred one stays primary, marked offline.
        assert_eq!(find(&format!("action:send_clipboard:{a}")).badge, "Pixel 9 (offline)");
        assert_eq!(find("nav_device:0").subtitle, "Offline");
    }

    #[test]
    fn with_no_phone_only_this_pcs_actions_and_the_pages_are_offered() {
        let inputs = PaletteInputs {
            settings: Settings::default(),
            devices: Vec::new(),
            ruled_out: Default::default(),
            toggles: HashMap::new(),
            wake_subtitle: "Check Wake-on-LAN status in Settings".into(),
            primary: None,
            shelf_open: false,
            handoff: None,
            notifications_paused: false,
            island_hidden: false,
            own_popups: false,
            typing_active: false,
            webcam_streaming: false,
            device_lists: Vec::new(),
            recent: None,
            clip: "+1 (415) 555-0199".into(),
        };
        let ids: Vec<String> = candidates(inputs).into_iter().map(|c| c.id).collect();
        let mut expected: Vec<String> = [
            "action:toggle_shelf",
            "action:continuity_photo",
            "action:continuity_scan",
            "action:pause_notifications",
            "action:open_link",
            "action:wake_pc",
            "action:sync_now",
            "action:doctor",
            "action:web_share",
            "action:pair",
            "action:features_guide",
            "action:setup_walkthrough",
            "action:quit",
        ]
        .map(str::to_owned)
        .to_vec();
        for page in [
            "home",
            "notifications",
            "chat",
            "messages",
            "calls",
            "photos",
            "apps",
            "deck",
            "timeline",
            "guide",
            "settings",
        ] {
            expected.push(format!("nav:{page}"));
        }
        // No phone to call the copied number from.
        assert_eq!(ids, expected);
    }

    /// The pages have no line under their names, but what's on them still finds them.
    #[test]
    fn a_page_is_found_by_whats_on_it() {
        let files = Files::new("pages");
        let built = candidates(representative(&files));
        assert!(built.iter().filter(|c| c.id.starts_with("nav:")).all(|c| c.subtitle.is_empty()));
        for (query, page) in [
            ("dialpad", "Go to Calls"),
            ("mms", "Go to Messages"),
            ("inline replies", "Go to Notifications"),
            ("hotkeys", "Go to Settings"),
            ("tiles", "Go to Deck"),
            ("recordings that went between", "Go to Timeline"),
        ] {
            assert_eq!(filter_and_rank(&built, query).first().unwrap().title, page, "{query}");
        }
    }

    #[test]
    fn the_adb_page_is_listed_only_while_adb_commands_are_on() {
        let files = Files::new("adb-page");
        let mut inputs = representative(&files);
        inputs.settings.adb_commands = false;
        assert!(candidates(inputs).iter().all(|c| c.id != "nav:adb"));
        let mut inputs = representative(&files);
        inputs.settings.adb_commands = true;
        assert_eq!(candidates(inputs).iter().filter(|c| c.id == "nav:adb").count(), 1);
    }

    #[test]
    fn show_island_action_appears_in_palette_when_island_is_hidden() {
        let files = Files::new("island-hidden");
        let hidden_off = candidates(representative(&files));
        assert!(hidden_off.iter().all(|c| c.id != "action:show_island"));

        let mut inputs = representative(&files);
        inputs.island_hidden = true;
        let hidden_on = candidates(inputs);
        let item = hidden_on.iter().find(|c| c.id == "action:show_island").expect("show island action");
        assert_eq!(item.title, "Show Nectar Island");
    }

    #[test]
    fn the_pop_ups_can_be_gone_to_while_there_are_any() {
        let files = Files::new("own-popups");
        assert!(candidates(representative(&files)).iter().all(|c| c.id != "action:own_popups"));
        let mut inputs = representative(&files);
        inputs.own_popups = true;
        assert!(candidates(inputs).iter().any(|c| c.id == "action:own_popups"));
    }

    #[test]
    fn the_primary_phone_is_the_preferred_one_while_online() {
        let (a, b, c) = (phone(1), phone(2), phone(3));
        let devices = |online: [bool; 3]| -> Vec<PaletteDevice> {
            [a, b, c]
                .into_iter()
                .zip(online)
                .enumerate()
                .map(|(i, (id, on))| (i, id, format!("P{i}"), on))
                .collect()
        };
        let primary = |online, preferred| primary_device(&devices(online), preferred).map(|d| d.1);
        assert_eq!(primary([true, true, true], Some(b)), Some(b));
        // The preferred phone offline: the first one online.
        assert_eq!(primary([false, false, true], Some(b)), Some(c));
        // None online: the preferred one, else the first.
        assert_eq!(primary([false, false, false], Some(b)), Some(b));
        assert_eq!(primary([false, false, false], None), Some(a));
        assert_eq!(primary([false, true, false], None), Some(b));
        // A preferred phone no longer paired.
        assert_eq!(primary([false, false, false], Some(phone(9))), Some(a));
        assert_eq!(primary_device(&[], Some(a)), None);
    }

    #[test]
    fn every_ringer_choice_is_one_the_phone_knows() {
        let files = Files::new("ringer");
        let modes: Vec<String> = candidates(representative(&files))
            .into_iter()
            .filter_map(|c| c.id.split_once(":ringer:").map(|(_, mode)| mode.to_owned()))
            .collect();
        assert!(modes.len() >= 3);
        for mode in modes {
            let set = nectarlink_core::PhoneToggleSet {
                id: "ringer".into(),
                value: PhoneToggleValue::Mode(mode.clone()),
            };
            assert!(set.is_valid(), "{mode}");
        }
    }

    #[test]
    fn the_built_candidates_rank_as_before() {
        let files = Files::new("rank");
        let built = candidates(representative(&files));
        let top = |q: &str| filter_and_rank(&built, q).first().unwrap().title.clone();
        assert_eq!(top("wake pc"), "Wake PC");
        assert_eq!(top("text bob"), "Text Bob");
        assert_eq!(top("call alice"), "Call Alice Rivera");
        assert_eq!(top("mirror slack"), "Mirror Slack");
        assert_eq!(top("do not disturb"), "Toggle Do Not Disturb");
        assert_eq!(top("find galaxy"), "Find Galaxy Tab");
        assert_eq!(top("quit"), "Quit NectarLink");
        // The copied number leads the empty list, which keeps the top 24 by
        // boost: Quit, at the bottom, is not among them.
        let all = filter_and_rank(&built, "");
        assert_eq!(all.len(), MAX_RESULTS);
        assert!(
            all[0].id.starts_with("call_contact:") && all[0].title.contains("4155550199"),
            "{}",
            all[0].title
        );
        assert!(all[1].id.starts_with("text_contact:"));
        assert!(all.iter().all(|c| c.id != "action:quit"));
    }
}
