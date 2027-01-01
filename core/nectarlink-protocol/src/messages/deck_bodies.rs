// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Deck (docs/protocol/deck.md) ----

pub mod deck {
    /// Offered by PCs that share their Deck layout and live state and run Deck actions.
    pub const ACTIONS: &str = "deck.actions";
    /// Offered by PCs that share their active audio output devices and accept `pc.audio.set`.
    pub const PC_AUDIO: &str = "pc.audio";
    /// Offered by PCs that list their audio outputs with each one's volume
    /// while a phone looks, and change one's volume or mute (#1731).
    pub const PC_AUDIO_OUTPUTS: &str = "pc.audio.outputs";
    /// Offered by PCs that list their screens with each one's brightness while a
    /// phone looks, and set it.
    pub const PC_BRIGHTNESS: &str = "pc.brightness";
    /// Offered by PCs that report their Wi-Fi and Bluetooth in `deck.state`
    /// and turn them on or off for `pc.radio.set` (#636).
    pub const PC_RADIOS: &str = "pc.radios";
    /// Maximum pages in a `DeckLayout`.
    pub const MAX_PAGES: usize = 8;
    /// Maximum tiles on a single `DeckPage`.
    pub const MAX_TILES_PER_PAGE: usize = 24;
    /// Maximum bytes in a page or tile ID.
    pub const MAX_ID_BYTES: usize = 64;
    /// Maximum UTF-8 bytes in a page name or tile label.
    pub const MAX_LABEL_BYTES: usize = 64;
    /// Maximum active audio output devices in a `DeckState` or a `PcOutputs`.
    pub const MAX_OUTPUT_DEVICES: usize = 32;
    /// Maximum screens in a `PcBacklights`.
    pub const MAX_BACKLIGHTS: usize = 16;
    /// Maximum `toggle` tiles on at once in a `DeckState`: every tile of every page.
    pub const MAX_TOGGLES_ON: usize = MAX_PAGES * MAX_TILES_PER_PAGE;
    /// Maximum bytes in an audio endpoint ID.
    pub const MAX_DEVICE_ID_BYTES: usize = 256;
    /// Maximum UTF-8 bytes in an audio endpoint friendly name.
    pub const MAX_DEVICE_NAME_BYTES: usize = 128;
}

/// Action kinds for [`DeckTile::kind`] (`docs/protocol/deck.md` §2.4).
pub mod deck_kinds {
    pub const MEDIA_PLAY_PAUSE: &str = "media_play_pause";
    pub const MEDIA_NEXT: &str = "media_next";
    pub const MEDIA_PREVIOUS: &str = "media_previous";
    pub const VOLUME_UP: &str = "volume_up";
    pub const VOLUME_DOWN: &str = "volume_down";
    pub const VOLUME_MUTE: &str = "volume_mute";
    pub const MIC_MUTE: &str = "mic_mute";
    pub const LOCK_PC: &str = "lock_pc";
    pub const SCREEN_OFF: &str = "screen_off";
    pub const SHOW_DESKTOP: &str = "show_desktop";
    pub const SWITCH_WINDOW: &str = "switch_window";
    pub const SCREENSHOT: &str = "screenshot";
    pub const SHORTCUT: &str = "shortcut";
    pub const OPEN_URL: &str = "open_url";
    pub const TYPE_TEXT: &str = "type_text";
    pub const LAUNCH_APP: &str = "launch_app";
    pub const RUN_COMMAND: &str = "run_command";
    /// Restarts the PC; phones ask first (#490).
    pub const RESTART_PC: &str = "restart_pc";
    /// Shuts the PC down; phones ask first (#490).
    pub const SHUT_DOWN_PC: &str = "shut_down_pc";
    /// Several actions in a row, with pauses between them (#490).
    pub const MACRO: &str = "macro";
    /// On and off in turn: one action turns it on, another off, and the
    /// tile shows which it is (`DeckState::toggles_on`, #640).
    pub const TOGGLE: &str = "toggle";
    /// The PC's screen magnifier one step in, one step out, or off.
    pub const ZOOM_IN: &str = "zoom_in";
    pub const ZOOM_OUT: &str = "zoom_out";
    pub const MAGNIFIER_OFF: &str = "magnifier_off";
    /// Opens a small touchpad for the PC over the Deck, on the phone (#1704).
    /// The phone never presses it: the pointer moves with `remote.*` messages.
    pub const TOUCHPAD: &str = "touchpad";
    /// Opens a group of a phone's apps in windows on the PC (#1085). Only in the
    /// PC's own Deck: phones get such a tile as [`LAUNCH_APP`], which every
    /// version knows and which it is to them.
    pub const APP_GROUP: &str = "app_group";

    /// Kinds a phone asks about before pressing: they end what's running on the PC.
    pub fn needs_confirmation(kind: &str) -> bool {
        matches!(kind, RESTART_PC | SHUT_DOWN_PC)
    }

    pub const ALL: &[&str] = &[
        MEDIA_PLAY_PAUSE,
        MEDIA_NEXT,
        MEDIA_PREVIOUS,
        VOLUME_UP,
        VOLUME_DOWN,
        VOLUME_MUTE,
        MIC_MUTE,
        LOCK_PC,
        SCREEN_OFF,
        SHOW_DESKTOP,
        SWITCH_WINDOW,
        SCREENSHOT,
        SHORTCUT,
        OPEN_URL,
        TYPE_TEXT,
        LAUNCH_APP,
        RUN_COMMAND,
        RESTART_PC,
        SHUT_DOWN_PC,
        MACRO,
        TOGGLE,
        ZOOM_IN,
        ZOOM_OUT,
        MAGNIFIER_OFF,
        TOUCHPAD,
    ];

    /// Default icon for an action kind.
    pub fn default_icon(kind: &str) -> &'static str {
        use super::deck_icons::*;
        match kind {
            MEDIA_PLAY_PAUSE => PLAY,
            MEDIA_NEXT => SKIP_NEXT,
            MEDIA_PREVIOUS => SKIP_PREVIOUS,
            VOLUME_UP => VOLUME_UP,
            VOLUME_DOWN => VOLUME_DOWN,
            VOLUME_MUTE => VOLUME_OFF,
            MIC_MUTE => MIC,
            LOCK_PC => LOCK,
            SCREEN_OFF | SHOW_DESKTOP => DESKTOP,
            SWITCH_WINDOW => SWITCH_WINDOW,
            SCREENSHOT => SCREENSHOT,
            SHORTCUT => SHORTCUT,
            OPEN_URL => GLOBE,
            TYPE_TEXT => TEXT,
            LAUNCH_APP | APP_GROUP => APP,
            RUN_COMMAND => TERMINAL,
            RESTART_PC => RESTART,
            SHUT_DOWN_PC => POWER,
            MACRO => BOLT,
            TOGGLE => super::deck_icons::TOGGLE,
            ZOOM_IN => super::deck_icons::ZOOM_IN,
            ZOOM_OUT => super::deck_icons::ZOOM_OUT,
            MAGNIFIER_OFF => super::deck_icons::MAGNIFIER_OFF,
            TOUCHPAD => super::deck_icons::TOUCHPAD,
            _ => SPARKLE,
        }
    }

    /// Default color for an action kind.
    pub fn default_color(kind: &str) -> &'static str {
        use super::deck_colors::*;
        match kind {
            MEDIA_PLAY_PAUSE => AMBER,
            MEDIA_NEXT | MEDIA_PREVIOUS => SLATE,
            VOLUME_UP | VOLUME_DOWN | VOLUME_MUTE => TEAL,
            MIC_MUTE => CORAL,
            LOCK_PC => RED,
            SCREEN_OFF | SHOW_DESKTOP | SWITCH_WINDOW => BLUE,
            SCREENSHOT => VIOLET,
            SHORTCUT => AMBER,
            OPEN_URL => BLUE,
            TYPE_TEXT => GREEN,
            LAUNCH_APP | APP_GROUP => TEAL,
            RUN_COMMAND => CORAL,
            RESTART_PC => AMBER,
            SHUT_DOWN_PC => RED,
            MACRO => VIOLET,
            TOGGLE => GREEN,
            ZOOM_IN | ZOOM_OUT | MAGNIFIER_OFF => SLATE,
            TOUCHPAD => BLUE,
            _ => AMBER,
        }
    }

    /// Default label for an action kind.
    pub fn default_label(kind: &str) -> &'static str {
        match kind {
            MEDIA_PLAY_PAUSE => "Play / pause",
            MEDIA_NEXT => "Next",
            MEDIA_PREVIOUS => "Previous",
            VOLUME_UP => "Volume up",
            VOLUME_DOWN => "Volume down",
            VOLUME_MUTE => "Mute audio",
            MIC_MUTE => "Mic mute",
            LOCK_PC => "Lock PC",
            SCREEN_OFF => "Turn the screens off",
            SHOW_DESKTOP => "Show desktop",
            SWITCH_WINDOW => "Switch window",
            SCREENSHOT => "Screenshot",
            SHORTCUT => "Shortcut",
            OPEN_URL => "Open website",
            TYPE_TEXT => "Type text",
            LAUNCH_APP => "Launch app",
            APP_GROUP => "App group",
            RUN_COMMAND => "Run command",
            RESTART_PC => "Restart",
            SHUT_DOWN_PC => "Shut down",
            MACRO => "Macro",
            TOGGLE => "On / off",
            ZOOM_IN => "Zoom in",
            ZOOM_OUT => "Zoom out",
            MAGNIFIER_OFF => "Magnifier off",
            TOUCHPAD => "Touchpad",
            _ => "Action",
        }
    }
}

/// Fixed icon identifiers for [`DeckTile::icon`] (`docs/protocol/deck.md` §2.4).
pub mod deck_icons {
    pub const PLAY: &str = "play";
    pub const PAUSE: &str = "pause";
    pub const SKIP_NEXT: &str = "skip_next";
    pub const SKIP_PREVIOUS: &str = "skip_previous";
    pub const VOLUME_UP: &str = "volume_up";
    pub const VOLUME_DOWN: &str = "volume_down";
    pub const VOLUME_OFF: &str = "volume_off";
    pub const MIC: &str = "mic";
    pub const MIC_OFF: &str = "mic_off";
    pub const LOCK: &str = "lock";
    pub const DESKTOP: &str = "desktop";
    pub const SWITCH_WINDOW: &str = "switch_window";
    pub const SCREENSHOT: &str = "screenshot";
    pub const SHORTCUT: &str = "shortcut";
    pub const GLOBE: &str = "globe";
    pub const TEXT: &str = "text";
    pub const APP: &str = "app";
    pub const TERMINAL: &str = "terminal";
    pub const SPARKLE: &str = "sparkle";
    pub const STAR: &str = "star";
    pub const POWER: &str = "power";
    pub const RESTART: &str = "restart";
    pub const BOLT: &str = "bolt";
    /// A switch: for on/off tiles (#640).
    pub const TOGGLE: &str = "toggle";
    /// A magnifying glass with a plus, with a minus, and struck through.
    pub const ZOOM_IN: &str = "zoom_in";
    pub const ZOOM_OUT: &str = "zoom_out";
    pub const MAGNIFIER_OFF: &str = "magnifier_off";
    /// A finger on a touchpad (#1704).
    pub const TOUCHPAD: &str = "touchpad";

    pub const ALL: &[&str] = &[
        PLAY,
        PAUSE,
        SKIP_NEXT,
        SKIP_PREVIOUS,
        VOLUME_UP,
        VOLUME_DOWN,
        VOLUME_OFF,
        MIC,
        MIC_OFF,
        LOCK,
        DESKTOP,
        SWITCH_WINDOW,
        SCREENSHOT,
        SHORTCUT,
        GLOBE,
        TEXT,
        APP,
        TERMINAL,
        SPARKLE,
        STAR,
        POWER,
        RESTART,
        BOLT,
        TOGGLE,
        ZOOM_IN,
        ZOOM_OUT,
        MAGNIFIER_OFF,
        TOUCHPAD,
    ];
}

/// Fixed color identifiers for [`DeckTile::color`] (`docs/protocol/deck.md` §2.4).
pub mod deck_colors {
    pub const AMBER: &str = "amber";
    pub const CORAL: &str = "coral";
    pub const RED: &str = "red";
    pub const TEAL: &str = "teal";
    pub const GREEN: &str = "green";
    pub const BLUE: &str = "blue";
    pub const VIOLET: &str = "violet";
    pub const SLATE: &str = "slate";

    pub const ALL: &[&str] = &[AMBER, CORAL, RED, TEAL, GREEN, BLUE, VIOLET, SLATE];
}

/// Whether a Deck page or tile ID is 1..=64 ASCII alphanumeric, `_`, `-`, or `.` characters.
pub fn is_valid_deck_id(id: &str) -> bool {
    (1..=deck::MAX_ID_BYTES).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn is_valid_deck_label(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty() && s.len() <= deck::MAX_LABEL_BYTES && !s.chars().any(char::is_control)
}

fn sanitize_deck_label(s: &str) -> Option<String> {
    let filtered: String = s.chars().filter(|c| !c.is_control()).collect();
    let trimmed = filtered.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut end = trimmed.len().min(deck::MAX_LABEL_BYTES);
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let out = trimmed[..end].trim().to_owned();
    (!out.is_empty()).then_some(out)
}

/// One tile in a [`DeckPage`] (`docs/protocol/deck.md` §2.1).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckTile {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub kind: String,
    /// Pressing it runs a shell command on the PC, so it needs the
    /// `commands` toggle like a `run_command` tile (a macro with a command
    /// step, #490). Left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_commands: bool,
    /// The ID of the picture the user gave it, shown instead of its icon;
    /// the phone gets it with `deck.image` (#490). Left out when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

/// Never prints the user label (protocol v0 §11).
impl std::fmt::Debug for DeckTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckTile")
            .field("id", &self.id)
            .field("icon", &self.icon)
            .field("color", &self.color)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl DeckTile {
    pub fn is_valid(&self) -> bool {
        is_valid_deck_id(&self.id)
            && is_valid_deck_label(&self.label)
            && deck_icons::ALL.contains(&self.icon.as_str())
            && deck_colors::ALL.contains(&self.color.as_str())
            && deck_kinds::ALL.contains(&self.kind.as_str())
            && self.image.as_deref().is_none_or(deck_image::is_valid_id)
    }

    pub fn sanitized(self) -> Option<Self> {
        if !is_valid_deck_id(&self.id) || !deck_kinds::ALL.contains(&self.kind.as_str()) {
            return None;
        }
        let raw_label = sanitize_deck_label(&self.label)?;
        let label = match (self.kind.as_str(), raw_label.as_str()) {
            (deck_kinds::MEDIA_PLAY_PAUSE, "Play / Pause") => "Play / pause".into(),
            (deck_kinds::VOLUME_UP, "Volume Up") => "Volume up".into(),
            (deck_kinds::VOLUME_DOWN, "Volume Down") => "Volume down".into(),
            (deck_kinds::VOLUME_MUTE, "Mute Audio") => "Mute audio".into(),
            (deck_kinds::MIC_MUTE, "Mic Mute") => "Mic mute".into(),
            (deck_kinds::SHOW_DESKTOP, "Show Desktop") => "Show desktop".into(),
            (deck_kinds::SWITCH_WINDOW, "Switch Window") => "Switch window".into(),
            (deck_kinds::OPEN_URL, "Open Website") => "Open website".into(),
            (deck_kinds::TYPE_TEXT, "Type Text") => "Type text".into(),
            (deck_kinds::LAUNCH_APP, "Launch App") => "Launch app".into(),
            (deck_kinds::RUN_COMMAND, "Run Command") => "Run command".into(),
            _ => raw_label,
        };
        let icon = if deck_icons::ALL.contains(&self.icon.as_str()) {
            self.icon
        } else {
            deck_kinds::default_icon(&self.kind).into()
        };
        let color = if deck_colors::ALL.contains(&self.color.as_str()) {
            self.color
        } else {
            deck_kinds::default_color(&self.kind).into()
        };
        Some(DeckTile {
            id: self.id,
            label,
            icon,
            color,
            kind: self.kind,
            needs_commands: self.needs_commands,
            // A picture that can't be fetched is no picture: the icon shows.
            image: self.image.filter(|id| deck_image::is_valid_id(id)),
        })
    }
}

/// One page of tiles in [`DeckLayout`] (`docs/protocol/deck.md` §2.1).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckPage {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tiles: Vec<DeckTile>,
}

/// Never prints the page name (protocol v0 §11).
impl std::fmt::Debug for DeckPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckPage")
            .field("id", &self.id)
            .field("tiles", &self.tiles.len())
            .finish_non_exhaustive()
    }
}

/// Body of `deck.layout`: pages and tiles configured on the PC (`docs/protocol/deck.md` §2.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckLayout {
    pub pages: Vec<DeckPage>,
}

impl DeckLayout {
    pub fn is_valid(&self) -> bool {
        if !(1..=deck::MAX_PAGES).contains(&self.pages.len()) {
            return false;
        }
        let mut page_ids = std::collections::BTreeSet::new();
        let mut tile_ids = std::collections::BTreeSet::new();
        for page in &self.pages {
            if !is_valid_deck_id(&page.id)
                || !is_valid_deck_label(&page.name)
                || page.tiles.len() > deck::MAX_TILES_PER_PAGE
                || !page_ids.insert(page.id.as_str())
            {
                return false;
            }
            for tile in &page.tiles {
                if !tile.is_valid() || !tile_ids.insert(tile.id.as_str()) {
                    return false;
                }
            }
        }
        true
    }

    pub fn sanitized(self) -> Option<Self> {
        let mut page_ids = std::collections::BTreeSet::new();
        let mut tile_ids = std::collections::BTreeSet::new();
        let mut pages = Vec::new();
        for page in self.pages {
            if pages.len() >= deck::MAX_PAGES {
                break;
            }
            if !is_valid_deck_id(&page.id) || !page_ids.insert(page.id.clone()) {
                continue;
            }
            let Some(name) = sanitize_deck_label(&page.name) else {
                continue;
            };
            let mut tiles = Vec::new();
            for tile in page.tiles {
                if tiles.len() >= deck::MAX_TILES_PER_PAGE {
                    break;
                }
                if let Some(clean) = tile.sanitized()
                    && tile_ids.insert(clean.id.clone())
                {
                    tiles.push(clean);
                }
            }
            pages.push(DeckPage { id: page.id, name, tiles });
        }
        (!pages.is_empty()).then_some(DeckLayout { pages })
    }

    /// Finds a tile by ID across all pages.
    pub fn tile(&self, id: &str) -> Option<&DeckTile> {
        self.pages.iter().flat_map(|p| p.tiles.iter()).find(|t| t.id == id)
    }

    /// The default single-page Deck layout (`docs/protocol/deck.md`).
    pub fn default_layout() -> Self {
        let tile = |id: &str, kind: &str| DeckTile {
            id: id.into(),
            label: deck_kinds::default_label(kind).into(),
            icon: deck_kinds::default_icon(kind).into(),
            color: deck_kinds::default_color(kind).into(),
            kind: kind.into(),
            needs_commands: false,
            image: None,
        };
        DeckLayout {
            pages: vec![DeckPage {
                id: "main".into(),
                name: "Main".into(),
                tiles: vec![
                    tile("play_pause", deck_kinds::MEDIA_PLAY_PAUSE),
                    tile("prev_track", deck_kinds::MEDIA_PREVIOUS),
                    tile("next_track", deck_kinds::MEDIA_NEXT),
                    tile("vol_down", deck_kinds::VOLUME_DOWN),
                    tile("vol_up", deck_kinds::VOLUME_UP),
                    tile("vol_mute", deck_kinds::VOLUME_MUTE),
                    tile("mic_mute", deck_kinds::MIC_MUTE),
                    tile("show_desktop", deck_kinds::SHOW_DESKTOP),
                    tile("switch_window", deck_kinds::SWITCH_WINDOW),
                    tile("screenshot", deck_kinds::SCREENSHOT),
                    tile("lock_pc", deck_kinds::LOCK_PC),
                ],
            }],
        }
    }
}

impl Default for DeckLayout {
    fn default() -> Self {
        Self::default_layout()
    }
}

/// One active audio output endpoint on the PC (`docs/protocol/deck.md` §2.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
}

/// Never prints the user's audio device name or system ID in logs (protocol v0 §11).
impl std::fmt::Debug for AudioOutputDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputDevice").field("is_default", &self.is_default).finish_non_exhaustive()
    }
}

impl AudioOutputDevice {
    pub fn is_valid(&self) -> bool {
        let id = self.id.trim();
        let name = self.name.trim();
        !id.is_empty()
            && self.id.len() <= deck::MAX_DEVICE_ID_BYTES
            && !self.id.chars().any(char::is_control)
            && !name.is_empty()
            && self.name.len() <= deck::MAX_DEVICE_NAME_BYTES
            && !self.name.chars().any(char::is_control)
    }

    pub fn sanitized(self) -> Option<Self> {
        let id: String = self.id.chars().filter(|c| !c.is_control()).collect();
        let id = id.trim();
        if id.is_empty() || id.len() > deck::MAX_DEVICE_ID_BYTES {
            return None;
        }
        let name: String = self.name.chars().filter(|c| !c.is_control()).collect();
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let mut end = name.len().min(deck::MAX_DEVICE_NAME_BYTES);
        while end > 0 && !name.is_char_boundary(end) {
            end -= 1;
        }
        let name = name[..end].trim().to_owned();
        if name.is_empty() {
            return None;
        }
        Some(AudioOutputDevice { id: id.to_owned(), name, is_default: self.is_default })
    }
}

/// Body of `deck.state`: live PC state reflected on Deck tiles (`docs/protocol/deck.md` §2.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckState {
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub volume: u8,
    #[serde(default)]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic_muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_devices: Vec<AudioOutputDevice>,
    /// The `toggle` tiles that are on, by ID (#640). Left out when none are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toggles_on: Vec<String>,
    /// Whether the PC's Wi-Fi is on; left out when it has none or can't tell (#636).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<bool>,
    /// Whether the PC's Bluetooth is on; left out when it has none or can't tell (#636).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
    /// Whether the PC's session is locked; left out when the PC can't tell (#1341).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

impl DeckState {
    pub fn is_valid(&self) -> bool {
        self.volume <= 100
            && self.output_devices.len() <= deck::MAX_OUTPUT_DEVICES
            && self.output_devices.iter().all(AudioOutputDevice::is_valid)
            && self.toggles_on.len() <= deck::MAX_TOGGLES_ON
            && self.toggles_on.iter().all(|id| is_valid_deck_id(id))
    }

    pub fn sanitized(mut self) -> Option<Self> {
        self.volume = self.volume.min(100);
        self.output_devices = self
            .output_devices
            .into_iter()
            .filter_map(AudioOutputDevice::sanitized)
            .take(deck::MAX_OUTPUT_DEVICES)
            .collect();
        self.toggles_on.retain(|id| is_valid_deck_id(id));
        self.toggles_on.truncate(deck::MAX_TOGGLES_ON);
        Some(self)
    }

    /// Whether the `toggle` tile `id` is on.
    pub fn is_on(&self, id: &str) -> bool {
        self.toggles_on.iter().any(|t| t == id)
    }

    /// Friendly name of the default audio output device, if reported.
    pub fn default_output_name(&self) -> Option<&str> {
        self.output_devices
            .iter()
            .find(|d| d.is_default)
            .or_else(|| self.output_devices.first())
            .map(|d| d.name.as_str())
    }

    /// Short live status text for a tile of `kind`, if `kind` is a live tile.
    pub fn tile_status(&self, kind: &str) -> Option<String> {
        match kind {
            deck_kinds::MEDIA_PLAY_PAUSE => {
                Some(if self.playing { "Playing".into() } else { "Paused".into() })
            }
            deck_kinds::VOLUME_UP | deck_kinds::VOLUME_DOWN => Some(if self.muted {
                format!("Muted · {}%", self.volume)
            } else {
                format!("{}%", self.volume)
            }),
            deck_kinds::VOLUME_MUTE => {
                Some(if self.muted { "Muted".into() } else { format!("{}%", self.volume) })
            }
            deck_kinds::MIC_MUTE => match self.mic_muted {
                Some(true) => Some("Muted".into()),
                Some(false) => Some("Live".into()),
                None => Some("No mic".into()),
            },
            _ => None,
        }
    }
}

/// Deck tile pictures (#490, `docs/protocol/deck.md` §2.7).
pub mod deck_image {
    /// An image's ID: the first 16 bytes of its PNG's SHA-256, in lowercase hex.
    pub const ID_LEN: usize = 32;
    /// A tile picture's PNG, at most.
    pub const MAX_BYTES: usize = 64 * 1024;
    /// Its width and height, at most.
    pub const MAX_SIDE: u32 = 256;

    pub fn is_valid_id(id: &str) -> bool {
        id.len() == ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    /// Whether `png` is a PNG a tile may show: its signature and header,
    /// [`MAX_BYTES`] at most and [`MAX_SIDE`] wide and high at most. Only the
    /// header is read; whoever shows it still decodes it with care.
    pub fn is_valid_png(png: &[u8]) -> bool {
        const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
        if png.len() > MAX_BYTES || png.len() < 24 || !png.starts_with(SIGNATURE) || &png[12..16] != b"IHDR" {
            return false;
        }
        let side = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
        (1..=MAX_SIDE).contains(&side(16)) && (1..=MAX_SIDE).contains(&side(20))
    }
}

/// Body of `deck.image`: asks the PC for the picture a tile names (#490).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckImageGet {
    pub id: String,
}

impl DeckImageGet {
    pub fn is_valid(&self) -> bool {
        deck_image::is_valid_id(&self.id)
    }
}

/// Body of `deck.image.data`: a tile's picture, a PNG.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckImage {
    pub id: String,
    #[serde(with = "serde_bytes")]
    pub png: Vec<u8>,
}

/// Never prints the picture.
impl std::fmt::Debug for DeckImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckImage").field("id", &self.id).field("bytes", &self.png.len()).finish()
    }
}

/// Body of `deck.press`: asks the PC to run a tile's action (`docs/protocol/deck.md` §2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckPress {
    pub tile: String,
}

impl DeckPress {
    pub fn is_valid(&self) -> bool {
        is_valid_deck_id(&self.tile)
    }
}

/// Body of `pc.audio.set`: asks the PC to change its master speaker volume
/// (`0..=100`), mute state, and/or default output device
/// (`docs/protocol/deck.md` §2.4).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcAudioSet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    /// The `id` of one of the PC's `output_devices` to make its default output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The phone's volume buttons asked for `volume` or `muted` (#643): the PC
    /// may press its own volume keys instead, so its volume pop-up shows.
    /// PCs from before it ignore it and set the level.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keys: bool,
}

/// Never prints the output device's system ID in logs (protocol v0 §11).
impl std::fmt::Debug for PcAudioSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcAudioSet")
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .field("output", &self.output.as_ref().map(|_| "…"))
            .field("keys", &self.keys)
            .finish()
    }
}

impl PcAudioSet {
    pub fn is_valid(&self) -> bool {
        let vol_ok = self.volume.is_none_or(|v| v <= 100 || v == 200 || v == 201);
        let phone_speaker = self.volume.is_some_and(|v| v == 200 || v == 201);
        // The phone-speaker sentinels are a request of their own, not a volume
        // level to combine with mute or an output change.
        let phone_speaker_ok = !phone_speaker || (self.muted.is_none() && self.output.is_none());
        let output_ok = self.output.as_deref().is_none_or(is_valid_output_id);
        (self.volume.is_some() || self.muted.is_some() || self.output.is_some())
            && vol_ok
            && phone_speaker_ok
            && output_ok
    }
}

/// Whether `id` can be an audio output's ID (`docs/protocol/deck.md` §2.2).
fn is_valid_output_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= deck::MAX_DEVICE_ID_BYTES && !id.chars().any(char::is_control)
}

/// One of the PC's audio outputs with its own volume (`docs/protocol/deck.md`
/// §2.8, #1731).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcOutput {
    /// Only means something to the PC that sent it.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
    /// `0..=100`; left out when the output's volume can't be set (some HDMI
    /// and digital outputs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    /// Left out when the output can't be muted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
}

/// Never prints the output's name or system ID in logs (protocol v0 §11).
impl std::fmt::Debug for PcOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcOutput")
            .field("is_default", &self.is_default)
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .finish_non_exhaustive()
    }
}

impl PcOutput {
    /// `None` without a usable ID or name; a long name is cut and the volume
    /// kept within `0..=100`.
    pub fn sanitized(self) -> Option<Self> {
        let device = AudioOutputDevice { id: self.id, name: self.name, is_default: self.is_default };
        let AudioOutputDevice { id, name, is_default } = device.sanitized()?;
        Some(PcOutput { id, name, is_default, volume: self.volume.map(|v| v.min(100)), muted: self.muted })
    }
}

/// Body of `pc.outputs`: the PC's audio outputs that are there now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcOutputs {
    #[serde(default)]
    pub outputs: Vec<PcOutput>,
}

impl PcOutputs {
    /// Leaves out what isn't usable, an ID that came before, and any past
    /// [`deck::MAX_OUTPUT_DEVICES`].
    pub fn sanitized(self) -> Self {
        let mut outputs: Vec<PcOutput> = Vec::new();
        for output in self.outputs.into_iter().filter_map(PcOutput::sanitized) {
            if outputs.len() == deck::MAX_OUTPUT_DEVICES {
                break;
            }
            if outputs.iter().all(|known| known.id != output.id) {
                outputs.push(output);
            }
        }
        PcOutputs { outputs }
    }
}

/// Body of `pc.outputs.watch`: whether the phone's user looks at the PC's
/// audio outputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcOutputsWatch {
    pub on: bool,
}

/// Body of `pc.output.set`: changes the volume (`0..=100`) or mute of one of
/// the PC's audio outputs, whether it's the default one or not.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcOutputSet {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
}

/// Never prints the output's system ID in logs (protocol v0 §11).
impl std::fmt::Debug for PcOutputSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcOutputSet")
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .finish_non_exhaustive()
    }
}

impl PcOutputSet {
    pub fn is_valid(&self) -> bool {
        is_valid_output_id(&self.id)
            && (self.volume.is_some() || self.muted.is_some())
            && self.volume.is_none_or(|v| v <= 100)
    }
}

/// One of the PC's screens with its brightness (`docs/protocol/deck.md` §2.9).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcBacklight {
    /// Means something only to that PC.
    pub id: String,
    /// The monitor's own name; empty when the PC doesn't know it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// A laptop's own screen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub built_in: bool,
    /// `0..=100`.
    pub brightness: u8,
}

/// Never prints the screen's name or system ID in logs (protocol v0 §11).
impl std::fmt::Debug for PcBacklight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcBacklight")
            .field("built_in", &self.built_in)
            .field("brightness", &self.brightness)
            .finish_non_exhaustive()
    }
}

impl PcBacklight {
    /// `None` without a usable ID; a long name is cut, an unusable one left out,
    /// and the brightness kept within `0..=100`.
    pub fn sanitized(self) -> Option<Self> {
        if !is_valid_output_id(&self.id) {
            return None;
        }
        let named = AudioOutputDevice { id: self.id.clone(), name: self.name, is_default: false };
        let name = named.sanitized().map(|d| d.name).unwrap_or_default();
        Some(PcBacklight { id: self.id, name, built_in: self.built_in, brightness: self.brightness.min(100) })
    }
}

/// Body of `pc.backlights`: the PC's screens whose brightness it can set now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcBacklights {
    #[serde(default)]
    pub backlights: Vec<PcBacklight>,
}

impl PcBacklights {
    /// Leaves out what isn't usable, an ID that came before, and any past
    /// [`deck::MAX_BACKLIGHTS`].
    pub fn sanitized(self) -> Self {
        let mut backlights: Vec<PcBacklight> = Vec::new();
        for backlight in self.backlights.into_iter().filter_map(PcBacklight::sanitized) {
            if backlights.len() == deck::MAX_BACKLIGHTS {
                break;
            }
            if backlights.iter().all(|known| known.id != backlight.id) {
                backlights.push(backlight);
            }
        }
        PcBacklights { backlights }
    }
}

/// Body of `pc.backlights.watch`: whether the phone shows the brightness of the
/// PC's screens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcBacklightsWatch {
    pub on: bool,
}

/// Body of `pc.backlight.set`: sets the brightness (`0..=100`) of one of the
/// PC's screens.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcBacklightSet {
    pub id: String,
    pub brightness: u8,
}

/// Never prints the screen's system ID in logs (protocol v0 §11).
impl std::fmt::Debug for PcBacklightSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcBacklightSet").field("brightness", &self.brightness).finish_non_exhaustive()
    }
}

impl PcBacklightSet {
    /// Whether the ID is usable and the brightness within `0..=100`.
    pub fn is_valid(&self) -> bool {
        is_valid_output_id(&self.id) && self.brightness <= 100
    }
}

/// Body of `pc.radio.set`: turn the PC's Wi-Fi and/or Bluetooth on or off
/// (`docs/protocol/deck.md` §2.6, #636).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcRadioSet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
}

impl PcRadioSet {
    pub fn is_valid(&self) -> bool {
        self.wifi.is_some() || self.bluetooth.is_some()
    }
}
