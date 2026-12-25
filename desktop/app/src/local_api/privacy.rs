// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which apps a tool may show, without naming them. Answers that carry a
//! phone's notifications or chats tag each one with its app's scope: a keyed
//! hash of the package name, under a key that lives only in this run of the
//! app. `GET /v1/devices` lists the scopes of the apps hidden on this PC, so a
//! tool that keeps earlier answers can drop what was hidden since, and never
//! learns the names of apps it was never shown.

use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::state::{AppRule, AppState};

/// The key for this run, `None` when no secure random source answered.
fn key() -> Option<&'static [u8; 32]> {
    static KEY: OnceLock<Option<[u8; 32]>> = OnceLock::new();
    KEY.get_or_init(|| {
        let mut key = [0; 32];
        crate::platform::secure_random(&mut key).then_some(key)
    })
    .as_ref()
}

/// An app's scope: 64 hex characters, the same for the same app until the
/// app restarts.
pub(super) fn app_scope(app: &str) -> Option<String> {
    let mut hasher = blake3::Hasher::new_keyed(key()?);
    hasher.update(b"nectarlink/local-api/app:");
    hasher.update(app.as_bytes());
    Some(hasher.finalize().to_hex().to_string())
}

/// Whether notifications and chats from `app` may leave through the API:
/// not when it's hidden on this PC.
pub(super) fn visible(state: &AppState, app: &str) -> bool {
    state.app_rule(app) != AppRule::Hidden
}

/// The hidden apps, as `{instance, revision, hidden}`: `instance` changes when
/// the app restarts (every scope changes with it), `revision` when the set of
/// hidden apps does, and `hidden` lists their scopes, sorted.
pub(super) fn policy(state: &AppState) -> Option<Value> {
    let key = key()?;
    let instance = blake3::keyed_hash(key, b"nectarlink/local-api/instance").to_hex().to_string();
    let mut hidden = state
        .app_rules
        .iter()
        .filter(|(_, rule)| **rule == AppRule::Hidden)
        .filter_map(|(app, _)| app_scope(app))
        .collect::<Vec<_>>();
    hidden.sort_unstable();
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(b"nectarlink/local-api/hidden:");
    for scope in &hidden {
        hasher.update(scope.as_bytes());
    }
    let digest = hasher.finalize();
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest.as_bytes()[..8]);
    let revision = u64::from_le_bytes(first).to_string();
    Some(json!({ "instance": instance, "revision": revision, "hidden": hidden }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_hide_the_app_name_and_stay_the_same_for_one_app() {
        let scope = app_scope("org.example.chat").expect("secure random");
        assert_eq!(scope.len(), 64);
        assert!(scope.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(!scope.contains("example"));
        assert_eq!(app_scope("org.example.chat").as_deref(), Some(scope.as_str()));
        assert_ne!(app_scope("org.example.other").as_deref(), Some(scope.as_str()));
    }

    #[test]
    fn the_policy_changes_only_when_the_hidden_apps_do() {
        let app = "org.example.chat";
        let mut state = AppState::default();
        let open = policy(&state).expect("secure random");
        assert_eq!(open["hidden"], json!([]));
        let revision = open["revision"].as_str().unwrap();
        assert!(!revision.is_empty() && revision.len() <= 20 && revision.bytes().all(|b| b.is_ascii_digit()));

        // Quiet isn't hidden: nothing a tool shows changes.
        state.set_app_rule(app, AppRule::Quiet);
        assert_eq!(policy(&state).unwrap(), open);
        assert!(visible(&state, app));

        state.set_app_rule(app, AppRule::Hidden);
        let hidden = policy(&state).unwrap();
        assert!(!visible(&state, app));
        assert_eq!(hidden["hidden"], json!([app_scope(app).unwrap()]));
        assert_ne!(hidden["revision"], open["revision"]);
        assert_eq!(hidden["instance"], open["instance"]);
        assert!(!hidden.to_string().contains(app));

        state.set_app_rule(app, AppRule::Show);
        assert_eq!(policy(&state).unwrap(), open);
    }
}
