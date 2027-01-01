// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A virtual monitor of this PC that another PC shows (#1808): it leaves the
//! desktop a while after that PC stopped, so no window or cursor ends up where
//! nobody sees it, and is back in its place once it's asked for again. This has
//! which monitors those are and when they go; [`windows`] tells Windows.

use std::time::Duration;

use serde::{Deserialize, Serialize};

#[cfg(windows)]
pub mod windows;

/// How long nobody looks before it goes: a dropped connection is back by then,
/// and so is a laptop whose lid was closed for a moment.
pub const GOES_AFTER: Duration = Duration::from_secs(30);
/// The same after NectarLink started, when the other PC has yet to connect.
pub const AFTER_A_START: Duration = Duration::from_secs(120);
/// The longest one look may count for. More than that was sleep.
const LOOK_AT_MOST: Duration = Duration::from_secs(5);

/// Where a monitor is on the desktop, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    fn right(&self) -> i64 {
        i64::from(self.left) + i64::from(self.width)
    }

    fn bottom(&self) -> i64 {
        i64::from(self.top) + i64::from(self.height)
    }

    fn overlaps(&self, other: &Area) -> bool {
        i64::from(self.left) < other.right()
            && i64::from(other.left) < self.right()
            && i64::from(self.top) < other.bottom()
            && i64::from(other.top) < self.bottom()
    }

    /// Side by side, or corner to corner: Windows takes both.
    fn touches(&self, other: &Area) -> bool {
        !self.overlaps(other)
            && i64::from(self.left) <= other.right()
            && i64::from(other.left) <= self.right()
            && i64::from(self.top) <= other.bottom()
            && i64::from(other.top) <= self.bottom()
    }

    /// The main monitor is where the desktop's coordinates start.
    pub fn is_main(&self) -> bool {
        (self.left, self.top) == (0, 0)
    }
}

/// Whether each of `areas` can be reached from any other. Windows moves monitors
/// together that aren't, and nobody asked for that.
pub fn hold_together(areas: &[Area]) -> bool {
    let mut reached = vec![false; areas.len()];
    let mut next: Vec<usize> = (0..areas.len().min(1)).collect();
    while let Some(at) = next.pop() {
        if !std::mem::replace(&mut reached[at], true) {
            next.extend(
                (0..areas.len()).filter(|&other| !reached[other] && areas[at].touches(&areas[other])),
            );
        }
    }
    reached.into_iter().all(|reached| reached)
}

/// Where a monitor that was at `was` goes among `others`: back there, or if they
/// were moved into that place or away from it, to the right of all.
pub fn place_among(was: Area, others: &[Area]) -> Area {
    let fits = others.iter().all(|other| !was.overlaps(other)) && others.iter().any(|o| was.touches(o));
    let Some(last) = others.iter().max_by_key(|other| other.right()).filter(|_| !fits) else { return was };
    let left = i32::try_from(last.right()).unwrap_or(was.left);
    Area { left, top: last.top, ..was }
}

/// Which of a driver's resolutions (`sizes`, width and height) a monitor gets for a phone that
/// shows it at `wanted`, and whether it's turned for that, as for a phone held upright. The
/// shape comes first, for the least black beside it, then how large things are on it.
pub fn best_size(sizes: &[(u32, u32)], wanted: (u32, u32)) -> Option<((u32, u32), bool)> {
    let (width, height) = (f64::from(wanted.0.max(1)), f64::from(wanted.1.max(1)));
    let unlike = |&((w, h), turned): &((u32, u32), bool)| {
        let (w, h) = if turned { (f64::from(h), f64::from(w)) } else { (f64::from(w), f64::from(h)) };
        let shape = ((w / h) / (width / height)).ln().abs();
        let area = ((w * h) / (width * height)).ln().abs();
        // Shapes within 2% look the same.
        ((shape * 50.0).round() as i64, (area * 1000.0).round() as i64, turned)
    };
    let usable = sizes.iter().copied().filter(|&(w, h)| w > 0 && h > 0);
    usable.flat_map(|size| [(size, false), (size, true)]).min_by_key(unlike)
}

/// How a monitor is set up, to have it the same again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub area: Area,
    /// `DISPLAYCONFIG_ROTATION`.
    pub rotation: i32,
    /// Pictures a second, as a fraction.
    pub refresh: (u32, u32),
}

/// A virtual monitor that another PC showed as its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    /// Its device path: the same after a restart, and no other monitor's.
    pub monitor: String,
    #[serde(default)]
    pub name: Option<String>,
    /// How it was when it was taken off the desktop. `None` while it's there.
    #[serde(default)]
    pub away: Option<Setup>,
    /// What other devices know it by, also after it went and came back.
    #[serde(skip)]
    pub id: u32,
    /// Windows' own ID for it, another one each time it's back.
    #[serde(skip)]
    pub now: u32,
}

/// All of them, as they're kept on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extras {
    list: Vec<Extra>,
    /// How long nobody has looked.
    #[serde(skip)]
    quiet: Duration,
    /// NectarLink has just started, and nobody looked since.
    #[serde(skip)]
    started: bool,
}

impl Extras {
    pub const fn new() -> Self {
        Extras { list: Vec::new(), quiet: Duration::ZERO, started: false }
    }

    /// What was kept when NectarLink last ran. What can't be read is as good as nothing:
    /// no monitor is touched then.
    pub fn load(kept: &str) -> Self {
        let extras: Extras = serde_json::from_str(kept).unwrap_or_default();
        Extras { started: true, ..extras }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Another PC shows `monitor`, which Windows calls `now`.
    pub fn used(&mut self, monitor: &str, name: Option<String>, now: u32) {
        (self.quiet, self.started) = (Duration::ZERO, false);
        match self.list.iter_mut().find(|extra| extra.monitor == monitor) {
            // Seen on the desktop, so it's there, whoever brought it back.
            Some(extra) if extra.now == now => (extra.name, extra.away) = (name, None),
            Some(extra) => (extra.name, extra.away, extra.id, extra.now) = (name, None, now, now),
            None => self.list.push(Extra { monitor: monitor.into(), name, away: None, id: now, now }),
        }
    }

    /// Another look, `passed` after the last. `may_go`: nobody sees this PC's screen, and
    /// the monitors can be changed. Whether those that are here have to go now.
    pub fn look(&mut self, passed: Duration, may_go: bool) -> bool {
        self.quiet = if may_go { self.quiet + passed.min(LOOK_AT_MOST) } else { Duration::ZERO };
        self.any_here() && self.quiet >= if self.started { AFTER_A_START } else { GOES_AFTER }
    }

    /// Whether one is on the desktop, that goes once nobody looks.
    pub fn any_here(&self) -> bool {
        self.list.iter().any(|extra| extra.away.is_none())
    }

    pub fn here(&self) -> Vec<String> {
        self.list.iter().filter(|extra| extra.away.is_none()).map(|extra| extra.monitor.clone()).collect()
    }

    pub fn away(&self) -> Vec<Extra> {
        self.list.iter().filter(|extra| extra.away.is_some()).cloned().collect()
    }

    /// `monitor` leaves the desktop, where it was `setup`.
    pub fn goes(&mut self, monitor: &str, setup: Setup) {
        if let Some(extra) = self.list.iter_mut().find(|extra| extra.monitor == monitor) {
            extra.away = Some(setup);
        }
    }

    /// `monitor` is on the desktop again, where Windows calls it `now`.
    pub fn is_back(&mut self, monitor: &str, now: u32) {
        (self.quiet, self.started) = (Duration::ZERO, false);
        if let Some(extra) = self.list.iter_mut().find(|extra| extra.monitor == monitor) {
            (extra.away, extra.now) = (None, now);
        }
    }

    /// `monitor` couldn't go just now: it's still there, and is looked at again after
    /// as long as before.
    pub fn stays_for_now(&mut self, monitor: &str) {
        self.quiet = Duration::ZERO;
        if let Some(extra) = self.list.iter_mut().find(|extra| extra.monitor == monitor) {
            extra.away = None;
        }
    }

    /// Leaves `monitor` to its user from now on, until another PC shows it again.
    pub fn forget(&mut self, monitor: &str) {
        self.list.retain(|extra| extra.monitor != monitor);
    }

    pub fn with_id(&self, id: u32) -> Option<&Extra> {
        self.list.iter().find(|extra| extra.id == id)
    }

    /// What other devices know the monitor by that Windows calls `now`.
    pub fn id_of(&self, now: u32) -> u32 {
        self.list.iter().find(|extra| extra.away.is_none() && extra.now == now).map_or(now, |extra| extra.id)
    }

    /// Has every ID stand for one monitor only: `taken` are Windows' own of those that are
    /// on the desktop. One from before a restart is gone, and Windows may use it again.
    pub fn sort_out_ids(&mut self, taken: &[u32]) {
        for at in 0..self.list.len() {
            let Extra { id, now, ref away, .. } = self.list[at];
            let own = away.is_none().then_some(now);
            let used = |id: u32| {
                taken.iter().any(|&other| other == id && Some(other) != own)
                    || self.list[..at].iter().any(|extra| extra.id == id)
            };
            if id == 0 || used(id) {
                // Windows counts from below.
                let free = (0..=u32::MAX).rev().find(|&id| !used(id) && !taken.contains(&id));
                self.list[at].id = free.unwrap_or(id);
            }
        }
    }
}

#[cfg(test)]
mod tests;
