// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Phone notifications on this PC: app icons are saved for QML and toasts,
//! notifications become Windows toasts (removed again when the phone clears
//! them), and what the user does with a toast or the feed goes back to the
//! phone.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DataKey, DeviceId, Error, KeyProtector, NodeEvent, Notification, NotificationShown};

use crate::{
    core_host, icons, own_popups,
    platform::toast::{self, Toast, ToastEvent},
    state::{AppRule, Changes, ReplyState},
};

/// Local toast action ID for copying a detected one-time code.
pub const ACTION_COPY_OTP: &str = "copy_otp";

/// Whether incoming one-time codes are copied to the PC clipboard automatically.
static AUTO_COPY_OTP: AtomicBool = AtomicBool::new(false);
/// Whether a text or call notification clicked in the app's list opens in the
/// app (Messages, Calls) rather than in a window of the phone's app.
static OPEN_IN_APP: AtomicBool = AtomicBool::new(false);

/// Whether phone Do Not Disturb quiets phone notification pop-ups on the PC.
static SYNC_DND: AtomicBool = AtomicBool::new(false);
/// Pop-ups are paused for now, from the tray, Home or the command palette.
static PAUSED: AtomicBool = AtomicBool::new(false);
/// No pop-ups while this PC is locked.
static QUIET_WHEN_LOCKED: AtomicBool = AtomicBool::new(false);
static HOLD_WHEN_LOCKED: AtomicBool = AtomicBool::new(false);
/// How often the lock is looked at, for the phone to stop within moments of it.
const LOCK_LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// How often the lock is looked at on Windows while it reports locks and
/// unlocks as they happen: only in case one is missed.
#[cfg(windows)]
const LOCK_LOOK_WITH_EVENTS: std::time::Duration = std::time::Duration::from_secs(30);
/// After Windows reports a lock or unlock, the lock is looked at this often for
/// [`LOCK_FOLLOW_UP_FOR`]: the report can come a moment before the session
/// shows the change, and the next look would otherwise be the fallback's.
const LOCK_FOLLOW_UP_EVERY: std::time::Duration = std::time::Duration::from_millis(400);
const LOCK_FOLLOW_UP_FOR: std::time::Duration = std::time::Duration::from_secs(5);
/// Wakes [`start_lock_watch`] when the setting or the session's lock changes.
static LOCK_WATCH_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// Windows reported a lock or unlock since the watch last looked.
static SESSION_LOCK_CHANGED: AtomicBool = AtomicBool::new(false);

/// Keys that have a toast, per device, so a snapshot can remove the toasts
/// of notifications that went away meanwhile.
static TOASTED: Mutex<Option<HashMap<DeviceId, HashSet<String>>>> = Mutex::new(None);

/// Keys of live notifications that already have a toast with a `<progress>` bar,
/// so subsequent updates call [`toast::update_progress`] in place instead of
/// popping up a new toast.
static LIVE_TOASTS: Mutex<Option<HashSet<(DeviceId, String)>>> = Mutex::new(None);

/// Detected OTP codes by `(device, notification_key)` for active toasts, so
/// the code never needs to be placed in Windows toast XML action arguments.
static OTP_CODES: Mutex<Option<HashMap<(DeviceId, String), String>>> = Mutex::new(None);

/// Last auto-copied OTP and when it was copied, to avoid copying the same code
/// twice when both a notification and an SMS sync event arrive for one text.
static LAST_AUTO_OTP: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Nectar Island's floating pill shows new phone notifications right now
/// (macOS, with its Alerts on and nothing more important showing), so their
/// banners are left out: one notification never shows in two places.
static ISLAND_TAKES_ALERTS: AtomicBool = AtomicBool::new(false);

/// The notification just posted, when Nectar Island will alert for it
/// (non-live, allowed app, changed content, and kept in the feed). Only those
/// are left to the pill; live updates and anything the pill skips still get
/// their banner.
static POSTED_FOR_ISLAND: Mutex<Option<(DeviceId, String)>> = Mutex::new(None);

/// The notification just posted when that `(device, key)` was already in the
/// feed (including from a reconnect snapshot), so a silent `ONLY_ALERT_ONCE`
/// refresh updates the feed without popping a fresh banner (#1124).
static POSTED_EXISTING: Mutex<Option<(DeviceId, String)>> = Mutex::new(None);

fn toasted<T>(f: impl FnOnce(&mut HashMap<DeviceId, HashSet<String>>) -> T) -> T {
    f(TOASTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// What each pop-up of a chat (or with a reply box) shows. The notification under its key can
/// turn to another chat without the pop-up following, and an answer is for the one it shows.
/// Kept after the pop-up is taken down, for an answer that was on its way.
fn popup_chats<T>(f: impl FnOnce(&mut HashMap<(DeviceId, String), NotificationShown>) -> T) -> T {
    static CHATS: Mutex<Option<HashMap<(DeviceId, String), NotificationShown>>> = Mutex::new(None);
    f(CHATS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Whether the pop-up for `n`'s key shows another chat than `n` does now.
fn shows_another_chat(device: DeviceId, n: &Notification) -> bool {
    popup_chats(|c| c.get(&(device, n.key.clone())).is_some_and(|shown| !shown.is_still(n)))
}

fn live_toasts<T>(f: impl FnOnce(&mut HashSet<(DeviceId, String)>) -> T) -> T {
    f(LIVE_TOASTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new))
}

fn otp_codes<T>(f: impl FnOnce(&mut HashMap<(DeviceId, String), String>) -> T) -> T {
    f(OTP_CODES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

pub fn set_auto_copy_otp(on: bool) {
    AUTO_COPY_OTP.store(on, Ordering::Relaxed);
}

pub fn set_open_in_app(on: bool) {
    OPEN_IN_APP.store(on, Ordering::Relaxed);
}

pub fn auto_copy_otp_enabled() -> bool {
    AUTO_COPY_OTP.load(Ordering::Relaxed)
}

pub fn paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}

pub fn set_paused(on: bool) {
    PAUSED.store(on, Ordering::Relaxed);
}

/// Whether the Island's pill would show a new phone notification now (see
/// [`ISLAND_TAKES_ALERTS`]). Set by the Island as what it shows changes.
pub fn set_island_takes_alerts(on: bool) {
    ISLAND_TAKES_ALERTS.store(on, Ordering::Relaxed);
}

/// Whether the posted notification `(device, key)` is left to the Island:
/// it takes alerts, and the pill will alert for this post (`posted_for_island`).
fn left_to_island(
    takes_alerts: bool,
    posted_for_island: Option<&(DeviceId, String)>,
    device: DeviceId,
    key: &str,
) -> bool {
    takes_alerts && posted_for_island.is_some_and(|(d, k)| *d == device && k == key)
}

/// Whether the floating pill can be seen where it is. On a Mac it isn't over
/// full-screen apps, so it counts as seen only while the menu bar is on
/// screen, which NectarLink's menu bar item tells (with the item hidden or
/// behind the camera housing that can't be told, so the banner shows too).
fn pill_in_sight() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::platform::tray::item_in_sight()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn set_hold_when_locked(on: bool) {
    HOLD_WHEN_LOCKED.store(on, Ordering::Relaxed);
    LOCK_WATCH_WAKE.notify_one();
}

/// Windows reported that the session was locked or unlocked
/// (`WM_WTSSESSION_CHANGE`): the lock watch looks at once, and again shortly
/// after in case the session didn't show it yet.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn session_lock_changed() {
    SESSION_LOCK_CHANGED.store(true, Ordering::Release);
    LOCK_WATCH_WAKE.notify_one();
    crate::discord_presence::session_lock_changed();
    crate::deck::session_lock_changed();
}

/// How long the lock watch waits before its next look: `poll_every`, or
/// sooner while following up a reported lock or unlock (until `follow_up_until`).
fn next_lock_look(
    poll_every: std::time::Duration,
    follow_up_until: Option<std::time::Instant>,
    now: std::time::Instant,
) -> std::time::Duration {
    match follow_up_until {
        Some(until) if now < until => poll_every.min(LOCK_FOLLOW_UP_EVERY),
        _ => poll_every,
    }
}

/// What a look at the lock changes: `Some` when phones need telling.
fn hold_change(holding: bool, wanted: bool, locked: impl FnOnce() -> bool) -> Option<bool> {
    let hold = wanted && locked();
    (hold != holding).then_some(hold)
}

/// Keeps phones' notifications off this PC while it's locked, if the user asked.
pub fn start_lock_watch() {
    core_host::spawn(async {
        let Some(node) = core_host::wait_for_node().await else { return };
        let mut holding = false;
        // Until when a reported lock or unlock is followed up.
        let mut follow_up_until = None;
        loop {
            // Keeps a wake-up that comes while this looks (`notify_one`).
            let wake = LOCK_WATCH_WAKE.notified();
            if SESSION_LOCK_CHANGED.swap(false, Ordering::AcqRel) {
                follow_up_until = Some(std::time::Instant::now() + LOCK_FOLLOW_UP_FOR);
            }
            let wanted = HOLD_WHEN_LOCKED.load(Ordering::Relaxed);
            if let Some(hold) = hold_change(holding, wanted, crate::platform::session_locked) {
                node.hold_notifications(hold).await;
                holding = hold;
                // The change showed: nothing left to follow up.
                follow_up_until = None;
            }
            if !wanted && !holding {
                wake.await;
                continue;
            }
            if !holding && !core_host::has_online_device() {
                tokio::select! {
                    () = wake => {}
                    () = core_host::wait_for_online_device() => {}
                }
                continue;
            }
            #[cfg(windows)]
            let poll_every = if crate::platform::tray::has_session_notifications() {
                LOCK_LOOK_WITH_EVENTS
            } else {
                LOCK_LOOK_EVERY
            };
            #[cfg(not(windows))]
            let poll_every = LOCK_LOOK_EVERY;
            let wait = next_lock_look(poll_every, follow_up_until, std::time::Instant::now());
            tokio::select! {
                () = wake => {}
                () = tokio::time::sleep(wait) => {}
            }
        }
    });
}

pub fn set_quiet_when_locked(on: bool) {
    QUIET_WHEN_LOCKED.store(on, Ordering::Relaxed);
}

/// Whether a notification stays in the feed without popping up. `locked` is
/// asked only when it matters: finding out can take a moment.
fn stays_quiet(paused: bool, quiet_when_locked: bool, locked: impl FnOnce() -> bool) -> bool {
    paused || (quiet_when_locked && locked())
}

/// Whether pop-ups stay quiet now: paused, or the PC is locked and the user
/// asked for quiet then.
pub(crate) fn quiet_now() -> bool {
    stays_quiet(paused(), QUIET_WHEN_LOCKED.load(Ordering::Relaxed), crate::platform::session_locked)
}

/// Whether the user asked the phone's Do Not Disturb to quiet pop-ups here;
/// incoming calls follow it too (#1058, `calls::dnd_keeps_quiet`).
pub(crate) fn follows_phone_dnd() -> bool {
    SYNC_DND.load(Ordering::Relaxed)
}

pub fn set_sync_dnd(on: bool) {
    SYNC_DND.store(on, Ordering::Relaxed);
    if on {
        let dnd_devices: Vec<DeviceId> = core_host::host()
            .hub
            .read(|s| s.toggles.iter().filter(|(_, t)| t.dnd).map(|(id, _)| *id).collect());
        for device in dnd_devices {
            quiet_device_toasts(device);
        }
    }
}

fn quiet_device_toasts(device: DeviceId) {
    toasted(|t| t.remove(&device));
    live_toasts(|l| l.retain(|(d, _)| *d != device));
    remove_popups_of(device);
    drop_popup_pictures(|d, _| *d == device);
}

/// Extracts a one-time code from a phone notification, if present.
///
/// Checks the notification body first. If the keyword is in the title and the
/// code is in the body (e.g. title `"Verification code"`, body `"482913"`),
/// matches the combined text only when the extracted digits come from the body
/// (so a phone number in the title is never mistaken for a code).
pub fn notification_otp(n: &Notification) -> Option<String> {
    let text = n.text.as_deref().unwrap_or_default();
    if let Some(code) = nectarlink_core::otp::one_time_code(text) {
        return Some(code);
    }
    if let Some(title) = n.title.as_deref().filter(|t| !t.trim().is_empty())
        && !text.trim().is_empty()
    {
        let combined = format!("{title}: {text}");
        if let Some(code) = nectarlink_core::otp::one_time_code(&combined)
            && (text.contains(&code)
                || (code.len() == 6 && text.contains(&format!("{}-{}", &code[..3], &code[3..]))))
        {
            return Some(code);
        }
    }
    None
}

/// Copies a one-time code to the PC clipboard without syncing it back to any
/// phone or keeping it in any clipboard history (ours or Windows'). Never
/// logs the code.
pub fn copy_otp(code: &str) {
    copy_otp_as(code, false);
}

/// [`copy_otp`]; `automatically` when no one asked, which takes it off the
/// clipboard again later (`crate::otp::copied`).
fn copy_otp_as(code: &str, automatically: bool) {
    let trimmed = code.trim();
    if trimmed.is_empty() || crate::platform::session_locked() {
        return;
    }
    if let Ok(mark) = crate::platform::clipboard::write_secret(trimmed) {
        crate::otp::copied(trimmed, automatically, mark);
        crate::bridge::app::show_message(tr!("Notifications", "Code copied"));
    }
}

/// A one-time code arrived from the phone: kept for the shortcut that types
/// it, and copied when the setting says so.
pub fn otp_received(code: &str) {
    // Both text messages and notifications arrive here. Codes always wait
    // for an unlocked session, even when pop-ups are allowed while locked.
    if stays_quiet(paused(), true, crate::platform::session_locked) {
        return;
    }
    crate::otp::received(code);
    maybe_auto_copy_otp(code);
}

/// Copies a notification's text, with its title on the line before when
/// there is one (#526).
pub fn copy_text(title: &str, text: &str) {
    let copied = notification_text(title, text);
    if copied.is_empty() {
        return;
    }
    if crate::platform::clipboard::write(&copied).is_ok() {
        crate::bridge::app::show_message(tr!("Notifications", "Copied"));
    }
}

/// `title` and `text` as copied: each trimmed, the title on its own line.
pub(crate) fn notification_text(title: &str, text: &str) -> String {
    match (title.trim(), text.trim()) {
        ("", text) => text.to_owned(),
        (title, "") => title.to_owned(),
        (title, text) => format!("{title}\n{text}"),
    }
}

/// Automatically copies `code` when the "Copy codes automatically" setting is
/// enabled, deduplicating identical codes within 10 seconds.
pub fn maybe_auto_copy_otp(code: &str) {
    if !AUTO_COPY_OTP.load(Ordering::Relaxed) {
        return;
    }
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return;
    }
    let now = Instant::now();
    {
        let mut last = LAST_AUTO_OTP.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((prev, when)) = last.as_ref()
            && prev == trimmed
            && now.duration_since(*when) < Duration::from_secs(10)
        {
            return;
        }
        *last = Some((trimmed.to_owned(), now));
    }
    copy_otp_as(trimmed, true);
}

/// Pictures from notifications, kept a day longer than their history lasts.
fn keep_images() -> std::time::Duration {
    std::time::Duration::from_secs((u64::from(crate::state::history_days()) + 1) * 24 * 3600)
}

pub(crate) fn images_dir() -> std::path::PathBuf {
    core_host::host().data_dir.join("cache").join("images")
}

/// [`images_dir`], when the host has been started (unit tests run without one).
pub(crate) fn try_images_dir() -> Option<std::path::PathBuf> {
    core_host::try_host().map(|h| h.data_dir.join("cache").join("images"))
}

/// What seals the pictures: a key of this run's own, never written anywhere.
/// They're only shown while the app runs (the phone sends them again after
/// that), so what's left on the disk, even by a crash, opens for nobody.
fn picture_key() -> std::io::Result<&'static DataKey> {
    static KEY: OnceLock<Option<DataKey>> = OnceLock::new();
    KEY.get_or_init(|| DataKey::for_this_run().ok())
        .as_ref()
        .ok_or_else(|| std::io::Error::other("no key for pictures"))
}

/// The picture sealed at `path`.
fn open_picture_file(path: &Path) -> std::io::Result<Vec<u8>> {
    picture_key()?.unprotect(&std::fs::read(path)?)
}

/// How high each picture saved this run is for its width, by its file's name:
/// a list leaves the room for one before it has loaded.
fn shapes<T>(f: impl FnOnce(&mut HashMap<String, f32>) -> T) -> T {
    static SHAPES: Mutex<Option<HashMap<String, f32>>> = Mutex::new(None);
    f(SHAPES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// More than the feeds of a few phones hold; past it they're noted anew.
const SHAPES_KEPT: usize = 2000;

fn note_shape(name: &str, picture: &[u8]) {
    shapes(|known| {
        if known.contains_key(name) {
            return;
        }
        if known.len() >= SHAPES_KEPT {
            known.clear();
        }
        if let Some((width, height)) = picture_size(picture) {
            known.insert(name.to_owned(), height as f32 / width as f32);
        }
    });
}

/// The notification picture `name`'s height for its width, or 0 when it isn't known.
pub fn picture_shape(name: &str) -> f32 {
    shapes(|known| known.get(name).copied().unwrap_or(0.0))
}

/// The width and height a JPEG or PNG says it has. `None` for others, and for a
/// photo with camera data, which may say to turn it.
fn picture_size(picture: &[u8]) -> Option<(u32, u32)> {
    let be = |at: usize, len: usize| {
        picture.get(at..at + len).map(|b| b.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)))
    };
    let known = |width: u32, height: u32| (width > 0 && height > 0).then_some((width, height));
    if picture.starts_with(b"\x89PNG\r\n\x1a\n") {
        return known(be(16, 4)?, be(20, 4)?);
    }
    if !picture.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    // Each segment: FF, what it is, its length with these two bytes.
    let mut at = 2;
    loop {
        let (mark, len) = (be(at, 2)?, be(at + 2, 2)? as usize);
        match mark {
            // The frame: its precision, then the height and the width. Not C4, C8
            // and CC, which are tables.
            0xFFC0..=0xFFCF if !matches!(mark, 0xFFC4 | 0xFFC8 | 0xFFCC) => {
                return known(be(at + 7, 2)?, be(at + 5, 2)?);
            }
            0xFFE1 if picture.get(at + 4..at + 8) == Some(b"Exif") => return None,
            // The picture itself, or no JPEG after all.
            0xFFDA | 0..=0xFEFF => return None,
            _ => at += 2 + len.max(2),
        }
    }
}

/// The notification picture `name` (a file's name in [`images_dir`]) as a data
/// URL for QML, or "".
pub fn picture_url(name: &str) -> String {
    if !is_notification_image_file(name) {
        return String::new();
    }
    match open_picture_file(&images_dir().join(name)) {
        Ok(picture) => format!("data:image/jpeg;base64,{}", data_encoding::BASE64.encode(&picture)),
        Err(e) => {
            tracing::debug!(error = %e, "can't open a notification picture");
            String::new()
        }
    }
}

/// Opens the notification picture `name` in the system's app for pictures. That
/// app reads a plain copy, which stays until this one quits.
pub fn open_picture(name: &str) {
    if !is_notification_image_file(name) {
        return;
    }
    let data_dir = &core_host::host().data_dir;
    match plain_copy(data_dir, &images_dir().join(name), "opened") {
        Ok(copy) => crate::transfers::open(&copy),
        Err(e) => tracing::warn!(error = %e, "can't open a notification picture"),
    }
}

/// Where plain copies of pictures are while something outside the app shows them.
fn plain_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("pictures-shown")
}

/// Puts a plain copy of the sealed picture at `sealed` where another program can
/// read it. `for_whom` keeps the copies for a pop-up and for an app apart.
fn plain_copy(data_dir: &Path, sealed: &Path, for_whom: &str) -> std::io::Result<PathBuf> {
    let picture = open_picture_file(sealed)?;
    let dir = plain_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    let name = sealed.file_stem().unwrap_or_default().to_string_lossy();
    let copy = dir.join(format!("{for_whom}-{name}.jpg"));
    nectarlink_core::state_file::write_private(&copy, &picture)?;
    Ok(copy)
}

/// The plain picture each pop-up shows, by device and key: the system reads the
/// file itself, also when it shows the pop-up again in its list.
fn popup_pictures<T>(f: impl FnOnce(&mut HashMap<(DeviceId, String), PathBuf>) -> T) -> T {
    static SHOWN: Mutex<Option<HashMap<(DeviceId, String), PathBuf>>> = Mutex::new(None);
    f(SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// The pop-ups `gone` picks out went away, so their plain pictures do too.
fn drop_popup_pictures(gone: impl Fn(&DeviceId, &str) -> bool) {
    popup_pictures(|shown| {
        shown.retain(|(device, key), copy| {
            let keep = !gone(device, key);
            if !keep {
                let _ = std::fs::remove_file(copy);
            }
            keep
        });
    });
}

/// Saves the pictures an event's notifications carry, sealed; returns where each
/// went by device and key, or `None` for a notification without one.
fn save_images(event: &NodeEvent) -> Vec<((DeviceId, String), Option<std::path::PathBuf>)> {
    let (device, items): (DeviceId, Vec<&Notification>) = match event {
        NodeEvent::NotificationsReset { device, items } => (*device, items.iter().collect()),
        NodeEvent::NotificationPosted { device, notification } => (*device, vec![notification]),
        _ => return Vec::new(),
    };
    let dir = images_dir();
    items
        .into_iter()
        .filter_map(|n| {
            let Some(image) = n.image.as_ref().filter(|i| crate::icons::is_picture(i)) else {
                return Some(((device, n.key.clone()), None));
            };
            // Named after the notification and the picture: an update with a
            // new picture gets a new file (the UI caches by name).
            let name = format!(
                "{:016x}{PICTURE_SUFFIX}",
                fnv(&[device.to_string().as_bytes(), n.key.as_bytes(), image])
            );
            note_shape(&name, image);
            let path = dir.join(name);
            let saved = std::fs::create_dir_all(&dir).and_then(|()| {
                // It comes again with every list the phone sends.
                if open_picture_file(&path).is_ok() {
                    return Ok(());
                }
                std::fs::write(&path, picture_key()?.protect(image)?)
            });
            match saved {
                Ok(()) => Some(((device, n.key.clone()), Some(path))),
                Err(e) => {
                    tracing::debug!(error = %e, "can't save a notification picture");
                    None
                }
            }
        })
        .collect()
}

/// The most the notifications' pictures may take on the disk.
const MAX_IMAGE_BYTES: u64 = 200 * 1024 * 1024;

/// Deletes notification pictures older than the configured retention period, and the oldest
/// ones while they take too much room. A notification that's still up keeps its own,
/// however old it is.
pub fn prune_images() {
    let shown: Vec<PathBuf> =
        core_host::host().hub.read(|s| s.notification_images.values().cloned().collect());
    remove_images(&images_dir(), Some(keep_images()), &shown);
    remove_oldest_images(&images_dir(), MAX_IMAGE_BYTES);
}

/// Deletes the oldest notification pictures in `dir` until the rest take at most `room` bytes.
fn remove_oldest_images(dir: &Path, room: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut pictures: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_notification_image_file))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    pictures.sort_by_key(|(at, _, _)| std::cmp::Reverse(*at));
    let mut taken = 0u64;
    for (_, size, path) in pictures {
        taken = taken.saturating_add(size);
        if taken > room {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Sealed pictures. The same names with `.jpg` are plain ones from 0.1.7 and
/// earlier, which only ever go.
const PICTURE_SUFFIX: &str = ".pic";

fn is_notification_image_file(name: &str) -> bool {
    name.strip_suffix(PICTURE_SUFFIX)
        .or_else(|| name.strip_suffix(".jpg"))
        .is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Immediately removes cached notification images, and the plain copies made of
/// them.
pub fn clear_cached_images() {
    popup_pictures(HashMap::clear);
    clear_cached_images_at(&core_host::host().data_dir);
}

/// [`clear_cached_images`] before the host is started.
pub fn clear_cached_images_at(data_dir: &Path) {
    remove_images(&data_dir.join("cache").join("images"), None, &[]);
    let _ = std::fs::remove_dir_all(plain_dir(data_dir));
}

/// Deletes the notification pictures in `dir` older than `keep`, but for what's `shown`.
fn remove_images(dir: &std::path::Path, keep: Option<std::time::Duration>, shown: &[PathBuf]) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(is_notification_image_file)
            && keep.is_none_or(|age| {
                entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| now.duration_since(t).unwrap_or_default() > age)
            })
            && !shown.contains(&entry.path())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Total byte size of cached notification images on disk.
pub fn cached_image_bytes() -> u64 {
    let Ok(entries) = std::fs::read_dir(images_dir()) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let name_str = name.to_str()?;
            if !is_notification_image_file(name_str) {
                return None;
            }
            let meta = e.metadata().ok()?;
            meta.is_file().then_some(meta.len())
        })
        .sum()
}

fn fnv(parts: &[&[u8]]) -> u64 {
    parts.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, part| {
        part.iter().fold(hash, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
    })
}

/// Saves the app icons an event carries; returns where each app's went.
fn save_icons(event: &NodeEvent) -> Vec<(String, std::path::PathBuf)> {
    let items: Vec<&Notification> = match event {
        NodeEvent::NotificationsReset { items, .. } => items.iter().collect(),
        NodeEvent::NotificationPosted { notification, .. } => vec![notification],
        _ => return Vec::new(),
    };
    let data_dir = &core_host::host().data_dir;
    items
        .into_iter()
        .filter_map(|n| {
            let icon = n.icon.as_ref()?;
            match icons::save(data_dir, &n.app, icon) {
                Ok(path) => Some((n.app.clone(), path)),
                Err(e) => {
                    tracing::debug!(app = %n.app, error = %e, "can't save an app icon");
                    None
                }
            }
        })
        .collect()
}

/// Whether a silent notification update should stay quiet instead of popping a
/// fresh desktop toast (#1124). Live updates keep updating their progress bar.
fn suppress_silent_update(silent: bool, is_live: bool, seen_before: bool) -> bool {
    silent && !is_live && seen_before
}

/// For a notification whose app has the rule "Not when open on PC": the app,
/// and whether its version for this PC is open now.
fn open_here(event: &NodeEvent) -> Option<(&str, bool)> {
    let NodeEvent::NotificationPosted { notification, .. } = event else { return None };
    let app = notification.app.as_str();
    let asks = core_host::host().hub.read(|s| s.app_rule(app) == AppRule::NotWhenOpen);
    asks.then(|| (app, crate::desktop_apps::is_open(app)))
}

/// Folds an event into the hub, saving icons first.
pub fn apply(event: &NodeEvent) {
    let mut island_alerted = None;
    let mut existed_before = None;
    let icons = save_icons(event);
    let images = save_images(event);
    let open_here = open_here(event);
    let mut replaced = Vec::new();
    core_host::host().hub.update(|s| {
        let before_pictures: Vec<PathBuf> =
            images.iter().filter_map(|(key, _)| s.notification_images.get(key).cloned()).collect();
        let before = s.notification_alert_revision;
        if let Some((app, open)) = open_here {
            s.set_open_here(app, open);
        }
        if let NodeEvent::NotificationPosted { device, notification } = event
            && s.notifications.iter().any(|v| v.device == *device && v.notification.key == notification.key)
        {
            existed_before = Some((*device, notification.key.clone()));
        }
        let mut changes = Changes::NONE;
        for (app, path) in icons {
            changes |= s.set_app_icon(&app, path);
        }
        changes |= s.apply_with_images(event, images);
        // The last pictures of notifications that have another now, or none: nothing shows them.
        replaced = before_pictures;
        replaced.retain(|old| !s.notification_images.values().any(|path| path == old));
        if cfg!(target_os = "macos")
            && s.notification_alert_revision != before
            && let NodeEvent::NotificationPosted { device, notification } = event
        {
            island_alerted = Some((*device, notification.key.clone()));
        }
        changes
    });
    for picture in replaced {
        let _ = std::fs::remove_file(picture);
    }
    if matches!(event, NodeEvent::NotificationPosted { .. }) {
        *POSTED_EXISTING.lock().unwrap_or_else(|e| e.into_inner()) = existed_before;
    }
    if cfg!(target_os = "macos") && matches!(event, NodeEvent::NotificationPosted { .. }) {
        *POSTED_FOR_ISLAND.lock().unwrap_or_else(|e| e.into_inner()) = island_alerted;
    }
}

/// Shows, updates or removes toasts after an event.
pub fn update_toasts(event: &NodeEvent) {
    match event {
        NodeEvent::NotificationPosted { device, notification } => show(*device, notification),
        NodeEvent::NotificationRemoved { device, key } => {
            toasted(|t| t.get_mut(device).map(|keys| keys.remove(key)));
            live_toasts(|l| l.remove(&(*device, key.clone())));
            otp_codes(|c| c.remove(&(*device, key.clone())));
            popup_chats(|c| c.remove(&(*device, key.clone())));
            remove_popup(*device, key);
            drop_popup_pictures(|d, k| d == device && k == key);
        }
        NodeEvent::NotificationsReset { device, items } => {
            crate::otp::clock_seen(*device, items.iter().map(|n| n.when));
            for n in items {
                if shows_another_chat(*device, n) {
                    take_down(*device, &n.key);
                }
                let rule = core_host::host().hub.read(|s| s.app_rule(&n.app));
                if let Some(code) = visible_code(n, rule) {
                    otp_codes(|c| c.insert((*device, n.key.clone()), code));
                } else {
                    otp_codes(|c| c.remove(&(*device, n.key.clone())));
                }
            }
            let keep: HashSet<&str> = items.iter().map(|n| n.key.as_str()).collect();
            let gone: Vec<String> = toasted(|t| {
                let keys = t.entry(*device).or_default();
                let gone = keys.iter().filter(|k| !keep.contains(k.as_str())).cloned().collect();
                keys.retain(|k| keep.contains(k.as_str()));
                gone
            });
            live_toasts(|l| l.retain(|(d, k)| d != device || keep.contains(k.as_str())));
            otp_codes(|c| c.retain(|(d, k), _| d != device || keep.contains(k.as_str())));
            popup_chats(|c| c.retain(|(d, k), _| d != device || keep.contains(k.as_str())));
            for key in gone {
                remove_popup(*device, &key);
            }
            drop_popup_pictures(|d, k| d == device && !keep.contains(k));
        }
        NodeEvent::PhoneToggles { device, toggles } => {
            if SYNC_DND.load(Ordering::Relaxed) && toggles.dnd {
                quiet_device_toasts(*device);
            }
        }
        // The phone moved away and holds its notifications (#862): what
        // popped up before goes too, so nothing stays on an unattended screen.
        NodeEvent::Proximity { device, view: Some(view) } if view.notifications_held() => {
            quiet_device_toasts(*device);
        }
        NodeEvent::DeviceRemoved(device) => {
            toasted(|t| t.remove(device));
            live_toasts(|l| l.retain(|(d, _)| d != device));
            otp_codes(|c| c.retain(|(d, _), _| d != device));
            popup_chats(|c| c.retain(|(d, _), _| d != device));
            remove_popups_of(*device);
            drop_popup_pictures(|d, _| d == device);
        }
        _ => {}
    }
}

fn live_toast_progress(n: &Notification) -> Option<toast::Progress> {
    let live = n.live.as_ref()?;
    let status = live
        .chip
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(n.text.as_deref().filter(|s| !s.is_empty()))
        .unwrap_or("Live")
        .to_owned();
    let (value, label) = if live.indeterminate {
        (None, String::new())
    } else if let (Some(progress), Some(max)) = (live.progress, live.max)
        && max > 0
    {
        let ratio = (f64::from(progress) / f64::from(max)).clamp(0.0, 1.0);
        let pct = ((ratio * 100.0).round() as u32).min(100);
        (Some(ratio), format!("{pct}%"))
    } else {
        (None, live.chip.clone().unwrap_or_default())
    };
    Some(toast::Progress { status, value, label })
}

fn visible_code(n: &Notification, rule: AppRule) -> Option<String> {
    (rule != AppRule::Hidden).then(|| notification_otp(n)).flatten()
}

fn show(device: DeviceId, n: &Notification) {
    // Whether or not a new pop-up comes for it: the old one's reply box is for someone else.
    if shows_another_chat(device, n) {
        take_down(device, &n.key);
    }
    // Cleared here already: the same post sent again doesn't pop up again.
    if core_host::host().hub.read(|s| s.is_cleared(device, n)) {
        return;
    }
    let (device_name, icon, rule, pops_up, image, phone_dnd) = core_host::host().hub.read(|s| {
        let dnd = s.toggles.get(&device).is_some_and(|t| t.dnd);
        (
            s.name_of(&device),
            s.app_icons.get(&n.app).cloned(),
            s.app_rule(&n.app),
            s.pops_up(n),
            s.notification_images.get(&(device, n.key.clone())).cloned(),
            dnd,
        )
    });
    let otp = visible_code(n, rule);
    if let Some(code) = &otp {
        otp_codes(|c| c.insert((device, n.key.clone()), code.clone()));
        // Not one from hours ago whose app posts it again: it would take the place of what's
        // on the clipboard.
        if crate::otp::just_came(device, &n.key, code, n.when) {
            otp_received(code);
        }
    } else {
        otp_codes(|c| c.remove(&(device, n.key.clone())));
    }
    // Its app is open here now: a pop-up from before would keep the old text.
    if !pops_up && rule == AppRule::NotWhenOpen {
        take_down(device, &n.key);
    }
    // The user chose no pop-ups (or nothing at all) for this app, or the phone
    // is in Do Not Disturb while DND quieting is turned on.
    // Nor does the user's own message pop up, when its app adds it to the conversation (#1917).
    if !pops_up || (SYNC_DND.load(Ordering::Relaxed) && phone_dnd) || crate::state::is_own_message(n) {
        return;
    }
    // The phone app's notification of a call that NectarLink shows itself.
    if crate::calls::is_phone_call_notification(n) && crate::calls::shows_phone_call(device) {
        return;
    }
    // One of our own that's up takes every change where it is, and only it does.
    // It isn't seen while it's quiet here, and mustn't come back with old words. A new one
    // waits for the end of a pause.
    let own_is_up = own_popups::has(device, &n.key);
    let own = pops_up_as_own(own_popups::wanted(&n.app), own_is_up, n.silent);
    let paused = paused();
    // Paused, only one of our own still depends on it: finding out can take a moment.
    let locked = (own || !paused)
        && stays_quiet(false, QUIET_WHEN_LOCKED.load(Ordering::Relaxed), crate::platform::session_locked);
    let quiet = paused || locked;
    if stays_away(paused, locked, own, own_is_up) {
        return;
    }
    crate::media_interruptions::notification(n.sounded && !n.silent && !quiet);
    let posted_for_island = POSTED_FOR_ISLAND.lock().unwrap_or_else(|e| e.into_inner()).take();
    let was_existing = POSTED_EXISTING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .is_some_and(|(d, k)| d == device && k == n.key);
    let takes_alerts = ISLAND_TAKES_ALERTS.load(Ordering::Relaxed) && pill_in_sight();
    if left_to_island(takes_alerts, posted_for_island.as_ref(), device, &n.key) {
        return;
    }
    let progress = live_toast_progress(n);
    let id = (device, n.key.clone());
    if own_is_up && own {
        // Below, as a new one is.
    } else if let Some(prog) = &progress {
        let already_shown = live_toasts(|l| l.contains(&id));
        if already_shown {
            toast::update_progress(&device.to_string(), &n.key, prog.clone());
            return;
        }
    } else {
        live_toasts(|l| l.remove(&id));
    }
    // Android still reports an ONLY_ALERT_ONCE notification when its app
    // re-posts it (for instance Telegram cold-starting hours later). That
    // update is silent on the phone, so it refreshes the feed here without
    // popping a fresh banner (#1124).
    let already_toasted = toasted(|t| t.get(&device).is_some_and(|keys| keys.contains(&n.key)));
    if !(own_is_up && own)
        && suppress_silent_update(n.silent, progress.is_some(), already_toasted || was_existing)
    {
        return;
    }
    let mut actions: Vec<(String, String)> = Vec::new();
    if otp.is_some() {
        actions.push((ACTION_COPY_OTP.to_owned(), tr!("Notifications", "Copy code")));
    }
    actions.extend(n.actions.iter().filter(|a| !a.reply).map(|a| (a.id.clone(), a.title.clone())));
    let reply = n.actions.iter().find(|a| a.reply);
    // The one this replaces showed its own.
    drop_popup_pictures(|d, k| *d == device && k == n.key);
    // Ours reads the sealed one.
    let own_image = image
        .as_deref()
        .and_then(|sealed| Some(sealed.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let image = image.filter(|_| !own).and_then(|sealed| {
        plain_copy(&core_host::host().data_dir, &sealed, "popup")
            .inspect_err(|e| tracing::debug!(error = %e, "a pop-up goes without its picture"))
            .ok()
    });
    if let Some(copy) = &image {
        popup_pictures(|shown| shown.insert((device, n.key.clone()), copy.clone()));
    }
    let toast = Toast {
        device: device.to_string(),
        key: n.key.clone(),
        title: n.title.clone().unwrap_or_else(|| n.app_name.clone()),
        body: n.text.clone().unwrap_or_default(),
        attribution: match device_name {
            Some(name) => format!("{} · {name}", n.app_name),
            None => n.app_name.clone(),
        },
        icon,
        image,
        actions,
        reply: reply.map(|a| (a.id.clone(), a.title.clone())),
        silent: n.silent,
        progress: progress.clone(),
        call: false,
        persistent: false,
    };
    toasted(|t| t.entry(device).or_default().insert(n.key.clone()));
    // Not a live one's: its title changes as it goes.
    let answers_someone = progress.is_none() && (n.conversation.is_some() || reply.is_some());
    popup_chats(|c| {
        if answers_someone {
            c.insert(id.clone(), NotificationShown::of(n));
        } else {
            c.remove(&id);
        }
    });
    let alerts = !n.silent && !quiet && !(own_is_up && progress.is_some());
    if progress.is_some() {
        live_toasts(|l| l.insert(id));
    }
    // Never both: the other kind may still be up from before.
    if own {
        toast::remove(&device.to_string(), &n.key);
        own_popups::show(device, &n.app, toast, own_image, alerts);
    } else {
        own_popups::remove(device, &n.key);
        toast::show(toast);
    }
}

/// Whether a notification pops up as one of NectarLink's own rather than the
/// system's. What's silent on the phone goes quietly to the system's list, but
/// for a change to one that's up.
fn pops_up_as_own(wanted: bool, is_up: bool, silent: bool) -> bool {
    wanted && (is_up || !silent)
}

/// Whether a notification gets no pop-up now, nor a change to one. One of our `own` that's up
/// takes each change out of sight, and a new one waits there while pop-ups are paused.
fn stays_away(paused: bool, locked: bool, own: bool, own_is_up: bool) -> bool {
    (paused || locked) && !(own && (own_is_up || !locked))
}

/// Removes the pop-up, whichever kind it is.
fn remove_popup(device: DeviceId, key: &str) {
    own_popups::remove(device, key);
    toast::remove(&device.to_string(), key);
}

/// Removes every pop-up of a device.
fn remove_popups_of(device: DeviceId) {
    own_popups::remove_device(device);
    toast::remove_device(&device.to_string());
}

/// Removes a notification's pop-up, if it had one; the notification stays.
fn take_down(device: DeviceId, key: &str) {
    live_toasts(|l| l.remove(&(device, key.to_owned())));
    if toasted(|t| t.get_mut(&device).is_some_and(|keys| keys.remove(key))) {
        remove_popup(device, key);
    }
}

/// NectarLink shows `device`'s call now: the phone app's pop-up of it goes, if it came first.
pub fn phone_call_shown(device: DeviceId) {
    if !crate::calls::shows_phone_call(device) {
        return;
    }
    let keys: Vec<String> = core_host::host().hub.read(|s| {
        s.notifications
            .iter()
            .filter(|n| n.device == device && crate::calls::is_phone_call_notification(&n.notification))
            .map(|n| n.notification.key.clone())
            .collect()
    });
    for key in keys {
        take_down(device, &key);
    }
}

/// What the user did with a toast.
pub fn on_toast(event: ToastEvent) {
    // Received-file toasts: open the file, or show it in its folder.
    match &event {
        ToastEvent::Opened { device, key } if device == crate::transfers::TOAST_GROUP => {
            return crate::transfers::open(std::path::Path::new(key));
        }
        ToastEvent::Action { device, key, action } if device == crate::transfers::TOAST_GROUP => {
            if action == crate::transfers::ACTION_ACCEPT {
                return crate::transfers::accept(key.strip_prefix("req:").unwrap_or(key));
            }
            if action == crate::transfers::ACTION_DECLINE {
                return crate::transfers::cancel(key.strip_prefix("req:").unwrap_or(key));
            }
            if action == crate::transfers::ACTION_OPEN {
                return crate::transfers::open(std::path::Path::new(key));
            }
            return crate::transfers::show_in_folder(std::path::Path::new(key));
        }
        ToastEvent::Dismissed { device, .. } if device == crate::transfers::TOAST_GROUP => return,
        // Sends from Explorer: open the app, or cancel.
        ToastEvent::Action { device, key, action } if device == crate::send_to::TOAST_GROUP => {
            if action == crate::send_to::ACTION_CANCEL {
                crate::transfers::cancel(key);
            }
            return;
        }
        ToastEvent::Dismissed { device, .. } if device == crate::send_to::TOAST_GROUP => return,
        // A phone views this PC: Stop sharing, or open the app.
        ToastEvent::Action { device, key, action } if device == crate::second_phone::TOAST_GROUP => {
            return crate::second_phone::on_toast(key, Some(action.as_str()));
        }
        ToastEvent::Opened { device, key } if device == crate::second_phone::TOAST_GROUP => {
            return crate::second_phone::on_toast(key, None);
        }
        ToastEvent::Dismissed { device, .. } if device == crate::second_phone::TOAST_GROUP => return,
        ToastEvent::Action { device, action, .. } if device == crate::sharing_sign::TOAST_GROUP => {
            return crate::sharing_sign::on_toast(Some(action.as_str()));
        }
        ToastEvent::Opened { device, .. } if device == crate::sharing_sign::TOAST_GROUP => {
            return crate::sharing_sign::on_toast(None);
        }
        ToastEvent::Dismissed { device, .. } if device == crate::sharing_sign::TOAST_GROUP => return,
        // "Update" on the update notice. The window shows how far it is, and is where
        // it says why one failed.
        ToastEvent::Action { device, .. } if device == crate::updater::TOAST_GROUP => {
            crate::bridge::app::request_activation();
            return crate::bridge::updater::install_update_in_background();
        }
        ToastEvent::Dismissed { device, .. } if device == crate::updater::TOAST_GROUP => return,
        ToastEvent::Opened { device, .. } if device == crate::updater::TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        // The core stopped: Reopen, or open the app, which says more.
        ToastEvent::Action { device, action, .. } if device == crate::core_stop::TOAST_GROUP => {
            if action == crate::core_stop::ACTION_REOPEN {
                crate::core_stop::reopen();
            }
            return;
        }
        ToastEvent::Dismissed { device, .. } if device == crate::core_stop::TOAST_GROUP => return,
        ToastEvent::Opened { device, .. } if device == crate::core_stop::TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        // New photos: open, save or copy one.
        ToastEvent::Opened { device, key } if device == crate::photos::TOAST_GROUP => {
            return crate::photos::on_toast(key, None);
        }
        ToastEvent::Action { device, key, action } if device == crate::photos::TOAST_GROUP => {
            return crate::photos::on_toast(key, Some(action));
        }
        ToastEvent::Dismissed { device, .. } if device == crate::photos::TOAST_GROUP => return,
        // Calls: answer, decline or silence; dismissing only hides it.
        ToastEvent::Action { device, key, action } if device == crate::calls::TOAST_GROUP => {
            return crate::calls::on_toast(key, action);
        }
        ToastEvent::Dismissed { device, .. } if device == crate::calls::TOAST_GROUP => return,
        // A folder sync's progress: opening shows Files & Sync's list.
        ToastEvent::Dismissed { device, .. } | ToastEvent::Action { device, .. }
            if device == crate::folder_sync::TOAST_GROUP =>
        {
            return;
        }
        ToastEvent::Opened { device, .. } if device == crate::folder_sync::TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        ToastEvent::Dismissed { device, .. } | ToastEvent::Action { device, .. }
            if device == crate::battery::TOAST_GROUP =>
        {
            return;
        }
        // Phone disconnected alert: opening shows the app; dismissing does nothing.
        ToastEvent::Dismissed { device, .. } | ToastEvent::Action { device, .. }
            if device == crate::disconnect_alerts::TOAST_GROUP =>
        {
            return;
        }
        ToastEvent::Opened { device, .. } if device == crate::disconnect_alerts::TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        // Something waited too long for a sleeping phone: send it again, or open the app.
        ToastEvent::Action { device, key, action } if device == crate::sleepers::TOAST_GROUP => {
            return crate::sleepers::on_toast(key, Some(action));
        }
        ToastEvent::Opened { device, key } if device == crate::sleepers::TOAST_GROUP => {
            return crate::sleepers::on_toast(key, None);
        }
        ToastEvent::Dismissed { device, .. } if device == crate::sleepers::TOAST_GROUP => return,
        // The mouse couldn't go over to a phone: only to read.
        ToastEvent::Dismissed { device, .. } | ToastEvent::Action { device, .. }
            if device == crate::beside_shortcuts::TOAST_GROUP =>
        {
            return;
        }
        ToastEvent::Opened { device, .. } if device == crate::beside_shortcuts::TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        // Photo backup's notice: opening it opens the app, as below.
        ToastEvent::Dismissed { device, .. } | ToastEvent::Action { device, .. }
            if device == crate::photo_backup::TOAST_GROUP =>
        {
            return;
        }
        ToastEvent::Action { device, action, .. } if device == crate::clipboard::TOAST_GROUP => {
            if action == crate::clipboard::ACTION_CLIP_SUGGESTION {
                crate::clipboard::run_last_suggestion();
            }
            return;
        }
        ToastEvent::Dismissed { device, .. } if device == crate::clipboard::TOAST_GROUP => return,
        // A phone asks for this PC's log: Share, or not.
        ToastEvent::Action { device, key, action } if device == crate::report_requests::TOAST_GROUP => {
            return crate::report_requests::on_toast(key, Some(action.as_str()));
        }
        ToastEvent::Dismissed { device, key } if device == crate::report_requests::TOAST_GROUP => {
            return crate::report_requests::on_toast(key, None);
        }
        ToastEvent::Reply { device, key, text, .. } if device == crate::report_requests::TOAST_GROUP => {
            return crate::report_requests::on_reply(key, text);
        }
        ToastEvent::Opened { device, key } if device == crate::report_requests::TOAST_GROUP => {
            return crate::report_requests::on_opened(key);
        }
        // An agent asking: opening the toast or its Open button shows the app
        // and its confirmation. Allowing or denying stays in the app.
        ToastEvent::Opened { device, .. } if device == crate::agents::TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        ToastEvent::Action { device, action, .. }
            if device == crate::agents::TOAST_GROUP && action == crate::agents::ACTION_OPEN =>
        {
            return crate::bridge::app::request_activation();
        }
        ToastEvent::Dismissed { device, .. }
        | ToastEvent::Action { device, .. }
        | ToastEvent::Reply { device, .. }
            if device == crate::agents::TOAST_GROUP =>
        {
            return;
        }
        // A phone shares a Wi-Fi network: the question is in the window.
        ToastEvent::Opened { device, .. }
        | ToastEvent::Action { device, .. }
        | ToastEvent::Reply { device, .. }
        | ToastEvent::Dismissed { device, .. }
            if device == crate::wifi_share::TOAST_GROUP =>
        {
            return crate::wifi_share::on_toast(&event);
        }
        // A note in the chat with a device: opening shows the chat.
        ToastEvent::Opened { device, .. }
        | ToastEvent::Action { device, .. }
        | ToastEvent::Reply { device, .. }
        | ToastEvent::Dismissed { device, .. }
            if device == crate::chat::TOAST_GROUP =>
        {
            return crate::chat::on_toast(&event);
        }
        // A reply that wasn't sent: copy it.
        ToastEvent::Opened { device, .. }
        | ToastEvent::Action { device, .. }
        | ToastEvent::Reply { device, .. }
        | ToastEvent::Dismissed { device, .. }
            if device == crate::unsent_replies::TOAST_GROUP =>
        {
            return crate::unsent_replies::on_toast(&event);
        }
        // An adb command that ended: opening shows its page.
        ToastEvent::Opened { device, .. }
        | ToastEvent::Action { device, .. }
        | ToastEvent::Reply { device, .. }
        | ToastEvent::Dismissed { device, .. }
            if device == crate::adb_commands::TOAST_GROUP =>
        {
            return crate::adb_commands::on_toast(&event);
        }
        // macOS Accessibility permission notice: opening or clicking the action opens System Settings.
        ToastEvent::Opened { device, .. } | ToastEvent::Action { device, .. }
            if device == crate::remote::TOAST_GROUP =>
        {
            #[cfg(target_os = "macos")]
            crate::platform::open_accessibility_settings();
            return;
        }
        ToastEvent::Dismissed { device, .. } if device == crate::remote::TOAST_GROUP => return,
        // The core waiting for the keyring: show why.
        ToastEvent::Opened { device, .. } if device == core_host::KEYRING_TOAST_GROUP => {
            return crate::bridge::app::request_activation();
        }
        ToastEvent::Dismissed { device, .. } | ToastEvent::Action { device, .. }
            if device == core_host::KEYRING_TOAST_GROUP =>
        {
            return;
        }
        _ => {}
    }
    match event {
        ToastEvent::Opened { device, key } => {
            if let Ok(dev) = device.parse::<DeviceId>() {
                // Opened from its pop-up: it's been looked at (#1104).
                crate::badges::notification_seen(dev, &key);
                // A text opens its conversation, at the message.
                if let Some(text) = text_notification(dev, &key)
                    && crate::messages::open_from_notification(dev, text)
                {
                    return;
                }
                let app_target = core_host::host().hub.read(|s| {
                    let can_open = s.matrices.get(&dev).and_then(|m| m.state("mirroring.app_windows"))
                        == Some(nectarlink_core::FeatureState::Available);
                    if !can_open {
                        return None;
                    }
                    s.notifications
                        .iter()
                        .find(|n| n.device == dev && n.notification.key == key)
                        .map(|n| (n.notification.app.clone(), n.notification.app_name.clone()))
                        .or_else(|| {
                            s.history
                                .iter()
                                .find(|h| h.device == dev && h.notification.key == key)
                                .map(|h| (h.notification.app.clone(), h.notification.app_name.clone()))
                        })
                        .filter(|(pkg, _)| !pkg.is_empty())
                });
                if let Some((pkg, app_name)) = app_target {
                    let label = if app_name.is_empty() { pkg.clone() } else { app_name };
                    crate::mirror::start_app_from_notification(dev, pkg, label, key);
                    return;
                }
            }
            crate::bridge::app::request_activation();
        }
        ToastEvent::Action { device, key, action } if action == ACTION_COPY_OTP => {
            if let Ok(dev) = device.parse::<DeviceId>() {
                let code = otp_codes(|c| c.get(&(dev, key.clone())).cloned()).or_else(|| {
                    core_host::host().hub.read(|s| {
                        s.notifications
                            .iter()
                            .find(|n| n.device == dev && n.notification.key == key)
                            .and_then(|n| visible_code(&n.notification, s.app_rule(&n.notification.app)))
                    })
                });
                if let Some(code) = code {
                    copy_otp(&code);
                }
            }
        }
        ToastEvent::Action { device, key, action } => run_popup_action(&device, key, action, None),
        ToastEvent::Reply { device, key, action, text } => run_popup_action(&device, key, action, Some(text)),
        ToastEvent::Dismissed { device, key } => dismiss(&device, key),
    }
}

/// Where a notification clicked in the app's list opens in the app itself.
enum InApp {
    /// The Calls page.
    Call,
    /// A text's conversation.
    Text(Box<crate::messages::TextNotification>),
}

/// Where `key` opens in the app, when the phone can show it there: a text in
/// Messages, a call in the Calls page. Whether that's turned on is up to the
/// caller.
fn in_app_target(device: DeviceId, key: &str) -> Option<InApp> {
    let n = text_notification(device, key)?;
    if crate::calls::is_dialer_app(&n.app) {
        return crate::calls::log_available(device).then_some(InApp::Call);
    }
    crate::messages::shows_notification(device, &n.app).then(|| InApp::Text(Box::new(n)))
}

/// Whether the phone can show `key` in the app, whether or not the phone's app
/// could open in a window. It leaves out whether that's turned on: a row reads
/// the setting itself, and its binding runs before the setting reaches
/// [`set_open_in_app`], so a row asking here would keep the old answer.
pub fn can_open_in_app(device: DeviceId, key: &str) -> bool {
    in_app_target(device, key).is_some()
}

/// Opens a notification clicked in the app's list in the app itself, when
/// that's turned on: a text in its conversation, a call's in the Calls page.
/// False for any other notification, or when the phone can't show it here, so
/// the caller opens the phone's app instead.
pub fn open_in_app(device: DeviceId, key: &str) -> bool {
    if !OPEN_IN_APP.load(Ordering::Relaxed) {
        return false;
    }
    match in_app_target(device, key) {
        Some(InApp::Call) => crate::calls::open_from_notification(device),
        Some(InApp::Text(n)) => crate::messages::open_from_notification(device, *n),
        None => false,
    }
}

/// What a phone notification says, for finding the text it is about.
fn text_notification(device: DeviceId, key: &str) -> Option<crate::messages::TextNotification> {
    core_host::host().hub.read(|s| {
        let live = s.notifications.iter().find(|n| n.device == device && n.notification.key == key);
        let n = match live {
            Some(n) => &n.notification,
            None => &s.history.iter().find(|h| h.device == device && h.notification.key == key)?.notification,
        };
        Some(crate::messages::TextNotification {
            key: key.to_owned(),
            app: n.app.clone(),
            title: n.title.clone().unwrap_or_default(),
            text: n.text.clone().unwrap_or_default(),
            when: n.when,
            conversation: n.conversation.clone(),
        })
    })
}

/// Tells the phones which apps are hidden here, so they keep those apps'
/// notifications to themselves (#701). The core sends it again to each phone
/// that connects.
pub fn send_hidden_apps() {
    let Some(node) = core_host::node() else { return };
    let hidden: Vec<String> =
        core_host::host().hub.read(crate::state::AppState::hidden_apps).into_iter().collect();
    core_host::spawn(async move { node.set_hidden_notification_apps(hidden).await });
}

/// Sets what an app's notifications do on this PC. Pop-ups it no longer
/// gets are taken away; with "Not when open on PC", as the next one comes.
pub fn set_app_rule(app: &str, rule: AppRule) {
    let hub = &core_host::host().hub;
    hub.update(|s| s.set_app_rule(app, rule));
    // A hidden app's chats leave the Messages badge, and come back with it (#700).
    crate::badges::publish();
    send_hidden_apps();
    if matches!(rule, AppRule::Show | AppRule::NotWhenOpen) {
        return;
    }
    let shown: Vec<(DeviceId, String)> = hub.read(|s| {
        s.notifications
            .iter()
            .filter(|n| n.notification.app == app)
            .map(|n| (n.device, n.notification.key.clone()))
            .collect()
    });
    for (device, key) in shown {
        otp_codes(|c| c.remove(&(device, key.clone())));
        toasted(|t| t.get_mut(&device).map(|keys| keys.remove(&key)));
        live_toasts(|l| l.remove(&(device, key.clone())));
        remove_popup(device, &key);
    }
}

/// Whether an app's notifications pop up as NectarLink's own. Turned off, the
/// ones that are up go.
pub fn set_own_popups(app: &str, on: bool) {
    core_host::host().hub.update(|s| s.set_own_popups(app, on));
    if !on {
        own_popups::remove_app(app);
    }
}

/// What the user did with a pop-up of our own, for [`on_toast`]. It goes, as
/// the system's do.
pub enum OwnPopupEvent {
    Opened,
    Action(String),
    Reply(String),
    Dismissed,
}

/// `id` is the pop-up's. One that's gone was for another chat by now, or was
/// cleared on the phone: an answer to it isn't sent anywhere, and false says so. The pop-up
/// keeps what was written then, to copy.
pub fn on_own_popup(id: u64, event: OwnPopupEvent) -> bool {
    let Some((device, key, reply)) = own_popups::take(id) else { return false };
    let device = device.to_string();
    on_toast(match event {
        OwnPopupEvent::Opened => ToastEvent::Opened { device, key },
        OwnPopupEvent::Action(action) => ToastEvent::Action { device, key, action },
        OwnPopupEvent::Reply(text) => {
            let Some(action) = reply else { return false };
            ToastEvent::Reply { device, key, action, text }
        }
        OwnPopupEvent::Dismissed => ToastEvent::Dismissed { device, key },
    });
    true
}

/// Clear all on our own pop-ups: here and on the phones, with Undo in the feed.
pub fn clear_own_popups() {
    let up = own_popups::take_all();
    dismiss_views(core_host::host().hub.read(|s| {
        s.dismissible(None)
            .filter(|v| up.iter().any(|(d, k)| *d == v.device && *k == v.notification.key))
            .cloned()
            .collect()
    }));
}

/// Takes an app off the Settings list, with its rule (#1063). A hidden one
/// is no longer kept on the phones, so its next notification reaches this
/// PC and brings it back.
pub fn forget_app(app: &str) {
    own_popups::remove_app(app);
    let mut hidden = false;
    core_host::host().hub.update(|s| {
        hidden = s.app_rule(app) == AppRule::Hidden;
        s.forget_app(app)
    });
    if hidden {
        crate::badges::publish();
        send_hidden_apps();
    }
}

/// Dismisses a phone notification there (and here right away).
pub fn dismiss(device: &str, key: String) {
    let (Ok(device), Some(node)) = (device.parse::<DeviceId>(), core_host::node()) else { return };
    core_host::host().hub.update(|s| {
        // Not in the feed: a removal would read as the phone's.
        if !s.mark_cleared(device, &key) {
            return Changes::NONE;
        }
        s.apply(&NodeEvent::NotificationRemoved { device, key: key.clone() })
    });
    crate::badges::publish();
    toasted(|t| t.get_mut(&device).map(|keys| keys.remove(&key)));
    live_toasts(|l| l.remove(&(device, key.clone())));
    otp_codes(|c| c.remove(&(device, key.clone())));
    remove_popup(device, &key);
    core_host::spawn(async move {
        if let Err(e) = node.dismiss_notification(device, key).await {
            report(&e);
        }
    });
}

/// Dismisses one notification from the feed or a widget, with Undo in the feed for a moment.
/// One the phone won't dismiss stays: it would only come back.
pub fn dismiss_with_undo(device: DeviceId, key: String) {
    let found = core_host::host()
        .hub
        .read(|s| s.notifications.iter().find(|n| n.device == device && n.notification.key == key).cloned());
    if let Some(view) = found {
        if view.notification.ongoing {
            return;
        }
        let label = if view.notification.app_name.is_empty() {
            tr!("Notifications", "Notification dismissed")
        } else {
            tr!("Notifications", "Dismissed from %1", view.notification.app_name)
        };
        core_host::host().hub.update(|s| s.record_dismissed(vec![view], label));
    }
    dismiss(&device.to_string(), key);
}

/// Clear all, for `device` or every phone: here and on the phone, with Undo in the feed for
/// a moment.
pub fn dismiss_all(device: Option<DeviceId>) {
    dismiss_views(core_host::host().hub.read(|s| s.dismissible(device).cloned().collect()));
}

fn dismiss_views(views: Vec<crate::state::NotificationView>) {
    let count = views.len();
    if count == 0 {
        return;
    }
    let label = if count == 1 {
        tr!("Notifications", "Notification dismissed")
    } else {
        tr!("Notifications", "Dismissed %1 notifications", count)
    };
    let targets: Vec<(String, String)> =
        views.iter().map(|v| (v.device.to_string(), v.notification.key.clone())).collect();
    core_host::host().hub.update(|s| s.record_dismissed(views, label));
    for (device, key) in targets {
        dismiss(&device, key);
    }
}

/// Whether an answer (`reply`, or a button) from a pop-up isn't for the notification `now` under
/// its key. macOS keeps pop-ups after NectarLink quits, and nobody knows any more which chat
/// one of those showed: no reply goes out for it.
fn cant_answer(shown: Option<&NotificationShown>, now: Option<&Notification>, reply: bool) -> bool {
    match shown {
        Some(shown) => now.is_some_and(|now| !shown.is_still(now)),
        // A live one's isn't noted, as its title changes, and it has no chat.
        None => reply && now.is_none_or(|now| now.live.is_none()),
    }
}

/// Runs an action of a pop-up on the phone, for the chat the pop-up shows: refused when the
/// notification shows another one by now.
fn run_popup_action(device: &str, key: String, action: String, reply: Option<String>) {
    let Ok(id) = device.parse::<DeviceId>() else { return };
    let shown = popup_chats(|c| c.get(&(id, key.clone())).cloned());
    let moved_on = core_host::host().hub.read(|s| {
        let now = s.notifications.iter().find(|n| n.device == id && n.notification.key == key);
        cant_answer(shown.as_ref(), now.map(|now| &now.notification), reply.is_some())
    });
    if moved_on {
        take_down(id, &key);
        match reply {
            Some(text) => {
                let problem = crate::messages::chat_reply_problem(&Error::NotFound);
                crate::unsent_replies::tell(problem, false, text);
            }
            None => report(&Error::NotFound),
        }
        return;
    }
    run_action_as(device, key, action, reply, shown);
}

/// Runs a notification's action on the phone (`reply` for a reply action).
pub fn run_action(device: &str, key: String, action: String, reply: Option<String>) {
    run_action_as(device, key, action, reply, None);
}

/// [`run_action`], for the chat in `shown` rather than the one the phone last showed.
fn run_action_as(
    device: &str,
    key: String,
    action: String,
    reply: Option<String>,
    shown: Option<NotificationShown>,
) {
    let Ok(device) = device.parse::<DeviceId>() else { return };
    let Some(node) = core_host::node() else {
        if let Some(text) = reply {
            crate::unsent_replies::tell(reply_problem(&Error::Offline), false, text);
        }
        return;
    };
    // Acted on here: it's been looked at (#1104).
    crate::badges::notification_seen(device, &key);
    let hub = &core_host::host().hub;
    // A reply shows under its notification right away, faded until the
    // phone has taken it.
    if let Some(text) = &reply {
        hub.update(|s| s.reply_sending(device, &key, text));
    }
    core_host::spawn(async move {
        let result = match &shown {
            Some(shown) => {
                node.run_notification_action_as_shown(device, key.clone(), action, reply.clone(), shown).await
            }
            None => node.run_notification_action(device, key.clone(), action, reply.clone()).await,
        };
        if let Some(text) = &reply {
            core_host::host().hub.update(|s| s.reply_done(device, &key, text, reply_state(&result)));
        }
        match (result, reply) {
            (Ok(()), _) => {}
            // It may be out already: not to be written again before a look.
            (Err(e), Some(text)) => {
                crate::unsent_replies::tell(reply_problem(&e), matches!(e, Error::Timeout), text);
            }
            (Err(e), None) => report(&e),
        }
    });
}

fn reply_state(result: &Result<(), Error>) -> ReplyState {
    match result {
        Ok(()) => ReplyState::Sent,
        Err(Error::Timeout) => ReplyState::Unsure,
        Err(_) => ReplyState::Failed,
    }
}

/// Why a reply wasn't sent, for the user.
fn reply_problem(error: &Error) -> String {
    match error {
        Error::NotFound | Error::Denied | Error::Timeout | Error::Offline | Error::NotPaired => {
            crate::messages::chat_reply_problem(error)
        }
        other => crate::bridge::app::describe(other),
    }
}

fn report(error: &Error) {
    let message = match error {
        Error::NotFound => tr!("Notifications", "That notification is gone from the phone."),
        other => crate::bridge::app::describe(other),
    };
    crate::bridge::app::show_message(message);
}

#[cfg(test)]
mod tests {
    use nectarlink_core::NotificationLive;

    use super::*;

    #[test]
    fn a_picked_app_pops_up_as_our_own_and_silent_ones_dont() {
        assert!(pops_up_as_own(true, false, false));
        assert!(!pops_up_as_own(false, false, false), "every other app: the system's");
        assert!(!pops_up_as_own(false, true, false), "picked out again");
        assert!(!pops_up_as_own(true, false, true), "silent on the phone");
        assert!(pops_up_as_own(true, true, true), "a silent change to the one that's up");
    }

    #[test]
    fn a_reply_with_no_answer_may_have_gone_out() {
        assert_eq!(reply_state(&Ok(())), ReplyState::Sent);
        assert_eq!(reply_state(&Err(Error::Timeout)), ReplyState::Unsure);
        assert_eq!(reply_state(&Err(Error::Offline)), ReplyState::Failed);
        assert_eq!(reply_problem(&Error::Offline), "The phone isn't connected.");
        assert!(reply_problem(&Error::NotFound).starts_with("Couldn't send that reply."));
    }

    #[test]
    fn our_own_pop_ups_wait_for_the_end_of_a_pause() {
        assert!(!stays_away(false, false, false, false));
        assert!(stays_away(true, false, false, false), "the system's don't come at all");
        assert!(!stays_away(true, false, true, false), "a new one waits, out of sight");
        // Quiet while this PC is locked counts for both kinds.
        assert!(stays_away(false, true, true, false) && stays_away(true, true, true, false));
        assert!(!stays_away(false, true, true, true), "one that's up keeps up with its notification");
    }

    #[test]
    fn hashing_picture_parts_keeps_existing_cache_names() {
        assert_eq!(fnv(&[b"h", b"el", b"lo"]), 0xa430_d846_80aa_bd0b);
    }

    #[test]
    fn a_pictures_shape_is_read_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 128, 0, 0, 1, 64]);
        assert_eq!(picture_size(&png), Some((640, 320)));
        assert_eq!(picture_size(&png[..22]), None, "cut short");

        // JFIF, a table, then the frame: 8 bits, 300 high, 400 wide.
        let jpeg = [
            &[0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 1, 0xFF, 0xC4, 0, 3, 9][..],
            &[0xFF, 0xC2, 0, 11, 8, 1, 44, 1, 144, 1, 1, 17, 0],
        ]
        .concat();
        assert_eq!(picture_size(&jpeg), Some((400, 300)));
        let from_a_camera = [&jpeg[..2], &[0xFF, 0xE1, 0, 8], b"Exif\0\0", &jpeg[2..]].concat();
        assert_eq!(picture_size(&from_a_camera), None, "it may be turned");
        assert_eq!(picture_size(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2]), None);
        assert_eq!(picture_size(b"GIF89a"), None);

        note_shape("00000000000000f1.pic", &jpeg);
        assert_eq!(picture_shape("00000000000000f1.pic"), 0.75);
        assert_eq!(picture_shape("00000000000000f2.pic"), 0.0);
    }

    #[test]
    fn a_picture_is_plain_only_where_the_system_shows_it() {
        let dir = tempfile::tempdir().unwrap();
        let picture = b"a photo from a chat";
        let sealed = dir.path().join("0123456789abcdef.pic");
        std::fs::write(&sealed, picture_key().unwrap().protect(picture).unwrap()).unwrap();
        assert!(!std::fs::read(&sealed).unwrap().windows(picture.len()).any(|w| w == picture));
        assert_eq!(open_picture_file(&sealed).unwrap(), picture);

        let copy = plain_copy(dir.path(), &sealed, "popup").unwrap();
        assert_eq!(copy.extension().unwrap(), "jpg", "the system goes by the name");
        assert_eq!(std::fs::read(&copy).unwrap(), picture);
        let device = DeviceId([7; 32]);
        popup_pictures(|shown| shown.insert((device, "chat".into()), copy.clone()));
        drop_popup_pictures(|d, k| *d == device && k == "another");
        assert!(copy.exists());
        drop_popup_pictures(|d, k| *d == device && k == "chat");
        assert!(!copy.exists());

        // The next start, also after a crash.
        let left = plain_copy(dir.path(), &sealed, "opened").unwrap();
        let images = dir.path().join("cache").join("images");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::rename(&sealed, images.join("0123456789abcdef.pic")).unwrap();
        clear_cached_images_at(dir.path());
        assert!(!left.exists() && std::fs::read_dir(&images).unwrap().next().is_none());
    }

    #[test]
    fn the_oldest_pictures_go_first_when_there_are_too_many() {
        let dir = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now();
        for (name, age) in
            [("0000000000000001.pic", 30), ("0000000000000002.pic", 20), ("0000000000000003.pic", 10)]
        {
            let path = dir.path().join(name);
            std::fs::write(&path, [0; 100]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(now - std::time::Duration::from_secs(age)).unwrap();
        }
        std::fs::write(dir.path().join("sms-seen.json"), [0; 100]).unwrap();
        remove_oldest_images(dir.path(), 200);
        let mut left: Vec<_> =
            std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        left.sort();
        assert_eq!(left, ["0000000000000002.pic", "0000000000000003.pic", "sms-seen.json"]);
    }

    #[test]
    fn notification_cleanup_keeps_message_state_and_avatars() {
        let dir = tempfile::tempdir().unwrap();
        let others =
            ["sms-seen-1.json", "sms-1.jpg", "chat-a.jpg", "call-a.jpg", "contact-a.jpg", "pccontact-a.jpg"];
        for keep in [Some(keep_images()), None] {
            // One of this version's, and one of 0.1.7's, which was plain.
            let pictures = ["0123456789abcdef.pic", "0123456789abcdef.jpg"];
            for name in others.into_iter().chain(pictures) {
                std::fs::File::create(dir.path().join(name))
                    .unwrap()
                    .set_modified(std::time::SystemTime::UNIX_EPOCH)
                    .unwrap();
            }
            remove_images(dir.path(), keep, &[]);
            assert!(pictures.iter().all(|name| !dir.path().join(name).exists()));
            assert!(others.iter().all(|name| dir.path().join(name).exists()));
        }
    }

    #[test]
    fn a_notification_that_stays_up_keeps_its_old_picture() {
        let dir = tempfile::tempdir().unwrap();
        let (shown, gone) =
            (dir.path().join("0123456789abcdef.pic"), dir.path().join("fedcba9876543210.pic"));
        for path in [&shown, &gone] {
            std::fs::File::create(path).unwrap().set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        }
        remove_images(dir.path(), Some(keep_images()), std::slice::from_ref(&shown));
        assert!(shown.exists());
        assert!(!gone.exists());
        // Taken down since: it goes like the others.
        remove_images(dir.path(), Some(keep_images()), &[]);
        assert!(!shown.exists());
    }

    #[test]
    fn a_new_notification_is_left_to_the_island_only_while_it_takes_alerts() {
        let phone = DeviceId([0x21; 32]);
        let posted = (phone, "chat".to_owned());
        assert!(left_to_island(true, Some(&posted), phone, "chat"));
        assert!(!left_to_island(false, Some(&posted), phone, "chat"), "Alerts off, or something else shows");
    }

    #[test]
    fn notifications_the_island_skips_keep_their_banner() {
        let phone = DeviceId([0x23; 32]);
        // Live updates and anything the pill didn't alert on keep their banner.
        assert!(!left_to_island(true, None, phone, "chat"));
        let posted = (phone, "other".to_owned());
        assert!(!left_to_island(true, Some(&posted), phone, "chat"));
        assert!(!left_to_island(true, Some(&posted), DeviceId([0x24; 32]), "other"));
    }

    #[test]
    fn clicking_a_text_opens_the_phone_app_while_open_here_is_off() {
        // A row's own check leaves the setting out (#1512); the click still
        // honours it, before looking anything up.
        set_open_in_app(false);
        assert!(!open_in_app(DeviceId([0x25; 32]), "sms"));
    }

    #[test]
    fn silent_updates_for_seen_notifications_do_not_pop_up_again() {
        assert!(suppress_silent_update(true, false, true));
        assert!(!suppress_silent_update(true, false, false), "first arrival still shows");
        assert!(!suppress_silent_update(false, false, true), "non-silent update still alerts");
        assert!(!suppress_silent_update(true, true, true), "live updates still update progress");
    }

    #[test]
    fn copies_the_text_with_or_without_its_title() {
        assert_eq!(notification_text("", " See you at 6 "), "See you at 6");
        assert_eq!(notification_text("Mum", "See you at 6"), "Mum\nSee you at 6");
        assert_eq!(notification_text(" Mum ", ""), "Mum");
        assert_eq!(notification_text("  ", "  "), "");
    }

    #[test]
    fn a_pop_up_is_for_the_chat_it_shows() {
        let device = DeviceId([0x87; 32]);
        let mut sam = make_note(Some("Sam"), Some("hi"));
        popup_chats(|c| c.insert((device, sam.key.clone()), NotificationShown::of(&sam)));
        sam.text = Some("are you there?".into());
        assert!(!shows_another_chat(device, &sam), "another message of the same chat");
        let ada = make_note(Some("Ada"), Some("hello"));
        assert!(shows_another_chat(device, &ada), "the app put another chat in it");
        assert!(!shows_another_chat(DeviceId([0x88; 32]), &ada));

        // Two chats called the same, told apart by the phone.
        let chat = |id: &str| {
            let mut n = make_note(Some("Sam"), Some("hi"));
            n.conversation =
                Some(serde_json::from_value(serde_json::json!({ "id": id, "title": "Sam" })).unwrap());
            n
        };
        let shown = NotificationShown::of(&chat("a"));
        assert!(shown.is_still(&chat("a")));
        assert!(!shown.is_still(&chat("b")));
    }

    #[test]
    fn a_reply_from_a_pop_up_of_an_earlier_run_goes_nowhere() {
        let sam = make_note(Some("Sam"), Some("hi"));
        let ada = make_note(Some("Ada"), Some("hello"));
        let shown = NotificationShown::of(&sam);
        assert!(!cant_answer(Some(&shown), Some(&sam), true));
        assert!(!cant_answer(Some(&shown), None, true), "the phone answers for one that's gone");
        assert!(cant_answer(Some(&shown), Some(&ada), true));
        assert!(cant_answer(None, Some(&sam), true), "who it showed isn't known");
        assert!(cant_answer(None, None, true));
        assert!(!cant_answer(None, Some(&sam), false), "a button is only looked at by its title");
    }

    #[test]
    fn pop_ups_go_when_the_phone_holds_notifications_for_being_away() {
        use nectarlink_core::{ProximityGates, ProximityLevel, ProximityState, ProximityView};
        let device = DeviceId([0x86; 32]);
        let toast = |key: &str| {
            toasted(|t| t.entry(device).or_default().insert(key.to_owned()));
            live_toasts(|l| l.insert((device, key.to_owned())));
        };
        let shown = || toasted(|t| t.get(&device).map_or(0, HashSet::len));
        let view = |state, notify| ProximityView {
            state,
            reason: None,
            level: ProximityLevel::Room,
            gates: ProximityGates { notify, control: false, clipboard: false },
            override_until_ms: None,
            rssi_dbm: None,
            pc_beacon: None,
            scanning: false,
        };
        toast("a");
        // Near, or away with notifications not limited: they stay.
        update_toasts(&NodeEvent::Proximity { device, view: Some(view(ProximityState::Near, true)) });
        update_toasts(&NodeEvent::Proximity { device, view: Some(view(ProximityState::Away, false)) });
        update_toasts(&NodeEvent::Proximity { device, view: None });
        assert_eq!(shown(), 1);

        update_toasts(&NodeEvent::Proximity { device, view: Some(view(ProximityState::Away, true)) });
        assert_eq!(shown(), 0);
        assert!(!live_toasts(|l| l.iter().any(|(d, _)| *d == device)));
        // Can't tell counts as away.
        toast("b");
        update_toasts(&NodeEvent::Proximity { device, view: Some(view(ProximityState::Unknown, true)) });
        assert_eq!(shown(), 0);
    }

    #[test]
    fn phones_are_told_only_when_the_hold_changes() {
        assert_eq!(hold_change(false, true, || true), Some(true));
        assert_eq!(hold_change(true, true, || true), None);
        assert_eq!(hold_change(true, true, || false), Some(false));
        assert_eq!(hold_change(false, true, || false), None);
        // Switched off while locked: carry on straight away.
        assert_eq!(hold_change(true, false, || true), Some(false));
        assert_eq!(hold_change(false, false, || panic!("no need to look")), None);
    }

    #[test]
    fn a_reported_lock_is_looked_at_again_soon_not_at_the_fallback() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let fallback = Duration::from_secs(30);
        // Windows reported a lock the session doesn't show yet: the next look is soon.
        let wait = next_lock_look(fallback, Some(now + LOCK_FOLLOW_UP_FOR), now);
        assert!(wait <= Duration::from_millis(500), "{wait:?}");
        assert!(wait >= Duration::from_millis(300), "{wait:?}");
        // Still soon near the end of the follow-up, and back to the fallback after it.
        let near_end = now + LOCK_FOLLOW_UP_FOR - Duration::from_millis(1);
        assert_eq!(next_lock_look(fallback, Some(now + LOCK_FOLLOW_UP_FOR), near_end), LOCK_FOLLOW_UP_EVERY);
        assert_eq!(next_lock_look(fallback, Some(now), now + Duration::from_millis(1)), fallback);
        assert_eq!(next_lock_look(fallback, None, now), fallback);
        // A poll that is already quicker isn't slowed down.
        assert_eq!(
            next_lock_look(Duration::from_millis(100), Some(now + LOCK_FOLLOW_UP_FOR), now),
            Duration::from_millis(100)
        );
    }

    fn make_note(title: Option<&str>, text: Option<&str>) -> Notification {
        Notification {
            key: "k1".into(),
            app: "com.google.android.apps.messaging".into(),
            app_name: "Messages".into(),
            title: title.map(Into::into),
            text: text.map(Into::into),
            sub: None,
            when: 1_760_000_000_000,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: None,
            image: None,
            live: None,
            conversation: None,
        }
    }

    #[test]
    fn only_visible_apps_supply_codes() {
        let n = make_note(None, Some("Your verification code is 482913"));
        assert_eq!(visible_code(&n, AppRule::Hidden), None);
        assert_eq!(visible_code(&n, AppRule::Quiet).as_deref(), Some("482913"));
        assert_eq!(visible_code(&n, AppRule::NotWhenOpen).as_deref(), Some("482913"));
        assert!(stays_quiet(false, true, || true));
        assert!(stays_quiet(true, true, || false));
    }

    #[test]
    fn paused_or_locked_notifications_stay_quiet() {
        assert!(stays_quiet(true, false, || false));
        assert!(stays_quiet(false, true, || true));
        assert!(!stays_quiet(false, true, || false));
        assert!(!stays_quiet(false, false, || panic!("no need to ask if it is locked")));
    }

    #[test]
    fn extracts_otp_from_body_or_title_plus_body_without_confusing_sender_number() {
        assert_eq!(
            notification_otp(&make_note(Some("5550100"), Some("Your verification code is 482913"))),
            Some("482913".into())
        );
        assert_eq!(
            notification_otp(&make_note(Some("Verification code"), Some("482913"))),
            Some("482913".into())
        );
        assert_eq!(
            notification_otp(&make_note(Some("5550100"), Some("Please enter your login code"))),
            None,
            "sender phone number in title must not be extracted as an OTP"
        );
    }

    #[test]
    fn builds_toast_progress_for_live_notifications() {
        let mut n = make_note(Some("Ride"), Some("Arriving in 4 min"));
        assert!(live_toast_progress(&n).is_none());

        n.live = Some(NotificationLive {
            v: 1,
            progress: Some(45),
            max: Some(100),
            indeterminate: false,
            chip: Some("4 min".into()),
            segments: Vec::new(),
            points: Vec::new(),
            chronometer: false,
            countdown: false,
        });
        let p = live_toast_progress(&n).unwrap();
        assert_eq!(p.status, "4 min");
        assert_eq!(p.value, Some(0.45));
        assert_eq!(p.label, "45%");
    }
}
