// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's Wi-Fi and Bluetooth radios, for phones (#636): whether each is
//! on, and turning them on or off, through `Windows.Devices.Radios` (the
//! same switches as Windows' quick settings and airplane mode).

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};

fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync()
        .and_then(|op| op.join())
        .map(|list| list.into_iter().collect())
        .unwrap_or_default()
}

/// Whether a radio of `kind` is on: `None` with no such radio, or one whose
/// state Windows doesn't know.
fn state_of(radios: &[Radio], kind: RadioKind) -> Option<bool> {
    let states: Vec<RadioState> =
        radios.iter().filter(|r| r.Kind().is_ok_and(|k| k == kind)).filter_map(|r| r.State().ok()).collect();
    if states.is_empty() {
        return None;
    }
    if states.contains(&RadioState::On) {
        return Some(true);
    }
    // Off, or Disabled: off in hardware or by airplane mode.
    states.iter().any(|s| *s == RadioState::Off || *s == RadioState::Disabled).then_some(false)
}

/// Whether Wi-Fi and Bluetooth are on, each `None` where this PC has no such
/// radio. Blocks a moment.
pub fn read() -> (Option<bool>, Option<bool>) {
    // The radios' factory is cached for the whole run: its apartment must
    // outlive it (#1099). Taking COM down after each read crashed the app.
    super::keep_mta();
    let radios = radios();
    (state_of(&radios, RadioKind::WiFi), state_of(&radios, RadioKind::Bluetooth))
}

/// Whether this PC has a radio NectarLink can report.
pub fn available() -> bool {
    let (wifi, bluetooth) = read();
    wifi.is_some() || bluetooth.is_some()
}

/// Turns Wi-Fi and/or Bluetooth on or off. Blocks a moment.
pub fn set(wifi: Option<bool>, bluetooth: Option<bool>) -> Result<(), String> {
    super::keep_mta();
    let access = Radio::RequestAccessAsync().and_then(|op| op.join()).map_err(|e| e.to_string())?;
    if access != RadioAccessStatus::Allowed {
        return Err(format!("Windows doesn't let apps switch radios ({access:?})"));
    }
    let radios = radios();
    for (kind, on) in [(RadioKind::WiFi, wifi), (RadioKind::Bluetooth, bluetooth)] {
        let Some(on) = on else { continue };
        let mut found = false;
        for radio in radios.iter().filter(|r| r.Kind().is_ok_and(|k| k == kind)) {
            found = true;
            let target = if on { RadioState::On } else { RadioState::Off };
            let status = radio.SetStateAsync(target).and_then(|op| op.join()).map_err(|e| e.to_string())?;
            if status != RadioAccessStatus::Allowed {
                return Err(format!("Windows refused switching the radio ({status:?})"));
            }
        }
        if !found {
            return Err("this PC has no such radio".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Reads this PC's radios through Windows; a PC without any gets `None`s.
    #[test]
    fn reads_this_pcs_radios() {
        let (wifi, bluetooth) = super::read();
        eprintln!("wifi {wifi:?} bluetooth {bluetooth:?}");
        assert_eq!(super::available(), wifi.is_some() || bluetooth.is_some());
    }

    /// A thread that sets COM up and takes it down around its own work can't
    /// end the apartment under the radios' cached factory (#1099): reads on
    /// threads that come and go keep working.
    #[test]
    #[allow(unsafe_code)]
    fn reads_survive_threads_taking_com_down() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        let first = super::read();
        for _ in 0..3 {
            let again = std::thread::spawn(|| {
                // SAFETY: balanced on the same thread when it succeeded.
                let ours = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let read = super::read();
                if ours {
                    // SAFETY: pairs with the successful CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
                read
            })
            .join()
            .expect("the read doesn't panic");
            assert_eq!(again.0.is_some(), first.0.is_some());
            assert_eq!(again.1.is_some(), first.1.is_some());
        }
    }
}
