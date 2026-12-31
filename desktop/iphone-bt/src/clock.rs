// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The time, handed in so nothing here reads a clock, and the dates an iPhone
//! writes.

use std::time::Duration;

/// Now, as three clocks tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Now {
    /// Since anything, never going back.
    pub at: Duration,
    /// Unix milliseconds.
    pub unix_ms: i64,
    /// This PC's wall clock (its time zone) in seconds, counted as if it were UTC.
    pub local_secs: i64,
}

/// A date as ANCS writes it (`yyyyMMdd'T'HHmmSS`, the iPhone's own wall clock,
/// no time zone), in seconds as if it were UTC. `None` when it isn't one.
pub fn parse_date(text: &str) -> Option<i64> {
    let (date, time) = text.trim().split_once('T')?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let time = time.get(..6)?;
    if date.len() != 8 || !digits(date) || !digits(time) {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let (year, month, day) = (n(&date[..4])?, n(&date[4..6])?, n(&date[6..])?);
    let (hour, minute, second) = (n(&time[..2])?, n(&time[2..4])?, n(&time[4..])?);
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(days(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// `secs` (as [`parse_date`] counts them) the way ANCS writes it.
pub fn write_date(secs: i64) -> String {
    let (day, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

/// Days since 1970-01-01 (Howard Hinnant's days_from_civil).
fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
