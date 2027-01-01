// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! PC-owned Deck configuration, live state syncing, and action execution
//! (`docs/protocol/deck.md`).

use crate::i18n::tr;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use nectarlink_core::{
    DeckAction, DeckConfig, DeckLayout, DeckPageConfig, DeckState, DeckTileConfig, DeviceId, KeyMod,
    deck_colors, deck_icons, deck_kinds,
};

use crate::{core_host, deck_images, links, platform, state::Changes};

const FILE_NAME: &str = "deck.json";
/// How often Wi-Fi and Bluetooth are looked at for a change made on the PC.
#[cfg(not(target_os = "macos"))]
const RADIO_CHECK: Duration = Duration::from_secs(5);
/// How often the screens' brightness is looked at for a change made on the PC,
/// while a phone shows it.
const BRIGHTNESS_CHECK: Duration = Duration::from_secs(2);
/// How often the session's lock state is looked at while a phone is connected.
const LOCK_CHECK: Duration = Duration::from_secs(5);
/// Follow-up interval after a lock/unlock notification or lock command.
const LOCK_FOLLOW_UP_EVERY: Duration = Duration::from_millis(400);
/// How long to follow up after a reported lock or unlock before settling back to [`LOCK_CHECK`].
const LOCK_FOLLOW_UP_FOR: Duration = Duration::from_secs(4);

struct RuntimeState {
    config: DeckConfig,
    state: DeckState,
    path: Option<PathBuf>,
    last_mtime: Option<SystemTime>,
    /// The user's layout couldn't be read, so the default shows. It isn't
    /// saved over; it's read again before the first edit.
    unread: bool,
}

static DECK: Mutex<Option<RuntimeState>> = Mutex::new(None);
static MEDIA_PLAYING: AtomicBool = AtomicBool::new(false);
static HAS_MEDIA_SESSION: AtomicBool = AtomicBool::new(false);
static PAGE_ACTIVE: AtomicBool = AtomicBool::new(false);
static PAGE_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static LOCK_CHANGED: AtomicBool = AtomicBool::new(false);
static LOCK_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn sample_live_state() -> DeckState {
    let (volume, muted) = platform::audio::speaker_state().unwrap_or((50, false));
    let mic_muted = platform::audio::mic_muted();
    let playing = MEDIA_PLAYING.load(Ordering::Relaxed);
    let (wifi, bluetooth) = platform::radios::read();
    let locked = platform::session_lock_state();
    let mut output_devices = output_devices();
    if crate::pc_audio_stream::is_enabled() {
        output_devices.push(nectarlink_core::AudioOutputDevice {
            id: "nectarlink:phone_speaker".to_owned(),
            name: "Phone speaker (NectarLink)".to_owned(),
            is_default: false,
        });
    }
    DeckState {
        volume,
        muted,
        mic_muted,
        playing,
        output_devices,
        toggles_on: Vec::new(),
        wifi,
        bluetooth,
        locked,
    }
}

/// This PC's outputs as phones list them, the default one first.
fn output_devices() -> Vec<nectarlink_core::AudioOutputDevice> {
    // On a Mac, `output_devices` is only "the default output", for sounds
    // played there; phones get the real ones.
    #[cfg(target_os = "macos")]
    {
        let mut devices: Vec<_> = platform::audio::outputs()
            .into_iter()
            .map(|o| nectarlink_core::AudioOutputDevice { id: o.id, name: o.name, is_default: o.is_default })
            .collect();
        if !devices.is_empty() {
            devices.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.cmp(&b.name)));
            return devices;
        }
    }
    platform::audio::output_devices()
}

/// This PC's outputs with each one's own volume, for a phone that looks at
/// them (`Platform::pc_outputs`, #1731). By name, so the list stays as it is
/// when another one becomes the default.
pub fn outputs() -> Vec<nectarlink_core::PcOutput> {
    let mut outputs = platform::audio::outputs();
    outputs.sort_by_cached_key(|o| (o.name.to_lowercase(), o.id.clone()));
    outputs
}

/// Notes that this PC's session was locked or unlocked so connected phones get
/// the updated `deck.state` right away (#1341).
pub fn session_lock_changed() {
    LOCK_CHANGED.store(true, Ordering::Release);
    LOCK_WAKE.notify_one();
}

fn next_lock_check(follow_up_until: Option<Instant>, now: Instant) -> Duration {
    match follow_up_until {
        Some(until) if now < until => LOCK_CHECK.min(LOCK_FOLLOW_UP_EVERY),
        _ => LOCK_CHECK,
    }
}

/// Immediately re-samples and broadcasts `deck.state` to connected phones when
/// the core node is running.
pub fn broadcast_live_state() {
    if core_host::node().is_some() {
        core_host::spawn(async {
            refresh_live_state().await;
        });
    }
}

/// Marks whether the desktop Deck page is currently visible so idle background
/// polling can pause when no paired device is online.
pub fn set_page_active(active: bool) {
    let prev = PAGE_ACTIVE.swap(active, Ordering::Relaxed);
    if active && !prev {
        PAGE_WAKE.notify_waiters();
        core_host::spawn(async {
            reload_from_disk_if_modified();
            refresh_live_state().await;
        });
    }
}

/// Loads `deck.json` from `data_dir` and starts the background poller that
/// keeps speaker volume, microphone mute, output devices, and external
/// `deck.json` edits in sync.
pub fn init(data_dir: &Path) {
    let path = data_dir.join(FILE_NAME);
    if !path.exists() {
        let default = DeckConfig::default_deck();
        let _ = default.save(&path);
    }
    let mut mtime = file_mtime(&path);
    let read = load_config(&path, &mut mtime);
    let unread = read.is_none();
    if unread {
        // So a later look at the file finds it new.
        mtime = None;
    }
    let config = read.unwrap_or_else(DeckConfig::default_deck);
    let initial_state = DeckState {
        volume: 50,
        muted: false,
        mic_muted: Some(false),
        playing: false,
        output_devices: Vec::new(),
        toggles_on: config.toggles_on_list(),
        wifi: None,
        bluetooth: None,
        locked: None,
    };
    let wire_layout = phone_layout(&config, platform::shell::can_screen_off());
    {
        let mut guard = lock(&DECK);
        *guard =
            Some(RuntimeState { config, state: initial_state, path: Some(path), last_mtime: mtime, unread });
    }
    core_host::host().hub.update(|_| Changes::DECK);

    core_host::spawn(async move {
        let mut sampled = tokio::task::spawn_blocking(sample_live_state).await.unwrap_or(DeckState {
            volume: 50,
            muted: false,
            mic_muted: Some(false),
            playing: false,
            output_devices: Vec::new(),
            toggles_on: Vec::new(),
            wifi: None,
            bluetooth: None,
            locked: None,
        });
        {
            let mut guard = lock(&DECK);
            if let Some(rt) = guard.as_mut() {
                sampled.toggles_on = rt.config.toggles_on_list();
                rt.state = sampled.clone();
            }
        }
        core_host::host().hub.update(|_| Changes::DECK);
        if let Some(node) = core_host::wait_for_node().await {
            node.set_deck_images(images_for(&wire_layout).await);
            let _ = node.set_deck_layout(wire_layout).await;
            let _ = node.set_deck_state(sampled).await;
        }
        // Windows reports audio changes as they happen; the poll only
        // picks up edits to deck.json while the Deck page is open.
        platform::audio::watch(|| {
            // On a Mac what's held goes by the default output, whichever it is.
            #[cfg(not(target_os = "macos"))]
            crate::speakers::devices_changed();
            crate::call_audio::outputs_changed();
            #[cfg(windows)]
            crate::phone_mic::devices_changed();
            core_host::spawn(refresh_live_state());
            // A phone that looks at the outputs hears of it too (#1731).
            if let Some(node) = core_host::node() {
                node.pc_outputs_changed();
            }
        });
        // Wi-Fi and Bluetooth switched on the PC itself, now and then (#636):
        // only while someone can see them (the Deck page, or a phone's Deck).
        // macOS doesn't report the radios yet, so nothing to look at there.
        #[cfg(not(target_os = "macos"))]
        core_host::spawn(async {
            loop {
                // Registered before the page is looked at: opening it meanwhile still wakes this.
                let page_wake = PAGE_WAKE.notified();
                tokio::pin!(page_wake);
                page_wake.as_mut().enable();
                if !PAGE_ACTIVE.load(Ordering::Relaxed) && !core_host::has_online_device() {
                    tokio::select! {
                        () = &mut page_wake => {}
                        () = core_host::wait_for_online_device() => {}
                    }
                    continue;
                }
                // At once on the first pass, then every few seconds.
                if let Ok(now) = tokio::task::spawn_blocking(platform::radios::read).await {
                    let known = lock(&DECK).as_ref().map(|rt| (rt.state.wifi, rt.state.bluetooth));
                    if known.is_some_and(|known| known != now) {
                        refresh_live_state().await;
                    }
                }
                tokio::select! {
                    () = tokio::time::sleep(RADIO_CHECK) => {}
                    () = &mut page_wake => {}
                }
            }
        });
        // Session lock state (#1341): wakes immediately on Windows session events or
        // a lock command, and checks periodically while a phone is connected.
        core_host::spawn(async {
            let mut follow_up_until = None;
            loop {
                let wake = LOCK_WAKE.notified();
                tokio::pin!(wake);
                wake.as_mut().enable();
                if !core_host::has_online_device() {
                    follow_up_until = None;
                    tokio::select! {
                        () = &mut wake => {}
                        () = core_host::wait_for_online_device() => {}
                    }
                    continue;
                }
                if LOCK_CHANGED.swap(false, Ordering::AcqRel) {
                    follow_up_until = Some(Instant::now() + LOCK_FOLLOW_UP_FOR);
                }
                if let Ok(now_locked) = tokio::task::spawn_blocking(platform::session_lock_state).await {
                    let known = lock(&DECK).as_ref().map(|rt| rt.state.locked);
                    if known.is_some_and(|known| known != now_locked) {
                        refresh_live_state().await;
                        follow_up_until = None;
                    }
                }
                let wait = next_lock_check(follow_up_until, Instant::now());
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    () = &mut wake => {}
                }
            }
        });
        // Edits to deck.json, while the Deck page is open; asleep while it's closed.
        loop {
            core_host::wait_until(&PAGE_WAKE, || PAGE_ACTIVE.load(Ordering::Relaxed)).await;
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if !PAGE_ACTIVE.load(Ordering::Relaxed) {
                continue;
            }
            reload_from_disk_if_modified();
            refresh_live_state().await;
        }
    });
}

/// The layout in `path`; `None` while something holds the file.
fn load_config(path: &Path, mtime: &mut Option<SystemTime>) -> Option<DeckConfig> {
    let config = DeckConfig::load_if_readable(path)
        .inspect_err(|e| tracing::warn!(error = %e, "can't read deck.json; it's left as it is"))
        .ok()?;
    let Some(migrated) = migrate_tile_ids(&config) else { return Some(config) };
    if file_mtime(path) != *mtime {
        return Some(config);
    }
    // Phones can keep these IDs across connections. Only advertise them once saved.
    if let Err(e) = migrated.save(path) {
        tracing::warn!(error = %e, "failed to save migrated Deck tile IDs");
        return Some(config);
    }
    *mtime = file_mtime(path);
    Some(migrated)
}

fn reload_from_disk_if_modified() {
    let updated_wire = {
        let mut guard = lock(&DECK);
        let Some(rt) = guard.as_mut() else { return };
        let Some(path) = rt.path.as_ref() else { return };
        let mut mtime = file_mtime(path);
        if mtime.is_none() || mtime == rt.last_mtime {
            return;
        }
        let Some(fresh) = load_config(path, &mut mtime) else { return };
        rt.last_mtime = mtime;
        rt.unread = false;
        if fresh == rt.config {
            return;
        }
        rt.config = fresh;
        Some(phone_layout(&rt.config, platform::shell::can_screen_off()))
    };
    if let Some(wire) = updated_wire {
        core_host::host().hub.update(|_| Changes::DECK);
        publish(wire);
    }
}

fn needs_screen_off(action: &DeckAction) -> bool {
    match action {
        DeckAction::ScreenOff => true,
        DeckAction::Macro { steps } => steps.iter().any(|s| needs_screen_off(&s.action)),
        DeckAction::Toggle { on, off } => needs_screen_off(on) || needs_screen_off(off),
        _ => false,
    }
}

// A Deck copied from another PC can contain actions this PC can't run.
// Keep those tiles and their pictures on disk, but don't offer a partial macro or toggle.
fn phone_layout(config: &DeckConfig, can_screen_off: bool) -> DeckLayout {
    let mut layout = config.to_wire_layout();
    if !can_screen_off {
        for page in &mut layout.pages {
            page.tiles.retain(|t| config.tile(&t.id).is_some_and(|tile| !needs_screen_off(&tile.action)));
        }
    }
    layout
}

/// The folder deck.json and the tile pictures are in.
fn data_dir() -> PathBuf {
    lock(&DECK)
        .as_ref()
        .and_then(|rt| rt.path.as_deref()?.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| core_host::host().data_dir.clone())
}

/// The picture IDs the layout's tiles name.
fn named_images(layout: &DeckLayout) -> HashSet<String> {
    layout.pages.iter().flat_map(|p| &p.tiles).filter_map(|t| t.image.clone()).collect()
}

/// The PNGs of the pictures the layout names, read from disk.
async fn images_for(layout: &DeckLayout) -> Vec<Vec<u8>> {
    let ids = named_images(layout);
    let dir = data_dir();
    tokio::task::spawn_blocking(move || deck_images::load(&dir, ids.iter().map(String::as_str)))
        .await
        .unwrap_or_default()
}

/// Gives phones the layout, and first the pictures it names so a phone that
/// asks for one right away gets it.
fn publish(wire: DeckLayout) {
    core_host::spawn(async move {
        if let Some(node) = core_host::node() {
            node.set_deck_images(images_for(&wire).await);
            let _ = node.set_deck_layout(wire).await;
        }
    });
}

/// A `file:` URL for the tile picture `id` when it's on disk, else "".
pub fn image_url(id: &str) -> String {
    deck_images::path(&data_dir(), id)
        .filter(|p| p.is_file())
        .map(|p| crate::icons::file_url(&p))
        .unwrap_or_default()
}

/// Turns a picture file the user chose into a tile picture and keeps it;
/// returns its ID. Slow for big files: call it off the UI thread.
pub fn add_image(file: &Path) -> Result<String, String> {
    let png = deck_images::prepare_file(file)?;
    deck_images::store(&data_dir(), &png).map_err(|e| {
        tracing::warn!(error = %e, "failed to save a deck picture");
        tr!("Deck", "Can't save the picture.")
    })
}

/// Re-reads the PC's speaker and mic states and broadcasts `deck.state` if changed.
pub async fn refresh_live_state() {
    let Ok(mut next) = tokio::task::spawn_blocking(sample_live_state).await else {
        return;
    };
    let changed = {
        let mut guard = lock(&DECK);
        match guard.as_mut() {
            Some(rt) => {
                // Which toggle tiles are on comes from the Deck, not the system.
                next.toggles_on = rt.config.toggles_on_list();
                let changed = rt.state != next;
                if changed {
                    rt.state = next.clone();
                }
                changed
            }
            None => false,
        }
    };
    if changed {
        core_host::host().hub.update(|_| Changes::DECK);
        if let Some(node) = core_host::node() {
            let _ = node.set_deck_state(next).await;
        }
    }
}

fn update_local_media_playing(players: &[nectarlink_core::MediaPlayer]) -> bool {
    HAS_MEDIA_SESSION.store(!players.is_empty(), Ordering::Relaxed);
    let playing = players.iter().any(|p| p.playing);
    MEDIA_PLAYING.swap(playing, Ordering::Relaxed) != playing
}

/// Called by `crate::media::local_changed` when the PC's SMTC media sessions change.
pub fn on_local_media_changed(players: &[nectarlink_core::MediaPlayer]) {
    if update_local_media_playing(players) {
        core_host::spawn(async {
            refresh_live_state().await;
        });
    }
}

/// Returns the current [`DeckConfig`].
pub fn config() -> DeckConfig {
    lock(&DECK).as_ref().map(|rt| rt.config.clone()).unwrap_or_else(DeckConfig::default_deck)
}

/// One tile as it is now, deck.json edits included, for checking what it
/// does just before it runs.
pub fn current_tile(tile_id: &str) -> Option<DeckTileConfig> {
    reload_from_disk_if_modified();
    lock(&DECK).as_ref().and_then(|rt| local_tile(&rt.config, tile_id).cloned())
}

/// Returns the current [`DeckState`].
pub fn state() -> DeckState {
    lock(&DECK).as_ref().map(|rt| rt.state.clone()).unwrap_or_else(sample_live_state)
}

fn commit_config(mutate: impl FnOnce(&mut DeckConfig)) {
    let (wire, dir, pictures) = {
        let mut guard = lock(&DECK);
        let rt = guard.get_or_insert_with(|| RuntimeState {
            config: DeckConfig::default_deck(),
            state: sample_live_state(),
            path: Some(core_host::host().data_dir.join(FILE_NAME)),
            last_mtime: None,
            unread: false,
        });
        if rt.unread
            && let Some(path) = &rt.path
        {
            let mut mtime = file_mtime(path);
            // The edit goes on the user's own layout, not on the default that
            // stood in for it, or nowhere.
            let Some(config) = load_config(path, &mut mtime) else { return };
            rt.config = config;
            rt.last_mtime = mtime;
            rt.unread = false;
        }
        mutate(&mut rt.config);
        if let Some(clean) = rt.config.clone().sanitized() {
            rt.config = clean;
        }
        if let Some(path) = &rt.path {
            if let Err(e) = rt.config.save(path) {
                tracing::warn!(error = %e, "failed to save deck.json");
            }
            rt.last_mtime = file_mtime(path);
        }
        let pictures =
            rt.config.pages.iter().flat_map(|p| &p.tiles).filter_map(|t| t.image.clone()).collect();
        let dir = rt.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        (phone_layout(&rt.config, platform::shell::can_screen_off()), dir, pictures)
    };
    // Pictures no tile names any more go.
    if let Some(dir) = dir
        && !DeckConfig::has_unreadable_entries(&dir.join(FILE_NAME))
    {
        deck_images::prune(&dir, &pictures);
    }
    core_host::host().hub.update(|_| Changes::DECK);
    publish(wire);
}

/// Called when a paired phone presses a Deck tile (`Platform::deck_press`).
/// The core checked the device's toggles against the layout phones have,
/// which can lag an edit of deck.json: a tile that runs a command now is
/// checked again here, as it is about to run.
pub fn handle_press(peer: &DeviceId, tile_id: &str) -> Result<(), String> {
    run_tile(tile_id, Some(peer))
}

/// Whether `peer` may run Deck tiles with shell commands (its `commands` toggle).
fn commands_allowed(peer: &DeviceId) -> bool {
    core_host::node().and_then(|node| node.device_toggles(*peer).ok()).is_some_and(|toggles| {
        toggles.iter().any(|(name, on)| *name == nectarlink_core::DECK_COMMANDS_TOGGLE && *on)
    })
}

/// Called when a paired phone changes the PC's speaker volume and/or mute state
/// (`Platform::set_pc_audio`).
pub fn handle_set_audio(peer: &DeviceId, volume: Option<u8>, muted: Option<bool>) -> Result<(), String> {
    if let Some(level) = volume {
        if level == nectarlink_core::deck::PHONE_SPEAKER_OFF
            || level == nectarlink_core::deck::PHONE_SPEAKER_ON
        {
            let on = level == nectarlink_core::deck::PHONE_SPEAKER_ON;
            // Everything the PC plays, a call's other side too, would go to the
            // phone: one this PC hasn't allowed asks here first. Stopping never asks.
            if on && !crate::settings::pc_audio_phones().contains(&peer.to_string()) {
                core_host::host().hub.update(|s| s.ask(*peer, crate::state::AskKind::Sound, None));
                return Ok(());
            }
            play_on_phone(on.then_some(*peer));
            return Ok(());
        }
        // A level set outright: the next button press counts from it, not
        // from where an earlier run of presses was heading.
        #[cfg(windows)]
        crate::volume_keys::forget_burst();
        platform::audio::set_speaker_volume(level)?;
    }
    if let Some(m) = muted {
        platform::audio::set_speaker_mute(m)?;
    }
    core_host::spawn(async {
        refresh_live_state().await;
    });
    Ok(())
}

/// The same from the phone's volume buttons (#643): on Windows they press the
/// PC's volume keys, so its volume pop-up shows. Elsewhere, or when the keys
/// can't be pressed, the level is set as for the slider.
pub fn handle_set_audio_by_keys(
    peer: &DeviceId,
    volume: Option<u8>,
    muted: Option<bool>,
) -> Result<(), String> {
    // Turning it up would unmute the PC too, and it's muted because the phone
    // plays its sound: only the level changes. Mute by itself still does.
    if volume.is_some() && crate::speakers::muted_for_phone() {
        return handle_set_audio(peer, volume, None);
    }
    #[cfg(windows)]
    if crate::volume_keys::press(volume, muted) {
        // Windows' own volume watch tells the phone where it ends up.
        return Ok(());
    }
    handle_set_audio(peer, volume, muted)
}

/// Plays this PC's sound on `phone`, or stops (`None`), and remembers it, also
/// for the next start.
pub fn play_on_phone(phone: Option<DeviceId>) {
    play_on(phone, phone);
}

/// Plays this PC's sound on `phone` this time: it isn't on again after a restart.
pub fn play_on_phone_once(phone: DeviceId) {
    play_on(Some(phone), None);
}

/// Plays this PC's sound on `phone`, or stops, and saves it as on for `saved`.
fn play_on(phone: Option<DeviceId>, saved: Option<DeviceId>) {
    let on = phone.is_some();
    crate::pc_audio_stream::set_target(phone);
    if on {
        crate::pc_audio_stream::set_enabled(true);
    } else {
        // Silent there now, also for a phone that watches with sound.
        crate::pc_audio_stream::stop();
    }
    let saved = saved.map(|phone| phone.to_string());
    let _ = crate::settings::Settings::update(&core_host::host().data_dir, |s| {
        s.stream_pc_audio_to_phone = saved.is_some();
        s.pc_audio_phone.clone_from(&saved);
    });
    crate::settings::set_saved_pc_audio(saved.is_some(), saved);
    core_host::host().hub.changed(Changes::PREFS);
}

/// Lets `phone` start playing this PC's sound on itself from now on, without asking.
pub fn allow_pc_audio_phone(phone: DeviceId) {
    let id = phone.to_string();
    let mut phones = crate::settings::pc_audio_phones();
    if phones.contains(&id) {
        return;
    }
    phones.push(id);
    crate::settings::set_pc_audio_phones(phones.clone());
    let _ = crate::settings::Settings::update(&core_host::host().data_dir, |s| s.pc_audio_phones = phones);
}

/// Turns this PC's Wi-Fi and/or Bluetooth on or off for a phone
/// (`pc.radio.set`, #636), then sends phones the state it's in.
pub fn handle_set_radio(wifi: Option<bool>, bluetooth: Option<bool>) -> Result<(), String> {
    platform::radios::set(wifi, bluetooth)?;
    core_host::spawn(async {
        refresh_live_state().await;
    });
    Ok(())
}

/// Makes `id`, one of this PC's real output devices, the default output, for a
/// phone (`pc.audio.set { output }`). The phone speaker isn't a device to switch to.
pub fn handle_set_output(id: &str) -> Result<(), String> {
    if !output_devices().iter().any(|d| d.id == id) {
        return Err("no such output device".into());
    }
    platform::audio::set_default_output_device(id)?;
    core_host::spawn(async {
        refresh_live_state().await;
    });
    Ok(())
}

/// Changes the volume and/or mute of `id`, one of [`outputs`], for a phone
/// (`pc.output.set`, #1731). It can be the default one, whose level the Deck shows too.
pub fn handle_set_output_level(id: &str, volume: Option<u8>, muted: Option<bool>) -> Result<(), String> {
    if let Some(level) = volume {
        // As for the PC's own volume: the next button press counts from it.
        #[cfg(windows)]
        crate::volume_keys::forget_burst();
        platform::audio::set_output_volume(id, level)?;
    }
    if let Some(muted) = muted {
        platform::audio::set_output_mute(id, muted)?;
    }
    core_host::spawn(async {
        refresh_live_state().await;
    });
    Ok(())
}

/// A phone shows the brightness of this PC's screens now (`on`), or none does any
/// more. Nothing tells of a change, so it's looked for, and only meanwhile.
pub fn watch_brightness(on: bool) {
    static WATCH: AtomicU64 = AtomicU64::new(0);
    // Each call ends the loop of the one before.
    let watch = WATCH.fetch_add(1, Ordering::AcqRel) + 1;
    if !on {
        return;
    }
    // What a monitor said the last time a phone looked can be long ago.
    platform::brightness::forget();
    core_host::spawn(async move {
        loop {
            tokio::time::sleep(BRIGHTNESS_CHECK).await;
            if WATCH.load(Ordering::Acquire) != watch {
                break;
            }
            if let Some(node) = core_host::node() {
                node.pc_backlights_changed();
            }
        }
    });
}

/// Executes a tile on the PC (including the Deck editor's "Test" button and automations).
pub fn execute_tile(tile_id: &str) -> Result<(), String> {
    run_tile(tile_id, None)
}

fn run_tile(tile_id: &str, peer: Option<&DeviceId>) -> Result<(), String> {
    reload_from_disk_if_modified();
    let (id, needs_commands, action, toggled) = {
        let guard = lock(&DECK);
        let rt = guard.as_ref().ok_or_else(|| "deck not initialized".to_owned())?;
        let tile = match peer {
            Some(_) => rt.config.tile(tile_id),
            None => local_tile(&rt.config, tile_id),
        }
        .ok_or_else(|| format!("unknown tile {tile_id:?}"))?;
        if needs_screen_off(&tile.action) && !platform::shell::can_screen_off() {
            return Err(tr!("Deck", "Turning the screens off isn't available on this PC."));
        }
        let (action, toggled) = match rt.config.toggle_press(&tile.id) {
            Some((action, on_after)) => (action, Some(on_after)),
            None => (tile.action.clone(), None),
        };
        (tile.id.clone(), tile.action.requires_commands_toggle(), action, toggled)
    };
    if let Some(peer) = peer
        && needs_commands
        && !commands_allowed(peer)
    {
        return Err("Deck commands are turned off for this device".to_owned());
    }
    let res = execute_action(&action, peer.copied());
    // A toggle turns over only when its action ran (#640).
    if let (Ok(()), Some(on)) = (&res, toggled) {
        set_toggle(&id, on);
    }
    core_host::spawn(async {
        refresh_live_state().await;
    });
    res
}

/// Notes whether the toggle tile `tile_id` is on, in deck.json too. The
/// layout doesn't change, so phones get only the state.
fn set_toggle(tile_id: &str, on: bool) {
    let mut guard = lock(&DECK);
    let Some(rt) = guard.as_mut() else { return };
    rt.config.set_toggle(tile_id, on);
    if let Some(path) = &rt.path {
        if let Err(e) = rt.config.save(path) {
            tracing::warn!(error = %e, "failed to save deck.json");
        }
        rt.last_mtime = file_mtime(path);
    }
}

fn execute_action(action: &DeckAction, peer: Option<DeviceId>) -> Result<(), String> {
    match action {
        DeckAction::MediaPlayPause => {
            platform::input::press_key("play_pause", &[]);
            if !HAS_MEDIA_SESSION.load(Ordering::Relaxed) {
                let prev = MEDIA_PLAYING.load(Ordering::Relaxed);
                MEDIA_PLAYING.store(!prev, Ordering::Relaxed);
            }
            Ok(())
        }
        DeckAction::MediaNext => {
            platform::input::press_key("next_track", &[]);
            Ok(())
        }
        DeckAction::MediaPrevious => {
            platform::input::press_key("prev_track", &[]);
            Ok(())
        }
        // As with the phone's volume buttons ([`handle_set_audio_by_keys`]).
        DeckAction::VolumeUp if crate::speakers::muted_for_phone() => {
            let (level, _) = platform::audio::speaker_state().ok_or("no speaker device")?;
            platform::audio::set_speaker_volume(level.saturating_add(2).min(100))
        }
        DeckAction::VolumeUp => platform::audio::speaker_volume_up().map(|_| ()),
        DeckAction::VolumeDown => platform::audio::speaker_volume_down().map(|_| ()),
        DeckAction::VolumeMute => platform::audio::toggle_speaker_mute().map(|_| ()),
        DeckAction::MicMute => platform::audio::toggle_mic_mute().map(|_| ()),
        DeckAction::LockPc => platform::shell::lock(),
        DeckAction::ScreenOff => platform::shell::screen_off(),
        DeckAction::ShowDesktop => {
            platform::input::press_key("d", &[KeyMod::Win]);
            Ok(())
        }
        DeckAction::SwitchWindow => {
            platform::input::press_key("tab", &[KeyMod::Alt]);
            Ok(())
        }
        DeckAction::ZoomIn => crate::magnifier::apply(peer, nectarlink_core::MagnifyAction::In),
        DeckAction::ZoomOut => crate::magnifier::apply(peer, nectarlink_core::MagnifyAction::Out),
        DeckAction::MagnifierOff => crate::magnifier::apply(peer, nectarlink_core::MagnifyAction::Off),
        // The phone opens it over its Deck and moves the pointer from there (#1704).
        DeckAction::Touchpad => Err(tr!("Deck", "The touchpad opens on the phone.")),
        DeckAction::Screenshot => {
            #[cfg(target_os = "linux")]
            {
                let _ = platform::shell::take_screenshot();
            }
            #[cfg(not(target_os = "linux"))]
            {
                platform::input::press_key("s", &[KeyMod::Win, KeyMod::Shift]);
            }
            Ok(())
        }
        DeckAction::Shortcut { key, mods } => {
            platform::input::press_key(key, mods);
            Ok(())
        }
        DeckAction::OpenUrl { url } => links::open_here(url),
        DeckAction::TypeText { text } => {
            platform::input::type_text(text);
            Ok(())
        }
        DeckAction::LaunchApp { path } => {
            let expanded = path
                .trim()
                .strip_prefix("~/")
                .and_then(|rest| dirs::home_dir().map(|home| home.join(rest)))
                .unwrap_or_else(|| PathBuf::from(path.trim()));
            platform::shell::launch_app(&expanded)
        }
        DeckAction::RunCommand { command } => {
            if let Some(obs_cmd) = command.trim().strip_prefix("obs:") {
                send_obs_command(obs_cmd.trim())
            } else {
                platform::shell::run_command(command)
            }
        }
        DeckAction::AppGroup { group } => crate::mirror::open_group(group),
        DeckAction::RestartPc => platform::shell::restart(),
        DeckAction::ShutDownPc => platform::shell::shutdown(),
        // Runs through its tile, which knows whether it's on (execute_tile).
        DeckAction::Toggle { .. } => Err("a toggle runs from its tile".into()),
        DeckAction::Macro { steps } => {
            // In the background, so the phone hears back at once: its steps
            // and pauses can take longer than a press waits (#490).
            let steps = steps.clone();
            std::thread::Builder::new()
                .name("deck-macro".into())
                .spawn(move || run_macro(&steps, peer))
                .map(|_| ())
                .map_err(|e| format!("macro: {e}"))
        }
    }
}

/// Runs a macro's steps in order, pausing after each as set. A step that
/// fails is logged and the rest still run, as with keys pressed by hand.
fn run_macro(steps: &[nectarlink_core::deck::MacroStep], peer: Option<DeviceId>) {
    for (i, step) in steps.iter().enumerate() {
        if let Err(e) = execute_action(&step.action, peer) {
            tracing::info!(step = i, kind = step.action.kind(), error = %e, "a macro step didn't run");
        }
        if step.delay_ms > 0 && i + 1 < steps.len() {
            std::thread::sleep(std::time::Duration::from_millis(u64::from(step.delay_ms)));
        }
    }
}

/// Runs an OBS Studio command (`record`, `stream`, `scene:<name>`, ...) from a Deck tile,
/// with the port and password from Settings.
pub fn send_obs_command(obs_cmd: &str) -> Result<(), String> {
    let (port, _) = crate::settings::obs_settings();
    crate::obs::run(obs_cmd, port, crate::settings::obs_password().as_deref())
}

fn next_unique_id(prefix: &str, existing: &[String]) -> String {
    for n in 1..=999 {
        let candidate = format!("{prefix}_{n}");
        if !existing.contains(&candidate) {
            return candidate;
        }
    }
    format!("{prefix}_x")
}

fn new_tile_id(existing: &mut HashSet<String>, legacy_id: Option<&str>) -> String {
    loop {
        let mut uuid: [u8; 16] = rand::random();
        uuid[6] = (uuid[6] & 0x0f) | 0x40;
        uuid[8] = (uuid[8] & 0x3f) | 0x80;
        let uuid = nectarlink_core::beacon::uuid_string(&uuid);
        let id = if let Some(old) = legacy_id { format!("{old}.{uuid}") } else { uuid };
        if existing.insert(id.clone()) {
            return id;
        }
    }
}

fn is_numbered_tile_id(id: &str) -> bool {
    id.strip_prefix("tile_").is_some_and(|suffix| {
        suffix == "x"
            || ((1..=3).contains(&suffix.len())
                && !suffix.starts_with('0')
                && suffix.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Existing Desktop automations and Local API callers can still refer to the ID
/// before migration. Only the exact new ID is accepted from a paired phone.
fn local_tile<'a>(config: &'a DeckConfig, id: &str) -> Option<&'a DeckTileConfig> {
    let exact = config.tile(id);
    if exact.is_some() || !is_numbered_tile_id(id) {
        return exact;
    }
    let mut migrated = config.pages.iter().flat_map(|p| &p.tiles).filter(|tile| {
        tile.id
            .split_once('.')
            .is_some_and(|(old, uuid)| old == id && uuid.len() == 36 && uuid.as_bytes()[14] == b'4')
    });
    let tile = migrated.next()?;
    migrated.next().is_none().then_some(tile)
}

fn migrate_tile_ids(config: &DeckConfig) -> Option<DeckConfig> {
    let mut ids: HashSet<_> = config.pages.iter().flat_map(|p| &p.tiles).map(|t| t.id.clone()).collect();
    if !ids.iter().any(|id| is_numbered_tile_id(id)) {
        return None;
    }
    let mut migrated = config.clone();
    for tile in migrated.pages.iter_mut().flat_map(|p| &mut p.tiles) {
        if is_numbered_tile_id(&tile.id) {
            let id = new_tile_id(&mut ids, Some(&tile.id));
            if migrated.toggles_on.remove(&tile.id) {
                migrated.toggles_on.insert(id.clone());
            }
            tile.id = id;
        }
    }
    Some(migrated)
}

/// Adds a new page and returns its ID.
pub fn add_page(name: &str) -> String {
    let trimmed = name.trim();
    let page_name = if trimmed.is_empty() { "New Page" } else { trimmed };
    let mut created_id = String::new();
    commit_config(|cfg| {
        if cfg.pages.len() >= nectarlink_core::MAX_DECK_PAGES {
            return;
        }
        let ids: Vec<String> = cfg.pages.iter().map(|p| p.id.clone()).collect();
        let id = next_unique_id("page", &ids);
        created_id = id.clone();
        cfg.pages.push(DeckPageConfig { id, name: page_name.to_owned(), tiles: Vec::new() });
    });
    created_id
}

/// Renames an existing page.
pub fn rename_page(page_id: &str, name: &str) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    commit_config(|cfg| {
        if let Some(page) = cfg.pages.iter_mut().find(|p| p.id == page_id) {
            page.name = trimmed.to_owned();
        }
    });
}

/// Removes a page (unless it is the last remaining page).
pub fn remove_page(page_id: &str) {
    commit_config(|cfg| {
        if cfg.pages.len() <= 1 {
            return;
        }
        cfg.pages.retain(|p| p.id != page_id);
    });
}

/// Resets the Deck to the default layout.
pub fn reset_default() {
    commit_config(|cfg| {
        *cfg = DeckConfig::default_deck();
    });
}

/// Moves a tile within `page_id` from `from_index` to `to_index`.
pub fn move_tile(page_id: &str, from_index: usize, to_index: usize) {
    commit_config(|cfg| {
        let Some(page) = cfg.pages.iter_mut().find(|p| p.id == page_id) else { return };
        if from_index >= page.tiles.len() || to_index >= page.tiles.len() || from_index == to_index {
            return;
        }
        let tile = page.tiles.remove(from_index);
        page.tiles.insert(to_index, tile);
    });
}

/// Removes a tile by ID from `page_id`.
pub fn remove_tile(page_id: &str, tile_id: &str) {
    commit_config(|cfg| {
        if let Some(page) = cfg.pages.iter_mut().find(|p| p.id == page_id) {
            page.tiles.retain(|t| t.id != tile_id);
        }
    });
}

/// Builds a [`DeckAction`] from editor fields.
pub fn build_action(
    kind: &str,
    param: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win_mod: bool,
) -> Result<DeckAction, String> {
    let p = param.trim();
    let action = match kind {
        deck_kinds::MEDIA_PLAY_PAUSE => DeckAction::MediaPlayPause,
        deck_kinds::MEDIA_NEXT => DeckAction::MediaNext,
        deck_kinds::MEDIA_PREVIOUS => DeckAction::MediaPrevious,
        deck_kinds::VOLUME_UP => DeckAction::VolumeUp,
        deck_kinds::VOLUME_DOWN => DeckAction::VolumeDown,
        deck_kinds::VOLUME_MUTE => DeckAction::VolumeMute,
        deck_kinds::MIC_MUTE => DeckAction::MicMute,
        deck_kinds::LOCK_PC => DeckAction::LockPc,
        deck_kinds::SCREEN_OFF => DeckAction::ScreenOff,
        deck_kinds::SHOW_DESKTOP => DeckAction::ShowDesktop,
        deck_kinds::SWITCH_WINDOW => DeckAction::SwitchWindow,
        deck_kinds::SCREENSHOT => DeckAction::Screenshot,
        deck_kinds::ZOOM_IN => DeckAction::ZoomIn,
        deck_kinds::ZOOM_OUT => DeckAction::ZoomOut,
        deck_kinds::MAGNIFIER_OFF => DeckAction::MagnifierOff,
        deck_kinds::TOUCHPAD => DeckAction::Touchpad,
        deck_kinds::SHORTCUT => {
            let key = p.to_ascii_lowercase();
            if key.is_empty() {
                return Err(tr!("Deck", "Choose a key for the shortcut."));
            }
            let mut mods = Vec::new();
            if ctrl {
                mods.push(KeyMod::Ctrl);
            }
            if alt {
                mods.push(KeyMod::Alt);
            }
            if shift {
                mods.push(KeyMod::Shift);
            }
            if win_mod {
                mods.push(KeyMod::Win);
            }
            DeckAction::Shortcut { key, mods }
        }
        deck_kinds::OPEN_URL => {
            if p.is_empty() {
                return Err(tr!("Deck", "Enter an http:// or https:// web address."));
            }
            let url = if p.starts_with("http://") || p.starts_with("https://") {
                p.to_owned()
            } else {
                format!("https://{p}")
            };
            DeckAction::OpenUrl { url }
        }
        deck_kinds::TYPE_TEXT => {
            if param.is_empty() {
                return Err(tr!("Deck", "Enter the text to type."));
            }
            DeckAction::TypeText { text: param.to_owned() }
        }
        deck_kinds::LAUNCH_APP => {
            let unquoted = p.trim_matches('"');
            if unquoted.is_empty() {
                return Err(if cfg!(target_os = "macos") {
                    tr!("Deck", "Choose an app on this Mac.")
                } else {
                    tr!("Deck", "Choose an application (.exe or .lnk) on this PC.")
                });
            }
            DeckAction::LaunchApp { path: unquoted.to_owned() }
        }
        deck_kinds::RUN_COMMAND => {
            if p.is_empty() {
                return Err(if cfg!(target_os = "macos") {
                    tr!("Deck", "Enter a command to run on this Mac.")
                } else {
                    tr!("Deck", "Enter a command to run on this PC.")
                });
            }
            DeckAction::RunCommand { command: p.to_owned() }
        }
        deck_kinds::APP_GROUP => {
            if p.is_empty() {
                return Err(tr!("Deck", "Choose an app group."));
            }
            DeckAction::AppGroup { group: p.to_owned() }
        }
        deck_kinds::RESTART_PC => DeckAction::RestartPc,
        deck_kinds::SHUT_DOWN_PC => DeckAction::ShutDownPc,
        deck_kinds::MACRO => DeckAction::Macro { steps: build_macro_steps(param)? },
        deck_kinds::TOGGLE => build_toggle(param)?,
        _ => return Err(tr!("Deck", "Unknown action type: %1", kind)),
    };
    if !action.is_valid() {
        return Err(match kind {
            deck_kinds::LAUNCH_APP => {
                if cfg!(target_os = "linux") {
                    tr!("Deck", "Enter an application path (/usr/bin/..., .desktop, or .AppImage).")
                } else {
                    tr!("Deck", "Application path must end with .exe or .lnk.")
                }
            }
            deck_kinds::OPEN_URL => tr!("Deck", "Web address must start with http:// or https://."),
            deck_kinds::SHORTCUT => {
                tr!("Deck", "Use a single key (a-z, 0-9, f1-f12, enter, tab, space, escape, arrows, etc.).")
            }
            _ => tr!("Deck", "Invalid action configuration."),
        });
    }
    Ok(action)
}

/// One macro step as the Deck editor has it: the same fields as a tile's
/// action, and the pause after it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EditorStep {
    pub kind: String,
    #[serde(default)]
    pub param: String,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub win: bool,
    #[serde(default)]
    pub delay: u32,
}

/// A macro's steps from the editor's JSON list (#490), each checked as its
/// own action, with the step's number in what's wrong.
pub fn build_macro_steps(json: &str) -> Result<Vec<nectarlink_core::MacroStep>, String> {
    let steps: Vec<EditorStep> =
        serde_json::from_str(json).map_err(|_| tr!("Deck", "Add the macro's steps."))?;
    if steps.is_empty() {
        return Err(tr!("Deck", "Add the macro's steps."));
    }
    if steps.len() > nectarlink_core::MAX_MACRO_STEPS {
        return Err(tr!("Deck", "A macro can have up to %1 steps.", nectarlink_core::MAX_MACRO_STEPS));
    }
    let mut out = Vec::with_capacity(steps.len());
    for (i, step) in steps.iter().enumerate() {
        let action = build_action(&step.kind, &step.param, step.ctrl, step.alt, step.shift, step.win)
            .map_err(|e| tr!("Deck", "Step %1: %2", i + 1, e))?;
        if !action.fits_in_macro() {
            return Err(tr!("Deck", "Step %1: restart, shut down and macros can't be steps.", i + 1));
        }
        if step.delay > nectarlink_core::MAX_MACRO_DELAY_MS {
            return Err(tr!("Deck", "Step %1: wait at most 10 seconds.", i + 1));
        }
        out.push(nectarlink_core::MacroStep { action, delay_ms: step.delay });
    }
    if out.iter().map(|s| s.delay_ms).sum::<u32>() > nectarlink_core::MAX_MACRO_TOTAL_DELAY_MS {
        return Err(tr!("Deck", "A macro can wait 30 seconds in all."));
    }
    Ok(out)
}

/// A toggle from the editor's JSON list of two actions, on then off (#640),
/// each checked as its own action.
pub fn build_toggle(json: &str) -> Result<DeckAction, String> {
    let sides: Vec<EditorStep> = serde_json::from_str(json).unwrap_or_default();
    let [on, off] = sides.as_slice() else {
        return Err(tr!("Deck", "Choose what turning it on and off does."));
    };
    let side = |step: &EditorStep, what: String| {
        let action = build_action(&step.kind, &step.param, step.ctrl, step.alt, step.shift, step.win)
            .map_err(|e| tr!("Deck", "%1: %2", what.clone(), e))?;
        if action.fits_in_macro() {
            Ok(action)
        } else {
            Err(tr!("Deck", "%1: restart, shut down, macros and toggles can't be used here.", what))
        }
    };
    let on = side(on, tr!("Deck", "Turning on"))?;
    let off = side(off, tr!("Deck", "Turning off"))?;
    Ok(DeckAction::Toggle { on: Box::new(on), off: Box::new(off) })
}

/// Adds or updates a tile on `page_id`. If `tile_id` is empty, creates a new tile.
/// `image` is the ID of the tile's picture, from [`add_image`] or the tile
/// as it was, or `None` for its icon.
pub fn save_tile(
    page_id: &str,
    tile_id: &str,
    label: &str,
    icon: &str,
    color: &str,
    action: DeckAction,
    image: Option<&str>,
) -> Result<String, String> {
    let image = image.map(str::trim).filter(|id| !id.is_empty());
    if let Some(id) = image
        && !deck_images::exists(&data_dir(), id)
    {
        return Err(tr!("Deck", "The picture is missing. Choose it again."));
    }
    let image = image.map(str::to_owned);
    // Pictures chosen in the editor and not kept go with this save.
    deck_images::clear_pending();
    let kind = action.kind();
    let final_label = if label.trim().is_empty() {
        deck_kinds::default_label(kind).to_owned()
    } else {
        label.trim().to_owned()
    };
    let final_icon = if deck_icons::ALL.contains(&icon) {
        icon.to_owned()
    } else {
        deck_kinds::default_icon(kind).to_owned()
    };
    let final_color = if deck_colors::ALL.contains(&color) {
        color.to_owned()
    } else {
        deck_kinds::default_color(kind).to_owned()
    };

    let mut saved_id = String::new();
    let mut err: Option<String> = None;
    commit_config(|cfg| {
        let mut all_ids: HashSet<_> =
            cfg.pages.iter().flat_map(|p| p.tiles.iter().map(|t| t.id.clone())).collect();
        let Some(page) = cfg.pages.iter_mut().find(|p| p.id == page_id) else {
            err = Some(tr!("Deck", "Page not found."));
            return;
        };
        if tile_id.is_empty() {
            if page.tiles.len() >= nectarlink_core::MAX_DECK_TILES_PER_PAGE {
                err = Some(tr!("Deck", "This page is full (24 tiles)."));
                return;
            }
            let new_id = new_tile_id(&mut all_ids, None);
            let tile = DeckTileConfig {
                id: new_id.clone(),
                label: final_label.clone(),
                icon: final_icon.clone(),
                color: final_color.clone(),
                action: action.clone(),
                image: image.clone(),
            };
            if let Some(clean) = tile.sanitized() {
                saved_id = clean.id.clone();
                page.tiles.push(clean);
            } else {
                err = Some(tr!("Deck", "Invalid tile properties."));
            }
        } else if let Some(existing) = page.tiles.iter_mut().find(|t| t.id == tile_id) {
            let updated = DeckTileConfig {
                id: existing.id.clone(),
                label: final_label.clone(),
                icon: final_icon.clone(),
                color: final_color.clone(),
                action: action.clone(),
                image: image.clone(),
            };
            if let Some(clean) = updated.sanitized() {
                saved_id = clean.id.clone();
                *existing = clean;
            } else {
                err = Some(tr!("Deck", "Invalid tile properties."));
            }
        } else {
            err = Some(tr!("Deck", "Tile not found."));
        }
    });
    if let Some(e) = err { Err(e) } else { Ok(saved_id) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_screen_off_hides_whole_tiles_without_changing_the_deck() {
        let mut config = DeckConfig::default_deck();
        let off = build_action("screen_off", "", false, false, false, false).unwrap();
        let tiles = &mut config.pages[0].tiles;
        tiles[0].action = off.clone();
        tiles[1].action = DeckAction::Macro {
            steps: vec![nectarlink_core::MacroStep { action: off.clone(), delay_ms: 0 }],
        };
        tiles[2].action = DeckAction::Toggle { on: Box::new(DeckAction::MicMute), off: Box::new(off) };
        let filtered = phone_layout(&config, false);
        assert_eq!(filtered.pages[0].tiles, config.to_wire_layout().pages[0].tiles[3..]);
        assert_eq!(phone_layout(&config, true), config.to_wire_layout());
    }

    #[test]
    fn the_magnifier_tiles_build_from_the_editor() {
        for (kind, action) in [
            (deck_kinds::ZOOM_IN, DeckAction::ZoomIn),
            (deck_kinds::ZOOM_OUT, DeckAction::ZoomOut),
            (deck_kinds::MAGNIFIER_OFF, DeckAction::MagnifierOff),
        ] {
            let built = build_action(kind, "", false, false, false, false).unwrap();
            assert_eq!(built, action);
            assert_eq!(built.kind(), kind);
        }
    }

    #[test]
    fn the_touchpad_tile_builds_alone_and_runs_nothing_here() {
        let pad = build_action(deck_kinds::TOUCHPAD, "", false, false, false, false).unwrap();
        assert_eq!(pad, DeckAction::Touchpad);
        assert!(execute_action(&pad, None).is_err());
        assert!(build_macro_steps(r#"[{"kind":"touchpad"}]"#).is_err());
        assert!(build_toggle(r#"[{"kind":"touchpad"},{"kind":"mic_mute"}]"#).is_err());
        // Phones get it whatever this PC can do with its screens.
        let mut config = DeckConfig::default_deck();
        config.pages[0].tiles[0].action = pad;
        assert_eq!(phone_layout(&config, false).pages[0].tiles[0].kind, deck_kinds::TOUCHPAD);
    }

    #[test]
    fn builds_and_validates_editor_actions() {
        let sc = build_action("shortcut", "K", true, false, true, false).unwrap();
        assert_eq!(sc, DeckAction::Shortcut { key: "k".into(), mods: vec![KeyMod::Ctrl, KeyMod::Shift] });
        assert!(build_action("shortcut", "not_a_key", true, false, false, false).is_err());

        let url = build_action("open_url", "example.com/docs", false, false, false, false).unwrap();
        assert_eq!(url, DeckAction::OpenUrl { url: "https://example.com/docs".into() });

        let app =
            build_action("launch_app", "\"C:\\Windows\\System32\\calc.exe\"", false, false, false, false)
                .unwrap();
        assert_eq!(app, DeckAction::LaunchApp { path: "C:\\Windows\\System32\\calc.exe".into() });
        assert!(build_action("launch_app", "C:\\script.bat", false, false, false, false).is_err());

        let group = build_action("app_group", "g-1", false, false, false, false).unwrap();
        assert_eq!(group, DeckAction::AppGroup { group: "g-1".into() });
        assert!(build_action("app_group", "", false, false, false, false).is_err());

        let linux_bin = build_action("launch_app", "/usr/bin/firefox", false, false, false, false).unwrap();
        assert_eq!(linux_bin, DeckAction::LaunchApp { path: "/usr/bin/firefox".into() });
        let linux_desktop =
            build_action("launch_app", "org.mozilla.firefox.desktop", false, false, false, false).unwrap();
        assert_eq!(linux_desktop, DeckAction::LaunchApp { path: "org.mozilla.firefox.desktop".into() });

        let cmd = build_action("run_command", "  echo hello  ", false, false, false, false).unwrap();
        assert_eq!(cmd, DeckAction::RunCommand { command: "echo hello".into() });
    }

    #[test]
    fn builds_a_toggle_from_its_two_editor_entries() {
        let json = r#"[{"kind":"run_command","param":"niri msg action power-on-monitors"},
                       {"kind":"shortcut","param":"m","ctrl":true}]"#;
        let toggle = build_action("toggle", json, false, false, false, false).unwrap();
        assert_eq!(
            toggle,
            DeckAction::Toggle {
                on: Box::new(DeckAction::RunCommand { command: "niri msg action power-on-monitors".into() }),
                off: Box::new(DeckAction::Shortcut { key: "m".into(), mods: vec![KeyMod::Ctrl] }),
            }
        );
        // Both chosen, and neither a toggle, macro or power action.
        assert!(build_action("toggle", r#"[{"kind":"mic_mute"},null]"#, false, false, false, false).is_err());
        assert!(build_action("toggle", r#"[{"kind":"mic_mute"}]"#, false, false, false, false).is_err());
        assert!(
            build_action(
                "toggle",
                r#"[{"kind":"shut_down_pc"},{"kind":"mic_mute"}]"#,
                false,
                false,
                false,
                false
            )
            .is_err()
        );
        assert!(
            build_action(
                "toggle",
                r#"[{"kind":"open_url","param":""},{"kind":"mic_mute"}]"#,
                false,
                false,
                false,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn unique_ids_skip_existing_ones() {
        let existing = vec!["page_1".to_owned(), "page_2".to_owned()];
        assert_eq!(next_unique_id("page", &existing), "page_3");
    }

    #[test]
    fn migrating_tile_ids_preserves_the_tile_and_its_toggle_state() {
        let mut config = DeckConfig::default_deck();
        let tile = &mut config.pages[0].tiles[0];
        tile.id = "tile_1".into();
        tile.action =
            DeckAction::Toggle { on: Box::new(DeckAction::VolumeUp), off: Box::new(DeckAction::VolumeDown) };
        config.set_toggle("tile_1", true);

        let mut migrated = migrate_tile_ids(&config).unwrap();
        let new_id = migrated.pages[0].tiles[0].id.clone();
        assert!(new_id.starts_with("tile_1."));
        assert!(migrated.tile("tile_1").is_none());
        assert_eq!(local_tile(&migrated, "tile_1").unwrap().id, new_id);
        assert!(migrated.is_valid());
        assert!(migrate_tile_ids(&migrated).is_none());
        config.pages[0].tiles[0].id = new_id.clone();
        config.set_toggle("tile_1", false);
        config.set_toggle(&new_id, true);
        assert_eq!(migrated, config);
        migrated.pages[0].tiles.remove(0);
        assert!(local_tile(&migrated, "tile_1").is_none());
    }

    #[test]
    fn local_media_playing_change_only_triggers_on_transitions() {
        let player = |playing| nectarlink_core::MediaPlayer {
            id: "player.1".into(),
            app: "Browser".into(),
            title: Some("Track".into()),
            artist: None,
            album: None,
            playing,
            duration: None,
            position: None,
            actions: Vec::new(),
            art_key: None,
            art: None,
        };

        MEDIA_PLAYING.store(false, Ordering::Relaxed);
        HAS_MEDIA_SESSION.store(false, Ordering::Relaxed);

        assert!(!update_local_media_playing(&[player(false)]));
        assert!(HAS_MEDIA_SESSION.load(Ordering::Relaxed));
        assert!(update_local_media_playing(&[player(true)]));
        assert!(!update_local_media_playing(&[player(true)]));
        assert!(update_local_media_playing(&[player(false)]));
        assert!(!update_local_media_playing(&[]));
        assert!(!HAS_MEDIA_SESSION.load(Ordering::Relaxed));
    }

    #[test]
    fn lock_check_follows_up_briefly_then_settles() {
        let now = Instant::now();
        assert_eq!(next_lock_check(None, now), LOCK_CHECK);
        assert_eq!(next_lock_check(Some(now + Duration::from_secs(2)), now), LOCK_FOLLOW_UP_EVERY);
        assert_eq!(next_lock_check(Some(now), now), LOCK_CHECK);
    }
}
