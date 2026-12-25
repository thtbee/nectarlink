// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's graphics cards and their drivers, for a problem report. Garbled
//! or frozen mirroring and crashes in a driver often come down to these two
//! (#1560, #1561, #1603), and asking for them cost a round trip each time.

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
