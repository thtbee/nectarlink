// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Setting an iPhone up over Bluetooth: finding it, pairing with it in the
//! system (both show a number), and saying what is left to do on it. One
//! setup at a time; its page follows [`setup_view`].

use std::sync::{Mutex, MutexGuard, mpsc};

use nectarlink_core::DeviceId;
use nectarlink_iphone_radio::{PairError, Phone};
use serde_json::{Value, json};

use super::{changed, set_up};

/// Where a setup is.
#[derive(Debug, Default)]
enum Step {
    /// Nothing is going on.
    #[default]
    Idle,
    /// Looking around; the phones found so far, paired ones first.
    Looking,
    /// Waiting for the system and the iPhone.
    Pairing,
    /// Both show this number: is it the same?
    Code { code: String, answer: mpsc::Sender<bool> },
    /// It didn't work, for this reason (a word for the page).
    Failed(&'static str),
}

#[derive(Default)]
struct Setup {
    /// The NectarLink phone it's for.
    device: Option<DeviceId>,
    step: Step,
    found: Vec<Phone>,
    /// Ends when dropped.
    #[cfg(not(target_os = "macos"))]
    search: Option<nectarlink_iphone_radio::Search>,
    /// Which setup this is: what an earlier one still says is old news.
    turn: u64,
}

static SETUP: Mutex<Option<Setup>> = Mutex::new(None);

/// How long the question waits for an answer here. The iPhone's own question
/// is gone by then as well.
#[cfg_attr(target_os = "macos", allow(dead_code))]
const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

fn with<T>(f: impl FnOnce(&mut Setup) -> T) -> T {
    let mut setup: MutexGuard<'_, Option<Setup>> = SETUP.lock().unwrap_or_else(|e| e.into_inner());
    f(setup.get_or_insert_default())
}

/// Starts looking for the iPhone that is `device` in NectarLink.
pub fn look_for(device: DeviceId) {
    let turn = with(|s| {
        // The one before, and its search, end here.
        *s = Setup { device: Some(device), step: Step::Looking, turn: s.turn + 1, ..Setup::default() };
        s.turn
    });
    changed();
    look(turn);
}

#[cfg(target_os = "macos")]
fn look(_turn: u64) {}

#[cfg(not(target_os = "macos"))]
fn look(turn: u64) {
    // Asking the system for its devices takes a moment.
    nectarlink_core::threads::spawn("iphone-bt-look", move || {
        use nectarlink_iphone_bt::radio::{Adapter, Radio};
        if nectarlink_iphone_radio::SystemRadio::new().adapter() != Adapter::On {
            return fail(turn, "bluetooth");
        }
        nectarlink_iphone_radio::paired_phones().into_iter().for_each(|p| found(turn, p));
        match nectarlink_iphone_radio::search(move |phone| found(turn, phone)) {
            Ok(search) => with(|s| {
                if s.turn == turn && matches!(s.step, Step::Looking) {
                    s.search = Some(search);
                }
            }),
            Err(e) => {
                tracing::warn!(error = %e, "can't look for phones over Bluetooth");
                // A paired one can still be chosen.
                if with(|s| s.turn == turn && s.found.is_empty()) {
                    fail(turn, "failed");
                }
            }
        }
    });
}

/// Adds a phone to what was found, or what's new about it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn found(turn: u64, phone: Phone) {
    let (address, paired) = (phone.address.clone(), phone.paired);
    let news = with(|s| {
        if s.turn != turn {
            return None;
        }
        let news = add(&mut s.found, phone);
        (news && matches!(s.step, Step::Looking)).then_some(s.device)
    });
    let Some(device) = news else { return };
    // At the doorbell the iPhone proved that it's this one: nothing to choose.
    if paired && device.and_then(|d| crate::doorbell::address(&d)).as_deref() == Some(address.as_str()) {
        choose(&address);
    } else {
        changed();
    }
}

/// Puts `phone` in the list: paired ones first, each once. Whether that changed it.
fn add(list: &mut Vec<Phone>, phone: Phone) -> bool {
    if let Some(known) = list.iter_mut().find(|p| p.address == phone.address) {
        // Its name can come after it.
        if *known == phone || phone.name.trim().is_empty() {
            return false;
        }
        *known = phone;
    } else {
        list.push(phone);
    }
    list.sort_by_key(|p| !p.paired);
    true
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn fail(turn: u64, reason: &'static str) {
    let ours = with(|s| {
        if s.turn != turn {
            return false;
        }
        s.step = Step::Failed(reason);
        #[cfg(not(target_os = "macos"))]
        {
            s.search = None;
        }
        true
    });
    if ours {
        changed();
    }
}

/// Goes on with the phone at `address`: pairs with it unless it is already.
pub fn choose(address: &str) {
    let chosen = with(|s| {
        let phone = s.found.iter().find(|p| p.address == address).cloned()?;
        let device = s.device?;
        s.step = Step::Pairing;
        // Looking around and pairing at once gets in each other's way.
        #[cfg(not(target_os = "macos"))]
        {
            s.search = None;
        }
        Some((device, phone, s.turn))
    });
    let Some((device, phone, turn)) = chosen else { return };
    changed();
    if phone.paired {
        done(turn, device, &phone);
    } else {
        pair(turn, device, phone);
    }
}

fn done(turn: u64, device: DeviceId, phone: &Phone) {
    if with(|s| s.turn != turn) {
        return;
    }
    set_up(device, &phone.address, &phone.name);
    with(|s| *s = Setup { turn: s.turn + 1, ..Setup::default() });
    changed();
}

#[cfg(target_os = "macos")]
fn pair(_turn: u64, _device: DeviceId, _phone: Phone) {}

#[cfg(not(target_os = "macos"))]
fn pair(turn: u64, device: DeviceId, phone: Phone) {
    nectarlink_core::threads::spawn("iphone-bt-pair", move || {
        match nectarlink_iphone_radio::pair(&phone.address, move |code| ask(turn, code)) {
            Ok(()) => done(turn, device, &phone),
            Err(e) => {
                tracing::info!(error = ?e, "an iPhone wasn't paired over Bluetooth");
                fail(turn, reason(&e));
            }
        }
    });
}

/// Shows the number and waits for the user's answer.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn ask(turn: u64, code: &str) -> bool {
    let (answer, hears) = mpsc::channel();
    let ours = with(|s| {
        if s.turn != turn {
            return false;
        }
        s.step = Step::Code { code: code.to_owned(), answer };
        true
    });
    if !ours {
        return false;
    }
    changed();
    let yes = hears.recv_timeout(ANSWER_WITHIN).unwrap_or(false);
    with(|s| {
        if s.turn == turn && matches!(s.step, Step::Code { .. }) {
            s.step = Step::Pairing;
        }
    });
    changed();
    yes
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn reason(error: &PairError) -> &'static str {
    match error {
        PairError::Declined => "declined",
        PairError::TimedOut => "timedOut",
        PairError::NotFound => "notFound",
        PairError::KnownThere => "knownThere",
        PairError::Failed(_) => "failed",
    }
}

/// The user's answer to "is it the same number on both?".
pub fn answer(same: bool) {
    with(|s| {
        if let Step::Code { answer, .. } = &s.step {
            let _ = answer.send(same);
        }
    });
}

/// The page closed: nothing goes on looking.
pub fn stop_looking() {
    with(|s| *s = Setup { turn: s.turn + 1, ..Setup::default() });
    changed();
}

/// Where the setup is, for its page; `null` while none goes on.
pub fn setup_view() -> Value {
    with(|s| {
        let Some(device) = s.device else { return Value::Null };
        let (step, code, reason) = match &s.step {
            Step::Idle => return Value::Null,
            Step::Looking => ("looking", "", ""),
            Step::Pairing => ("pairing", "", ""),
            Step::Code { code, .. } => ("code", code.as_str(), ""),
            Step::Failed(reason) => ("failed", "", *reason),
        };
        let phones: Vec<Value> = s
            .found
            .iter()
            .map(|p| json!({ "address": p.address, "name": p.name, "paired": p.paired }))
            .collect();
        json!({ "device": device.to_string(), "step": step, "code": code, "reason": reason, "phones": phones })
    })
}

/// Whether Phone Link runs, which some report to interrupt an iPhone's
/// connection. It's the user's to close.
pub fn phone_link_runs() -> bool {
    #[cfg(windows)]
    {
        crate::platform::resources::process_runs("PhoneExperienceHost.exe")
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(address: &str, name: &str, paired: bool) -> Phone {
        Phone { address: address.into(), name: name.into(), paired }
    }

    #[test]
    fn phones_are_listed_once_and_paired_ones_first() {
        let mut list = Vec::new();
        assert!(add(&mut list, phone("A", "", false)));
        assert!(add(&mut list, phone("B", "Ben's iPhone", true)));
        assert!(!add(&mut list, phone("A", "", false)));
        assert!(add(&mut list, phone("A", "Anna's iPhone", false)), "its name came later");
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Ben's iPhone", "Anna's iPhone"]);
        // Paired meanwhile, in the system's own settings.
        assert!(add(&mut list, phone("A", "Anna's iPhone", true)));
        assert!(list.iter().all(|p| p.paired));
    }

    /// The whole of it, one after the other: the state is the app's own.
    #[test]
    fn a_setup_asks_waits_and_starts_over() {
        let device = DeviceId([7; 32]);
        let turn = with(|s| {
            *s = Setup { device: Some(device), step: Step::Looking, turn: s.turn + 1, ..Setup::default() };
            s.turn
        });
        found(turn, phone("A", "Anna's iPhone", false));
        found(turn - 1, phone("Z", "An old search's", false));
        let view = setup_view();
        assert_eq!(
            (view["step"].as_str(), view["device"].as_str()),
            (Some("looking"), Some(&*device.to_string()))
        );
        assert_eq!(view["phones"].as_array().unwrap().len(), 1);

        // The question waits on another thread for the answer given here.
        let asked = std::thread::spawn(move || ask(turn, "123456"));
        while setup_view()["step"] != "code" {
            std::thread::yield_now();
        }
        assert_eq!(setup_view()["code"], "123456");
        answer(true);
        assert!(asked.join().unwrap());
        assert_eq!(setup_view()["step"], "pairing");

        fail(turn, reason(&PairError::KnownThere));
        assert_eq!(setup_view()["reason"], "knownThere");
        stop_looking();
        assert_eq!(setup_view(), Value::Null);
        // The one that was stopped has nothing to say any more.
        assert!(!ask(turn, "123456"));
        fail(turn, "failed");
        assert_eq!(setup_view(), Value::Null);
    }
}
