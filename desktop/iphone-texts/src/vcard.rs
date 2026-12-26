// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! vCards: contacts, recent calls, and who a text is from.

/// One line of a card: `TEL;TYPE=CELL:+4912345`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its name in capitals, without a group's prefix (`item1.TEL`).
    pub name: String,
    /// Its parameters as they are, in capitals.
    pub params: Vec<String>,
    /// Its value, unescaped only by whoever knows its parts.
    pub value: String,
}

/// The lines of `text`, with the folded ones made whole.
pub fn lines(text: &str) -> Vec<Line> {
    let mut whole: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        match (raw.strip_prefix([' ', '\t']), whole.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => whole.push(raw.to_owned()),
        }
    }
    whole.iter().filter_map(|l| line(l)).collect()
}

fn line(text: &str) -> Option<Line> {
    // A colon inside quotes is part of a parameter.
    let mut quoted = false;
    let colon = text.char_indices().find(|(_, c)| {
        quoted ^= *c == '"';
        *c == ':' && !quoted
    })?;
    let (head, value) = (&text[..colon.0], &text[colon.0 + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.rsplit('.').next()?.trim().to_ascii_uppercase();
    Some(Line { name, params: parts.map(|p| p.to_ascii_uppercase()).collect(), value: value.to_owned() })
}

/// A value's parts between semicolons, unescaped.
pub fn parts(value: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        let last = parts.last_mut().expect("never empty");
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => last.push('\n'),
                Some(other) => last.push(other),
                None => {}
            },
            ';' => parts.push(String::new()),
            c => last.push(c),
        }
    }
    parts
}

pub fn unescape(value: &str) -> String {
    parts(value).join(";")
}

/// A card's `FN`, or its `N` in the order people say it.
pub fn name(card: &[Line]) -> Option<String> {
    let value = |name: &str| card.iter().find(|l| l.name == name).map(|l| l.value.as_str());
    let full = value("FN").map(unescape).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    full.or_else(|| {
        let parts = parts(value("N")?);
        let part = |i: usize| parts.get(i).map(|p| p.trim()).filter(|p| !p.is_empty());
        let words: Vec<&str> = [3, 1, 2, 0, 4].into_iter().filter_map(part).collect();
        (!words.is_empty()).then(|| words.join(" "))
    })
}

/// A card's numbers, each with its kind (`CELL`, `HOME`, ..., or "").
pub fn numbers(card: &[Line]) -> Vec<(String, String)> {
    let mut numbers = Vec::new();
    for line in card.iter().filter(|l| l.name == "TEL") {
        let number = unescape(&line.value).trim().trim_start_matches("tel:").to_owned();
        if number.is_empty() || numbers.iter().any(|(n, _)| *n == number) {
            continue;
        }
        let kinds = line.params.iter().flat_map(|p| p.strip_prefix("TYPE=").unwrap_or(p).split(','));
        let known =
            |k: &&str| ["CELL", "IPHONE", "HOME", "WORK", "MAIN", "FAX", "PAGER", "OTHER"].contains(k);
        numbers.push((number, kinds.map(|k| k.trim_matches('"')).find(known).unwrap_or("").to_owned()));
    }
    numbers
}

/// The cards in `text`, each as its lines.
pub fn cards(text: &str) -> Vec<Vec<Line>> {
    let mut cards = Vec::new();
    let mut open: Option<Vec<Line>> = None;
    for line in lines(text) {
        let is_card = line.value.trim().eq_ignore_ascii_case("VCARD");
        match line.name.as_str() {
            "BEGIN" if is_card => open = Some(Vec::new()),
            "END" if is_card => cards.extend(open.take()),
            _ => {
                if let Some(card) = &mut open {
                    card.push(line);
                }
            }
        }
    }
    cards
}
