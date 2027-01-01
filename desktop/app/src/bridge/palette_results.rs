// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        let _step = crate::open_steps::step("PaletteResults");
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
}
