// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Finding and ordering names typed in Chinese (#857).
//!
//! Search boxes compare a folded query (lowercase, full-width letters made
//! narrow) against folded text, and when that misses, against the pinyin of
//! a name's Chinese characters: `weixin`, `wx` or `wxin` all find 微信, and
//! every reading of a character counts, so `zsyh` finds 招商银行 even though
//! 行 is usually read xing. Lists of names sort by the same pinyin, so 微信
//! sits under W among the Latin names, the way a phone's launcher lists it.
//!
//! The readings come from the `pinyin` crate's tables, built into the app;
//! nothing is looked up or cached at run time.

use pinyin::{Pinyin, PinyinMulti, ToPinyin, ToPinyinMulti};

/// The longest query, in letters, that's tried as pinyin.
const MAX_PINYIN_QUERY: usize = 32;
/// How many characters and Latin words of a name the pinyin match looks at.
const MAX_UNITS: usize = 64;

/// `s` the way searches compare it: lowercase, full-width letters, digits
/// and punctuation (what a Chinese input method types in full-width mode)
/// made narrow, the ideographic space made a plain one, and trimmed.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().map(narrow) {
        out.extend(c.to_lowercase());
    }
    let trimmed = out.trim();
    if trimmed.len() == out.len() { out } else { trimmed.to_owned() }
}

fn narrow(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

/// Whether `query` finds an entry: as part of its `plain` text (numbers,
/// package names, anything matched only as typed) or of its `names`, or as
/// the pinyin of the Chinese characters in `names`. An empty query finds
/// everything.
pub fn matches(query: &str, plain: &str, names: &str) -> bool {
    let query = fold(query);
    if query.is_empty() {
        return true;
    }
    let names = fold(names);
    if names.contains(&query) || fold(plain).contains(&query) {
        return true;
    }
    pinyin_finds_folded(&query, &names).is_some()
}

/// How a pinyin query matched a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PinyinMatch {
    /// It spells some of the name's characters (`wx` in 王小明).
    Part,
    /// It spells through to the name's last character (`wx` in 微信, or in
    /// "Mirror 微信"), which ranks a little higher.
    ToTheEnd,
}

/// Whether `query` is the pinyin of Chinese characters in `name`, in full,
/// by initials or mixed (`weixin`, `wx`, `wxin` for 微信), and how. None
/// for a name without Chinese characters.
pub fn pinyin_finds(query: &str, name: &str) -> Option<PinyinMatch> {
    pinyin_finds_folded(&fold(query), &fold(name))
}

fn pinyin_finds_folded(query: &str, name: &str) -> Option<PinyinMatch> {
    // A pinyin input method committed raw puts ' between syllables (wei'xin),
    // and people type spaces between them too.
    let letters: String = query.chars().filter(|c| *c != ' ' && *c != '\'').collect();
    if !is_pinyin_query(&letters) {
        return None;
    }
    let units = units(name);
    if units.is_empty() {
        return None;
    }
    let q = letters.as_bytes();
    if Speller::new(q, &units, true).anywhere() {
        Some(PinyinMatch::ToTheEnd)
    } else if Speller::new(q, &units, false).anywhere() {
        Some(PinyinMatch::Part)
    } else {
        None
    }
}

/// Whether `q` can be pinyin: 1 to 32 ASCII letters and digits (digits only
/// match digits in a name, such as the 58 in 58同城), at least one a letter.
fn is_pinyin_query(q: &str) -> bool {
    (1..=MAX_PINYIN_QUERY).contains(&q.len())
        && q.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && q.bytes().any(|b| b.is_ascii_lowercase())
}

/// One step of a name, for pinyin: a Chinese character with all its
/// readings, or a run of Latin letters and digits (the QQ in QQ音乐).
enum Unit<'a> {
    Han(PinyinMulti),
    Word(&'a [u8]),
}

/// The steps of a folded `name`. Anything else (spaces, punctuation, other
/// scripts) only separates Latin words, so 微信 读书 reads as four steps.
/// Empty when the name has no Chinese character, so Latin-only names never
/// match by pinyin.
fn units(name: &str) -> Vec<Unit<'_>> {
    let mut out = Vec::new();
    let mut han = false;
    let mut word: Option<usize> = None;
    for (i, c) in name.char_indices() {
        if c.is_ascii_alphanumeric() {
            word.get_or_insert(i);
            continue;
        }
        if let Some(start) = word.take() {
            out.push(Unit::Word(&name.as_bytes()[start..i]));
        }
        if let Some(readings) = c.to_pinyin_multi() {
            out.push(Unit::Han(readings));
            han = true;
        }
        if out.len() >= MAX_UNITS {
            break;
        }
    }
    if let Some(start) = word {
        out.push(Unit::Word(&name.as_bytes()[start..]));
    }
    if !han {
        out.clear();
    }
    out.truncate(MAX_UNITS);
    out
}

/// How many bytes at the start of `q` spell the start of `reading`. A ü in
/// the reading takes the v people type for it, or a u; ê takes an e.
fn reading_prefix(q: &[u8], reading: &str) -> usize {
    let mut n = 0;
    for c in reading.chars() {
        let Some(&b) = q.get(n) else { break };
        let same = match c {
            'ü' => b == b'v' || b == b'u',
            'ê' => b == b'e',
            c => c.is_ascii() && b == c as u8,
        };
        if !same {
            break;
        }
        n += 1;
    }
    n
}

fn word_prefix(q: &[u8], word: &[u8]) -> usize {
    q.iter().zip(word).take_while(|(a, b)| a == b).count()
}

/// Whether a pinyin query (lowercase ASCII) spells consecutive steps of a
/// name, starting at any step: each step gives the query a non-empty start
/// of one of its readings (or of its Latin word), so `wx`, `weix`, `wxin`
/// and `weixin` spell 微信 but `eix` doesn't. With `to_end`, the spelling
/// has to finish on the name's last step.
struct Speller<'q, 'u, 'n> {
    q: &'q [u8],
    units: &'u [Unit<'n>],
    to_end: bool,
    /// For each (step, query position): 0 not tried, 1 no, 2 yes.
    memo: Vec<u8>,
}

impl<'q, 'u, 'n> Speller<'q, 'u, 'n> {
    fn new(q: &'q [u8], units: &'u [Unit<'n>], to_end: bool) -> Self {
        let memo = vec![0; (units.len() + 1) * (q.len() + 1)];
        Self { q, units, to_end, memo }
    }

    fn anywhere(&mut self) -> bool {
        !self.q.is_empty() && (0..self.units.len()).any(|start| self.spells(start, 0))
    }

    /// Whether `q[pos..]` spells steps `unit..` of the name, in order.
    fn spells(&mut self, unit: usize, pos: usize) -> bool {
        if pos == self.q.len() {
            return !self.to_end || unit == self.units.len();
        }
        if unit == self.units.len() {
            return false;
        }
        let slot = unit * (self.q.len() + 1) + pos;
        if self.memo[slot] != 0 {
            return self.memo[slot] == 2;
        }
        let q = self.q;
        let rest = &q[pos..];
        let found = match self.units[unit] {
            Unit::Word(word) => {
                let n = word_prefix(rest, word);
                (1..=n).rev().any(|len| self.spells(unit + 1, pos + len))
            }
            Unit::Han(readings) => readings.into_iter().any(|reading| {
                let n = reading_prefix(rest, reading.plain());
                (1..=n).rev().any(|len| self.spells(unit + 1, pos + len))
            }),
        };
        self.memo[slot] = if found { 2 } else { 1 };
        found
    }
}

/// The order a list of names sorts in: by pinyin, with each Chinese
/// character read by its first reading, among the Latin names (微信 as
/// weixin, under W). Digits come first, then a to z, then other scripts in
/// their own order (Japanese kana stay in gojūon order). Names that read
/// the same fall back to the folded name, so homophones still sort by
/// character and case alone doesn't reorder anything.
pub fn sort_key(label: &str) -> (String, String) {
    let folded = fold(label);
    let mut key = String::with_capacity(folded.len() * 2);
    for c in folded.chars() {
        match c.to_pinyin() {
            Some(reading) => key.extend(spelled(reading)),
            None => key.push(c),
        }
    }
    (key, folded)
}

/// A reading in plain letters, ü written v as pinyin keyboards do, which
/// also sorts lü after lu.
fn spelled(reading: Pinyin) -> impl Iterator<Item = char> {
    reading.plain().chars().map(|c| match c {
        'ü' => 'v',
        'ê' => 'e',
        c => c,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn fold_makes_full_width_letters_narrow_and_lowercase() {
        assert_eq!(fold("ＷｅｉＸｉｎ"), "weixin");
        assert_eq!(fold("\u{3000}ｗｘ\u{3000}"), "wx");
        assert_eq!(fold("Wei\u{3000}Xin"), "wei xin");
        assert_eq!(fold("  MiXeD Case "), "mixed case");
        assert_eq!(fold("１２３！"), "123!");
        assert_eq!(fold("微信"), "微信");
    }

    #[test]
    fn chinese_names_match_their_pinyin() {
        for q in [
            "微信",
            "微",
            "weixin",
            "wx",
            "wei xin",
            "wei'xin",
            "weix",
            "wxin",
            "xin",
            "WX",
            "ｗｘ",
            "ｗｅｉｘｉｎ",
        ] {
            assert!(matches(q, "", "微信"), "{q} should find 微信");
        }
    }

    #[test]
    fn every_reading_of_a_character_counts() {
        // 行 reads xing first, hang in 银行.
        for q in ["zsyh", "zhaoshangyinhang", "zhaoshang", "yinhang", "zsyx"] {
            assert!(matches(q, "", "招商银行"), "{q} should find 招商银行");
        }
        // Traditional characters have readings too.
        assert!(matches("yh", "", "銀行"));
        assert!(matches("zhonghuayinhang", "", "中華銀行"));
    }

    #[test]
    fn latin_words_inside_a_chinese_name_take_part() {
        assert!(matches("qqyy", "", "QQ音乐"));
        assert!(matches("qq", "", "QQ音乐"));
        assert!(matches("qqyinyue", "", "QQ音乐"));
        assert!(matches("58tc", "", "58同城"));
        assert!(matches("wxds", "", "微信 读书"));
    }

    #[test]
    fn u_with_umlaut_takes_v_or_u() {
        assert!(matches("lv", "", "绿洲"));
        assert!(matches("lvzhou", "", "绿洲"));
        assert!(matches("luzhou", "", "绿洲"));
    }

    #[test]
    fn a_match_that_reaches_the_end_of_the_name_says_so() {
        assert_eq!(pinyin_finds("wx", "微信"), Some(PinyinMatch::ToTheEnd));
        assert_eq!(pinyin_finds("wx", "Mirror 微信"), Some(PinyinMatch::ToTheEnd));
        assert_eq!(pinyin_finds("xin", "微信"), Some(PinyinMatch::ToTheEnd));
        assert_eq!(pinyin_finds("wx", "王小明"), Some(PinyinMatch::Part));
        assert_eq!(pinyin_finds("wx", "WeChat"), None);
        assert_eq!(pinyin_finds("微信", "微信"), None);
    }

    #[test]
    fn near_misses_stay_out() {
        assert!(!matches("wy", "", "微信"));
        // Pinyin starts at a syllable, not in the middle of one.
        assert!(!matches("eix", "", "微信"));
        assert!(!matches("weixinx", "", "微信"));
        // Steps in order only.
        assert!(!matches("xw", "", "微信"));
        // Latin-only names never take the pinyin path.
        assert!(!matches("wc", "", "WeChat"));
        assert!(!matches("gp", "", "Google Play"));
        // Things that can't be pinyin.
        assert!(!matches("w-x", "", "微信"));
        assert!(!matches("123", "", "微信"));
    }

    #[test]
    fn plain_text_and_latin_names_still_match_as_typed() {
        assert!(matches("wec", "", "WeChat"));
        assert!(matches("WECHAT", "", "WeChat"));
        assert!(matches("tencent", "com.tencent.mm", "微信"));
        assert!(matches("138", "+86 138 0000 0000", "张三"));
        assert!(matches("", "", "anything"));
        assert!(matches("  ", "", "anything"));
        assert!(!matches("zz", "com.tencent.mm", "微信"));
    }

    #[test]
    fn a_long_name_or_query_stays_bounded() {
        let name = "微信".repeat(200);
        assert!(matches("wxwxwx", "", &name));
        let long_query = "w".repeat(MAX_PINYIN_QUERY + 1);
        assert!(!matches(&long_query, "", &name));
        // Only the first 64 steps are looked at.
        let late = format!("{}招商", "，".repeat(10) + &"a ".repeat(70));
        assert!(!matches("zs", "", &late));
    }

    fn sorted(labels: &[&str]) -> Vec<String> {
        let mut out: Vec<String> = labels.iter().map(|s| s.to_string()).collect();
        out.sort_by_cached_key(|l| sort_key(l));
        out
    }

    #[test]
    fn chinese_names_sort_by_pinyin_among_latin_ones() {
        assert_eq!(
            sorted(&["支付宝", "Chrome", "微信", "抖音", "2048", "Alipay", "百度"]),
            ["2048", "Alipay", "百度", "Chrome", "抖音", "微信", "支付宝"]
        );
    }

    #[test]
    fn case_and_width_alone_dont_reorder() {
        // A stable sort keeps the phone's order for names that fold the same.
        assert_eq!(sorted(&["Zoom", "ｚｏｏｍ", "zoom"]), ["Zoom", "ｚｏｏｍ", "zoom"]);
        assert_eq!(sorted(&["b", "A", "a", "B"]), ["A", "a", "b", "B"]);
    }

    #[test]
    fn names_that_read_the_same_sort_by_character() {
        let key_a = sort_key("微博");
        let key_b = sort_key("微波");
        assert_eq!(key_a.0, key_b.0);
        assert_ne!(key_a, key_b);
        assert_eq!(sorted(&["维修", "微信", "微博"]), ["微博", "微信", "维修"]);
    }

    #[test]
    fn other_scripts_come_after_latin_and_chinese() {
        // 中国 reads zhongguo, before zoom; hiragana come before katakana.
        assert_eq!(sorted(&["ガイド", "らくらく", "Zoom", "中国"]), ["中国", "Zoom", "らくらく", "ガイド"]);
    }

    /// Chinese names to search: 2-5 characters spread over the common block.
    fn generated_names(count: usize) -> Vec<String> {
        (0..count)
            .map(|i| {
                let len = 2 + i % 4;
                (0..len)
                    .map(|j| char::from_u32(0x4E00 + ((i * 7919 + j * 104_729) % 20_000) as u32).unwrap())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn filtering_2000_names_stays_fast() {
        let names = generated_names(2_000);
        let queries = [
            "wx", "zsyh", "weixin", "bd", "zhifubao", "a", "zh", "shang", "yy", "qq", "xin", "lv", "dy",
            "zhongguo", "wangyi", "ali", "j", "hua", "xyz", "mmmm",
        ];
        // The fastest of a few runs, as in the Command Palette's test: one run
        // can be slowed by whatever else the machine is doing.
        let mut fastest = std::time::Duration::MAX;
        let mut found = 0;
        for _ in 0..3 {
            found = 0;
            let start = Instant::now();
            for q in queries {
                found += names.iter().filter(|n| matches(q, "", n)).count();
            }
            fastest = fastest.min(start.elapsed());
        }
        assert!(found > 0);
        // About 15 ms in a release build and 100 in a debug one on the dev PC.
        // CI's macOS runners have taken over 400 ms in a debug build, so the
        // limits only catch a search that grows out of hand, not a busy runner.
        let limit = if cfg!(debug_assertions) { 5_000 } else { 500 };
        assert!(
            fastest.as_millis() < limit,
            "filtering 2,000 names 20 times took {} ms",
            fastest.as_millis()
        );
    }
}
