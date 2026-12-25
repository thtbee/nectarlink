// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The font picker's families (#733): one entry for each family.
//!
//! Windows names a family's faces past Regular, Italic, Bold and Bold Italic
//! as families of their own ("Google Sans Flex Black Italic"), and Qt lists
//! them that way. Those fold into their family when it's installed, and the
//! slanted ones never show: a picked family is drawn upright at the theme's
//! weights.

use std::collections::HashSet;

/// Words a face's style adds after its family's name, lowercase.
const STYLE_WORDS: &[&str] = &[
    "thin",
    "hairline",
    "extralight",
    "ultralight",
    "light",
    "semilight",
    "demilight",
    "regular",
    "book",
    "normal",
    "medium",
    "semibold",
    "demibold",
    "bold",
    "extrabold",
    "ultrabold",
    "black",
    "heavy",
    "extrablack",
    "ultrablack",
    "italic",
    "oblique",
    // The first half of "Extra Bold" and the like, written apart.
    "extra",
    "ultra",
    "semi",
    "demi",
];

/// Style words of a slanted face.
const SLANTED_WORDS: &[&str] = &["italic", "oblique"];

/// A family name read as a family and the style words after it.
struct StyleNamed<'a> {
    /// The names it could be a face of, shortest first: "Google Sans Flex
    /// Black Italic" gives "Google Sans Flex", then "Google Sans Flex Black".
    bases: Vec<&'a str>,
    /// Whether the style words name a slanted face.
    slanted: bool,
}

fn style_named(name: &str) -> StyleNamed<'_> {
    // Each word with where it starts.
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut start = None;
    for (i, c) in name.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                words.push((s, &name[s..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        words.push((s, &name[s..]));
    }
    let is_style = |w: &str| STYLE_WORDS.iter().any(|s| w.eq_ignore_ascii_case(s));
    // At least one word stays the family's name.
    let style_count = words.iter().skip(1).rev().take_while(|(_, w)| is_style(w)).count();
    let first_style = words.len() - style_count;
    let slanted =
        words[first_style..].iter().any(|(_, w)| SLANTED_WORDS.iter().any(|s| w.eq_ignore_ascii_case(s)));
    let bases = words[first_style..].iter().map(|(start, _)| name[..*start].trim_end()).collect();
    StyleNamed { bases, slanted }
}

/// The families to list, in the order given: a style-named family goes when
/// its family is listed too, and a slanted one always goes.
pub fn fold_families(families: Vec<String>) -> Vec<String> {
    let listed: HashSet<&str> = families.iter().map(String::as_str).collect();
    let keep: Vec<bool> = families
        .iter()
        .map(|name| {
            let named = style_named(name);
            !named.slanted && !named.bases.iter().any(|base| listed.contains(base))
        })
        .collect();
    families.into_iter().zip(keep).filter_map(|(name, keep)| keep.then_some(name)).collect()
}

/// The family a saved font choice belongs to: a style-named family picked
/// before the list folded them ("Google Sans Flex Black") is its family when
/// that's installed. `installed` says whether a family is.
pub fn family_of(saved: &str, installed: impl Fn(&str) -> bool) -> String {
    if saved.is_empty() || saved == "system" {
        return saved.to_owned();
    }
    style_named(saved).bases.into_iter().find(|base| installed(base)).unwrap_or(saved).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_family_lists_once_without_its_style_named_faces() {
        let raw = names(&[
            "Arial",
            "Arial Black",
            "Google Sans Flex",
            "Google Sans Flex Black",
            "Google Sans Flex Black Italic",
            "Google Sans Flex ExtraBold",
            "Google Sans Flex ExtraLight Italic",
            "Google Sans Flex Medium",
            "Google Sans Flex Semi Bold",
            "Segoe UI",
            "Segoe UI Semibold",
            "Segoe UI Variable Text",
            "Segoe UI Variable Text Light",
        ]);
        assert_eq!(
            fold_families(raw),
            names(&["Arial", "Google Sans Flex", "Segoe UI", "Segoe UI Variable Text"])
        );
    }

    #[test]
    fn a_style_named_family_stays_when_its_family_isnt_installed() {
        let raw = names(&["Franklin Gothic Book", "Franklin Gothic Medium", "Bahnschrift Light"]);
        assert_eq!(fold_families(raw.clone()), raw);
    }

    #[test]
    fn slanted_faces_never_list() {
        let raw = names(&[
            "Calibri",
            "Calibri Light Italic",
            "Lonely Oblique",
            "Mystery Italic Black",
            "Noto Sans",
        ]);
        assert_eq!(fold_families(raw), names(&["Calibri", "Noto Sans"]));
    }

    #[test]
    fn a_family_named_only_in_style_words_or_starting_with_one_stays() {
        // Only trailing words are style words, and one word is always the name.
        let raw = names(&["Black", "Bold Sans", "Light", "Medium Rare", "Times New Roman"]);
        assert_eq!(fold_families(raw.clone()), raw);
    }

    #[test]
    fn style_words_match_in_any_case_and_with_odd_spacing() {
        let raw = names(&["Inter", "Inter  BOLD", "inter thin"]);
        // "inter thin" isn't Inter's: family names are matched exactly.
        assert_eq!(fold_families(raw), names(&["Inter", "inter thin"]));
    }

    #[test]
    fn a_saved_style_named_family_is_its_family_when_installed() {
        let installed =
            |name: &str| ["Google Sans Flex", "Google Sans Flex Black", "Segoe UI"].contains(&name);
        assert_eq!(family_of("Google Sans Flex Black", installed), "Google Sans Flex");
        assert_eq!(family_of("Google Sans Flex Black Italic", installed), "Google Sans Flex");
        assert_eq!(family_of("Segoe UI Semibold", installed), "Segoe UI");
        assert_eq!(family_of("Google Sans Flex", installed), "Google Sans Flex");
    }

    #[test]
    fn other_saved_choices_are_kept() {
        let installed = |name: &str| name == "Segoe UI";
        assert_eq!(family_of("", installed), "", "the theme's font");
        assert_eq!(family_of("system", installed), "system");
        assert_eq!(
            family_of("Franklin Gothic Medium", installed),
            "Franklin Gothic Medium",
            "no Franklin Gothic"
        );
        assert_eq!(
            family_of("Gone Font Bold", installed),
            "Gone Font Bold",
            "not installed: the theme's font shows"
        );
        assert_eq!(family_of("Times New Roman", installed), "Times New Roman");
    }
}
