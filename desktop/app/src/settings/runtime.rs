// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub fn clipboard_auto_copy_received_files() -> bool {
    read_runtime(|s| s.clipboard_auto_copy_received_files)
}

pub fn set_clipboard_auto_copy_received_files(on: bool) {
    change_runtime(|s| s.clipboard_auto_copy_received_files = on);
}

/// How sharp the phone's screen and app windows are.
pub fn mirror_quality() -> crate::mirror::Quality {
    read_runtime(|s| crate::mirror::Quality::parse(&s.mirror_quality))
}

/// The frame rate mirroring asks the phone for (#442).
pub fn mirror_fps() -> u32 {
    read_runtime(|s| s.mirror_fps)
}

pub fn set_mirror_fps(fps: u32) {
    let fps = sane_mirror_fps(fps);
    change_runtime(|s| s.mirror_fps = fps);
}

/// The PC's outgoing screen quality overrides, zero to follow the phone.
#[cfg(any(windows, target_os = "linux"))]
pub fn pc_screen_quality() -> (i32, i32) {
    read_runtime(|s| (s.pc_screen_resolution, s.pc_screen_fps))
}

pub fn set_pc_screen_quality(resolution: i32, fps: i32) {
    let (resolution, fps) = (sane_pc_screen_resolution(resolution), sane_pc_screen_fps(fps));
    change_runtime(|s| {
        s.pc_screen_resolution = resolution;
        s.pc_screen_fps = fps;
    });
}

/// Whether a virtual monitor goes off the desktop when nobody looks at it.
#[cfg(any(windows, test))]
pub fn extra_monitor_follows() -> bool {
    read_runtime(|s| s.extra_monitor_follows)
}

pub fn set_extra_monitor_follows(on: bool) {
    change_runtime(|s| s.extra_monitor_follows = on);
    #[cfg(windows)]
    crate::platform::extra_monitor::set_follows(on);
}

pub fn set_mirror_quality(quality: &str) {
    change_runtime(|s| quality.clone_into(&mut s.mirror_quality));
}

/// Whether NectarLink uses phones' USB debugging (adb) at all (#439). Off,
/// it never asks a phone on a cable for it: no USB connection, pairing,
/// installing or starting Elevated over USB. Read at startup.
pub fn usb_debugging() -> bool {
    read_runtime(|s| s.usb_debugging)
}

pub fn set_usb_debugging(on: bool) {
    change_runtime(|s| s.usb_debugging = on);
}

/// Whether the adb page is there, and rules may run its saved commands (#1733).
pub fn adb_commands() -> bool {
    read_runtime(|s| s.adb_commands)
}

pub fn set_adb_commands(on: bool) {
    change_runtime(|s| s.adb_commands = on);
}

/// The commands saved on the adb page, in the order they were saved.
pub fn adb_saved_commands() -> Vec<crate::adb_commands::SavedAdbCommand> {
    read_runtime(|s| s.adb_saved_commands.clone())
}

pub fn set_adb_saved_commands(commands: Vec<crate::adb_commands::SavedAdbCommand>) {
    change_runtime(|s| s.adb_saved_commands = commands);
}

pub fn sync_passwords() -> bool {
    read_runtime(|s| s.sync_passwords)
}

pub fn set_sync_passwords(on: bool) {
    change_runtime(|s| s.sync_passwords = on);
}

/// Whether pausing pop-ups lasts until it's resumed, even across restarts (#442).
pub fn keep_popups_paused() -> bool {
    read_runtime(|s| s.keep_popups_paused)
}

pub fn set_keep_popups_paused(on: bool) {
    change_runtime(|s| s.keep_popups_paused = on);
}

/// Whether the rail's Notifications badge counts everything still on the
/// phones instead of what came since the page was last open (#1104).
pub fn notification_badge_all() -> bool {
    read_runtime(|s| s.notification_badge_all)
}

pub fn set_notification_badge_all(on: bool) {
    change_runtime(|s| s.notification_badge_all = on);
}

/// Saves whether pop-ups are paused, when that's kept across restarts.
pub fn remember_popups_paused(paused: bool) {
    if !keep_popups_paused() {
        return;
    }
    save_popups_paused(&crate::core_host::host().data_dir, paused);
}

/// Saves whether pop-ups are paused in `dir`.
pub(super) fn save_popups_paused(dir: &Path, paused: bool) {
    // In order with every other save, so a toggle can't undo one in between,
    // and always handed over, so it's saved over a value edited into the file.
    save_value_in_background(dir, "popupsPaused", |settings| settings.popups_paused = paused);
}

pub fn sync_wifi_only() -> bool {
    read_runtime(|s| s.sync_wifi_only)
}

pub fn set_sync_wifi_only(on: bool) {
    change_runtime(|s| s.sync_wifi_only = on);
}

/// On Linux, scale only the `image/png` clipboard offer so its longest edge is
/// at most 2048 px while keeping the original JPEG offer (#1352).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn smaller_copied_photo_png() -> bool {
    read_runtime(|s| s.smaller_copied_photo_png)
}

pub fn set_smaller_copied_photo_png(on: bool) {
    change_runtime(|s| s.smaller_copied_photo_png = on);
}

/// Whether a single file shared from the phone opens in its default app on arrival.
pub fn open_shared_files() -> bool {
    read_runtime(|s| s.open_shared_files)
}

pub fn set_open_shared_files(on: bool) {
    change_runtime(|s| s.open_shared_files = on);
}

/// "Enter sends messages": Enter presses the app's Send wherever this PC
/// types on the phone, the phone beside it too (#1191). Linux has no phone
/// beside it yet.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn enter_sends() -> bool {
    read_runtime(|s| s.enter_sends)
}

pub fn set_enter_sends(on: bool) {
    change_runtime(|s| s.enter_sends = on);
}

/// The sound file chosen for ringing this PC, if any (`None` is the default sound).
pub fn ring_sound() -> Option<PathBuf> {
    read_runtime(|s| s.ring_sound.clone())
}

pub fn set_ring_sound(path: Option<PathBuf>) {
    change_runtime(|s| s.ring_sound = path);
}

/// The folder the user chose for received files (`None` = `Downloads\Nectarlink`).
pub fn received_folder() -> Option<PathBuf> {
    read_runtime(|s| s.received_folder.clone())
}

pub fn set_received_folder(folder: Option<PathBuf>) {
    let folder = folder.filter(|p| !p.as_os_str().is_empty());
    change_runtime(|s| s.received_folder = folder);
    crate::core_host::wake_received_folder();
}

/// The folder the user chose for the phones' folders on Linux (`None` = `~/Nectarlink`).
pub fn phones_folder() -> Option<PathBuf> {
    read_runtime(|s| s.phones_folder.clone())
}

pub fn set_phones_folder(folder: Option<PathBuf>) {
    let folder = folder.filter(|p| !p.as_os_str().is_empty());
    change_runtime(|s| s.phones_folder = folder);
}

/// Whether files can be saved in `dir`: it's a folder that's there, and a
/// file can be made in it.
pub fn folder_is_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".nectarlink-write-check-{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        // Left behind by a check that was cut short: the folder takes files.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Where received files go: the folder the user chose while it's there and
/// can be written to, else `default`. The flag is true when a chosen folder
/// was passed over.
pub fn pick_received_folder(chosen: Option<&Path>, default: PathBuf) -> (PathBuf, bool) {
    match chosen.filter(|p| !p.as_os_str().is_empty()) {
        Some(dir) if folder_is_writable(dir) => (dir.to_path_buf(), false),
        Some(_) => (default, true),
        None => (default, false),
    }
}

/// Enables or disables the Windows screen-edge file drop trigger on `side` (`"left"` or `"right"`).
pub fn set_screen_edge_drop(on: bool, side: &str) {
    #[cfg(windows)]
    crate::platform::edge_drop::configure(on, side);
    #[cfg(not(windows))]
    let _ = (on, side);
}

#[allow(dead_code)]
pub fn nectar_island() -> bool {
    read_runtime(|s| s.nectar_island)
}

pub fn set_nectar_island(on: bool) {
    change_runtime(|s| s.nectar_island = on);
}

/// Whether the Island shows calls (its Calls trigger). Only a Mac asks (one
/// surface per call).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn nectar_island_calls() -> bool {
    read_runtime(|s| s.nectar_island_calls)
}

pub fn set_nectar_island_calls(on: bool) {
    change_runtime(|s| s.nectar_island_calls = on);
}

/// Whether the Island lives in the Mac's menu bar (unless the floating pill
/// is on). Only a Mac asks.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn menu_bar_status() -> bool {
    read_runtime(|s| s.menu_bar_status)
}

pub fn set_menu_bar_status(on: bool) {
    change_runtime(|s| s.menu_bar_status = on);
}

/// Whether Phone as speaker is on for longer than this time, and the phone that
/// turned it on (`None`: this PC did). What's saved: one allowed only once
/// plays, and isn't in here.
pub fn saved_pc_audio() -> (bool, Option<String>) {
    read_runtime(|s| (s.stream_pc_audio_to_phone, s.pc_audio_phone.clone()))
}

/// Notes what's saved of Phone as speaker ([`saved_pc_audio`]).
pub fn set_saved_pc_audio(on: bool, phone: Option<String>) {
    change_runtime(|s| {
        s.stream_pc_audio_to_phone = on;
        s.pc_audio_phone = phone;
    });
    crate::deck::broadcast_live_state();
}

/// Phone as speaker, turned on or off on this PC: it plays on the first phone
/// that's connected, whichever had it before.
pub fn set_stream_pc_audio_to_phone(on: bool) {
    crate::pc_audio_stream::set_target(None);
    crate::pc_audio_stream::set_enabled(on);
    set_saved_pc_audio(on, None);
    // Settings saves only what changed since it last did, and doesn't know of a phone that took
    // over while the sound was on already.
    if let Some(host) = crate::core_host::try_host() {
        super::save_in_background(&host.data_dir, |s| {
            s.stream_pc_audio_to_phone = on;
            s.pc_audio_phone = None;
        });
    }
}

/// Whether Phone as speaker starts as it was saved, and for which phone: only
/// the one that turned it on, also while it's away, and off when that can't be read.
pub(super) fn pc_audio_at_start(on: bool, phone: Option<&str>) -> (bool, Option<nectarlink_core::DeviceId>) {
    match phone.map(str::parse::<nectarlink_core::DeviceId>) {
        _ if !on => (false, None),
        None => (true, None),
        Some(Ok(phone)) => (true, Some(phone)),
        Some(Err(_)) => (false, None),
    }
}

fn restore_pc_audio(on: bool, phone: Option<&str>) {
    let (on, target) = pc_audio_at_start(on, phone);
    crate::pc_audio_stream::set_target(target);
    crate::pc_audio_stream::set_enabled(on);
    set_saved_pc_audio(on, target.map(|phone| phone.to_string()));
}

pub fn share_pc_storage() -> bool {
    read_runtime(|s| s.share_pc_storage)
}

pub fn set_share_pc_storage(on: bool) {
    change_runtime(|s| s.share_pc_storage = on);
}

pub fn forward_pc_notifications_to_phone() -> bool {
    read_runtime(|s| s.forward_pc_notifications_to_phone)
}

pub fn set_forward_pc_notifications_to_phone(on: bool) {
    change_runtime(|s| s.forward_pc_notifications_to_phone = on);
    #[cfg(target_os = "linux")]
    if on {
        crate::pc_notifications::start_listener();
    }
}

/// Whether the PC's clipboard goes to the phone when control moves to it (`input_share`).
pub fn flow_follow_clipboard() -> bool {
    read_runtime(|s| s.flow_follow_clipboard)
}

pub fn set_flow_follow_clipboard(on: bool) {
    change_runtime(|s| s.flow_follow_clipboard = on);
}

/// "Hide the PC pointer while it's on the phone": the cursor held on the PC
/// while its mouse is on the phone beside it (#107) isn't shown (#1329).
/// A Mac keeps it at the edge of the display, all but out of sight.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub fn hide_cursor_on_phone() -> bool {
    read_runtime(|s| s.hide_cursor_on_phone)
}

pub fn set_hide_cursor_on_phone(on: bool) {
    change_runtime(|s| s.hide_cursor_on_phone = on);
}

/// Sets the devices around the PC's monitors (#107, #1807): the mouse goes
/// over to each at its edge. Ones that can't be read are left out.
pub fn set_beside_places(places: Vec<BesidePlace>) {
    let places = normalize_beside_places(places);
    #[cfg(any(windows, target_os = "macos"))]
    let on: Vec<crate::pointer_flow::Place> = places.iter().filter_map(BesidePlace::place).collect();
    change_runtime(|s| {
        s.beside_places = places;
        s.keep_places_in_step();
    });
    #[cfg(any(windows, target_os = "macos"))]
    crate::pointer_out::configure(on);
}

/// Leaves the monitors with these IDs out, and puts the others back in.
pub fn set_beside_left_out(monitors: Vec<String>) {
    change_runtime(|s| s.beside_left_out = monitors);
    #[cfg(any(windows, target_os = "macos"))]
    crate::pointer_out::look_again();
}

pub fn beside_left_out() -> Vec<String> {
    read_runtime(|s| s.beside_left_out.clone())
}

pub fn beside_places() -> Vec<BesidePlace> {
    read_runtime(|s| s.beside_places.clone())
}

/// The places as they can be used, one device a place and one place a device.
pub fn normalize_beside_places(places: Vec<BesidePlace>) -> Vec<BesidePlace> {
    let mut kept: Vec<BesidePlace> = Vec::new();
    for mut place in places {
        place.device = place.device.trim().to_owned();
        let taken = |p: &BesidePlace| {
            p.device == place.device || (p.side == place.side && p.monitor == place.monitor)
        };
        let known = crate::pointer_flow::Side::parse(&place.side).is_some() && !place.device.is_empty();
        if known && !kept.iter().any(taken) {
            kept.push(place);
        }
    }
    kept
}

/// The device and side that older versions take from `places`: the first that's on,
/// at a side they know if there is one. 0.1.7 knows left and right, the first
/// Nightlies after it the top as well.
pub fn place_for_older(places: &[BesidePlace]) -> (String, String) {
    let on = || places.iter().filter(|p| !p.off);
    let at = |sides: &[&str]| on().find(|p| sides.contains(&p.side.as_str()));
    let first = at(&["left", "right"]).or_else(|| at(&["top"])).or_else(|| on().next());
    first.map(|p| (p.device.clone(), p.side.clone())).unwrap_or_default()
}

/// The mouse went to `device`, or it was put beside the PC: the shortcuts go there next.
pub fn set_phone_beside_last(device: &str) {
    change_runtime(|s| device.clone_into(&mut s.phone_beside_last));
}

/// The device the shortcuts go to: the one the mouse was on last, or that was
/// put beside the PC last. Empty when there never was one.
pub fn phone_beside_last() -> String {
    read_runtime(|s| s.phone_beside_last.clone())
}

/// Per-device Beside this PC options (#1462), keyed by device ID.
pub fn beside_options_all() -> std::collections::HashMap<String, BesideDeviceOptions> {
    read_runtime(|s| s.beside_options.clone())
}

pub fn set_beside_options_all(options: std::collections::HashMap<String, BesideDeviceOptions>) {
    let options = normalize_beside_options(options);
    change_runtime(|s| s.beside_options = options);
    // The hook has the part of the edge that crosses.
    #[cfg(any(windows, target_os = "macos"))]
    crate::pointer_out::look_again();
}

pub fn set_beside_options_for(device_id: &str, mut options: BesideDeviceOptions) {
    let id = device_id.trim();
    if id.is_empty() {
        return;
    }
    options.normalize();
    change_runtime(|s| {
        if options == BesideDeviceOptions::default() {
            s.beside_options.remove(id);
        } else {
            s.beside_options.insert(id.to_owned(), options);
        }
    });
    #[cfg(any(windows, target_os = "macos"))]
    crate::pointer_out::look_again();
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_options_for(device_id: &str) -> BesideDeviceOptions {
    read_runtime(|s| s.beside_options.get(device_id).cloned()).unwrap_or_default()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_edge_zone(device: &nectarlink_core::DeviceId) -> crate::pointer_flow::EdgeZone {
    beside_options_for(&device.to_string()).edge_zone()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_dwell_ms(device: &nectarlink_core::DeviceId) -> u32 {
    beside_options_for(&device.to_string()).dwell_ms
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_drag_to_scroll(device: &nectarlink_core::DeviceId) -> bool {
    beside_options_for(&device.to_string()).drag_to_scroll
}

/// What this PC's Ctrl, Win and Alt are on the Mac `device`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_mac_keys(device: &nectarlink_core::DeviceId) -> crate::pointer_flow::MacKeys {
    beside_options_for(&device.to_string()).mac_keys()
}

/// What this Mac's Command, Control and Option are on the PC `device`.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub fn beside_pc_keys(device: &nectarlink_core::DeviceId) -> crate::pointer_flow::PcKeys {
    beside_options_for(&device.to_string()).pc_keys()
}

/// The keys that turn that on and off, or empty.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn mouse_stays_keys() -> String {
    read_runtime(|s| s.mouse_stays_hotkey.clone())
}

pub fn set_mouse_stays_keys(keys: &str) {
    change_runtime(|s| keys.clone_into(&mut s.mouse_stays_hotkey));
}

/// "Keep the mouse on this PC": it goes over to no device until it's off again.
pub fn mouse_stays_here() -> bool {
    read_runtime(|s| s.mouse_stays_here)
}

pub fn set_mouse_stays_here(on: bool) {
    let was = mouse_stays_here();
    change_runtime(|s| s.mouse_stays_here = on);
    #[cfg(any(windows, target_os = "macos"))]
    if was != on {
        crate::pointer_out::stay_here_changed(on);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = was;
}

pub fn normalize_beside_options(
    options: std::collections::HashMap<String, BesideDeviceOptions>,
) -> std::collections::HashMap<String, BesideDeviceOptions> {
    options
        .into_iter()
        .filter_map(|(id, mut opts)| {
            let id = id.trim().to_owned();
            if id.is_empty() {
                return None;
            }
            opts.normalize();
            (opts != BesideDeviceOptions::default()).then_some((id, opts))
        })
        .collect()
}

#[allow(dead_code)]
pub fn away_mode() -> bool {
    read_runtime(|s| s.away_mode)
}

pub fn set_away_mode(on: bool) {
    change_runtime(|s| s.away_mode = on);
    if let Some(node) = crate::core_host::node() {
        node.set_away_mode(on);
    }
}

/// The charge a full-battery alert can be set to, in percent.
pub const BATTERY_FULL_THRESHOLDS: std::ops::RangeInclusive<u8> = 50..=100;
/// The charge a low-battery alert can be set to, in percent.
pub const BATTERY_LOW_THRESHOLDS: std::ops::RangeInclusive<u8> = 5..=50;
/// How much of a phone's sound the PC can hold before playing it.
pub const PHONE_SOUND_BUFFERS_MS: std::ops::RangeInclusive<u16> = 20..=500;
/// How loud a phone's sound can play here, in percent of what it sends.
pub const PHONE_SOUND_VOLUMES: std::ops::RangeInclusive<u8> = 0..=100;

/// `value`, a number from Settings, brought into `range`.
pub fn within<T: Copy + Into<i32> + TryFrom<i32>>(value: i32, range: &std::ops::RangeInclusive<T>) -> T {
    let (start, end) = (*range.start(), *range.end());
    T::try_from(value.clamp(start.into(), end.into())).unwrap_or(start)
}

pub fn battery_full_threshold() -> u8 {
    read_runtime(|s| s.battery_full_threshold)
}

pub fn set_battery_full_threshold(threshold: u8) {
    let clamped = threshold.clamp(*BATTERY_FULL_THRESHOLDS.start(), *BATTERY_FULL_THRESHOLDS.end());
    change_runtime(|s| s.battery_full_threshold = clamped);
}

/// How much of a phone's sound the PC holds before playing it.
pub fn phone_sound_buffer_ms() -> u32 {
    read_runtime(|s| u32::from(s.phone_sound_buffer_ms))
}

pub fn set_phone_sound_buffer_ms(ms: u16) {
    let ms = ms.clamp(*PHONE_SOUND_BUFFERS_MS.start(), *PHONE_SOUND_BUFFERS_MS.end());
    change_runtime(|s| s.phone_sound_buffer_ms = ms);
}

/// Whether cached photo thumbnails and viewer previews are removed as soon as a phone disconnects (#802).
pub fn clear_photo_thumbnails_on_disconnect() -> bool {
    read_runtime(|s| s.clear_photo_thumbnails_on_disconnect)
}

pub fn set_clear_photo_thumbnails_on_disconnect(on: bool) {
    change_runtime(|s| s.clear_photo_thumbnails_on_disconnect = on);
    crate::automations::sync_disconnect_waits();
}

/// Whether an iPhone's HEIC photos are saved as JPEG.
pub fn iphone_photos_as_jpeg() -> bool {
    read_runtime(|s| s.iphone_photos_as_jpeg)
}

pub fn set_iphone_photos_as_jpeg(on: bool) {
    change_runtime(|s| s.iphone_photos_as_jpeg = on);
}

/// How loud a phone's sound plays here, `0..=100` of what it sends (#577).
pub fn phone_sound_volume() -> u8 {
    read_runtime(|s| s.phone_sound_volume)
}

pub fn set_phone_sound_volume(level: u8) {
    let level = level.min(*PHONE_SOUND_VOLUMES.end());
    change_runtime(|s| s.phone_sound_volume = level);
}

/// Sets and saves it, for a change from the phone (its volume keys).
pub fn remember_phone_sound_volume(level: u8) {
    set_phone_sound_volume(level);
    save_phone_sound_volume(&crate::core_host::host().data_dir, phone_sound_volume());
}

/// Saves how loud a phone's sound plays here in `dir`.
pub(super) fn save_phone_sound_volume(dir: &Path, level: u8) {
    save_value_in_background(dir, "phoneSoundVolume", |settings| settings.phone_sound_volume = level);
}

/// At or under this (and not charging), a phone's battery is low (#478).
pub fn battery_low_threshold() -> u8 {
    read_runtime(|s| s.battery_low_threshold)
}

pub fn set_battery_low_threshold(threshold: u8) {
    let clamped = threshold.clamp(*BATTERY_LOW_THRESHOLDS.start(), *BATTERY_LOW_THRESHOLDS.end());
    change_runtime(|s| s.battery_low_threshold = clamped);
}

/// Most apps pinned on one phone, or on all of them together: far more than
/// anyone pins, so joining the phones' pins (#1628) leaves none out.
pub const MAX_PINNED_APPS: usize = 200;

/// Every phone's pinned apps (#477), by device ID: package names, in order.
pub fn pinned_apps_all() -> std::collections::HashMap<String, Vec<String>> {
    read_runtime(|s| s.pinned_apps.clone())
}

pub fn set_pinned_apps_all(pins: std::collections::HashMap<String, Vec<String>>) {
    change_runtime(|s| s.pinned_apps = pins);
}

/// The apps pinned on every phone (#1628), in order, or `None` while each
/// phone has its own.
pub fn shared_pinned_apps() -> Option<Vec<String>> {
    read_runtime(|s| s.shared_pinned_apps.clone())
}

pub fn set_shared_pinned_apps(shared: Option<Vec<String>>) {
    change_runtime(|s| s.shared_pinned_apps = shared);
}

/// Makes the pinned apps and their order the same on every phone (#1628), or
/// each phone's own again. Turned on, the pins of the `paired` phones are
/// joined, phone after phone. Turned off, every phone keeps the pins it has
/// now, as a list of its own.
pub fn set_pin_apps_everywhere(paired: &[String], on: bool) {
    change_runtime(|s| {
        if on {
            if s.shared_pinned_apps.is_none() {
                let lists = paired.iter().filter_map(|device| s.pinned_apps.get(device));
                s.shared_pinned_apps = Some(normalize_pinned_apps(lists.flatten().cloned().collect()));
            }
        } else if let Some(shared) = s.shared_pinned_apps.take() {
            // Phones no longer paired follow too, as for hidden apps.
            let known: Vec<String> = s.pinned_apps.keys().chain(paired).cloned().collect();
            s.pinned_apps = if shared.is_empty() {
                std::collections::HashMap::new()
            } else {
                known.into_iter().map(|device| (device, shared.clone())).collect()
            };
        }
    });
}

/// Pinned apps shared by the phones as they may be kept: no blank key, each
/// key once, at most [`MAX_PINNED_APPS`].
pub fn normalize_pinned_apps(keys: Vec<String>) -> Vec<String> {
    let mut kept = normalize_app_keys(keys);
    kept.truncate(MAX_PINNED_APPS);
    kept
}

/// `device`'s pinned apps, in the order the user gave them (new pins go last):
/// every phone's while they're shared.
pub fn pinned_apps(device: &str) -> Vec<String> {
    read_runtime(|s| s.shared_pinned_apps.as_ref().or_else(|| s.pinned_apps.get(device)).cloned())
        .unwrap_or_default()
}

/// Pins `pkg` on `device` (last, up to [`MAX_PINNED_APPS`]) or unpins it: on
/// every phone while pins are shared.
pub fn set_app_pinned(device: &str, pkg: &str, on: bool) {
    change_runtime(|s| {
        if let Some(shared) = &mut s.shared_pinned_apps {
            shared.retain(|p| p != pkg);
            if on && shared.len() < MAX_PINNED_APPS {
                shared.push(pkg.to_owned());
            }
            return;
        }
        let map = &mut s.pinned_apps;
        let list = map.entry(device.to_owned()).or_default();
        list.retain(|p| p != pkg);
        if on && list.len() < MAX_PINNED_APPS {
            list.push(pkg.to_owned());
        }
        if list.is_empty() {
            map.remove(device);
        }
    });
}

/// Moves the pinned app `key` on `device` to where the pinned app `to` is
/// (#1623), on every phone while pins are shared; the ones between make room.
/// Naming the neighbour rather than a number keeps pins the page leaves out
/// (hidden, turned off, or not on this phone) in place. Whether anything moved.
pub fn move_pinned_app(device: &str, key: &str, to: &str) -> bool {
    change_runtime(|s| {
        let Some(list) = s.shared_pinned_apps.as_mut().or_else(|| s.pinned_apps.get_mut(device)) else {
            return false;
        };
        let place = |wanted: &str| list.iter().position(|p| p == wanted);
        let (Some(from), Some(to)) = (place(key), place(to)) else { return false };
        if from == to {
            return false;
        }
        let app = list.remove(from);
        list.insert(to, app);
        true
    })
}

/// Most apps hidden on one phone (#1606): far more than a phone holds.
pub const MAX_HIDDEN_APPS: usize = 1000;

/// Every phone's hidden apps (#1606), by device ID: app keys.
pub fn hidden_apps_all() -> std::collections::HashMap<String, Vec<String>> {
    read_runtime(|s| s.hidden_apps.clone())
}

pub fn set_hidden_apps_all(hidden: std::collections::HashMap<String, Vec<String>>) {
    change_runtime(|s| s.hidden_apps = hidden);
}

/// The apps hidden on every phone (#1628), or `None` while each phone has its own.
pub fn shared_hidden_apps() -> Option<Vec<String>> {
    read_runtime(|s| s.shared_hidden_apps.clone())
}

pub fn set_shared_hidden_apps(shared: Option<Vec<String>>) {
    change_runtime(|s| s.shared_hidden_apps = shared);
}

/// Makes hiding an app apply to every phone (#1628), or to each on its own
/// again. Turned on, the lists of the `paired` phones are joined, so no
/// phone shows an app again that it hid. Turned off, every phone keeps what
/// it hides now, as a list of its own.
pub fn set_hide_apps_everywhere(paired: &[String], on: bool) {
    change_runtime(|s| {
        if on {
            if s.shared_hidden_apps.is_none() {
                let lists = paired.iter().filter_map(|device| s.hidden_apps.get(device));
                s.shared_hidden_apps = Some(normalize_app_keys(lists.flatten().cloned().collect()));
            }
        } else if let Some(shared) = s.shared_hidden_apps.take() {
            // The lists of phones no longer paired follow too: one paired
            // again would otherwise bring back what it hid before.
            let known: Vec<String> = s.hidden_apps.keys().chain(paired).cloned().collect();
            s.hidden_apps =
                normalize_hidden_apps(known.into_iter().map(|device| (device, shared.clone())).collect());
        }
    });
}

/// `device`'s hidden apps: every phone's while they're shared.
pub fn hidden_apps(device: &str) -> Vec<String> {
    read_runtime(|s| s.shared_hidden_apps.as_ref().or_else(|| s.hidden_apps.get(device)).cloned())
        .unwrap_or_default()
}

/// Hides `key` on `device`'s Apps page (up to [`MAX_HIDDEN_APPS`]) or shows
/// it again: on every phone's while they're shared.
pub fn set_app_hidden(device: &str, key: &str, on: bool) {
    if device.is_empty() || key.is_empty() {
        return;
    }
    change_runtime(|s| {
        if let Some(shared) = &mut s.shared_hidden_apps {
            shared.retain(|k| k != key);
            if on && shared.len() < MAX_HIDDEN_APPS {
                shared.push(key.to_owned());
            }
            return;
        }
        let map = &mut s.hidden_apps;
        let list = map.entry(device.to_owned()).or_default();
        list.retain(|k| k != key);
        if on && list.len() < MAX_HIDDEN_APPS {
            list.push(key.to_owned());
        }
        if list.is_empty() {
            map.remove(device);
        }
    });
}

/// A list of hidden apps as it may be kept: no blank key, each key once,
/// at most [`MAX_HIDDEN_APPS`].
pub fn normalize_app_keys(keys: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for key in keys {
        if !key.trim().is_empty() && key.len() <= 512 && !kept.contains(&key) && kept.len() < MAX_HIDDEN_APPS
        {
            kept.push(key);
        }
    }
    kept
}

/// Hidden apps as they may be kept: no blank device, each phone's list as
/// [`normalize_app_keys`] keeps it, and no phone without any.
pub fn normalize_hidden_apps(
    hidden: std::collections::HashMap<String, Vec<String>>,
) -> std::collections::HashMap<String, Vec<String>> {
    hidden
        .into_iter()
        .filter(|(device, _)| !device.trim().is_empty())
        .filter_map(|(device, keys)| {
            let kept = normalize_app_keys(keys);
            (!kept.is_empty()).then_some((device, kept))
        })
        .collect()
}

/// Apps of one phone that open together (#1085).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppGroup {
    /// What a Deck tile names it by (`nectarlink_core::deck`'s IDs).
    pub id: String,
    /// The phone, by device ID.
    pub device: String,
    pub name: String,
    /// App keys, in the order they open.
    pub apps: Vec<String>,
}

/// Most apps in one group: as many windows as a phone runs for one PC.
pub const MAX_GROUP_APPS: usize = 10;
/// Most groups in all.
pub const MAX_APP_GROUPS: usize = 100;
/// Longest name of a group, in characters.
const MAX_GROUP_NAME: usize = 40;

/// A group's name as it may be kept: one line, not too long.
fn group_name(name: &str) -> String {
    let line: String = name.chars().filter(|c| !c.is_control()).collect();
    line.trim().chars().take(MAX_GROUP_NAME).collect::<String>().trim_end().to_owned()
}

/// Groups as they may be kept: each ID once, with a phone, a name and apps.
pub fn normalize_app_groups(groups: Vec<AppGroup>) -> Vec<AppGroup> {
    let mut kept: Vec<AppGroup> = Vec::new();
    for mut group in groups {
        group.name = group_name(&group.name);
        group.apps = normalize_app_keys(std::mem::take(&mut group.apps));
        group.apps.retain(|key| nectarlink_core::is_app_key(key));
        group.apps.truncate(MAX_GROUP_APPS);
        let whole = nectarlink_core::deck::is_valid_deck_id(&group.id)
            && !group.device.trim().is_empty()
            && !group.name.is_empty()
            && !group.apps.is_empty();
        if whole && kept.len() < MAX_APP_GROUPS && !kept.iter().any(|g| g.id == group.id) {
            kept.push(group);
        }
    }
    kept
}

/// Every phone's groups of apps.
pub fn app_groups_all() -> Vec<AppGroup> {
    read_runtime(|s| s.app_groups.clone())
}

pub fn set_app_groups_all(groups: Vec<AppGroup>) {
    change_runtime(|s| s.app_groups = groups);
}

/// The group called `id` by a Deck tile.
pub fn app_group(id: &str) -> Option<AppGroup> {
    read_runtime(|s| s.app_groups.iter().find(|g| g.id == id).cloned())
}

/// Saves a group: the one with its ID changes, any other is new and goes last.
/// Whether it was kept.
pub fn save_app_group(group: AppGroup) -> bool {
    let Some(group) = normalize_app_groups(vec![group]).pop() else { return false };
    change_runtime(|s| {
        if let Some(old) = s.app_groups.iter_mut().find(|g| g.id == group.id) {
            *old = group;
            return true;
        }
        if s.app_groups.len() >= MAX_APP_GROUPS {
            return false;
        }
        s.app_groups.push(group);
        true
    })
}

pub fn remove_app_group(id: &str) {
    change_runtime(|s| s.app_groups.retain(|g| g.id != id));
}

/// A list of device IDs as it may be kept: no blanks, each once.
pub fn normalize_device_list(devices: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for device in devices {
        if !device.trim().is_empty() && !out.contains(&device) {
            out.push(device);
        }
    }
    out
}

/// The phones whose Apps page leaves out turned-off apps (#1606).
pub fn apps_hide_off_phones() -> Vec<String> {
    read_runtime(|s| s.apps_hide_off.clone())
}

pub fn set_apps_hide_off_phones(phones: Vec<String>) {
    change_runtime(|s| s.apps_hide_off = phones);
}

/// Whether `device`'s Apps page leaves out turned-off apps.
pub fn apps_hide_off(device: &str) -> bool {
    read_runtime(|s| s.apps_hide_off.iter().any(|d| d == device))
}

/// Leaves turned-off apps out of `device`'s Apps page, or shows them again.
pub fn set_apps_hide_off(device: &str, on: bool) {
    if device.is_empty() {
        return;
    }
    change_runtime(|s| {
        s.apps_hide_off.retain(|d| d != device);
        if on {
            s.apps_hide_off.push(device.to_owned());
        }
    });
}

/// Every phone's Home layout (#476).
pub fn home_layouts_all() -> crate::home_layout::HomeLayouts {
    read_runtime(|s| s.home_layouts.clone())
}

pub fn set_home_layouts_all(layouts: crate::home_layout::HomeLayouts) {
    change_runtime(|s| s.home_layouts = layouts);
}

/// Reads or changes the Home layouts in one go. `change` runs under the
/// settings' lock, so it must not call back into this module.
pub fn with_home_layouts<R>(change: impl FnOnce(&mut crate::home_layout::HomeLayouts) -> R) -> R {
    change_runtime(|s| change(&mut s.home_layouts))
}

/// Most devices pinned to the sidebar (#873): more than fits even in a
/// maximized window, and it keeps the list and its menu short.
pub const MAX_RAIL_DEVICES: usize = 8;

/// The devices pinned to the sidebar (#873), by device ID, in the user's order.
pub fn rail_devices() -> Vec<String> {
    read_runtime(|s| s.rail_devices.clone())
}

pub fn set_rail_devices(devices: Vec<String>) {
    let devices = normalize_rail_devices(devices);
    change_runtime(|s| s.rail_devices = devices);
}

/// The device the Shelf sends to (#1167), by device ID: `None` until one is
/// picked in the Shelf, and then the device the window shows is used.
pub fn shelf_device() -> Option<String> {
    read_runtime(|s| s.shelf_device.clone())
}

pub fn set_shelf_device(device: Option<String>) {
    let device = normalize_shelf_device(device);
    change_runtime(|s| s.shelf_device = device);
}

/// A device ID, or nothing for anything that can't be one.
pub fn normalize_shelf_device(device: Option<String>) -> Option<String> {
    device.map(|d| d.trim().to_owned()).filter(|d| is_device_id(d))
}

/// Whether `id` can be a device ID as `DeviceId` writes it (z-base-32).
fn is_device_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The pinned list as it may be kept: device IDs only, each once, in order,
/// up to [`MAX_RAIL_DEVICES`].
pub fn normalize_rail_devices(devices: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(devices.len().min(MAX_RAIL_DEVICES));
    for id in devices {
        let id = id.trim();
        if kept.len() < MAX_RAIL_DEVICES && is_device_id(id) && !kept.iter().any(|k| k == id) {
            kept.push(id.to_owned());
        }
    }
    kept
}

/// `devices` with `id` pinned last when `on` (unless it's there already or the
/// list is full), or unpinned otherwise.
pub fn with_rail_pinned(mut devices: Vec<String>, id: &str, on: bool) -> Vec<String> {
    if !on {
        devices.retain(|d| d != id);
    } else if is_device_id(id) && !devices.iter().any(|d| d == id) && devices.len() < MAX_RAIL_DEVICES {
        devices.push(id.to_owned());
    }
    devices
}

/// `devices` with `id` moved to place `to` (counted after it's taken out, and
/// kept within the list). An ID that isn't pinned changes nothing.
pub fn with_rail_moved(mut devices: Vec<String>, id: &str, to: usize) -> Vec<String> {
    if let Some(from) = devices.iter().position(|d| d == id) {
        let moved = devices.remove(from);
        let to = to.min(devices.len());
        devices.insert(to, moved);
    }
    devices
}

/// `devices` without the ones that aren't paired any more. `paired` empty
/// means the device list hasn't loaded yet, and then nothing is dropped:
/// that would unpin every device.
pub fn rail_devices_among(mut devices: Vec<String>, paired: &[String]) -> Vec<String> {
    if !paired.is_empty() {
        devices.retain(|d| paired.contains(d));
    }
    devices
}

/// An unpaired device leaves the sidebar. Changes the list kept here only;
/// returns whether it was pinned, so the caller can have it saved.
pub fn unpin_rail_device(id: &str) -> bool {
    change_runtime(|s| {
        let before = s.rail_devices.len();
        s.rail_devices.retain(|d| d != id);
        s.rail_devices.len() != before
    })
}

/// Default order of the movable pages in the navigation rail (#1062).
/// Home stays first and Settings stays last; everything in between can be
/// reordered by the user. `adb` shows only while adb commands are on (#1733).
pub const DEFAULT_RAIL_PAGES: &[&str] =
    &["notifications", "messages", "calls", "photos", "apps", "deck", "guide", "adb"];

/// The user's order of the movable pages in the sidebar (#1062); empty means
/// [`DEFAULT_RAIL_PAGES`].
pub fn rail_pages() -> Vec<String> {
    read_runtime(|s| s.rail_pages.clone())
}

pub fn set_rail_pages(pages: Vec<String>) {
    let pages = normalize_rail_pages(pages);
    change_runtime(|s| s.rail_pages = pages);
}

/// The full list of movable rail pages in the effective order: known keys from
/// `pages` (each once, in order), followed by any missing keys from
/// [`DEFAULT_RAIL_PAGES`] in their default order.
pub fn effective_rail_pages(pages: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(DEFAULT_RAIL_PAGES.len());
    for page in pages {
        let key = page.trim().to_ascii_lowercase();
        if let Some(&canonical) = DEFAULT_RAIL_PAGES.iter().find(|&&d| d == key)
            && !kept.iter().any(|k| k == canonical)
        {
            kept.push(canonical.to_owned());
        }
    }
    for &default_key in DEFAULT_RAIL_PAGES {
        if !kept.iter().any(|k| k == default_key) {
            kept.push(default_key.to_owned());
        }
    }
    kept
}

/// Whether `pages` represents the default order (empty or equal to
/// [`DEFAULT_RAIL_PAGES`]).
pub fn is_default_rail_pages(pages: &[String]) -> bool {
    pages.is_empty() || pages.iter().map(String::as_str).eq(DEFAULT_RAIL_PAGES.iter().copied())
}

/// The rail page order as it may be stored: empty when it equals
/// [`DEFAULT_RAIL_PAGES`], otherwise all movable pages in order.
pub fn normalize_rail_pages(pages: Vec<String>) -> Vec<String> {
    let ordered = effective_rail_pages(&pages);
    if is_default_rail_pages(&ordered) { Vec::new() } else { ordered }
}

/// `pages` with `page` moved to place `to` in the movable page list. Unknown
/// or pinned keys (`"home"`, `"settings"`) change nothing.
pub fn with_rail_page_moved(pages: Vec<String>, page: &str, to: usize) -> Vec<String> {
    let mut ordered = effective_rail_pages(&pages);
    if let Some(from) = ordered.iter().position(|p| p == page) {
        let moved = ordered.remove(from);
        let to = to.min(ordered.len());
        ordered.insert(to, moved);
    }
    normalize_rail_pages(ordered)
}

/// The movable pages hidden from the sidebar (#1608).
pub fn hidden_rail_pages() -> Vec<String> {
    read_runtime(|s| s.hidden_rail_pages.clone())
}

pub fn set_hidden_rail_pages(pages: &[String]) {
    let pages = normalize_hidden_rail_pages(pages);
    change_runtime(|s| s.hidden_rail_pages = pages);
}

/// Hidden sidebar pages as they're stored: known movable keys only, each
/// once, in [`DEFAULT_RAIL_PAGES`] order. Home and Settings are never hidden.
pub fn normalize_hidden_rail_pages(pages: &[String]) -> Vec<String> {
    DEFAULT_RAIL_PAGES
        .iter()
        .filter(|&&key| pages.iter().any(|p| p.trim().eq_ignore_ascii_case(key)))
        .map(|&key| key.to_owned())
        .collect()
}

/// `pages` with `page` hidden from the sidebar when `hidden`, and shown
/// otherwise. Unknown or pinned keys (`"home"`, `"settings"`) change nothing.
pub fn with_rail_page_hidden(pages: &[String], page: &str, hidden: bool) -> Vec<String> {
    let mut list = normalize_hidden_rail_pages(pages);
    let Some(&key) = DEFAULT_RAIL_PAGES.iter().find(|&&k| k == page) else {
        return list;
    };
    list.retain(|p| p != key);
    if hidden {
        list.push(key.to_owned());
    }
    normalize_hidden_rail_pages(&list)
}

/// The name the user gave this PC, or "" to go by its hostname (#648).
pub fn own_name() -> String {
    read_runtime(|s| s.own_name.clone())
}

pub fn set_own_name(name: String) {
    change_runtime(|s| s.own_name = name);
}

/// The phones whose screen stays off for mirroring and app windows, by device ID.
pub fn keep_screen_off_phones() -> Vec<String> {
    read_runtime(|s| s.keep_screen_off.clone())
}

/// `phones` with `device` in it when `on`, and out of it otherwise.
pub fn with_keep_screen_off(mut phones: Vec<String>, device: &str, on: bool) -> Vec<String> {
    phones.retain(|phone| phone != device);
    if on {
        phones.push(device.to_owned());
    }
    phones
}

pub fn set_keep_screen_off_phones(phones: Vec<String>) {
    change_runtime(|s| s.keep_screen_off = phones);
}

pub fn device_nicknames() -> std::collections::HashMap<String, String> {
    read_runtime(|s| s.device_nicknames.clone())
}

pub fn set_device_nicknames(nicknames: std::collections::HashMap<String, String>) {
    change_runtime(|s| s.device_nicknames = nicknames);
}

pub fn nickname_for(device_id: &str) -> Option<String> {
    read_runtime(|s| s.device_nicknames.get(device_id).cloned()).filter(|s| !s.trim().is_empty())
}

pub fn set_nickname(device_id: &str, nickname: Option<String>) {
    let nickname = nickname.filter(|s| !s.trim().is_empty()).map(|nick| nick.trim().to_string());
    change_runtime(|s| match nickname {
        Some(nick) => {
            s.device_nicknames.insert(device_id.to_string(), nick);
        }
        None => {
            s.device_nicknames.remove(device_id);
        }
    });
}

/// OBS port and encrypted password, as stored.
pub fn obs_settings() -> (u16, Option<String>) {
    read_runtime(|s| (s.obs_port, s.obs_password.clone()))
}

pub fn set_obs_settings(port: u16, protected_password: Option<String>) {
    change_runtime(|s| {
        s.obs_port = port;
        s.obs_password = protected_password;
    });
}

/// Encrypts an OBS password for storage with this PC's key store, as base64 for the file.
pub fn protect_obs_password(password: &str) -> Option<String> {
    let sealed = crate::core_host::key_protector()?.protect(password.as_bytes()).ok()?;
    Some(data_encoding::BASE64.encode(&sealed))
}

/// Keeps the OBS password saved in `dir` sealed by `protector`, or, not `sealed`, only as
/// base64. One another key sealed is left alone.
#[cfg(target_os = "linux")]
pub fn reseal_obs_password(
    dir: &Path,
    protector: &dyn nectarlink_core::KeyProtector,
    sealed: bool,
) -> std::io::Result<()> {
    let base64 = &data_encoding::BASE64;
    let changed = |kept: &Option<String>| {
        let kept = base64.decode(kept.as_ref()?.as_bytes()).ok()?;
        if protector.is_sealed(&kept) == sealed {
            return None;
        }
        let plain = protector.unprotect(&kept).ok()?;
        Some(base64.encode(&if sealed { protector.protect(&plain).ok()? } else { plain }))
    };
    Settings::update(dir, |s| {
        if let Some(new) = changed(&s.obs_password) {
            s.obs_password = Some(new);
        }
    })?;
    if let Some(new) = changed(&obs_settings().1) {
        change_runtime(|s| s.obs_password = Some(new));
    }
    Ok(())
}

/// The OBS password in clear, for one connection; `None` when unset or unreadable.
pub fn obs_password() -> Option<String> {
    let stored = obs_settings().1?;
    let sealed = data_encoding::BASE64.decode(stored.as_bytes()).ok()?;
    let plain = crate::core_host::key_protector()?.unprotect(&sealed).ok()?;
    String::from_utf8(plain).ok()
}

pub fn folder_sync_rules() -> Vec<crate::folder_sync::FolderSyncRule> {
    read_runtime(|s| s.folder_sync_rules.clone())
}

pub fn set_folder_sync_rules(rules: Vec<crate::folder_sync::FolderSyncRule>) {
    change_runtime(|s| s.folder_sync_rules = rules);
    crate::folder_sync::wake_poller();
}

pub fn folder_sync_interval_secs() -> u32 {
    read_runtime(|s| s.folder_sync_interval_secs)
}

pub fn set_folder_sync_interval_secs(secs: u32) {
    let secs = crate::folder_sync::sane_interval_secs(secs);
    change_runtime(|s| s.folder_sync_interval_secs = secs);
    crate::folder_sync::on_interval_changed();
}

pub fn automation_rules() -> Vec<crate::automations::AutomationRule> {
    read_runtime(|s| s.automation_rules.clone())
}

pub fn set_automation_rules(rules: Vec<crate::automations::AutomationRule>) {
    change_runtime(|s| s.automation_rules = rules);
    // Phones judge nearness for a "moves away" rule (#862).
    crate::automations::sync_watch();
    crate::automations::sync_disconnect_waits();
}

/// The phones allowed on this PC to start playing its sound on themselves.
pub fn pc_audio_phones() -> Vec<String> {
    read_runtime(|s| s.pc_audio_phones.clone())
}

/// An unpaired phone doesn't start this PC's sound without asking when it's
/// paired again. Changes the list kept here only, as [`unpin_rail_device`].
pub fn forget_pc_audio_phone(id: &str) -> bool {
    change_runtime(|s| {
        let before = s.pc_audio_phones.len();
        s.pc_audio_phones.retain(|p| p != id);
        s.pc_audio_phones.len() != before
    })
}

pub fn set_pc_audio_phones(phones: Vec<String>) {
    change_runtime(|s| s.pc_audio_phones = phones);
}

pub fn window_geometry() -> (Option<String>, Option<i32>, Option<i32>, u32, u32, bool) {
    read_runtime(|s| {
        (s.window_screen.clone(), s.window_x, s.window_y, s.window_width, s.window_height, s.window_maximized)
    })
}

pub fn set_window_geometry(
    screen: Option<String>,
    x: Option<i32>,
    y: Option<i32>,
    width: u32,
    height: u32,
    maximized: bool,
) {
    let screen = screen.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let (x, y) = if x.is_some() && y.is_some() { (x, y) } else { (None, None) };
    let width = width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH);
    let height = height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT);
    change_runtime(|s| {
        s.window_screen = screen;
        s.window_x = x;
        s.window_y = y;
        s.window_width = width;
        s.window_height = height;
        s.window_maximized = maximized;
    });
}

/// The Reduce motion choice (#1605): "system", "on" or "off".
pub fn reduce_motion_choice() -> String {
    read_runtime(|s| s.reduce_motion.clone())
}

/// Sets the Reduce motion choice; the app's motion follows at once.
pub fn set_reduce_motion_choice(choice: &str) {
    let choice = crate::motion::normalize(choice);
    let changed = change_runtime(|s| std::mem::replace(&mut s.reduce_motion, choice.into()) != choice);
    if changed {
        crate::bridge::appearance::motion_changed();
    }
}

/// Whether NectarLink reduces its motion now: the choice in Settings, or
/// with "system" the desktop's own setting.
pub fn reduce_motion() -> bool {
    crate::motion::reduced(&reduce_motion_choice(), crate::platform::reduce_motion)
}

impl Settings {
    pub fn apply_runtime(&self) {
        crate::local_contacts::configure(self.local_contacts_system);
        set_reduce_motion_choice(&self.reduce_motion);
        set_hide_tray_icon(self.hide_tray_icon);
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        crate::platform::tray::set_one_colour(self.tray_one_colour);
        set_tray_left_click(&self.tray_left_click);
        set_tray_double_click(&self.tray_double_click);
        set_tray_middle_click(&self.tray_middle_click);
        set_tray_middle_double_click(&self.tray_middle_double_click);
        set_media_tray_left_click(&self.media_tray_left_click);
        set_media_tray_double_click(&self.media_tray_double_click);
        set_media_tray_middle_click(&self.media_tray_middle_click);
        set_media_tray_middle_double_click(&self.media_tray_middle_double_click);
        set_skip_seconds(self.skip_seconds);
        set_tray_wheel(&self.tray_wheel);
        set_tray_hover(&self.tray_hover);
        set_media_tray_hover(&self.media_tray_hover);
        set_media_tray_wheel(&self.media_tray_wheel);
        set_media_tray(self.media_tray, self.media_tray_keep);
        set_clipboard_auto_copy_received_files(self.clipboard_auto_copy_received_files);
        set_open_shared_files(self.open_shared_files);
        set_enter_sends(self.enter_sends);
        set_received_folder(self.received_folder.clone());
        set_phones_folder(self.phones_folder.clone());
        crate::platform::toast::set_sound(self.notification_sound);
        set_screen_edge_drop(self.screen_edge_drop, &self.screen_edge_drop_side);
        set_sync_wifi_only(self.sync_wifi_only);
        set_sync_passwords(self.sync_passwords);
        set_smaller_copied_photo_png(self.smaller_copied_photo_png);
        set_clipboard_exclusion_lists(
            self.clipboard_excluded_apps.clone(),
            self.clipboard_history_excluded_apps.clone(),
        );
        set_keep_popups_paused(self.keep_popups_paused);
        set_usb_debugging(self.usb_debugging);
        set_adb_commands(self.adb_commands);
        set_adb_saved_commands(self.adb_saved_commands.clone());
        crate::platform::bluetooth_link::set_enabled(self.bluetooth_link);
        crate::state::set_history_days(self.notification_history_days);
        set_notification_badge_all(self.notification_badge_all);
        crate::app_badge::set_enabled(self.app_icon_badge);
        set_mirror_quality(&self.mirror_quality);
        set_mirror_fps(self.mirror_fps);
        set_pc_screen_quality(self.pc_screen_resolution, self.pc_screen_fps);
        set_extra_monitor_follows(self.extra_monitor_follows);
        set_flow_follow_clipboard(self.flow_follow_clipboard);
        set_hide_cursor_on_phone(self.hide_cursor_on_phone);
        set_mouse_stays_here(self.mouse_stays_here);
        set_mouse_stays_keys(&self.mouse_stays_hotkey);
        set_beside_options_all(self.beside_options.clone());
        change_runtime(|s| s.phone_beside_last.clone_from(&self.phone_beside_last));
        change_runtime(|s| s.beside_left_out.clone_from(&self.beside_left_out));
        set_beside_places(self.beside_places.clone());
        set_folder_sync_rules(self.folder_sync_rules.clone());
        set_folder_sync_interval_secs(self.folder_sync_interval_secs);
        set_obs_settings(
            if self.obs_port == 0 { crate::obs::DEFAULT_PORT } else { self.obs_port },
            self.obs_password.clone(),
        );
        set_nectar_island(self.nectar_island);
        set_nectar_island_calls(self.nectar_island_calls);
        set_menu_bar_status(self.menu_bar_status);
        set_automation_rules(self.automation_rules.clone());
        set_pc_audio_phones(self.pc_audio_phones.clone());
        restore_pc_audio(self.stream_pc_audio_to_phone, self.pc_audio_phone.as_deref());
        set_share_pc_storage(self.share_pc_storage);
        set_forward_pc_notifications_to_phone(self.forward_pc_notifications_to_phone);
        set_away_mode(self.away_mode);
        set_battery_full_threshold(self.battery_full_threshold);
        set_battery_low_threshold(self.battery_low_threshold);
        set_phone_sound_buffer_ms(self.phone_sound_buffer_ms);
        set_phone_sound_volume(self.phone_sound_volume);
        set_keep_screen_off_phones(self.keep_screen_off.clone());
        set_own_name(self.own_name.clone());
        set_device_nicknames(self.device_nicknames.clone());
        set_pinned_apps_all(self.pinned_apps.clone());
        set_shared_pinned_apps(self.shared_pinned_apps.clone());
        set_hidden_apps_all(self.hidden_apps.clone());
        set_shared_hidden_apps(self.shared_hidden_apps.clone());
        set_app_groups_all(self.app_groups.clone());
        set_incognito_until(self.incognito_until);
        set_apps_hide_off_phones(self.apps_hide_off.clone());
        set_home_layouts_all(self.home_layouts.clone());
        set_rail_devices(self.rail_devices.clone());
        set_rail_pages(self.rail_pages.clone());
        set_hidden_rail_pages(&self.hidden_rail_pages);
        set_shelf_device(self.shelf_device.clone());
        set_window_geometry(
            self.window_screen.clone(),
            self.window_x,
            self.window_y,
            self.window_width,
            self.window_height,
            self.window_maximized,
        );
        crate::bridge::native::ffi::set_hide_from_screen_capture(self.hide_from_screen_capture);
        set_ring_sound(self.ring_sound.clone());
        set_clear_photo_thumbnails_on_disconnect(self.clear_photo_thumbnails_on_disconnect);
        set_iphone_photos_as_jpeg(self.iphone_photos_as_jpeg);
    }
}
