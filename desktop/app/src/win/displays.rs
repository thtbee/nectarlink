// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's screens, for a phone viewing it to pick one (#442): their places
//! on the desktop, the main one first, then left to right and top to bottom.
//! A screen's opaque ID stays with the Windows monitor while it is connected.

#![allow(unsafe_code)]

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use nectarlink_core::MirrorDisplay;
use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::{
            CM_Get_Device_IDW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
        },
        Devices::Display::{
            DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST, DISPLAYCONFIG_PATH_INFO,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
            GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
        },
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{
            CDS_TYPE, ChangeDisplaySettingsExW, DEVMODE_DISPLAY_ORIENTATION, DEVMODEW, DEVMODEW_0,
            DEVMODEW_0_1, DISP_CHANGE_SUCCESSFUL, DM_DISPLAYORIENTATION, DM_PELSHEIGHT, DM_PELSWIDTH,
            ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayMonitors, EnumDisplaySettingsW,
            GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
        },
        UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
    core::{BOOL, PCWSTR},
};

use crate::pointer_flow::{Bounds, KnownMonitors, Monitor};

/// One screen: where it is on the desktop, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub monitor: HMONITOR,
    pub rect: RECT,
    pub primary: bool,
}

impl Display {
    pub fn id(self) -> u32 {
        // Windows uses the low 32 bits of a handle for interoperability.
        self.monitor.0 as usize as u32
    }

    pub fn current_area(self) -> Option<RECT> {
        inspect(self.monitor).map(|display| display.rect)
    }

    pub fn width(&self) -> u32 {
        (self.rect.right - self.rect.left).max(1) as u32
    }

    pub fn height(&self) -> u32 {
        (self.rect.bottom - self.rect.top).max(1) as u32
    }
}

fn inspect(monitor: HMONITOR) -> Option<Display> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: Windows validates the handle, and info is sized for GetMonitorInfoW.
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some(Display {
        monitor,
        rect: info.rcMonitor,
        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

/// The PC's screens, in picker order.
pub fn list() -> Vec<Display> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<Display>) };
        found.extend(inspect(monitor));
        true.into()
    }
    let mut found: Vec<Display> = Vec::new();
    // SAFETY: the callback only writes to `found`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut found as *mut _ as isize)) };
    order(found)
}

/// Main screen first, then by place: left to right, then top to bottom.
fn order(mut found: Vec<Display>) -> Vec<Display> {
    found.sort_by_key(|display| (!display.primary, display.rect.left, display.rect.top));
    found
}

/// What a person knows a screen by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Label {
    /// The number Windows' display settings show for it.
    pub number: Option<u32>,
    /// The monitor's own name.
    pub name: Option<String>,
    /// Whether a driver made it, with no monitor behind it. `None` in any doubt:
    /// nothing is then picked for anyone, nor said about it.
    pub is_virtual: Option<bool>,
}

/// An active path from a graphics card to a monitor, in Windows' order, and
/// what Windows says of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Path {
    /// The GDI name of the screen it shows, such as `\\.\DISPLAY5`.
    device: String,
    name: String,
    /// How the monitor is connected (`DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`).
    technology: i32,
    /// The graphics adapter's device path.
    adapter: String,
    /// The monitor's device path, with the maker's code from its EDID.
    monitor: String,
    /// The device the monitor hangs on in Windows' device tree.
    parent: String,
}

impl Path {
    /// Whether nothing is behind this monitor but a driver.
    ///
    /// A driver should say so with `INDIRECT_VIRTUAL`, but Virtual Display Driver
    /// 26.12.3 says it's on HDMI, so games take it. What gives it away is where it
    /// hangs: a graphics adapter that's only software is on Windows' own root, not
    /// on PCI, nor on USB as DisplayLink's docks, whose monitors are real
    /// (`INDIRECT_WIRED`). Windows' basic display adapter is on the root too, and
    /// is what a real monitor shows without its graphics driver.
    ///
    /// Real only with real hardware all the way. Anything between the two is
    /// unknown: another maker's driver, a screen sent by Wi-Fi, a virtual machine.
    fn is_virtual(&self) -> Option<bool> {
        let bus = |path: &str| {
            let path = path.to_ascii_uppercase().replace('#', r"\");
            path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
        };
        let (adapter, parent, monitor) = (bus(&self.adapter), bus(&self.parent), bus(&self.monitor));
        if self.technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL.0
            // "MTT": the maker in that driver's EDID.
            || monitor.starts_with(r"DISPLAY\MTT")
        {
            return Some(true);
        }
        let wired = self.technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED.0;
        let by_air = self.technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST.0;
        let either = |start: &str| adapter.starts_with(start) || parent.starts_with(start);
        if either(r"ROOT\") {
            return (!wired && !by_air && !either(r"ROOT\BASIC")).then_some(true);
        }
        let hardware = |path: &str| [r"PCI\", r"USB\", r"ACPI\"].iter().any(|bus| path.starts_with(bus));
        (hardware(&adapter) && hardware(&parent) && !by_air).then_some(false)
    }
}

/// The device a monitor hangs on: `ROOT\DISPLAY\0000`, or a graphics card's.
fn parent_of(monitor: &str) -> Option<String> {
    let id: Vec<u16> = instance_id(monitor)?.encode_utf16().chain([0]).collect();
    let (mut device, mut parent, mut name) = (0, 0, [0u16; 256]);
    // SAFETY: a NUL-terminated ID, and out values that outlive the calls.
    unsafe {
        if CM_Locate_DevNodeW(&mut device, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
            || CM_Get_Parent(&mut parent, device, 0) != CR_SUCCESS
            || CM_Get_Device_IDW(parent, &mut name, 0) != CR_SUCCESS
        {
            return None;
        }
    }
    Some(text(&name))
}

/// `DISPLAY\MTT1337\1&2&UID256` from `\\?\DISPLAY#MTT1337#1&2&UID256#{…}`.
pub fn instance_id(path: &str) -> Option<String> {
    let (device, _interface) = path.strip_prefix(r"\\?\")?.rsplit_once('#')?;
    Some(device.replace('#', r"\"))
}

/// What Windows says of each active monitor, and what the app makes of it, for
/// a person to read: the trial of a virtual display driver prints it.
#[cfg(test)]
pub(crate) fn what_windows_says() -> Vec<String> {
    let paths = active_paths().unwrap_or_default();
    let said =
        |(i, path): (usize, &Path)| format!("number {} is_virtual {:?} {path:?}", i + 1, path.is_virtual());
    paths.iter().enumerate().map(said).collect()
}

/// A label for each of `displays`, in their order.
///
/// Settings numbers monitors by the order `QueryDisplayConfig` lists the active
/// paths in, not by the digits in `DISPLAYn`, which the driver hands out. Windows
/// documents neither. PowerToys, also Microsoft's, goes by the order too. The
/// name comes along in case it's ever wrong.
///
/// While the PC is locked Windows says none of it: then as it last did.
pub fn labels(displays: &[Display]) -> Vec<Label> {
    static KNOWN: Mutex<KnownLabels> = Mutex::new(KnownLabels(Vec::new()));
    let screens =
        displays.iter().map(|d| (device_name(d.monitor).unwrap_or_default(), d.rect)).collect::<Vec<_>>();
    let paths = active_paths();
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).label(screens, paths.as_deref())
}

/// Keeps what Windows says the screens are, for when it doesn't: a PC can be locked before
/// anyone asked for them. Not for a thread that others wait for.
pub fn remember_labels() {
    // The places go by the thread's pixels: as where they're asked for.
    super::browser::use_physical_pixels();
    labels(&list());
}

/// The screens as Windows last said what they are, each by its GDI name and its place.
struct KnownLabels(Vec<(String, RECT, Label)>);

impl KnownLabels {
    /// A label for each of `screens`: from `paths`, or while Windows doesn't answer, or
    /// names none of them, the one that a screen of that name had at that same place.
    fn label(&mut self, screens: Vec<(String, RECT)>, paths: Option<&[Path]>) -> Vec<Label> {
        let is_named = |path: &Path| screens.iter().any(|(d, _)| !d.is_empty() && *d == path.device);
        if let Some(paths) = paths.filter(|paths| paths.iter().any(is_named)) {
            let devices: Vec<String> = screens.iter().map(|(device, _)| device.clone()).collect();
            let labels = label_all(&devices, paths);
            self.0 = screens.into_iter().zip(&labels).map(|((d, at), l)| (d, at, l.clone())).collect();
            return labels;
        }
        let before = |(device, at): &(String, RECT)| {
            let same = |(d, r, _): &&(String, RECT, Label)| !device.is_empty() && d == device && r == at;
            self.0.iter().find(same).map(|(.., label)| label.clone())
        };
        let known: Vec<Option<Label>> = screens.iter().map(before).collect();
        // Numbers for all or for none, as in `label_all`.
        let all_known = known.iter().all(Option::is_some);
        let label = |label: Label| Label { number: label.number.filter(|_| all_known), ..label };
        known.into_iter().map(|known| known.map(label).unwrap_or_default()).collect()
    }
}

/// Whether Windows didn't say which monitor is which the last time [`monitors`]
/// asked, known from before or not.
static UNKNOWN: AtomicBool = AtomicBool::new(false);

pub fn monitors_unknown() -> bool {
    UNKNOWN.load(Ordering::Acquire)
}

/// A monitor that shows one of the PC's screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Behind {
    /// Its device path, which stays when it's unplugged and comes back.
    pub path: String,
    /// Its own name.
    pub name: Option<String>,
}

/// The monitors that show `display`: several when they mirror each other, none
/// while Windows doesn't say.
pub fn behind(display: Display) -> Vec<Behind> {
    let Some(device) = device_name(display.monitor) else { return Vec::new() };
    let paths = active_paths().unwrap_or_default();
    let shows = paths.into_iter().filter(|path| path.device == device);
    shows.map(|path| Behind { name: clean_name(&path.name), path: path.monitor }).collect()
}

/// The monitors for the devices around them (#1807), in [`list`]'s order: each
/// with its device path, which stays when it's unplugged and comes back. While
/// the PC is locked Windows doesn't say it: then as it last did.
pub fn monitors() -> Vec<Monitor> {
    static KNOWN: Mutex<KnownMonitors> = Mutex::new(KnownMonitors::new());
    let displays = list();
    let devices: Vec<String> = displays.iter().map(|d| device_name(d.monitor).unwrap_or_default()).collect();
    let paths = active_paths().unwrap_or_default();
    let labels = label_all(&devices, &paths);
    let mut now = Vec::with_capacity(displays.len());
    for (at, ((display, device), label)) in displays.into_iter().zip(devices).zip(labels).enumerate() {
        let path = paths.iter().find(|path| !device.is_empty() && path.device == device);
        let r = display.rect;
        let monitor = Monitor {
            id: path.map(|path| path.monitor.clone()).unwrap_or_default(),
            name: label.name.unwrap_or_default(),
            // All have Windows' number, or none has.
            number: label.number.unwrap_or(at as u32 + 1),
            bounds: Bounds { left: r.left, top: r.top, right: r.right, bottom: r.bottom },
            dpi: super::pointer_hooks::dpi_of(display.monitor),
            main: display.primary,
            left_out: false,
        };
        now.push((device, monitor));
    }
    let (monitors, all_said) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).complete(now);
    UNKNOWN.store(!all_said, Ordering::Release);
    monitors
}

/// Numbers for all of `devices` or for none: half of them counted another way
/// could give two screens the same one.
fn label_all(devices: &[String], paths: &[Path]) -> Vec<Label> {
    let at = |device: &String| paths.iter().position(|path| !device.is_empty() && path.device == *device);
    let all_known = devices.iter().all(|device| at(device).is_some());
    devices
        .iter()
        .map(|device| {
            let Some(index) = at(device) else { return Label::default() };
            // The same picture on two monitors: only virtual, or only real, if both are.
            let mut kinds = paths.iter().filter(|path| path.device == *device).map(Path::is_virtual);
            let first = kinds.next().flatten();
            Label {
                number: all_known.then_some(index as u32 + 1).filter(|n| *n <= MirrorDisplay::MAX_NUMBER),
                name: clean_name(&paths[index].name),
                is_virtual: first.filter(|_| kinds.all(|kind| kind == first)),
            }
        })
        .collect()
}

/// A monitor's name in one line, short enough to send.
fn clean_name(name: &str) -> Option<String> {
    let mut clean = String::new();
    for c in name.trim().chars().filter(|c| !c.is_control()) {
        if clean.len() + c.len_utf8() > MirrorDisplay::MAX_NAME {
            break;
        }
        clean.push(c);
    }
    (!clean.is_empty()).then_some(clean)
}

fn text(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide.split(|&c| c == 0).next().unwrap_or_default())
}

fn device_name(monitor: HMONITOR) -> Option<String> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: Windows validates the handle; the size says that the longer struct is behind the pointer.
    let known = unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) };
    known.as_bool().then(|| text(&info.szDevice))
}

/// A monitor's resolution as its driver has it, and how the picture is turned on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    pub size: (u32, u32),
    /// Quarter turns (`DMDO_90` is one).
    pub turns: u32,
}

impl Mode {
    /// Windows gives the sides as they are once it's turned.
    fn of(found: &DEVMODEW) -> Mode {
        // SAFETY: both halves of the union are plain numbers, and a display's has this one.
        let turns = unsafe { found.Anonymous1.Anonymous2.dmDisplayOrientation }.0;
        let (width, height) = (found.dmPelsWidth, found.dmPelsHeight);
        Mode { size: if turns % 2 == 1 { (height, width) } else { (width, height) }, turns }
    }
}

fn setting(display: Display, which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<Mode> {
    let device: Vec<u16> = device_name(display.monitor)?.encode_utf16().chain([0]).collect();
    let mut found = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    // SAFETY: a NUL-terminated name, and a struct that says its own size.
    let known = unsafe { EnumDisplaySettingsW(PCWSTR(device.as_ptr()), which, &mut found) };
    known.as_bool().then(|| Mode::of(&found))
}

/// How `display` is set up now.
pub fn mode(display: Display) -> Option<Mode> {
    setting(display, ENUM_CURRENT_SETTINGS)
}

/// The resolutions its driver has.
pub fn sizes(display: Display) -> Vec<(u32, u32)> {
    (0..10_000)
        .map_while(|at| setting(display, ENUM_DISPLAY_SETTINGS_MODE(at)))
        .map(|mode| mode.size)
        .collect()
}

/// Sets `display` up that way until something else does: Windows doesn't keep it.
pub fn set_mode(display: Display, Mode { size: (width, height), turns }: Mode) -> bool {
    let Some(device) = device_name(display.monitor) else { return false };
    let device: Vec<u16> = device.encode_utf16().chain([0]).collect();
    let (width, height) = if turns % 2 == 1 { (height, width) } else { (width, height) };
    let wanted = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmFields: DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYORIENTATION,
        dmPelsWidth: width,
        dmPelsHeight: height,
        Anonymous1: DEVMODEW_0 {
            Anonymous2: DEVMODEW_0_1 {
                dmDisplayOrientation: DEVMODE_DISPLAY_ORIENTATION(turns),
                ..Default::default()
            },
        },
        ..Default::default()
    };
    // SAFETY: a NUL-terminated name, and a struct that says its size and which fields count.
    let done = unsafe {
        ChangeDisplaySettingsExW(PCWSTR(device.as_ptr()), Some(&wanted), None, CDS_TYPE::default(), None)
    };
    done == DISP_CHANGE_SUCCESSFUL
}

/// A screen by what stays the same when it's gone for a while.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// The monitor's device path.
    pub monitor: String,
    pub label: Label,
}

/// What Windows says `display` is; `None` while it says nothing.
pub fn known(display: Display) -> Option<Known> {
    let device = device_name(display.monitor)?;
    let paths = active_paths()?;
    let monitor = paths.iter().find(|path| path.device == device)?.monitor.clone();
    let label = label_all(&[device], &paths).pop()?;
    (!monitor.is_empty()).then_some(Known { monitor, label })
}

/// The screen on the monitor with this device path, if it's on the desktop.
pub fn by_monitor(monitor: &str) -> Option<Display> {
    let paths = active_paths()?;
    let device = &paths.iter().find(|path| path.monitor == monitor)?.device;
    list().into_iter().find(|display| device_name(display.monitor).as_ref() == Some(device))
}

/// Whether the monitor with this device path is on the desktop and surely made by a driver.
pub fn is_virtual(monitor: &str) -> Option<bool> {
    let paths = active_paths()?;
    let device = paths.iter().find(|path| path.monitor == monitor)?.device.clone();
    label_all(&[device], &paths).pop()?.is_virtual
}

fn active_paths() -> Option<Vec<Path>> {
    let (mut np, mut nm) = (0, 0);
    // SAFETY: the counts describe the allocated arrays. Each request starts with
    // a header whose size and type describe the whole writable packet.
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            paths.as_mut_ptr(),
            &mut nm,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        paths.truncate(np as usize);
        let named = paths.iter().map(|path| {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            let mut adapter = DISPLAYCONFIG_ADAPTER_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
                    size: size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: 0,
                },
                ..Default::default()
            };
            // One that doesn't answer keeps its place in the count.
            let known = DisplayConfigGetDeviceInfo(&mut source.header) == 0;
            let named = DisplayConfigGetDeviceInfo(&mut target.header) == 0;
            let hangs = DisplayConfigGetDeviceInfo(&mut adapter.header) == 0;
            let monitor = if named { text(&target.monitorDevicePath) } else { String::new() };
            Path {
                device: if known { text(&source.viewGdiDeviceName) } else { String::new() },
                name: if named { text(&target.monitorFriendlyDeviceName) } else { String::new() },
                technology: path.targetInfo.outputTechnology.0,
                adapter: if hangs { text(&adapter.adapterDevicePath) } else { String::new() },
                parent: parent_of(&monitor).unwrap_or_default(),
                monitor,
            }
        });
        Some(named.collect())
    }
}

/// Resolve the monitor once when a stream starts.
pub fn for_capture(id: Option<u32>) -> Option<Display> {
    select(list(), id)
}

fn select(displays: Vec<Display>, id: Option<u32>) -> Option<Display> {
    displays.into_iter().find(|d| id.map_or(d.primary, |id| d.id() == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }

    fn display(id: usize, rect: RECT, primary: bool) -> Display {
        Display { monitor: HMONITOR(id as *mut _), rect, primary }
    }

    #[test]
    fn the_main_screen_comes_first_then_left_to_right() {
        let found = vec![
            display(7, rect(1920, 0, 1920, 1080), false),
            display(9, rect(-1280, 0, 1280, 1024), false),
            display(42, rect(0, 0, 1920, 1080), true),
        ];
        let displays = order(found);
        assert!(displays[0].primary);
        assert_eq!(displays[1].rect.left, -1280);
        assert_eq!(displays[2].rect.left, 1920);
        assert_eq!(displays.iter().map(|d| d.id()).collect::<Vec<_>>(), [42, 9, 7]);
        assert_eq!((displays[1].width(), displays[1].height()), (1280, 1024));
    }

    #[test]
    fn removing_a_monitor_does_not_reassign_its_id() {
        let main = display(42, rect(0, 0, 1920, 1080), true);
        let removed = display(9, rect(1920, 0, 1080, 1920), false);
        let remaining = display(7, rect(3000, 0, 1920, 1080), false);
        assert_eq!(order(vec![main, removed, remaining])[1].id(), removed.id());
        assert_eq!(order(vec![main, remaining])[1].id(), remaining.id());
        assert!(select(vec![main, remaining], Some(0)).is_none());
    }

    #[test]
    fn default_capture_pins_the_original_primary() {
        let main = display(42, rect(0, 0, 1920, 1080), true);
        let secondary = display(7, rect(1920, 0, 1080, 1920), false);
        let pinned = select(vec![secondary, main], None).unwrap();
        assert_eq!(pinned, main);

        let new_primary = Display { primary: true, ..secondary };
        assert_eq!(select(vec![new_primary], None), Some(new_primary));
        assert!(select(vec![new_primary], Some(pinned.id())).is_none());
        assert_eq!(select(vec![main, secondary], Some(secondary.id())), Some(secondary));
    }

    /// The PC of #1808: three monitors on an RTX 5090 and a virtual one on the left, which was
    /// the second in our list and the fourth in Settings.
    #[test]
    fn screens_have_the_numbers_of_windows_settings() {
        let path =
            |device: &str, name: &str| Path { device: device.into(), name: name.into(), ..Path::default() };
        let paths = [
            path(r"\\.\DISPLAY1", "DELL U2723QE"),
            path(r"\\.\DISPLAY2", "DELL U2723QE"),
            path(r"\\.\DISPLAY3", ""),
            path(r"\\.\DISPLAY13", "VDD by MTT"),
        ];
        let devices = [r"\\.\DISPLAY1", r"\\.\DISPLAY13", r"\\.\DISPLAY2", r"\\.\DISPLAY3"].map(String::from);
        let labels = label_all(&devices, &paths);
        assert_eq!(labels.iter().map(|l| l.number).collect::<Vec<_>>(), [Some(1), Some(4), Some(2), Some(3)]);
        assert_eq!(labels[1].name.as_deref(), Some("VDD by MTT"));
        assert!(labels.iter().all(|l| l.is_virtual.is_none()), "Windows said nothing about that here");
        assert_eq!(labels[3].name, None, "a laptop's own screen often has none");

        // Shown on two monitors at once: the first of the two.
        let twice = [path("A", "One"), path("A", "Two"), path("B", "Three")];
        let labels = label_all(&["B".into(), "A".into()], &twice);
        assert_eq!((labels[0].number, labels[1].number), (Some(3), Some(1)));

        // One that Windows doesn't list: no numbers, rather than a mix of two counts.
        let labels = label_all(&["A".into(), "C".into()], &twice);
        assert_eq!((labels[0].number, labels[1].number), (None, None));
        assert_eq!(labels[0].name.as_deref(), Some("One"));
        assert_eq!(label_all(&[String::new()], &[path("", "Lost")]), [Label::default()]);
    }

    /// A monitor that comes back while its PC is locked is found by its name and kind.
    #[test]
    fn a_locked_pcs_screens_are_what_they_were_before() {
        let of = |device: &str| (device.to_owned(), rect(0, 0, 1920, 1080));
        let beside = |device: &str| (device.to_owned(), rect(1920, 0, 1920, 1080));
        let paths = [
            Path {
                device: "A".into(),
                ..described(HDMI, r"PCI#VEN_10DE#4&1", "DELA1E4", r"PCI\VEN_10DE\4&1")
            },
            Path {
                device: "B".into(),
                name: "VDD by MTT".into(),
                ..described(HDMI, r"ROOT#DISPLAY#0000", "MTT1337", r"ROOT\DISPLAY\0000")
            },
        ];
        let mut known = KnownLabels(Vec::new());
        assert_eq!(known.label(vec![of("A")], None), [Label::default()], "nothing was said yet");
        let said = known.label(vec![of("A"), beside("B")], Some(&paths));
        assert_eq!((said[1].name.as_deref(), said[1].is_virtual), (Some("VDD by MTT"), Some(true)));
        assert_eq!(known.label(vec![of("A"), beside("B")], None), said);
        assert_eq!(known.label(vec![of("A"), beside("B")], None), said, "for as long as it's locked");
        // Another place, or another name: it may be another monitor.
        let now = known.label(vec![of("A"), of("B")], None);
        assert_eq!((now[0].is_virtual, now[0].number), (Some(false), None), "and no mix of two counts");
        assert_eq!(now[1], Label::default());
        assert_eq!(known.label(vec![(String::new(), rect(0, 0, 1920, 1080))], None), [Label::default()]);
        assert_eq!(known.label(vec![of("A"), beside("B")], Some(&[])), said, "an answer that names none");
        // Windows answers again: only that counts.
        let anew = Path { device: "B".into(), name: "LG".into(), ..Path::default() };
        assert_eq!(known.label(vec![beside("B")], Some(&[anew]))[0].name.as_deref(), Some("LG"));
        assert_eq!(known.label(vec![beside("B")], None)[0].name.as_deref(), Some("LG"));
    }

    const HDMI: i32 = 5;
    const MIRACAST: i32 = 15;
    const WIRED: i32 = 16;
    const VIRTUAL: i32 = 17;
    const GUID: &str = "#{5b45201d-f2f2-4f3b-85bb-30ff1f953599}";

    /// One as Windows describes it: its connection, the adapter, the EDID's code and what it hangs on.
    fn described(technology: i32, adapter: &str, edid: &str, parent: &str) -> Path {
        Path {
            technology,
            adapter: if adapter.is_empty() { String::new() } else { format!(r"\\?\{adapter}{GUID}") },
            monitor: format!(r"\\?\DISPLAY#{edid}#4&2b2d7f8f&0&UID8388688{GUID}"),
            parent: parent.into(),
            ..Path::default()
        }
    }

    #[test]
    fn a_virtual_monitor_is_told_from_a_real_one() {
        let nvidia = (r"PCI#VEN_10DE&DEV_2B85#4&1", r"PCI\VEN_10DE&DEV_2B85\4&1");
        let soft = (r"ROOT#DISPLAY#0000", r"ROOT\DISPLAY\0000");
        let is = |technology, (adapter, parent): (&str, &str), edid| {
            described(technology, adapter, edid, parent).is_virtual()
        };
        assert_eq!(is(HDMI, nvidia, "DELA1E4"), Some(false));
        assert_eq!(is(HDMI, soft, "MTT1337"), Some(true), "Virtual Display Driver says HDMI");
        assert_eq!(is(HDMI, soft, "DELA1E4"), Some(true), "with another monitor's EDID");
        assert_eq!(is(HDMI, nvidia, "MTT1337"), Some(true), "if Windows names the card that draws it");
        assert_eq!(is(HDMI, (nvidia.0, soft.1), "ABC0001"), Some(true), "another driver, by its parent");
        assert_eq!(is(VIRTUAL, nvidia, "ABC0001"), Some(true), "one that says what it is");
        let dock = (r"USB#VID_17E9&PID_6000&MI_00#7&1", r"USB\VID_17E9&PID_6000&MI_00\7&1");
        assert_eq!(is(WIRED, dock, "DELA1E4"), Some(false), "a real monitor on a DisplayLink dock");
    }

    /// Picking a screen for someone, or telling them they have none, takes more than a guess.
    #[test]
    fn in_doubt_a_monitor_is_neither_virtual_nor_real() {
        let basic = described(HDMI, r"ROOT#BASICDISPLAY#0000", "DELA1E4", r"ROOT\BASICDISPLAY\0000");
        assert_eq!(basic.is_virtual(), None, "a real one while its graphics driver is missing");
        let air = described(MIRACAST, r"PCI#VEN_8086#3&1", "ABC0001", r"PCI\VEN_8086\3&1");
        assert_eq!(air.is_virtual(), None, "a television by Wi-Fi");
        let bridge = described(WIRED, r"ROOT#DISPLAY#0001", "DELA1E4", r"ROOT\DISPLAY\0001");
        assert_eq!(bridge.is_virtual(), None, "says it has a cable, and hangs on nothing");
        let machine = described(HDMI, r"VMBUS#{da0a7802}#5&1", "HVX0001", r"VMBUS\{DA0A7802}\5&1");
        assert_eq!(machine.is_virtual(), None, "a virtual machine's own");
        let odd = described(HDMI, r"SWD#SOMETHING#1", "ABC0001", r"SWD\SOMETHING\1");
        assert_eq!(odd.is_virtual(), None);
        // Windows doesn't answer: one half isn't enough to call it real.
        for (adapter, parent) in [(r"PCI#VEN_8086#3&1", ""), ("", r"PCI\VEN_8086\3&1"), ("", "")] {
            assert_eq!(described(HDMI, adapter, "DELA1E4", parent).is_virtual(), None, "{adapter} {parent}");
        }
        assert_eq!(Path::default().is_virtual(), None);
    }

    /// Its user has the real one of the two before them.
    #[test]
    fn a_screen_shown_on_a_virtual_and_a_real_monitor_is_not_virtual() {
        let on = |path: Path| Path { device: "A".into(), ..path };
        let made = on(described(HDMI, r"ROOT#DISPLAY#0000", "MTT1337", r"ROOT\DISPLAY\0000"));
        let real = on(described(HDMI, r"PCI#VEN_10DE#4&1", "DELA1E4", r"PCI\VEN_10DE\4&1"));
        let label = |paths: &[Path]| label_all(&["A".into()], paths)[0].is_virtual;
        assert_eq!(label(&[made.clone(), real.clone()]), None);
        assert_eq!(label(&[real.clone(), made.clone()]), None);
        assert_eq!(label(&[made.clone(), made]), Some(true));
        assert_eq!(label(&[real.clone(), real]), Some(false));
    }

    #[test]
    fn a_monitors_device_is_named_by_its_path() {
        let path = r"\\?\DISPLAY#MTT1337#1&28a6823a&2&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(instance_id(path).as_deref(), Some(r"DISPLAY\MTT1337\1&28a6823a&2&UID256"));
        assert_eq!(instance_id(""), None);
        assert_eq!(parent_of(r"\\?\DISPLAY#NOSUCH#1#{x}"), None);
    }

    #[test]
    fn a_monitors_name_fits_in_the_list() {
        assert_eq!(clean_name("  VDD by MTT\r\n").as_deref(), Some("VDD by MTT"));
        assert_eq!(clean_name(" \u{7} "), None);
        let long = clean_name(&"é".repeat(100)).unwrap();
        assert!(long.len() <= MirrorDisplay::MAX_NAME && long.chars().all(|c| c == 'é'));
    }

    #[test]
    fn each_monitor_here_has_an_id_of_its_own() {
        let monitors = monitors();
        let places: Vec<RECT> = list().into_iter().map(|d| d.rect).collect();
        assert_eq!(monitors.len(), places.len());
        for (monitor, rect) in monitors.iter().zip(places) {
            assert!(!monitor.id.is_empty() && monitor.dpi >= 96);
            assert_eq!((monitor.bounds.left, monitor.bounds.bottom), (rect.left, rect.bottom));
            assert_eq!(monitors.iter().filter(|m| m.id == monitor.id).count(), 1);
            assert_eq!(monitors.iter().filter(|m| m.number == monitor.number).count(), 1);
        }
        for display in list() {
            let Some(known) = known(display) else { continue };
            assert_eq!(by_monitor(&known.monitor), Some(display));
            assert_eq!(is_virtual(&known.monitor), known.label.is_virtual);
        }
        assert_eq!((by_monitor("no such one"), is_virtual("no such one")), (None, None));
    }

    #[test]
    fn this_pc_has_a_main_screen() {
        let displays = list();
        let labels = labels(&displays);
        assert_eq!(labels.len(), displays.len());
        let mut numbers: Vec<_> = labels.iter().filter_map(|l| l.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        assert!(numbers.is_empty() || numbers.len() == displays.len(), "each has its own: {labels:?}");
        // A CI runner may have none; a PC with screens has exactly one main one.
        if !displays.is_empty() {
            assert_eq!(displays.iter().filter(|d| d.primary).count(), 1);
            assert!(displays[0].primary);
            for display in displays {
                assert_eq!(for_capture(Some(display.id())).map(|found| found.monitor), Some(display.monitor));
                assert_eq!(display.current_area(), Some(display.rect));
            }
        }
    }
}
