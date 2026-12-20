// SPDX-License-Identifier: GPL-3.0-or-later
//! `PaletteResults`: the Command Palette's results as a Qt list model,
//! updated in place as the query changes, so typing keeps the rows that
//! still match (and their delegates) instead of building every row again.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant};

use super::{Edit, diff};
use crate::{command_palette::PaletteCandidate, state::Changes};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, count)]
        type PaletteResults = super::PaletteResultsRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut PaletteResults>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut PaletteResults>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut PaletteResults>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut PaletteResults>);
        #[inherit]
        fn index(self: &PaletteResults, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut PaletteResults>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &PaletteResults, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &PaletteResults) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &PaletteResults, parent: &QModelIndex) -> i32;

        /// Shows the results for `query`, ordered by relevance. The palette
        /// calls it as it loads (with "") and as the query changes.
        #[qinvokable]
        fn search(self: Pin<&mut PaletteResults>, query: &QString);
        /// The id of the result at `row`, or "" past the end.
        #[qinvokable]
        #[cxx_name = "idAt"]
        fn id_at(self: &PaletteResults, row: i32) -> QString;
    }

    impl cxx_qt::Threading for PaletteResults {}
    impl cxx_qt::Initialize for PaletteResults {}
}

/// One result as QML shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    id: String,
    title: String,
    subtitle: String,
    category: String,
    icon: String,
    badge: String,
    shortcut: String,
}

impl From<PaletteCandidate> for Row {
    fn from(c: PaletteCandidate) -> Self {
        Self {
            id: c.id,
            title: c.title,
            subtitle: c.subtitle,
            category: c.category,
            icon: c.icon,
            badge: c.badge,
            shortcut: c.shortcut,
        }
    }
}

#[derive(Default)]
pub struct PaletteResultsRust {
    count: i32,
    rows: Vec<Row>,
}

/// Model roles (Qt::UserRole + n): the keys of the JSON the palette parsed,
/// except `id`, which is `itemId`: QML can't declare a property named `id`.
const ROLES: &[&str] = &["itemId", "title", "subtitle", "category", "icon", "badge", "shortcut"];
const USER_ROLE: i32 = 0x0100;

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

fn role_value(row: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    match role {
        "itemId" => text(&row.id),
        "title" => text(&row.title),
        "subtitle" => text(&row.subtitle),
        "category" => text(&row.category),
        "icon" => text(&row.icon),
        "badge" => text(&row.badge),
        "shortcut" => text(&row.shortcut),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, e.g. a contact's subtitle.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    for (name, differs) in [
        ("itemId", old.id != new.id),
        ("title", old.title != new.title),
        ("subtitle", old.subtitle != new.subtitle),
        ("category", old.category != new.category),
        ("icon", old.icon != new.icon),
        ("badge", old.badge != new.badge),
        ("shortcut", old.shortcut != new.shortcut),
    ] {
        if differs {
            roles.append(role_id(name));
        }
    }
    roles
}

impl cxx_qt::Initialize for qobject::PaletteResults {
    fn initialize(self: Pin<&mut Self>) {
        // Closing the palette empties it, so it opens without the last results.
        super::subscribe(self.qt_thread(), Changes::PALETTE, |object| {
            if !crate::command_palette::is_open() {
                object.show(Vec::new());
            }
        });
    }
}

impl qobject::PaletteResults {
    pub fn search(self: Pin<&mut Self>, query: &QString) {
        let rows = crate::command_palette::search(&String::from(query)).into_iter().map(Row::from).collect();
        self.show(rows);
    }

    fn show(mut self: Pin<&mut Self>, new: Vec<Row>) {
        let root = QModelIndex::default();
        for edit in diff(&self.rows, &new, |r| r.id.clone()) {
            match edit {
                Edit::Remove(row) => {
                    let r = row as i32;
                    // SAFETY: row exists; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_remove_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.remove(row);
                        self.as_mut().end_remove_rows();
                    }
                }
                Edit::Insert(row) => {
                    let r = row as i32;
                    // SAFETY: row <= len; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_insert_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.insert(row, new[row].clone());
                        self.as_mut().end_insert_rows();
                    }
                }
                Edit::Change(row) => {
                    let roles = changed_roles(&self.rows[row], &new[row]);
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &roles);
                }
            }
        }
        let count = self.rows.len() as i32;
        self.set_count(count);
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let role = usize::try_from(role - USER_ROLE).ok().and_then(|r| ROLES.get(r));
        match (row.and_then(|r| self.rows.get(r)), role) {
            (Some(row), Some(role)) => role_value(row, role),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (i, name) in ROLES.iter().enumerate() {
            roles.insert(USER_ROLE + i as i32, QByteArray::from(*name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rows.len() as i32
    }

    pub fn id_at(&self, row: i32) -> QString {
        usize::try_from(row)
            .ok()
            .and_then(|i| self.rows.get(i))
            .map(|r| QString::from(&r.id))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, title: &str) -> PaletteCandidate {
        PaletteCandidate {
            id: id.into(),
            title: title.into(),
            subtitle: "sub".into(),
            category: "Actions".into(),
            icon: "terminal".into(),
            badge: String::new(),
            shortcut: "Ctrl+K".into(),
            keywords: "hidden from QML".into(),
            base_boost: 3,
        }
    }

    // Every role the palette's delegate reads holds the candidate's field,
    // as the JSON's keys did.
    #[test]
    fn roles_hold_the_candidate() {
        let row = Row::from(candidate("open-settings", "Open Settings"));
        let read = |role: &str| String::from(&role_value(&row, role).value_or_default::<QString>());
        assert_eq!(read("itemId"), "open-settings");
        assert_eq!(read("title"), "Open Settings");
        assert_eq!(read("subtitle"), "sub");
        assert_eq!(read("category"), "Actions");
        assert_eq!(read("icon"), "terminal");
        assert_eq!(read("badge"), "");
        assert_eq!(read("shortcut"), "Ctrl+K");
        assert!(role_value(&row, "keywords").is_null());
    }

    // Typing one more letter keeps the rows that still match: only the
    // ones that drop out are removed, nothing is rebuilt.
    #[test]
    fn narrowing_a_query_only_removes_rows() {
        let wide: Vec<Row> =
            ["a", "b", "c", "d"].iter().map(|id| Row::from(candidate(id, &format!("Item {id}")))).collect();
        let narrow: Vec<Row> = [&wide[0], &wide[2]].into_iter().cloned().collect();
        let edits = diff(&wide, &narrow, |r| r.id.clone());
        assert!(edits.iter().all(|e| matches!(e, Edit::Remove(_))), "{edits:?}");
        assert_eq!(edits.len(), 2);
        let mut changed = wide[1].clone();
        changed.subtitle = "now offline".into();
        let roles = changed_roles(&wide[1], &changed);
        assert_eq!(roles.len(), 1);
        assert_eq!(roles.get(0), Some(&role_id("subtitle")));
    }

    fn env_or(name: &str, default: usize) -> usize {
        std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
    }

    /// Median, min and max of `samples` (nanoseconds) in microseconds, for printing.
    fn spread(samples: &mut [u128]) -> String {
        samples.sort_unstable();
        let us = |ns: u128| ns as f64 / 1000.0;
        format!(
            "median {:.1} us, range {:.1}-{:.1} us",
            us(samples[samples.len() / 2]),
            us(samples[0]),
            us(samples[samples.len() - 1])
        )
    }

    /// The bytes of one row QML is sent: its strings.
    fn row_bytes(row: &Row) -> usize {
        row.id.len()
            + row.title.len()
            + row.subtitle.len()
            + row.category.len()
            + row.icon.len()
            + row.badge.len()
            + row.shortcut.len()
    }

    /// What the palette searches with one phone paired: this PC's commands,
    /// a text and a call for each contact, the phone's mirrorable apps and
    /// recent clips, shaped like the candidates `command_palette` builds.
    fn candidate_set(contacts: usize, apps: usize, clips: usize) -> Vec<PaletteCandidate> {
        let dev = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
        let item = |id: String, title: String, subtitle: String, category: &str, icon: &str, boost: i64| {
            PaletteCandidate {
                keywords: format!("{title} {subtitle}"),
                id,
                title,
                subtitle,
                category: category.into(),
                icon: icon.into(),
                badge: "Pixel 9".into(),
                shortcut: String::new(),
                base_boost: boost,
            }
        };
        let mut all = vec![
            item(
                format!("action:send_clipboard:{dev}"),
                "Send clipboard".into(),
                "Send copied text or image to Pixel 9".into(),
                "Actions",
                "clipboard",
                95,
            ),
            item(
                format!("action:ring:{dev}"),
                "Find my phone".into(),
                "Make Pixel 9 ring at full volume".into(),
                "Actions",
                "ring",
                92,
            ),
        ];
        for (n, title) in [
            "Open Settings",
            "Open Messages",
            "Open Calls",
            "Open Photos",
            "Open Files",
            "Open Timeline",
            "Open Downloads",
            "Mirror phone screen",
            "Open Shelf",
            "Wake PC",
            "Pause notifications",
            "Take photo with phone",
            "Scan document with phone",
            "Record voice",
            "Use phone as webcam",
            "Type on phone",
            "Pair a new phone",
            "Run Doctor",
            "Share by QR code",
            "Customize Home",
            "Check for updates",
            "Lock phone",
            "Do not disturb",
            "Turn Wi-Fi off",
            "Turn Bluetooth off",
            "Send files",
            "Open last photo",
            "Show the walkthrough",
            "Quit NectarLink",
        ]
        .into_iter()
        .enumerate()
        {
            all.push(item(
                format!("action:{n}"),
                title.into(),
                "On this PC".into(),
                "Actions",
                "terminal",
                90 - n as i64,
            ));
        }
        let firsts = [
            "Alice", "Bob", "Carmen", "Dev", "Elena", "Farid", "Grace", "Hiro", "Isla", "Jonas", "Kofi",
            "Lena", "Mateo", "Nadia", "Oscar", "Priya", "Quinn", "Ravi", "Sofia", "Tariq",
        ];
        let lasts =
            ["Rivera", "Chen", "Okafor", "Novak", "Silva", "Patel", "Kim", "Haddad", "Berg", "Moreau"];
        for i in 0..contacts {
            let name = format!("{} {}", firsts[i % firsts.len()], lasts[(i / firsts.len()) % lasts.len()]);
            let number = format!("+1555{i:04}");
            all.push(item(
                format!("text_contact:{dev}:{number}\t{name}"),
                format!("Text {name}"),
                format!("{number} · Pixel 9"),
                "Messages",
                "messages",
                60,
            ));
            all.push(item(
                format!("call_contact:{dev}:{number}"),
                format!("Call {name}"),
                format!("{number} · Pixel 9"),
                "Calls",
                "call",
                58,
            ));
        }
        let known = [
            "WhatsApp", "Spotify", "Maps", "Camera", "Chrome", "YouTube", "Gmail", "Telegram", "Signal",
            "Notes",
        ];
        for i in 0..apps {
            let name = known.get(i).map_or_else(|| format!("App {i}"), |n| (*n).to_owned());
            all.push(item(
                format!("mirror_app:{dev}:com.example.app{i}\t{name}"),
                format!("Mirror {name}"),
                format!("Open {name} in a window from Pixel 9"),
                "Mirror Apps",
                "mirror",
                57,
            ));
        }
        for i in 0..clips {
            all.push(item(
                format!("clip:c{i}"),
                format!("Paste clip {i}: some copied text, a link or a note"),
                "Clipboard history".into(),
                "Clipboard",
                "clipboard",
                40,
            ));
        }
        all
    }

    /// H5 measurement for S-MODELS-HOT (5c6acaad7): what one keystroke in
    /// the Command Palette costs the UI thread on the bridge side, the old
    /// way (the results as JSON, converted to a QString and compared by the
    /// property's setter) and through this model (rows, diff, the edits
    /// applied). Ranking is the same both ways and printed apart. The tape
    /// types and erases four queries, 40 keystrokes, from the empty query
    /// the palette opens on; each round starts from it again. "Rows built"
    /// is what the ListView makes per keystroke: every row for a new JSON
    /// array, only the inserted rows for the model. QML's side (the old
    /// JSON.parse and delegate builds) is not measured here.
    ///
    /// cargo test -p nectarlink-desktop --release palette_results_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_CONTACTS (default 150, a text and a call each),
    /// NECTARLINK_BENCH_APPS (60), NECTARLINK_BENCH_CLIPS (50) and
    /// NECTARLINK_BENCH_ROUNDS (5, times through the tape).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn palette_results_update_cost() {
        let candidates = candidate_set(
            env_or("NECTARLINK_BENCH_CONTACTS", 150),
            env_or("NECTARLINK_BENCH_APPS", 60),
            env_or("NECTARLINK_BENCH_CLIPS", 50),
        );
        let rounds = env_or("NECTARLINK_BENCH_ROUNDS", 5).max(1);
        // `<` is a backspace, `|` clears the field.
        const TAPE: &str = "mirror wha|call al<<bo|send cl|settin<<<";
        let mut queries = Vec::new();
        let mut query = String::new();
        for key in TAPE.chars() {
            match key {
                '<' => {
                    query.pop();
                }
                '|' => query.clear(),
                c => query.push(c),
            }
            queries.push(query.clone());
        }
        assert_eq!(queries.len(), 40);

        // The removed command_palette::serialize_results; filter_and_rank
        // already keeps at most 24.
        let old_json = |items: Vec<PaletteCandidate>| {
            serde_json::Value::Array(
                items
                    .iter()
                    .map(|c| {
                        serde_json::json!({
                            "id": c.id,
                            "title": c.title,
                            "subtitle": c.subtitle,
                            "category": c.category,
                            "icon": c.icon,
                            "badge": c.badge,
                            "shortcut": c.shortcut,
                        })
                    })
                    .collect(),
            )
            .to_string()
        };
        let opened = crate::command_palette::filter_and_rank(&candidates, "");

        let samples = rounds * queries.len();
        let mut rank_ns = Vec::with_capacity(samples);
        let mut old_ns = Vec::with_capacity(samples);
        let mut new_ns = Vec::with_capacity(samples);
        let (mut old_bytes, mut old_built, mut new_bytes, mut new_built, mut edit_count, mut results) =
            (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for _ in 0..rounds {
            let mut old_q = QString::from(&old_json(opened.clone()));
            let mut rows: Vec<Row> = opened.iter().cloned().map(Row::from).collect();
            for query in &queries {
                let start = std::time::Instant::now();
                let ranked = crate::command_palette::filter_and_rank(&candidates, query);
                rank_ns.push(start.elapsed().as_nanos());
                results += ranked.len();

                // Old: AppController.searchCommandPalette.
                let input = ranked.clone();
                let start = std::time::Instant::now();
                let json = old_json(input);
                let q = QString::from(&json);
                let unchanged = q == old_q;
                old_q = q;
                old_ns.push(start.elapsed().as_nanos());
                if !unchanged {
                    old_bytes += json.len();
                    old_built += ranked.len();
                }

                // New: PaletteResults::search, without the Qt signals.
                let input = ranked.clone();
                let start = std::time::Instant::now();
                let new: Vec<Row> = input.into_iter().map(Row::from).collect();
                let edits = diff(&rows, &new, |r| r.id.clone());
                for edit in &edits {
                    match *edit {
                        Edit::Remove(r) => {
                            rows.remove(r);
                        }
                        Edit::Insert(r) => rows.insert(r, new[r].clone()),
                        Edit::Change(r) => {
                            let _roles = changed_roles(&rows[r], &new[r]);
                            rows[r] = new[r].clone();
                        }
                    }
                }
                new_ns.push(start.elapsed().as_nanos());
                for edit in &edits {
                    match *edit {
                        Edit::Insert(r) => {
                            new_bytes += row_bytes(&rows[r]);
                            new_built += 1;
                        }
                        Edit::Change(r) => new_bytes += row_bytes(&rows[r]),
                        Edit::Remove(_) => {}
                    }
                }
                edit_count += edits.len();
                assert_eq!(rows, new, "query {query:?}");
            }
        }
        let per = |n: usize| n as f64 / samples as f64;
        println!(
            "[PERF] palette results: {} candidates, {} keystrokes x {rounds} rounds, {:.1} results per keystroke",
            candidates.len(),
            queries.len(),
            per(results)
        );
        println!("[PERF] rank (both ways): {}", spread(&mut rank_ns));
        println!(
            "[PERF] old  JSON property: {}; {:.0} bytes and {:.1} rows built per keystroke",
            spread(&mut old_ns),
            per(old_bytes),
            per(old_built)
        );
        println!(
            "[PERF] new  model update:  {}; {:.0} bytes, {:.1} row edits and {:.1} rows built per keystroke",
            spread(&mut new_ns),
            per(new_bytes),
            per(edit_count),
            per(new_built)
        );
    }
}
