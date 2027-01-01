// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Leave for what a tool wants to do. Every act of this API goes through the
//! gateway AI agents go through (`nectarlink_actions::Gateway::api`): files go
//! unasked only from folders the user chose, texts, calls and the like come up
//! in NectarLink's window first, and each act has a row under Settings > AI
//! agents > Activity. The routes keep their own checks and answers around it.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use nectarlink_actions::{ActionError, Code, Gateway, gateway::CONFIRM_WAIT};
use nectarlink_core::{DeviceId, Node};
use serde_json::json;

use super::{Duration, ROUTE_TIMEOUT, Reply, unavailable};

/// Whether the API is on, as the gateway asks it: again once the user has answered.
static ON: AtomicBool = AtomicBool::new(false);

pub(super) fn set_on(on: bool) {
    let was = ON.swap(on, Ordering::AcqRel);
    // What its tools asked goes from the screen, and so does what they show in Nectar Island.
    #[cfg(not(test))]
    if was && !on {
        crate::agents::api_off();
        crate::island_status::clear();
    }
    #[cfg(test)]
    let _ = was;
}

pub fn is_on() -> bool {
    ON.load(Ordering::Acquire)
}

/// The gateway; without it (its database can't be opened) nothing is done.
#[cfg(not(test))]
pub(super) fn gateway() -> Result<Arc<Gateway>, Reply> {
    crate::agents::gateway().ok_or_else(unavailable)
}

#[cfg(test)]
pub(super) fn gateway() -> Result<Arc<Gateway>, Reply> {
    tests::gateway().ok_or_else(unavailable)
}

/// How long the route at `path` gets. One that may put questions to the user
/// waits for the answers too: `/v1/send` has two at most, for its files and its link.
pub(super) fn time_for(method: &str, path: &str) -> Duration {
    let questions = match (method, path) {
        ("POST", "/v1/send") => 2,
        ("POST", "/v1/island" | "/v1/page-action" | "/v1/session" | "/v1/type" | "/v1/phone-toggle") => 1,
        _ => 0,
    };
    ROUTE_TIMEOUT + CONFIRM_WAIT * questions
}

/// Why something wasn't done. `invalid` is the route's own word for a request
/// that can't work.
pub(super) fn refused(e: &ActionError, invalid: &str) -> Reply {
    let (status, reason, error) = match e.code {
        Code::ClientPaused => (403, "Forbidden", "paused"),
        Code::ConfirmDenied => (403, "Forbidden", "denied_by_user"),
        Code::ConfirmationPending => (409, "Conflict", "waiting_for_user"),
        Code::ConfirmTimeout => (409, "Conflict", "not_answered"),
        Code::Denied | Code::ScopeDenied | Code::DeviceNotAllowed => (403, "Forbidden", "denied"),
        Code::RateLimited => (429, "Too Many Requests", "rate_limited"),
        Code::InvalidArguments => (400, "Bad Request", invalid),
        Code::NotFound => (404, "Not Found", "not_found"),
        Code::DeviceOffline => (409, "Conflict", "offline"),
        _ => return unavailable(),
    };
    (status, reason, json!({ "ok": false, "error": error, "message": e.message }))
}

/// Whether the chats kept from `device`'s notifications may be read and
/// answered: what an agent needs for them too, **Notifications** and
/// **Messages** on for the device.
pub(super) fn chats_allowed(node: &Node, device: DeviceId) -> bool {
    node.device_toggles(device).is_ok_and(|toggles| chats_on(&toggles))
}

fn chats_on(toggles: &[(&'static str, bool)]) -> bool {
    ["notifications", "messages"].iter().all(|wanted| toggles.contains(&(*wanted, true)))
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::OnceLock;

    use nectarlink_actions::{ActionHost, ConfirmRequest, Decision, Store, host::BoxFuture};
    use nectarlink_core::{MediaPlayer, Notification};
    use serde_json::Value;

    use super::*;

    /// The API on, and a user who says no.
    #[derive(Debug)]
    struct SaysNo;

    impl ActionHost for SaysNo {
        fn confirm(&self, _: ConfirmRequest, _: u64) -> BoxFuture<Decision> {
            Box::pin(async { Decision::Deny })
        }
        fn api_on(&self) -> bool {
            true
        }
        fn notifications(&self) -> Vec<(DeviceId, Notification)> {
            Vec::new()
        }
        fn media_players(&self) -> Vec<(Option<DeviceId>, MediaPlayer)> {
            Vec::new()
        }
        fn pc_clipboard_read(&self) -> Result<String, String> {
            Ok(String::new())
        }
        fn pc_clipboard_write(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn pc_lock(&self) -> Result<(), String> {
            Ok(())
        }
        fn transfers(&self) -> Vec<Value> {
            Vec::new()
        }
        fn calls(&self) -> Vec<(DeviceId, Value)> {
            Vec::new()
        }
    }

    pub(in crate::local_api) fn gateway() -> Option<Arc<Gateway>> {
        static GATEWAY: OnceLock<Option<Arc<Gateway>>> = OnceLock::new();
        GATEWAY
            .get_or_init(|| {
                Some(Arc::new(Gateway::new(Arc::new(SaysNo), Arc::new(Store::in_memory().ok()?))))
            })
            .clone()
    }

    #[test]
    fn chats_need_notifications_and_messages_on_for_the_device() {
        assert!(chats_on(&[("notifications", true), ("messages", true), ("files", false)]));
        assert!(!chats_on(&[("notifications", false), ("messages", true)]));
        assert!(!chats_on(&[("notifications", true), ("messages", false)]));
        assert!(!chats_on(&[]));
    }

    #[test]
    fn a_refusal_is_never_taken_for_done() {
        for (code, status, error) in [
            (Code::ConfirmationPending, 409, "waiting_for_user"),
            (Code::ConfirmDenied, 403, "denied_by_user"),
            (Code::ClientPaused, 403, "paused"),
            (Code::InvalidArguments, 400, "invalid_path"),
            (Code::Internal, 409, "unavailable"),
        ] {
            let (answered, _, body) = refused(&ActionError::new(code, "Why."), "invalid_path");
            assert_eq!((answered, &body["error"], &body["ok"]), (status, &json!(error), &json!(false)));
        }
    }

    #[test]
    fn only_routes_that_ask_wait_for_the_user() {
        assert_eq!(time_for("GET", "/v1/widget"), ROUTE_TIMEOUT);
        assert_eq!(time_for("POST", "/v1/widget"), ROUTE_TIMEOUT);
        assert_eq!(time_for("POST", "/v1/page-action"), ROUTE_TIMEOUT + CONFIRM_WAIT);
        assert_eq!(time_for("POST", "/v1/island"), ROUTE_TIMEOUT + CONFIRM_WAIT);
        assert_eq!(time_for("POST", "/v1/send"), ROUTE_TIMEOUT + CONFIRM_WAIT * 2);
    }
}
