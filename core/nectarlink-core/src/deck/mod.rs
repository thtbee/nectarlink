// SPDX-License-Identifier: MPL-2.0
//! Phone as a macro pad for a PC (`docs/protocol/deck.md`).
//!
//! A PC that offers `deck.actions` shares its Deck layout (`deck.layout`) and
//! live tile state (`deck.state`) when a session starts and after every edit
//! or state change. A phone sends `deck.press { tile }` by tile ID only; the
//! PC checks the `remote_input` toggle (and the `commands` toggle for
//! `run_command` tiles) before running the tile's action.
//!
//! A tile can show a picture the user gave it instead of its icon (#490):
//! the layout names it by ID, and a phone asks for each one it doesn't have
//! (`deck.image`), checks it against its ID, and keeps it while the layout
//! names it.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
};

pub use nectarlink_protocol::messages::{
    AudioOutputDevice, DeckImage, DeckImageGet, DeckLayout, DeckPage, DeckPress, DeckState, DeckTile, KeyMod,
    PcAudioSet, PcRadioSet,
    deck::{
        ACTIONS as DECK_ACTIONS, MAX_ID_BYTES as MAX_DECK_ID_BYTES, MAX_LABEL_BYTES as MAX_DECK_LABEL_BYTES,
        MAX_PAGES as MAX_DECK_PAGES, MAX_TILES_PER_PAGE as MAX_DECK_TILES_PER_PAGE, PC_AUDIO, PC_RADIOS,
    },
    deck_colors, deck_icons, deck_image, deck_kinds, is_valid_deck_id, remote_keys,
};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{remote, types},
};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    events::NodeEvent,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
};

/// Per-device toggle required for all `deck.press` actions (off by default).
pub const INPUT_TOGGLE: &str = "remote_input";

/// Additional per-device toggle required for `run_command` tiles (off by default).
pub const COMMANDS_TOGGLE: &str = "commands";

const MAX_URL_BYTES: usize = 2048;
const MAX_PATH_BYTES: usize = 1024;
const MAX_COMMAND_BYTES: usize = 1024;
/// Most steps in a macro tile (#490).
pub const MAX_MACRO_STEPS: usize = 16;
/// Longest pause after one macro step, and all of a macro's pauses together.
pub const MAX_MACRO_DELAY_MS: u32 = 10_000;
pub const MAX_MACRO_TOTAL_DELAY_MS: u32 = 30_000;

/// One step of a macro tile: an action, then a pause before the next one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroStep {
    pub action: DeckAction,
    #[serde(default)]
    pub delay_ms: u32,
}

impl std::fmt::Debug for MacroStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacroStep").field("action", &self.action).field("delay_ms", &self.delay_ms).finish()
    }
}

/// A PC-owned action bound to a Deck tile. Parameters stay on the PC and are
/// never sent over the wire.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeckAction {
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    MicMute,
    LockPc,
    ScreenOff,
    ShowDesktop,
    SwitchWindow,
    Screenshot,
    /// The PC's screen magnifier one step in, one step out, or off.
    ZoomIn,
    ZoomOut,
    MagnifierOff,
    /// Opens a small touchpad for this PC over the Deck, on the phone (#1704).
    /// There is nothing to run here: the phone never presses it.
    Touchpad,
    Shortcut {
        key: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mods: Vec<KeyMod>,
    },
    OpenUrl {
        url: String,
    },
    TypeText {
        text: String,
    },
    LaunchApp {
        path: String,
    },
    RunCommand {
        command: String,
    },
    /// Opens the phone's apps in the PC's app group of this ID, each in a
    /// window on the PC (#1085).
    AppGroup {
        group: String,
    },
    RestartPc,
    ShutDownPc,
    /// Its steps in order (#490). Not nested, and no restart or shut down
    /// inside: those are asked about on the phone, a macro isn't.
    Macro {
        steps: Vec<MacroStep>,
    },
    /// On and off in turn (#640): `on` runs when it's off, `off` when it's
    /// on. Each is an action that fits in a macro. Whether it's on is kept
    /// in [`DeckConfig::toggles_on`].
    Toggle {
        on: Box<DeckAction>,
        off: Box<DeckAction>,
    },
}

/// Never prints paths, URLs, text snippets, or commands (protocol v0 §11).
impl std::fmt::Debug for DeckAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckAction").field("kind", &self.kind()).finish_non_exhaustive()
    }
}

impl DeckAction {
    /// The kind phones get for it (`docs/protocol/deck.md` §2.4).
    pub fn wire_kind(&self) -> &'static str {
        match self {
            // To a phone it starts something on the PC, as every version knows.
            Self::AppGroup { .. } => deck_kinds::LAUNCH_APP,
            _ => self.kind(),
        }
    }

    /// The action's kind on this PC.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::MediaPlayPause => deck_kinds::MEDIA_PLAY_PAUSE,
            Self::MediaNext => deck_kinds::MEDIA_NEXT,
            Self::MediaPrevious => deck_kinds::MEDIA_PREVIOUS,
            Self::VolumeUp => deck_kinds::VOLUME_UP,
            Self::VolumeDown => deck_kinds::VOLUME_DOWN,
            Self::VolumeMute => deck_kinds::VOLUME_MUTE,
            Self::MicMute => deck_kinds::MIC_MUTE,
            Self::LockPc => deck_kinds::LOCK_PC,
            Self::ScreenOff => deck_kinds::SCREEN_OFF,
            Self::ShowDesktop => deck_kinds::SHOW_DESKTOP,
            Self::SwitchWindow => deck_kinds::SWITCH_WINDOW,
            Self::Screenshot => deck_kinds::SCREENSHOT,
            Self::ZoomIn => deck_kinds::ZOOM_IN,
            Self::ZoomOut => deck_kinds::ZOOM_OUT,
            Self::MagnifierOff => deck_kinds::MAGNIFIER_OFF,
            Self::Touchpad => deck_kinds::TOUCHPAD,
            Self::Shortcut { .. } => deck_kinds::SHORTCUT,
            Self::OpenUrl { .. } => deck_kinds::OPEN_URL,
            Self::TypeText { .. } => deck_kinds::TYPE_TEXT,
            Self::LaunchApp { .. } => deck_kinds::LAUNCH_APP,
            Self::RunCommand { .. } => deck_kinds::RUN_COMMAND,
            Self::AppGroup { .. } => deck_kinds::APP_GROUP,
            Self::RestartPc => deck_kinds::RESTART_PC,
            Self::ShutDownPc => deck_kinds::SHUT_DOWN_PC,
            Self::Macro { .. } => deck_kinds::MACRO,
            Self::Toggle { .. } => deck_kinds::TOGGLE,
        }
    }

    /// Whether this action requires the per-device `commands` toggle.
    pub fn requires_commands_toggle(&self) -> bool {
        match self {
            Self::RunCommand { .. } => true,
            Self::Macro { steps } => steps.iter().any(|s| s.action.requires_commands_toggle()),
            Self::Toggle { on, off } => on.requires_commands_toggle() || off.requires_commands_toggle(),
            _ => false,
        }
    }

    /// Whether it can be one step of a macro, or one side of a toggle.
    pub fn fits_in_macro(&self) -> bool {
        !matches!(
            self,
            Self::Macro { .. } | Self::Toggle { .. } | Self::RestartPc | Self::ShutDownPc | Self::Touchpad
        )
    }

    /// Validates action parameters.
    pub fn is_valid(&self) -> bool {
        match self {
            Self::MediaPlayPause
            | Self::MediaNext
            | Self::MediaPrevious
            | Self::VolumeUp
            | Self::VolumeDown
            | Self::VolumeMute
            | Self::MicMute
            | Self::LockPc
            | Self::ScreenOff
            | Self::ShowDesktop
            | Self::SwitchWindow
            | Self::Screenshot
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::MagnifierOff
            | Self::Touchpad
            | Self::RestartPc
            | Self::ShutDownPc => true,
            Self::Macro { steps } => {
                (1..=MAX_MACRO_STEPS).contains(&steps.len())
                    && steps.iter().all(|s| {
                        s.action.fits_in_macro() && s.action.is_valid() && s.delay_ms <= MAX_MACRO_DELAY_MS
                    })
                    && steps.iter().map(|s| s.delay_ms).sum::<u32>() <= MAX_MACRO_TOTAL_DELAY_MS
            }
            Self::Toggle { on, off } => {
                on.fits_in_macro() && on.is_valid() && off.fits_in_macro() && off.is_valid()
            }
            Self::Shortcut { key, mods } => is_valid_shortcut(key, mods),
            Self::OpenUrl { url } => is_valid_http_url(url),
            Self::TypeText { text } => is_valid_snippet(text),
            Self::LaunchApp { path } => is_valid_app_path(path),
            Self::RunCommand { command } => is_valid_command(command),
            Self::AppGroup { group } => is_valid_deck_id(group),
        }
    }

    /// Short human-readable summary for the PC's Deck editor.
    pub fn summary(&self) -> String {
        match self {
            Self::MediaPlayPause => "Play or pause media".into(),
            Self::MediaNext => "Next track".into(),
            Self::MediaPrevious => "Previous track".into(),
            Self::VolumeUp => "Volume up".into(),
            Self::VolumeDown => "Volume down".into(),
            Self::VolumeMute => "Mute or unmute speakers".into(),
            Self::MicMute => "Mute or unmute microphone".into(),
            Self::LockPc => "Lock this PC".into(),
            Self::ScreenOff => deck_kinds::default_label(self.kind()).into(),
            Self::ShowDesktop => "Show desktop (Win+D)".into(),
            Self::SwitchWindow => "Switch window (Alt+Tab)".into(),
            Self::Screenshot => "Take screenshot (Win+Shift+S)".into(),
            Self::ZoomIn => "Zoom in with the magnifier".into(),
            Self::ZoomOut => "Zoom out with the magnifier".into(),
            Self::MagnifierOff => "Turn the magnifier off".into(),
            Self::Touchpad => "Open a touchpad on the phone".into(),
            Self::RestartPc => "Restart this PC".into(),
            Self::ShutDownPc => "Shut down this PC".into(),
            Self::Macro { steps } => {
                steps.iter().map(|s| s.action.summary()).collect::<Vec<_>>().join(", then ")
            }
            Self::Toggle { on, off } => format!("On: {}. Off: {}", on.summary(), off.summary()),
            Self::Shortcut { key, mods } => format_shortcut(key, mods),
            Self::OpenUrl { url } => url.clone(),
            Self::AppGroup { .. } => "Open an app group".into(),
            Self::TypeText { text } => {
                let single: String =
                    text.chars().map(|c| if c == '\n' || c == '\t' { ' ' } else { c }).collect();
                let mut chars = single.chars();
                let head: String = chars.by_ref().take(32).collect();
                if chars.next().is_some() { format!("{head}…") } else { head }
            }
            Self::LaunchApp { path } => Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| path.clone()),
            Self::RunCommand { command } => {
                let mut chars = command.trim().chars();
                let head: String = chars.by_ref().take(32).collect();
                if chars.next().is_some() { format!("{head}…") } else { head }
            }
        }
    }
}

pub(crate) mod backlights;
mod layout;
pub(crate) mod outputs;
mod validate;
pub(crate) mod watched;

pub use backlights::{PC_BRIGHTNESS, PcBacklight};
pub use layout::*;
pub use outputs::{PC_AUDIO_OUTPUTS, PcOutput};
pub use validate::*;

/// Tile pictures by ID.
type Images = HashMap<String, Arc<Vec<u8>>>;

/// This PC's Deck layout and live state (sent to newly connected phones) and
/// the latest layout and state received from each connected PC.
pub(crate) struct Current {
    local_layout: Mutex<DeckLayout>,
    local_state: Mutex<DeckState>,
    peer_layouts: Mutex<HashMap<DeviceId, DeckLayout>>,
    peer_states: Mutex<HashMap<DeviceId, DeckState>>,
    /// This PC's tile pictures, by ID, for phones that ask.
    local_images: Mutex<Images>,
    /// Each connected PC's tile pictures this phone has, by ID.
    peer_images: Mutex<HashMap<DeviceId, Images>>,
    /// The PCs whose pictures are being fetched, by the session they're fetched over: one
    /// fetch each, which takes on what a newer layout names.
    fetching: Mutex<HashMap<DeviceId, u64>>,
    /// This PC's audio outputs with their volumes, for the phones that look (#1731).
    pub(crate) outputs: Arc<watched::State<outputs::Outputs>>,
    /// This PC's screens with their brightness, for the phones that look.
    pub(crate) backlights: Arc<watched::State<backlights::Backlights>>,
}

impl Default for Current {
    fn default() -> Self {
        Self {
            local_layout: Mutex::new(DeckLayout::default_layout()),
            local_state: Mutex::new(DeckState::default()),
            peer_layouts: Mutex::new(HashMap::new()),
            peer_states: Mutex::new(HashMap::new()),
            local_images: Mutex::new(HashMap::new()),
            peer_images: Mutex::new(HashMap::new()),
            fetching: Mutex::new(HashMap::new()),
            outputs: Arc::default(),
            backlights: Arc::default(),
        }
    }
}

impl Current {
    /// Replaces this PC's tile pictures; those that aren't small PNGs are
    /// left out. Their IDs are worked out here.
    pub fn set_local_images(&self, images: Vec<Vec<u8>>) {
        let images = images
            .into_iter()
            .filter(|png| deck_image::is_valid_png(png))
            .map(|png| (image_id(&png), Arc::new(png)))
            .collect();
        *self.local_images.lock().unwrap_or_else(|e| e.into_inner()) = images;
    }

    pub fn local_image(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.local_images.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }

    pub fn peer_image(&self, peer: &DeviceId, id: &str) -> Option<Arc<Vec<u8>>> {
        self.peer_images.lock().unwrap_or_else(|e| e.into_inner()).get(peer)?.get(id).cloned()
    }

    fn set_peer_image(&self, peer: DeviceId, id: String, png: Vec<u8>) {
        self.peer_images
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(peer)
            .or_default()
            .insert(id, Arc::new(png));
    }

    /// Keeps only the pictures `layout` names; the IDs it names that this
    /// phone doesn't have yet.
    fn missing_peer_images(&self, peer: DeviceId, layout: &DeckLayout) -> Vec<String> {
        let wanted = image_ids(layout);
        let mut all = self.peer_images.lock().unwrap_or_else(|e| e.into_inner());
        let have = all.entry(peer).or_default();
        have.retain(|id, _| wanted.contains(id));
        let mut missing: Vec<String> = wanted.into_iter().filter(|id| !have.contains_key(id)).collect();
        missing.sort();
        missing
    }

    /// Whether a fetch over the session `epoch` starts now: none runs over it yet.
    fn start_fetching(&self, peer: DeviceId, epoch: u64) -> bool {
        self.fetching.lock().unwrap_or_else(|e| e.into_inner()).insert(peer, epoch) != Some(epoch)
    }

    /// The next picture to fetch from `peer` that isn't in `tried`, by its layout as it is
    /// now. With none left the fetch over `epoch` is over: a layout that comes after this
    /// starts another.
    fn next_to_fetch(&self, peer: DeviceId, epoch: u64, tried: &mut HashSet<String>) -> Option<String> {
        let mut fetching = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
        let next = self.peer_layout(&peer).and_then(|layout| {
            let missing = self.missing_peer_images(peer, &layout);
            tried.retain(|id| missing.contains(id));
            missing.into_iter().find(|id| !tried.contains(id))
        });
        match &next {
            Some(id) => {
                tried.insert(id.clone());
            }
            None => stop_fetching(&mut fetching, &peer, epoch),
        }
        next
    }

    fn end_fetching(&self, peer: &DeviceId, epoch: u64) {
        stop_fetching(&mut self.fetching.lock().unwrap_or_else(|e| e.into_inner()), peer, epoch);
    }

    pub fn local_layout(&self) -> DeckLayout {
        self.local_layout.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_local_layout(&self, layout: DeckLayout) -> bool {
        let mut guard = self.local_layout.lock().unwrap_or_else(|e| e.into_inner());
        if *guard == layout {
            false
        } else {
            *guard = layout;
            true
        }
    }

    pub fn local_state(&self) -> DeckState {
        self.local_state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_local_state(&self, state: DeckState) -> bool {
        let mut guard = self.local_state.lock().unwrap_or_else(|e| e.into_inner());
        if *guard == state {
            false
        } else {
            *guard = state;
            true
        }
    }

    pub fn peer_layout(&self, peer: &DeviceId) -> Option<DeckLayout> {
        self.peer_layouts.lock().unwrap_or_else(|e| e.into_inner()).get(peer).cloned()
    }

    pub fn set_peer_layout(&self, peer: DeviceId, layout: DeckLayout) {
        self.peer_layouts.lock().unwrap_or_else(|e| e.into_inner()).insert(peer, layout);
    }

    pub fn peer_state(&self, peer: &DeviceId) -> Option<DeckState> {
        self.peer_states.lock().unwrap_or_else(|e| e.into_inner()).get(peer).cloned()
    }

    pub fn set_peer_state(&self, peer: DeviceId, state: DeckState) {
        self.peer_states.lock().unwrap_or_else(|e| e.into_inner()).insert(peer, state);
    }

    pub fn remove_peer(&self, peer: &DeviceId) {
        self.peer_layouts.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
        self.peer_states.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
        self.outputs.remove_peer(peer);
        self.backlights.remove_peer(peer);
    }

    /// `peer` isn't paired any more: its tile pictures go too, which are kept for the next
    /// connection otherwise.
    pub fn forget_peer(&self, peer: &DeviceId) {
        self.remove_peer(peer);
        self.peer_images.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
    }
}

impl Shared {
    fn offers_deck(&self) -> bool {
        self.we_offer(DECK_ACTIONS)
    }

    fn offers_pc_audio(&self) -> bool {
        self.we_offer(PC_AUDIO)
    }

    fn offers_pc_radios(&self) -> bool {
        self.we_offer(PC_RADIOS)
    }

    /// Whether `peer` gets the Deck: a phone, with the Deck or this PC's
    /// controls on for it. Its layout goes out before pressing is allowed, as
    /// the first press is what asks.
    fn deck_allowed(&self, peer: &DeviceId) -> bool {
        self.takes_message(peer, types::DECK_PRESS)
            && (self.toggle_on(peer, INPUT_TOGGLE) || self.toggle_on(peer, crate::actions::POWER_TOGGLE))
    }

    /// Sends this PC's Deck layout and live state to `session` if this device
    /// offers `deck.actions` or `pc.audio`.
    pub(crate) async fn send_deck(&self, session: &Arc<Session>) {
        if !self.deck_allowed(&session.peer) {
            return;
        }
        if self.offers_deck() {
            let layout = self.deck.local_layout();
            if let Ok(env) = Envelope::new(types::DECK_LAYOUT, &layout) {
                let _ = session.send(env).await;
            }
        }
        if self.offers_deck() || self.offers_pc_audio() {
            let state = self.deck.local_state();
            if let Ok(env) = Envelope::new(types::DECK_STATE, &state) {
                let _ = session.send(env).await;
            }
        }
    }

    /// Updates this PC's Deck layout and sends it to connected peers.
    pub(crate) async fn set_deck_layout(&self, layout: DeckLayout) -> Result<()> {
        let clean = layout.sanitized().ok_or_else(|| Error::Protocol("invalid deck layout".into()))?;
        self.deck.set_local_layout(clean.clone());
        if self.offers_deck()
            && let Ok(env) = Envelope::new(types::DECK_LAYOUT, &clean)
        {
            for session in self.live_sessions() {
                if self.deck_allowed(&session.peer) {
                    let _ = session.send(env.clone()).await;
                }
            }
        }
        Ok(())
    }

    /// Updates this PC's live Deck state and sends it to connected peers when
    /// it changed.
    pub(crate) async fn set_deck_state(&self, state: DeckState) -> Result<()> {
        let clean = state.sanitized().ok_or_else(|| Error::Protocol("invalid deck state".into()))?;
        let changed = self.deck.set_local_state(clean.clone());
        if changed
            && (self.offers_deck() || self.offers_pc_audio())
            && let Ok(env) = Envelope::new(types::DECK_STATE, &clean)
        {
            for session in self.live_sessions() {
                if self.deck_allowed(&session.peer) {
                    let _ = session.send(env.clone()).await;
                }
            }
        }
        Ok(())
    }
}

/// Answers a phone's `deck.image`: the picture, to a phone the layout goes to.
fn serve_image(shared: &Shared, peer: &DeviceId, id: &str) -> Envelope {
    if !shared.offers_deck() {
        return Envelope::error(ErrorCode::Unsupported, "no Deck here");
    }
    if !shared.deck_allowed(peer) {
        return Envelope::error(ErrorCode::Denied, "the Deck is turned off for this device");
    }
    match shared.deck.local_image(id) {
        Some(png) => {
            Envelope::new(types::DECK_IMAGE_DATA, &DeckImage { id: id.to_owned(), png: png.to_vec() })
                .unwrap_or_else(|_| Envelope::error(ErrorCode::Internal, "can't send the picture"))
        }
        None => Envelope::error(ErrorCode::NotFound, "no such picture"),
    }
}

/// Unless a newer session's fetch took its place.
fn stop_fetching(fetching: &mut HashMap<DeviceId, u64>, peer: &DeviceId, epoch: u64) {
    if fetching.get(peer) == Some(&epoch) {
        fetching.remove(peer);
    }
}

/// Phone side: gets the pictures a PC's layout names that this phone doesn't
/// have, one by one and each once, also those of a layout that comes meanwhile.
/// Then it tells the app the layout again so it shows them. A picture that
/// doesn't match its ID, or isn't a small PNG, is dropped: the tile keeps its
/// icon.
async fn fetch_images(shared: Arc<Shared>, session: Arc<Session>) {
    let peer = session.peer;
    let mut got = false;
    let mut tried = HashSet::new();
    while let Some(id) = shared.deck.next_to_fetch(peer, session.epoch, &mut tried) {
        let Ok(env) = Envelope::new(types::DECK_IMAGE, &DeckImageGet { id: id.clone() }) else { continue };
        let reply = match session.request(env, REQUEST_TIMEOUT).await {
            Ok(reply) => reply,
            Err(error) => {
                tracing::debug!(%error, "deck picture not fetched");
                if !session.is_alive() {
                    shared.deck.end_fetching(&peer, session.epoch);
                    return;
                }
                continue;
            }
        };
        let Ok(image) = reply.expect_body::<DeckImage>(types::DECK_IMAGE_DATA) else { continue };
        if image.id == id && deck_image::is_valid_png(&image.png) && image_id(&image.png) == id {
            shared.deck.set_peer_image(peer, id, image.png);
            got = true;
        } else {
            tracing::debug!("a deck picture didn't match its ID; the tile keeps its icon");
        }
    }
    if got && let Some(layout) = shared.deck.peer_layout(&peer) {
        shared.emit(NodeEvent::DeckLayout { device: peer, layout });
    }
}

/// Asks a paired PC to run the action bound to `tile` (`deck.press`).
pub(crate) async fn press(shared: &Arc<Shared>, session: &Arc<Session>, tile: String) -> Result<()> {
    let req = DeckPress { tile };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid deck tile ID".into()));
    }
    let peer_caps = shared.store.get_peer(&session.peer)?.map(|p| p.caps).unwrap_or_default();
    if !peer_caps.contains(DECK_ACTIONS) {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::DECK_PRESS, &req)?;
    session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Asks a paired PC to change its master speaker volume (`0..=100`) and/or mute
/// state (`pc.audio.set`). `keys`: the phone's volume buttons asked for it (#643).
pub(crate) async fn set_pc_audio(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    volume: Option<u8>,
    muted: Option<bool>,
    keys: bool,
) -> Result<()> {
    send_pc_audio(shared, session, PcAudioSet { volume, muted, output: None, keys }).await
}

/// Asks a paired PC to make one of its `output_devices` its default audio
/// output (`pc.audio.set { output }`).
pub(crate) async fn set_pc_audio_output(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    output: String,
) -> Result<()> {
    send_pc_audio(
        shared,
        session,
        PcAudioSet { volume: None, muted: None, output: Some(output), keys: false },
    )
    .await
}

async fn send_pc_audio(shared: &Arc<Shared>, session: &Arc<Session>, req: PcAudioSet) -> Result<()> {
    if !req.is_valid() {
        return Err(Error::Protocol("invalid PC audio request".into()));
    }
    let peer_caps = shared.store.get_peer(&session.peer)?.map(|p| p.caps).unwrap_or_default();
    if !peer_caps.contains(PC_AUDIO) && !peer_caps.contains(DECK_ACTIONS) {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::PC_AUDIO_SET, &req)?;
    session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// How long a PC may take to switch a radio: an adapter that was off comes back slowly.
const RADIO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Asks a paired PC to turn its Wi-Fi and/or Bluetooth on or off (`pc.radio.set`, #636).
pub(crate) async fn set_pc_radio(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    wifi: Option<bool>,
    bluetooth: Option<bool>,
) -> Result<()> {
    let req = PcRadioSet { wifi, bluetooth };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid PC radio request".into()));
    }
    let peer_caps = shared.store.get_peer(&session.peer)?.map(|p| p.caps).unwrap_or_default();
    if !peer_caps.contains(PC_RADIOS) {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::PC_RADIO_SET, &req)?;
    session.request(env, RADIO_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Handles `deck.layout`, `deck.state`, `deck.press`, `pc.audio.set`,
/// `pc.radio.set` and the PC's outputs ([`outputs`]).
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::DECK_LAYOUT => {
            let layout: DeckLayout = env.body()?;
            if let Some(clean) = layout.sanitized() {
                shared.deck.set_peer_layout(peer, clean.clone());
                let missing = shared.deck.missing_peer_images(peer, &clean);
                shared.emit(NodeEvent::DeckLayout { device: peer, layout: clean });
                if !missing.is_empty() && shared.deck.start_fetching(peer, session.epoch) {
                    tokio::spawn(fetch_images(shared.clone(), session.clone()));
                }
            }
        }
        types::DECK_IMAGE => {
            let reply = match env.body::<DeckImageGet>() {
                Ok(req) if req.is_valid() => serve_image(shared, &peer, &req.id),
                _ => Envelope::error(ErrorCode::BadMessage, "invalid deck.image body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::DECK_STATE => {
            let state: DeckState = env.body()?;
            if let Some(clean) = state.sanitized() {
                shared.deck.set_peer_state(peer, clean.clone());
                shared.emit(NodeEvent::DeckState { device: peer, state: clean });
            }
        }
        types::DECK_PRESS => {
            let req: DeckPress = env.body()?;
            let reply = run_press(shared, &peer, req).await;
            session.send(reply.reply_to(env.id)).await?;
        }
        types::PC_AUDIO_SET => {
            let reply = match env.body::<PcAudioSet>() {
                Ok(req) => run_pc_audio_set(shared, &peer, req).await,
                Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid pc.audio.set body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::PC_RADIO_SET => {
            let reply = match env.body::<PcRadioSet>() {
                Ok(req) => run_pc_radio_set(shared, &peer, req).await,
                Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid pc.radio.set body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        _ => {
            return Ok(outputs::handle(shared, session, env).await?
                || backlights::handle(shared, session, env).await?);
        }
    }
    Ok(true)
}

/// `pc.audio.set` volume values that mean "start" and "stop playing this PC's audio on the
/// phone" (Use phone as speaker), outside the 0..=100 volume range.
pub const PHONE_SPEAKER_ON: u8 = 201;
pub const PHONE_SPEAKER_OFF: u8 = 200;

async fn run_pc_audio_set(shared: &Arc<Shared>, peer: &DeviceId, req: PcAudioSet) -> Envelope {
    if !req.is_valid() {
        return Envelope::error(ErrorCode::BadMessage, "invalid volume or mute");
    }
    if !shared.offers_pc_audio() && !shared.offers_deck() {
        return Envelope::error(ErrorCode::Unsupported, "PC audio control is not supported here");
    }
    let is_phone_speaker_toggle = req.volume.is_some_and(|v| v == PHONE_SPEAKER_OFF || v == PHONE_SPEAKER_ON)
        && req.muted.is_none()
        && req.output.is_none();
    // Playing this PC's sound on a phone shares what the PC plays, so it
    // needs that phone's media permission. Stopping is always allowed.
    if is_phone_speaker_toggle
        && req.volume == Some(PHONE_SPEAKER_ON)
        && !shared.toggle_on(peer, crate::media::TOGGLE)
    {
        return Envelope::error(ErrorCode::Denied, "media is turned off for this device");
    }
    if !is_phone_speaker_toggle
        && !shared.toggle_on(peer, crate::actions::POWER_TOGGLE)
        && !shared.toggle_on(peer, INPUT_TOGGLE)
    {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    let platform = shared.platform.clone();
    let from = *peer;
    let vol = req.volume;
    let muted = req.muted;
    let output = req.output.clone();
    // The phone's volume buttons, not the phone speaker switch.
    let keys = req.keys && !is_phone_speaker_toggle;
    let ran = tokio::task::spawn_blocking(move || {
        if keys {
            platform.set_pc_audio_by_keys(&from, vol, muted)?;
        } else if vol.is_some() || muted.is_some() {
            platform.set_pc_audio(&from, vol, muted)?;
        }
        match &output {
            Some(id) => platform.set_pc_audio_output(&from, id),
            None => Ok(()),
        }
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    match ran {
        Ok(()) => {
            if !is_phone_speaker_toggle {
                let mut state = shared.deck.local_state();
                if let Some(id) = &req.output {
                    for device in &mut state.output_devices {
                        device.is_default = device.id == *id;
                    }
                }
                if let Some(v) = vol
                    && v <= 100
                {
                    state.volume = v;
                }
                if let Some(m) = muted {
                    state.muted = m;
                }
                let _ = shared.set_deck_state(state).await;
                // The list of outputs says it too, where a phone looks at it.
                outputs::changed(shared);
            }
            Envelope::empty(types::OK)
        }
        Err(reason) => {
            tracing::warn!(reason, "pc.audio.set failed");
            Envelope::error(ErrorCode::Internal, "failed")
        }
    }
}

/// Turns this PC's radios on or off for a phone, with the same permission
/// as its volume: PC actions or remote input on for that phone.
async fn run_pc_radio_set(shared: &Arc<Shared>, peer: &DeviceId, req: PcRadioSet) -> Envelope {
    if !req.is_valid() {
        return Envelope::error(ErrorCode::BadMessage, "nothing to turn on or off");
    }
    if !shared.offers_pc_radios() {
        return Envelope::error(ErrorCode::Unsupported, "this PC can't switch its radios");
    }
    if !shared.toggle_on(peer, crate::actions::POWER_TOGGLE) && !shared.toggle_on(peer, INPUT_TOGGLE) {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    let platform = shared.platform.clone();
    let from = *peer;
    let (wifi, bluetooth) = (req.wifi, req.bluetooth);
    let ran = tokio::task::spawn_blocking(move || platform.set_pc_radio(&from, wifi, bluetooth))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    match ran {
        Ok(()) => {
            let mut state = shared.deck.local_state();
            state.wifi = wifi.or(state.wifi);
            state.bluetooth = bluetooth.or(state.bluetooth);
            let _ = shared.set_deck_state(state).await;
            Envelope::empty(types::OK)
        }
        Err(reason) => {
            tracing::warn!(reason, "pc.radio.set failed");
            Envelope::error(ErrorCode::Internal, "failed")
        }
    }
}

async fn run_press(shared: &Arc<Shared>, peer: &DeviceId, req: DeckPress) -> Envelope {
    if !req.is_valid() {
        return Envelope::error(ErrorCode::BadMessage, "invalid tile ID");
    }
    if !shared.offers_deck() {
        return Envelope::error(ErrorCode::Unsupported, "deck actions are not supported here");
    }
    if !shared.toggle_on(peer, INPUT_TOGGLE) {
        let first_time = shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(*peer);
        if first_time {
            shared.emit(NodeEvent::RemoteInputRequested { device: *peer });
        }
        return Envelope::error(ErrorCode::Denied, "remote input is turned off for this device");
    }
    let layout = shared.deck.local_layout();
    let Some(tile) = layout.tile(&req.tile).cloned() else {
        return Envelope::error(ErrorCode::NotFound, "unknown tile");
    };
    if (tile.kind == deck_kinds::RUN_COMMAND || tile.needs_commands)
        && !shared.toggle_on(peer, COMMANDS_TOGGLE)
    {
        return Envelope::error(ErrorCode::Denied, "commands are turned off for this device");
    }
    let platform = shared.platform.clone();
    let from = *peer;
    let id = tile.id;
    let ran = tokio::task::spawn_blocking(move || platform.deck_press(&from, &id))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    match ran {
        Ok(()) => Envelope::empty(types::OK),
        Err(reason) => {
            tracing::warn!(reason, "deck action failed");
            Envelope::error(ErrorCode::Internal, "failed")
        }
    }
}

#[cfg(test)]
mod tests;
