// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The brightness of a PC's screens: levels to percent and back, Linux's
//! backlights, and what a slow monitor said last.

use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

/// A screen's own levels: the lowest and highest it may be set to, and where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Levels {
    pub min: u32,
    pub max: u32,
    pub current: u32,
}

impl Levels {
    /// `None` for a screen with nothing to set.
    pub fn new(min: u32, current: u32, max: u32) -> Option<Self> {
        (min < max).then(|| Levels { min, max, current: current.clamp(min, max) })
    }

    /// Where it is, `0..=100`.
    pub fn percent(self) -> u8 {
        let span = u64::from(self.max - self.min);
        ((u64::from(self.current - self.min) * 100 + span / 2) / span) as u8
    }

    /// The level nearest to `percent`.
    pub fn at(self, percent: u8) -> u32 {
        let span = u64::from(self.max - self.min);
        self.min + ((span * u64::from(percent.min(100)) + 50) / 100) as u32
    }
}

/// One of Linux's backlights, by its name in sysfs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backlight {
    pub name: String,
    pub built_in: bool,
    pub levels: Levels,
}

/// The least of a `raw` backlight's levels that's still used, 1 % of the highest:
/// it counts in the hardware's own steps, of which the first ones are often black.
fn least_raw(max: u32) -> u32 {
    max.div_ceil(100)
}

/// The backlights in `dir` (`/sys/class/backlight`). A laptop's panel can have
/// several, for the same screen: only one is taken, in the order the kernel
/// recommends, `firmware`, `platform`, then `raw`. It comes first, before the
/// external monitors of the `ddcci` driver.
pub fn backlights(dir: &Path) -> Vec<Backlight> {
    let mut panel: Option<(u8, Backlight)> = None;
    let mut found = Vec::new();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    for name in names {
        let read = |file: &str| std::fs::read_to_string(dir.join(&name).join(file)).ok();
        let number = |file: &str| read(file)?.trim().parse::<u32>().ok();
        let rank = match read("type").as_deref().map(str::trim) {
            Some("firmware") => 0,
            Some("platform") => 1,
            _ => 2,
        };
        let (Some(current), Some(max)) = (number("brightness"), number("max_brightness")) else { continue };
        let min = if rank == 2 { least_raw(max) } else { 0 };
        let Some(levels) = Levels::new(min, current, max) else { continue };
        let built_in = !name.starts_with("ddcci");
        let light = Backlight { name, built_in, levels };
        if !built_in {
            found.push(light);
        } else if panel.as_ref().is_none_or(|(best, _)| rank < *best) {
            panel = Some((rank, light));
        }
    }
    panel.into_iter().map(|(_, light)| light).chain(found).collect()
}

/// How long what a monitor said counts.
const KEEP: Duration = Duration::from_secs(30);

/// What each monitor said last: asking one takes a while, and it says nothing of
/// a change made with its own buttons. `None` for one that doesn't answer.
#[derive(Debug, Default)]
pub struct Said(BTreeMap<String, (Instant, Option<Levels>)>);

impl Said {
    pub const fn new() -> Self {
        Said(BTreeMap::new())
    }

    /// What `id` said, or says now to `ask` when that was a while ago.
    pub fn get(&mut self, id: &str, now: Instant, ask: impl FnOnce() -> Option<Levels>) -> Option<Levels> {
        if let Some((at, levels)) = self.0.get(id)
            && now.duration_since(*at) < KEEP
        {
            return *levels;
        }
        let levels = ask();
        self.0.insert(id.to_owned(), (now, levels));
        levels
    }

    /// `id` was set to `current`.
    pub fn set(&mut self, id: &str, current: u32) {
        if let Some((_, Some(levels))) = self.0.get_mut(id) {
            levels.current = current.clamp(levels.min, levels.max);
        }
    }

    /// Every monitor is asked again.
    pub fn forget(&mut self) {
        self.0.clear();
    }

    /// Forgets the monitors that aren't among `ids`.
    pub fn retain(&mut self, ids: &[String]) {
        self.0.retain(|id, _| ids.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_go_to_percent_and_back() {
        let ddc = Levels::new(0, 35, 100).unwrap();
        assert_eq!((ddc.percent(), ddc.at(80)), (35, 80));
        let intel = Levels::new(1, 19_393, 19_393).unwrap();
        assert_eq!((intel.percent(), intel.at(0), intel.at(100)), (100, 1, 19_393));
        for percent in 0..=100 {
            let set = Levels { current: intel.at(percent), ..intel };
            assert_eq!(set.percent(), percent);
        }
        assert_eq!(Levels::new(10, 5, 60).unwrap().percent(), 0, "below its own least");
        assert_eq!(Levels::new(0, u32::MAX, u32::MAX).unwrap().percent(), 100);
        assert_eq!(Levels::new(0, 0, u32::MAX).unwrap().at(200), u32::MAX);
        assert_eq!(Levels::new(0, 0, 0), None);
    }

    fn backlight(dir: &Path, name: &str, kind: &str, current: &str, max: &str) {
        let at = dir.join(name);
        std::fs::create_dir(&at).unwrap();
        for (file, value) in [("type", kind), ("brightness", current), ("max_brightness", max)] {
            std::fs::write(at.join(file), format!("{value}\n")).unwrap();
        }
    }

    #[test]
    fn a_laptops_panel_is_listed_once_beside_its_monitors() {
        let dir = tempfile::tempdir().unwrap();
        assert!(backlights(&dir.path().join("none")).is_empty());
        backlight(dir.path(), "intel_backlight", "raw", "600", "1200");
        backlight(dir.path(), "ddcci5", "raw", "40", "100");
        let names = |lights: &[Backlight]| -> Vec<(String, bool)> {
            lights.iter().map(|l| (l.name.clone(), l.built_in)).collect()
        };
        let found = backlights(dir.path());
        assert_eq!(names(&found), [("intel_backlight".to_owned(), true), ("ddcci5".to_owned(), false)]);
        assert_eq!((found[0].levels.min, found[0].levels.percent()), (12, 49));
        assert_eq!((found[1].levels.min, found[1].levels.percent()), (1, 39));

        backlight(dir.path(), "acpi_video0", "firmware", "0", "15");
        backlight(dir.path(), "broken", "firmware", "", "15");
        let found = backlights(dir.path());
        assert_eq!(names(&found), [("acpi_video0".to_owned(), true), ("ddcci5".to_owned(), false)]);
        assert_eq!(found[0].levels, Levels { min: 0, max: 15, current: 0 });
    }

    #[test]
    fn a_raw_backlight_is_never_set_below_one_percent_of_its_highest() {
        let dir = tempfile::tempdir().unwrap();
        backlight(dir.path(), "intel_backlight", "raw", "19393", "19393");
        let panel = backlights(dir.path()).remove(0);
        assert_eq!((panel.levels.at(0), panel.levels.at(1), panel.levels.at(100)), (194, 386, 19_393));
        // Turned lower on the PC itself: shown as the lowest.
        std::fs::write(dir.path().join("intel_backlight/brightness"), "1\n").unwrap();
        assert_eq!(backlights(dir.path())[0].levels.percent(), 0);
        // Few steps: the first one stays in use, and is never off.
        for (max, least) in [("7", 1), ("100", 1), ("255", 3)] {
            std::fs::write(dir.path().join("intel_backlight/max_brightness"), max).unwrap();
            assert_eq!(backlights(dir.path())[0].levels.at(0), least);
        }
    }

    #[test]
    fn a_monitor_is_asked_again_only_after_a_while() {
        let start = Instant::now();
        let mut said = Said::new();
        let levels = |current| Levels::new(0, current, 100);
        assert_eq!(said.get("a", start, || levels(40)), levels(40));
        assert_eq!(said.get("b", start, || None), None);
        let soon = start + KEEP / 2;
        assert_eq!(said.get("a", soon, || panic!("asked again")), levels(40));
        assert_eq!(said.get("b", soon, || panic!("asked again")), None);
        said.set("a", 70);
        said.set("b", 70);
        assert_eq!(said.get("a", soon, || panic!("asked again")), levels(70));
        assert_eq!(said.get("a", start + KEEP, || levels(10)), levels(10));
        said.retain(&["b".to_owned()]);
        assert_eq!(said.get("a", start + KEEP, || levels(20)), levels(20));
        said.forget();
        assert_eq!(said.get("b", soon, || levels(1)), levels(1));
    }
}
