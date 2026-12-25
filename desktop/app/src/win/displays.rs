// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's screens, for a phone viewing it to pick one (#442): their places
//! on the desktop, the main one first, then left to right and top to bottom.
//! A screen's opaque ID stays with the Windows monitor while it is connected.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
    core::BOOL,
};

/// One screen: where it is on the desktop, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub monitor: HMONITOR,
    pub rect: RECT,
    pub primary: bool,
}

impl Display {
    pub fn id(self) -> u32 {
        // Windows uses the low 32 bits of a handle for interoperability.
        self.monitor.0 as usize as u32
    }

    pub fn current_area(self) -> Option<RECT> {
        inspect(self.monitor).map(|display| display.rect)
    }

    pub fn width(&self) -> u32 {
        (self.rect.right - self.rect.left).max(1) as u32
    }

    pub fn height(&self) -> u32 {
        (self.rect.bottom - self.rect.top).max(1) as u32
    }
}

fn inspect(monitor: HMONITOR) -> Option<Display> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: Windows validates the handle, and info is sized for GetMonitorInfoW.
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some(Display {
        monitor,
        rect: info.rcMonitor,
        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

/// The PC's screens, in picker order.
pub fn list() -> Vec<Display> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<Display>) };
        found.extend(inspect(monitor));
        true.into()
    }
    let mut found: Vec<Display> = Vec::new();
    // SAFETY: the callback only writes to `found`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut found as *mut _ as isize)) };
    order(found)
}

/// Main screen first, then by place: left to right, then top to bottom.
fn order(mut found: Vec<Display>) -> Vec<Display> {
    found.sort_by_key(|display| (!display.primary, display.rect.left, display.rect.top));
    found
}

/// Resolve the monitor once when a stream starts.
pub fn for_capture(id: Option<u32>) -> Option<Display> {
    select(list(), id)
}

fn select(displays: Vec<Display>, id: Option<u32>) -> Option<Display> {
    displays.into_iter().find(|d| id.map_or(d.primary, |id| d.id() == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }

    fn display(id: usize, rect: RECT, primary: bool) -> Display {
        Display { monitor: HMONITOR(id as *mut _), rect, primary }
    }

    #[test]
    fn the_main_screen_comes_first_then_left_to_right() {
        let found = vec![
            display(7, rect(1920, 0, 1920, 1080), false),
            display(9, rect(-1280, 0, 1280, 1024), false),
            display(42, rect(0, 0, 1920, 1080), true),
        ];
        let displays = order(found);
        assert!(displays[0].primary);
        assert_eq!(displays[1].rect.left, -1280);
        assert_eq!(displays[2].rect.left, 1920);
        assert_eq!(displays.iter().map(|d| d.id()).collect::<Vec<_>>(), [42, 9, 7]);
        assert_eq!((displays[1].width(), displays[1].height()), (1280, 1024));
    }

    #[test]
    fn removing_a_monitor_does_not_reassign_its_id() {
        let main = display(42, rect(0, 0, 1920, 1080), true);
        let removed = display(9, rect(1920, 0, 1080, 1920), false);
        let remaining = display(7, rect(3000, 0, 1920, 1080), false);
        assert_eq!(order(vec![main, removed, remaining])[1].id(), removed.id());
        assert_eq!(order(vec![main, remaining])[1].id(), remaining.id());
        assert!(select(vec![main, remaining], Some(0)).is_none());
    }

    #[test]
    fn default_capture_pins_the_original_primary() {
        let main = display(42, rect(0, 0, 1920, 1080), true);
        let secondary = display(7, rect(1920, 0, 1080, 1920), false);
        let pinned = select(vec![secondary, main], None).unwrap();
        assert_eq!(pinned, main);

        let new_primary = Display { primary: true, ..secondary };
        assert_eq!(select(vec![new_primary], None), Some(new_primary));
        assert!(select(vec![new_primary], Some(pinned.id())).is_none());
        assert_eq!(select(vec![main, secondary], Some(secondary.id())), Some(secondary));
    }

    #[test]
    fn this_pc_has_a_main_screen() {
        let displays = list();
        // A CI runner may have none; a PC with screens has exactly one main one.
        if !displays.is_empty() {
            assert_eq!(displays.iter().filter(|d| d.primary).count(), 1);
            assert!(displays[0].primary);
            for display in displays {
                assert_eq!(for_capture(Some(display.id())).map(|found| found.monitor), Some(display.monitor));
                assert_eq!(display.current_area(), Some(display.rect));
            }
        }
    }
}
