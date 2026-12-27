// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone picture on Home (Settings › Appearance › Phone picture): the
//! theme's own look, each phone's home-screen wallpaper, or one picture
//! picked on this PC.
//!
//! While "Phone's wallpaper" is chosen, every phone that offers it is asked
//! each time it connects (docs/protocol/wallpaper.md). What it sends is kept
//! in `cache/wallpapers`, one file per phone named after its bytes, so it
//! still shows while the phone is offline, and a new wallpaper is a new URL
//! that Home fades to. The files go when the phone is unpaired, when this
//! PC's Photos switch for it goes off, and when another choice is made: the
//! phone stops sending then too.
//!
//! The custom picture is cut to a phone screen's shape and kept in
//! `phone-picture`, until another one is picked.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use nectarlink_core::{DeviceId, Error, LinkState, NodeEvent, Wallpaper, wallpaper};

use crate::{core_host, state::Changes};

// Besides these, "theme" (the default) is the theme's own look, with no picture.
/// Each phone's home-screen wallpaper.
pub const WALLPAPER: &str = "wallpaper";
/// One picture picked on this PC, for every phone.
pub const CUSTOM: &str = "custom";

/// Why a phone shows no wallpaper, besides the reasons the phone gives
/// (`wallpaper::LIVE` and the rest): its app is older than 0.1.7.
pub const OLD: &str = "old";
/// This PC's Photos switch for the phone is off.
pub const PC_OFF: &str = "pc_off";
/// Asked, and nothing came yet.
pub const WAITING: &str = "waiting";
/// Never sent one, and offline now.
pub const OFFLINE: &str = "offline";

/// The custom picture: a phone screen's 9:19.5, sharp at twice the size
/// Home draws it.
const CUSTOM_WIDTH: i32 = 480;
const CUSTOM_HEIGHT: i32 = 1040;
const CUSTOM_QUALITY: i32 = 85;
/// The biggest file taken as the custom picture.
const MAX_PICKED_BYTES: u64 = 64 * 1024 * 1024;
/// The custom picture's file names start with this.
const CUSTOM_PREFIX: &str = "custom";

/// What's known of one phone's wallpaper.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Phone {
    /// It on disk.
    file: Option<PathBuf>,
    /// Why there's none: the phone's reason, or [`OLD`] or [`PC_OFF`].
    why: String,
}

#[derive(Debug, Default)]
struct State {
    /// What's chosen; `None` until Preferences has loaded.
    mode: Option<String>,
    phones: HashMap<DeviceId, Phone>,
    /// The phones asked on their current connection.
    asked: HashSet<DeviceId>,
    /// The session each phone was asked on, so a new path or round-trip
    /// time on the same session doesn't ask (and make it read) again.
    asked_on: HashMap<DeviceId, u64>,
    /// The custom picture on disk.
    custom: Option<PathBuf>,
    /// Whether the files on disk were looked for.
    found: bool,
    /// A custom picture is being made.
    busy: bool,
    /// Why the last picked picture wasn't taken (`unreadable` or `too_big`).
    problem: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(state().get_or_insert_default())
}

fn changed() {
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::PHONE_PICTURE);
    }
}

fn wallpapers_dir() -> Option<PathBuf> {
    core_host::try_host().map(|host| host.data_dir.join("cache").join("wallpapers"))
}

fn custom_dir() -> Option<PathBuf> {
    core_host::try_host().map(|host| host.data_dir.join("phone-picture"))
}

// ---- What QML reads ----

/// What Home draws on `device`'s screen: a picture's file, or `None` for
/// the theme's look.
pub fn picture(device: &DeviceId) -> Option<PathBuf> {
    with(|s| match s.mode.as_deref() {
        Some(WALLPAPER) => s.phones.get(device).and_then(|p| p.file.clone()),
        Some(CUSTOM) => s.custom.clone(),
        _ => None,
    })
}

/// Why `device` shows no wallpaper while "Phone's wallpaper" is chosen ("" when
/// it does, or another choice is made): [`OLD`], [`PC_OFF`], [`WAITING`],
/// [`OFFLINE`], or the phone's reason (`live`, `access`, `store`, `off`,
/// `none`).
pub fn status(device: &DeviceId) -> String {
    let (mode, known, asked) =
        with(|s| (s.mode.clone(), s.phones.get(device).cloned(), s.asked.contains(device)));
    if mode.as_deref() != Some(WALLPAPER) {
        return String::new();
    }
    let known = known.unwrap_or_default();
    if known.file.is_some() {
        return String::new();
    }
    if !known.why.is_empty() {
        return known.why;
    }
    let online = core_host::try_host()
        .and_then(|host| {
            host.hub.read(|s| s.devices.iter().find(|d| d.id == *device).map(|d| d.link.clone()))
        })
        .is_some_and(|link| matches!(link, LinkState::Online { .. }));
    if !online {
        return OFFLINE.into();
    }
    if !asked && let Some(node) = core_host::node() {
        if !node.peer_offers(*device, wallpaper::SEND) {
            return OLD.into();
        }
        if !photos_on(&node, *device) {
            return PC_OFF.into();
        }
    }
    WAITING.into()
}

/// The custom picture's file, if one was picked.
pub fn custom() -> Option<PathBuf> {
    with(|s| s.custom.clone())
}

/// Whether a custom picture is being made, and why the last one wasn't taken.
pub fn pick_state() -> (bool, String) {
    with(|s| (s.busy, s.problem.clone()))
}

// ---- The choice ----

/// Settings › Appearance › Phone picture changed (or Preferences loaded):
/// one of `settings::PHONE_PICTURES`.
pub fn set_mode(mode: &str) {
    let mode = crate::settings::normalize_phone_picture(mode);
    // The files are looked for once the data folder is known: the first-run
    // setup window can load Preferences before the core host starts.
    let ready = core_host::try_host().is_some();
    let (before, first, had_problem) = with(|s| {
        let first = ready && !s.found;
        if first {
            s.found = true;
        }
        let had_problem = !s.problem.is_empty();
        s.problem.clear();
        (s.mode.replace(mode.clone()), first, had_problem)
    });
    if !first && before.as_deref() == Some(mode.as_str()) {
        if had_problem {
            changed();
        }
        return;
    }
    if first {
        find_kept(mode == WALLPAPER);
    }
    if mode == WALLPAPER {
        ask_online();
    } else if first || before.as_deref() == Some(WALLPAPER) {
        // Another choice: nothing a phone sent stays, and none sends more.
        stop_all();
    }
    changed();
}

/// Clears the last failed custom-image error, if any.
pub fn clear_problem() {
    let cleared = with(|s| {
        let had = !s.problem.is_empty();
        s.problem.clear();
        had
    });
    if cleared {
        changed();
    }
}

fn mode_is(mode: &str) -> bool {
    with(|s| s.mode.as_deref() == Some(mode))
}

/// Picks up what earlier runs kept: the custom picture, and the phones'
/// wallpapers when they're what's chosen (by their file names: the list of
/// devices may not be known yet).
fn find_kept(wallpapers: bool) {
    let custom = custom_dir().and_then(|dir| kept(&dir, CUSTOM_PREFIX));
    let phones: Vec<(DeviceId, PathBuf)> = if wallpapers {
        wallpapers_dir().map(|dir| kept_phones(&dir)).unwrap_or_default()
    } else {
        Vec::new()
    };
    // A phone unpaired while the app wasn't running.
    let paired: Option<Vec<DeviceId>> = core_host::node()
        .and_then(|node| node.paired_devices().ok())
        .map(|d| d.iter().map(|d| d.id).collect());
    with(|s| {
        s.custom = custom;
        for (id, file) in phones {
            if paired.as_ref().is_some_and(|paired| !paired.contains(&id)) {
                let _ = std::fs::remove_file(&file);
                continue;
            }
            s.phones.entry(id).or_default().file = Some(file);
        }
    });
}

/// Asks every connected phone for its wallpaper.
fn ask_online() {
    let online: Vec<DeviceId> = core_host::try_host()
        .map(|host| {
            host.hub.read(|s| {
                s.devices
                    .iter()
                    .filter(|d| !d.is_pc() && matches!(d.link, LinkState::Online { .. }))
                    .map(|d| d.id)
                    .collect()
            })
        })
        .unwrap_or_default();
    for device in online {
        ask(device);
    }
}

/// Whether this PC's Photos switch for `device` is on.
fn photos_on(node: &nectarlink_core::Node, device: DeviceId) -> bool {
    node.device_toggles(device)
        .ok()
        .and_then(|toggles| toggles.into_iter().find(|(name, _)| *name == "photos").map(|(_, on)| on))
        .unwrap_or(true)
}

/// Asks `device` for its wallpaper (on this connection), when it can send
/// it and this PC's Photos switch for it is on; notes why not otherwise.
fn ask(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    if !node.peer_offers(device, wallpaper::SEND) {
        note_why(device, OLD);
        return;
    }
    if !photos_on(&node, device) {
        forget(device, PC_OFF);
        return;
    }
    if !with(|s| s.asked.insert(device)) {
        return;
    }
    if let Some(epoch) = node.session_epoch(&device) {
        with(|s| s.asked_on.insert(device, epoch));
    }
    // Asked again, so a reason given before (Photos off, a live wallpaper)
    // isn't shown as if it were still so.
    with(|s| {
        if let Some(phone) = s.phones.get_mut(&device) {
            phone.why.clear();
        }
    });
    changed();
    core_host::spawn(async move {
        match node.watch_wallpaper(device, true).await {
            Ok(()) => {}
            Err(Error::Unsupported) => {
                with(|s| s.asked.remove(&device));
                note_why(device, OLD);
            }
            Err(Error::Denied) => {
                with(|s| s.asked.remove(&device));
                forget(device, PC_OFF);
            }
            Err(e) => {
                // Offline again, or it didn't answer: asked on its next connection.
                with(|s| s.asked.remove(&device));
                tracing::debug!(device = %device.short(), error = %e, "couldn't ask for the phone's wallpaper");
                changed();
            }
        }
    });
}

/// Another choice was made: the phones stop sending, and what they sent goes.
fn stop_all() {
    let asked: Vec<DeviceId> = with(|s| {
        s.phones.clear();
        s.asked.drain().collect()
    });
    if let Some(dir) = wallpapers_dir() {
        clear_dir(&dir);
    }
    let Some(node) = core_host::node() else { return };
    for device in asked {
        let node = node.clone();
        core_host::spawn(async move {
            let _ = node.watch_wallpaper(device, false).await;
        });
    }
}

/// Drops `device`'s wallpaper (file and all), noting `why`.
fn forget(device: DeviceId, why: &str) {
    let had = with(|s| {
        s.asked.remove(&device);
        let phone = s.phones.entry(device).or_default();
        let had = phone.file.take().is_some() || phone.why != why;
        phone.why = why.to_owned();
        had
    });
    if let Some(dir) = wallpapers_dir() {
        remove_kept(&dir, &device.to_string(), None);
    }
    if had {
        changed();
    }
}

/// Notes why `device` sends no wallpaper, keeping what it sent before.
fn note_why(device: DeviceId, why: &str) {
    let differs = with(|s| {
        let phone = s.phones.entry(device).or_default();
        let differs = phone.why != why;
        phone.why = why.to_owned();
        differs
    });
    if differs {
        changed();
    }
}

/// A phone sent its wallpaper, or why it doesn't.
fn arrived(device: DeviceId, sent: &Wallpaper) {
    if !mode_is(WALLPAPER) {
        return;
    }
    let Some(dir) = wallpapers_dir() else { return };
    match sent.jpeg.as_deref() {
        Some(jpeg) => match keep(&dir, &device.to_string(), jpeg) {
            Ok(file) => {
                with(|s| {
                    let phone = s.phones.entry(device).or_default();
                    phone.file = Some(file);
                    phone.why.clear();
                });
                changed();
            }
            Err(e) => tracing::warn!(error = %e, "can't keep the phone's wallpaper"),
        },
        // A live wallpaper, Photos off on the phone, no access: the theme's
        // look, and nothing kept.
        None => forget(device, if sent.why.is_empty() { wallpaper::NONE } else { &sent.why }),
    }
}

/// Whether `device` was asked on the session numbered `epoch` and still counts as asked.
fn asked_on_session(device: DeviceId, epoch: u64) -> bool {
    with(|s| s.asked.contains(&device) && s.asked_on.get(&device) == Some(&epoch))
}

/// Follows the core: phones coming online are asked, unpaired ones forgotten.
pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::Wallpaper { device, wallpaper } => arrived(*device, wallpaper),
        NodeEvent::LinkChanged { device, link } => {
            // Another path on the same session: the phone still watches, and
            // asking again would only make it read and send the picture anew.
            let epoch = matches!(link, LinkState::Online { .. })
                .then(|| core_host::node().and_then(|node| node.session_epoch(device)))
                .flatten();
            let same_session = epoch.is_some_and(|epoch| asked_on_session(*device, epoch));
            if !same_session {
                // A new connection: the phone forgot it was asked.
                with(|s| s.asked.remove(device));
                if matches!(link, LinkState::Online { .. }) && mode_is(WALLPAPER) {
                    ask(*device);
                } else {
                    changed();
                }
            }
        }
        // What the phone offers, or this PC's switches for it, changed.
        NodeEvent::Capabilities(matrix) if mode_is(WALLPAPER) => {
            let device = matrix.device;
            let online = core_host::try_host()
                .and_then(|host| {
                    host.hub.read(|s| {
                        s.devices
                            .iter()
                            .find(|d| d.id == device && !d.is_pc())
                            .map(|d| matches!(d.link, LinkState::Online { .. }))
                    })
                })
                .unwrap_or(false);
            let Some(node) = core_host::node() else { return };
            if !photos_on(&node, device) {
                if with(|s| s.asked.contains(&device)) {
                    let node = node.clone();
                    core_host::spawn(async move {
                        let _ = node.watch_wallpaper(device, false).await;
                    });
                }
                forget(device, PC_OFF);
            } else if online {
                ask(device);
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            with(|s| {
                s.phones.remove(device);
                s.asked.remove(device);
            });
            if let Some(dir) = wallpapers_dir() {
                remove_kept(&dir, &device.to_string(), None);
            }
            changed();
        }
        _ => {}
    }
}

// ---- The custom picture ----

/// Takes the picture at `path` as the custom picture: cut to a phone
/// screen's shape off the UI thread, kept, and chosen.
pub fn pick_custom(path: PathBuf) {
    let Some(dir) = custom_dir() else { return };
    with(|s| {
        s.busy = true;
        s.problem.clear();
    });
    changed();
    let spawned = nectarlink_core::threads::spawn("phone-picture-custom", move || {
        let made = std::fs::metadata(&path)
            .map_err(|_| "unreadable")
            .and_then(|meta| if meta.len() > MAX_PICKED_BYTES { Err("too_big") } else { Ok(()) })
            .and_then(|()| std::fs::read(&path).map_err(|_| "unreadable"))
            .and_then(|bytes| {
                let jpeg = crate::bridge::native::ffi::cover_image_jpeg(
                    &bytes,
                    CUSTOM_WIDTH,
                    CUSTOM_HEIGHT,
                    CUSTOM_QUALITY,
                );
                let jpeg = jpeg.as_ref().map_or(&[][..], |jpeg| jpeg.bytes());
                if jpeg.is_empty() { Err("unreadable") } else { Ok(jpeg.to_vec()) }
            })
            .and_then(|jpeg| keep(&dir, CUSTOM_PREFIX, &jpeg).map_err(|_| "unreadable"));
        with(|s| {
            s.busy = false;
            match made {
                Ok(file) => s.custom = Some(file),
                Err(problem) => s.problem = problem.into(),
            }
        });
        changed();
    });
    if spawned.is_none() {
        with(|s| s.busy = false);
        changed();
    }
}

// ---- On disk ----

/// A picture's file name: whose it is and a hash of its bytes, so a new
/// picture is a new URL (QML keeps images by URL).
fn file_name(prefix: &str, bytes: &[u8]) -> String {
    let hash = blake3::hash(bytes).to_hex();
    format!("{prefix}-{}.jpg", &hash.as_str()[..16])
}

/// Keeps `bytes` in `dir` as `prefix`'s one picture, removing the ones before.
fn keep(dir: &Path, prefix: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    if !crate::icons::is_picture(bytes) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a picture"));
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(prefix, bytes));
    if !path.exists() {
        // Whole or not at all: Home may load it the moment it's there.
        let part = path.with_extension("part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, &path)?;
    }
    remove_kept(dir, prefix, Some(&path));
    Ok(path)
}

/// Whether `name` is one of `prefix`'s pictures.
fn is_kept_name(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_suffix(".jpg"))
        .is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// `prefix`'s picture in `dir`, the newest if there are several.
fn kept(dir: &Path, prefix: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| is_kept_name(name, prefix)))
        .max_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok())
        .map(|entry| entry.path())
}

/// Every phone's picture in `dir`, by the phone its name starts with.
fn kept_phones(dir: &Path) -> Vec<(DeviceId, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(DeviceId, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        let Some((id, _)) = name.rsplit_once('-') else { continue };
        let Ok(device) = id.parse::<DeviceId>() else { continue };
        if !is_kept_name(&name, id) || found.iter().any(|(d, _)| *d == device) {
            continue;
        }
        if let Some(newest) = kept(dir, id) {
            found.push((device, newest));
        }
    }
    found
}

/// Removes `prefix`'s pictures from `dir`, all but `but`.
fn remove_kept(dir: &Path, prefix: &str, but: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = entry.file_name().to_str().is_some_and(|name| is_kept_name(name, prefix));
        if ours && Some(path.as_path()) != but {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Removes every wallpaper kept in `dir`.
fn clear_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "jpg" || ext == "part") {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_session_asks_the_phone_again() {
        // Its own device, so other tests sharing the state don't interfere.
        let device = DeviceId([0xA7; 32]);
        with(|s| {
            s.asked.insert(device);
            s.asked_on.insert(device, 4);
        });
        assert!(asked_on_session(device, 4), "a new path on the same session isn't news");
        assert!(!asked_on_session(device, 5), "a new session asks again");
        with(|s| s.asked.remove(&device));
        assert!(!asked_on_session(device, 4), "a phone not asked any more is asked again");
        with(|s| s.asked_on.remove(&device));
    }

    fn jpeg(fill: u8) -> Vec<u8> {
        // 8 by 8, as far as its size.
        let mut bytes = b"\xff\xd8\xff\xc0\0\x11\x08\0\x08\0\x08".to_vec();
        bytes.resize(2_000, fill);
        bytes
    }

    fn phone(n: u8) -> String {
        DeviceId([n; 32]).to_string()
    }

    #[test]
    fn a_new_wallpaper_replaces_the_one_before_under_a_new_name() {
        let dir = tempfile::tempdir().unwrap();
        let first = keep(dir.path(), &phone(1), &jpeg(1)).unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), jpeg(1));
        assert_eq!(kept(dir.path(), &phone(1)), Some(first.clone()));

        let second = keep(dir.path(), &phone(1), &jpeg(2)).unwrap();
        assert_ne!(first, second, "a new picture is a new URL");
        assert!(!first.exists(), "the one before is gone");
        assert_eq!(kept(dir.path(), &phone(1)), Some(second.clone()));

        // The same picture again keeps its file.
        assert_eq!(keep(dir.path(), &phone(1), &jpeg(2)).unwrap(), second);
        assert!(second.exists());
        let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(leftovers.len(), 1, "no part files left behind");
    }

    #[test]
    fn only_a_picture_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        assert!(keep(dir.path(), &phone(1), b"<svg/>").is_err());
        assert_eq!(kept(dir.path(), &phone(1)), None);
    }

    #[test]
    fn each_phone_keeps_its_own_and_forgetting_one_leaves_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let one = keep(dir.path(), &phone(1), &jpeg(1)).unwrap();
        let two = keep(dir.path(), &phone(2), &jpeg(1)).unwrap();
        assert_ne!(one, two);

        // Unpaired: that phone's picture goes.
        remove_kept(dir.path(), &phone(1), None);
        assert!(!one.exists());
        assert_eq!(kept(dir.path(), &phone(1)), None);
        assert_eq!(kept(dir.path(), &phone(2)), Some(two.clone()));

        // Another choice made: they all go, and nothing else in the folder is touched.
        let other = dir.path().join("notes.txt");
        std::fs::write(&other, b"keep me").unwrap();
        clear_dir(dir.path());
        assert!(!two.exists());
        assert!(other.exists());
    }

    #[test]
    fn what_earlier_runs_kept_is_found_by_its_names() {
        let dir = tempfile::tempdir().unwrap();
        let one = keep(dir.path(), &phone(1), &jpeg(1)).unwrap();
        let two = keep(dir.path(), &phone(2), &jpeg(2)).unwrap();
        std::fs::write(dir.path().join("not-ours.jpg"), b"x").unwrap();
        let mut found = kept_phones(dir.path());
        found.sort();
        assert_eq!(found, vec![(DeviceId([1; 32]), one), (DeviceId([2; 32]), two)]);
        assert!(kept_phones(Path::new("/no/such/folder")).is_empty());
    }

    #[test]
    fn only_our_own_names_count() {
        let id = phone(3);
        assert!(is_kept_name(&format!("{id}-0123456789abcdef.jpg"), &id));
        assert!(!is_kept_name(&format!("{id}-0123456789abcdef.png"), &id));
        assert!(!is_kept_name(&format!("{id}-short.jpg"), &id));
        assert!(!is_kept_name(&format!("{id}x-0123456789abcdef.jpg"), &id));
        assert!(!is_kept_name(&format!("{}-0123456789abcdef.jpg", phone(4)), &id));
        assert!(is_kept_name("custom-0123456789abcdef.jpg", CUSTOM_PREFIX));
        assert_eq!(kept(Path::new("/no/such/folder"), &id), None);
    }

    #[test]
    fn the_custom_picture_is_a_phone_screens_shape() {
        let aspect = f64::from(CUSTOM_WIDTH) / f64::from(CUSTOM_HEIGHT);
        assert!((aspect - 9.0 / 19.5).abs() < 0.01, "{aspect}");
        assert!(file_name(CUSTOM_PREFIX, &jpeg(1)).starts_with("custom-"));
    }

    #[test]
    fn changing_mode_or_clearing_problem_clears_stale_custom_error() {
        with(|s| {
            s.mode = Some("theme".into());
            s.problem = "too_big".into();
        });
        assert_eq!(pick_state().1, "too_big");

        set_mode(WALLPAPER);
        assert_eq!(pick_state().1, "");

        with(|s| s.problem = "unreadable".into());
        clear_problem();
        assert_eq!(pick_state().1, "");

        with(|s| {
            s.mode = None;
            s.problem.clear();
            s.found = false;
        });
    }
}
