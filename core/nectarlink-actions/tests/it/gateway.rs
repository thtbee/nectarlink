// SPDX-License-Identifier: MPL-2.0
//! The gateway's checks, with a fake host and actions that need no node.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_actions::{
    Access, ActionDef, ActionHost, Caller, Code, ConfirmRequest, ConfirmRule, Decision, Gateway, Grant, Risk,
    Scope, Store, Switches, Toolset,
    deck::DeckTile,
    def::{RateClass, Target},
    host::BoxFuture,
};
use nectarlink_core::{DeckAction, DeviceId};
use nectarlink_protocol::messages::{MediaPlayer, Notification};
use serde_json::{Value, json};

#[derive(Debug, Default)]
struct FakeHost {
    answers: Mutex<Vec<Decision>>,
    asked: Mutex<Vec<ConfirmRequest>>,
    /// Never answers (the user walked away).
    silent: bool,
    /// Answers only after this long.
    delay: Duration,
    /// This PC's Deck, by tile id.
    tiles: Mutex<HashMap<String, DeckTile>>,
    /// The tiles pressed, in order.
    pressed: Mutex<Vec<String>>,
    /// Active or recent transfers reported by the host.
    transfers: Mutex<Vec<Value>>,
    /// Notification history reported by the host.
    history: Mutex<Vec<(DeviceId, Notification)>>,
    /// Calls reported by the host, also cut-off ones.
    called: std::sync::atomic::AtomicUsize,
    /// The agents told that an approval came too late.
    late: Mutex<Vec<String>>,
    /// The local automation API is off.
    api_off: std::sync::atomic::AtomicBool,
    /// The confirmations taken off the screen.
    withdrawn: Mutex<Vec<String>>,
}

impl ActionHost for FakeHost {
    fn confirm(&self, request: ConfirmRequest, _expires_s: u64) -> BoxFuture<Decision> {
        self.asked.lock().unwrap().push(request);
        if self.silent {
            return Box::pin(std::future::pending());
        }
        let answer = self.answers.lock().unwrap().pop().unwrap_or(Decision::Deny);
        let delay = self.delay;
        Box::pin(async move {
            tokio::time::sleep(delay).await;
            answer
        })
    }
    fn notifications(&self) -> Vec<(DeviceId, Notification)> {
        Vec::new()
    }
    fn notification_history(&self) -> Vec<(DeviceId, Notification)> {
        self.history.lock().unwrap().clone()
    }
    fn media_players(&self) -> Vec<(Option<DeviceId>, MediaPlayer)> {
        Vec::new()
    }
    fn pc_clipboard_read(&self) -> Result<String, String> {
        Ok(String::new())
    }
    fn pc_clipboard_write(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn pc_lock(&self) -> Result<(), String> {
        Ok(())
    }
    fn transfers(&self) -> Vec<Value> {
        self.transfers.lock().unwrap().clone()
    }
    fn calls(&self) -> Vec<(DeviceId, Value)> {
        Vec::new()
    }
    fn agent_called(&self) {
        self.called.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn api_on(&self) -> bool {
        !self.api_off.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn allowed_late(&self, client: &str) {
        self.late.lock().unwrap().push(client.to_owned());
    }
    fn withdraw(&self, ids: &[String]) {
        self.withdrawn.lock().unwrap().extend_from_slice(ids);
    }
    fn deck_tile(&self, tile: &str) -> Option<DeckTile> {
        self.tiles.lock().unwrap().get(tile).cloned()
    }
    fn deck_run(&self, tile: &str) -> Result<(), String> {
        self.pressed.lock().unwrap().push(tile.to_owned());
        Ok(())
    }
}

fn echo(_ctx: nectarlink_actions::Ctx, args: Value) -> nectarlink_actions::def::HandlerFuture {
    Box::pin(async move { Ok(json!({ "echo": args })) })
}

fn schema() -> Value {
    json!({ "type": "object", "properties": { "body": { "type": "string", "maxLength": 100 } } })
}

fn no_check(_: &Value) -> Result<(), nectarlink_actions::ActionError> {
    Ok(())
}

const fn def(
    id: &'static str,
    access: Access,
    confirm: ConfirmRule,
    rate: RateClass,
    tainted: bool,
) -> ActionDef {
    ActionDef {
        id,
        title: "Test action",
        description: "Test.",
        toolset: Toolset::Messages,
        scope: Scope::Messages,
        access,
        risk: Risk::Low,
        confirm,
        rate,
        target: Target::None,
        tainted,
        idempotent: false,
        open_world: false,
        input: schema,
        check: no_check,
        run: echo,
    }
}

static TEST_ACTIONS: &[ActionDef] = &[
    def("t.read", Access::Read, ConfirmRule::Never, RateClass::Read, true),
    def("t.write", Access::Write, ConfirmRule::Never, RateClass::Write, false),
    def("t.first", Access::Write, ConfirmRule::FirstUse, RateClass::Write, false),
    def("t.always", Access::Write, ConfirmRule::Always, RateClass::Write, false),
    def("t.sensitive", Access::Write, ConfirmRule::Never, RateClass::Sensitive, false),
    ActionDef {
        target: Target::OptionalDevice,
        ..def("t.maybe_device", Access::Read, ConfirmRule::Never, RateClass::Read, false)
    },
];

struct Setup {
    gw: Gateway,
    host: Arc<FakeHost>,
    caller: Caller,
    client_id: String,
}

fn setup(host: FakeHost, grants: &[(Scope, Access)]) -> Setup {
    setup_with(host, grants, TEST_ACTIONS)
}

/// With the real actions and a Deck of a plain tile, a shut-down tile, a
/// restart tile, a command tile and the touchpad.
fn deck_setup(host: FakeHost, grants: &[(Scope, Access)]) -> Setup {
    {
        let mut tiles = host.tiles.lock().unwrap();
        for (id, label, action) in [
            ("play", "Play", DeckAction::MediaPlayPause),
            ("night", "Night", DeckAction::ShutDownPc),
            ("restart", "Restart", DeckAction::RestartPc),
            ("backup", "Back up", DeckAction::RunCommand { command: "backup.bat".into() }),
            ("pad", "Touchpad", DeckAction::Touchpad),
        ] {
            tiles.insert(id.into(), DeckTile { label: label.into(), action });
        }
    }
    setup_with(host, grants, nectarlink_actions::registry::all())
}

fn setup_with(host: FakeHost, grants: &[(Scope, Access)], actions: &'static [ActionDef]) -> Setup {
    let store = Arc::new(Store::in_memory().unwrap());
    let grants: BTreeSet<Grant> = grants.iter().map(|(s, a)| Grant::new(*s, *a)).collect();
    let (client, token) = store.create_client("test-agent", "Test agent", "cli", &grants).unwrap();
    let host = Arc::new(host);
    let gw = Gateway::with_actions(host.clone(), store, actions);
    gw.set_switches(Switches { enabled: true, read_only: false });
    Setup { gw, host, caller: Caller { token, channel: "cli".into() }, client_id: client.id }
}

async fn code(s: &Setup, action: &str, args: Value) -> Code {
    s.gw.invoke(&s.caller, action, args).await.expect_err("should fail").code
}

#[tokio::test]
async fn nothing_works_while_agent_access_is_off_or_with_a_wrong_token() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Write)]);
    s.gw.set_switches(Switches { enabled: false, read_only: false });
    assert_eq!(code(&s, "t.read", json!({})).await, Code::AgentAccessOff);
    s.gw.set_switches(Switches { enabled: true, read_only: false });
    let stranger = Caller { token: "0".repeat(64), channel: "http".into() };
    assert_eq!(s.gw.invoke(&stranger, "t.read", json!({})).await.unwrap_err().code, Code::Unauthenticated);
    assert_eq!(code(&s, "t.nope", json!({})).await, Code::UnknownAction);
    assert!(s.gw.invoke(&s.caller, "t.read", json!({})).await.is_ok());
    // Tool names work as well as ids.
    assert!(s.gw.invoke(&s.caller, "t_read", json!({})).await.is_ok());
}

#[tokio::test]
async fn the_app_shows_an_agent_who_it_is_without_its_token() {
    let s = setup(FakeHost::default(), &[]);
    let hash = nectarlink_actions::store::token_hash(&s.caller.token);
    let nonce = "0".repeat(32);
    let who = nectarlink_actions::hello::who(&hash);
    assert_eq!(s.gw.hello(&who, &nonce, 7).ok(), nectarlink_actions::hello::proof(&hash, &nonce, 7));
    assert_eq!(s.gw.hello("someone", &nonce, 7).unwrap_err().code, Code::Unauthenticated);
    assert_eq!(s.gw.hello(&who, "", 7).unwrap_err().code, Code::InvalidArguments);
    s.gw.set_switches(Switches { enabled: false, read_only: false });
    assert_eq!(s.gw.hello(&who, &nonce, 7).unwrap_err().code, Code::AgentAccessOff);
}

#[tokio::test]
async fn scopes_and_read_only_stop_writes() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Read)]);
    assert!(s.gw.invoke(&s.caller, "t.read", json!({})).await.is_ok());
    let err = s.gw.invoke(&s.caller, "t.write", json!({})).await.unwrap_err();
    assert_eq!(err.code, Code::ScopeDenied);
    assert!(err.user_action.is_some());

    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Write)]);
    s.gw.set_switches(Switches { enabled: true, read_only: true });
    assert_eq!(code(&s, "t.write", json!({})).await, Code::ReadOnly);
    assert!(s.gw.invoke(&s.caller, "t.read", json!({})).await.is_ok(), "reads still work");
    // Read-only also hides writes from the list.
    let client = s.gw.store().client(&s.client_id).unwrap().unwrap();
    assert!(s.gw.visible(&client).iter().all(|a| a.access == Access::Read));
}

#[tokio::test]
async fn always_asks_every_time_and_a_no_is_final() {
    let host = FakeHost::default();
    host.answers.lock().unwrap().extend([Decision::Deny, Decision::Allow]);
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    // Answers are popped from the end: Allow first.
    let out = s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi" })).await.unwrap();
    assert_eq!(out["echo"]["body"], "hi");
    assert_eq!(code(&s, "t.always", json!({ "body": "hi" })).await, Code::ConfirmDenied);
    let asked = s.host.asked.lock().unwrap();
    assert_eq!(asked.len(), 2, "asked both times");
    assert_eq!(
        asked[0].details,
        vec![("body".to_owned(), "hi".to_owned())],
        "the window shows the arguments"
    );
    assert!(!asked[0].can_remember);
}

/// Opens a `t.always` approval, runs `change` while the user is deciding,
/// then the user says yes: the error code that comes back, if any.
async fn code_after_approving(change: impl FnOnce(&Setup)) -> Option<Code> {
    let host = FakeHost {
        answers: Mutex::new(vec![Decision::Allow]),
        delay: Duration::from_millis(250),
        ..Default::default()
    };
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    let invoke = s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi" }));
    let meanwhile = async {
        for _ in 0..100 {
            if !s.host.asked.lock().unwrap().is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(s.host.asked.lock().unwrap().len(), 1, "the confirmation is open");
        change(&s);
    };
    let (result, ()) = tokio::join!(invoke, meanwhile);
    result.err().map(|e| e.code)
}

#[tokio::test]
async fn access_taken_away_while_the_user_decides_wins_over_the_approval() {
    assert_eq!(code_after_approving(|_| {}).await, None, "nothing changed: it runs");
    assert_eq!(
        code_after_approving(|s| {
            let mut client = s.gw.store().client(&s.client_id).unwrap().unwrap();
            client.paused = true;
            s.gw.store().update_client(&client).unwrap();
        })
        .await,
        Some(Code::ClientPaused)
    );
    // Turning agent access off drops every open confirmation.
    assert_eq!(
        code_after_approving(|s| s.gw.set_switches(Switches { enabled: false, read_only: false })).await,
        Some(Code::NotFound)
    );
    assert_eq!(
        code_after_approving(|s| s.gw.set_switches(Switches { enabled: true, read_only: true })).await,
        Some(Code::ReadOnly)
    );
    assert_eq!(
        code_after_approving(|s| {
            s.gw.store().rotate_token(&s.client_id).unwrap();
        })
        .await,
        Some(Code::Unauthenticated),
        "a new key cuts off the old one"
    );
    assert_eq!(
        code_after_approving(|s| {
            let mut client = s.gw.store().client(&s.client_id).unwrap().unwrap();
            client.grants = [Grant::new(Scope::Messages, Access::Read)].into_iter().collect();
            s.gw.store().update_client(&client).unwrap();
        })
        .await,
        Some(Code::ScopeDenied)
    );
}

#[tokio::test]
async fn first_use_can_be_remembered() {
    let host = FakeHost::default();
    host.answers.lock().unwrap().push(Decision::AllowAlways);
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    s.gw.invoke(&s.caller, "t.first", json!({})).await.unwrap();
    s.gw.invoke(&s.caller, "t.first", json!({})).await.unwrap();
    assert_eq!(s.host.asked.lock().unwrap().len(), 1, "not asked again");
    assert!(s.host.asked.lock().unwrap()[0].can_remember);
}

#[tokio::test]
async fn three_denials_pause_the_agent() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Write)]);
    for _ in 0..3 {
        assert_eq!(code(&s, "t.always", json!({})).await, Code::ConfirmDenied);
    }
    assert_eq!(code(&s, "t.read", json!({})).await, Code::ClientPaused);
}

#[tokio::test]
async fn requests_closed_without_an_answer_dont_pause_the_agent() {
    // The app answers Expired for every waiting request when agent access is
    // turned off or the app quits: nobody said no.
    let host = FakeHost::default();
    host.answers.lock().unwrap().extend([Decision::Expired, Decision::Expired, Decision::Expired]);
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    for _ in 0..3 {
        assert_eq!(code(&s, "t.always", json!({})).await, Code::ConfirmTimeout);
    }
    assert!(s.gw.invoke(&s.caller, "t.read", json!({})).await.is_ok(), "not paused");
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_request_can_be_picked_up_only_with_the_same_arguments() {
    let host = FakeHost { silent: true, ..Default::default() };
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    let err = s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi" })).await.unwrap_err();
    assert_eq!(err.code, Code::ConfirmationPending);
    let id = err.details.unwrap()["confirmation_id"].as_str().unwrap().to_owned();
    // Different arguments under the same approval are refused.
    let err =
        s.gw.invoke(&s.caller, "t.always", json!({ "body": "other", "confirmation_id": id }))
            .await
            .unwrap_err();
    assert_eq!(err.code, Code::InvalidArguments);
    // The same ones wait again, and it's still pending (nobody answered).
    let err =
        s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi", "confirmation_id": id })).await.unwrap_err();
    assert_eq!(err.code, Code::ConfirmationPending);
    assert_eq!(s.host.asked.lock().unwrap().len(), 1, "asked once");
}

#[tokio::test(start_paused = true)]
async fn one_approval_runs_the_action_once_however_many_requests_carry_it() {
    use nectarlink_actions::gateway::CONFIRM_WAIT;
    // The user answers after the first request has stopped waiting, while
    // several requests carrying its confirmation wait together.
    let host = FakeHost {
        answers: Mutex::new(vec![Decision::Allow]),
        delay: CONFIRM_WAIT + CONFIRM_WAIT / 2,
        ..Default::default()
    };
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    let err = s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi" })).await.unwrap_err();
    assert_eq!(err.code, Code::ConfirmationPending);
    let id = err.details.unwrap()["confirmation_id"].as_str().unwrap().to_owned();
    let args = json!({ "body": "hi", "confirmation_id": id });
    let (a, b, c) = tokio::join!(
        s.gw.invoke(&s.caller, "t.always", args.clone()),
        s.gw.invoke(&s.caller, "t.always", args.clone()),
        s.gw.invoke(&s.caller, "t.always", args.clone()),
    );
    let results = [a, b, c];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1, "one approval, one run");
    for r in results.iter().filter_map(|r| r.as_ref().err()) {
        assert_eq!(r.code, Code::NotFound);
    }
}

/// The window outlasts the call: what the user answers then still counts, but runs nothing.
#[tokio::test(start_paused = true)]
async fn an_answer_that_comes_late_still_counts() {
    use nectarlink_actions::gateway::{CONFIRM_EXPIRES_S, CONFIRM_WAIT};
    // Popped from the end: allowed once, always allowed, then no three times.
    let host = FakeHost {
        answers: Mutex::new(vec![
            Decision::Deny,
            Decision::Deny,
            Decision::Deny,
            Decision::AllowAlways,
            Decision::Allow,
        ]),
        delay: CONFIRM_WAIT + CONFIRM_WAIT / 2,
        ..Default::default()
    };
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    let decisions = || -> Vec<String> {
        s.gw.store().activity(None, 20).unwrap().into_iter().map(|a| a.decision).collect()
    };
    let remembered = || remembers_a_tile(&s);
    let pressed = || s.host.pressed.lock().unwrap().len();

    assert_eq!(press(&s, "play").await.unwrap_err().code, Code::ConfirmationPending);
    tokio::time::sleep(CONFIRM_WAIT).await;
    assert!(s.host.pressed.lock().unwrap().is_empty(), "allowing late runs nothing");
    assert!(!remembered());
    assert_eq!(decisions(), ["confirm_late", "confirm_pending"]);
    assert_eq!(s.host.late.lock().unwrap().len(), 1);
    // Asked for again, that answer is its own, and is used up.
    press(&s, "play").await.unwrap();
    assert_eq!((pressed(), s.host.asked.lock().unwrap().len()), (1, 1));

    assert_eq!(press(&s, "play").await.unwrap_err().code, Code::ConfirmationPending);
    tokio::time::sleep(CONFIRM_WAIT).await;
    assert_eq!(pressed(), 1);
    assert!(remembered(), "always is for the next time");

    // Three late no's pause the agent, one for each window.
    tokio::time::sleep(Duration::from_secs(CONFIRM_EXPIRES_S)).await;
    s.gw.store().change_client(&s.client_id, |c| c.remembered.clear()).unwrap();
    for then in [Code::ConfirmDenied, Code::ConfirmDenied, Code::ClientPaused] {
        assert_eq!(press(&s, "play").await.unwrap_err().code, Code::ConfirmationPending);
        tokio::time::sleep(CONFIRM_WAIT).await;
        assert_eq!(decisions()[0], "confirm_denied");
        assert_eq!(press(&s, "play").await.unwrap_err().code, then);
    }
    assert_eq!(pressed(), 1);
}

/// An agent that comes back for its answer gets it, and a no is counted only once.
#[tokio::test(start_paused = true)]
async fn a_late_answer_waits_for_the_agent_and_counts_once() {
    use nectarlink_actions::gateway::CONFIRM_WAIT;
    let host = FakeHost {
        answers: Mutex::new(vec![Decision::Allow, Decision::Deny]),
        delay: CONFIRM_WAIT + CONFIRM_WAIT / 2,
        ..Default::default()
    };
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    for expected in [Some(Code::ConfirmDenied), None] {
        let err = s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi" })).await.unwrap_err();
        let id = err.details.unwrap()["confirmation_id"].as_str().unwrap().to_owned();
        tokio::time::sleep(CONFIRM_WAIT).await;
        let args = json!({ "body": "hi", "confirmation_id": id });
        assert_eq!(s.gw.invoke(&s.caller, "t.always", args).await.err().map(|e| e.code), expected);
    }
    assert!(s.gw.invoke(&s.caller, "t.read", json!({})).await.is_ok(), "one no, not two or three");
}

/// The same request made twice is one question, and only so many wait at a time.
#[tokio::test(start_paused = true)]
async fn an_agent_has_three_questions_open_at_most() {
    let host = FakeHost { silent: true, ..Default::default() };
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    let ask = |body: &'static str| s.gw.invoke(&s.caller, "t.always", json!({ "body": body }));
    let id = |e: nectarlink_actions::ActionError| e.details.unwrap()["confirmation_id"].clone();
    let (a, again) = tokio::join!(ask("a"), ask("a"));
    assert_eq!(id(a.unwrap_err()), id(again.unwrap_err()));
    assert_eq!(s.host.asked.lock().unwrap().len(), 1);
    let (a, b, c) = tokio::join!(ask("a"), ask("b"), ask("c"));
    for asked in [a, b, c] {
        assert_eq!(asked.unwrap_err().code, Code::ConfirmationPending);
    }
    assert_eq!(ask("d").await.unwrap_err().code, Code::RateLimited);
    assert_eq!(s.host.asked.lock().unwrap().len(), 3);
}

/// What an agent may no longer do isn't asked about any more.
#[tokio::test(start_paused = true)]
async fn questions_go_when_the_agent_may_not_do_it_any_more() {
    let changes: [fn(&Setup); 4] = [
        |s| {
            s.gw.store().change_client(&s.client_id, |c| c.paused = true).unwrap();
            s.gw.client_changed(&s.client_id);
        },
        |s| {
            s.gw.store().change_client(&s.client_id, |c| c.grants.clear()).unwrap();
            s.gw.client_changed(&s.client_id);
        },
        |s| {
            s.gw.store().delete_client(&s.client_id).unwrap();
            s.gw.client_changed(&s.client_id);
        },
        |s| s.gw.set_switches(Switches { enabled: true, read_only: true }),
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let host = FakeHost { silent: true, ..Default::default() };
        let s = setup(host, &[(Scope::Messages, Access::Write)]);
        assert_eq!(code(&s, "t.always", json!({})).await, Code::ConfirmationPending);
        s.gw.client_changed(&s.client_id);
        assert!(s.host.withdrawn.lock().unwrap().is_empty(), "nothing changed");
        change(&s);
        let asked = s.host.asked.lock().unwrap()[0].id.clone();
        assert_eq!(*s.host.withdrawn.lock().unwrap(), [asked], "change {n}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_waits_for_events_in_four_calls_at_most() {
    let s = setup_with(
        FakeHost::default(),
        &[(Scope::Devices, Access::Read)],
        nectarlink_actions::registry::all(),
    );
    let wait = || s.gw.invoke(&s.caller, "events.wait", json!({ "wait_s": 5 }));
    let (a, b, c, d, e) = tokio::join!(wait(), wait(), wait(), wait(), wait());
    let refused: Vec<Code> = [a, b, c, d, e].into_iter().filter_map(|r| r.err()).map(|e| e.code).collect();
    assert_eq!(refused, [Code::RateLimited]);
    assert!(wait().await.is_ok(), "they're over");
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_confirmation_expires() {
    use nectarlink_actions::gateway::CONFIRM_EXPIRES_S;
    let host = FakeHost { silent: true, ..Default::default() };
    let s = setup(host, &[(Scope::Messages, Access::Write)]);
    let err = s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi" })).await.unwrap_err();
    assert_eq!(err.code, Code::ConfirmationPending);
    let id = err.details.unwrap()["confirmation_id"].as_str().unwrap().to_owned();

    tokio::time::advance(Duration::from_secs(CONFIRM_EXPIRES_S + 1)).await;
    tokio::task::yield_now().await;
    let err =
        s.gw.invoke(&s.caller, "t.always", json!({ "body": "hi", "confirmation_id": id })).await.unwrap_err();
    assert_eq!(err.code, Code::NotFound, "the confirmation is no longer usable");
}

#[tokio::test]
async fn sensitive_calls_are_rate_limited() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Write)]);
    for _ in 0..5 {
        s.gw.invoke(&s.caller, "t.sensitive", json!({})).await.unwrap();
    }
    let err = s.gw.invoke(&s.caller, "t.sensitive", json!({})).await.unwrap_err();
    assert_eq!(err.code, Code::RateLimited);
    assert!(err.details.unwrap()["retry_after_ms"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn outside_text_is_flagged_and_everything_is_logged_without_content() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Read)]);
    let out = s.gw.invoke(&s.caller, "t.read", json!({ "body": "a private message" })).await.unwrap();
    assert!(out["_notice"].as_str().unwrap().contains("data"));
    let _ = s.gw.invoke(&s.caller, "t.write", json!({})).await;
    let log = s.gw.store().activity(None, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].decision, "scope_denied");
    assert_eq!(log[1].decision, "ok");
    assert_eq!(log[1].summary, "body=17 chars");
    assert!(!log.iter().any(|a| a.summary.contains("private")));
}

fn slow(_ctx: nectarlink_actions::Ctx, _args: Value) -> nectarlink_actions::def::HandlerFuture {
    Box::pin(std::future::pending())
}

static SLOW: &[ActionDef] =
    &[ActionDef { run: slow, ..def("t.slow", Access::Write, ConfirmRule::Never, RateClass::Write, false) }];

#[tokio::test(start_paused = true)]
async fn a_call_that_is_cut_off_or_takes_too_long_still_leaves_a_row() {
    let s = setup_with(FakeHost::default(), &[(Scope::Messages, Access::Write)], SLOW);
    // The connection gave up first.
    let cut = tokio::time::timeout(Duration::from_secs(5), s.gw.invoke(&s.caller, "t.slow", json!({}))).await;
    assert!(cut.is_err());
    // The gateway's own limit.
    assert_eq!(code(&s, "t.slow", json!({})).await, Code::Timeout);
    let log = s.gw.store().activity(None, 10).unwrap();
    assert_eq!(log.len(), 2);
    for row in &log {
        assert_eq!((row.action.as_str(), row.decision.as_str()), ("t.slow", "timeout"));
        assert_eq!(row.error_code.as_deref(), Some("TIMEOUT"));
    }
    assert_eq!(s.host.called.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn refused_calls_cant_fill_the_log() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Read)]);
    s.gw.invoke(&s.caller, "t.read", json!({ "body": "looked" })).await.unwrap();
    for i in 0..1_000 {
        let action = if i % 2 == 0 { "x.y".to_owned() } else { format!("made.up{i}") };
        s.gw.invoke(&s.caller, &action, json!({})).await.unwrap_err();
    }
    assert_eq!(code(&s, "t.write", json!({})).await, Code::RateLimited);
    tokio::time::sleep(Duration::from_secs(61)).await;
    let log = s.gw.store().activity(None, 100).unwrap();
    assert_eq!(log.len(), 7, "the read, five refusals and one row for the rest");
    assert_eq!(log[6].action, "t.read");
    assert_eq!(log[0].action, "996 more calls");
    assert_eq!(log[0].decision, "refused");
    assert_eq!(log[0].summary, "an unknown action, t.write");
}

#[tokio::test]
async fn what_cant_work_is_refused_before_anyone_is_asked() {
    let all: Vec<(Scope, Access)> = Scope::ALL.into_iter().map(|s| (s, Access::Write)).collect();
    let s = setup_with(FakeHost::default(), &all, nectarlink_actions::registry::all());
    let mut asking = 0;
    for a in nectarlink_actions::registry::all().iter().filter(|a| a.confirm != ConfirmRule::Never) {
        asking += 1;
        // Lifts the minute's limits: each action gets fresh ones.
        let s = setup_with(FakeHost::default(), &all, nectarlink_actions::registry::all());
        let refused = code(&s, a.id, json!({ "no_such_argument": 1 })).await;
        assert_eq!(refused, Code::InvalidArguments, "{}", a.id);
        assert!(s.host.asked.lock().unwrap().is_empty(), "{}", a.id);
    }
    assert!(asking >= 20, "{asking}");
    let long = "a".repeat(4_001);
    for (action, args) in [
        ("sms.send", json!({ "to": ["call me"], "body": "hi" })),
        ("sms.send", json!({ "to": [], "body": "hi" })),
        ("sms.send", json!({ "to": ["+15550100"], "body": "a".repeat(1_601) })),
        // Nothing is left of it once what can't be seen is gone.
        ("sms.send", json!({ "to": ["+15550100"], "body": "\u{E0041}\u{202E}" })),
        ("chat.reply", json!({ "thread": "chat:a:b", "text": long })),
        ("notification.reply", json!({ "key": "k", "action": "r", "text": long })),
        ("call.dial", json!({ "number": "home" })),
        ("call.control", json!({ "call": "c", "command": "dtmf", "digit": "12" })),
        ("link.open", json!({ "url": "file:///etc/passwd" })),
        ("files.send", json!({ "paths": ["relative.txt"] })),
        ("phone.settings_set", json!({ "setting": "wifi" })),
        ("photos.delete", json!({ "ids": [] })),
        ("storage.rename", json!({ "from": "Download/a", "to": "../b" })),
        ("storage.delete", json!({ "path": "" })),
    ] {
        assert_eq!(code(&s, action, args.clone()).await, Code::InvalidArguments, "{action} {args}");
    }
    assert!(s.host.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_optional_device_is_only_looked_up_when_named() {
    let s = setup(FakeHost::default(), &[(Scope::Messages, Access::Read)]);
    // No device named: it runs for this PC, without needing a node.
    assert!(s.gw.invoke(&s.caller, "t.maybe_device", json!({})).await.is_ok());
    assert!(s.gw.invoke(&s.caller, "t.maybe_device", json!({ "device": " " })).await.is_ok());
    // A device named must be found first, and the app isn't ready here.
    assert_eq!(code(&s, "t.maybe_device", json!({ "device": "Pixel" })).await, Code::AppNotReady);
}

fn pairs(lines: &[(&str, &str)]) -> Vec<(String, String)> {
    lines.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

async fn press(s: &Setup, tile: &str) -> Result<Value, nectarlink_actions::ActionError> {
    s.gw.invoke(&s.caller, "deck.run", json!({ "tile": tile })).await
}

#[tokio::test]
async fn agent_plain_tile_is_remembered_after_allow_always() {
    let host = FakeHost::default();
    host.answers.lock().unwrap().push(Decision::AllowAlways);
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    press(&s, "play").await.unwrap();
    press(&s, "play").await.unwrap();
    let asked = s.host.asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "not asked again");
    assert!(asked[0].can_remember);
    assert_eq!(asked[0].details, pairs(&[("Tile", "Play")]), "the window names the tile, not its id");
    assert_eq!(*s.host.pressed.lock().unwrap(), ["play", "play"]);
}

fn remembers_a_tile(s: &Setup) -> bool {
    let client = s.gw.store().client(&s.client_id).unwrap().unwrap();
    assert!(!client.remembered.contains("deck.run"), "never for the whole Deck");
    client.remembered.iter().any(|r| r.starts_with("deck.run#"))
}

/// "Always allow" is for one tile, and for what it did then.
#[tokio::test]
async fn agent_other_and_changed_tiles_are_asked_about() {
    let host = FakeHost::default();
    host.answers.lock().unwrap().extend([Decision::AllowAlways; 3]);
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    let set = |id: &str, action| {
        s.host.tiles.lock().unwrap().insert(id.into(), DeckTile { label: "Play".into(), action });
    };
    set("mute", DeckAction::VolumeMute);
    let asked = || s.host.asked.lock().unwrap().len();
    press(&s, "play").await.unwrap();
    press(&s, "mute").await.unwrap();
    assert_eq!(asked(), 2);
    set("play", DeckAction::OpenUrl { url: "https://example.com".into() });
    press(&s, "play").await.unwrap();
    press(&s, "play").await.unwrap();
    press(&s, "mute").await.unwrap();
    assert_eq!(asked(), 3);
    let client = s.gw.store().client(&s.client_id).unwrap().unwrap();
    assert_eq!(client.remembered.len(), 2, "the old answer for the changed tile is gone");
}

#[tokio::test]
async fn agent_tile_that_types_is_asked_about_every_time() {
    let host = FakeHost::default();
    host.answers.lock().unwrap().extend([Decision::AllowAlways; 2]);
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    let action = DeckAction::TypeText { text: "secret".into() };
    s.host.tiles.lock().unwrap().insert("sign".into(), DeckTile { label: "Sign".into(), action });
    press(&s, "sign").await.unwrap();
    press(&s, "sign").await.unwrap();
    let asked = s.host.asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].details, pairs(&[("Tile", "Sign"), ("Does", "Types text")]), "not what it types");
}

#[tokio::test]
async fn agent_shut_down_tile_needs_pc_power() {
    let s = deck_setup(FakeHost::default(), &[(Scope::Deck, Access::Write)]);
    let err = press(&s, "night").await.unwrap_err();
    assert_eq!(err.code, Code::ScopeDenied);
    assert_eq!(err.details.unwrap()["scope"], "pc_actions:write");
    assert!(s.host.asked.lock().unwrap().is_empty(), "refused before asking");
    assert!(s.host.pressed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn agent_shut_down_tile_always_asks() {
    let host = FakeHost::default();
    // Popped from the end: "Always allow" for the plain tile, then for the
    // shut-down tile (as an older window might send), then once, then no.
    host.answers.lock().unwrap().extend([
        Decision::Deny,
        Decision::Allow,
        Decision::AllowAlways,
        Decision::AllowAlways,
    ]);
    let s = deck_setup(host, &[(Scope::Deck, Access::Write), (Scope::PcActions, Access::Write)]);
    press(&s, "play").await.unwrap();
    press(&s, "night").await.unwrap();
    press(&s, "night").await.unwrap();
    assert_eq!(press(&s, "night").await.unwrap_err().code, Code::ConfirmDenied);
    let asked = s.host.asked.lock().unwrap();
    assert_eq!(asked.len(), 4, "the shut-down tile asked every time");
    for request in &asked[1..] {
        assert!(!request.can_remember);
        assert_eq!(request.details, pairs(&[("Tile", "Night"), ("Does", "Shuts down the PC")]));
    }
    assert_eq!(*s.host.pressed.lock().unwrap(), ["play", "night", "night"]);
    // Only the plain tile's approval was kept.
    assert!(remembers_a_tile(&s));
}

#[tokio::test]
async fn agent_restart_tile_is_refused_without_asking() {
    let s =
        deck_setup(FakeHost::default(), &[(Scope::Deck, Access::Write), (Scope::PcActions, Access::Write)]);
    assert_eq!(press(&s, "restart").await.unwrap_err().code, Code::Unsupported);
    assert!(s.host.asked.lock().unwrap().is_empty());
    assert!(s.host.pressed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn agent_touchpad_tile_is_refused_without_asking() {
    let s = deck_setup(FakeHost::default(), &[(Scope::Deck, Access::Write)]);
    assert_eq!(press(&s, "pad").await.unwrap_err().code, Code::Unsupported);
    assert!(s.host.asked.lock().unwrap().is_empty());
    assert!(s.host.pressed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn agent_command_tile_needs_the_commands_switch_checked() {
    // The commands switch is per device and needs the app's node; without
    // it, a command tile is refused before anyone is asked.
    let host = FakeHost::default();
    host.answers.lock().unwrap().push(Decision::AllowAlways);
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    press(&s, "play").await.unwrap();
    assert_eq!(press(&s, "backup").await.unwrap_err().code, Code::AppNotReady);
    assert_eq!(s.host.asked.lock().unwrap().len(), 1);
    assert_eq!(*s.host.pressed.lock().unwrap(), ["play"]);
}

#[tokio::test]
async fn agent_unknown_tile_is_not_found_before_asking() {
    let s = deck_setup(FakeHost::default(), &[(Scope::Deck, Access::Write)]);
    assert_eq!(press(&s, "nope").await.unwrap_err().code, Code::NotFound);
    assert!(s.host.asked.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn agent_tile_changed_while_asking_does_not_run() {
    let host = FakeHost {
        answers: Mutex::new(vec![Decision::Allow]),
        delay: Duration::from_secs(5),
        ..Default::default()
    };
    let s = deck_setup(host, &[(Scope::Deck, Access::Write), (Scope::PcActions, Access::Write)]);
    let edit = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        s.host
            .tiles
            .lock()
            .unwrap()
            .insert("play".into(), DeckTile { label: "Play".into(), action: DeckAction::ShutDownPc });
    };
    let (out, ()) = tokio::join!(press(&s, "play"), edit);
    assert_eq!(out.unwrap_err().code, Code::InvalidArguments);
    assert!(s.host.pressed.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn agent_pending_approval_covers_the_tile_as_shown() {
    let host = FakeHost { silent: true, ..Default::default() };
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    let err = press(&s, "play").await.unwrap_err();
    assert_eq!(err.code, Code::ConfirmationPending);
    let id = err.details.unwrap()["confirmation_id"].as_str().unwrap().to_owned();
    s.host
        .tiles
        .lock()
        .unwrap()
        .insert("play".into(), DeckTile { label: "Pause".into(), action: DeckAction::MediaPlayPause });
    let err = s.gw.invoke(&s.caller, "deck.run", json!({ "tile": "play", "confirmation_id": id })).await;
    assert_eq!(err.unwrap_err().code, Code::InvalidArguments);
    assert!(s.host.pressed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn transfers_list_filters_by_client_devices_and_marks_names_untrusted() {
    let dev_a = DeviceId([1; 32]);
    let dev_b = DeviceId([2; 32]);
    let host = FakeHost::default();
    *host.transfers.lock().unwrap() = vec![
        json!({ "id": "t-a", "device": dev_a.to_string(), "names": ["a.txt"], "state": "running" }),
        json!({ "id": "t-b", "device": dev_b.to_string(), "names": ["b.txt"], "state": "running" }),
    ];
    let s = setup_with(host, &[(Scope::Files, Access::Read)], nectarlink_actions::registry::all());
    let mut limited = s.gw.store().client(&s.client_id).unwrap().unwrap();
    limited.devices = Some([dev_a.to_string()].into_iter().collect());
    s.gw.store().update_client(&limited).unwrap();

    let out = s.gw.invoke(&s.caller, "transfers.list", json!({})).await.unwrap();
    let list = out["transfers"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], "t-a");
    assert_eq!(out["_untrusted"], json!(["transfers[].names", "transfers[].saved"]));
}

#[tokio::test]
async fn notifications_history_filters_by_client_devices_and_redacts_codes() {
    let dev_a = DeviceId([1; 32]);
    let dev_b = DeviceId([2; 32]);
    let note = |key: &str, text: &str| Notification {
        key: key.into(),
        app: "com.bank".into(),
        app_name: "Bank".into(),
        title: Some("Sign-in".into()),
        text: Some(text.into()),
        sub: None,
        when: 1,
        actions: Vec::new(),
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: None,
    };
    let host = FakeHost::default();
    *host.history.lock().unwrap() =
        vec![(dev_a, note("n-a", "Your login code is 482913")), (dev_b, note("n-b", "Other phone alert"))];
    let s = setup_with(host, &[(Scope::Notifications, Access::Read)], nectarlink_actions::registry::all());
    let mut limited = s.gw.store().client(&s.client_id).unwrap().unwrap();
    limited.devices = Some([dev_a.to_string()].into_iter().collect());
    s.gw.store().update_client(&limited).unwrap();

    let out = s.gw.invoke(&s.caller, "notifications.history", json!({})).await.unwrap();
    let list = out["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    let key = list[0]["key"].as_str().unwrap();
    assert!(key.starts_with("note-") && !key.contains("n-a"), "a key of our own, without the app's text");
    assert!(!list[0]["body"].as_str().unwrap().contains("482913"));

    // A search finds the words around a hidden code, and no part of it.
    for (query, found) in [("login code", 1), ("4", 0), ("48", 0), ("482913", 0)] {
        let out = s.gw.invoke(&s.caller, "notifications.history", json!({ "query": query })).await.unwrap();
        assert_eq!(out["notifications"].as_array().unwrap().len(), found, "{query}");
    }
}

/// The local automation API has a switch of its own: neither agent access nor read-only for agents
/// is about it.
#[tokio::test(start_paused = true)]
async fn the_local_api_passes_the_gateway_with_agent_access_off() {
    use std::sync::atomic::Ordering::SeqCst;
    let host =
        FakeHost { answers: Mutex::new(vec![Decision::Deny, Decision::AllowAlways]), ..Default::default() };
    let s = deck_setup(host, &[]);
    s.gw.set_switches(Switches { enabled: false, read_only: true });
    s.gw.api("clipboard.set", json!({ "text": "hi" })).await.unwrap().done(true);
    // A tile is asked about until it's always allowed, one with a command or a restart as for agents.
    for _ in 0..2 {
        s.gw.api("deck.run", json!({ "tile": "play" })).await.unwrap().done(true);
    }
    assert_eq!(s.host.asked.lock().unwrap().len(), 1);
    assert!(s.host.asked.lock().unwrap()[0].api);
    assert_eq!(s.gw.api("deck.run", json!({ "tile": "restart" })).await.unwrap_err().code, Code::Unsupported);
    assert_eq!(s.gw.api("deck.run", json!({ "tile": "night" })).await.unwrap_err().code, Code::ConfirmDenied);
    // Without a phone that may run commands here: the user's yes is what counts.
    assert_eq!(
        s.gw.api("deck.run", json!({ "tile": "backup" })).await.unwrap_err().code,
        Code::ConfirmDenied
    );
    assert!(s.host.pressed.lock().unwrap().is_empty(), "the app does it, not the gateway");
    let rows = s.gw.store().activity(None, 10).unwrap();
    let decisions: Vec<&str> = rows.iter().map(|row| row.decision.as_str()).collect();
    assert_eq!(decisions, ["confirm_denied", "confirm_denied", "error", "ok", "ok", "ok"]);
    assert!(!rows[5].summary.contains("hi"), "{}", rows[5].summary);

    // Left without saying how it went, it's in the log as cut off.
    drop(s.gw.api("deck.run", json!({ "tile": "play" })).await.unwrap());
    assert_eq!(s.gw.store().activity(None, 1).unwrap()[0].decision, "timeout");

    let api = nectarlink_actions::store::API_CLIENT;
    s.gw.store().change_client(api, |c| c.paused = true).unwrap();
    assert_eq!(s.gw.api("deck.run", json!({ "tile": "play" })).await.unwrap_err().code, Code::ClientPaused);
    s.gw.store().change_client(api, |c| c.paused = false).unwrap();
    s.host.api_off.store(true, SeqCst);
    assert_eq!(s.gw.api("deck.run", json!({ "tile": "play" })).await.unwrap_err().code, Code::Denied);
}

/// Each side's switch ends its own questions and leaves the other's.
#[tokio::test(start_paused = true)]
async fn turning_one_off_leaves_the_others_questions() {
    let s = deck_setup(FakeHost { silent: true, ..Default::default() }, &[(Scope::Deck, Access::Write)]);
    let press = json!({ "tile": "play" });
    assert_eq!(code(&s, "deck.run", press.clone()).await, Code::ConfirmationPending);
    assert_eq!(s.gw.api("deck.run", press).await.unwrap_err().code, Code::ConfirmationPending);
    let ids: Vec<String> = s.host.asked.lock().unwrap().iter().map(|r| r.id.clone()).collect();
    assert_eq!(ids.len(), 2, "each asks for itself");
    s.gw.set_switches(Switches { enabled: false, read_only: false });
    assert_eq!(*s.host.withdrawn.lock().unwrap(), ids[..1]);
    s.gw.api_off();
    assert_eq!(*s.host.withdrawn.lock().unwrap(), ids);
}

/// Turned off while the user decides, a yes comes too late.
#[tokio::test(start_paused = true)]
async fn a_yes_after_the_api_went_off_does_nothing() {
    let host = FakeHost {
        answers: Mutex::new(vec![Decision::Allow]),
        delay: Duration::from_secs(5),
        ..Default::default()
    };
    let s = deck_setup(host, &[]);
    let (asked, ()) = tokio::join!(s.gw.api("deck.run", json!({ "tile": "play" })), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        s.host.api_off.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    assert_eq!(asked.unwrap_err().code, Code::Denied);
}

/// A yes to one part of a request stays good while another part waits, and for one time only.
#[tokio::test(start_paused = true)]
async fn a_yes_isnt_asked_for_again_while_the_rest_waits() {
    let host = FakeHost { answers: Mutex::new(vec![Decision::Allow]), ..Default::default() };
    let s = deck_setup(host, &[]);
    let ask = |action: &'static str| s.gw.api("pc.power", json!({ "action": action }));
    let asked = || s.host.asked.lock().unwrap().len();
    ask("lock").await.unwrap().waits();
    let row = &s.gw.store().activity(None, 1).unwrap()[0];
    assert_eq!(row.decision, "confirm_pending", "it isn't in the log as done or failed");
    assert_eq!(ask("sleep").await.unwrap_err().code, Code::ConfirmDenied, "only for what was allowed");
    assert_eq!(asked(), 2);
    ask("lock").await.unwrap().done(true);
    assert_eq!(asked(), 2, "not asked again");
    assert_eq!(ask("lock").await.unwrap_err().code, Code::ConfirmDenied);
    assert_eq!(asked(), 3, "done once, the next one is a new question");

    // Left too long, it's over.
    s.host.answers.lock().unwrap().push(Decision::Allow);
    ask("hibernate").await.unwrap().waits();
    tokio::time::sleep(Duration::from_secs(nectarlink_actions::gateway::CONFIRM_EXPIRES_S + 1)).await;
    assert_eq!(ask("hibernate").await.unwrap_err().code, Code::ConfirmDenied);
}

/// What nobody is asked about isn't counted as a question: tries while it's paused, and a tool
/// that comes back for the answer.
#[tokio::test(start_paused = true)]
async fn only_questions_count_towards_the_local_apis_limit() {
    let api = nectarlink_actions::store::API_CLIENT;
    let lock_pc = json!({ "action": "lock" });
    let s = deck_setup(FakeHost::default(), &[]);
    s.gw.store().api_client().unwrap();
    s.gw.store().change_client(api, |c| c.asks_paused = true).unwrap();
    for _ in 0..40 {
        assert_eq!(s.gw.api("pc.power", lock_pc.clone()).await.unwrap_err().code, Code::ClientPaused);
    }
    s.gw.store().change_client(api, |c| c.asks_paused = false).unwrap();
    assert_eq!(s.gw.api("pc.power", lock_pc.clone()).await.unwrap_err().code, Code::ConfirmDenied);
    assert_eq!(s.host.asked.lock().unwrap().len(), 1, "resumed, it asks");

    let s = deck_setup(FakeHost { silent: true, ..Default::default() }, &[]);
    for _ in 0..8 {
        let waits = s.gw.api("pc.power", lock_pc.clone()).await.unwrap_err();
        assert_eq!(waits.code, Code::ConfirmationPending);
    }
    let asked = s.host.asked.lock().unwrap().len();
    assert!((1..5).contains(&asked), "{asked} questions for eight tries");
}

/// A program is asked about once, whatever the answer, and the user's later word counts.
#[tokio::test(start_paused = true)]
async fn a_program_is_asked_about_once_for_the_island() {
    // The last one is the first answer.
    let answers = Mutex::new(vec![Decision::Deny, Decision::Allow]);
    let s = deck_setup(FakeHost { answers, ..Default::default() }, &[]);
    let asked = || s.host.asked.lock().unwrap().len();
    for _ in 0..3 {
        assert_eq!(s.gw.island("CC Switch").await.unwrap(), "CC Switch");
    }
    assert_eq!(asked(), 1);
    {
        let asked = s.host.asked.lock().unwrap();
        assert!(asked[0].api && !asked[0].can_remember);
        assert_eq!(asked[0].target, [("app".to_owned(), "CC Switch".to_owned())]);
    }
    assert_eq!(s.gw.island("Build").await.unwrap_err().code, Code::ConfirmDenied);
    for _ in 0..3 {
        assert_eq!(s.gw.island("Build").await.unwrap_err().code, Code::Denied);
    }
    assert_eq!(asked(), 2, "a no is kept too");
    assert_eq!(s.gw.store().activity(None, 10).unwrap().len(), 2, "only the questions are in the log");

    s.gw.store().set_island_program("Build", true).unwrap();
    s.gw.store().set_island_program("CC Switch", false).unwrap();
    assert_eq!(s.gw.island("build").await.unwrap(), "Build");
    assert_eq!(s.gw.island("CC Switch").await.unwrap_err().code, Code::Denied);
    assert_eq!(asked(), 2);

    s.gw.store().change_client(nectarlink_actions::store::API_CLIENT, |c| c.paused = true).unwrap();
    assert_eq!(s.gw.island("Build").await.unwrap_err().code, Code::ClientPaused);
}

/// The answer comes after the program stopped waiting: its next status shows, without a word.
#[tokio::test(start_paused = true)]
async fn a_late_answer_about_a_program_is_kept() {
    let host = FakeHost {
        answers: Mutex::new(vec![Decision::Allow]),
        delay: Duration::from_secs(60),
        ..Default::default()
    };
    let s = deck_setup(host, &[]);
    assert_eq!(s.gw.island("CC Switch").await.unwrap_err().code, Code::ConfirmationPending);
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(s.gw.island("CC Switch").await.unwrap(), "CC Switch");
    assert_eq!(s.host.asked.lock().unwrap().len(), 1);
    assert!(s.host.late.lock().unwrap().is_empty());
}

/// However many names a program gives itself, the list ends somewhere.
#[tokio::test(start_paused = true)]
async fn only_so_many_programs_are_kept_for_the_island() {
    let s = deck_setup(FakeHost::default(), &[]);
    for n in 0..nectarlink_actions::island::MAX_PROGRAMS {
        s.gw.store().set_island_program(&format!("Program {n}"), true).unwrap();
    }
    assert_eq!(s.gw.island("One more").await.unwrap_err().code, Code::RateLimited);
    assert!(s.host.asked.lock().unwrap().is_empty());
    assert!(s.gw.island("Program 3").await.is_ok());
}

/// Three no's to one tool stop what asks, and nothing else: a widget's buttons go on, and so
/// does what the user allowed for good. The user's own pause stops all of it.
#[tokio::test(start_paused = true)]
async fn the_two_pauses_of_the_local_api() {
    let api = nectarlink_actions::store::API_CLIENT;
    let host = FakeHost { answers: Mutex::new(vec![Decision::AllowAlways]), ..Default::default() };
    let s = deck_setup(host, &[(Scope::Deck, Access::Write)]);
    let press = |tile: &'static str| s.gw.api("deck.run", json!({ "tile": tile }));
    let copy = || s.gw.api("clipboard.set", json!({ "text": "hi" }));
    press("play").await.unwrap().done(true);
    for _ in 0..3 {
        assert_eq!(press("night").await.unwrap_err().code, Code::ConfirmDenied);
    }
    let client = s.gw.store().api_client().unwrap();
    assert!(client.asks_paused && !client.paused);

    let asked = || s.host.asked.lock().unwrap().len();
    assert_eq!(asked(), 4);
    for _ in 0..20 {
        assert_eq!(press("backup").await.unwrap_err().code, Code::ClientPaused);
    }
    assert_eq!(asked(), 4, "the user isn't asked");
    let rows = s.gw.store().activity(Some(api), 50).unwrap();
    assert_eq!(rows.iter().filter(|row| row.decision == "refused").count(), 5, "the rest share a row");
    copy().await.unwrap().done(true);
    press("play").await.unwrap().done(true);
    // An agent has its own no's.
    assert_eq!(code(&s, "deck.run", json!({ "tile": "restart" })).await, Code::Unsupported);

    s.gw.store().change_client(api, |c| c.paused = true).unwrap();
    assert_eq!(copy().await.unwrap_err().code, Code::ClientPaused);
    assert_eq!(press("play").await.unwrap_err().code, Code::ClientPaused);

    // Resumed, it asks again.
    s.gw.store()
        .change_client(api, |c| {
            c.paused = false;
            c.asks_paused = false;
        })
        .unwrap();
    copy().await.unwrap().done(true);
    assert_eq!(press("backup").await.unwrap_err().code, Code::ConfirmDenied);
}
