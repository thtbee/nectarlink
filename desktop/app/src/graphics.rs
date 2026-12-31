// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's graphics cards and their drivers, for a problem report. Garbled
//! or frozen mirroring and crashes in a driver often come down to these two
//! (#1560, #1561, #1603), and asking for them cost a round trip each time.
//! And whether this run draws with the card at all (#1838).

use std::sync::OnceLock;

/// What draws the app's windows in this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawing {
    /// The graphics card, or on Windows its own renderer without one.
    Card,
    /// The processor: the card's driver gave nothing to draw with, and the app
    /// opened again for it (`core_stop`). Effects made with shaders stay empty.
    DriverFailed,
    /// The processor, as `QT_QUICK_BACKEND` asks.
    Asked,
}

static DRAWING: OnceLock<Drawing> = OnceLock::new();

/// Settles what draws the windows, before the first of them.
pub fn choose_drawing(driver_failed: bool) {
    let drawing = drawing_for(driver_failed, std::env::var("QT_QUICK_BACKEND").ok().as_deref());
    let _ = DRAWING.set(drawing);
    crate::bridge::native::ffi::choose_drawing(driver_failed);
    match drawing {
        Drawing::Card => {}
        Drawing::DriverFailed => {
            tracing::warn!("the graphics driver didn't work: the processor draws the windows in this run");
        }
        Drawing::Asked => tracing::info!("the processor draws the windows, as QT_QUICK_BACKEND asks"),
    }
}

/// Ours counts before Qt's variable: whatever that asks for didn't work.
fn drawing_for(driver_failed: bool, backend: Option<&str>) -> Drawing {
    match backend {
        _ if driver_failed => Drawing::DriverFailed,
        Some("software") => Drawing::Asked,
        _ => Drawing::Card,
    }
}

pub fn drawing() -> Drawing {
    DRAWING.get().copied().unwrap_or(Drawing::Card)
}

/// What a report says about it; nothing when the card draws.
pub fn for_report(drawing: Drawing) -> Option<&'static str> {
    match drawing {
        Drawing::Card => None,
        Drawing::DriverFailed => Some("processor, the graphics driver didn't work"),
        Drawing::Asked => Some("processor, asked for with QT_QUICK_BACKEND"),
    }
}

/// One line for each graphics card, such as
/// `AMD Radeon RX 7600, driver v32.0.21025.1024`. Empty when the system can't say.
pub fn cards() -> Vec<String> {
    let mut cards = Vec::new();
    for card in system_cards() {
        // Windows lists some cards more than once.
        if !card.is_empty() && !cards.contains(&card) && cards.len() < MAX_CARDS {
            cards.push(card);
        }
    }
    cards
}

const MAX_CARDS: usize = 4;

#[cfg(windows)]
fn system_cards() -> Vec<String> {
    crate::platform::h264::graphics_cards()
}

#[cfg(target_os = "linux")]
fn system_cards() -> Vec<String> {
    crate::platform::video_probe::graphics_cards()
}

/// A Mac's follow from its model and macOS, which the report has.
#[cfg(not(any(windows, target_os = "linux")))]
fn system_cards() -> Vec<String> {
    Vec::new()
}

/// `name, driver vX`. The `v` keeps a version such as 30.0.101.19 from being
/// hidden as a network address when a phone's report carries this line.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(crate) fn card(name: &str, driver: Option<&str>) -> String {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    match driver {
        Some(driver) if !name.is_empty() => format!("{name}, driver v{driver}"),
        _ => name,
    }
}

/// A driver's version from DXGI, four numbers in one, as Device Manager shows it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn driver_version(version: i64) -> String {
    let [a, b, c, d] = [48, 32, 16, 0].map(|shift| (version as u64 >> shift) as u16);
    format!("{a}.{b}.{c}.{d}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_driver_that_failed_counts_before_what_was_asked_for() {
        for backend in [None, Some("software"), Some("rhi"), Some("")] {
            assert_eq!(drawing_for(true, backend), Drawing::DriverFailed);
        }
        assert_eq!(drawing_for(false, Some("software")), Drawing::Asked);
        assert_eq!(drawing_for(false, Some("rhi")), Drawing::Card);
        assert_eq!(drawing_for(false, None), Drawing::Card);
    }

    #[test]
    fn a_driver_version_reads_as_in_device_manager() {
        let version = (32_i64 << 48) | (15 << 16) | 6094;
        assert_eq!(driver_version(version), "32.0.15.6094");
    }

    #[test]
    fn a_card_is_its_name_and_driver_on_one_line() {
        assert_eq!(card("AMD Radeon\tRX 7600 \n", Some("1.2.3.4")), "AMD Radeon RX 7600, driver v1.2.3.4");
        assert_eq!(card("Intel(R) Iris(R) Xe Graphics", None), "Intel(R) Iris(R) Xe Graphics");
        assert_eq!(card(" ", Some("1")), "");
        assert!(card(&"x".repeat(500), Some("1.2.3.4")).len() <= 200, "what a report's value may hold");
    }

    #[test]
    fn this_pcs_cards_are_short_lines() {
        let cards = cards();
        assert!(cards.len() <= MAX_CARDS);
        for card in &cards {
            assert!(!card.is_empty() && card.len() <= 200 && !card.contains('\n'), "{card:?}");
        }
    }
}
