// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Battery alerts: a Windows notification when a phone's battery runs low,
//! and when it's fully charged. Once each, until the battery has moved on.
//! A phone with its own charging limits on (#1219) sends them, and those
//! levels are used instead of this PC's.

use crate::i18n::tr;
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use nectarlink_core::{Battery, DeviceId, NodeEvent};

use crate::{
    core_host,
    platform::toast::{self, Toast},
};

/// The toast "device" for battery alerts; their key is the phone's ID.
pub const TOAST_GROUP: &str = "battery";
/// A low alert comes again only after charging or climbing this far past
/// the low level.
const RECOVERY: u8 = 10;

static ENABLED: AtomicBool = AtomicBool::new(true);
static WATCHES: Mutex<Option<HashMap<DeviceId, Watch>>> = Mutex::new(None);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alert {
    Low(u8),
    Full(u8),
}

/// What a phone has been told about already.
#[derive(Debug, Default)]
struct Watch {
    told_low: bool,
    told_full: bool,
    /// The first report after connecting only sets the scene: a phone that
    /// was already low or full when it connected isn't news.
    seen: bool,
}

impl Watch {
    fn update(&mut self, battery: &Battery, low_at: u8, full_target: u8) -> Option<Alert> {
        let power = battery.charging || battery.plugged.is_some();
        let low = !power && battery.level <= low_at;
        let full = power && battery.level >= full_target;
        if power || battery.level >= low_at.saturating_add(RECOVERY) {
            self.told_low = false;
        }
        if !power || battery.level < full_target {
            self.told_full = false;
        }
        let first = !self.seen;
        self.seen = true;
        if low && !self.told_low {
            self.told_low = true;
            // Low is worth saying even right after connecting.
            Some(Alert::Low(battery.level))
        } else if full && !self.told_full {
            self.told_full = true;
            (!first).then_some(Alert::Full(battery.level))
        } else {
            None
        }
    }
}

/// The levels to alert at for this report, low then full: the phone's own
/// limits where it sent them, else this PC's settings.
fn levels(battery: &Battery, low_at: u8, full_target: u8) -> (u8, u8) {
    (battery.plug_in_at.unwrap_or(low_at), battery.unplug_at.unwrap_or(full_target))
}

/// The toast's title and text. An alert at the phone's own limit says what to
/// do, as the phone itself does.
fn texts(alert: Alert, battery: &Battery, name: &str) -> (String, String) {
    match alert {
        Alert::Low(level) if battery.plug_in_at.is_some() => {
            (tr!("Battery", "%1 is at %2%", name, level), tr!("Battery", "Plug it in soon."))
        }
        Alert::Low(level) => {
            (tr!("Battery", "%1's battery is low", name), tr!("Battery", "%1% left. Charge it soon.", level))
        }
        Alert::Full(level) if battery.unplug_at.is_some() => (
            tr!("Battery", "%1 reached %2%", name, level),
            tr!("Battery", "Unplug it to protect the battery."),
        ),
        Alert::Full(level) if level >= 100 => {
            (tr!("Battery", "%1 is fully charged", name), tr!("Battery", "You can unplug it."))
        }
        Alert::Full(level) => {
            (tr!("Battery", "%1 has reached %2% charge", name, level), tr!("Battery", "You can unplug it."))
        }
    }
}

pub fn on_event(event: &NodeEvent) {
    let NodeEvent::Battery { device, battery } = event else { return };
    let (low_at, full_target) =
        levels(battery, crate::settings::battery_low_threshold(), crate::settings::battery_full_threshold());
    let alert = {
        let mut watches = WATCHES.lock().unwrap_or_else(|e| e.into_inner());
        watches.get_or_insert_default().entry(*device).or_default().update(battery, low_at, full_target)
    };
    let Some(alert) = alert else { return };
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let name =
        core_host::host().hub.read(|s| s.name_of(device)).unwrap_or_else(|| tr!("Battery", "Your phone"));
    let (title, body) = texts(alert, battery, &name);
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: device.to_string(),
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(level: u8, charging: bool) -> Battery {
        Battery {
            level,
            charging,
            plugged: None,
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        }
    }

    #[test]
    fn low_is_told_once_until_it_recovers() {
        let mut w = Watch::default();
        assert_eq!(w.update(&at(40, false), 15, 100), None);
        assert_eq!(w.update(&at(15, false), 15, 100), Some(Alert::Low(15)));
        assert_eq!(w.update(&at(12, false), 15, 100), None);
        // Plugged in, then out again while still low: worth saying again.
        assert_eq!(w.update(&at(13, true), 15, 100), None);
        assert_eq!(w.update(&at(13, false), 15, 100), Some(Alert::Low(13)));
        // Bouncing around the line doesn't repeat it.
        assert_eq!(w.update(&at(16, false), 15, 100), None);
        assert_eq!(w.update(&at(15, false), 15, 100), None);
        assert_eq!(w.update(&at(30, false), 15, 100), None);
        assert_eq!(w.update(&at(14, false), 15, 100), Some(Alert::Low(14)));
    }

    #[test]
    fn low_follows_the_chosen_level() {
        let mut w = Watch::default();
        assert_eq!(w.update(&at(12, false), 5, 100), None);
        assert_eq!(w.update(&at(6, false), 5, 100), None);
        assert_eq!(w.update(&at(5, false), 5, 100), Some(Alert::Low(5)));
        // Recovered only 10 points above the chosen level.
        assert_eq!(w.update(&at(14, false), 5, 100), None);
        assert_eq!(w.update(&at(5, false), 5, 100), None);
        assert_eq!(w.update(&at(15, false), 5, 100), None);
        assert_eq!(w.update(&at(4, false), 5, 100), Some(Alert::Low(4)));
    }

    #[test]
    fn low_is_told_right_after_connecting() {
        assert_eq!(Watch::default().update(&at(9, false), 15, 100), Some(Alert::Low(9)));
    }

    #[test]
    fn full_is_told_when_it_gets_there() {
        let mut w = Watch::default();
        assert_eq!(w.update(&at(99, true), 15, 100), None);
        assert_eq!(w.update(&at(100, true), 15, 100), Some(Alert::Full(100)));
        assert_eq!(w.update(&at(100, true), 15, 100), None);
        assert_eq!(w.update(&at(100, false), 15, 100), None);
        assert_eq!(w.update(&at(100, true), 15, 100), Some(Alert::Full(100)));
        // Already full when it connected: not news.
        assert_eq!(Watch::default().update(&at(100, true), 15, 100), None);
    }

    #[test]
    fn full_respects_protect_battery_threshold() {
        let mut w = Watch::default();
        assert_eq!(w.update(&at(79, true), 15, 80), None);
        assert_eq!(w.update(&at(80, true), 15, 80), Some(Alert::Full(80)));
        assert_eq!(w.update(&at(80, true), 15, 80), None);
        assert_eq!(w.update(&at(80, false), 15, 80), None);
        assert_eq!(w.update(&at(80, true), 15, 80), Some(Alert::Full(80)));
    }

    fn with_limits(level: u8, charging: bool, unplug_at: Option<u8>, plug_in_at: Option<u8>) -> Battery {
        Battery { unplug_at, plug_in_at, ..at(level, charging) }
    }

    #[test]
    fn a_phones_own_limits_win_over_this_pcs_levels() {
        // This PC alerts at 15% and 100%; the phone asked for 20% and 80%.
        assert_eq!(levels(&with_limits(50, false, Some(80), Some(20)), 15, 100), (20, 80));
        // Only an upper limit: the PC's low level stays.
        assert_eq!(levels(&with_limits(50, false, Some(85), None), 15, 100), (15, 85));
        // An older phone, or one with its limits off, sends none.
        assert_eq!(levels(&at(50, false), 15, 100), (15, 100));
    }

    #[test]
    fn alerts_come_at_the_phones_limits_once() {
        let mut w = Watch::default();
        let report = |level, charging| with_limits(level, charging, Some(80), Some(20));
        let mut update = |b: Battery| {
            let (low_at, full_at) = levels(&b, 15, 100);
            w.update(&b, low_at, full_at)
        };
        assert_eq!(update(report(70, true)), None);
        assert_eq!(update(report(80, true)), Some(Alert::Full(80)));
        assert_eq!(update(report(81, true)), None);
        assert_eq!(update(report(81, false)), None);
        assert_eq!(update(report(21, false)), None);
        assert_eq!(update(report(20, false)), Some(Alert::Low(20)));
        assert_eq!(update(report(19, false)), None);
    }

    #[test]
    fn alerts_at_the_phones_limits_say_what_to_do() {
        let limits = with_limits(80, true, Some(80), Some(20));
        assert_eq!(
            texts(Alert::Full(80), &limits, "Pixel"),
            ("Pixel reached 80%".to_string(), "Unplug it to protect the battery.".to_string())
        );
        assert_eq!(
            texts(Alert::Low(20), &limits, "Pixel"),
            ("Pixel is at 20%".to_string(), "Plug it in soon.".to_string())
        );
        // Without the phone's limits, the PC's own wording stays.
        assert_eq!(texts(Alert::Full(100), &at(100, true), "Pixel").0, "Pixel is fully charged");
        assert_eq!(texts(Alert::Low(15), &at(15, false), "Pixel").0, "Pixel's battery is low");
    }

    #[test]
    fn full_alerts_when_holding_at_protect_threshold_while_plugged() {
        let mut w = Watch::default();
        let mut b = at(80, false);
        b.plugged = Some("ac".into());
        // First report after connect doesn't alert if already 80
        assert_eq!(w.update(&b, 15, 80), None);
        // Level dips to 79 and back up to 80 while still plugged
        b.level = 79;
        assert_eq!(w.update(&b, 15, 80), None);
        b.level = 80;
        assert_eq!(w.update(&b, 15, 80), Some(Alert::Full(80)));
    }
}
