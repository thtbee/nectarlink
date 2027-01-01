// SPDX-License-Identifier: MPL-2.0
//! A program's status in Nectar Island: who may show one, and what its words may be. The
//! programs of the local automation API share one token, so a program is the name it gives
//! itself. That name is what the user allows, and what's shown with everything it says.

use crate::untrusted::outgoing;

/// The action a program is asked about.
pub(crate) const ISLAND_STATUS: &str = "island.status";
/// Most programs kept, allowed or not.
pub const MAX_PROGRAMS: usize = 30;
/// The longest name, in characters: it always has to fit.
pub const NAME_CHARS: usize = 24;
/// Where the user turns programs on and off.
pub(crate) const SETTINGS: &str = "In NectarLink: Settings > AI agents > Programs in Nectar Island.";

/// Names only the app's own things have, as [`ours`] compares them: an i is an l there.
const OURS: [&str; 2] = ["nectarllnk", "nectarlsland"];
/// Marks a name can't have: with them it could be a sentence, a question or an address.
const NOT_IN_NAMES: &str = "?\u{FF1F}\u{061F}!\u{FF01}:\u{FF1A};\"<>/\\|\u{00B7}\u{2022}\u{2026}@";

/// Letters that are drawn as nothing (Hangul fillers), signs that can be any picture (private
/// use, where icon fonts are), and letters made for formulas, which look like plain ones.
fn is_trick(c: char) -> bool {
    matches!(c as u32,
        0x115F | 0x1160 | 0x3164 | 0xFFA0 | 0x2800
        | 0xE000..=0xF8FF
        | 0xF0000..=0x10FFFD
        | 0x1D400..=0x1D7FF)
}

/// Marks drawn over or under the letter before them. In a pile they reach into other lines.
fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20F0 | 0xFE20..=0xFE2F)
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c as u32, 0x00C0..=0x024F)
}

/// Greek and Cyrillic, which have letters that look like Latin ones.
fn is_look_alike(c: char) -> bool {
    c.is_alphabetic() && matches!(c as u32, 0x0370..=0x052F)
}

/// A program's name, or `None` when it can't be one: it has to be 2 to [`NAME_CHARS`]
/// characters that all show, and can't pass for NectarLink's.
pub fn name(given: &str) -> Option<String> {
    let name = given.trim();
    let all_show = outgoing(name) == name
        && !name.chars().any(|c| is_trick(c) || NOT_IN_NAMES.contains(c) || (c.is_whitespace() && c != ' '))
        && text(name, NAME_CHARS) == name;
    let long_enough = (2..=NAME_CHARS).contains(&name.chars().count());
    let has_letter = name.chars().any(char::is_alphanumeric);
    let mixed = name.chars().any(is_latin) && name.chars().any(is_look_alike);
    (all_show && long_enough && has_letter && !mixed && !ours(name)).then(|| name.to_owned())
}

/// Whether `name` reads as one of the app's own, however it's spaced and with digits for letters.
fn ours(name: &str) -> bool {
    let plain: String = name
        .chars()
        // Full-width letters are the plain ones, further on.
        .map(|c| match c as u32 {
            wide @ 0xFF01..=0xFF5E => char::from_u32(wide - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' => 'l',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            _ => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect();
    OURS.iter().any(|ours| plain.contains(ours))
}

/// One line of a program's text as it's shown: nothing hidden and no line breaks, and cut to
/// `max` characters. It's only ever drawn as plain text.
pub fn text(given: &str, max: usize) -> String {
    let mut marks = 0;
    let shown: String = outgoing(given)
        .chars()
        .filter(|&c| {
            marks = if is_mark(c) { marks + 1 } else { 0 };
            marks <= 2 && !is_trick(c)
        })
        .collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_programs_are_taken_as_they_are() {
        for given in [
            "CC Switch",
            "Build",
            "C++ tests",
            "R&D-bot_2",
            "\u{989D}\u{5EA6}\u{52A9}\u{624B}",
            "Сборка",
            "Café",
        ] {
            assert_eq!(name(given).as_deref(), Some(given));
        }
        assert_eq!(name("  CC Switch ").as_deref(), Some("CC Switch"));
    }

    #[test]
    fn a_name_that_hides_something_or_passes_for_ours_is_refused() {
        for given in [
            "",
            "x",
            "--",
            "a name that is much too long",
            "Allow it?",
            "see https://a.b",
            "two\nlines",
            "two  spaces",
            "CC\u{202E}Switch",
            "CC\u{200B}Switch",
            "\u{3164}\u{3164}",
            "\u{E8B8} Settings",
            "NectarLink",
            "Nectar Link update",
            "n3ctar-l1nk",
            "NectarIink",
            "N\u{0435}ctarLink",
            "\u{FF2E}ectarLink",
            "Nectar Island",
        ] {
            assert_eq!(name(given), None, "{given:?}");
        }
    }

    #[test]
    fn text_is_one_line_without_what_cant_be_seen() {
        assert_eq!(text("62%\n\tleft\u{202E}\u{0007}", 60), "62% left");
        assert_eq!(text("<b>62</b>", 60), "<b>62</b>", "drawn as it's written");
        assert_eq!(text("abcdef", 4), "abc\u{2026}");
        assert_eq!(text("a\u{0301}\u{0301}\u{0301}\u{0301}b", 60), "a\u{0301}\u{0301}b");
        assert_eq!(text("\u{E7F5}3", 60), "3", "no pictures from an icon font");
    }
}
