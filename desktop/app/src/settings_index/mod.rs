// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What Settings has, for searching it: the Command palette offers these rows
//! without building the page, and Settings' own search takes the other words
//! people use for them from here ("dark mode" for Mode). Both rank with
//! `settings_search` in the logic crate.
//!
//! A link to a row is `settings:<section>:<row>`, where the row is its title in
//! the app's language, or a key of its own when two rows share a title.

mod rows;
#[cfg(test)]
mod tests;

use std::sync::Mutex;

use nectarlink_desktop_logic::settings_search::{Folded, Query, Row, rank};
use serde::Deserialize;

use crate::i18n::{LANGUAGES, noop, translate};
use rows::{SECTIONS, SETTINGS};

const WINDOWS: u8 = 1;
const MAC: u8 = 2;
const LINUX: u8 = 4;
const THIS_SYSTEM: u8 = if cfg!(windows) {
    WINDOWS
} else if cfg!(target_os = "macos") {
    MAC
} else {
    LINUX
};

/// The page most rows' titles are translated under.
const PAGE: &str = "SettingsPage";

/// What people type for a place besides its title, in phrases with commas
/// between them.
#[derive(Clone, Copy)]
struct Words {
    /// Ones each language has its own for: their context and the English.
    translated: Option<(&'static str, &'static str)>,
    /// Ones that stay in English.
    english: &'static str,
}

impl Words {
    const NONE: Self = Self { translated: None, english: "" };

    /// Those of the app's language, and the English: people type "dark mode"
    /// in any language.
    fn all(self, tr: Translate) -> String {
        let Some((context, text)) = self.translated else { return self.english.to_owned() };
        format!("{}, {text}, {}", tr(context, text), self.english)
    }
}

/// A section of Settings, with its title and the line under it.
struct Section {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    /// Its other words.
    words: Words,
}

const fn section(id: &'static str, title: &'static str, subtitle: &'static str) -> Section {
    Section { id, title, subtitle, words: Words::NONE }
}

impl Section {
    const fn words(mut self, words: (&'static str, &'static str)) -> Self {
        self.words.translated = Some(words);
        self
    }
    const fn english(mut self, words: &'static str) -> Self {
        self.words.english = words;
        self
    }
}

/// A row in Settings.
struct Setting {
    section: &'static str,
    title: &'static str,
    /// The QML file its title is in, as translations know it.
    context: &'static str,
    /// Its object name or New key on the page, when its title alone doesn't say
    /// which row it is in every language.
    key: &'static str,
    /// The systems that have it.
    systems: u8,
    /// Only there with a device paired.
    needs_device: bool,
    /// What it offers, in the words the page shows.
    choices: &'static [&'static str],
    /// Its other words.
    words: Words,
}

const fn row(section: &'static str, title: &'static str) -> Setting {
    Setting {
        section,
        title,
        context: PAGE,
        key: "",
        systems: WINDOWS | MAC | LINUX,
        needs_device: false,
        choices: &[],
        words: Words::NONE,
    }
}

impl Setting {
    const fn from(mut self, context: &'static str) -> Self {
        self.context = context;
        self
    }
    const fn key(mut self, key: &'static str) -> Self {
        self.key = key;
        self
    }
    const fn on(mut self, systems: u8) -> Self {
        self.systems = systems;
        self
    }
    const fn with_device(mut self) -> Self {
        self.needs_device = true;
        self
    }
    const fn choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }
    const fn words(mut self, words: (&'static str, &'static str)) -> Self {
        self.words.translated = Some(words);
        self
    }
    const fn english(mut self, words: &'static str) -> Self {
        self.words.english = words;
        self
    }

    fn all_words(&self, tr: Translate) -> String {
        let words = self.words.all(tr);
        // Someone in the wrong language looks for their own by its name.
        if self.title != "Language" {
            return words;
        }
        LANGUAGES.iter().fold(words, |all, (_, name)| format!("{all}, {name}"))
    }
}

type Translate<'a> = &'a dyn Fn(&str, &str) -> String;

/// A place in Settings the Command palette can open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The link that opens it (`settings:<section>[:<row>]`).
    pub link: String,
    pub title: String,
    /// The section a row is in; for a section, the line under its name.
    pub subtitle: String,
    /// Other words that find it, with commas between phrases.
    pub words: String,
    pub is_section: bool,
}

/// The sections and rows this PC's Settings has, in the page's order.
/// `with_device`: a device is paired, which some rows need.
pub fn targets(with_device: bool) -> Vec<Target> {
    targets_in(THIS_SYSTEM, with_device, &translate)
}

fn targets_in(system: u8, with_device: bool, tr: Translate) -> Vec<Target> {
    let mut out = Vec::with_capacity(SECTIONS.len() + SETTINGS.len());
    for s in SECTIONS {
        let place = tr(PAGE, s.title);
        out.push(Target {
            link: format!("settings:{}", s.id),
            title: place.clone(),
            // Some of these say more than a Mac has.
            subtitle: if system == MAC { String::new() } else { tr(PAGE, s.subtitle) },
            words: s.words.all(tr),
            is_section: true,
        });
        let here = SETTINGS
            .iter()
            .filter(|r| r.section == s.id && r.systems & system != 0 && (with_device || !r.needs_device));
        for r in here {
            let title = tr(r.context, r.title);
            let mut words = r.all_words(tr);
            for choice in r.choices {
                words = format!("{words}, {}", tr(PAGE, choice));
            }
            out.push(Target {
                link: format!("settings:{}:{}", s.id, if r.key.is_empty() { &title } else { r.key }),
                title,
                subtitle: place.clone(),
                words,
                is_section: false,
            });
        }
    }
    out
}

/// A row as the Settings page has it on screen.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PageRow {
    section: String,
    title: String,
    description: String,
    choices: String,
    /// Words of the row's own (`searchKeywords`).
    words: String,
    is_section: bool,
}

/// The page's rows as they were last sent, and what a search compares.
static KEPT: Mutex<Option<(String, Vec<Folded>)>> = Mutex::new(None);

/// Which of the Settings page's rows `query` finds, best first, by their place
/// in `rows` (JSON, [`PageRow`]). The rows are kept for the next letter typed;
/// an empty query lets go of them.
pub fn find(rows: &str, query: &str) -> Vec<usize> {
    let query = Query::new(query);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if query.is_empty() {
        *kept = None;
        return Vec::new();
    }
    if kept.as_ref().is_none_or(|(sent, _)| sent != rows) {
        *kept = Some((rows.to_owned(), fold_page(rows, &translate)));
    }
    kept.as_ref()
        .map_or_else(Vec::new, |(_, folded)| rank(folded, &query).into_iter().map(|(i, _)| i).collect())
}

fn fold_page(rows: &str, tr: Translate) -> Vec<Folded> {
    let rows: Vec<PageRow> = serde_json::from_str(rows).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "Settings' rows can't be searched");
        Vec::new()
    });
    let titles: Vec<String> = SETTINGS.iter().map(|s| tr(s.context, s.title)).collect();
    rows.iter()
        .map(|page| {
            let section = SECTIONS.iter().find(|s| s.id == page.section);
            let known = if page.is_section {
                section.map(|s| s.words.all(tr)).unwrap_or_default()
            } else {
                SETTINGS
                    .iter()
                    .zip(&titles)
                    .find(|(s, title)| s.section == page.section && **title == page.title)
                    .map(|(s, _)| s.all_words(tr))
                    .unwrap_or_default()
            };
            Folded::new(&Row {
                title: &page.title,
                words: &format!("{known}, {}", page.words),
                choices: &page.choices,
                description: &page.description,
                place: &section.map(|s| tr(PAGE, s.title)).unwrap_or_default(),
                is_section: page.is_section,
            })
        })
        .collect()
}
