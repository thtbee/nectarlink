// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `DeckController`: QML bridge for the PC-owned Deck editor and live preview.

#![allow(clippy::too_many_arguments)]

use crate::i18n::tr;
use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QUrl};
use nectarlink_core::{DeckAction, KeyMod, deck_kinds};
use serde::Serialize;

use super::prefs::qobject;
use crate::{bridge::app::show_message, deck, state::Changes};

#[derive(Default)]
pub struct DeckControllerRust {
    pub(super) pages_json: QString,
    pub(super) tile_states_json: QString,
    pub(super) volume: i32,
    pub(super) muted: bool,
    pub(super) mic_state: i32,
    pub(super) playing: bool,
}

#[derive(Serialize)]
struct UiTile {
    id: String,
    label: String,
    icon: String,
    color: String,
    kind: String,
    param: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
    subtitle: String,
    /// The ID of the picture shown instead of the icon, or "" (#490).
    image: String,
    /// A `file:` URL for that picture, or "" when there's none on disk.
    #[serde(rename = "imageUrl")]
    image_url: String,
}

#[derive(Serialize)]
struct UiPage {
    id: String,
    name: String,
    tiles: Vec<UiTile>,
}

fn action_fields(action: &DeckAction) -> (String, bool, bool, bool, bool, String) {
    match action {
        DeckAction::MediaPlayPause => (String::new(), false, false, false, false, tr!("Deck", "Media key")),
        DeckAction::MediaNext => (String::new(), false, false, false, false, tr!("Deck", "Media key")),
        DeckAction::MediaPrevious => (String::new(), false, false, false, false, tr!("Deck", "Media key")),
        DeckAction::VolumeUp => (String::new(), false, false, false, false, "+2%".into()),
        DeckAction::VolumeDown => (String::new(), false, false, false, false, "−2%".into()),
        DeckAction::VolumeMute => (String::new(), false, false, false, false, tr!("Deck", "Speaker")),
        DeckAction::MicMute => (String::new(), false, false, false, false, tr!("Deck", "Microphone")),
        DeckAction::LockPc => {
            let keys = if cfg!(target_os = "macos") { "Control + Command + Q" } else { "Win + L" };
            (String::new(), false, false, false, false, keys.into())
        }
        DeckAction::ScreenOff => (String::new(), false, false, false, false, String::new()),
        DeckAction::ShowDesktop => (String::new(), false, false, false, false, "Win + D".into()),
        DeckAction::SwitchWindow => (String::new(), false, false, false, false, tr!("Deck", "Alt + Tab")),
        DeckAction::Screenshot => (String::new(), false, false, false, false, "Win + Shift + S".into()),
        DeckAction::ZoomIn | DeckAction::ZoomOut | DeckAction::MagnifierOff => {
            (String::new(), false, false, false, false, tr!("Deck", "Screen magnifier"))
        }
        DeckAction::Touchpad => {
            (String::new(), false, false, false, false, tr!("Deck", "Opens on the phone"))
        }
        DeckAction::Shortcut { key, mods } => {
            let ctrl = mods.contains(&KeyMod::Ctrl);
            let alt = mods.contains(&KeyMod::Alt);
            let shift = mods.contains(&KeyMod::Shift);
            let win = mods.contains(&KeyMod::Win);
            let mut parts = Vec::new();
            if ctrl {
                parts.push("Ctrl".to_owned());
            }
            if alt {
                parts.push("Alt".to_owned());
            }
            if shift {
                parts.push("Shift".to_owned());
            }
            if win {
                parts.push("Win".to_owned());
            }
            parts.push(key.to_ascii_uppercase());
            (key.clone(), ctrl, alt, shift, win, parts.join(" + "))
        }
        DeckAction::OpenUrl { url } => (url.clone(), false, false, false, false, url.clone()),
        DeckAction::TypeText { text } => {
            let preview: String = text.chars().take(28).collect();
            (text.clone(), false, false, false, false, format!("\"{preview}\""))
        }
        DeckAction::LaunchApp { path } => {
            let file_name =
                std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path).to_owned();
            (path.clone(), false, false, false, false, file_name)
        }
        DeckAction::RunCommand { command } => {
            let preview: String = command.chars().take(28).collect();
            // On a Mac, "cmd" is a key.
            let shell = if cfg!(target_os = "macos") { "$" } else { "cmd ·" };
            (command.clone(), false, false, false, false, format!("{shell} {preview}"))
        }
        DeckAction::AppGroup { group } => {
            let name = crate::settings::app_group(group)
                .map_or_else(|| tr!("Deck", "This app group was deleted"), |g| g.name);
            (group.clone(), false, false, false, false, name)
        }
        DeckAction::RestartPc => {
            (String::new(), false, false, false, false, tr!("Deck", "Asks on the phone first"))
        }
        DeckAction::ShutDownPc => {
            (String::new(), false, false, false, false, tr!("Deck", "Asks on the phone first"))
        }
        DeckAction::Macro { steps } => {
            // The steps as the editor edits them, in the param field.
            let editor: Vec<deck::EditorStep> =
                steps.iter().map(|s| editor_step(&s.action, s.delay_ms)).collect();
            let json = serde_json::to_string(&editor).unwrap_or_else(|_| "[]".into());
            let count =
                if steps.len() == 1 { tr!("Deck", "1 step") } else { tr!("Deck", "%1 steps", steps.len()) };
            (json, false, false, false, false, count)
        }
        DeckAction::Toggle { on, off } => {
            // On then off, as the editor edits them (#640).
            let editor = [editor_step(on, 0), editor_step(off, 0)];
            let json = serde_json::to_string(&editor).unwrap_or_else(|_| "[]".into());
            (json, false, false, false, false, tr!("Deck", "On / off"))
        }
    }
}

/// A live tile's status in the app's language. The core's words also go to
/// phones as they are, so they're put into words here.
fn shown_status(status: String) -> String {
    let word = |word: &str| match word {
        "Playing" => tr!("Deck", "Playing"),
        "Paused" => tr!("Deck", "Paused"),
        "Muted" => tr!("Deck", "Muted"),
        "Live" => tr!("Deck", "Live"),
        "No mic" => tr!("Deck", "No mic"),
        other => other.to_owned(),
    };
    status.split(" · ").map(word).collect::<Vec<_>>().join(" · ")
}

/// An action as one entry of the editor's list (a macro step, a toggle's side).
fn editor_step(action: &DeckAction, delay: u32) -> deck::EditorStep {
    let (param, ctrl, alt, shift, win, _) = action_fields(action);
    deck::EditorStep { kind: action.kind().into(), param, ctrl, alt, shift, win, delay }
}

impl cxx_qt::Initialize for qobject::DeckController {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("DeckController");
        self.as_mut().refresh();
        super::subscribe(self.qt_thread(), Changes::DECK, Self::refresh);
    }
}

impl qobject::DeckController {
    fn refresh(mut self: Pin<&mut Self>) {
        let cfg = deck::config();
        let st = deck::state();
        let mut states = std::collections::BTreeMap::new();
        let ui_pages: Vec<UiPage> = cfg
            .pages
            .iter()
            .map(|p| UiPage {
                id: p.id.clone(),
                name: p.name.clone(),
                tiles: p
                    .tiles
                    .iter()
                    .map(|t| {
                        let kind = t.action.kind().to_owned();
                        let (param, ctrl, alt, shift, win, raw_subtitle) = action_fields(&t.action);
                        let subtitle = if raw_subtitle.eq_ignore_ascii_case(t.label.trim()) {
                            String::new()
                        } else {
                            raw_subtitle
                        };
                        let on = st.is_on(&t.id);
                        let status = if kind == deck_kinds::TOGGLE {
                            if on { tr!("Deck", "On") } else { tr!("Deck", "Off") }
                        } else {
                            st.tile_status(&kind).map(shown_status).unwrap_or_default()
                        };
                        states.insert(&t.id, serde_json::json!({ "on": on, "status": status }));
                        UiTile {
                            id: t.id.clone(),
                            label: t.label.clone(),
                            icon: t.icon.clone(),
                            color: t.color.clone(),
                            kind,
                            param,
                            ctrl,
                            alt,
                            shift,
                            win,
                            subtitle,
                            image: t.image.clone().unwrap_or_default(),
                            image_url: t.image.as_deref().map(deck::image_url).unwrap_or_default(),
                        }
                    })
                    .collect(),
            })
            .collect();
        let json = serde_json::to_string(&ui_pages).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_pages_json(QString::from(&json));
        let states = serde_json::to_string(&states).unwrap_or_else(|_| "{}".into());
        self.as_mut().set_tile_states_json(QString::from(&states));
        self.as_mut().set_volume(i32::from(st.volume));
        self.as_mut().set_muted(st.muted);
        self.as_mut().set_mic_state(match st.mic_muted {
            None => -1,
            Some(false) => 0,
            Some(true) => 1,
        });
        self.as_mut().set_playing(st.playing);
    }

    pub fn can_screen_off(&self) -> bool {
        crate::platform::shell::can_screen_off()
    }

    pub fn default_label_for(&self, kind: &QString) -> QString {
        QString::from(deck_kinds::default_label(&String::from(kind)))
    }

    pub fn default_icon_for(&self, kind: &QString) -> QString {
        QString::from(deck_kinds::default_icon(&String::from(kind)))
    }

    pub fn default_color_for(&self, kind: &QString) -> QString {
        QString::from(deck_kinds::default_color(&String::from(kind)))
    }

    pub fn add_page(self: Pin<&mut Self>, name: &QString) -> QString {
        let id = deck::add_page(&String::from(name));
        self.refresh();
        QString::from(&id)
    }

    pub fn rename_page(self: Pin<&mut Self>, page_id: &QString, name: &QString) {
        deck::rename_page(&String::from(page_id), &String::from(name));
        self.refresh();
    }

    pub fn remove_page(self: Pin<&mut Self>, page_id: &QString) {
        deck::remove_page(&String::from(page_id));
        self.refresh();
    }

    pub fn reset_default(self: Pin<&mut Self>) {
        deck::reset_default();
        self.refresh();
    }

    pub fn move_tile(self: Pin<&mut Self>, page_id: &QString, from_index: i32, to_index: i32) {
        if let (Ok(from), Ok(to)) = (usize::try_from(from_index), usize::try_from(to_index)) {
            deck::move_tile(&String::from(page_id), from, to);
            self.refresh();
        }
    }

    pub fn remove_tile(self: Pin<&mut Self>, page_id: &QString, tile_id: &QString) {
        deck::remove_tile(&String::from(page_id), &String::from(tile_id));
        self.refresh();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_tile(
        self: Pin<&mut Self>,
        page_id: &QString,
        tile_id: &QString,
        label: &QString,
        icon: &QString,
        color: &QString,
        kind: &QString,
        param: &QString,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win_mod: bool,
        image: &QString,
    ) -> QString {
        let action =
            match deck::build_action(&String::from(kind), &String::from(param), ctrl, alt, shift, win_mod) {
                Ok(a) => a,
                Err(e) => return QString::from(&e),
            };
        match deck::save_tile(
            &String::from(page_id),
            &String::from(tile_id),
            &String::from(label),
            &String::from(icon),
            &String::from(color),
            action,
            Some(String::from(image).as_str()),
        ) {
            Ok(_) => {
                self.refresh();
                QString::from("")
            }
            Err(e) => QString::from(&e),
        }
    }

    pub fn test_tile(self: Pin<&mut Self>, tile_id: &QString) {
        let id = String::from(tile_id);
        // Off the GUI thread, as a phone's tap runs it: some actions wait on
        // Windows (Lock PC checks the lock took, up to a few seconds), and the
        // window mustn't freeze meanwhile. The message is queued back to Qt.
        let spawned = std::thread::Builder::new().name("deck-test".into()).spawn(move || {
            if let Err(e) = deck::execute_tile(&id) {
                let message = match e.as_str() {
                    "deck not initialized" => tr!("Deck", "Deck isn't ready yet."),
                    "a toggle runs from its tile" => tr!("Deck", "Run the toggle from its tile."),
                    _ if e.starts_with("unknown tile ") => tr!("Deck", "Tile not found."),
                    _ => tr!("Deck", "Couldn't run the tile: %1", e),
                };
                show_message(message);
            }
        });
        if let Err(e) = spawned {
            show_message(tr!("Deck", "Couldn't run the tile: %1", e));
        }
    }

    pub fn url_to_local_path(&self, url: &QString) -> QString {
        let raw = QUrl::from(url)
            .to_local_file()
            .map(|p| String::from(&p))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(url));
        QString::from(raw.trim())
    }

    pub fn set_page_active(&self, active: bool) {
        deck::set_page_active(active);
    }

    /// Makes the picture file at `url` a tile picture, off the UI thread;
    /// `image_chosen` tells the editor its ID and URL, or what went wrong.
    pub fn choose_image(self: Pin<&mut Self>, url: &QString) {
        let file = std::path::PathBuf::from(String::from(&self.url_to_local_path(url)));
        let qt = self.qt_thread();
        let work = move || {
            let (id, url, error) = match deck::add_image(&file) {
                Ok(id) => {
                    let url = deck::image_url(&id);
                    (id, url, String::new())
                }
                Err(e) => (String::new(), String::new(), e),
            };
            let _ = qt.queue(move |object| {
                object.image_chosen(QString::from(&id), QString::from(&url), QString::from(&error))
            });
        };
        if let Err(e) = std::thread::Builder::new().name("deck-picture".into()).spawn(work) {
            tracing::warn!(error = %e, "couldn't start preparing a deck picture");
        }
    }

    /// A `file:` URL for the tile picture `id`, or "" when it's not on disk.
    pub fn image_url(&self, id: &QString) -> QString {
        QString::from(&deck::image_url(&String::from(id)))
    }
}
