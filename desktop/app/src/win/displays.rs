// SPDX-License-Identifier: GPL-3.0-or-later
//! The PC's screens, for a phone viewing it to pick one (#442): their places
//! on the desktop, the main one first, then left to right and top to bottom.
//! A screen's id is its place in that order, so it stays the same while the
//! screens do.

use std::time::{Duration, Instant};

use windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, QDC_ALL_PATHS, QueryDisplayConfig,
            SDC_ALLOW_CHANGES, SDC_APPLY, SDC_SAVE_TO_DATABASE, SDC_TOPOLOGY_EXTEND,
            SDC_USE_SUPPLIED_DISPLAY_CONFIG, SetDisplayConfig,
        },
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{
            CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
            DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT,
            DM_PELSWIDTH, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayDevicesW, EnumDisplayMonitors,
            EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
        },
        UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
    core::{BOOL, PCWSTR},
};

/// One screen: where it is on the desktop, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub id: u32,
    pub rect: RECT,
    pub primary: bool,
    /// The adapter's Windows device name (`\\.\DISPLAY1`), for mode changes.
    pub device: [u16; 32],
    /// True for MttVDD's virtual screen, so Extend can find it by name even
    /// when Windows gave it a size other than the one asked for.
    pub virtual_display: bool,
}

impl Display {
    pub fn width(&self) -> u32 {
        (self.rect.right - self.rect.left).max(1) as u32
    }

    pub fn height(&self) -> u32 {
        (self.rect.bottom - self.rect.top).max(1) as u32
    }

    /// The first display mode of this screen matching `width`×`height` at
    /// `refresh` Hz (`0` accepts any refresh rate).
    fn find_mode(&self, width: u32, height: u32, refresh: u32) -> Option<DEVMODEW> {
        for index in 0..4096 {
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            // SAFETY: `mode` is a live DEVMODEW; the device name is NUL-terminated.
            let found = unsafe {
                EnumDisplaySettingsW(
                    PCWSTR(self.device.as_ptr()),
                    ENUM_DISPLAY_SETTINGS_MODE(index),
                    &mut mode,
                )
            };
            if !found.as_bool() {
                return None;
            }
            if mode.dmPelsWidth == width
                && mode.dmPelsHeight == height
                && (refresh == 0 || mode.dmDisplayFrequency == refresh)
            {
                return Some(mode);
            }
        }
        None
    }

    /// Whether this screen offers `width`×`height` at `refresh` Hz.
    pub fn has_mode(&self, width: u32, height: u32, refresh: u32) -> bool {
        self.find_mode(width, height, refresh).is_some()
    }

    /// Switches this screen to `width`×`height` at `refresh` Hz, keeping the
    /// choice. Returns whether Windows accepted it.
    pub fn set_mode(&self, width: u32, height: u32, refresh: u32) -> bool {
        let Some(mut mode) = self.find_mode(width, height, refresh) else {
            return false;
        };
        mode.dmPelsWidth = width;
        mode.dmPelsHeight = height;
        mode.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT;
        if refresh != 0 {
            mode.dmDisplayFrequency = refresh;
            mode.dmFields |= DM_DISPLAYFREQUENCY;
        }
        // SAFETY: `mode` outlives the call; `device` is NUL-terminated.
        unsafe {
            ChangeDisplaySettingsExW(
                PCWSTR(self.device.as_ptr()),
                Some(&mode),
                None,
                CDS_UPDATEREGISTRY,
                None,
            ) == DISP_CHANGE_SUCCESSFUL
        }
    }
}

/// The PC's screens, in id order.
pub fn list() -> Vec<Display> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<(RECT, bool, bool, [u16; 32])>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `monitor` comes from Windows for this call; `info` is sized for it.
        if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut MONITORINFO) }.as_bool() {
            let mut adapter =
                DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            // SAFETY: the monitor's device name is NUL-terminated inside `info`.
            let named =
                unsafe { EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut adapter, 0) }.as_bool();
            // Windows calls MttVDD's monitor "Generic PnP Monitor"; its
            // hardware ID (`MONITOR\MTT1337\...`) is what names the driver.
            let virtual_display = named
                && (is_virtual(&wide_string(&adapter.DeviceString))
                    || is_virtual(&wide_string(&adapter.DeviceID)));
            found.push((
                info.monitorInfo.rcMonitor,
                info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                virtual_display,
                info.szDevice,
            ));
        }
        true.into()
    }
    let mut found: Vec<(RECT, bool, bool, [u16; 32])> = Vec::new();
    // SAFETY: the callback only writes to `found`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut found as *mut _ as isize)) };
    order(found)
}

fn wide_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn is_virtual(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("vdd") || name.contains("virtual display") || name.contains("mtt1337")
}

/// Main screen first, then by place: left to right, then top to bottom.
fn order(mut found: Vec<(RECT, bool, bool, [u16; 32])>) -> Vec<Display> {
    found.sort_by_key(|(rect, primary, _, _)| (!primary, rect.left, rect.top));
    found
        .into_iter()
        .enumerate()
        .map(|(i, (rect, primary, virtual_display, device))| Display {
            id: i as u32,
            rect,
            primary,
            device,
            virtual_display,
        })
        .collect()
}

/// The screen `id`, while it's there.
pub fn by_id(id: u32) -> Option<Display> {
    list().into_iter().find(|d| d.id == id)
}

/// Whether Windows is already extending the desktop across more than one
/// screen, rather than duplicating one picture on every screen.
pub fn is_extended() -> bool {
    let displays = list();
    displays.iter().any(|d| displays.iter().any(|p| p.primary && p.rect != d.rect))
}

/// How long Windows gets to bring a detached virtual monitor back after the
/// topology/path request.
const REATTACH_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the plain Extend topology gets before enabling the virtual path.
const TOPOLOGY_SETTLE: Duration = Duration::from_millis(800);

const DISPLAYCONFIG_PATH_ACTIVE: u32 = 0x1;
const DISPLAYCONFIG_PATH_MODE_IDX_INVALID: u32 = 0xffff_ffff;

/// The virtual adapter's GDI device name and whether Windows has it attached
/// to the desktop. MttVDD keeps its adapter present even while detached.
fn virtual_adapter() -> Option<([u16; 32], bool)> {
    for index in 0..64 {
        let mut adapter = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        // SAFETY: the buffer is sized by `cb`; the list ends at the first failure.
        let found = unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut adapter, 0) }.as_bool();
        if !found {
            break;
        }
        let name = wide_string(&adapter.DeviceString);
        let id = wide_string(&adapter.DeviceID);
        if !is_virtual(&name) && !is_virtual(&id) {
            continue;
        }
        let attached = adapter.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP);
        return Some((adapter.DeviceName, attached));
    }
    None
}

/// Whether the virtual monitor is active on the extended desktop right now.
fn virtual_display_active() -> bool {
    virtual_adapter().is_some_and(|(_, attached)| attached)
        && list().iter().any(|d| d.virtual_display && !d.primary)
}

/// Polls until the virtual monitor is active, without asking Windows again.
fn wait_virtual_active(timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if virtual_display_active() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Enables the display-config path whose source is the virtual adapter, so
/// Windows attaches its target monitor to the desktop.
fn enable_virtual_path(adapter_name: &[u16; 32]) -> Result<(), &'static str> {
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    // SAFETY: null buffers ask Windows for the two array sizes.
    let _ = unsafe {
        QueryDisplayConfig(
            QDC_ALL_PATHS,
            &mut path_count,
            std::ptr::null_mut(),
            &mut mode_count,
            std::ptr::null_mut(),
            None,
        )
    };
    if path_count == 0 {
        return Err("monitor_not_found");
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    // SAFETY: both buffers hold at least the counts Windows just reported.
    let status = unsafe {
        QueryDisplayConfig(
            QDC_ALL_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    };
    if status.0 != 0 {
        tracing::warn!(code = status.0, "display: can't query the display paths");
        return Err("monitor_not_found");
    }
    paths.truncate(path_count as usize);
    let wanted = wide_string(adapter_name);
    let mut found = false;
    for path in &mut paths {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        source.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
        source.header.adapterId = path.sourceInfo.adapterId;
        source.header.id = path.sourceInfo.id;
        // SAFETY: the header describes this valid source-name query.
        if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0 {
            continue;
        }
        if !wide_string(&source.viewGdiDeviceName).eq_ignore_ascii_case(&wanted) {
            continue;
        }
        // Activate the path and let Windows pick a mode for it.
        path.flags |= DISPLAYCONFIG_PATH_ACTIVE;
        path.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        path.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        found = true;
    }
    if !found {
        return Err("monitor_not_found");
    }
    let flags = SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE;
    // SAFETY: `paths` is a live path array; Windows may adjust it to a valid set.
    let result = unsafe { SetDisplayConfig(Some(&paths), None, flags) };
    if result != 0 {
        tracing::warn!(code = result, "display: Windows refused the virtual monitor path");
        return Err("monitor_not_found");
    }
    Ok(())
}

/// Reattaches a detached virtual monitor: first the plain Extend topology
/// (the Win+P choice), then the virtual target's own path if that wasn't
/// enough. Never asks the driver to reload; waits at most three seconds for
/// the monitor to become active.
pub fn reattach_virtual_display() -> Result<(), &'static str> {
    let Some((adapter_name, attached)) = virtual_adapter() else {
        return Err("monitor_not_found");
    };
    if attached {
        return Ok(());
    }
    // SAFETY: no supplied paths or modes: Windows builds Extend from the
    // active displays, like the Win+P Extend shortcut.
    let topology = unsafe { SetDisplayConfig(None, None, SDC_TOPOLOGY_EXTEND | SDC_APPLY) };
    if topology != 0 {
        tracing::warn!(
            code = topology,
            "display: Windows refused the Extend topology for the virtual monitor"
        );
    } else if wait_virtual_active(TOPOLOGY_SETTLE) {
        return Ok(());
    }
    enable_virtual_path(&adapter_name)?;
    if wait_virtual_active(REATTACH_TIMEOUT) {
        return Ok(());
    }
    tracing::warn!("display: the virtual monitor didn't become active after reattaching");
    Err("monitor_not_found")
}

/// Switches Windows to Extend these displays (the Win+P “Extend” choice), so
/// a newly created virtual monitor sits beside the main screen instead of
/// being duplicated on it. Does nothing when the desktop is already extended.
pub fn switch_to_extend() -> bool {
    if is_extended() {
        return true;
    }
    // SAFETY: no path/mode arrays are supplied; SDC_TOPOLOGY_EXTEND lets
    // Windows build the extended layout from the active displays itself.
    let result = unsafe { SetDisplayConfig(None, None, SDC_TOPOLOGY_EXTEND | SDC_APPLY) };
    if result != 0 {
        tracing::warn!(code = result, "display: Windows refused the Extend topology");
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }

    #[test]
    fn the_main_screen_comes_first_then_left_to_right() {
        let found = vec![
            (rect(1920, 0, 1920, 1080), false, true, [0; 32]),
            (rect(-1280, 0, 1280, 1024), false, false, [0; 32]),
            (rect(0, 0, 1920, 1080), true, false, [0; 32]),
        ];
        let displays = order(found);
        assert!(displays[0].primary);
        assert_eq!(displays[1].rect.left, -1280);
        assert_eq!(displays[2].rect.left, 1920);
        assert_eq!(displays.iter().map(|d| d.id).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!((displays[1].width(), displays[1].height()), (1280, 1024));
    }

    #[test]
    fn recognises_the_virtual_driver_by_name() {
        assert!(is_virtual("Generic Monitor (VDD by MTT)"));
        assert!(is_virtual("Virtual Display Driver"));
        assert!(is_virtual(r"MONITOR\MTT1337\{4d36e96e-e325-11ce-bfc1-08002be10318}\0000"));
        assert!(!is_virtual("Generic PnP Monitor"));
        assert!(!is_virtual("Integrated Monitor"));
        assert!(!is_virtual("Meta Virtual Monitor"));
    }

    #[test]
    fn this_pc_has_a_main_screen() {
        let displays = list();
        // A CI runner may have none; a PC with screens has exactly one main one.
        if !displays.is_empty() {
            assert_eq!(displays.iter().filter(|d| d.primary).count(), 1);
            assert_eq!(displays[0].id, 0);
        }
    }
}
