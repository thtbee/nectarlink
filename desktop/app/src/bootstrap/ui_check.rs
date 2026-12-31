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

/// How long each page of `NECTARLINK_UI_CHECK_SWITCHES` stays, in ms: past the
/// end of the switch to it and long enough to see that all is at rest, and short
/// of the next page built ahead of time.
/// `NECTARLINK_UI_CHECK_PAGE_MS` sets another, for a slow machine.
const PAGE_STAYS_MS: u64 = 1200;

/// `NECTARLINK_UI_CHECK_SWITCHES`: goes through the main window's pages in the
/// order given ("settings,home,…"), then quits. With `NECTARLINK_FRAME_LOG=1`
/// each switch gets a line on stderr (`scripts/perf/page-switch.ps1`).
pub(crate) fn switch_pages(pages: &str) {
    let stays = std::env::var("NECTARLINK_UI_CHECK_PAGE_MS")
        .ok()
        .and_then(|ms| ms.trim().parse::<u64>().ok())
        .map_or(PAGE_STAYS_MS, |ms| ms.clamp(100, 10_000));
    // The window comes up and comes to rest.
    std::thread::sleep(std::time::Duration::from_secs(3));
    for page in pages.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if !crate::bridge::app::show_page(page) {
            eprintln!("nectarlink: --ui-check: the window isn't there to open {page}");
        }
        std::thread::sleep(std::time::Duration::from_millis(stays));
    }
    crate::bridge::app::request_quit();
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
