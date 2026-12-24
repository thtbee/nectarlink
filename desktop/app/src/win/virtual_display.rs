// SPDX-License-Identifier: GPL-3.0-or-later
//! A virtual monitor for Second screen's Extend mode, through MikeTheTech's
//! Virtual Display Driver (MttVDD, MIT). The driver is never installed here:
//! the page guides the user to its signed installer, and this module only
//! talks to a driver that is already installed.
//!
//! The driver's control pipe takes one UTF-16 command per connection:
//! `PING` answers `PONG`, and `SETDISPLAYCOUNT <n>` rewrites the count in
//! `vdd_settings.xml` and reinitializes the adapter. The file is the user's,
//! so only `<count>` and `<resolutions>` are touched, never `<gpu>`,
//! `<options>` or comments.
//!
//! The installed driver may not change its monitor count live (its reload
//! doesn't re-read the settings), so every step is verified against the
//! screen list and a visible error is returned instead of pretending.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::{
            DIGCF_ALLCLASSES, SP_DEVINFO_DATA, SPDRP_HARDWAREID, SetupDiDestroyDeviceInfoList,
            SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW,
        },
        Foundation::{
            CloseHandle, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_PIPE_BUSY,
            ERROR_PIPE_NOT_CONNECTED,
        },
        Graphics::Gdi::{
            CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_PELSHEIGHT,
            DM_PELSWIDTH, DM_POSITION,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
            OPEN_EXISTING, ReadFile, WriteFile,
        },
        System::Pipes::WaitNamedPipeW,
        System::Registry::HKEY_LOCAL_MACHINE,
    },
    core::{HSTRING, PCWSTR},
};

/// The hardware ID MttVDD's INF declares for its virtual adapter.
const DRIVER_ID: &str = r"root\mttvdd";
const PIPE: &str = r"\\.\pipe\MTTVirtualDisplayPipe";
const SETTINGS_DIR_KEY: &str = r"SOFTWARE\MikeTheTech\VirtualDisplayDriver";
const SETTINGS_DIR_VALUE: &str = "VDDPATH";
const DEFAULT_SETTINGS_DIR: &str = r"C:\VirtualDisplayDriver";
const MARKER: &str = "virtual-display.json";

/// What the Second screen page shows for Extend mode.
pub fn status() -> &'static str {
    if driver_present() { "available" } else { "driver_missing" }
}

/// Whether MttVDD is installed, even when its monitor is currently disabled.
///
/// The setup enumerates every device (not just present ones) and looks for the
/// adapter's hardware ID, so a disabled monitor doesn't look like a missing
/// driver.
pub fn driver_present() -> bool {
    // SAFETY: SetupAPI over a device list this function creates and destroys;
    // each buffer is sized by the call that fills it.
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES) else {
            return false;
        };
        let mut found = false;
        let mut index = 0;
        loop {
            let mut data =
                SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, index, &mut data).is_err() {
                break;
            }
            index += 1;
            let mut buffer = [0u8; 2048];
            let mut needed = 0u32;
            if SetupDiGetDeviceRegistryPropertyW(
                set,
                &data,
                SPDRP_HARDWAREID,
                None,
                Some(&mut buffer),
                Some(&mut needed),
            )
            .is_err()
            {
                continue;
            }
            let ids = multi_strings(&buffer[..(needed as usize).min(buffer.len())]);
            if ids.iter().any(|id| id.eq_ignore_ascii_case(DRIVER_ID)) {
                found = true;
                break;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        found
    }
}

/// Reads a REG_MULTI_SZ value (UTF-16, each string nul-terminated) as text.
fn multi_strings(raw: &[u8]) -> Vec<String> {
    let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    units.split(|&u| u == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

/// The phone's last known view size and refresh, learned from
/// `MirrorPcReady`; 1080×2400 at 60 Hz until the first session says more.
static PHONE: Mutex<Option<(u32, u32, u32)>> = Mutex::new(None);
/// A display this run created and hasn't removed yet.
static OWNED: Mutex<bool> = Mutex::new(false);
/// Remove the display when this session ends (the per-device option).
static REMOVE_ON_EXIT: Mutex<bool> = Mutex::new(true);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Remembers the phone's view so the next virtual monitor has its shape.
pub fn remember_phone(width: Option<u32>, height: Option<u32>, refresh: Option<u32>) {
    let (Some(w), Some(h)) = (width, height) else { return };
    if w == 0 || h == 0 {
        return;
    }
    let refresh = refresh.unwrap_or(60).clamp(24, 240);
    *lock(&PHONE) = Some((w, h, refresh));
}

fn phone_size() -> (u32, u32, u32) {
    lock(&PHONE).unwrap_or((1080, 2400, 60))
}

/// The phone's longer side, for `Fit phone` capture sizing.
pub fn phone_long_edge() -> u32 {
    let (w, h, _) = phone_size();
    w.max(h)
}

/// The virtual monitor's size: the phone's aspect at the requested
/// orientation, rounded to multiples of 8 and capped at 3840 on the long edge.
fn virtual_size(phone_w: u32, phone_h: u32, orientation: &str) -> (u32, u32) {
    let (mut w, mut h) = (phone_w.max(1), phone_h.max(1));
    let portrait = h >= w;
    match orientation {
        "portrait" if !portrait => std::mem::swap(&mut w, &mut h),
        "landscape" if portrait => std::mem::swap(&mut w, &mut h),
        _ => {}
    }
    let long = w.max(h);
    if long > 3840 {
        let scale = 3840.0 / f64::from(long);
        w = (f64::from(w) * scale).round() as u32;
        h = (f64::from(h) * scale).round() as u32;
    }
    (round8(w.max(320)), round8(h.max(320)))
}

fn round8(value: u32) -> u32 {
    ((value + 4) / 8).max(1) * 8
}

/// The refresh to ask for: the requested rate when the settings file lists
/// it as a global rate, otherwise 60 Hz (or the closest listed rate).
fn supported_refresh(xml: &str, requested: u32) -> u32 {
    let listed: Vec<u32> =
        xml_values(xml, "g_refresh_rate").into_iter().filter_map(|v| v.parse().ok()).collect();
    if listed.is_empty() {
        return match requested {
            0..=44 => 30,
            45..=74 => 60,
            75..=104 => 90,
            _ => 120,
        };
    }
    if listed.contains(&requested) {
        return requested;
    }
    listed.into_iter().filter(|r| *r <= requested).max().unwrap_or(60)
}

fn xml_values(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut values = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        values.push(after[..end].trim().to_owned());
        rest = &after[end + close.len()..];
    }
    values
}

fn set_xml_count(xml: &str, count: u32) -> String {
    replace_between(xml, "<count>", "</count>", &count.to_string())
}

fn replace_between(xml: &str, open: &str, close: &str, value: &str) -> String {
    let Some(start) = xml.find(open) else {
        return xml.to_owned();
    };
    let after = &xml[start + open.len()..];
    let Some(end) = after.find(close) else {
        return xml.to_owned();
    };
    let mut out = String::with_capacity(xml.len() + value.len());
    out.push_str(&xml[..start + open.len()]);
    out.push_str(value);
    out.push_str(&after[end..]);
    out
}

/// Adds (or replaces) one resolution in `<resolutions>` and leaves every other
/// entry, and the rest of the file, as it was.
fn set_xml_resolution(xml: &str, width: u32, height: u32, refresh: u32) -> String {
    let entry = format!(
        "\n        <resolution>\n            <width>{width}</width>\n            <height>{height}</height>\n            <refresh_rate>{refresh}</refresh_rate>\n        </resolution>"
    );
    let Some(open) = xml.find("<resolutions>") else {
        let block = format!("<resolutions>{entry}\n    </resolutions>");
        return if let Some(end) = xml.find("</vdd_settings>") {
            format!("{}{block}\n{}", &xml[..end], &xml[end..])
        } else {
            format!("{xml}\n{block}\n")
        };
    };
    let body_start = open + "<resolutions>".len();
    let Some(close_rel) = xml[body_start..].find("</resolutions>") else {
        return xml.to_owned();
    };
    let body = &xml[body_start..body_start + close_rel];
    let kept = remove_resolution(body, width, height);
    let mut out = String::with_capacity(xml.len() + entry.len());
    out.push_str(&xml[..body_start]);
    out.push_str(&entry);
    out.push_str(&kept);
    out.push_str(&xml[body_start + close_rel..]);
    out
}

/// The `<resolution>` blocks except the one for `width`×`height`.
fn remove_resolution(body: &str, width: u32, height: u32) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("<resolution>") {
        let Some(end_rel) = rest[start..].find("</resolution>") else { break };
        let end = start + end_rel + "</resolution>".len();
        let block = &rest[start..end];
        let bw: Option<u32> = xml_values(block, "width").first().and_then(|v| v.parse().ok());
        let bh: Option<u32> = xml_values(block, "height").first().and_then(|v| v.parse().ok());
        out.push_str(&rest[..start]);
        if bw != Some(width) || bh != Some(height) {
            out.push_str(block);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn minimal_xml(width: u32, height: u32, refresh: u32) -> String {
    format!(
        "<?xml version='1.0' encoding='utf-8'?>\n<vdd_settings>\n    <monitors>\n        <count>1</count>\n    </monitors>\n    <gpu>\n        <friendlyname>default</friendlyname>\n    </gpu>\n    <global>\n        <g_refresh_rate>60</g_refresh_rate>\n        <g_refresh_rate>120</g_refresh_rate>\n    </global>\n    <resolutions>\n        <resolution>\n            <width>{width}</width>\n            <height>{height}</height>\n            <refresh_rate>{refresh}</refresh_rate>\n        </resolution>\n    </resolutions>\n</vdd_settings>\n"
    )
}

/// The settings file's path, from the driver's registry value or its default.
pub fn settings_path() -> PathBuf {
    let dir = super::reg_string(HKEY_LOCAL_MACHINE, SETTINGS_DIR_KEY, SETTINGS_DIR_VALUE)
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SETTINGS_DIR.to_owned());
    let path = PathBuf::from(dir);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
        path
    } else {
        path.join("vdd_settings.xml")
    }
}

fn marker_path() -> Option<PathBuf> {
    crate::core_host::try_data_dir().map(|dir| dir.join(MARKER))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Marker {
    /// What the file held before this run touched it, to roll back a failed
    /// creation.
    previous_count: u32,
    previous_resolutions: Option<String>,
}

fn read_marker() -> Option<Marker> {
    let path = marker_path()?;
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write_marker(marker: &Marker) {
    let Some(path) = marker_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string(marker) {
        let _ = std::fs::write(path, json);
    }
}

fn clear_marker() {
    if let Some(path) = marker_path() {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether this run created a virtual monitor that is still there.
pub fn is_active() -> bool {
    *lock(&OWNED) || read_marker().is_some()
}

fn write_settings(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("xml.nectarlink-tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}

fn resolutions_body(xml: &str) -> Option<String> {
    let start = xml.find("<resolutions>")? + "<resolutions>".len();
    let end = start + xml[start..].find("</resolutions>")?;
    Some(xml[start..end].to_owned())
}

fn count_value(xml: &str) -> u32 {
    xml_values(xml, "count").first().and_then(|v| v.parse().ok()).unwrap_or(1)
}

/// The command pipe: one command per connection, then close.
fn pipe_command(command: &str, read_reply: bool) -> Result<Vec<u8>, &'static str> {
    let name = HSTRING::from(PIPE);
    let deadline = Instant::now() + Duration::from_secs(4);
    let handle = loop {
        // SAFETY: `name` is a live nul-terminated path for the call.
        match unsafe {
            CreateFileW(
                &name,
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        } {
            Ok(handle) => break handle,
            Err(e) => {
                let code = win32_code(&e);
                if code == ERROR_PIPE_BUSY.0 {
                    // SAFETY: the same live path, waiting for a free instance.
                    let _ = unsafe { WaitNamedPipeW(&name, 1000) };
                    if Instant::now() >= deadline {
                        return Err("pipe_busy");
                    }
                    continue;
                }
                if code == ERROR_PIPE_NOT_CONNECTED.0
                    || ERROR_BROKEN_PIPE.0 == code
                    || ERROR_FILE_NOT_FOUND.0 == code
                    || ERROR_PATH_NOT_FOUND.0 == code
                {
                    // The driver closes the pipe after each command and makes a
                    // new one right away: give that tiny gap time to close.
                    if Instant::now() >= deadline {
                        return Err(if code == ERROR_FILE_NOT_FOUND.0 || code == ERROR_PATH_NOT_FOUND.0 {
                            "pipe_missing"
                        } else {
                            "pipe_not_ready"
                        });
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                return Err("pipe_missing");
            }
        }
    };

    let wide: Vec<u8> = command.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut written = 0u32;
    // SAFETY: `handle` is a connected pipe; `wide` is a live buffer.
    let write = unsafe { WriteFile(handle, Some(&wide), Some(&mut written), None) };
    let result = if write.is_err() {
        Err("pipe_write_failed")
    } else if read_reply {
        // The driver may send log lines through the same pipe when logging is
        // on; read until it closes so a `PONG` after them isn't missed.
        let mut reply = Vec::new();
        let mut read = 0u32;
        loop {
            let mut chunk = [0u8; 512];
            // SAFETY: `chunk` is a live buffer on this connected pipe.
            match unsafe { ReadFile(handle, Some(&mut chunk), Some(&mut read), None) } {
                Ok(()) if read > 0 => {
                    reply.extend_from_slice(&chunk[..read as usize]);
                    if reply.len() > 8192 {
                        break;
                    }
                }
                Ok(()) => break,
                Err(_) => break,
            }
        }
        if reply.is_empty() { Err("pipe_no_reply") } else { Ok(reply) }
    } else {
        Ok(Vec::new())
    };
    // SAFETY: `handle` came from CreateFileW above and isn't used again.
    let _ = unsafe { CloseHandle(handle) };
    result
}

fn win32_code(error: &windows::core::Error) -> u32 {
    (error.code().0 as u32) & 0xFFFF
}

/// Confirms the driver is listening before touching settings.
fn ping() -> Result<(), &'static str> {
    let reply = pipe_command("PING", true)?;
    if reply.windows(4).any(|w| w == b"PONG") { Ok(()) } else { Err("pipe_not_ready") }
}

/// Creates (or reuses) the virtual monitor and returns the display id to
/// capture. `orientation` is the per-device Second screen choice. The driver
/// is never asked to reload: a detached virtual monitor is reattached with
/// Windows' own Extend topology/path, and the edited settings are restored
/// when anything fails.
pub fn ensure(orientation: &str, fps: u32, remove_on_exit: bool) -> Result<u32, &'static str> {
    if status() != "available" {
        return Err("driver_missing");
    }
    let (phone_w, phone_h, _) = phone_size();
    let (width, height) = virtual_size(phone_w, phone_h, orientation);

    let path = settings_path();
    let original = std::fs::read_to_string(&path).unwrap_or_else(|_| String::new());
    let previous_count = count_value(&original);
    let previous_resolutions = resolutions_body(&original);
    let refresh = supported_refresh(&original, fps);
    let base =
        if original.trim().is_empty() { minimal_xml(width, height, refresh) } else { original.clone() };
    let edited = set_xml_resolution(&set_xml_count(&base, 1), width, height, refresh);

    let marker = Marker { previous_count, previous_resolutions };
    write_marker(&marker);
    if let Err(e) = write_settings(&path, &edited) {
        tracing::warn!(error = %e, "virtual display: can't write the driver settings");
        clear_marker();
        return Err("settings_unwritable");
    }

    let rollback = |reason: &'static str| {
        if original.trim().is_empty() {
            let _ = std::fs::remove_file(&path);
        } else {
            let _ = write_settings(&path, &original);
        }
        clear_marker();
        reason
    };

    if let Err(e) = ping() {
        tracing::warn!(code = e, "virtual display: the driver pipe isn't answering");
        return Err(rollback("pipe_not_ready"));
    }

    if let Err(e) = super::displays::reattach_virtual_display() {
        tracing::warn!(code = e, "virtual display: can't attach the virtual monitor");
        return Err(rollback(e));
    }

    let displays = super::displays::list();
    // A virtual monitor that offers the mode is ready even if Windows is
    // still using another size; `set_mode` below applies the asked one.
    let monitor = displays
        .iter()
        .find(|d| !d.primary && d.virtual_display && d.has_mode(width, height, refresh))
        .or_else(|| displays.iter().find(|d| !d.primary && d.virtual_display))
        .copied();
    let Some(mut monitor) = monitor else {
        tracing::warn!(width, height, "virtual display: the monitor didn't appear");
        return Err(rollback("monitor_not_found"));
    };

    if (monitor.width(), monitor.height()) != (width, height)
        && monitor.has_mode(width, height, refresh)
        && monitor.set_mode(width, height, refresh)
    {
        let mode_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < mode_deadline {
            if let Some(resized) = super::displays::by_id(monitor.id)
                && (resized.width(), resized.height()) == (width, height)
            {
                monitor = resized;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    *lock(&OWNED) = true;
    *lock(&REMOVE_ON_EXIT) = remove_on_exit;
    tracing::info!(
        id = monitor.id,
        width = monitor.width(),
        height = monitor.height(),
        asked_width = width,
        asked_height = height,
        refresh,
        "virtual display: monitor ready"
    );
    Ok(monitor.id)
}

/// Detaches the MttVDD monitor from the desktop so it disappears without
/// reloading the driver. `SETDISPLAYCOUNT 0` makes the driver reinitialize the
/// adapter (which freezes the desktop for a while) and the driver treats count
/// 0 as invalid, so the monitor comes back.
fn detach_virtual_displays() {
    for d in super::displays::list().into_iter().filter(|d| d.virtual_display) {
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        mode.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT;
        mode.dmPelsWidth = 0;
        mode.dmPelsHeight = 0;
        // `dmPosition` lives in this union variant of `DEVMODEW`.
        mode.Anonymous1.Anonymous2.dmPosition.x = 0;
        mode.Anonymous1.Anonymous2.dmPosition.y = 0;
        // SAFETY: `mode` is a live DEVMODEW; the device name is NUL-terminated.
        let code = unsafe {
            ChangeDisplaySettingsExW(PCWSTR(d.device.as_ptr()), Some(&mode), None, CDS_UPDATEREGISTRY, None)
        };
        if code != DISP_CHANGE_SUCCESSFUL {
            tracing::warn!(code = ?code, "virtual display: Windows refused to detach the monitor");
        }
    }
}

/// Removes the virtual monitor and its marker. Used by the page's button and
/// by the clean paths.
pub fn remove() -> Result<(), &'static str> {
    if status() != "available" {
        return Err("driver_missing");
    }
    detach_virtual_displays();
    let path = settings_path();
    if let Ok(xml) = std::fs::read_to_string(&path) {
        let _ = write_settings(&path, &set_xml_count(&xml, 0));
    }
    clear_marker();
    *lock(&OWNED) = false;
    Ok(())
}

/// Called when a Second screen session stops. Removes the monitor only when
/// the user left "Remove virtual display when done" on; otherwise the monitor
/// stays and the marker is cleared so the next start treats it as theirs.
pub fn session_ended() {
    let owned = *lock(&OWNED) || read_marker().is_some();
    if !owned {
        return;
    }
    let remove_on_exit = *lock(&REMOVE_ON_EXIT);
    if remove_on_exit {
        if let Err(e) = remove() {
            tracing::warn!(code = e, "virtual display: can't remove the monitor");
        }
    } else {
        clear_marker();
        *lock(&OWNED) = false;
    }
}

/// A marker left by a crash: remove its monitor before the next session so an
/// orphan can't pile up on the user's desktop.
pub fn cleanup_orphan() {
    if read_marker().is_some() {
        tracing::info!("virtual display: removing a monitor left by the last run");
        if let Err(e) = remove() {
            tracing::warn!(code = e, "virtual display: can't clean up the old monitor");
        }
    }
}

/// On a clean quit, remove a monitor this run still owns. A monitor the user
/// chose to keep has already had its marker cleared by `session_ended`.
pub fn shutdown() {
    if read_marker().is_some()
        && let Err(e) = remove()
    {
        tracing::warn!(code = e, "virtual display: can't remove the monitor at exit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_and_landscape_follow_the_phone() {
        assert_eq!(virtual_size(1080, 2400, "auto"), (1080, 2400));
        assert_eq!(virtual_size(1080, 2400, "portrait"), (1080, 2400));
        assert_eq!(virtual_size(1080, 2400, "landscape"), (2400, 1080));
        assert_eq!(virtual_size(2400, 1080, "portrait"), (1080, 2400));
        let (w, h) = virtual_size(1440, 3200, "portrait");
        assert!(w <= 3840 && h <= 3840);
        assert_eq!(w % 8, 0);
        assert_eq!(h % 8, 0);
    }

    #[test]
    fn one_resolution_is_added_without_losing_the_others() {
        let xml = "<?xml version='1.0'?>\n<vdd_settings>\n  <gpu><friendlyname>RTX</friendlyname></gpu>\n  <resolutions>\n    <resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution>\n    <resolution><width>1080</width><height>2400</height><refresh_rate>30</refresh_rate></resolution>\n  </resolutions>\n  <options><hdr>true</hdr></options>\n</vdd_settings>";
        let out = set_xml_resolution(xml, 1080, 2400, 120);
        assert!(out.contains("<friendlyname>RTX</friendlyname>"));
        assert!(out.contains("<options><hdr>true</hdr></options>"));
        assert!(out.contains("<refresh_rate>120</refresh_rate>"));
        assert!(out.contains("<width>1920</width>"));
        // The old 1080×2400 entry was replaced, not duplicated.
        assert_eq!(out.matches("<width>1080</width>").count(), 1);
    }

    #[test]
    fn count_only_changes_its_own_node() {
        let xml = "<vdd_settings><monitors><count>3</count></monitors><resolutions/></vdd_settings>";
        let out = set_xml_count(xml, 1);
        assert!(out.contains("<count>1</count>"));
        assert!(out.contains("<monitors>"));
        assert!(out.contains("<resolutions/>"));
    }

    #[test]
    fn a_missing_resolutions_block_is_added_before_the_end() {
        let xml = "<vdd_settings><monitors><count>1</count></monitors></vdd_settings>";
        let out = set_xml_resolution(xml, 1080, 2400, 60);
        assert!(out.contains("<resolutions>"));
        assert!(out.contains("<width>1080</width>"));
        assert!(out.ends_with("</vdd_settings>"));
    }

    #[test]
    fn refresh_is_what_the_settings_file_lists() {
        let xml = "<global><g_refresh_rate>60</g_refresh_rate><g_refresh_rate>90</g_refresh_rate></global>";
        assert_eq!(supported_refresh(xml, 120), 90);
        assert_eq!(supported_refresh(xml, 90), 90);
        assert_eq!(supported_refresh(xml, 60), 60);
        assert_eq!(supported_refresh(xml, 30), 60);
        assert_eq!(supported_refresh("<global/>", 120), 120);
    }

    #[test]
    fn hardware_ids_are_read_from_a_multi_string() {
        let mut raw = Vec::new();
        for id in [r"Root\MttVDD", r"Root\Other"] {
            raw.extend(id.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        raw.extend([0, 0]);
        let ids = multi_strings(&raw);
        assert_eq!(ids, [r"Root\MttVDD", r"Root\Other"]);
        assert!(ids.iter().any(|id| id.eq_ignore_ascii_case(DRIVER_ID)));
    }

    #[test]
    fn looking_for_the_driver_on_this_pc_works() {
        let status = status();
        assert!(status == "available" || status == "driver_missing");
        let _ = settings_path();
    }
}
