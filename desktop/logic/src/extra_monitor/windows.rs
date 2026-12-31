// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Takes one monitor off the Windows desktop and puts it back, by its device
//! path, as **Disconnect this display** in Windows' settings does.
//!
//! Every other monitor stays as it is: Windows gets back what it said of them a
//! moment ago, bit for bit, and if any of that can't be read for certain, nothing
//! changes. It never gets `SDC_ALLOW_CHANGES`, without which it refuses what it
//! would have to change them for. It's asked first whether it would do it.

#![allow(unsafe_code)]

use ::windows::Win32::{
    Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
        DISPLAYCONFIG_MODE_INFO_0, DISPLAYCONFIG_MODE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE,
        DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, DISPLAYCONFIG_PATH_INFO,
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
    /// What Windows says of one of the monitors makes no sense, or more than one.
    Unclear,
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

/// The modes a path names, by their places in the list: its source's, the picture's on its
/// target, and its target's.
type Named = [Option<usize>; 3];

/// What a path's two numbers name if each is two halves, as Windows 10 and later have it
/// for who asks for virtual modes.
fn as_halves(path: &DISPLAYCONFIG_PATH_INFO) -> Named {
    let (source, target) = mode_numbers(path);
    // The lower half of the first says which paths show the same.
    [source >> 16, target & NO_MODE_HALF, target >> 16]
        .map(|half| (half != NO_MODE_HALF).then_some(half as usize))
}

/// ... and if each is a single one.
fn as_wholes(path: &DISPLAYCONFIG_PATH_INFO) -> Named {
    let (source, target) = mode_numbers(path);
    let named = |number: u32| (number != NO_MODE).then_some(number as usize);
    [named(source), None, named(target)]
}

impl Config {
    /// Whether `path` would name only what's its own with that: a mode of its source, a
    /// picture and a mode of its target, each in the list.
    fn fits(&self, path: &DISPLAYCONFIG_PATH_INFO, named: &Named) -> bool {
        let own = |mode: Option<usize>, kind: DISPLAYCONFIG_MODE_INFO_TYPE, of: (LUID, u32)| {
            mode.is_none_or(|at| {
                self.modes
                    .get(at)
                    .is_some_and(|mode| mode.infoType == kind && (mode.adapterId, mode.id) == of)
            })
        };
        own(named[0], DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, source(path))
            && own(named[1], DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE, target(path))
            && own(named[2], DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, target(path))
    }

    /// The modes `path` names. Microsoft's pages have a flag say whether its numbers are
    /// two halves each, but drivers leave it out where they are. So it's what they name
    /// that tells, and what makes sense in no way, or in two, isn't guessed at.
    fn read(&self, path: &DISPLAYCONFIG_PATH_INFO) -> Result<Named, Refused> {
        let (halves, wholes) = (as_halves(path), as_wholes(path));
        match (self.fits(path, &halves), self.fits(path, &wholes)) {
            (true, false) => Ok(halves),
            (false, true) => Ok(wholes),
            (true, true) if halves == wholes => Ok(halves),
            _ => Err(Refused::Unclear),
        }
    }

    /// Where the monitor at the end of `path` is.
    fn area(&self, path: &DISPLAYCONFIG_PATH_INFO) -> Result<Area, Refused> {
        let mode = &self.modes[self.read(path)?[0].ok_or(Refused::Unclear)?];
        // SAFETY: it's the mode of a source, which `read` saw to.
        let DISPLAYCONFIG_SOURCE_MODE { width, height, position, .. } = unsafe { mode.Anonymous.sourceMode };
        Ok(Area { left: position.x, top: position.y, width, height })
    }

    /// Only the paths that `stay`, with all the modes: nothing of what they say changes,
    /// not even a place in the list.
    fn only(&self, stay: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> bool) -> Config {
        Config { paths: self.paths.iter().copied().filter(stay).collect(), ..self.clone() }
    }

    /// Where the monitors on the desktop are, if that's certain of each.
    fn areas(&self) -> Result<Vec<Area>, Refused> {
        self.paths.iter().filter(|path| is_active(path)).map(|path| self.area(path)).collect()
    }

    /// What's left without the active path at `at`, and how its monitor was set up.
    fn without(&self, at: usize) -> Result<(Config, Setup), Refused> {
        let path = &self.paths[at];
        let area = self.area(path)?;
        if area.is_main() {
            return Err(Refused::Main);
        }
        if self.paths.iter().filter(|other| source(other) == source(path)).count() != 1 {
            return Err(Refused::Copy);
        }
        let rest = self.only(|other| target(other) != target(path));
        let areas = rest.areas()?;
        // From another graphics card it's a source of its own, in the same place.
        if areas.iter().any(|other| other.overlaps(&area)) {
            return Err(Refused::Copy);
        }
        if areas.is_empty() || !hold_together(&areas) {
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
        // It shows the same as no other, and Windows picks how it's sent.
        path.sourceInfo.Anonymous.modeInfoIdx = NO_MODE;
        path.targetInfo.Anonymous.modeInfoIdx = NO_MODE;
        path.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
        path.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED;
        path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL::default();
        if let Some(Setup { area, rotation, refresh: (pictures, seconds) }) = setup {
            path.targetInfo.rotation = DISPLAYCONFIG_ROTATION(rotation);
            path.targetInfo.refreshRate =
                DISPLAYCONFIG_RATIONAL { Numerator: pictures, Denominator: seconds };
            let mode = config.modes.len() as u32;
            // Windows takes what a wrong guess would name for a mistake, and changes nothing.
            path.sourceInfo.Anonymous.modeInfoIdx =
                if self.has_wholes(&path) { mode } else { (mode << 16) | NO_MODE_HALF };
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
        config.paths.push(path);
        config
    }

    /// Whether a path like `path` has a single number for a mode: only if it isn't flagged,
    /// and one on the desktop that isn't either has.
    fn has_wholes(&self, path: &DISPLAYCONFIG_PATH_INFO) -> bool {
        let alike = |other: &&DISPLAYCONFIG_PATH_INFO| is_active(other) && other.flags & VIRTUAL_MODE == 0;
        path.flags & VIRTUAL_MODE == 0
            && self.paths.iter().filter(alike).any(|other| !self.fits(other, &as_halves(other)))
    }

    /// A path to a connected monitor that `is_it`, from a source that shows nothing else.
    fn way_to(&self, is_it: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> bool) -> Option<usize> {
        let is_free = |path: &DISPLAYCONFIG_PATH_INFO| {
            !self.paths.iter().any(|other| is_active(other) && source(other) == source(path))
                // Windows takes one mode for each source.
                && !self.modes.iter().any(|mode| {
                    mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
                        && (mode.adapterId, mode.id) == source(path)
                })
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

/// The monitors on the desktop by their device paths, and where each is, if that's certain.
pub fn on_the_desktop() -> Result<Vec<(String, Option<Area>)>, Refused> {
    let config = query(QDC_ONLY_ACTIVE_PATHS)?;
    Ok(config.paths.iter().map(|path| (monitor_of(path), config.area(path).ok())).collect())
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
    let setup = Setup { area: place_among(setup.area, &config.areas()?), ..setup };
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
        let adapter = if id == 256 { SOFT } else { GPU };
        DISPLAYCONFIG_MODE_INFO { infoType: kind, id, adapterId: adapter, ..Default::default() }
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

    /// With these two numbers for its modes.
    fn numbered(path: DISPLAYCONFIG_PATH_INFO, (from, to): (u32, u32)) -> DISPLAYCONFIG_PATH_INFO {
        let mut path = path;
        path.sourceInfo.Anonymous.modeInfoIdx = from;
        path.targetInfo.Anonymous.modeInfoIdx = to;
        path
    }

    /// The virtual monitor on the left, listed between two real ones. One path of each
    /// kind: halves without the flag, as on GitHub's Windows Server; halves with it, as
    /// most are; and single numbers.
    fn desk() -> Config {
        let main = numbered(path(GPU, 0, 10, ACTIVE), (0x0000_ffff, 0x0002_0001));
        let made = numbered(path(SOFT, 0, 256, ACTIVE | VIRTUAL_MODE), (0x0003_ffff, 0x0004_ffff));
        let right = numbered(path(GPU, 1, 11, ACTIVE), (6, 5));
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

    /// A path's numbers, the modes they name, and where its monitor is.
    type Told = (Vec<u32>, Result<Named, Refused>, Result<Area, Refused>);

    /// All that Windows is told of each monitor: the path bit for bit, and what it names.
    fn told(config: &Config) -> Vec<Told> {
        let bits = |path: &DISPLAYCONFIG_PATH_INFO| {
            // SAFETY: a path is 18 plain numbers of 32 bits, with nothing between them.
            unsafe { std::mem::transmute::<DISPLAYCONFIG_PATH_INFO, [u32; 18]>(*path) }.to_vec()
        };
        config.paths.iter().map(|path| (bits(path), config.read(path), config.area(path))).collect()
    }

    /// The list of modes, by what each is of.
    fn listed(config: &Config) -> Vec<(i32, LUID, u32)> {
        config.modes.iter().map(|mode| (mode.infoType.0, mode.adapterId, mode.id)).collect()
    }

    #[test]
    fn only_that_monitor_goes_and_windows_is_told_the_same_of_the_others() {
        let desk = desk();
        let before = told(&desk);
        let (rest, setup) = desk.without(1).unwrap();
        assert_eq!(told(&rest), [before[0].clone(), before[2].clone()]);
        assert_eq!(listed(&rest), listed(&desk), "each mode keeps its place");
        assert_eq!(rest.read_as, desk.read_as);
        let was = Setup { area: area(-1920, 0, 1920, 1080), rotation: 1, refresh: (144, 1) };
        assert_eq!(setup, was);
        assert_eq!(told(&desk), before);
    }

    /// 0x0001ffff without the flag, on GitHub's Windows Server: once read as mode 131071.
    #[test]
    fn a_path_is_read_by_what_its_numbers_name() {
        let desk = desk();
        let read = |at: usize| desk.read(&desk.paths[at]);
        assert_eq!(read(0), Ok([Some(0), Some(1), Some(2)]), "halves without the flag");
        assert_eq!(read(1), Ok([Some(3), None, Some(4)]), "halves with it");
        assert_eq!(read(2), Ok([Some(6), None, Some(5)]), "single numbers");
        // The runner's own list, and this laptop's.
        let modes = vec![other_mode(2, 10), source_mode(GPU, 0, area(0, 0, 1024, 768)), other_mode(3, 10)];
        let config = Config { modes, ..Config::default() };
        for flags in [ACTIVE, ACTIVE | VIRTUAL_MODE] {
            let of = |numbers| config.read(&numbered(path(GPU, 0, 10, flags), numbers));
            assert_eq!(of((0x0001_ffff, 0x0000_ffff)), Ok([Some(1), None, Some(0)]));
            assert_eq!(of((0x0001_ffff, 0x0000_0002)), Ok([Some(1), Some(2), Some(0)]));
            assert_eq!(of((1, 0)), Ok([Some(1), None, Some(0)]));
            assert_eq!(of((NO_MODE, NO_MODE)), Ok([None; 3]));
        }
    }

    /// One monitor that can't be read for certain, ours or not, and all stay as they are.
    #[test]
    fn nothing_goes_or_comes_back_beside_a_path_that_makes_no_sense() {
        let numbers = [
            // Outside the list, in both ways.
            (0x0009_ffff, 0x0004_ffff),
            (131_071, 131_071),
            // A target's mode for a source, and another monitor's.
            (0x0002_ffff, 0x0004_ffff),
            (0x0006_0000, 0x0005_0000),
            // One half right, the other not, and one of each kind.
            (0x0000_ffff, 0x0002_0009),
            (0x0000_ffff, 2),
            // No word of where it is.
            (NO_MODE, NO_MODE),
        ];
        for bad in numbers {
            for flags in [ACTIVE, ACTIVE | VIRTUAL_MODE] {
                let mut desk = desk();
                desk.paths[0] = numbered(path(GPU, 0, 10, flags), bad);
                assert_eq!(desk.area(&desk.paths[0]), Err(Refused::Unclear), "{bad:x?} {flags}");
                assert_eq!(desk.without(1).err(), Some(Refused::Unclear), "{bad:x?} {flags}");
                // And so it is where that's asked before one comes back.
                assert_eq!(desk.areas(), Err(Refused::Unclear));
            }
        }
        let mut own = desk();
        own.paths[1] = numbered(own.paths[1], (NO_MODE, NO_MODE));
        assert_eq!(own.without(1).err(), Some(Refused::Unclear));
        // Two modes of one source, each named by one way of reading it.
        let twice =
            vec![source_mode(GPU, 0, area(0, 0, 800, 600)), source_mode(GPU, 0, area(9, 9, 800, 600))];
        let config = Config { modes: twice, ..Config::default() };
        assert_eq!(config.read(&numbered(path(GPU, 0, 10, ACTIVE), (1, NO_MODE))), Err(Refused::Unclear));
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
        // The same between two graphics cards.
        let mut over = desk();
        over.modes[6] = source_mode(GPU, 1, area(-1920, 0, 1920, 1080));
        assert_eq!(refused(&over, 1), Some(Refused::Copy));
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
        // Once it's gone, Windows doesn't list its modes either.
        rest.modes.truncate(3);
        rest.paths.truncate(1);
        let before = told(&rest);
        // The paths there could be: from a source that's in use, one to a monitor that
        // isn't connected, one from a source that has a mode already, and a free one.
        rest.paths.push(path(GPU, 0, 256, VIRTUAL_MODE));
        let mut gone = path(SOFT, 3, 256, VIRTUAL_MODE);
        gone.targetInfo.targetAvailable = false.into();
        rest.paths.push(gone);
        rest.modes.push(source_mode(SOFT, 1, setup.area));
        rest.paths.push(path(SOFT, 1, 256, VIRTUAL_MODE));
        rest.paths.push(path(SOFT, 2, 256, VIRTUAL_MODE));
        let at = rest.way_to(|path| path.targetInfo.id == 256).unwrap();
        assert_eq!(at, 4);
        assert_eq!(rest.way_to(|path| path.targetInfo.id == 12), None);

        let back = rest.with(at, Some(setup));
        assert_eq!(told(&back)[..1], before[..]);
        assert_eq!(listed(&back)[..4], listed(&rest)[..]);
        let made = back.paths[1];
        assert_eq!((back.paths.len(), source(&made)), (2, (SOFT, 2)));
        assert_eq!((made.flags, back.area(&made)), (ACTIVE | VIRTUAL_MODE, Ok(setup.area)));
        assert_eq!(back.read(&made), Ok([Some(4), None, None]), "Windows picks how the driver sends it");
        assert_eq!(mode_numbers(&made), (0x0004_ffff, NO_MODE), "a copy of none");
        assert_eq!(made.targetInfo.refreshRate.Numerator, 144);

        let anyhow = rest.with(at, None);
        assert_eq!((mode_numbers(&anyhow.paths[1]), anyhow.modes.len()), ((NO_MODE, NO_MODE), 4));
        assert_eq!(told(&anyhow)[..1], before[..]);
        // Without the flag it's as those on the desktop have it: halves here, and a single
        // number beside one that has that.
        rest.paths[at].flags = 0;
        let made = rest.with(at, Some(setup)).paths[1];
        assert_eq!((mode_numbers(&made), made.flags), ((0x0004_ffff, NO_MODE), ACTIVE));
        rest.paths[0] = numbered(rest.paths[0], (0, 2));
        let made = rest.with(at, Some(setup)).paths[1];
        assert_eq!((mode_numbers(&made), made.flags), ((4, NO_MODE), ACTIVE));
    }

    /// Asks only: nothing here may change the monitors of the PC it runs on.
    #[test]
    fn this_pcs_monitors_are_read_as_windows_has_them() {
        // A CI runner or a locked PC may have none.
        let Ok(monitors) = on_the_desktop() else { return };
        let config = query(QDC_ONLY_ACTIVE_PATHS).unwrap();
        // What to look at when a driver has yet another way.
        assert!(config.areas().is_ok(), "{:x?} {:x?}", told(&config), listed(&config));
        for (monitor, area) in &monitors {
            let area = area.expect("where a monitor is can be read");
            assert!(!monitor.is_empty() && area.width > 0 && area.height > 0);
            assert!(is_connected(monitor), "{monitor}");
            if area.is_main() {
                assert!(matches!(can_go(monitor), Err(Refused::Main | Refused::NotThere)));
            }
        }
        assert!(
            monitors.is_empty() || monitors.iter().any(|(_, area)| area.is_some_and(|area| area.is_main()))
        );
        assert!(!is_connected(r"\\?\DISPLAY#NOSUCH#1#{x}"));
        assert_eq!(can_go(r"\\?\DISPLAY#NOSUCH#1#{x}"), Err(Refused::NotThere));
        // As it was read, with nothing left out.
        assert_eq!(told(&config.only(is_active)), told(&config));
    }
}
