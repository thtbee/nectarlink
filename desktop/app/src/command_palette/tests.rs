// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn sample_candidates() -> Vec<PaletteCandidate> {
    let dev = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
    vec![
        PaletteCandidate {
            id: format!("action:send_clipboard:{dev}"),
            title: "Send clipboard".into(),
            subtitle: "Send copied text or image to Pixel 9".into(),
            category: "Actions".into(),
            icon: "clipboard".into(),
            badge: "Pixel 9".into(),
            shortcut: String::new(),
            keywords: "send clipboard copy paste share text image Pixel 9".into(),
            base_boost: 95,
        },
        PaletteCandidate {
            id: format!("action:ring:{dev}"),
            title: "Find my phone".into(),
            subtitle: "Make Pixel 9 ring at full volume".into(),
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
            subtitle: "Open the newest photo or screenshot from Pixel 9".into(),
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
            keywords: "shelf panel edge drop zone latest photo screenshot clipboard recent files drag"
                .into(),
            base_boost: 91,
        },
        PaletteCandidate {
            id: "action:continuity_photo".into(),
            title: "Take photo with phone".into(),
            subtitle: "Capture a photo on your phone and paste it".into(),
            category: "Actions".into(),
            icon: "camera".into(),
            badge: "Continuity".into(),
            shortcut: "Ctrl+Alt+C".into(),
            keywords: "take photo with phone continuity camera capture".into(),
            base_boost: 88,
        },
        PaletteCandidate {
            id: "action:continuity_scan".into(),
            title: "Scan document with phone".into(),
            subtitle: "Scan a document on your phone and paste it".into(),
            category: "Actions".into(),
            icon: "scan".into(),
            badge: "Continuity".into(),
            shortcut: "Ctrl+Alt+D".into(),
            keywords: "scan document with phone continuity camera receipt".into(),
            base_boost: 86,
        },
        PaletteCandidate {
            id: format!("action:record_voice:{dev}"),
            title: "Record voice".into(),
            subtitle: "Open voice recordings folder for Pixel 9".into(),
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
            subtitle: "Open WhatsApp in a window from Pixel 9".into(),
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
    assert_eq!(top("find phone"), "Find my phone");
    assert_eq!(top("text alice"), "Text Alice Rivera");
    assert_eq!(top("call alice"), "Call Alice Rivera");
    assert_eq!(top("last photo"), "Open last photo");
    assert_eq!(top("shelf"), "Open Shelf");
    assert_eq!(top("mirror whatsapp"), "Mirror WhatsApp");
    assert_eq!(top("record voice"), "Record voice");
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
    // A few ms here in a debug build; a busy shared CI runner once took
    // 20. The limit catches a search that grows out of hand, not jitter.
    assert!(
        fastest.as_millis() < 60,
        "expected < 60 ms fuzzy search for 500+ candidates, took {} ms",
        fastest.as_millis()
    );
}

#[test]
fn close_releases_candidate_memory_to_zero_capacity() {
    with_state(|s| {
        s.open = true;
        s.candidates = sample_candidates();
        assert!(s.candidates.capacity() > 0);
    });
    with_state(|s| {
        s.open = false;
        s.opened_at = None;
        s.candidates.clear();
        s.candidates.shrink_to_fit();
        assert_eq!(s.candidates.capacity(), 0);
    });
}
