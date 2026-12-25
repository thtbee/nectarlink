// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What LogonUI asked the provider and what it answered, in the Application
//! event log (source "NectarLink Unlock"), to find out why a tile was or
//! wasn't shown. Never account names, security identifiers or passwords. The
//! event log rather than a file: LogonUI runs as SYSTEM, and a file in a folder
//! users can write to could be swapped for a link to somewhere else.

#![allow(unsafe_code)]

use windows::{
    Win32::System::EventLog::{
        DeregisterEventSource, EVENTLOG_INFORMATION_TYPE, RegisterEventSourceW, ReportEventW,
    },
    core::{HSTRING, PCWSTR, w},
};

/// Event ID matching the `%1` entry in `build.rs`'s `RT_MESSAGETABLE` resource.
pub const EVENT_ID: u32 = 1000;

pub fn write(args: std::fmt::Arguments<'_>) {
    let text = HSTRING::from(format!("pid {}: {args}", std::process::id()));
    // SAFETY: plain calls with strings that outlive them; the handle is closed below.
    unsafe {
        let Ok(source) = RegisterEventSourceW(PCWSTR::null(), w!("NectarLink Unlock")) else {
            return;
        };
        let strings = [PCWSTR(text.as_ptr())];
        let _ = ReportEventW(source, EVENTLOG_INFORMATION_TYPE, 0, EVENT_ID, None, 0, Some(&strings), None);
        let _ = DeregisterEventSource(source);
    }
}

macro_rules! note {
    ($($t:tt)*) => { $crate::trace::write(format_args!($($t)*)) };
}
pub(crate) use note;

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::System::{
            Diagnostics::Debug::{
                FORMAT_MESSAGE_ARGUMENT_ARRAY, FORMAT_MESSAGE_FROM_HMODULE, FormatMessageW,
            },
            LibraryLoader::GetModuleHandleW,
        },
        core::PWSTR,
    };

    #[test]
    fn event_message_table_formats_text_verbatim_for_neutral_and_english() {
        // SAFETY: NULL returns the current module handle, which carries the same
        // RT_MESSAGETABLE resource embedded in nectarlink_credprov.dll.
        let module = unsafe { GetModuleHandleW(PCWSTR::null()) }.expect("module handle");
        let sample = "pid 42: unlock: pipe busy (100% verbatim)";
        let insertion = HSTRING::from(sample);
        let args = [insertion.as_ptr().cast::<i8>()];

        for lang in [0u32, 0x0409u32] {
            let mut buf = [0u16; 256];
            // SAFETY: `module` is valid, `buf` holds 256 UTF-16 code units, and `args`
            // holds one NUL-terminated UTF-16 string pointer for `%1`.
            let len = unsafe {
                FormatMessageW(
                    FORMAT_MESSAGE_FROM_HMODULE | FORMAT_MESSAGE_ARGUMENT_ARRAY,
                    Some(module.0.cast_const()),
                    EVENT_ID,
                    lang,
                    PWSTR(buf.as_mut_ptr()),
                    buf.len() as u32,
                    Some(args.as_ptr()),
                )
            };
            assert!(len > 0, "FormatMessageW failed for lang 0x{lang:04x}");
            let formatted = String::from_utf16_lossy(&buf[..len as usize]);
            assert_eq!(formatted, sample, "lang 0x{lang:04x}");
        }
    }
}
