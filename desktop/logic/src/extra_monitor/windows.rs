// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Takes one monitor off the Windows desktop and puts it back, by its device
//! path, as **Disconnect this display** in Windows' settings does.
//!
//! Every other monitor stays as it is: Windows gets back what it said of them a
//! moment ago, and never `SDC_ALLOW_CHANGES`, without which it refuses what it
//! would have to change them for. It's asked first whether it would do it.

#![allow(unsafe_code)]

use ::windows::Win32::{
    Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
        DISPLAYCONFIG_MODE_INFO_0, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_PIXELFORMAT_32BPP, DISPLAYCONFIG_RATIONAL, DISPLAYCONFIG_ROTATION,
        DISPLAYCONFIG_SCALING_PREFERRED, DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED,
        DISPLAYCONFIG_SOURCE_MODE, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
        GetDisplayConfigBufferSizes, QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS, QDC_VIRTUAL_MODE_AWARE,
        QDC_VIRTUAL_REFRESH_RATE_AWARE, QUERY_DISPLAY_CONFIG_FLAGS, QueryDisplayConfig, SDC_APPLY,
        SDC_SAVE_TO_DATABASE, SDC_USE_SUPPLIED_DISPLAY_CONFIG, SDC_VALIDATE, SDC_VIRTUAL_MODE_AWARE,
        SDC_VIRTUAL_REFRESH_RATE_AWARE, SET_DISPLAY_CONFIG_FLAGS, SetDisplayConfig,
    },
    Foundation::{ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, LUID, POINTL, WIN32_ERROR},
};

use super::{Area, Setup, hold_together, place_among};

/// Two of the flags of a path (wingdi.h).
const ACTIVE: u32 = 0x1;
const VIRTUAL_MODE: u32 = 0x8;
/// A path that names no mode, and the half of that number where it names two.
const NO_MODE: u32 = u32::MAX;
const NO_MODE_HALF: u32 = 0xffff;

/// Why Windows, or this, left everything as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The PC is locked, or asks for permission: later it may work.
    ForNow,
    NotThere,
    /// It's the main monitor, where the taskbar and new windows are.
    Main,
    /// It shows the same as another one.
    Copy,
    /// The others would have to move together.
    Between,
    /// Windows' own error.
    Windows(u32),
}

impl Refused {
    fn of(error: u32) -> Refused {
        if error == ERROR_ACCESS_DENIED.0 { Refused::ForNow } else { Refused::Windows(error) }
    }
}

/// The paths from graphics cards to monitors, and the modes they name by index.
#[derive(Clone, Default)]
struct Config {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    /// How Windows has to read it: as it was asked for it.
    read_as: SET_DISPLAY_CONFIG_FLAGS,
}

fn query(which: QUERY_DISPLAY_CONFIG_FLAGS) -> Result<Config, Refused> {
    let all = QDC_VIRTUAL_MODE_AWARE | QDC_VIRTUAL_REFRESH_RATE_AWARE;
    // Without the second a monitor whose refresh rate changes by itself would lose that.
    // Windows 10 doesn't know it.
    query_as(which | all, SDC_VIRTUAL_MODE_AWARE | SDC_VIRTUAL_REFRESH_RATE_AWARE)
        .or_else(|_| query_as(which | QDC_VIRTUAL_MODE_AWARE, SDC_VIRTUAL_MODE_AWARE))
        .map_err(|error| Refused::of(error.0))
}

fn query_as(
    which: QUERY_DISPLAY_CONFIG_FLAGS,
    read_as: SET_DISPLAY_CONFIG_FLAGS,
) -> Result<Config, WIN32_ERROR> {
    let mut answer = ERROR_INSUFFICIENT_BUFFER;
    // One plugged in between the two calls makes the room too small.
    for _ in 0..3 {
        let (mut paths, mut modes) = (0, 0);
        // SAFETY: writes the two counts.
        let sizes = unsafe { GetDisplayConfigBufferSizes(which, &mut paths, &mut modes) };
        if sizes.0 != 0 {
            return Err(sizes);
        }
        let mut config = Config {
            paths: vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize],
            modes: vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize],
            read_as,
        };
        let (into_paths, into_modes) = (config.paths.as_mut_ptr(), config.modes.as_mut_ptr());
        // SAFETY: the counts are those of the arrays.
        answer = unsafe { QueryDisplayConfig(which, &mut paths, into_paths, &mut modes, into_modes, None) };
        if answer.0 == 0 {
            config.paths.truncate(paths as usize);
            config.modes.truncate(modes as usize);
            return Ok(config);
        }
        if answer != ERROR_INSUFFICIENT_BUFFER {
            break;
        }
    }
    Err(answer)
}

fn text(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide.split(|&c| c == 0).next().unwrap_or_default())
}

/// The device path of the monitor at the end of `path`; empty when Windows doesn't say.
fn monitor_of(path: &DISPLAYCONFIG_PATH_INFO) -> String {
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: the header has the size and the type of the packet it starts.
    let known = unsafe { DisplayConfigGetDeviceInfo(&raw mut target.header) } == 0;
    if known { text(&target.monitorDevicePath) } else { String::new() }
}

fn is_active(path: &DISPLAYCONFIG_PATH_INFO) -> bool {
    path.flags & ACTIVE != 0
}

fn source(path: &DISPLAYCONFIG_PATH_INFO) -> (LUID, u32) {
    (path.sourceInfo.adapterId, path.sourceInfo.id)
}

fn target(path: &DISPLAYCONFIG_PATH_INFO) -> (LUID, u32) {
    (path.targetInfo.adapterId, path.targetInfo.id)
}

/// The two numbers behind a path's modes: of its source, and of its target.
fn mode_numbers(path: &DISPLAYCONFIG_PATH_INFO) -> (u32, u32) {
    // SAFETY: both halves of these unions are plain numbers of the same size.
    unsafe { (path.sourceInfo.Anonymous.modeInfoIdx, path.targetInfo.Anonymous.modeInfoIdx) }
}

/// The modes `path` names: its source's, the picture's on its target, and its target's.
fn modes_of(path: &DISPLAYCONFIG_PATH_INFO) -> [Option<usize>; 3] {
    let (source, target) = mode_numbers(path);
    if path.flags & VIRTUAL_MODE == 0 {
        let named = |number: u32| (number != NO_MODE).then_some(number as usize);
        return [named(source), None, named(target)];
    }
    let named = |half: u32| (half != NO_MODE_HALF).then_some(half as usize);
    [named(source >> 16), named(target & NO_MODE_HALF), named(target >> 16)]
}

/// Has `path` name these modes instead.
fn name_modes(path: &mut DISPLAYCONFIG_PATH_INFO, [from, picture, to]: [Option<usize>; 3]) {
    let (source, target) = if path.flags & VIRTUAL_MODE == 0 {
        let number = |mode: Option<usize>| mode.map_or(NO_MODE, |mode| mode as u32);
        (number(from), number(to))
    } else {
        let half = |mode: Option<usize>| mode.map_or(NO_MODE_HALF, |mode| mode as u32 & NO_MODE_HALF);
        // The lower half says which paths show the same: that stays.
        let same = mode_numbers(path).0 & NO_MODE_HALF;
        (half(from) << 16 | same, half(to) << 16 | half(picture))
    };
    path.sourceInfo.Anonymous.modeInfoIdx = source;
    path.targetInfo.Anonymous.modeInfoIdx = target;
}

impl Config {
    /// Where the monitor at the end of `path` is.
    fn area(&self, path: &DISPLAYCONFIG_PATH_INFO) -> Option<Area> {
        let mode = self.modes.get(modes_of(path)[0]?)?;
        if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
            return None;
        }
        // SAFETY: the type says which of the union it is.
        let DISPLAYCONFIG_SOURCE_MODE { width, height, position, .. } = unsafe { mode.Anonymous.sourceMode };
        Some(Area { left: position.x, top: position.y, width, height })
    }

    /// Only the paths that `stay`, each as it was, with the modes they name.
    fn only(&self, stay: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> bool) -> Config {
        let mut only = Config { read_as: self.read_as, ..Config::default() };
        let mut moved: Vec<Option<usize>> = vec![None; self.modes.len()];
        for path in self.paths.iter().filter(|path| stay(path)) {
            let mut path = *path;
            let named = modes_of(&path).map(|mode| {
                let mode = mode?;
                let info = self.modes.get(mode)?;
                Some(*moved[mode].get_or_insert_with(|| {
                    only.modes.push(*info);
                    only.modes.len() - 1
                }))
            });
            name_modes(&mut path, named);
            only.paths.push(path);
        }
        only
    }

    /// What's left without the active path at `at`, and how its monitor was set up.
    fn without(&self, at: usize) -> Result<(Config, Setup), Refused> {
        let path = &self.paths[at];
        let area = self.area(path).ok_or(Refused::NotThere)?;
        if area.is_main() {
            return Err(Refused::Main);
        }
        if self.paths.iter().filter(|other| source(other) == source(path)).count() != 1 {
            return Err(Refused::Copy);
        }
        let rest = self.only(|other| target(other) != target(path));
        let areas: Option<Vec<Area>> = rest.paths.iter().map(|path| rest.area(path)).collect();
        if !areas.is_some_and(|areas| !areas.is_empty() && hold_together(&areas)) {
            return Err(Refused::Between);
        }
        let rate = path.targetInfo.refreshRate;
        let rotation = path.targetInfo.rotation.0;
        Ok((rest, Setup { area, rotation, refresh: (rate.Numerator, rate.Denominator) }))
    }

    /// With the monitor at the end of the path at `at` on the desktop too, at its own
    /// source. Without a `setup` Windows says how.
    fn with(&self, at: usize, setup: Option<Setup>) -> Config {
        let mut config = self.only(is_active);
        let mut path = self.paths[at];
        path.flags = ACTIVE | (path.flags & VIRTUAL_MODE);
        // It shows the same as no other.
        path.sourceInfo.Anonymous.modeInfoIdx = NO_MODE;
        path.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
        path.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED;
        path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL::default();
        let mut mode = None;
        if let Some(Setup { area, rotation, refresh: (pictures, seconds) }) = setup {
            path.targetInfo.rotation = DISPLAYCONFIG_ROTATION(rotation);
            path.targetInfo.refreshRate =
                DISPLAYCONFIG_RATIONAL { Numerator: pictures, Denominator: seconds };
            mode = Some(config.modes.len());
            config.modes.push(DISPLAYCONFIG_MODE_INFO {
                infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                id: path.sourceInfo.id,
                adapterId: path.sourceInfo.adapterId,
                Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
                    sourceMode: DISPLAYCONFIG_SOURCE_MODE {
                        width: area.width,
                        height: area.height,
                        pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP,
                        position: POINTL { x: area.left, y: area.top },
                    },
                },
            });
        }
        name_modes(&mut path, [mode, None, None]);
        config.paths.push(path);
        config
    }

    /// A path to a connected monitor that `is_it`, from a source that shows nothing else.
    fn way_to(&self, is_it: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> bool) -> Option<usize> {
        let is_free = |path: &DISPLAYCONFIG_PATH_INFO| {
            !self.paths.iter().any(|other| is_active(other) && source(other) == source(path))
        };
        self.paths
            .iter()
            .position(|path| path.targetInfo.targetAvailable.as_bool() && is_free(path) && is_it(path))
    }

    /// Has Windows set exactly this, and keep it, if it can without changing any of it.
    fn set(&self) -> Result<(), Refused> {
        for how in [SDC_VALIDATE, SDC_APPLY | SDC_SAVE_TO_DATABASE] {
            let flags = how | SDC_USE_SUPPLIED_DISPLAY_CONFIG | self.read_as;
            // SAFETY: two arrays that outlive the call; the paths name modes of the second.
            let error = unsafe { SetDisplayConfig(Some(&self.paths), Some(&self.modes), flags) };
            if error != 0 {
                return Err(Refused::of(error as u32));
            }
        }
        Ok(())
    }
}

/// The monitors on the desktop by their device paths, and where each is.
pub fn on_the_desktop() -> Result<Vec<(String, Area)>, Refused> {
    let config = query(QDC_ONLY_ACTIVE_PATHS)?;
    Ok(config.paths.iter().filter_map(|path| Some((monitor_of(path), config.area(path)?))).collect())
}

/// Whether `monitor` is connected, whether or not it's on the desktop.
pub fn is_connected(monitor: &str) -> bool {
    let Ok(config) = query(QDC_ALL_PATHS) else { return false };
    let mut asked: Vec<(LUID, u32)> = Vec::new();
    config.paths.iter().filter(|path| path.targetInfo.targetAvailable.as_bool()).any(|path| {
        // Listed once for each source it could show.
        let new = !asked.contains(&target(path));
        asked.push(target(path));
        new && monitor_of(path) == monitor
    })
}

/// The desktop without `monitor`, not set yet.
fn plan_without(monitor: &str) -> Result<(Config, Setup), Refused> {
    let config = query(QDC_ONLY_ACTIVE_PATHS)?;
    let mut paths = (0..config.paths.len()).filter(|&at| monitor_of(&config.paths[at]) == monitor);
    let (Some(at), None) = (paths.next(), paths.next()) else { return Err(Refused::NotThere) };
    config.without(at)
}

/// Whether `monitor` could go now, and how it's set up.
pub fn can_go(monitor: &str) -> Result<Setup, Refused> {
    plan_without(monitor).map(|(_, setup)| setup)
}

/// Takes `monitor` off the desktop. Windows moves its windows to the others.
pub fn take_away(monitor: &str) -> Result<(), Refused> {
    plan_without(monitor)?.0.set()
}

/// Puts `monitor` back on the desktop as it was, or where there's room now.
pub fn bring_back(monitor: &str, setup: Setup) -> Result<(), Refused> {
    let config = query(QDC_ALL_PATHS)?;
    if config.paths.iter().any(|path| is_active(path) && monitor_of(path) == monitor) {
        return Ok(());
    }
    let at = config.way_to(|path| monitor_of(path) == monitor).ok_or(Refused::NotThere)?;
    let others: Vec<Area> =
        config.paths.iter().filter(|path| is_active(path)).filter_map(|path| config.area(path)).collect();
    let setup = Setup { area: place_among(setup.area, &others), ..setup };
    let mut result = Err(Refused::NotThere);
    // Its driver may have lost that refresh rate, or that size.
    for setup in [Some(setup), Some(Setup { refresh: (0, 0), ..setup }), None] {
        result = config.with(at, setup).set();
        if matches!(result, Ok(()) | Err(Refused::ForNow)) {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPU: LUID = LUID { LowPart: 100, HighPart: 0 };
    const SOFT: LUID = LUID { LowPart: 200, HighPart: 0 };

    fn source_mode(adapter: LUID, id: u32, area: Area) -> DISPLAYCONFIG_MODE_INFO {
        let mode = DISPLAYCONFIG_SOURCE_MODE {
            width: area.width,
            height: area.height,
            pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP,
            position: POINTL { x: area.left, y: area.top },
        };
        DISPLAYCONFIG_MODE_INFO {
            infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            id,
            adapterId: adapter,
            Anonymous: DISPLAYCONFIG_MODE_INFO_0 { sourceMode: mode },
        }
    }

    /// A mode of another type: only which one it is matters.
    fn other_mode(kind: i32, id: u32) -> DISPLAYCONFIG_MODE_INFO {
        let kind = ::windows::Win32::Devices::Display::DISPLAYCONFIG_MODE_INFO_TYPE(kind);
        DISPLAYCONFIG_MODE_INFO { infoType: kind, id, ..Default::default() }
    }

    fn path(adapter: LUID, from: u32, to: u32, flags: u32) -> DISPLAYCONFIG_PATH_INFO {
        let mut path = DISPLAYCONFIG_PATH_INFO { flags, ..Default::default() };
        (path.sourceInfo.adapterId, path.sourceInfo.id) = (adapter, from);
        (path.targetInfo.adapterId, path.targetInfo.id) = (adapter, to);
        path.targetInfo.targetAvailable = true.into();
        path.targetInfo.rotation = DISPLAYCONFIG_ROTATION(1);
        path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: 144, Denominator: 1 };
        path.sourceInfo.Anonymous.modeInfoIdx = NO_MODE;
        path.targetInfo.Anonymous.modeInfoIdx = NO_MODE;
        path
    }

    fn area(left: i32, top: i32, width: u32, height: u32) -> Area {
        Area { left, top, width, height }
    }

    /// The virtual monitor on the left, listed between two real ones. One path of each
    /// kind: with a number for its mode, and with two in one.
    fn desk() -> Config {
        let mut main = path(GPU, 0, 10, ACTIVE | VIRTUAL_MODE);
        let mut made = path(SOFT, 0, 256, ACTIVE | VIRTUAL_MODE);
        let mut right = path(GPU, 1, 11, ACTIVE);
        name_modes(&mut main, [Some(0), Some(1), Some(2)]);
        name_modes(&mut made, [Some(3), None, Some(4)]);
        name_modes(&mut right, [Some(6), None, Some(5)]);
        Config {
            paths: vec![main, made, right],
            modes: vec![
                source_mode(GPU, 0, area(0, 0, 3840, 2160)),
                other_mode(3, 10),
                other_mode(2, 10),
                source_mode(SOFT, 0, area(-1920, 0, 1920, 1080)),
                other_mode(2, 256),
                other_mode(2, 11),
                source_mode(GPU, 1, area(3840, 0, 1920, 1080)),
            ],
            read_as: SDC_VIRTUAL_MODE_AWARE,
        }
    }

    /// All that Windows is told of each monitor.
    fn told(config: &Config) -> Vec<String> {
        let told = |path: &DISPLAYCONFIG_PATH_INFO| {
            let modes = modes_of(path).map(|mode| mode.map(|at| config.modes[at]));
            let kinds = modes.map(|mode| mode.map(|mode| (mode.infoType.0, mode.id)));
            let same = if path.flags & VIRTUAL_MODE == 0 { 0 } else { mode_numbers(path).0 & NO_MODE_HALF };
            let (from, to) = (path.sourceInfo, path.targetInfo);
            format!(
                "{:?} {:?} {} {same} {kinds:?} {:?} {:?} {:?} {:?} {:?}",
                source(path),
                target(path),
                path.flags,
                config.area(path),
                to.rotation,
                to.scaling,
                to.refreshRate,
                (from.statusFlags, to.statusFlags, to.outputTechnology)
            )
        };
        config.paths.iter().map(told).collect()
    }

    #[test]
    fn only_that_monitor_goes_and_windows_is_told_the_same_of_the_others() {
        let desk = desk();
        let before = told(&desk);
        let (rest, setup) = desk.without(1).unwrap();
        assert_eq!(told(&rest), [before[0].clone(), before[2].clone()]);
        assert_eq!(rest.modes.len(), 5, "its modes went with it");
        assert_eq!(rest.read_as, desk.read_as);
        let was = Setup { area: area(-1920, 0, 1920, 1080), rotation: 1, refresh: (144, 1) };
        assert_eq!(setup, was);
        assert_eq!(told(&desk), before);
    }

    #[test]
    fn a_monitor_the_desktop_needs_stays() {
        let refused = |config: &Config, at| config.without(at).err();
        assert_eq!(refused(&desk(), 0), Some(Refused::Main));
        assert_eq!(refused(&desk(), 2), None);
        // The same picture on a real one: its user looks at it there.
        let mut copied = desk();
        copied.paths.push(DISPLAYCONFIG_PATH_INFO {
            targetInfo: path(SOFT, 0, 257, ACTIVE).targetInfo,
            ..copied.paths[1]
        });
        assert_eq!(refused(&copied, 1), Some(Refused::Copy));
        // Between two others, which would have to move together.
        let mut between = desk();
        between.modes[6] = source_mode(GPU, 1, area(-3840, 0, 1920, 1080));
        assert_eq!(refused(&between, 1), Some(Refused::Between));
        // The last one, wherever Windows says that it is.
        let alone = desk().only(|path| target(path) == (SOFT, 256));
        assert_eq!(refused(&alone, 0), Some(Refused::Between));
    }

    #[test]
    fn a_monitor_comes_back_beside_the_others_as_they_are() {
        let (mut rest, setup) = desk().without(1).unwrap();
        let before = told(&rest);
        // The paths there could be: from a source that's in use, and from two that aren't,
        // one of them to a monitor that isn't connected.
        rest.paths.push(path(GPU, 1, 256, VIRTUAL_MODE));
        let mut gone = path(SOFT, 3, 256, VIRTUAL_MODE);
        gone.targetInfo.targetAvailable = false.into();
        rest.paths.push(gone);
        rest.paths.push(path(SOFT, 2, 256, VIRTUAL_MODE));
        let at = rest.way_to(|path| path.targetInfo.id == 256).unwrap();
        assert_eq!(at, 4);
        assert_eq!(rest.way_to(|path| path.targetInfo.id == 12), None);

        let back = rest.with(at, Some(setup));
        assert_eq!(told(&back)[..2], before[..]);
        let made = back.paths[2];
        assert_eq!((back.paths.len(), source(&made)), (3, (SOFT, 2)));
        assert_eq!((made.flags, back.area(&made)), (ACTIVE | VIRTUAL_MODE, Some(setup.area)));
        assert_eq!(modes_of(&made), [Some(5), None, None], "Windows picks how the driver sends it");
        assert_eq!(mode_numbers(&made).0 & NO_MODE_HALF, NO_MODE_HALF, "a copy of none");
        assert_eq!(made.targetInfo.refreshRate.Numerator, 144);

        let anyhow = rest.with(at, None);
        assert_eq!((modes_of(&anyhow.paths[2]), anyhow.modes.len()), ([None; 3], rest.modes.len()));
        assert_eq!(told(&anyhow)[..2], before[..]);
        // Before Windows 10 named two modes in one number, and for drivers from then.
        rest.paths[at].flags = 0;
        let old = rest.with(at, Some(setup));
        assert_eq!((mode_numbers(&old.paths[2]), old.paths[2].flags), ((5, NO_MODE), ACTIVE));
    }

    /// Asks only: nothing here may change the monitors of the PC it runs on.
    #[test]
    fn this_pcs_monitors_are_read_as_windows_has_them() {
        // A CI runner or a locked PC may have none.
        let Ok(monitors) = on_the_desktop() else { return };
        for (monitor, area) in &monitors {
            assert!(!monitor.is_empty() && area.width > 0 && area.height > 0);
            assert!(is_connected(monitor), "{monitor}");
            if area.is_main() {
                assert!(matches!(can_go(monitor), Err(Refused::Main | Refused::NotThere)));
            }
        }
        assert!(monitors.is_empty() || monitors.iter().any(|(_, area)| area.is_main()));
        assert!(!is_connected(r"\\?\DISPLAY#NOSUCH#1#{x}"));
        assert_eq!(can_go(r"\\?\DISPLAY#NOSUCH#1#{x}"), Err(Refused::NotThere));
        // As it was read, with nothing left out.
        let config = query(QDC_ONLY_ACTIVE_PATHS).unwrap();
        assert_eq!(told(&config.only(is_active)), told(&config));
    }
}
