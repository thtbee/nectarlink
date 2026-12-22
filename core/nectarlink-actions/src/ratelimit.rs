// SPDX-License-Identifier: MPL-2.0
//! Per-client limits, so a runaway or hijacked agent can't flood the phone,
//! the user's contacts or the confirmation window.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use crate::def::RateClass;

/// (window, most calls in it) pairs per class.
fn limits(class: RateClass) -> &'static [(Duration, usize)] {
    const MIN: Duration = Duration::from_secs(60);
    const DAY: Duration = Duration::from_secs(86_400);
    match class {
        RateClass::Read => &[(MIN, 120)],
        RateClass::Write => &[(MIN, 30)],
        RateClass::Sensitive => &[(MIN, 5), (DAY, 30)],
    }
}

/// The most calls of any kind, allowed or not, one agent may make in a minute.
const ANY: &[(Duration, usize)] = &[(Duration::from_secs(60), 240)];

#[derive(Debug, Default)]
pub struct RateLimiter {
    calls: HashMap<(String, ClassKey), VecDeque<Instant>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ClassKey(u8);

/// Beside the classes below.
const EVERY_CALL: ClassKey = ClassKey(3);

impl From<RateClass> for ClassKey {
    fn from(c: RateClass) -> Self {
        ClassKey(match c {
            RateClass::Read => 0,
            RateClass::Write => 1,
            RateClass::Sensitive => 2,
        })
    }
}

impl RateLimiter {
    /// Counts a call, or says how long to wait before the next one may go.
    pub fn check(&mut self, client: &str, class: RateClass, now: Instant) -> Result<(), Duration> {
        self.count(client, class.into(), limits(class), now)
    }

    /// Counts any call, before it's known whether it may run.
    pub fn check_any(&mut self, client: &str, now: Instant) -> Result<(), Duration> {
        self.count(client, EVERY_CALL, ANY, now)
    }

    fn count(
        &mut self,
        client: &str,
        key: ClassKey,
        rules: &[(Duration, usize)],
        now: Instant,
    ) -> Result<(), Duration> {
        let longest = rules.iter().map(|(w, _)| *w).max().unwrap_or_default();
        let calls = self.calls.entry((client.to_owned(), key)).or_default();
        while calls.front().is_some_and(|t| now.duration_since(*t) >= longest) {
            calls.pop_front();
        }
        for (window, max) in rules {
            let in_window: Vec<&Instant> =
                calls.iter().filter(|t| now.duration_since(**t) < *window).collect();
            if in_window.len() >= *max {
                let oldest = in_window[in_window.len() - max];
                return Err(*window - now.duration_since(*oldest));
            }
        }
        calls.push_back(now);
        Ok(())
    }
}

/// How a refused call gets into the activity log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// With a row of its own.
    Own,
    /// In a row it shares with the rest of the minute's; the first of them.
    FirstShared,
    Shared,
}

/// Refused calls of the last minute, by agent.
#[derive(Debug, Default)]
pub struct Refusals {
    minutes: HashMap<String, Minute>,
}

#[derive(Debug)]
struct Minute {
    started: Instant,
    own: usize,
    shared: usize,
    /// What the shared ones asked for, each once.
    actions: Vec<String>,
}

impl Refusals {
    /// How long refused calls share a row.
    pub const WINDOW: Duration = Duration::from_secs(60);
    /// How many in that time get a row of their own first.
    const OWN: usize = 5;
    const ACTIONS: usize = 10;

    /// Notes a refused call of `action` (the registry's name for it).
    pub fn note(&mut self, client: &str, action: &str, now: Instant) -> Refusal {
        let minute = self.minutes.entry(client.to_owned()).or_insert_with(|| Minute::starting(now));
        // While some share a row, `take` ends the minute: none are lost.
        if minute.shared == 0 && now.duration_since(minute.started) >= Self::WINDOW {
            *minute = Minute::starting(now);
        }
        if minute.shared == 0 && minute.own < Self::OWN {
            minute.own += 1;
            return Refusal::Own;
        }
        minute.shared += 1;
        if minute.actions.len() < Self::ACTIONS && !minute.actions.iter().any(|a| a == action) {
            minute.actions.push(action.to_owned());
        }
        if minute.shared == 1 { Refusal::FirstShared } else { Refusal::Shared }
    }

    /// How many calls share a row now and what they asked for; the next minute
    /// starts with none.
    pub fn take(&mut self, client: &str) -> Option<(usize, Vec<String>)> {
        self.minutes.remove(client).filter(|m| m.shared > 0).map(|m| (m.shared, m.actions))
    }
}

impl Minute {
    fn starting(now: Instant) -> Minute {
        Minute { started: now, own: 0, shared: 0, actions: Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_calls_get_their_own_row_only_while_there_are_few() {
        let mut refusals = Refusals::default();
        let start = Instant::now();
        let notes: Vec<Refusal> = (0..1_000)
            .map(|i| refusals.note("a", if i % 2 == 0 { "sms.send" } else { "call.dial" }, start))
            .collect();
        assert!(notes[..5].iter().all(|r| *r == Refusal::Own));
        assert_eq!(notes[5], Refusal::FirstShared);
        assert!(notes[6..].iter().all(|r| *r == Refusal::Shared));
        assert_eq!(refusals.note("b", "sms.send", start), Refusal::Own, "another agent has its own");
        assert_eq!(refusals.take("a"), Some((995, vec!["call.dial".into(), "sms.send".into()])));
        assert_eq!(refusals.take("a"), None);
        assert_eq!(refusals.note("a", "sms.send", start), Refusal::Own);
        // A few now and then never share.
        for minute in 1..20 {
            let now = start + Refusals::WINDOW * minute;
            assert_eq!(refusals.note("b", "sms.send", now), Refusal::Own);
        }
    }

    #[test]
    fn every_call_counts_towards_one_limit() {
        let mut limiter = RateLimiter::default();
        let now = Instant::now();
        for _ in 0..240 {
            limiter.check_any("a", now).unwrap();
        }
        assert!(limiter.check_any("a", now).is_err());
        limiter.check("a", RateClass::Read, now).unwrap();
        limiter.check_any("a", now + Duration::from_secs(61)).unwrap();
    }

    #[test]
    fn sensitive_calls_are_capped_per_minute_and_recover() {
        let mut limiter = RateLimiter::default();
        let start = Instant::now();
        for _ in 0..5 {
            limiter.check("a", RateClass::Sensitive, start).unwrap();
        }
        let wait = limiter.check("a", RateClass::Sensitive, start).unwrap_err();
        assert!(wait <= Duration::from_secs(60) && wait > Duration::from_secs(59));
        // Another client has its own budget.
        limiter.check("b", RateClass::Sensitive, start).unwrap();
        // A minute later the first one may go again.
        limiter.check("a", RateClass::Sensitive, start + Duration::from_secs(61)).unwrap();
    }

    #[test]
    fn reads_have_a_larger_budget_than_writes() {
        let mut limiter = RateLimiter::default();
        let now = Instant::now();
        for _ in 0..30 {
            limiter.check("a", RateClass::Write, now).unwrap();
        }
        assert!(limiter.check("a", RateClass::Write, now).is_err());
        for _ in 0..120 {
            limiter.check("a", RateClass::Read, now).unwrap();
        }
        assert!(limiter.check("a", RateClass::Read, now).is_err());
    }
}
