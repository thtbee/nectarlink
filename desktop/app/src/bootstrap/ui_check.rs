// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

/// How long `--ui-check` keeps the window open: long enough for the window
/// to load, be restored and settle.
pub(crate) const UI_CHECK_SECONDS: u64 = 8;

/// [`UI_CHECK_SECONDS`], or longer with `NECTARLINK_UI_CHECK_SECONDS` (up to
/// 10 minutes): time for a paired phone to connect and fill a page before a
/// screenshot.
pub(crate) fn ui_check_seconds() -> u64 {
    std::env::var("NECTARLINK_UI_CHECK_SECONDS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(UI_CHECK_SECONDS, |s| s.clamp(1, 600))
}
