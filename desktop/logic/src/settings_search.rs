// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Finding a setting by what people type. Settings' own search and the
//! Command palette both rank with this, so they agree on what comes first.
//!
//! Every word typed has to be somewhere in a row, and where it is decides the
//! order: the title first, then the row's other words ("dark mode" for Mode),
//! its choices, its section and last its description. Words are compared
//! without accents, hyphens or half-spaces ([`plain`]). Chinese, Japanese and
//! Korean are often written without spaces, so there a word is also looked for
//! in pieces: 深色模式 finds the row 模式 with the choice 深色. Chinese titles
//! are found by their pinyin too. Only when nothing fits at all is a slip of
//! the finger forgiven.

use crate::search::{PinyinMatch, fold, pinyin_finds};

/// How much a match counts by where it is.
const TITLE: i64 = 500;
const WORDS: i64 = 400;
const CHOICES: i64 = 330;
const PLACE: i64 = 250;
const DESCRIPTION: i64 = 120;

/// The most of a query that's looked at.
const MAX_QUERY_CHARS: usize = 80;
const MAX_QUERY_WORDS: usize = 8;
/// The longest word that's looked for in pieces.
const MAX_SPLIT_CHARS: usize = 16;

/// Separates phrases in a folded field: never part of a word.
const BREAK: char = '|';

/// A row of Settings, or a section of it, as it's shown.
#[derive(Debug, Clone, Copy, Default)]
pub struct Row<'a> {
    pub title: &'a str,
    /// Other words for it, in phrases with commas between them.
    pub words: &'a str,
    /// The labels of what it offers, with commas between them.
    pub choices: &'a str,
    pub description: &'a str,
    /// The name of its section.
    pub place: &'a str,
    /// The section itself, which comes before its rows.
    pub is_section: bool,
}

/// A [`Row`] the way a search compares it: made once, not for each letter typed.
#[derive(Debug, Clone, Default)]
pub struct Folded {
    title: String,
    words: String,
    choices: String,
    description: String,
    place: String,
    is_section: bool,
    /// Everything in it, with its accents.
    accented: String,
    /// Has Chinese characters, so pinyin can find it.
    han: bool,
}

impl Folded {
    pub fn new(row: &Row) -> Self {
        let (title, words) = (phrases(row.title, false), phrases(row.words, true));
        Self {
            han: title.chars().chain(words.chars()).any(is_han),
            title,
            words,
            choices: phrases(row.choices, true),
            description: phrases(row.description, false),
            place: phrases(row.place, false),
            is_section: row.is_section,
            accented: fold(&[row.title, row.words, row.choices, row.place, row.description].join(" ")),
        }
    }

    fn fields(&self) -> [(&str, i64); 5] {
        [
            (&self.title, TITLE),
            (&self.words, WORDS),
            (&self.choices, CHOICES),
            (&self.place, PLACE),
            (&self.description, DESCRIPTION),
        ]
    }
}

/// What was typed, folded once for all rows.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// The words with one space between them.
    whole: String,
    words: Vec<String>,
    /// The words with accents, as they were typed.
    accented: Vec<String>,
}

impl Query {
    pub fn new(typed: &str) -> Self {
        let typed: String = typed.chars().take(MAX_QUERY_CHARS).collect();
        let words: Vec<String> = phrases(&typed, false)
            .split(' ')
            .filter(|w| !w.is_empty())
            .take(MAX_QUERY_WORDS)
            .map(str::to_owned)
            .collect();
        let accented = fold(&typed)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().any(is_accented))
            .map(str::to_owned)
            .collect();
        Self { whole: words.join(" "), words, accented }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// The rows `query` finds, by their index and with their score, best first.
/// Rows that fit equally well keep their order.
pub fn rank<'a>(rows: impl IntoIterator<Item = &'a Folded> + Clone, query: &Query) -> Vec<(usize, i64)> {
    let mut found = Vec::new();
    for forgiving in [false, true] {
        found = rows
            .clone()
            .into_iter()
            .enumerate()
            .filter_map(|(i, row)| Some((i, score(row, query, forgiving)?)))
            .collect::<Vec<_>>();
        if !found.is_empty() {
            break;
        }
    }
    found.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    found
}

/// How well `row` fits, or None when a word of the query is nowhere in it.
/// `forgiving` lets a word be a letter or two off.
fn score(row: &Folded, query: &Query, forgiving: bool) -> Option<i64> {
    if query.is_empty() {
        return None;
    }
    let mut total = whole_score(row, &query.whole) + if row.is_section { 60 } else { 0 };
    for word in &query.words {
        let found = word_score(row, word)
            .or_else(|| split_score(row, word))
            .or_else(|| pinyin_score(row, word))
            .or_else(|| if forgiving { typo_score(row, word) } else { None });
        total += found?;
    }
    // Accents someone typed mean something: in Vietnamese tối is dark, tới is to.
    let as_typed = query.accented.iter().all(|word| row.accented.contains(word.as_str()));
    Some(if as_typed { total } else { total / 4 })
}

/// More for the whole query in one place: the row's title, or one of its
/// other names.
fn whole_score(row: &Folded, whole: &str) -> i64 {
    let title = if row.title == whole {
        2_000
    } else if is_ending(whole, &row.title) {
        1_500
    } else if row.title.starts_with(whole) {
        1_200
    } else {
        occurrences(&row.title, whole).filter(|o| o.starts).map(|_| 850).max().unwrap_or(0)
    };
    let name = row
        .words
        .split(BREAK)
        .map(|phrase| {
            if phrase == whole {
                800
            } else if phrase.starts_with(whole) {
                400
            } else {
                0
            }
        })
        .max()
        .unwrap_or(0);
    title.max(name)
}

/// The best place `word` is in.
fn word_score(row: &Folded, word: &str) -> Option<i64> {
    row.fields().into_iter().filter_map(|(field, weight)| Some(weight + in_field(field, word)?)).max()
}

/// How well `word` sits in `field`: as a word of its own best, as the start of
/// one next, inside one least.
fn in_field(field: &str, word: &str) -> Option<i64> {
    // Short Latin letters are inside nearly every word.
    let inside = word.chars().any(is_unspaced) || word.chars().nth(2).is_some();
    let whole = occurrences(field, word)
        .filter_map(|o| {
            let fits = match (o.starts, o.ends) {
                (true, true) => 150,
                (true, false) => 110,
                (false, _) if word.chars().any(is_unspaced) => 100,
                (false, _) if inside => 20,
                (false, _) => return None,
            };
            Some(fits + if o.first { 30 } else { 0 })
        })
        .max();
    whole.or_else(|| words_of(field).any(|known| is_ending(word, known)).then_some(60))
}

/// Whether `typed` is `known` with an ending too many: "sounds" for sound.
fn is_ending(typed: &str, known: &str) -> bool {
    known.chars().nth(3).is_some()
        && typed.strip_prefix(known).is_some_and(|rest| (1..=2).contains(&rest.chars().count()))
}

/// `word` found in pieces, for scripts written without spaces: the fewest
/// pieces that cover it, each somewhere in the row.
fn split_score(row: &Folded, word: &str) -> Option<i64> {
    if !word.chars().any(is_unspaced) {
        return None;
    }
    // Where each character starts, and the end.
    let starts: Vec<usize> = word.char_indices().map(|(i, _)| i).chain([word.len()]).collect();
    let chars = starts.len() - 1;
    if !(2..=MAX_SPLIT_CHARS).contains(&chars) {
        return None;
    }
    /// The best way to cover the start of the word.
    #[derive(Clone, Copy, Default)]
    struct Cover {
        pieces: i64,
        score: i64,
        /// One piece is longer than a character.
        solid: bool,
    }
    let mut covers: Vec<Option<Cover>> = vec![None; chars + 1];
    covers[0] = Some(Cover::default());
    for from in 0..chars {
        let Some(so_far) = covers[from] else { continue };
        let mut keep = |to: usize, next: Cover| {
            let better = covers[to].is_none_or(|c| {
                (-next.pieces, next.score) > (-c.pieces, c.score) || (next.solid && !c.solid)
            });
            if better {
                covers[to] = Some(next);
            }
        };
        if is_joining(&word[starts[from]..starts[from + 1]]) {
            keep(from + 1, so_far);
        }
        for to in from + 1..=chars {
            let piece = &word[starts[from]..starts[to]];
            let single = to == from + 1;
            // One character alone says little: only the title counts.
            let found =
                if single { in_field(&row.title, piece).map(|s| TITLE + s) } else { word_score(row, piece) };
            match found {
                Some(score) => keep(
                    to,
                    Cover {
                        pieces: so_far.pieces + 1,
                        score: so_far.score + score,
                        solid: so_far.solid || !single,
                    },
                ),
                // What isn't there isn't there with more after it.
                None if !single => break,
                None => {}
            }
        }
    }
    covers[chars].filter(|c| c.solid).map(|c| c.score / c.pieces - 40 * (c.pieces - 1))
}

/// The pinyin of the title or one of the row's other names.
fn pinyin_score(row: &Folded, word: &str) -> Option<i64> {
    if !row.han || word.len() < 2 {
        return None;
    }
    let fits = |text: &str, weight: i64| {
        pinyin_finds(word, text).map(|m| weight + if m == PinyinMatch::ToTheEnd { 90 } else { 70 })
    };
    fits(&row.title, TITLE).or_else(|| row.words.split(BREAK).filter_map(|phrase| fits(phrase, WORDS)).max())
}

/// `word` a letter off a word of the title or the row's other names, or two
/// off a long one.
fn typo_score(row: &Folded, word: &str) -> Option<i64> {
    let typed: Vec<char> = word.chars().collect();
    let allowed = match typed.len() {
        0..=4 => return None,
        5..=8 => 1,
        _ => 2,
    };
    [(&row.title, TITLE), (&row.words, WORDS)]
        .into_iter()
        .filter(|(field, _)| words_of(field).any(|known| close(&typed, known, allowed)))
        .map(|(_, weight)| weight / 2)
        .max()
}

/// Whether `known` is at most `allowed` slips from `typed`: a letter too many,
/// too few or wrong, or two swapped. The first letter has to be right.
fn close(typed: &[char], known: &str, allowed: usize) -> bool {
    let known: Vec<char> = known.chars().collect();
    if typed.first() != known.first() || typed.len().abs_diff(known.len()) > allowed {
        return false;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=known.len()).collect();
    for i in 1..=typed.len() {
        let mut row = vec![i; known.len() + 1];
        for j in 1..=known.len() {
            let wrong = usize::from(typed[i - 1] != known[j - 1]);
            row[j] = (last[j - 1] + wrong).min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && typed[i - 1] == known[j - 2] && typed[i - 2] == known[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        before = std::mem::replace(&mut last, row);
    }
    last[known.len()] <= allowed
}

/// One place a word is in a field.
struct Occurrence {
    /// At the start of a word, and at the end of one.
    starts: bool,
    ends: bool,
    /// At the start of the field or of a phrase in it.
    first: bool,
}

fn occurrences<'a>(field: &'a str, word: &'a str) -> impl Iterator<Item = Occurrence> + 'a {
    field.match_indices(word).map(|(at, found)| {
        let before = field[..at].chars().next_back();
        let after = field[at + found.len()..].chars().next();
        Occurrence {
            starts: before.is_none_or(is_gap),
            ends: after.is_none_or(is_gap),
            first: before.is_none_or(|c| c == BREAK),
        }
    })
}

fn is_gap(c: char) -> bool {
    c == ' ' || c == BREAK
}

fn words_of(field: &str) -> impl Iterator<Item = &str> {
    field.split(is_gap).filter(|w| !w.is_empty())
}

/// `text` as words with one space between them. With `listed`, its commas
/// part phrases.
fn phrases(text: &str, listed: bool) -> String {
    let mut out = String::with_capacity(text.len());
    // What goes in before the next letter.
    let mut gap = None;
    for c in plain(text).chars() {
        if c.is_alphanumeric() || is_mark(c) {
            if let Some(gap) = gap.take().filter(|_| !out.is_empty()) {
                out.push(gap);
            }
            out.push(c);
        } else if listed && matches!(c, ',' | '،' | '、') {
            gap = Some(BREAK);
        } else {
            gap = gap.or(Some(' '));
        }
    }
    out
}

/// `text` the way settings are compared: [`fold`], and then without accents
/// (größe is grosse), hyphens and apostrophes inside words (Wi-Fi is wifi) or
/// characters nobody sees. Katakana and hiragana are one, and so are the ways
/// to type an Arabic or Persian letter.
fn plain(text: &str) -> String {
    let folded = fold(text);
    let mut out = String::with_capacity(folded.len());
    let mut chars = folded.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' '..='~' if c != '-' && c != '\'' => out.push(c),
            '-' | '\'' | '\u{2010}' | '\u{2011}' | '\u{2019}' => {
                let before = out.chars().rev().take_while(|c| c.is_alphanumeric()).take(3).count();
                // French's l' and d' are words before a word (l'écran).
                let word = if matches!(c, '\'' | '\u{2019}') { 3 } else { 1 };
                let joins = before >= word && chars.peek().is_some_and(|c| c.is_alphanumeric());
                if !joins {
                    out.push(' ');
                }
            }
            // Accents of their own, Arabic vowel signs and stretches, and marks of direction and joining.
            '\u{300}'..='\u{36F}'
            | '\u{640}'
            | '\u{64B}'..='\u{652}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}' => {}
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            c if is_accented(c) => out.push(bare_letter(c)),
            'ё' => out.push('е'),
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ة' => out.push('ه'),
            'ي' | 'ى' => out.push('ی'),
            'ك' => out.push('ک'),
            'ァ'..='ヶ' => out.push(char::from_u32(c as u32 - 0x60).unwrap_or(c)),
            c => out.push(c),
        }
    }
    out
}

/// A Latin letter beyond a to z.
fn is_accented(c: char) -> bool {
    matches!(c, '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')
}

/// A Latin letter without its accent, for the languages the app speaks.
fn bare_letter(c: char) -> char {
    const LETTERS: &[(char, &str)] = &[
        ('a', "àáâãäåāăąǎạảấầẩẫậắằẳẵặ"),
        ('c', "çćĉċč"),
        ('d', "ďđ"),
        ('e', "èéêëēĕėęěẹẻẽếềểễệ"),
        ('g', "ĝğġģ"),
        ('h', "ĥħ"),
        ('i', "ìíîïĩīĭįıǐỉị"),
        ('j', "ĵ"),
        ('k', "ķ"),
        ('l', "ĺļľŀł"),
        ('n', "ñńņň"),
        ('o', "òóôõöøōŏőơǒọỏốồổỗộớờởỡợ"),
        ('r', "ŕŗř"),
        ('s', "śŝşšș"),
        ('t', "ţťŧț"),
        ('u', "ùúûüũūŭůűųưǔụủứừửữự"),
        ('w', "ŵ"),
        ('y', "ýÿŷỳỵỷỹ"),
        ('z', "źżž"),
    ];
    LETTERS.iter().find(|(_, accented)| accented.contains(c)).map_or(c, |&(bare, _)| bare)
}

/// Marks that belong to the letter before them: Japanese voicing marks.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{3099}' | '\u{309A}')
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{323AF}')
}

/// Chinese, Japanese and Korean characters: words often have no space between them.
fn is_unspaced(c: char) -> bool {
    is_han(c) || matches!(c, '\u{3005}' | '\u{3040}'..='\u{30FF}' | '\u{AC00}'..='\u{D7AF}')
}

/// A small word that only joins others (通知の音, 通知的声音). Hiragana: [`plain`]
/// has made katakana into it.
fn is_joining(piece: &str) -> bool {
    matches!(piece, "の" | "を" | "に" | "は" | "が" | "で" | "と" | "へ" | "的")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row<'a>(title: &'a str, words: &'a str, choices: &'a str) -> Row<'a> {
        Row { title, words, choices, ..Row::default() }
    }

    fn found<'a>(rows: &[Row<'a>], query: &str) -> Vec<&'a str> {
        let folded: Vec<Folded> = rows.iter().map(Folded::new).collect();
        rank(&folded, &Query::new(query)).into_iter().map(|(i, _)| rows[i].title).collect()
    }

    #[test]
    fn the_title_comes_before_other_words_choices_section_and_description() {
        let rows = [
            Row { title: "In its description", description: "A lamp for the desk", ..Row::default() },
            Row { title: "In its section", place: "Lamp", ..Row::default() },
            row("In its choices", "", "Off, Lamp"),
            row("In its words", "torch, lamp", ""),
            row("Desk lamp", "", ""),
            row("Lamp colour", "", ""),
            row("Lamp", "", ""),
            Row { title: "Lamp", is_section: true, description: "the section", ..Row::default() },
        ];
        let folded: Vec<Folded> = rows.iter().map(Folded::new).collect();
        let order: Vec<usize> = rank(&folded, &Query::new("lamp")).into_iter().map(|(i, _)| i).collect();
        assert_eq!(order, [7, 6, 5, 4, 3, 2, 1, 0]);
    }

    #[test]
    fn a_name_of_its_own_beats_words_scattered_over_a_row() {
        let rows = [
            Row { title: "Sync mode", description: "Dark corners too", ..Row::default() },
            row("Mode", "dark mode, night", "Light, Dark"),
        ];
        assert_eq!(found(&rows, "dark mode"), ["Mode", "Sync mode"]);
        assert_eq!(found(&rows, "Dark  MODE!"), ["Mode", "Sync mode"]);
    }

    #[test]
    fn every_word_has_to_be_somewhere() {
        let rows = [row("Notification sound", "", ""), row("Ring sound", "", "")];
        assert_eq!(found(&rows, "ring sound"), ["Ring sound"]);
        assert!(found(&rows, "sound printer").is_empty());
        assert!(found(&rows, "").is_empty());
        assert!(found(&rows, " ,. ").is_empty());
    }

    #[test]
    fn hyphens_accents_and_endings_do_not_matter() {
        let rows =
            [row("Sync on Wi-Fi only", "", ""), row("Größe des Textes", "", ""), row("Don't ring", "", "")];
        for query in ["wifi", "wi-fi", "Wi‑Fi"] {
            assert_eq!(found(&rows, query), ["Sync on Wi-Fi only"], "{query}");
        }
        assert_eq!(found(&rows, "grosse"), ["Größe des Textes"]);
        assert_eq!(found(&rows, "dont"), ["Don't ring"]);
        assert_eq!(
            found(&[row("Partage d’écran", "", ""), row("Écran", "", "")], "ecran"),
            ["Écran", "Partage d’écran"]
        );
        assert_eq!(
            found(&[row("Notification sound", "", "")], "notification sounds"),
            ["Notification sound"]
        );
        assert_eq!(found(&[row("Cỡ chữ", "", "")], "co chu"), ["Cỡ chữ"]);
        assert_eq!(found(&[row("Karanlık", "", "")], "KARANLIK"), ["Karanlık"]);
    }

    #[test]
    fn a_title_with_an_ending_too_many_comes_before_one_with_more_words() {
        let rows = [row("Media during notification sounds", "", ""), row("Notification sound", "", "")];
        assert_eq!(found(&rows, "notification sounds")[0], "Notification sound");
    }

    #[test]
    fn accents_that_were_typed_decide_between_words() {
        let rows = [row("Gửi tới", "", ""), row("Chế độ", "", "Sáng, Tối")];
        assert_eq!(found(&rows, "tối"), ["Chế độ", "Gửi tới"]);
        assert_eq!(found(&rows, "tới"), ["Gửi tới", "Chế độ"]);
        assert_eq!(found(&rows, "toi"), ["Gửi tới", "Chế độ"]);
    }

    #[test]
    fn arabic_and_persian_spellings_are_one() {
        assert_eq!(found(&[row("الإشعارات", "", "")], "اشعارات"), ["الإشعارات"]);
        assert_eq!(found(&[row("فایل‌های دریافتی", "", "")], "فايلهاي"), ["فایل‌های دریافتی"]);
        // An Arabic comma parts phrases too.
        assert_eq!(found(&[row("الوضع", "ليلي، الوضع الداكن", "")], "الوضع الداكن"), ["الوضع"]);
    }

    #[test]
    fn words_without_spaces_are_found_in_pieces() {
        let rows = [row("模式", "", "跟随系统, 浅色, 深色"), row("主题", "", ""), row("通知声音", "", "")];
        assert_eq!(found(&rows, "深色模式"), ["模式"]);
        assert_eq!(found(&rows, "通知的声音"), ["通知声音"]);
        assert!(found(&rows, "深色打印机").is_empty());
        let rows = [row("モード", "", "ライト, ダーク"), row("通知音", "", "")];
        assert_eq!(found(&rows, "ダークモード"), ["モード"]);
        assert_eq!(found(&rows, "だーくもーど"), ["モード"]);
        assert_eq!(found(&rows, "通知の音"), ["通知音"]);
        let rows = [row("모드", "", "라이트, 다크")];
        assert_eq!(found(&rows, "다크모드"), ["모드"]);
        assert_eq!(found(&rows, "다크 모드"), ["모드"]);
    }

    #[test]
    fn one_character_alone_is_not_enough_to_piece_a_word_together() {
        // 模 and 式 are both there, but 式模 isn't a word in it.
        assert!(found(&[row("模式", "", "")], "式模").is_empty());
    }

    #[test]
    fn chinese_titles_are_found_by_pinyin() {
        let rows = [row("剪贴板历史记录", "", ""), row("模式", "深色模式", "")];
        assert_eq!(found(&rows, "jtb"), ["剪贴板历史记录"]);
        assert_eq!(found(&rows, "shensemoshi"), ["模式"]);
    }

    #[test]
    fn a_slip_is_forgiven_only_when_nothing_else_fits() {
        let rows =
            [row("Notification sound", "", ""), row("Quiet hours", "", ""), row("Start at login", "", "")];
        assert_eq!(found(&rows, "notifcation"), ["Notification sound"]);
        assert_eq!(found(&rows, "queit"), ["Quiet hours"]);
        assert_eq!(found(&rows, "smart"), ["Start at login"]);
        let rows = [row("Smart home", "", ""), row("Start at login", "", "")];
        assert_eq!(found(&rows, "start"), ["Start at login"]);
        // Short words are too easily something else.
        assert!(found(&rows, "hone").is_empty());
    }

    #[test]
    fn short_letters_are_not_looked_for_inside_words() {
        assert!(found(&[row("Notification sound", "", "")], "at").is_empty());
        assert_eq!(found(&[row("Notification sound", "", "")], "no"), ["Notification sound"]);
    }

    #[test]
    fn long_or_odd_text_is_taken_calmly() {
        let rows = [row("模式", "a,,b", ","), row("", "", "")];
        for query in ["深".repeat(500), "a ".repeat(500), "\u{300}".into(), "'-'".into(), "👩‍💻".into()]
        {
            let _ = found(&rows, &query);
        }
    }
}
