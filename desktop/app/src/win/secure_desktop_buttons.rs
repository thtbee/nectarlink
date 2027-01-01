// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The two buttons of a Windows consent prompt, for the SYSTEM helper
//! (`super::secure_desktop_service`): it finds them by what they are, in the one
//! `consent.exe` it's bound to, and presses one of them itself. It moves no
//! pointer and types nothing, so an answer can't land anywhere else.
//!
//! A prompt that doesn't show exactly these two isn't one the helper serves:
//! another Windows version may have built it differently, and the phone then
//! keeps its plain notice.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Variant::VARIANT,
        },
        UI::Accessibility::{
            CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationInvokePattern,
            TreeScope_Subtree, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId, UIA_InvokePatternId,
        },
    },
    core::Interface,
};

/// What Windows calls the buttons of its credential and consent windows, in every language.
const YES: &str = "OkButton";
const NO: &str = "CancelButton";
/// How long one question to the prompt may take. It's asked from the helper's only loop.
const ANSWERS_WITHIN_MS: u32 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Yes,
    No,
}

/// UI Automation on this thread, for the prompt's own windows.
pub struct Buttons(IUIAutomation2);

/// Both buttons of one prompt.
pub struct Found {
    yes: IUIAutomationElement,
    no: IUIAutomationElement,
}

impl Buttons {
    /// Call on the thread attached to the prompt's desktop.
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: COM for this thread, for as long as the helper lives; no window comes with it.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // SAFETY: creates the system's UI Automation client, and sets two of its limits.
        unsafe {
            let automation: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            automation.SetConnectionTimeout(ANSWERS_WITHIN_MS)?;
            automation.SetTransactionTimeout(ANSWERS_WITHIN_MS)?;
            Ok(Self(automation))
        }
    }

    /// The Yes and the No among `windows`, all of process `pid`: one of each, or nothing.
    pub fn find(&self, windows: &[HWND], pid: u32) -> Option<Found> {
        let only = |id: &str| only_one(windows.iter().flat_map(|window| self.with_id(*window, id, pid)));
        Some(Found { yes: only(YES)?, no: only(NO)? })
    }

    fn with_id(&self, window: HWND, id: &str, pid: u32) -> Vec<IUIAutomationElement> {
        // SAFETY: COM calls on live interfaces; a stale window just fails.
        unsafe {
            let Ok(root) = self.0.ElementFromHandle(window) else { return Vec::new() };
            let id = VARIANT::from(id);
            let Ok(condition) = self.0.CreatePropertyCondition(UIA_AutomationIdPropertyId, &id) else {
                return Vec::new();
            };
            let Ok(found) = root.FindAll(TreeScope_Subtree, &condition) else { return Vec::new() };
            let count = found.Length().unwrap_or(0);
            (0..count).filter_map(|i| found.GetElement(i).ok()).filter(|e| is_usable(e, pid)).collect()
        }
    }
}

/// A button of process `pid` that can be pressed now.
fn is_usable(element: &IUIAutomationElement, pid: u32) -> bool {
    // SAFETY: COM calls on a live element.
    unsafe {
        element.CurrentProcessId().is_ok_and(|owner| u32::try_from(owner) == Ok(pid))
            && element.CurrentControlType().is_ok_and(|kind| kind == UIA_ButtonControlTypeId)
            && element.CurrentIsEnabled().is_ok_and(|on| on.as_bool())
            && element.CurrentIsOffscreen().is_ok_and(|off| !off.as_bool())
    }
}

/// The one thing `found` has, or nothing when there are more.
fn only_one<T>(mut found: impl Iterator<Item = T>) -> Option<T> {
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

impl Found {
    /// Presses `button`. Whether it did shows in the prompt closing: it may be
    /// gone before it can say so.
    pub fn press(&self, button: Button) -> windows::core::Result<()> {
        let element = match button {
            Button::Yes => &self.yes,
            Button::No => &self.no,
        };
        // SAFETY: COM calls on a live element.
        unsafe {
            element.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_counts_only_when_theres_no_other() {
        assert_eq!(only_one([7].into_iter()), Some(7));
        assert_eq!(only_one(std::iter::empty::<u8>()), None);
        assert_eq!(only_one([7, 8].into_iter()), None);
    }

    #[test]
    fn without_the_two_buttons_theres_nothing_to_press() {
        let buttons = Buttons::new().unwrap();
        assert!(buttons.find(&[], std::process::id()).is_none());
        assert!(buttons.find(&[HWND::default()], std::process::id()).is_none());
    }
}
