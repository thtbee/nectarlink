// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The brightness of this PC's screens, for a phone (`pc.backlights`).
//!
//! A laptop's own panel is set through WMI (`WmiMonitorBrightness`), external
//! monitors through DDC/CI. A monitor answers slowly, so what it said is kept
//! for a while ([`Said`]). One that can't be told from another it mirrors is
//! left out, so the wrong one is never set.

#![allow(unsafe_code)]

use std::{sync::Mutex, time::Instant};

use nectarlink_core::PcBacklight;
use nectarlink_desktop_logic::brightness::{Levels, Said};
use windows::{
    Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::HANDLE,
        Graphics::Gdi::HMONITOR,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
            },
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            Variant::VARIANT,
            Wmi::{
                IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
            },
        },
    },
    core::{BSTR, PCWSTR, w},
};

use super::displays;

/// How long WMI may take for each row.
const WMI_ANSWER_MS: i32 = 3_000;

/// What the external monitors said, by device path.
static SAID: Mutex<Said> = Mutex::new(Said::new());

/// The WMI namespace the panel's brightness is in, with calls made as this user.
fn wmi() -> windows::core::Result<IWbemServices> {
    super::keep_mta();
    let none = BSTR::new();
    // SAFETY: COM is up (`keep_mta`), and every argument outlives its call.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let services =
            locator.ConnectServer(&BSTR::from(r"ROOT\WMI"), &none, &none, &none, 0, &none, None)?;
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        Ok(services)
    }
}

/// The active instances of a WMI `class` of ours, never of a name from outside.
fn rows(services: &IWbemServices, class: &str) -> windows::core::Result<Vec<IWbemClassObject>> {
    let query = BSTR::from(format!("SELECT * FROM {class} WHERE Active = TRUE"));
    let mut rows = Vec::new();
    // SAFETY: `services` is a live interface, and `row` and `got` outlive each `Next`,
    // which writes at most the one row there's a place for.
    unsafe {
        let found = services.ExecQuery(
            &BSTR::from("WQL"),
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        loop {
            let (mut row, mut got) = ([None], 0);
            found.Next(WMI_ANSWER_MS, &mut row, &mut got).ok()?;
            let [Some(row)] = row else { break };
            rows.push(row);
        }
    }
    Ok(rows)
}

fn value(row: &IWbemClassObject, name: PCWSTR) -> windows::core::Result<VARIANT> {
    let mut value = VARIANT::default();
    // SAFETY: `row` is a live interface, `name` a NUL-terminated literal, and `value` outlives the call.
    unsafe { row.Get(name, 0, &mut value, None, None)? };
    Ok(value)
}

fn string(row: &IWbemClassObject, name: PCWSTR) -> windows::core::Result<String> {
    Ok(String::from_utf16_lossy(&BSTR::try_from(&value(row, name)?)?))
}

/// The PC's own panels: each one's WMI instance name and its brightness.
fn panels() -> windows::core::Result<Vec<(String, u8)>> {
    rows(&wmi()?, "WmiMonitorBrightness")?
        .iter()
        .map(|row| {
            let level = u16::try_from(&value(row, w!("CurrentBrightness"))?)?;
            Ok((string(row, w!("InstanceName"))?, level.min(100) as u8))
        })
        .collect()
}

/// Sets the panel with the WMI instance name `id`; `false` when there's none.
fn set_panel(id: &str, percent: u8) -> windows::core::Result<bool> {
    const CLASS: &str = "WmiMonitorBrightnessMethods";
    let services = wmi()?;
    let mut set = false;
    for row in rows(&services, CLASS)? {
        if string(&row, w!("InstanceName"))? != id {
            continue;
        }
        let path = BSTR::try_from(&value(&row, w!("__PATH"))?)?;
        // SAFETY: all interfaces are live, the names are NUL-terminated literals, and the out
        // values outlive their calls. `GetMethod` takes a null for the output nobody wants.
        unsafe {
            let (mut class, mut takes) = (None, None);
            services.GetObject(&BSTR::from(CLASS), Default::default(), None, Some(&mut class), None)?;
            let class = class.ok_or_else(windows::core::Error::empty)?;
            class.GetMethod(w!("WmiSetBrightness"), 0, &mut takes, std::ptr::null_mut())?;
            let with = takes.ok_or_else(windows::core::Error::empty)?.SpawnInstance(0)?;
            with.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
            with.Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)?;
            services.ExecMethod(
                &path,
                &BSTR::from("WmiSetBrightness"),
                Default::default(),
                None,
                &with,
                None,
                None,
            )?;
        }
        set = true;
    }
    Ok(set)
}

/// The physical monitors behind a screen, closed when it's dropped.
struct Handles(Vec<PHYSICAL_MONITOR>);

impl Handles {
    fn of(monitor: HMONITOR) -> Self {
        let mut count = 0;
        // SAFETY: Windows validates the handle, `count` outlives the call, and `found` has room
        // for as many monitors as Windows just said.
        unsafe {
            if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_err() {
                return Self(Vec::new());
            }
            let mut found = vec![PHYSICAL_MONITOR::default(); count as usize];
            match GetPhysicalMonitorsFromHMONITOR(monitor, &mut found) {
                Ok(()) => Self(found),
                Err(_) => Self(Vec::new()),
            }
        }
    }

    /// The one that takes DDC/CI, with its levels; `None` when several do.
    fn only_answer(&self) -> Option<(HANDLE, Levels)> {
        only(self.0.iter().filter_map(|monitor| {
            let handle = monitor.hPhysicalMonitor;
            let (mut min, mut current, mut max) = (0, 0, 0);
            // SAFETY: the handle is open until `self` is dropped, and the out values outlive the call.
            let answered = unsafe { GetMonitorBrightness(handle, &mut min, &mut current, &mut max) };
            (answered != 0).then(|| Levels::new(min, current, max)).flatten().map(|levels| (handle, levels))
        }))
    }

    /// The one to set: the only one there, or the only one that answers.
    fn only_handle(&self) -> Option<HANDLE> {
        match self.0.as_slice() {
            [monitor] => Some(monitor.hPhysicalMonitor),
            _ => self.only_answer().map(|(handle, _)| handle),
        }
    }
}

impl Drop for Handles {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            // SAFETY: these came from `GetPhysicalMonitorsFromHMONITOR` and are closed only here.
            let _ = unsafe { DestroyPhysicalMonitors(&self.0) };
        }
    }
}

/// What `found` has when that's one thing.
fn only<T>(mut found: impl Iterator<Item = T>) -> Option<T> {
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The external monitor that shows a screen, when it's sure which: the only one
/// of `behind` that isn't one of `panels`, and with a path to know it by.
fn only_external(behind: Vec<displays::Behind>, panels: &[(String, u8)]) -> Option<displays::Behind> {
    // WMI's instance name is the monitor's instance ID with `_0` after it.
    let is_panel = |path: &str| {
        displays::instance_id(path).is_some_and(|id| {
            panels.iter().any(|(panel, _)| {
                panel.rsplit_once('_').is_some_and(|(panel, _)| panel.eq_ignore_ascii_case(&id))
            })
        })
    };
    only(behind.into_iter().filter(|behind| !is_panel(&behind.path))).filter(|behind| !behind.path.is_empty())
}

/// The external monitors that can be told apart, each with its screen's handle.
fn externals(panels: &[(String, u8)]) -> Vec<(displays::Behind, HMONITOR)> {
    displays::list()
        .into_iter()
        .filter_map(|display| Some((only_external(displays::behind(display), panels)?, display.monitor)))
        .collect()
}

/// [`panels`], or none: a desktop PC has none, and WMI then answers with an error.
fn known_panels() -> Vec<(String, u8)> {
    panels().unwrap_or_else(|e| {
        tracing::debug!(error = %e, "no panel with a brightness to set");
        Vec::new()
    })
}

/// The screens whose brightness can be set now, the laptop's own first.
pub fn displays() -> Vec<PcBacklight> {
    let panels = known_panels();
    let externals = externals(&panels);
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let ids: Vec<String> = externals.iter().map(|(behind, ..)| behind.path.clone()).collect();
    said.retain(&ids);
    let monitors = externals.into_iter().filter_map(|(behind, monitor)| {
        let levels =
            said.get(&behind.path, Instant::now(), || Some(Handles::of(monitor).only_answer()?.1))?;
        Some(PcBacklight {
            id: behind.path,
            name: behind.name.unwrap_or_default(),
            built_in: false,
            brightness: levels.percent(),
        })
    });
    panels
        .iter()
        .map(|(id, brightness)| PcBacklight {
            id: id.clone(),
            name: String::new(),
            built_in: true,
            brightness: *brightness,
        })
        .chain(monitors)
        .collect()
}

/// Sets `id`, one of [`displays`], to `percent`.
pub fn set(id: &str, percent: u8) -> Result<(), String> {
    // Only an external monitor's ID is a device path.
    if !id.starts_with(r"\\?\") {
        return match set_panel(id, percent) {
            Ok(true) => Ok(()),
            Ok(false) => Err("no such panel".into()),
            Err(e) => Err(e.to_string()),
        };
    }
    let (_, monitor) = externals(&known_panels())
        .into_iter()
        .find(|(behind, _)| behind.path == id)
        .ok_or("no such monitor")?;
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let handles = Handles::of(monitor);
    let levels = said
        .get(id, Instant::now(), || Some(handles.only_answer()?.1))
        .ok_or("the monitor doesn't let its brightness be set")?;
    let handle = handles.only_handle().ok_or("no such monitor")?;
    let level = levels.at(percent);
    // SAFETY: `handles` keeps the handle open until this returns.
    if unsafe { SetMonitorBrightness(handle, level) } == 0 {
        return Err(windows::core::Error::from_thread().to_string());
    }
    said.set(id, level);
    Ok(())
}

/// Asks every external monitor again the next time.
pub fn forget() {
    SAID.lock().unwrap_or_else(|e| e.into_inner()).forget();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_pcs_screens() {
        for display in displays() {
            assert!(display.brightness <= 100 && !display.id.is_empty());
            assert!(display.built_in || display.id.starts_with(r"\\?\"));
        }
    }

    #[test]
    fn a_mirrored_screen_counts_only_when_its_monitor_is_sure() {
        let behind = |path: &str| displays::Behind { path: path.into(), name: None };
        let panel = behind(r"\\?\DISPLAY#CMN14D4#4&1&0&UID1#{e6f07b5f}");
        let (dell, lg) =
            (behind(r"\\?\DISPLAY#DEL41#5&1#{e6f07b5f}"), behind(r"\\?\DISPLAY#GSM5B#5&2#{e6f07b5f}"));
        let panels = [(r"DISPLAY\CMN14D4\4&1&0&uid1_0".to_owned(), 60)];
        assert_eq!(only_external(vec![dell.clone()], &panels), Some(dell.clone()));
        assert_eq!(only_external(vec![panel.clone()], &panels), None);
        assert_eq!(only_external(vec![panel.clone(), dell.clone()], &panels), Some(dell.clone()));
        assert_eq!(only_external(vec![dell.clone(), panel], &panels), Some(dell.clone()));
        assert_eq!(only_external(vec![dell, lg], &panels), None);
        assert_eq!(only_external(vec![behind("")], &panels), None);
    }

    #[test]
    fn a_screen_that_isnt_there_isnt_set() {
        assert!(set(r"DISPLAY\NONE\0_0", 50).is_err());
        assert!(set(r"\\?\DISPLAY#NONE#0#{0}", 50).is_err());
    }

    #[test]
    #[ignore = "sets this PC's real screens"]
    fn sets_each_screen_to_what_it_is() {
        let before = displays();
        assert!(!before.is_empty(), "no screen to set on this PC");
        for display in &before {
            set(&display.id, display.brightness).expect("set");
        }
        forget();
        assert_eq!(displays(), before);
    }
}
