// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nectarlink_core::DeviceId;

use super::{MIRROR_SCREEN, Quality};
use crate::i18n::tr;

/// How long each verdict covers.
const STRETCH: Duration = Duration::from_secs(4);
/// Kept up this long (and this long since the last change) before stepping back up.
const UP_AFTER: Duration = Duration::from_secs(90);
/// The lowest step: 960 pixels at 2 Mbit/s.
const LOWEST: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// More than half of what arrived wasn't shown.
    Behind,
    /// Almost everything shown, with time to spare.
    Easy,
    Fine,
}

/// One stretch of shown and dropped pictures.
pub struct Window {
    since: Instant,
    shown: u32,
    skipped: u32,
    busy: Duration,
}

impl Window {
    pub fn new() -> Window {
        Window { since: Instant::now(), shown: 0, skipped: 0, busy: Duration::ZERO }
    }

    pub fn shown(&mut self, busy: Duration) {
        self.shown += 1;
        self.busy += busy;
    }

    pub fn skipped(&mut self) {
        self.skipped += 1;
    }

    /// A verdict once the stretch is over (and starts the next one).
    pub fn verdict(&mut self) -> Option<Verdict> {
        if self.since.elapsed() < STRETCH {
            return None;
        }
        let verdict = judge(self.shown, self.skipped, self.busy);
        *self = Window::new();
        Some(verdict)
    }
}

/// Behind when most pictures were dropped; easy when nearly none were and
/// each took under 8 ms (half of a 60 fps frame).
pub fn judge(shown: u32, skipped: u32, busy: Duration) -> Verdict {
    if skipped > 0 && skipped >= shown {
        return Verdict::Behind;
    }
    let per_frame = if shown > 0 { busy / shown } else { Duration::ZERO };
    if skipped * 20 <= shown && per_frame < Duration::from_millis(8) { Verdict::Easy } else { Verdict::Fine }
}

struct Device {
    level: u8,
    changed: Instant,
    easy_since: Option<Instant>,
}

static DEVICES: Mutex<Option<HashMap<DeviceId, Device>>> = Mutex::new(None);

/// The step `device` is on (0 = Balanced).
pub fn level(device: &DeviceId) -> u8 {
    DEVICES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(device))
        .map_or(0, |d| d.level)
}

/// What a verdict means for a device on `level`: a new level, or none.
pub fn next_level(level: u8, verdict: Verdict, easy_for: Duration, since_change: Duration) -> Option<u8> {
    match verdict {
        Verdict::Behind if level < LOWEST => Some(level + 1),
        Verdict::Easy if level > 0 && easy_for >= UP_AFTER && since_change >= UP_AFTER => Some(level - 1),
        _ => None,
    }
}

/// Takes a verdict on the phone's screen; restarts it at another step
/// when the verdict calls for one.
pub fn report(window: super::Window, verdict: Verdict) {
    if window.session != MIRROR_SCREEN
        || !matches!(crate::settings::mirror_quality(), Quality::Adaptive(_))
        || super::on_relay(&window.device)
        // Another step starts the stream again, which an iPhone's user would have to allow.
        || super::is_iphone(&window.device)
        // A monitor keeps its own pixels: another step would only start it over.
        || super::pc::is_monitor(&window)
        // Another size would split the recording.
        || super::is_recording(&window)
    {
        return;
    }
    let now = Instant::now();
    let change = {
        let mut devices = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
        let device = devices.get_or_insert_with(HashMap::new).entry(window.device).or_insert(Device {
            level: 0,
            changed: now,
            easy_since: None,
        });
        device.easy_since = match verdict {
            Verdict::Easy => Some(device.easy_since.unwrap_or(now)),
            _ => None,
        };
        let easy_for = device.easy_since.map_or(Duration::ZERO, |at| now - at);
        let next = next_level(device.level, verdict, easy_for, now - device.changed);
        if let Some(level) = next {
            device.level = level;
            device.changed = now;
            device.easy_since = None;
        }
        next.map(|level| (level, verdict))
    };
    let Some((level, verdict)) = change else { return };
    tracing::info!(level, ?verdict, "mirroring: adaptive quality changes step");
    let text = if verdict == Verdict::Behind {
        tr!("Mirror", "Lowering the picture so this PC keeps up")
    } else {
        tr!("Mirror", "This PC keeps up again: sharper picture")
    };
    super::set_notice(window, text);
    super::restart(window);
}
