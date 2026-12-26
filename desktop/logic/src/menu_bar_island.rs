// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Nectar Island in the macOS menu bar: what NectarLink's menu bar item shows
//! while something is live, and where the Island's card opens under it. Kept
//! apart from AppKit so the rules are tested on every system; `mac/tray.rs`
//! and `mac_status_item.mm` put the result on screen.
//!
//! Like the Mac's own Live Activities: a glyph and a few characters, never a
//! scrolling title. A call shows its time, with the caller's name only when it
//! fits; a transfer its percentage; media a small badge with no title.

/// The widest the item gets while something is live, in points. A glyph and a
/// call's time fit with room to spare; a name only when it's short. The item
/// is first to go behind the notch on a crowded menu bar, so it stays small.
pub const LIVE_WIDTH_CAP: f64 = 110.0;

/// Between the menu bar and the card under it, in points.
pub const PANEL_GAP: i32 = 2;

/// The most of a caller's name the item is given; it fits far fewer.
const MAX_NAME_CHARS: usize = 40;

/// The glyph beside the text. The numbers are what `mac_status_item.mm` takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Glyph {
    /// NectarLink's own icon: nothing is live.
    App = 0,
    Call = 1,
    Transfer = 2,
    /// A transfer that just finished.
    Done = 3,
    /// A transfer that just failed.
    Failed = 4,
    Media = 5,
}

/// What's live, as the Island sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Live {
    Idle,
    Ringing {
        caller: String,
    },
    /// `seconds` since it was answered, when the phone said.
    Call {
        caller: String,
        seconds: Option<u64>,
    },
    Transfer {
        percent: u8,
    },
    /// The last transfer just ended.
    Done {
        failed: bool,
    },
    Media,
}

impl Live {
    /// From what the Island passes: `kind` is `ringing`, `call`, `transfer`,
    /// `done` or `media`, anything else for nothing live; `seconds` is below
    /// zero while a call's time isn't known.
    pub fn from_parts(kind: &str, caller: &str, seconds: i32, percent: i32, failed: bool) -> Live {
        let caller = caller.trim().to_owned();
        match kind {
            "ringing" => Live::Ringing { caller },
            "call" => Live::Call { caller, seconds: u64::try_from(seconds).ok() },
            "transfer" => Live::Transfer { percent: u8::try_from(percent.clamp(0, 100)).unwrap_or(0) },
            "done" => Live::Done { failed },
            "media" => Live::Media,
            _ => Live::Idle,
        }
    }
}

/// What the item shows: a glyph, the text with the caller's name, and the text
/// to use when that's wider than [`LIVE_WIDTH_CAP`]. Both empty: the glyph alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub glyph: Glyph,
    pub full: String,
    pub short: String,
}

impl Look {
    /// The glyph alone.
    fn bare(glyph: Glyph) -> Look {
        Look { glyph, full: String::new(), short: String::new() }
    }
}

/// A call's time as the Island shows it: `0:07`, `12:34`, `1:02:03`.
pub fn call_clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// At most [`MAX_NAME_CHARS`] of a name, with an ellipsis when cut.
fn short_name(name: &str) -> String {
    if name.chars().count() <= MAX_NAME_CHARS {
        return name.to_owned();
    }
    let mut cut: String = name.chars().take(MAX_NAME_CHARS - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// What the item shows for `live`.
pub fn look(live: &Live) -> Look {
    match live {
        Live::Idle => Look::bare(Glyph::App),
        // No time yet: the name, which the item cuts short when it must.
        Live::Ringing { caller } => {
            let name = short_name(caller);
            Look { glyph: Glyph::Call, full: name.clone(), short: name }
        }
        Live::Call { caller, seconds: Some(seconds) } => {
            let clock = call_clock(*seconds);
            let full =
                if caller.is_empty() { clock.clone() } else { format!("{} · {clock}", short_name(caller)) };
            Look { glyph: Glyph::Call, full, short: clock }
        }
        Live::Call { caller, seconds: None } => {
            Look { glyph: Glyph::Call, full: short_name(caller), short: String::new() }
        }
        Live::Transfer { percent } => {
            let text = format!("{percent}%");
            Look { glyph: Glyph::Transfer, full: text.clone(), short: text }
        }
        Live::Done { failed: false } => Look::bare(Glyph::Done),
        Live::Done { failed: true } => Look::bare(Glyph::Failed),
        Live::Media => Look::bare(Glyph::Media),
    }
}

/// How the Island shows on a Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Off,
    /// On NectarLink's menu bar item, with its card under it.
    MenuBar,
    /// The floating pill below the menu bar.
    Floating,
}

impl Style {
    /// From the settings: the floating pill while that's on, else the menu
    /// bar while that is.
    pub fn from_settings(floating: bool, menu_bar: bool) -> Style {
        match (floating, menu_bar) {
            (true, _) => Style::Floating,
            (false, true) => Style::MenuBar,
            (false, false) => Style::Off,
        }
    }
}

/// Whether the Island shows a call where it can be seen, so the call's
/// notification is left out (one surface per call): the Island on with its
/// Calls, and NectarLink's menu bar item in sight. Otherwise (a full-screen
/// app, the menu bar set to hide, the item hidden or behind the camera
/// housing) the card can't open under the item and the pill isn't over
/// full-screen apps, so the notification rings.
pub fn island_shows_call(style: Style, calls: bool, item_in_sight: bool) -> bool {
    style != Style::Off && calls && item_in_sight
}

/// Where a card `width` wide opens under the menu bar item: centred under
/// `anchor` (the item), kept on its screen (`monitor`), just below the menu
/// bar (`work`'s top). All `(x, y, width, height)` in the same units.
pub fn panel_position(
    anchor: (i32, i32, i32, i32),
    monitor: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
    width: i32,
    gap: i32,
) -> (i32, i32) {
    let (ax, _, aw, _) = anchor;
    let (mx, _, mw, _) = monitor;
    let lo = mx + gap;
    let hi = mx + mw - width - gap;
    let centred = ax + aw / 2 - width / 2;
    let x = if lo <= hi { centred.clamp(lo, hi) } else { lo };
    (x, work.1 + gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_clock_reads_like_the_island() {
        assert_eq!(call_clock(0), "0:00");
        assert_eq!(call_clock(7), "0:07");
        assert_eq!(call_clock(754), "12:34");
        assert_eq!(call_clock(3599), "59:59");
        assert_eq!(call_clock(3600), "1:00:00");
        assert_eq!(call_clock(3723), "1:02:03");
    }

    #[test]
    fn nothing_live_is_the_app_icon_alone() {
        assert_eq!(look(&Live::Idle), Look { glyph: Glyph::App, full: String::new(), short: String::new() });
        assert_eq!(Live::from_parts("waiting", "", -1, 0, false), Live::Idle);
        assert_eq!(Live::from_parts("", "Ana", 5, 50, false), Live::Idle);
    }

    #[test]
    fn a_call_shows_its_time_and_the_name_only_as_the_wider_choice() {
        let live = Live::from_parts("call", " Ana ", 65, 0, false);
        assert_eq!(live, Live::Call { caller: "Ana".into(), seconds: Some(65) });
        assert_eq!(look(&live), Look { glyph: Glyph::Call, full: "Ana · 1:05".into(), short: "1:05".into() });
    }

    #[test]
    fn a_call_without_a_name_shows_its_time() {
        let live = Live::from_parts("call", "", 9, 0, false);
        assert_eq!(look(&live), Look { glyph: Glyph::Call, full: "0:09".into(), short: "0:09".into() });
    }

    #[test]
    fn a_call_whose_time_isnt_known_shows_the_name_or_the_glyph() {
        let live = Live::from_parts("call", "Ana", -1, 0, false);
        assert_eq!(live, Live::Call { caller: "Ana".into(), seconds: None });
        assert_eq!(look(&live), Look { glyph: Glyph::Call, full: "Ana".into(), short: String::new() });
        let nameless = Live::from_parts("call", "", -1, 0, false);
        assert_eq!(look(&nameless), Look::bare(Glyph::Call));
    }

    #[test]
    fn a_ringing_call_shows_who_calls() {
        let live = Live::from_parts("ringing", "Ana", -1, 0, false);
        assert_eq!(look(&live), Look { glyph: Glyph::Call, full: "Ana".into(), short: "Ana".into() });
        assert_eq!(look(&Live::from_parts("ringing", "  ", -1, 0, false)), Look::bare(Glyph::Call));
    }

    #[test]
    fn a_long_name_is_cut_before_it_reaches_the_menu_bar() {
        let name = "Bartholomew Montgomery-Fitzwilliam the Third of Somewhere";
        let shown = look(&Live::from_parts("ringing", name, -1, 0, false)).full;
        assert!(shown.chars().count() <= MAX_NAME_CHARS);
        assert!(shown.ends_with('…'));
        assert!(name.starts_with(shown.trim_end_matches('…')));
        // Never a space before the ellipsis.
        let spaced = format!("{}  {}", "a".repeat(MAX_NAME_CHARS - 3), "tail end");
        assert!(!short_name(&spaced).contains(" …"));
    }

    #[test]
    fn a_transfer_shows_its_percentage_kept_between_0_and_100() {
        assert_eq!(
            look(&Live::from_parts("transfer", "", -1, 42, false)),
            Look { glyph: Glyph::Transfer, full: "42%".into(), short: "42%".into() }
        );
        assert_eq!(Live::from_parts("transfer", "", -1, 140, false), Live::Transfer { percent: 100 });
        assert_eq!(Live::from_parts("transfer", "", -1, -3, false), Live::Transfer { percent: 0 });
    }

    #[test]
    fn a_finished_transfer_shows_how_it_ended_without_words() {
        assert_eq!(look(&Live::from_parts("done", "", -1, 100, false)), Look::bare(Glyph::Done));
        assert_eq!(look(&Live::from_parts("done", "", -1, 30, true)), Look::bare(Glyph::Failed));
    }

    #[test]
    fn media_is_a_small_badge_with_no_title() {
        assert_eq!(look(&Live::from_parts("media", "", -1, 0, false)), Look::bare(Glyph::Media));
    }

    #[test]
    fn glyph_numbers_match_the_native_side() {
        let numbers = [Glyph::App, Glyph::Call, Glyph::Transfer, Glyph::Done, Glyph::Failed, Glyph::Media]
            .map(|g| g as i32);
        assert_eq!(numbers, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_cap_fits_a_glyph_and_an_hour_long_call() {
        // About 7 points a digit in the menu bar's font, 16 for the glyph and 10 of margins.
        let widest_clock = call_clock(36_000).chars().count() as f64;
        assert!(16.0 + 10.0 + widest_clock * 7.0 <= LIVE_WIDTH_CAP);
    }

    #[test]
    fn the_floating_pill_wins_over_the_menu_bar() {
        assert_eq!(Style::from_settings(true, true), Style::Floating);
        assert_eq!(Style::from_settings(true, false), Style::Floating);
        assert_eq!(Style::from_settings(false, true), Style::MenuBar);
        assert_eq!(Style::from_settings(false, false), Style::Off);
    }

    #[test]
    fn a_call_the_island_shows_in_sight_gets_no_notification() {
        assert!(island_shows_call(Style::MenuBar, true, true));
        assert!(island_shows_call(Style::Floating, true, true));
    }

    #[test]
    fn a_call_rings_as_a_notification_when_the_island_cant_show_it() {
        assert!(!island_shows_call(Style::Off, true, true), "the Island is off");
        assert!(!island_shows_call(Style::MenuBar, false, true), "its Calls are off");
        assert!(!island_shows_call(Style::MenuBar, true, false), "the item is out of sight");
        assert!(!island_shows_call(Style::Floating, true, false), "a full-screen app or the menu bar hidden");
    }

    #[test]
    fn the_card_opens_centred_under_the_item_just_below_the_menu_bar() {
        let monitor = (0, 0, 1512, 982);
        let work = (0, 37, 1512, 945);
        let item = (1200, 0, 60, 37);
        assert_eq!(panel_position(item, monitor, work, 400, PANEL_GAP), (1030, 37 + PANEL_GAP));
    }

    #[test]
    fn the_card_stays_on_the_items_screen() {
        let monitor = (0, 0, 1512, 982);
        let work = (0, 24, 1512, 958);
        assert_eq!(panel_position((1480, 0, 30, 24), monitor, work, 400, 2), (1512 - 400 - 2, 26));
        assert_eq!(panel_position((10, 0, 30, 24), monitor, work, 400, 2), (2, 26));
        // A second screen to the left of the main one.
        let left = (-1920, -200, 1920, 1080);
        let left_work = (-1920, -175, 1920, 1055);
        assert_eq!(
            panel_position((-100, -200, 40, 25), left, left_work, 400, 2),
            (-1920 + 1920 - 400 - 2, -173)
        );
    }

    #[test]
    fn a_card_wider_than_the_screen_starts_at_its_left_edge() {
        assert_eq!(panel_position((100, 0, 30, 24), (0, 0, 300, 600), (0, 24, 300, 576), 400, 2), (2, 26));
    }
}
