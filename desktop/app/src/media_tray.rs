// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The media tray icon (#911): an optional second tray icon, beside
//! NectarLink's own, for what's playing on a phone or this PC. Its tooltip
//! says what plays and where, a left-click plays or pauses, a middle-click
//! skips to the next track and a middle double-click goes back one (#1100),
//! and its right-click menu has Previous, Play or Pause, Next and Open Now
//! playing. Each click can be set to something else in Settings, from the
//! main icon's list (#914), which also has Previous, Next and Open the
//! player's app. On Windows, resting the pointer on it opens Now playing
//! beside it in place of the tooltip (#1067), as the main icon's hover can,
//! unless its own hover setting is off (#1241).
//! It goes away when nothing plays, unless the user keeps it.
//!
//! This file works out what the icon shows from the player the tray acts on
//! (`media::current_player`, the same one the main tray icon's middle-click
//! and wheel use). Turning the wheel over it can skip in the track (#1854). The platform icons draw it: `win::media_tray` on Windows
//! and Linux; the menu bar on macOS has none. Their clicks go through a
//! `tray_clicks::Dispatcher` of their own, with the media icon's choices
//! (`tray_clicks::Actions::media`), so a double-click never plays and pauses
//! again at once.

use nectarlink_core::{DeviceId, MediaAction};

use crate::{i18n::tr, settings::TrayClickAction, state::PlayerView};

/// The most of each part the tooltip shows, in characters: Windows cuts a
/// tray tooltip at 127, and the last line, where it plays, must still fit.
const TITLE_CHARS: usize = 36;
const ARTIST_CHARS: usize = 30;
/// The app's name and the phone's name.
const NAME_CHARS: usize = 20;

/// Where the player is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A paired phone, by its name when the app knows it.
    Phone(Option<String>),
    /// This PC.
    Pc,
}

/// The player the media icon shows and acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub device: DeviceId,
    pub player_id: String,
    pub app: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub source: Source,
    pub playing: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
}

impl NowPlaying {
    /// From a player as the hub has it. `phone_name` is the phone's name for
    /// a phone's player (unused for this PC's, `media::LOCAL_DEVICE`).
    pub fn from_view(view: &PlayerView, phone_name: Option<String>) -> Self {
        let player = &view.player;
        let can = |action: &str| player.actions.iter().any(|a| a == action);
        let text =
            |value: Option<&String>| value.map(|t| t.trim()).filter(|t| !t.is_empty()).map(str::to_owned);
        NowPlaying {
            device: view.device,
            player_id: player.id.clone(),
            app: player.app.trim().to_owned(),
            title: text(player.title.as_ref()),
            artist: text(player.artist.as_ref()),
            source: if view.device == crate::media::LOCAL_DEVICE {
                Source::Pc
            } else {
                Source::Phone(phone_name.filter(|n| !n.trim().is_empty()))
            },
            playing: player.playing,
            can_play: can(MediaAction::Play.as_str()),
            can_pause: can(MediaAction::Pause.as_str()),
            can_next: can(MediaAction::Next.as_str()),
            can_previous: can(MediaAction::Previous.as_str()),
        }
    }

    /// Whether Play or Pause, whichever comes next, can be done.
    fn can_play_pause(&self) -> bool {
        if self.playing { self.can_pause } else { self.can_play }
    }
}

/// How the icon looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// Something plays: the Pause sign, what a click does.
    Playing,
    /// It's paused: the Play sign.
    Paused,
    /// Nothing plays and the user keeps the icon: a faint Play sign.
    Idle,
}

/// A menu item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub enabled: bool,
}

/// The right-click menu, in order (a separator before Open Now playing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub previous: Item,
    pub play_pause: Item,
    pub next: Item,
    pub open: Item,
}

/// Everything the platform icon shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    /// Whether the icon is in the tray at all.
    pub visible: bool,
    pub tooltip: String,
    /// Resting the pointer on the icon opens Now playing instead of showing
    /// the tooltip (Windows, #1067): only while there's a player, so with
    /// nothing playing the tooltip says so, and only while the media icon's
    /// hover setting is on (#1241).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub hover: bool,
    pub glyph: Glyph,
    pub menu: Menu,
}

/// What the icon shows for `now` (the player, if any). `keep` keeps it in
/// the tray when nothing plays; `hover` is the media icon's hover setting:
/// resting the pointer on it opens Now playing (#1241).
pub fn view(now: Option<&NowPlaying>, keep: bool, hover: bool) -> View {
    let Some(now) = now else {
        return View {
            visible: keep,
            tooltip: tr!("MediaTray", "Nothing playing"),
            hover: false,
            glyph: Glyph::Idle,
            menu: Menu {
                previous: Item { label: tr!("MediaTray", "Previous"), enabled: false },
                play_pause: Item { label: tr!("MediaTray", "Play"), enabled: false },
                next: Item { label: tr!("MediaTray", "Next"), enabled: false },
                open: open_item(),
            },
        };
    };
    View {
        visible: true,
        tooltip: tooltip(now),
        hover,
        glyph: if now.playing { Glyph::Playing } else { Glyph::Paused },
        menu: Menu {
            previous: Item { label: tr!("MediaTray", "Previous"), enabled: now.can_previous },
            play_pause: Item {
                label: if now.playing { tr!("MediaTray", "Pause") } else { tr!("MediaTray", "Play") },
                enabled: now.can_play_pause(),
            },
            next: Item { label: tr!("MediaTray", "Next"), enabled: now.can_next },
            open: open_item(),
        },
    }
}

fn open_item() -> Item {
    Item { label: tr!("MediaTray", "Open Now playing"), enabled: true }
}

/// The tooltip: the title, the artist, then the app and where it plays,
/// one per line.
fn tooltip(now: &NowPlaying) -> String {
    let app = if now.app.is_empty() { tr!("MediaTray", "A player") } else { clip(&now.app, NAME_CHARS) };
    let mut source = match &now.source {
        Source::Pc => tr!("MediaTray", "%1 on this PC", app),
        Source::Phone(Some(name)) => tr!("MediaTray", "%1 on %2", app, clip(name, NAME_CHARS)),
        Source::Phone(None) => tr!("MediaTray", "%1 on your phone", app),
    };
    if !now.playing {
        source = format!("{source} · {}", tr!("MediaTray", "Paused"));
    }
    let mut lines = Vec::with_capacity(3);
    if let Some(title) = &now.title {
        lines.push(clip(title, TITLE_CHARS));
        if let Some(artist) = now.artist.as_ref().filter(|a| *a != title) {
            lines.push(clip(artist, ARTIST_CHARS));
        }
    }
    lines.push(source);
    lines.join("\n")
}

/// `text` cut to `max` characters, with an ellipsis when it was longer.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

/// What selecting the media icon with the keyboard does when its left-click
/// is set to Nothing (Windows).
#[cfg_attr(not(windows), allow(dead_code))]
pub const KEYBOARD_FALLBACK: TrayClickAction = TrayClickAction::PlayPause;

/// What a click set to `click` asks of `now`'s player, if it's one of the
/// clicks that act on the player (Play or pause, Previous, Next) and the
/// player can do it. The others run as on the main icon, or open the
/// player's app ([`player_app`]).
pub fn click_action(now: Option<&NowPlaying>, click: TrayClickAction) -> Option<MediaAction> {
    let now = now?;
    match click {
        TrayClickAction::PlayPause if now.playing && now.can_pause => Some(MediaAction::Pause),
        TrayClickAction::PlayPause if !now.playing && now.can_play => Some(MediaAction::Play),
        TrayClickAction::Next if now.can_next => Some(MediaAction::Next),
        TrayClickAction::Previous if now.can_previous => Some(MediaAction::Previous),
        _ => None,
    }
}

/// Where Open the player's app goes (#1100).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerApp {
    /// A player on this PC: its app opens or comes to the front.
    Pc { player_id: String, title: String },
    /// A phone's player, nothing to open, or a PC that can't open its
    /// players' apps from here: Now playing opens instead.
    NowPlaying,
}

/// Where Open the player's app goes for `now`. `can_open_app`: this PC can
/// open its players' apps (`media::can_open_app`).
pub fn player_app(now: Option<&NowPlaying>, can_open_app: bool) -> PlayerApp {
    match now {
        Some(now) if now.source == Source::Pc && can_open_app && !now.player_id.trim().is_empty() => {
            PlayerApp::Pc { player_id: now.player_id.clone(), title: now.title.clone().unwrap_or_default() }
        }
        _ => PlayerApp::NowPlaying,
    }
}

/// What a menu item asks of `now`'s player, if it can do it.
pub fn menu_action(now: Option<&NowPlaying>, item: MenuCommand) -> Option<MediaAction> {
    let now = now?;
    match item {
        MenuCommand::Previous if now.can_previous => Some(MediaAction::Previous),
        MenuCommand::PlayPause => click_action(Some(now), TrayClickAction::PlayPause),
        MenuCommand::Next if now.can_next => Some(MediaAction::Next),
        _ => None,
    }
}

/// A media item picked in the right-click menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    Previous,
    PlayPause,
    Next,
}

/// What a wheel sends for one notch. Finer wheels and touchpads send parts of it.
pub const NOTCH: i32 = 120;

/// The whole notches a wheel turned, with `delta` added to what was `left` of
/// the last one. Turning the other way starts over.
pub fn wheel_notches(left: &mut i32, delta: i32) -> i32 {
    if (*left > 0 && delta < 0) || (*left < 0 && delta > 0) {
        *left = 0;
    }
    let turned = left.saturating_add(delta);
    *left = turned % NOTCH;
    turned / NOTCH
}

/// What the user did with the media icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A click, once the icon's `tray_clicks::Dispatcher` decided it runs:
    /// what that click is set to do.
    Click(TrayClickAction),
    Menu(MenuCommand),
    /// The wheel turned over it by this many notches, up when above zero (#1854).
    Wheel(i32),
    /// Open Now playing, from the menu.
    OpenNowPlaying,
    /// The pointer rested on the icon while it opens Now playing on hover
    /// ([`View::hover`]); Windows waits its hover time first, so a pointer
    /// passing by opens nothing.
    #[cfg_attr(not(windows), allow(dead_code))]
    HoverOpen,
    /// The pointer left the icon after a [`Event::HoverOpen`].
    #[cfg_attr(not(windows), allow(dead_code))]
    HoverClose,
}

/// The icon's picture, drawn in code like the app's mark (`mark.rs`), so it's
/// sharp at every tray size. The shapes follow the app's Play and Pause icons
/// (`Icons.play`, `Icons.pause` in `qml/Icons.qml`) on their 24-unit grid.
/// Everything that draws the media icon goes through [`glyph::render`] and
/// [`glyph::svg`], so a new icon set changes only this module.
pub mod glyph {
    use super::Glyph;

    /// A shape on the 24-unit grid: everything within `round` units of it is
    /// inside, which rounds its corners.
    enum Shape {
        Triangle([(f32, f32); 3], f32),
        /// x, y, width, height.
        Rect([f32; 4], f32),
    }

    /// The Play sign: a rounded triangle, nudged left so it looks centred.
    const PLAY: &[Shape] = &[Shape::Triangle([(6.8, 5.6), (17.3, 12.0), (6.8, 18.4)], 1.6)];
    /// The Pause sign: two rounded bars.
    const PAUSE: &[Shape] =
        &[Shape::Rect([6.0, 5.0, 3.0, 14.0], 1.0), Shape::Rect([15.0, 5.0, 3.0, 14.0], 1.0)];
    /// How strong the Idle sign is.
    const IDLE_ALPHA: f32 = 0.5;
    /// Supersampling grid per pixel (SS×SS samples) for smooth edges.
    const SS: usize = 4;

    fn shapes(glyph: Glyph) -> (&'static [Shape], f32) {
        match glyph {
            Glyph::Playing => (PAUSE, 1.0),
            Glyph::Paused => (PLAY, 1.0),
            Glyph::Idle => (PLAY, IDLE_ALPHA),
        }
    }

    /// `glyph` as straight-alpha RGBA in `ink`, row by row, `size`×`size`.
    /// The Windows icon draws it, and the Linux item sends it as its pixels.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    pub fn render(glyph: Glyph, size: usize, ink: [u8; 3]) -> Vec<u8> {
        let (shapes, strength) = shapes(glyph);
        let unit = 24.0 / size as f32;
        let mut out = vec![0u8; size * size * 4];
        for py in 0..size {
            for px in 0..size {
                let mut inside = 0usize;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) * unit;
                        let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) * unit;
                        if shapes.iter().any(|s| s.covers((x, y))) {
                            inside += 1;
                        }
                    }
                }
                if inside == 0 {
                    continue;
                }
                let i = (py * size + px) * 4;
                out[i..i + 3].copy_from_slice(&ink);
                out[i + 3] = ((inside as f32 / (SS * SS) as f32) * strength * 255.0).round() as u8;
            }
        }
        out
    }

    /// `glyph` as a symbolic SVG icon in the panel's text color, which
    /// desktops that recolor tray icons (KDE Plasma) match to their own.
    /// The Linux icon uses it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn svg(glyph: Glyph) -> String {
        let (shapes, strength) = shapes(glyph);
        let mut body = String::new();
        for shape in shapes {
            match shape {
                Shape::Triangle([a, b, c], round) => body.push_str(&format!(
                    "<path d=\"M{} {}L{} {}L{} {}Z\" stroke=\"currentColor\" stroke-width=\"{}\" stroke-linejoin=\"round\"/>",
                    a.0,
                    a.1,
                    b.0,
                    b.1,
                    c.0,
                    c.1,
                    round * 2.0
                )),
                Shape::Rect([x, y, w, h], round) => body.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"/>",
                    x - round,
                    y - round,
                    w + round * 2.0,
                    h + round * 2.0,
                    round
                )),
            }
        }
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"24\" height=\"24\">\
             <style>.ColorScheme-Text{{color:#232629;}}</style>\
             <g class=\"ColorScheme-Text\" fill=\"currentColor\" opacity=\"{strength}\">{body}</g></svg>\n"
        )
    }

    impl Shape {
        fn covers(&self, p: (f32, f32)) -> bool {
            match *self {
                Shape::Triangle([a, b, c], round) => {
                    in_triangle(p, a, b, c)
                        || dist_to_segment(p, a, b) <= round
                        || dist_to_segment(p, b, c) <= round
                        || dist_to_segment(p, c, a) <= round
                }
                Shape::Rect([x, y, w, h], round) => {
                    let dx = (x - p.0).max(p.0 - (x + w)).max(0.0);
                    let dy = (y - p.1).max(p.1 - (y + h)).max(0.0);
                    (dx * dx + dy * dy).sqrt() <= round
                }
            }
        }
    }

    fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
        let side = |u: (f32, f32), v: (f32, f32)| (v.0 - u.0) * (p.1 - u.1) - (v.1 - u.1) * (p.0 - u.0);
        let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
        let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(negative && positive)
    }

    fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let t =
            if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
        let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);
        ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(device: DeviceId, playing: bool, actions: &[&str]) -> PlayerView {
        PlayerView {
            device,
            player: nectarlink_core::MediaPlayer {
                id: "com.spotify.music".into(),
                app: "Spotify".into(),
                title: Some("Clair de lune".into()),
                artist: Some("Debussy".into()),
                album: None,
                playing,
                duration: None,
                position: None,
                actions: actions.iter().map(|a| (*a).to_owned()).collect(),
                art_key: None,
                art: None,
            },
            art: None,
            at: std::time::UNIX_EPOCH,
        }
    }

    const ALL: &[&str] = &["play", "pause", "next", "previous"];

    fn phone() -> DeviceId {
        DeviceId([7; 32])
    }

    #[test]
    fn the_tooltip_says_what_plays_and_where() {
        let now = NowPlaying::from_view(&player(phone(), true, ALL), Some("Pixel 9".into()));
        assert_eq!(view(Some(&now), false, true).tooltip, "Clair de lune\nDebussy\nSpotify on Pixel 9");

        let pc =
            NowPlaying::from_view(&player(crate::media::LOCAL_DEVICE, true, ALL), Some("ignored".into()));
        assert_eq!(pc.source, Source::Pc);
        assert_eq!(view(Some(&pc), false, true).tooltip, "Clair de lune\nDebussy\nSpotify on this PC");

        let unnamed = NowPlaying::from_view(&player(phone(), true, ALL), Some("  ".into()));
        assert_eq!(unnamed.source, Source::Phone(None));
        assert!(view(Some(&unnamed), false, true).tooltip.ends_with("Spotify on your phone"));
    }

    #[test]
    fn a_paused_player_says_so_and_shows_play() {
        let now = NowPlaying::from_view(&player(phone(), false, ALL), Some("Pixel 9".into()));
        let v = view(Some(&now), false, true);
        assert!(v.tooltip.ends_with("Spotify on Pixel 9 · Paused"), "{}", v.tooltip);
        assert_eq!(v.glyph, Glyph::Paused);
        assert_eq!(v.menu.play_pause.label, "Play");
        let playing = NowPlaying { playing: true, ..now };
        let v = view(Some(&playing), false, true);
        assert_eq!(v.glyph, Glyph::Playing);
        assert_eq!(v.menu.play_pause.label, "Pause");
    }

    #[test]
    fn without_a_title_the_tooltip_is_one_line() {
        let mut p = player(phone(), true, ALL);
        p.player.title = Some("   ".into());
        let now = NowPlaying::from_view(&p, Some("Pixel 9".into()));
        assert_eq!(now.title, None);
        assert_eq!(view(Some(&now), false, true).tooltip, "Spotify on Pixel 9");
    }

    #[test]
    fn the_artist_isnt_repeated_and_long_text_is_cut() {
        let mut p = player(phone(), true, ALL);
        p.player.artist = p.player.title.clone();
        let now = NowPlaying::from_view(&p, Some("Pixel 9".into()));
        assert_eq!(view(Some(&now), false, true).tooltip, "Clair de lune\nSpotify on Pixel 9");

        let long = "A".repeat(200);
        p.player.title = Some(long.clone());
        p.player.artist = Some("B".repeat(200));
        let now = NowPlaying::from_view(&p, Some(long));
        let tip = view(Some(&now), false, true).tooltip;
        // Windows shows 127 characters of a tray tooltip; the last line must survive.
        assert!(tip.chars().count() <= 127, "{} chars", tip.chars().count());
        assert!(tip.ends_with("…"), "{tip}");
        assert_eq!(tip.lines().count(), 3);
        // Paused too.
        let paused = NowPlaying { playing: false, ..now };
        let tip = view(Some(&paused), false, true).tooltip;
        assert!(tip.chars().count() <= 127, "{} chars", tip.chars().count());
        assert!(tip.ends_with("Paused"), "{tip}");
    }

    #[test]
    fn the_menu_offers_only_what_the_player_can_do() {
        let now = NowPlaying::from_view(&player(phone(), true, &["pause", "next"]), None);
        let m = view(Some(&now), false, true).menu;
        assert!(!m.previous.enabled);
        assert!(m.play_pause.enabled);
        assert!(m.next.enabled);
        assert!(m.open.enabled);
        assert_eq!(m.open.label, "Open Now playing");

        // Paused, and it can't play: Play is greyed.
        let stuck = NowPlaying::from_view(&player(phone(), false, &["pause"]), None);
        assert!(!view(Some(&stuck), false, true).menu.play_pause.enabled);
    }

    #[test]
    fn nothing_playing_hides_the_icon_unless_kept() {
        let hidden = view(None, false, true);
        assert!(!hidden.visible);
        let kept = view(None, true, true);
        assert!(kept.visible);
        assert_eq!(kept.tooltip, "Nothing playing");
        assert_eq!(kept.glyph, Glyph::Idle);
        assert!(!kept.menu.previous.enabled && !kept.menu.play_pause.enabled && !kept.menu.next.enabled);
        assert!(kept.menu.open.enabled, "Now playing opens even with nothing in it");

        let now = NowPlaying::from_view(&player(phone(), false, ALL), None);
        assert!(view(Some(&now), false, true).visible, "a paused player still shows");
    }

    #[test]
    fn hovering_opens_now_playing_only_with_a_player() {
        // Something to show: the pointer on the icon opens Now playing.
        let playing = NowPlaying::from_view(&player(phone(), true, ALL), Some("Pixel 9".into()));
        assert!(view(Some(&playing), false, true).hover);
        let paused = NowPlaying { playing: false, ..playing };
        assert!(view(Some(&paused), true, true).hover, "a paused player opens it too");
        // Nothing playing, the icon kept: the tooltip says so instead.
        let idle = view(None, true, true);
        assert!(!idle.hover);
        assert_eq!(idle.tooltip, "Nothing playing");
    }

    #[test]
    fn hover_set_to_off_keeps_the_tooltip() {
        // #1241: with the media icon's hover off, resting the pointer shows
        // the tooltip, and the icon is otherwise the same.
        let playing = NowPlaying::from_view(&player(phone(), true, ALL), Some("Pixel 9".into()));
        let on = view(Some(&playing), false, true);
        let off = view(Some(&playing), false, false);
        assert!(on.hover);
        assert!(!off.hover);
        assert_eq!(off, View { hover: false, ..on });
        let paused = NowPlaying { playing: false, ..playing };
        assert!(!view(Some(&paused), true, false).hover);
        assert!(!view(None, true, false).hover, "nothing playing never opens it");
    }

    #[test]
    fn clicks_play_pause_and_skip() {
        let playing = NowPlaying::from_view(&player(phone(), true, ALL), None);
        assert_eq!(click_action(Some(&playing), TrayClickAction::PlayPause), Some(MediaAction::Pause));
        assert_eq!(click_action(Some(&playing), TrayClickAction::Next), Some(MediaAction::Next));
        assert_eq!(click_action(Some(&playing), TrayClickAction::Previous), Some(MediaAction::Previous));
        let paused = NowPlaying { playing: false, ..playing.clone() };
        assert_eq!(click_action(Some(&paused), TrayClickAction::PlayPause), Some(MediaAction::Play));
        assert_eq!(click_action(None, TrayClickAction::PlayPause), None);
        // The rest don't act on the player.
        for other in [
            TrayClickAction::Open,
            TrayClickAction::Flyout,
            TrayClickAction::PlayerApp,
            TrayClickAction::None,
        ] {
            assert_eq!(click_action(Some(&playing), other), None, "{other:?}");
        }

        let bare = NowPlaying::from_view(&player(phone(), true, &[]), None);
        assert_eq!(click_action(Some(&bare), TrayClickAction::PlayPause), None);
        assert_eq!(click_action(Some(&bare), TrayClickAction::Next), None);
        assert_eq!(click_action(Some(&bare), TrayClickAction::Previous), None);

        assert_eq!(menu_action(Some(&playing), MenuCommand::Previous), Some(MediaAction::Previous));
        assert_eq!(menu_action(Some(&playing), MenuCommand::PlayPause), Some(MediaAction::Pause));
        assert_eq!(menu_action(Some(&paused), MenuCommand::PlayPause), Some(MediaAction::Play));
        assert_eq!(menu_action(Some(&playing), MenuCommand::Next), Some(MediaAction::Next));
        assert_eq!(menu_action(Some(&bare), MenuCommand::Previous), None);
        assert_eq!(menu_action(None, MenuCommand::Next), None);
    }

    #[test]
    fn open_the_players_app_opens_a_pc_player_and_now_playing_for_a_phone() {
        let pc = NowPlaying::from_view(&player(crate::media::LOCAL_DEVICE, true, ALL), None);
        assert_eq!(
            player_app(Some(&pc), true),
            PlayerApp::Pc { player_id: "com.spotify.music".into(), title: "Clair de lune".into() }
        );
        // Where this PC can't open its players' apps (Linux, macOS): Now playing.
        assert_eq!(player_app(Some(&pc), false), PlayerApp::NowPlaying);
        let untitled = NowPlaying { title: None, ..pc.clone() };
        assert_eq!(
            player_app(Some(&untitled), true),
            PlayerApp::Pc { player_id: "com.spotify.music".into(), title: String::new() }
        );
        let unnamed = NowPlaying { player_id: " ".into(), ..pc };
        assert_eq!(player_app(Some(&unnamed), true), PlayerApp::NowPlaying);
        // A phone's player: Now playing, which has its controls.
        let phone_player = NowPlaying::from_view(&player(phone(), true, ALL), Some("Pixel 9".into()));
        assert_eq!(player_app(Some(&phone_player), true), PlayerApp::NowPlaying);
        assert_eq!(player_app(None, true), PlayerApp::NowPlaying);
    }

    #[test]
    fn a_wheel_counts_in_whole_notches() {
        let mut left = 0;
        assert_eq!(wheel_notches(&mut left, 120), 1);
        assert_eq!(wheel_notches(&mut left, -240), -2);
        // A fine wheel: four parts are one notch.
        assert_eq!([30, 30, 30, 30].map(|d| wheel_notches(&mut left, d)), [0, 0, 0, 1]);
        // Turned back halfway, what was left of the other way is gone.
        assert_eq!(wheel_notches(&mut left, 100), 0);
        assert_eq!(wheel_notches(&mut left, -100), 0);
        assert_eq!(wheel_notches(&mut left, -20), -1);
        assert_eq!(left, 0);
    }

    /// The media icon's clicks as a new install has them.
    fn default_clicks() -> crate::tray_clicks::Actions {
        use crate::tray_clicks::{Actions, Pair};
        let s = crate::settings::Settings::default();
        let action = |key: &str| TrayClickAction::parse(key).unwrap();
        Actions {
            left: Pair {
                single: action(&s.media_tray_left_click),
                double: action(&s.media_tray_double_click),
            },
            middle: Pair {
                single: action(&s.media_tray_middle_click),
                double: action(&s.media_tray_middle_double_click),
            },
        }
    }

    #[test]
    fn by_default_a_click_plays_or_pauses_once_and_never_waits() {
        use std::time::{Duration, Instant};

        use crate::tray_clicks::{Click, Dispatcher, Outcome};

        let clicks = default_clicks();
        let t = Duration::from_millis(500);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut d = Dispatcher::default();
        // Windows: a click, the double-click, then the second press as a click.
        assert_eq!(
            d.click(Click::Left, clicks, t, t0),
            Outcome { run: vec![TrayClickAction::PlayPause], wait: None }
        );
        assert_eq!(d.click(Click::Double, clicks, t, at(200)), Outcome::default());
        assert_eq!(d.click(Click::Left, clicks, t, at(260)), Outcome::default());
        // A panel that never reports double-clicks: two quick clicks are one.
        assert_eq!(d.click(Click::Left, clicks, t, at(2000)).run, [TrayClickAction::PlayPause]);
        assert_eq!(d.click(Click::Left, clicks, t, at(2200)), Outcome::default());
        // Enter reported twice for one press plays or pauses once.
        let key = clicks.keyboard_or(KEYBOARD_FALLBACK);
        assert_eq!(d.key(key, t, at(8000)).run, [TrayClickAction::PlayPause]);
        assert_eq!(d.key(key, t, at(8050)), Outcome::default());
        assert_eq!(d.wait(t, at(8050)), None, "no left-click is left waiting");
    }

    #[test]
    fn by_default_a_middle_double_click_goes_back_a_track() {
        use std::time::{Duration, Instant};

        use crate::tray_clicks::{Click, Dispatcher, Outcome};

        let clicks = default_clicks();
        let t = Duration::from_millis(500);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut d = Dispatcher::default();
        // One middle-click waits to see if a second follows, then skips ahead.
        assert_eq!(d.click(Click::Middle, clicks, t, t0), Outcome { run: vec![], wait: Some(t) });
        assert_eq!(d.timer(clicks, t, at(500)).run, [TrayClickAction::Next]);
        // Windows: the middle double-click goes back, and the late report of
        // its second press does nothing more.
        assert!(d.click(Click::Middle, clicks, t, at(2000)).run.is_empty());
        assert_eq!(d.click(Click::MiddleDouble, clicks, t, at(2200)).run, [TrayClickAction::Previous]);
        assert_eq!(d.click(Click::Middle, clicks, t, at(2250)), Outcome::default());
        assert_eq!(d.wait(t, at(2250)), None);
        // Linux reports no middle double-click: two quick middle-clicks are one.
        assert!(d.click(Click::Middle, clicks, t, at(4000)).run.is_empty());
        assert_eq!(d.click(Click::Middle, clicks, t, at(4200)).run, [TrayClickAction::Previous]);
        assert_eq!(d.timer(clicks, t, at(4800)), Outcome::default(), "nothing else runs");
    }

    fn pixel(img: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn the_glyphs_are_one_ink_and_tell_playing_from_paused() {
        for size in [16, 20, 24, 32, 48] {
            for g in [Glyph::Playing, Glyph::Paused, Glyph::Idle] {
                let img = glyph::render(g, size, [255, 255, 255]);
                assert_eq!(img.len(), size * size * 4);
                assert_eq!(pixel(&img, size, 0, 0)[3], 0, "{g:?} corner at {size}");
                assert!(img.chunks(4).all(|p| p[3] == 0 || p[..3] == [255, 255, 255]), "{g:?} at {size}");
            }
            let c = size / 2;
            // Pause has a gap in the middle; Play is solid there.
            let pause = glyph::render(Glyph::Playing, size, [255, 255, 255]);
            assert_eq!(pixel(&pause, size, c, c)[3], 0, "the gap between the bars at {size}");
            let play = glyph::render(Glyph::Paused, size, [255, 255, 255]);
            assert_eq!(pixel(&play, size, c, c)[3], 255, "the triangle's middle at {size}");
            let idle = glyph::render(Glyph::Idle, size, [255, 255, 255]);
            let a = pixel(&idle, size, c, c)[3];
            assert!(a > 0 && a < 200, "the idle sign is faint at {size}: {a}");
        }
    }

    #[test]
    fn the_svg_icons_follow_the_panel_color() {
        for g in [Glyph::Playing, Glyph::Paused, Glyph::Idle] {
            let svg = glyph::svg(g);
            assert!(svg.starts_with("<svg"), "{svg}");
            assert!(svg.contains("ColorScheme-Text") && svg.contains("currentColor"), "{svg}");
        }
        assert_eq!(glyph::svg(Glyph::Playing).matches("<rect").count(), 2);
        assert!(glyph::svg(Glyph::Paused).contains("<path"));
        assert!(glyph::svg(Glyph::Idle).contains("opacity=\"0.5\""));
    }
}
