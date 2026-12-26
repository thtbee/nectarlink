// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Sorting and searching ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Date,
    Size,
    Kind,
}

impl SortKey {
    pub fn parse(text: &str) -> Option<SortKey> {
        match text {
            "name" => Some(SortKey::Name),
            "date" => Some(SortKey::Date),
            "size" => Some(SortKey::Size),
            "kind" => Some(SortKey::Kind),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Date => "date",
            SortKey::Size => "size",
            SortKey::Kind => "kind",
        }
    }

    /// The way it first goes: newest and largest first, names from A.
    fn starts_descending(self) -> bool {
        matches!(self, SortKey::Date | SortKey::Size)
    }
}

/// How the folder shown is listed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Options {
    pub sort: SortKey,
    pub descending: bool,
    /// Shows only names with this in them (any case), in the folder shown.
    pub query: String,
    /// Shows dot files and Android's own folders at the root.
    pub show_hidden: bool,
}

impl Options {
    /// Sorts by `key`; picking the key it's sorted by turns the order round.
    pub(crate) fn sort_by(&mut self, key: SortKey) {
        if self.sort == key {
            self.descending = !self.descending;
        } else {
            self.sort = key;
            self.descending = key.starts_descending();
        }
    }
}

/// Compares names the way people count: `IMG_2` before `IMG_10`, any case.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Order {
    fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
        let mut out = String::new();
        while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
            out.push(c);
            chars.next();
        }
        out
    }
    let (low_a, low_b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (low_a.chars().peekable(), low_b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Order::Less,
            (Some(_), None) => return Order::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (m, n) = (digits(&mut x), digits(&mut y));
                let (tm, tn) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order =
                    tm.len().cmp(&tn.len()).then_with(|| tm.cmp(tn)).then_with(|| m.len().cmp(&n.len()));
                if order != Order::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Folders first, whichever way the rest goes; equals by name.
pub(crate) fn compare(a: &StorageEntry, b: &StorageEntry, sort: SortKey, descending: bool) -> Order {
    b.is_dir.cmp(&a.is_dir).then_with(|| {
        let by = match sort {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Date => a.modified.cmp(&b.modified),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Kind => kind_of(&a.name, a.is_dir)
                .cmp(&kind_of(&b.name, b.is_dir))
                .then_with(|| extension(&a.name).cmp(&extension(&b.name))),
        };
        let by = if descending { by.reverse() } else { by };
        by.then_with(|| natural_cmp(&a.name, &b.name))
    })
}

/// Whether the entry stays out of sight while hidden files aren't shown.
pub(crate) fn is_hidden(folder: &str, entry: &StorageEntry) -> bool {
    entry.name.starts_with('.')
        || (folder.is_empty()
            && entry.is_dir
            && SYSTEM_FOLDERS.iter().any(|s| s.eq_ignore_ascii_case(&entry.name)))
}

pub(crate) fn matches_query(name: &str, query: &str) -> bool {
    let query = query.trim();
    query.is_empty() || name.to_lowercase().contains(&query.to_lowercase())
}

/// The folder's entries as shown, in order.
pub(crate) fn shown_entries<'a>(
    folder: &str,
    entries: &'a [StorageEntry],
    options: &Options,
) -> Vec<&'a StorageEntry> {
    let mut shown: Vec<&StorageEntry> = entries
        .iter()
        .filter(|e| options.show_hidden || !is_hidden(folder, e))
        .filter(|e| matches_query(&e.name, &options.query))
        .collect();
    shown.sort_by(|a, b| compare(a, b, options.sort, options.descending));
    shown
}

/// One row of the list.
pub(crate) fn row(folder: &str, entry: &StorageEntry) -> Value {
    let file = !entry.is_dir;
    json!({
        "name": entry.name,
        "path": join(folder, &entry.name),
        "isDir": entry.is_dir,
        "kind": kind_of(&entry.name, entry.is_dir).as_str(),
        "size": entry.size,
        "sizeText": if file { size_text(entry.size) } else { String::new() },
        "modified": entry.modified,
        "media": file && is_media(&entry.name),
        "runsCode": file && runs_code(&entry.name),
    })
}

/// The phone's storage, then each known folder it has at its root.
pub(crate) fn places(root: &[StorageEntry]) -> Value {
    let mut out = vec![json!({ "name": "", "path": "" })];
    for place in PLACES {
        if let Some(e) = root.iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(place)) {
            out.push(json!({ "name": e.name, "path": e.name }));
        }
    }
    Value::Array(out)
}
