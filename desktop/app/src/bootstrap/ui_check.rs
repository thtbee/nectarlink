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

/// `NECTARLINK_UI_CHECK_REOPEN`: how long the main window stays closed before
/// each time it's opened again. Twice past the trim that follows closing it
/// (`trayTrimTimer` in App.qml), then before it. NativeWindow warns when one shows with nothing in it or
/// stays hidden, which fails the check; `scripts/ui-check.ps1` counts them.
const CLOSED_MS: [u64; 3] = [1500, 1500, 250];

/// Closes the main window to the tray and opens it again, then quits.
pub(crate) fn reopen_main_window() {
    use std::{thread::sleep, time::Duration};
    // Long enough for the start, or an opening, and for its line in the log.
    const OPEN: Duration = Duration::from_secs(5);
    sleep(OPEN);
    for closed in CLOSED_MS {
        crate::bridge::app::toggle_main_window();
        sleep(Duration::from_millis(closed));
        crate::bridge::app::request_activation();
        sleep(OPEN);
    }
    crate::bridge::app::request_quit();
}
