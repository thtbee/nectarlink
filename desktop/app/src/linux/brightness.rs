// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::path::Path;

use nectarlink_core::PcBacklight;
use nectarlink_desktop_logic::brightness::{Backlight, backlights};

const BACKLIGHTS: &str = "/sys/class/backlight";

fn read() -> Vec<Backlight> {
    backlights(Path::new(BACKLIGHTS))
}

pub fn displays() -> Vec<PcBacklight> {
    read()
        .into_iter()
        .map(|light| PcBacklight {
            brightness: light.levels.percent(),
            built_in: light.built_in,
            name: String::new(),
            id: light.name,
        })
        .collect()
}

pub fn set(id: &str, percent: u8) -> Result<(), String> {
    let light = read().into_iter().find(|light| light.name == id).ok_or("no such backlight")?;
    let level = light.levels.at(percent);
    super::non_tokio(|| {
        super::system_bus()
            .and_then(|bus| {
                bus.call_method(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1/session/auto",
                    Some("org.freedesktop.login1.Session"),
                    "SetBrightness",
                    &("backlight", light.name.as_str(), level),
                )
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

pub fn forget() {}
