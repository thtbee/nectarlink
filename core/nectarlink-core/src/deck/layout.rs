// SPDX-License-Identifier: MPL-2.0

use super::*;

/// One tile in the PC's stored [`DeckConfig`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckTileConfig {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub action: DeckAction,
    /// The ID of the picture shown instead of the icon ([`image_id`]), #490.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

impl std::fmt::Debug for DeckTileConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckTileConfig")
            .field("id", &self.id)
            .field("icon", &self.icon)
            .field("color", &self.color)
            .field("action", &self.action)
            .finish_non_exhaustive()
    }
}

impl DeckTileConfig {
    pub fn is_valid(&self) -> bool {
        self.action.is_valid() && self.to_wire().is_valid()
    }

    pub fn sanitized(self) -> Option<Self> {
        if !self.action.is_valid() {
            return None;
        }
        let wire = self.to_wire().sanitized()?;
        Some(DeckTileConfig {
            id: wire.id,
            label: wire.label,
            icon: wire.icon,
            color: wire.color,
            action: self.action,
            image: wire.image,
        })
    }

    /// Converts to the wire [`DeckTile`], stripping any local path, URL,
    /// snippet, or command.
    pub fn to_wire(&self) -> DeckTile {
        DeckTile {
            id: self.id.clone(),
            label: self.label.clone(),
            icon: self.icon.clone(),
            color: self.color.clone(),
            kind: self.action.wire_kind().into(),
            needs_commands: self.action.kind() != deck_kinds::RUN_COMMAND
                && self.action.requires_commands_toggle(),
            image: self.image.clone(),
        }
    }
}

/// A tile picture's ID: the first 16 bytes of its PNG's SHA-256, in hex.
pub fn image_id(png: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(png)[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// The picture IDs `layout`'s tiles name.
pub(super) fn image_ids(layout: &DeckLayout) -> HashSet<String> {
    layout.pages.iter().flat_map(|p| &p.tiles).filter_map(|t| t.image.clone()).collect()
}

/// One page of tiles in the PC's stored [`DeckConfig`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckPageConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tiles: Vec<DeckTileConfig>,
}

impl std::fmt::Debug for DeckPageConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckPageConfig")
            .field("id", &self.id)
            .field("tiles", &self.tiles.len())
            .finish_non_exhaustive()
    }
}

impl DeckPageConfig {
    pub fn to_wire(&self) -> DeckPage {
        DeckPage {
            id: self.id.clone(),
            name: self.name.clone(),
            tiles: self.tiles.iter().map(DeckTileConfig::to_wire).collect(),
        }
    }
}

/// The PC-owned Deck configuration (saved as `deck.json` in the PC's data directory).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckConfig {
    pub pages: Vec<DeckPageConfig>,
    /// The `toggle` tiles that are on (#640), kept across restarts.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub toggles_on: BTreeSet<String>,
}

impl DeckConfig {
    pub fn is_valid(&self) -> bool {
        self.pages.iter().flat_map(|p| p.tiles.iter()).all(DeckTileConfig::is_valid)
            && self.to_wire_layout().is_valid()
    }

    pub fn sanitized(self) -> Option<Self> {
        let mut page_ids = BTreeSet::new();
        let mut tile_ids = BTreeSet::new();
        let mut pages = Vec::new();
        for page in self.pages {
            if pages.len() >= MAX_DECK_PAGES {
                break;
            }
            if !is_valid_deck_id(&page.id) || !page_ids.insert(page.id.clone()) {
                continue;
            }
            let name: String = page.name.chars().filter(|c| !c.is_control()).collect();
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let mut end = name.len().min(MAX_DECK_LABEL_BYTES);
            while end > 0 && !name.is_char_boundary(end) {
                end -= 1;
            }
            let name = name[..end].trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let mut tiles = Vec::new();
            for tile in page.tiles {
                if tiles.len() >= MAX_DECK_TILES_PER_PAGE {
                    break;
                }
                if let Some(clean) = tile.sanitized()
                    && tile_ids.insert(clean.id.clone())
                {
                    tiles.push(clean);
                }
            }
            pages.push(DeckPageConfig { id: page.id, name, tiles });
        }
        // Only toggles that are still there.
        let toggles_on = self
            .toggles_on
            .into_iter()
            .filter(|id| {
                pages
                    .iter()
                    .flat_map(|p| p.tiles.iter())
                    .any(|t| t.id == *id && matches!(t.action, DeckAction::Toggle { .. }))
            })
            .collect();
        (!pages.is_empty()).then_some(DeckConfig { pages, toggles_on })
    }

    /// Presses the `toggle` tile `id`: the action to run now (`off` when
    /// it's on, else `on`), and whether it's on after. `None` for any other tile.
    pub fn toggle_press(&self, id: &str) -> Option<(DeckAction, bool)> {
        let DeckAction::Toggle { on, off } = &self.tile(id)?.action else { return None };
        Some(if self.toggles_on.contains(id) { ((**off).clone(), false) } else { ((**on).clone(), true) })
    }

    /// Notes whether the `toggle` tile `id` is on now.
    pub fn set_toggle(&mut self, id: &str, on: bool) {
        if on {
            self.toggles_on.insert(id.to_owned());
        } else {
            self.toggles_on.remove(id);
        }
    }

    /// The `toggle` tiles that are on, for [`DeckState::toggles_on`].
    pub fn toggles_on_list(&self) -> Vec<String> {
        self.toggles_on.iter().cloned().collect()
    }

    /// Converts to the wire [`DeckLayout`] sent to paired phones.
    pub fn to_wire_layout(&self) -> DeckLayout {
        DeckLayout { pages: self.pages.iter().map(DeckPageConfig::to_wire).collect() }
    }

    /// Finds a tile by ID across all pages.
    pub fn tile(&self, id: &str) -> Option<&DeckTileConfig> {
        self.pages.iter().flat_map(|p| p.tiles.iter()).find(|t| t.id == id)
    }

    /// The default single-page Deck on first use (`docs/protocol/deck.md`).
    pub fn default_deck() -> Self {
        let tile = |id: &str, action: DeckAction| {
            let kind = action.kind();
            DeckTileConfig {
                image: None,
                id: id.into(),
                label: deck_kinds::default_label(kind).into(),
                icon: deck_kinds::default_icon(kind).into(),
                color: deck_kinds::default_color(kind).into(),
                action,
            }
        };
        DeckConfig {
            pages: vec![DeckPageConfig {
                id: "main".into(),
                name: "Main".into(),
                tiles: vec![
                    tile("play_pause", DeckAction::MediaPlayPause),
                    tile("prev_track", DeckAction::MediaPrevious),
                    tile("next_track", DeckAction::MediaNext),
                    tile("vol_down", DeckAction::VolumeDown),
                    tile("vol_up", DeckAction::VolumeUp),
                    tile("vol_mute", DeckAction::VolumeMute),
                    tile("mic_mute", DeckAction::MicMute),
                    tile("show_desktop", DeckAction::ShowDesktop),
                    tile("switch_window", DeckAction::SwitchWindow),
                    tile("screenshot", DeckAction::Screenshot),
                    tile("lock_pc", DeckAction::LockPc),
                ],
            }],
            toggles_on: BTreeSet::new(),
        }
    }

    // Leave newer actions off the wire. Keep their original JSON in the file,
    // not in an executable placeholder tile.
    fn readable_pages(mut raw: serde_json::Value) -> Option<(Self, bool)> {
        let pages = raw.get_mut("pages")?.as_array_mut()?;
        let original_count = pages.len();
        pages.retain_mut(|page| {
            if let Some(tiles) = page.get_mut("tiles").and_then(|v| v.as_array_mut()) {
                tiles.retain(|tile| DeckTileConfig::deserialize(tile).is_ok());
            }
            DeckPageConfig::deserialize(&*page).is_ok()
        });
        let skipped_pages = pages.len() < original_count;
        Some((serde_json::from_value(raw).ok()?, skipped_pages))
    }

    /// Whether a layout may name pictures that aren't in the active layout.
    pub fn has_unreadable_entries(path: &Path) -> bool {
        !std::fs::read(path).is_ok_and(|bytes| serde_json::from_slice::<Self>(&bytes).is_ok())
    }

    /// Loads `DeckConfig` from `path`, falling back to [`Self::default_deck`]
    /// when the file does not exist or cannot be parsed/sanitized. An
    /// unreadable file is kept beside it as `deck.json.bad`, since the next
    /// save would otherwise replace the user's layout with the default.
    pub fn load(path: &Path) -> Self {
        Self::load_if_readable(path).unwrap_or_else(|_| Self::default_deck())
    }

    /// [`Self::load`], or an error when the file is there but something holds
    /// it. Nothing may be saved to `path` then: it's still the user's layout.
    pub fn load_if_readable(path: &Path) -> std::io::Result<Self> {
        match crate::state_file::read_bytes(path) {
            Ok(bytes) => Ok(Self::parse(&bytes, path)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default_deck()),
            Err(e) => Err(e),
        }
    }

    fn parse(bytes: &[u8], path: &Path) -> Self {
        if let Ok(raw) = serde_json::from_slice(bytes)
            && let Some((config, skipped_pages)) = Self::readable_pages(raw)
        {
            if let Some(valid) = config.sanitized() {
                return valid;
            }
            // The phone needs at least one page, but no default actions should
            // become active just because every page is from a newer version.
            if skipped_pages {
                let mut empty = Self::default_deck();
                empty.pages[0].tiles.clear();
                return empty;
            }
        }
        tracing::warn!("the Deck layout can't be read; starting from the default");
        crate::state_file::set_aside(path);
        Self::default_deck()
    }

    /// Writes `self` as pretty-printed JSON to `path`, all or nothing.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut output = serde_json::to_value(self).map_err(std::io::Error::other)?;
        match std::fs::read(path) {
            Ok(bytes) => {
                let old = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
                preserve_newer_entries(&mut output, old)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let json = serde_json::to_string_pretty(&output).map_err(std::io::Error::other)?;
        crate::state_file::write(path, json.as_bytes())
    }
}

fn preserve_newer_entries(output: &mut serde_json::Value, old: serde_json::Value) -> std::io::Result<()> {
    use serde_json::Value;
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let pages = output["pages"].as_array_mut().ok_or_else(invalid)?;
    let mut inactive = BTreeSet::new();
    for (index, page) in old["pages"].as_array().ok_or_else(invalid)?.iter().enumerate() {
        if DeckPageConfig::deserialize(page).is_ok() {
            continue;
        }
        let mut shell = page.clone();
        let mut unknown = Vec::new();
        if let Some(tiles) = shell.get_mut("tiles").and_then(Value::as_array_mut) {
            for (i, tile) in tiles.drain(..).enumerate() {
                if DeckTileConfig::deserialize(&tile).is_err() {
                    unknown.push((i, tile));
                }
            }
        }
        let unreadable = DeckPageConfig::deserialize(&shell).is_err();
        let target = pages.iter_mut().find(|p| p["id"] == page["id"]);
        if !unreadable && target.is_none() {
            // A readable page was explicitly deleted, including its newer tiles.
            continue;
        }
        inactive.extend(unknown.iter().filter_map(|(_, tile)| tile["id"].as_str().map(str::to_owned)));
        if unreadable {
            pages.insert(index.min(pages.len()), page.clone());
            continue;
        }
        let tiles = target.ok_or_else(invalid)?["tiles"].as_array_mut().ok_or_else(invalid)?;
        for (i, tile) in unknown {
            tiles.insert(i.min(tiles.len()), tile);
        }
    }
    if let Some(toggles) = old["toggles_on"].as_array() {
        for id in toggles.iter().filter(|v| v.as_str().is_some_and(|id| inactive.contains(id))) {
            output
                .as_object_mut()
                .ok_or_else(invalid)?
                .entry("toggles_on")
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(invalid)?
                .push(id.clone());
        }
    }
    Ok(())
}

impl Default for DeckConfig {
    fn default() -> Self {
        Self::default_deck()
    }
}
