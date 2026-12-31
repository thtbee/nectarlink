// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, Instant},
};

const SYSTEMS: [u8; 3] = [WINDOWS, MAC, LINUX];

fn source(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

fn english(_: &str, text: &str) -> String {
    text.to_owned()
}

// ---- The rows as the QML has them ----

/// Rows that aren't settings to look for in the Command palette.
const NOT_LISTED: &[&str] = &[
    // The version, which changes.
    "NectarLink %1",
    // Only for a while after an update, with the version in it. "Last update" is right above.
    "Go back to %1",
    // Notes about this system rather than settings.
    "No global shortcuts on macOS yet.",
    // Only in Arabic and Persian.
    "Direction",
    // Only while a PC may see this one's webcam.
    "See this PC's webcam",
    // Only while the phone's microphone is on.
    "Input level",
    // Beside an agent's name, and the local API's.
    "paused",
    "requests that ask you are paused",
    // A file dialog's title.
    "Choose a picture for the phone",
    // Only in a copy that was installed for one account.
    "Installed only for you",
    // Only after unpairing a phone that answered them.
    "Unpaired phones can still answer administrator prompts",
    // Only with an iPhone paired, which the search doesn't know.
    "iPhone over Bluetooth (Preview)",
    "Wake NectarLink on this iPhone (Preview)",
    "Save iPhone photos as JPEG",
];

/// The files with Settings' rows, and the section each is in.
const FILES: &[(&str, &str)] = &[
    ("SettingsDevicesSection", "devices"),
    ("SettingsCallsSection", "calls"),
    ("CallMediaRows", "calls"),
    ("SettingsMessagesSection", "messages"),
    ("SettingsNotificationsSection", "notifications"),
    ("SettingsPhotosSection", "photos"),
    ("SettingsFilesSection", "files"),
    ("SettingsClipboardSection", "clipboard"),
    ("ClipboardExcludedAppsRow", "clipboard"),
    ("SettingsScreenSection", "screen"),
    ("SettingsCameraSection", "camera"),
    ("SettingsSoundSection", "sound"),
    ("SettingsSpeakerBoostRow", "sound"),
    ("DiscordPresenceRow", "sound"),
    ("SettingsControlSection", "control"),
    ("SecureDesktopControlRow", "control"),
    ("SettingsLockWakeSection", "lock_wake"),
    ("UnlockExtra", "lock_wake"),
    ("SettingsAppearanceSection", "appearance"),
    ("PhonePictureRow", "appearance"),
    ("SettingsGeneralSection", "general"),
    ("CloseChoiceRow", "general"),
    ("MediaTrayRows", "general"),
    ("TrayClickRows", "general"),
    ("SettingsShortcutsSection", "shortcuts"),
    ("SettingsAgentsSection", "agents"),
    ("AgentsSection", "agents"),
    ("SettingsStorageSection", "storage"),
    ("SettingsConnectionSection", "connection"),
    ("SettingsUpdatesSection", "updates"),
    ("SettingsHelpSection", "help"),
];

/// The texts `qsTr` and `qsTranslate` have in a piece of QML.
fn texts(qml: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, call) in qml.match_indices("qsTr") {
        let rest = &qml[at + call.len()..];
        let Some(rest) = rest.strip_prefix("(\"").or_else(|| {
            let rest = rest.strip_prefix("anslate(\"")?;
            Some(&rest[rest.find(", \"")? + 3..])
        }) else {
            continue;
        };
        let mut text = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => text.extend(chars.next()),
                c => text.push(c),
            }
        }
        found.push(text);
    }
    found
}

/// A row read from the QML: its titles (one for each system, say), and the
/// other texts up to the next row.
struct QmlRow {
    section: &'static str,
    titles: Vec<String>,
    descriptions: Vec<String>,
    choices: Vec<String>,
}

fn rows_in(qml: &str, section: &'static str) -> Vec<QmlRow> {
    let mut rows: Vec<QmlRow> = Vec::new();
    let mut lines = qml.lines().peekable();
    while let Some(line) = lines.next() {
        let code = line.trim();
        if code.starts_with("//") {
            continue;
        }
        if let Some((_, title)) = code.split_once("title: ") {
            let (title, rest) = title.split_once("description:").unwrap_or((title, ""));
            let mut title = title.to_owned();
            while let Some(more) = lines.next_if(|l| l.trim().starts_with(['?', ':'])) {
                title.push_str(more);
            }
            rows.push(QmlRow {
                section,
                titles: texts(&title),
                descriptions: texts(rest),
                choices: Vec::new(),
            });
        } else if let Some(row) = rows.last_mut() {
            let kind = if code.contains("label: ") { &mut row.choices } else { &mut row.descriptions };
            kind.extend(texts(code));
        }
    }
    rows.retain(|r| !r.titles.is_empty());
    rows
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let start = text.find(from).unwrap_or_else(|| panic!("{from}")) + from.len();
    let end = text[start..].find(to).unwrap_or_else(|| panic!("{to}"));
    &text[start..start + end]
}

fn qml_rows() -> Vec<QmlRow> {
    let mut rows = Vec::new();
    for (file, section) in FILES {
        rows.extend(rows_in(&source(&format!("qml/components/{file}.qml")), section));
    }
    // Each device's switches, and what else its cards have.
    let page = source("qml/pages/SettingsPage.qml");
    let switches = between(&page, "featureRows: ({\n", "\n    })\n");
    for section in SECTIONS {
        if let Some(at) = switches
            .find(&format!("\n        {}: [\n", section.id))
            .or_else(|| switches.starts_with(&format!("        {}: [\n", section.id)).then_some(0))
        {
            rows.extend(rows_in(between(&switches[at..], "[\n", "\n        ]"), section.id));
        }
    }
    let screen = between(&page, "id: screenExtra\n", "\n    Component {");
    rows.extend(rows_in(screen, "screen"));
    rows.extend(rows_in(between(&page, "id: controlExtra\n", "\n    Component {"), "control"));
    rows
}

#[test]
fn every_row_in_settings_is_listed() {
    let listed: HashSet<(&str, &str)> = SETTINGS.iter().map(|s| (s.section, s.title)).collect();
    let rows = qml_rows();
    assert!(rows.len() > 180, "the QML was read ({} rows)", rows.len());
    let mut missing = Vec::new();
    for row in &rows {
        for title in &row.titles {
            // Called the same as its section, which is listed.
            let is_section = SECTIONS.iter().any(|s| s.id == row.section && s.title == title);
            if !is_section && !NOT_LISTED.contains(&title.as_str()) && !listed.contains(&(row.section, title))
            {
                missing.push(format!("row(\"{}\", \"{title}\"),", row.section));
            }
        }
    }
    assert!(missing.is_empty(), "add to settings_index/rows.rs:\n{}", missing.join("\n"));
}

// ---- The catalogues ----

/// A catalogue's translations by context and English.
fn catalogue(file: &str) -> HashMap<(String, String), String> {
    let unescape = |s: &str| {
        s.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
    };
    let tag = |text: &str, name: &str| {
        let start = text.find(&format!("<{name}"))?;
        let start = start + text[start..].find('>')? + 1;
        Some(text[start..start + text[start..].find(&format!("</{name}>"))?].to_owned())
    };
    let xml = source(file);
    let mut out: HashMap<(String, String), String> = HashMap::new();
    for context in xml.split("<context>").skip(1) {
        let name = unescape(&tag(context, "name").unwrap());
        for message in context.split("<source>").skip(1) {
            if message.contains("type=\"vanished\"") || message.contains("type=\"obsolete\"") {
                continue;
            }
            let (Some((text, _)), Some(translation)) =
                (message.split_once("</source>"), tag(message, "translation"))
            else {
                continue;
            };
            out.insert((name.clone(), unescape(text)), unescape(&translation));
        }
    }
    assert!(out.len() > 1_000, "{file} was read ({} texts)", out.len());
    out
}

fn translator(catalogue: HashMap<(String, String), String>) -> impl Fn(&str, &str) -> String {
    move |context, text| {
        catalogue
            .get(&(context.to_owned(), text.to_owned()))
            .filter(|t| !t.is_empty())
            .cloned()
            .unwrap_or_else(|| text.to_owned())
    }
}

#[test]
fn every_listed_title_is_one_the_page_shows() {
    let known = catalogue("i18n/template/nectarlink.ts");
    let has = |context: &str, text: &str| {
        assert!(known.contains_key(&(context.to_owned(), text.to_owned())), "{context}: {text}");
    };
    for s in SECTIONS {
        has(PAGE, s.title);
        has(PAGE, s.subtitle);
    }
    for s in SETTINGS {
        has(s.context, s.title);
        s.choices.iter().for_each(|c| has(PAGE, c));
        assert!(SECTIONS.iter().any(|section| section.id == s.section), "{}: {}", s.section, s.title);
    }
}

#[test]
fn the_sections_are_the_pages() {
    let page = source("qml/pages/SettingsPage.qml");
    let list = between(&page, "categories: [\n", "\n    ]");
    let ids: Vec<&str> = list.lines().map(|l| between(l, "{ id: \"", "\"")).collect();
    assert_eq!(SECTIONS.iter().map(|s| s.id).collect::<Vec<_>>(), ids);
}

#[test]
fn a_key_of_its_own_is_on_the_page() {
    for s in SETTINGS.iter().filter(|s| !s.key.is_empty()) {
        let named =
            |qml: &str| ["objectName", "newKey"].iter().any(|k| qml.contains(&format!("{k}: \"{}\"", s.key)));
        assert!(
            FILES.iter().any(|(file, _)| named(&source(&format!("qml/components/{file}.qml")))),
            "{}",
            s.key
        );
    }
}

#[test]
fn every_link_opens_one_place_in_every_language() {
    for (code, _) in LANGUAGES.iter().filter(|(code, _)| !code.is_empty() && *code != "en") {
        let tr = translator(catalogue(&format!("i18n/nectarlink_{code}.ts")));
        for system in SYSTEMS {
            let mut seen = HashSet::new();
            for target in targets_in(system, true, &tr) {
                assert!(seen.insert(target.link.clone()), "{code}: {}", target.link);
            }
        }
    }
}

#[test]
fn what_a_device_brings_waits_for_one() {
    let has = |with_device: bool, title: &str| {
        targets_in(WINDOWS, with_device, &english).iter().any(|t| t.title == title)
    };
    assert!(has(true, "Screen mirroring") && !has(false, "Screen mirroring"));
    assert!(has(true, "Quiet hours") && has(false, "Quiet hours"));
    assert!(!targets_in(LINUX, true, &english).iter().any(|t| t.title == "Quiet hours"));
}

// ---- What people type, and what comes first ----

/// The titles Settings' search finds, best first, as "section" or "section: title".
fn on_page(tr: Translate, query: &str) -> Vec<String> {
    let mut page = Vec::new();
    for row in qml_rows() {
        // The words are translated under the row's own file: its title says which.
        for title in &row.titles {
            let context = SETTINGS
                .iter()
                .find(|s| s.section == row.section && s.title == title)
                .map_or(PAGE, |s| s.context);
            let all = |texts: &[String], between: &str| {
                texts.iter().map(|t| tr(context, t)).collect::<Vec<_>>().join(between)
            };
            page.push((
                format!("{}: {title}", row.section),
                serde_json::json!({
                    "section": row.section, "title": tr(context, title), "description": all(&row.descriptions, " "),
                    "choices": all(&row.choices, ", "), "words": "", "isSection": false,
                }),
            ));
        }
    }
    // After the rows, as the page has them.
    for s in SECTIONS {
        page.push((
            s.id.to_owned(),
            serde_json::json!({
                "section": s.id, "title": tr(PAGE, s.title), "description": tr(PAGE, s.subtitle), "isSection": true,
            }),
        ));
    }
    let json = serde_json::Value::Array(page.iter().map(|(_, row)| row.clone()).collect()).to_string();
    rank(&fold_page(&json, tr), &Query::new(query)).into_iter().map(|(i, _)| page[i].0.clone()).collect()
}

/// The links the Command palette finds, best first.
fn in_palette(system: u8, tr: Translate, query: &str) -> Vec<String> {
    let targets = targets_in(system, true, tr);
    let folded: Vec<Folded> = targets
        .iter()
        .map(|t| {
            let place = if t.is_section { "" } else { &t.subtitle };
            Folded::new(&Row {
                title: &t.title,
                words: &t.words,
                place,
                is_section: t.is_section,
                ..Row::default()
            })
        })
        .collect();
    rank(&folded, &Query::new(query)).into_iter().map(|(i, _)| targets[i].link.clone()).collect()
}

const TYPED: &[(&str, &str)] = &[
    ("dark mode", "appearance: Mode"),
    ("dark", "appearance: Mode"),
    ("night mode", "appearance: Mode"),
    ("clipboard", "clipboard"),
    ("clipboard history", "storage: Clipboard history"),
    ("notifications", "notifications"),
    ("appearance", "appearance"),
    ("sound", "sound"),
    ("files", "files"),
    ("general", "general"),
    ("storage", "storage"),
    ("camera", "camera"),
    ("download folder", "files: Save received files in"),
    ("font size", "appearance: Text size"),
    ("language", "general: Language"),
    ("autostart", "general: Start with Windows"),
    ("telemetry", "storage: Send a daily count"),
    ("notification sounds", "notifications: Notification sound"),
    ("notifcation sound", "notifications: Notification sound"),
    ("otp", "clipboard: Copy one-time codes"),
    ("rename computer", "devices: This PC's name"),
    ("wake on lan", "lock_wake: Wake from your phone"),
    ("changelog", "updates: What's new"),
    ("export", "general: Settings file"),
    ("wifi only", "files: Sync on Wi-Fi only"),
    ("bug", "help: Report a problem"),
    ("fps", "screen: Frame rate"),
    ("中文", "general: Language"),
];

#[test]
fn settings_finds_first_what_people_mean() {
    let wrong: Vec<String> = TYPED
        .iter()
        .filter_map(|(typed, meant)| {
            let found = on_page(&english, typed);
            (found.first().map(String::as_str) != Some(*meant))
                .then(|| format!("{typed}: wanted {meant}, found {:?}", &found[..found.len().min(4)]))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_palette_finds_the_same_first() {
    let wrong: Vec<String> = TYPED
        .iter()
        .filter_map(|(typed, meant)| {
            let found = in_palette(WINDOWS, &english, typed);
            let link = format!("settings:{}", meant.replacen(": ", ":", 1));
            (found.first() != Some(&link))
                .then(|| format!("{typed}: wanted {link}, found {:?}", &found[..found.len().min(4)]))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn dark_mode_is_found_in_every_language() {
    let typed = [
        ("de", "dunkel"),
        ("ja", "ダークモード"),
        ("zh_CN", "深色模式"),
        ("zh_TW", "深色模式"),
        ("tr", "koyu"),
        ("pt_BR", "escuro"),
        ("vi", "chế độ tối"),
        ("es", "oscuro"),
        ("ru", "темный"),
        ("pl", "ciemny"),
        ("uk", "темний"),
        ("id", "gelap"),
        ("ko", "다크모드"),
        ("ar", "داكن"),
        ("fr", "sombre"),
        ("fa", "تیره"),
    ];
    let mut wrong = Vec::new();
    for (code, query) in typed {
        let tr = translator(catalogue(&format!("i18n/nectarlink_{code}.ts")));
        let mode = format!("settings:appearance:{}", tr(PAGE, "Mode"));
        for query in [query, "dark mode"] {
            let (page, palette) = (on_page(&tr, query), in_palette(WINDOWS, &tr, query));
            if page.first().map(String::as_str) != Some("appearance: Mode") || palette.first() != Some(&mode)
            {
                wrong.push(format!(
                    "{code} {query} (Dark is {}): {:?} {:?}",
                    tr(PAGE, "Dark"),
                    &page[..page.len().min(3)],
                    &palette[..palette.len().min(3)]
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_rows_own_title_finds_it_first_in_every_language() {
    let mut wrong = Vec::new();
    for (code, _) in LANGUAGES.iter().filter(|(code, _)| !code.is_empty()) {
        // English has no catalogue, and shows the texts as they are.
        let known =
            if *code == "en" { HashMap::new() } else { catalogue(&format!("i18n/nectarlink_{code}.ts")) };
        let tr = translator(known);
        for system in SYSTEMS {
            let targets = targets_in(system, true, &tr);
            let folded: Vec<Folded> = targets
                .iter()
                .map(|t| {
                    Folded::new(&Row {
                        title: &t.title,
                        words: &t.words,
                        is_section: t.is_section,
                        ..Row::default()
                    })
                })
                .collect();
            for target in &targets {
                let first =
                    rank(&folded, &Query::new(&target.title)).first().map(|(i, _)| &targets[*i].title);
                // Another section can have a row of the same name.
                let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
                if !first.is_some_and(|first| same(first, &target.title)) {
                    wrong.push(format!("{code}: {} found {first:?}", target.title));
                }
            }
        }
    }
    wrong.dedup();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_rows_are_kept_only_while_searching() {
    let rows = r#"[{"section":"appearance","title":"Mode","choices":"Light, Dark"},{"title":"Theme"}]"#;
    assert_eq!(find(rows, "dark"), [0]);
    assert_eq!(find(rows, "theme"), [1, 0], "Mode is also called dark theme");
    assert!(KEPT.lock().unwrap().is_some());
    assert!(find("[]", " ").is_empty());
    assert!(KEPT.lock().unwrap().is_none());
    assert!(find("not json", "dark").is_empty());
    assert!(find("[]", "").is_empty());
}

#[test]
fn a_letter_typed_costs_little() {
    let tr = translator(catalogue("i18n/nectarlink_zh_CN.ts"));
    let targets = targets_in(WINDOWS, true, &tr);
    let started = Instant::now();
    let folded: Vec<Folded> = targets
        .iter()
        .map(|t| Folded::new(&Row { title: &t.title, words: &t.words, place: &t.subtitle, ..Row::default() }))
        .collect();
    let folding = started.elapsed();
    let mut slowest = (Duration::ZERO, "");
    // Nothing has the last ones, so every way to find them is tried.
    for query in ["d", "dark mode", "深色模式", "shensemoshi", "打印机打印机打印机", "zzzzzzzzzz qqqqqqqqqq"]
    {
        let fastest = (0..5)
            .map(|_| {
                let started = Instant::now();
                let _ = rank(&folded, &Query::new(query));
                started.elapsed()
            })
            .min()
            .unwrap_or_default();
        slowest = slowest.max((fastest, query));
    }
    println!("{} rows: folded in {folding:?}, slowest search {slowest:?}", targets.len());
    // A few ms in a debug build. The limit catches a search that grows out of hand, not a slow machine.
    assert!(slowest.0 < Duration::from_millis(500), "{slowest:?}");
}
