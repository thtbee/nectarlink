// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `POST /v1/island` (API level 4): a program's status in Nectar Island. The
//! user is asked once for each program (`Gateway::island`); what a program
//! sends is checked and cleaned in [`crate::island_status`].

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use nectarlink_actions::{ActionError, Code};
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
    let program = match gateway.island(&program).await {
        Ok(program) => program,
        Err(e) => return leave::refused(&e, "invalid_program"),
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

    #[tokio::test]
    async fn one_request_waits_for_the_users_answer_at_a_time() {
        let first = Asking::start("Route asks").unwrap();
        let sent = json!({ "program": "ROUTE ASKS", "text": "hi" });
        assert_eq!(post(sent).await, (409, json!("waiting_for_user")));
        drop(first);
        assert!(Asking::start("Route asks").is_some());
    }
}
