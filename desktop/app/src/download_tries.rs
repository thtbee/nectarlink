// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How often a download is tried, for `http` of Windows and Linux (the Mac's
//! tries once).

use std::time::Duration;

/// A download that hears nothing for this long isn't tried again at a place
/// there's another one for.
const SILENT_FOR: Duration = Duration::from_secs(25);

/// The tries of one download.
#[derive(Debug)]
pub struct Tries {
    /// Tries in a row without progress before it gives up.
    most: u32,
    /// The same as long as nothing has come at all, when the file is somewhere else too.
    silent: Option<u32>,
    failures: u32,
    arrived: bool,
}

impl Tries {
    pub fn new(most: u32, silent: Option<u32>) -> Tries {
        Tries { most, silent, failures: 0, arrived: false }
    }

    /// Whether to give up on this try soon: nothing has come yet, and the file is
    /// somewhere else too.
    pub fn soon(&self) -> bool {
        self.silent.is_some() && !self.arrived
    }

    /// A try failed with `error`, `since` the first one began. The file had `before`
    /// bytes and has `after` now. How many failed in a row, or `None` to give up.
    pub fn failed(&mut self, error: &str, before: u64, after: u64, since: Duration) -> Option<u32> {
        self.arrived |= after != before;
        self.failures = if after > before { 1 } else { self.failures + 1 };
        // A place that answers with an error is there, and may only be busy.
        let answered = error.starts_with("HTTP ");
        // The other place can't help with this PC's disk.
        let most =
            match self.silent {
                Some(silent)
                    if self.soon() && !error.starts_with("write: ") && (silent <= 1 || !answered) =>
                {
                    if since >= SILENT_FOR { 1 } else { silent }
                }
                _ => self.most,
            };
        (self.failures < most).then_some(self.failures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many tries there are when each one ends like this, a second apart.
    fn tries(silent: Option<u32>, error: &str) -> u32 {
        let mut tries = Tries::new(6, silent);
        (1..).find(|&n| tries.failed(error, 0, 0, Duration::from_secs(n.into())).is_none()).unwrap()
    }

    #[test]
    fn a_place_that_gives_nothing_is_left_soon_when_there_is_another() {
        for error in ["send: timed out", "download failed before response headers (signal: 9)"] {
            assert_eq!(tries(Some(2), error), 2, "{error}");
            assert_eq!(tries(Some(1), error), 1, "{error}");
            assert_eq!(tries(None, error), 6, "{error}: nowhere else to go");
        }
        assert_eq!(tries(Some(2), "HTTP 503"), 6, "it's there");
        assert_eq!(tries(Some(1), "HTTP 503"), 1, "it had no feed either");
        assert_eq!(tries(Some(1), "write: access denied"), 6);
        // A first try that took long was enough.
        let mut slow = Tries::new(6, Some(2));
        assert_eq!(slow.failed("send: timed out", 0, 0, SILENT_FOR), None);
    }

    #[test]
    fn a_download_that_got_somewhere_keeps_its_tries() {
        let long = Duration::from_secs(600);
        let mut tries = Tries::new(6, Some(1));
        assert!(tries.soon());
        assert_eq!(tries.failed("read: reset", 0, 5, long), Some(1));
        assert!(!tries.soon());
        for failures in 2..6 {
            assert_eq!(tries.failed("send: timed out", 5, 5, long), Some(failures));
        }
        assert_eq!(tries.failed("read: reset", 5, 9, long), Some(1), "progress starts the count again");
        for failures in 2..6 {
            assert_eq!(tries.failed("send: timed out", 9, 9, long), Some(failures));
        }
        assert_eq!(tries.failed("send: timed out", 9, 9, long), None);
        // What an earlier download left doesn't count as an answer.
        let mut resumed = Tries::new(6, Some(2));
        assert_eq!(resumed.failed("send: timed out", 400, 400, Duration::ZERO), Some(1));
        assert_eq!(resumed.failed("send: timed out", 400, 400, Duration::ZERO), None);
    }
}
