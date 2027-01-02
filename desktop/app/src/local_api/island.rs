// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `POST /v1/island` (API level 4): a program's status in Nectar Island. The
//! user is asked once for each program (`Gateway::island`); what a program
//! sends is checked and cleaned in [`crate::island_status`].

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use nectarlink_actions::{ActionError, Code, gateway::CONFIRM_EXPIRES_S};
use serde::Deserialize;
use serde_json::json;

use super::{Reply, leave};
use crate::island_status::{self, NotShown, Sent};

#[derive(Debug, Deserialize)]
struct Payload {
    #[serde(default)]
    program: String,
    /// Takes its status away.
    #[serde(default)]
    remove: bool,
    #[serde(flatten)]
    sent: Sent,
}

/// The programs whose question a request waits for. A program that sends again meanwhile is
/// told so at once: its requests would take every connection.
static ASKING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

struct Asking(String);

impl Asking {
    fn start(program: &str) -> Option<Asking> {
        let key = program.to_lowercase();
        let mut asking = ASKING.lock().unwrap_or_else(PoisonError::into_inner);
        asking.get_or_insert_default().insert(key.clone()).then(|| Asking(key))
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        if let Some(asking) = ASKING.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            asking.remove(&self.0);
        }
    }
}

/// When each program was last asked about without an answer. One that sends every minute would
/// have a new question come up, with its sound, every two minutes until someone is at the PC.
static UNANSWERED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

/// How long a question is open for an answer.
const OPEN_FOR: Duration = Duration::from_secs(CONFIRM_EXPIRES_S);
/// From when to when it's not asked again.
const ASK_AGAIN: Duration = Duration::from_secs(60 * 60);

/// Whether a program asked about this long ago is left alone now. While its question is still
/// open it isn't: the request then waits for that answer.
fn rests(since: Duration) -> bool {
    (OPEN_FOR..ASK_AGAIN).contains(&since)
}

/// Whether the question about `program` ended unanswered not long ago. `answered`: there's an
/// answer by now, and what's noted here goes.
fn left_alone(program: &str, answered: bool, now: Instant) -> bool {
    let key = program.to_lowercase();
    let mut unanswered = UNANSWERED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(unanswered) = unanswered.as_mut() else { return false };
    if answered {
        unanswered.remove(&key);
    }
    unanswered.get(&key).is_some_and(|asked| rests(now.duration_since(*asked)))
}

/// Notes that `program` was asked about at `asked` and nobody has answered yet.
fn note_unanswered(program: &str, asked: Instant) {
    let mut unanswered = UNANSWERED.lock().unwrap_or_else(PoisonError::into_inner);
    let unanswered = unanswered.get_or_insert_default();
    unanswered.retain(|_, before| asked.duration_since(*before) < ASK_AGAIN);
    // A second request for the same question: it began with the first.
    unanswered.entry(program.to_lowercase()).or_insert(asked);
}

/// Whether there's a pill to show it in. In a Mac's menu bar there's none.
#[cfg(not(test))]
fn island_on() -> bool {
    crate::settings::nectar_island()
}

#[cfg(test)]
fn island_on() -> bool {
    true
}

fn bad(error: &str) -> Reply {
    (400, "Bad Request", json!({ "ok": false, "error": error }))
}

pub(super) async fn status(body: &[u8]) -> Reply {
    let Ok(payload) = serde_json::from_slice::<Payload>(body) else { return bad("invalid_json") };
    let Some(program) = nectarlink_actions::island::name(&payload.program) else {
        return bad("invalid_program");
    };
    if payload.remove {
        island_status::take_away(&program);
        return (200, "OK", json!({ "ok": true }));
    }
    // What can't be shown is refused before the user is asked.
    let status = match island_status::check(payload.sent, island_status::unix_now()) {
        Ok(status) => status,
        Err(error) => return bad(error),
    };
    if !island_on() {
        return (409, "Conflict", json!({ "ok": false, "error": "island_off" }));
    }
    let Some(asking) = Asking::start(&program) else {
        let waits = ActionError::new(Code::ConfirmationPending, "Another request of this program waits.");
        return leave::refused(&waits, "invalid_program");
    };
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(reply) => return reply,
    };
    let asked = Instant::now();
    let answered = matches!(gateway.store().island_program(&program), Ok(Some(_)));
    if left_alone(&program, answered, asked) {
        let waits =
            ActionError::new(Code::ConfirmationPending, "Nobody answered. The user is asked again later.");
        return leave::refused(&waits, "invalid_program");
    }
    let program = match gateway.island(&program).await {
        Ok(program) => program,
        Err(e) => {
            if matches!(e.code, Code::ConfirmationPending | Code::ConfirmTimeout) {
                note_unanswered(&program, asked);
            }
            return leave::refused(&e, "invalid_program");
        }
    };
    drop(asking);
    match island_status::show(&program, status, Instant::now()) {
        Ok(()) => (200, "OK", json!({ "ok": true })),
        Err(NotShown::TooOften) => (429, "Too Many Requests", json!({ "ok": false, "error": "too_often" })),
        Err(NotShown::TooMany) => (429, "Too Many Requests", json!({ "ok": false, "error": "too_many" })),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    async fn post(body: Value) -> (u16, Value) {
        let (code, _, answer) = status(body.to_string().as_bytes()).await;
        (code, answer["error"].clone())
    }

    /// The board and the gateway are the process's own: one test for all of it, with programs
    /// no other test has.
    #[tokio::test]
    async fn a_status_is_shown_for_a_program_the_user_allowed_and_no_other() {
        let store = leave::gateway().unwrap().store().clone();
        store.set_island_program("Route on", true).unwrap();
        store.set_island_program("Route off", false).unwrap();
        let shows = || island_status::shown().contains("Route on");

        assert_eq!(post(json!({ "program": "NectarLink", "text": "hi" })).await.1, "invalid_program");
        assert_eq!(post(json!({ "text": "hi" })).await.1, "invalid_program");
        assert_eq!(post(json!({ "program": "Route on" })).await, (400, json!("invalid_text")));
        assert_eq!(status(b"{").await.0, 400);
        assert_eq!(post(json!({ "program": "Route off", "text": "hi" })).await, (403, json!("denied")));
        assert!(!island_status::shown().contains("Route off"));

        // As the user wrote it into the list, however it's written now.
        let sent = json!({ "program": "route on", "text": "62% left", "value": 62 });
        assert_eq!(post(sent.clone()).await, (200, Value::Null));
        assert!(shows());
        assert_eq!(post(sent).await, (429, json!("too_often")));
        assert_eq!(post(json!({ "program": "Route on", "remove": true })).await.0, 200);
        assert!(!shows());
    }

    #[test]
    fn a_question_nobody_answers_comes_back_after_an_hour_not_every_two_minutes() {
        let asked = Instant::now();
        let after = |seconds: u64| asked + Duration::from_secs(seconds);
        let left = |seconds: u64| left_alone("Route away", false, after(seconds));
        assert!(!left(0), "never asked about");
        note_unanswered("Route Away", asked);
        note_unanswered("Route away", after(60));
        assert!(!left(100), "the question is still open");
        assert!(left(130) && left(3_500));
        assert!(!left(3_700), "asked again");
        note_unanswered("Route away", after(3_700));
        assert!(!left(3_750) && left(3_900));
        // Allowed meanwhile, then taken off the list: asked about again at once.
        assert!(!left_alone("Route away", true, after(3_900)));
        assert!(!left(3_901));
    }

    #[tokio::test]
    async fn one_request_waits_for_the_users_answer_at_a_time() {
        let first = Asking::start("Route asks").unwrap();
        let sent = json!({ "program": "ROUTE ASKS", "text": "hi" });
        assert_eq!(post(sent).await, (409, json!("waiting_for_user")));
        drop(first);
        assert!(Asking::start("Route asks").is_some());
    }
}
