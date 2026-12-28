// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use nectarlink_desktop_logic::settings_search::{self, Query, Row};

/// Above every other item (the highest otherwise is 100).
pub(super) const CLIPBOARD_BOOST: i64 = 150;

/// A candidate's words as a search compares them ([`fold`]): made once when the
/// palette opens, not again for each letter typed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Folded {
    title: String,
    subtitle: String,
    keywords: String,
    category: String,
    /// A setting is found the way Settings' own search finds it.
    setting: Option<settings_search::Folded>,
}

pub(crate) fn fold_all(candidates: &[PaletteCandidate]) -> Vec<Folded> {
    candidates
        .iter()
        .map(|c| Folded {
            title: fold(&c.title),
            subtitle: fold(&c.subtitle),
            keywords: fold(&c.keywords),
            category: fold(&c.category),
            setting: c.id.starts_with(SETTING_PREFIX).then(|| fold_setting(c)),
        })
        .collect()
}

fn fold_setting(c: &PaletteCandidate) -> settings_search::Folded {
    let is_section = c.base_boost == SECTION_BOOST;
    settings_search::Folded::new(&Row {
        title: &c.title,
        words: &c.keywords,
        choices: "",
        description: if is_section { &c.subtitle } else { "" },
        place: if is_section { "" } else { &c.subtitle },
        is_section,
    })
}

/// [`rank_folded`] for candidates that weren't kept folded.
#[cfg(test)]
pub(crate) fn filter_and_rank(candidates: &[PaletteCandidate], query: &str) -> Vec<PaletteCandidate> {
    rank_folded(candidates, &fold_all(candidates), query)
}

/// Filters and ranks `candidates` (`folded`: the same ones, by [`fold_all`])
/// against `query` using fast fuzzy matching, synthesizing direct `"Text
/// <query>"` / `"Call <query>"` actions when the user types an explicit prefix
/// like `text ...` or `call ...`. Only the ones shown are copied.
pub(crate) fn rank_folded(
    candidates: &[PaletteCandidate],
    folded: &[Folded],
    query: &str,
) -> Vec<PaletteCandidate> {
    let trimmed = query.trim();
    let all = trimmed.is_empty();
    let folded_query = fold(trimmed);
    let mut scored: Vec<(i64, &PaletteCandidate)> = candidates
        .iter()
        .zip(folded)
        .filter(|(_, f)| f.setting.is_none())
        .filter_map(|(c, f)| {
            let score = if all { 0 } else { score_candidate(c, f, &folded_query)? };
            Some((score + c.base_boost, c))
        })
        .collect();

    let settings: Vec<(&PaletteCandidate, &settings_search::Folded)> =
        candidates.iter().zip(folded).filter_map(|(c, f)| Some((c, f.setting.as_ref()?))).collect();
    scored.extend(
        settings_search::rank(settings.iter().map(|(_, f)| *f), &Query::new(trimmed))
            .into_iter()
            // Half: what the palette does and the pages come before a setting that fits as well.
            .map(|(i, score)| (score / 2 + settings[i].0.base_boost, settings[i].0)),
    );

    // Synthesize ad-hoc "Text <target>" or "Call <target>" if the user typed a direct prefix
    let direct = if all { None } else { synthesize_direct_command(candidates, trimmed) };
    if let Some(direct) = &direct {
        let title = fold(&direct.title);
        let already_exact = scored.iter().any(|(_, c)| fold(&c.title) == title);
        if !already_exact {
            scored.push((1_800, direct));
        }
    }

    scored.sort_by(|(sa, ca), (sb, cb)| sb.cmp(sa).then_with(|| ca.title.cmp(&cb.title)));
    scored.into_iter().take(MAX_RESULTS).map(|(_, c)| c.clone()).collect()
}

fn synthesize_direct_command(candidates: &[PaletteCandidate], query: &str) -> Option<PaletteCandidate> {
    // ASCII only: the prefix is cut off `query` by its length.
    let lower = query.to_ascii_lowercase();
    let dev_id = candidates.iter().find_map(|c| {
        c.id.strip_prefix("action:send_clipboard:")
            .or_else(|| c.id.strip_prefix("action:ring:"))
            .map(str::to_owned)
    })?;

    for prefix in ["text ", "message ", "sms "] {
        if lower.starts_with(prefix) {
            let target = query[prefix.len()..].trim();
            if !target.is_empty() {
                return Some(PaletteCandidate {
                    id: format!("text_contact:{dev_id}:{target}\t{target}"),
                    title: tr!("CommandPalette", "Text %1", target),
                    subtitle: tr!("CommandPalette", "Start a new message conversation"),
                    category: tr!("CommandPalette", "Messages"),
                    icon: "messages".into(),
                    badge: tr!("CommandPalette", "New"),
                    shortcut: String::new(),
                    keywords: String::new(),
                    base_boost: 100,
                });
            }
        }
    }

    for prefix in ["call ", "dial "] {
        if lower.starts_with(prefix) {
            let target = query[prefix.len()..].trim();
            if !target.is_empty() {
                return Some(PaletteCandidate {
                    id: format!("call_contact:{dev_id}:{target}"),
                    title: tr!("CommandPalette", "Call %1", target),
                    subtitle: tr!("CommandPalette", "Place a phone call or open in dialer"),
                    category: tr!("CommandPalette", "Calls"),
                    icon: "call".into(),
                    badge: tr!("CommandPalette", "Dial"),
                    shortcut: String::new(),
                    keywords: String::new(),
                    base_boost: 100,
                });
            }
        }
    }

    None
}

/// How well `c` (`folded`: its words) fits the folded query `q_lower`.
fn score_candidate(c: &PaletteCandidate, folded: &Folded, q_lower: &str) -> Option<i64> {
    let Folded { title: title_lower, subtitle: sub_lower, keywords: kw_lower, category: cat_lower, .. } =
        folded;

    // Multi-token queries: every whitespace-separated token must match somewhere
    // in title, subtitle, keywords, or category, and each token's best score sums.
    let tokens: Vec<&str> = q_lower.split_whitespace().filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return Some(0);
    }

    let mut total: i64 = 0;

    // Bonus for full-query match on title
    if title_lower == q_lower {
        total += 2_000;
    } else if title_lower.starts_with(q_lower) {
        total += 1_200;
    } else if let Some(pos) = title_lower.find(q_lower) {
        total += 850 - (pos as i64 * 4).min(200);
    } else if let Some(fscore) = fuzzy_subsequence_score(title_lower, q_lower) {
        total += fscore;
    }

    for tok in &tokens {
        let mut best_tok: Option<i64> = None;
        if let Some(s) = token_score(title_lower, tok, 500) {
            best_tok = Some(best_tok.map_or(s, |b| b.max(s)));
        }
        if let Some(s) = token_score(kw_lower, tok, 300) {
            best_tok = Some(best_tok.map_or(s, |b| b.max(s)));
        }
        if let Some(s) = token_score(sub_lower, tok, 240) {
            best_tok = Some(best_tok.map_or(s, |b| b.max(s)));
        }
        if let Some(s) = token_score(cat_lower, tok, 180) {
            best_tok = Some(best_tok.map_or(s, |b| b.max(s)));
        }
        // Chinese names in a title (a contact, a conversation, an app, or any
        // command in a Chinese UI) also match their pinyin: `wx` finds
        // "Mirror 微信" (search.rs). Scored like a word in the title that
        // starts with it, a little more when it spells through to the end.
        if best_tok.is_none_or(|b| b < PINYIN_TOKEN_SCORE + 20) {
            let pinyin = match pinyin_finds(tok, &c.title) {
                Some(PinyinMatch::ToTheEnd) => Some(PINYIN_TOKEN_SCORE + 20),
                Some(PinyinMatch::Part) => Some(PINYIN_TOKEN_SCORE),
                None => None,
            };
            best_tok = best_tok.max(pinyin);
        }
        total += best_tok?;
    }

    Some(total)
}

/// A query word that's the pinyin of a name in the title: about what a
/// title word starting with it scores (`token_score` at weight 500).
const PINYIN_TOKEN_SCORE: i64 = 600;

fn token_score(haystack: &str, needle: &str, weight: i64) -> Option<i64> {
    if haystack == needle {
        return Some(weight + 250);
    }
    if haystack.starts_with(needle) {
        return Some(weight + 180);
    }
    // Word-boundary prefix match inside haystack
    for (idx, word) in haystack.split(|c: char| !c.is_alphanumeric()).enumerate() {
        if word == needle {
            return Some(weight + 150 - (idx as i64 * 8).min(80));
        }
        if word.starts_with(needle) {
            return Some(weight + 110 - (idx as i64 * 8).min(80));
        }
    }
    if let Some(pos) = haystack.find(needle) {
        return Some(weight + 40 - (pos as i64 * 2).min(60));
    }
    fuzzy_subsequence_score(haystack, needle).map(|s| (s * weight) / 400)
}

/// Scores a fuzzy subsequence match of `needle` inside `haystack` (both lowercase),
/// rewarding consecutive character runs and word-boundary alignments.
pub(crate) fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<i64> {
    let n_chars: Vec<char> = needle.chars().filter(|c| !c.is_whitespace()).collect();
    if n_chars.is_empty() {
        return Some(0);
    }
    let h_chars: Vec<char> = haystack.chars().collect();
    if n_chars.len() > h_chars.len() {
        return None;
    }

    let mut score: i64 = 0;
    let mut n_idx = 0;
    let mut prev_match_idx: Option<usize> = None;
    let mut first_match_idx: Option<usize> = None;

    for (h_idx, &hc) in h_chars.iter().enumerate() {
        if hc == n_chars[n_idx] {
            if first_match_idx.is_none() {
                first_match_idx = Some(h_idx);
            }
            let at_boundary = h_idx == 0 || !h_chars[h_idx - 1].is_alphanumeric();
            if at_boundary {
                score += 35;
            }
            if let Some(prev) = prev_match_idx {
                if h_idx == prev + 1 {
                    score += 45;
                } else {
                    let gap = (h_idx - prev - 1) as i64;
                    score -= (gap * 4).min(32);
                }
            } else {
                score += 25;
            }
            prev_match_idx = Some(h_idx);
            n_idx += 1;
            if n_idx == n_chars.len() {
                break;
            }
        }
    }

    if n_idx < n_chars.len() {
        return None;
    }

    let span = prev_match_idx.unwrap_or(0).saturating_sub(first_match_idx.unwrap_or(0)) + 1;
    let compactness_bonus = ((n_chars.len() * 20) / span.max(1)) as i64;
    let final_score = score + compactness_bonus;
    (final_score > 20).then_some(final_score)
}
