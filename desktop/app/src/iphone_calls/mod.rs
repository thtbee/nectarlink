// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! An iPhone's calls through this PC, with their sound, as through a car
//! (docs/protocol/bluetooth.md, "An iPhone's calls"): Linux with PipeWire 1.4
//! or later. A switch on the page of the iPhone's Bluetooth
//! ([`crate::iphone_bridge`]), off until it's turned on: from then on the
//! iPhone's calls sound here whenever the two are connected.
//!
//! While the line is there it shows every call, so the ones the iPhone's
//! notifications tell of are left out.

#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

use nectarlink_core::{
    CallCommand, CallState, DeviceId, Error,
    iphone_bridge::{BridgeCommand, HANDS_FREE_PREFIX},
    state_file,
};
use nectarlink_iphone_radio::calls::{self as radio, Act, Call, Failed, Heard, Line, Stage};
use nectarlink_protocol::messages::{BridgePart, BridgeState, CallControls};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::core_host;

/// Whether this system can do it.
pub const SUPPORTED: bool = radio::SUPPORTED;

/// One iPhone this is on for, as it's kept on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    device: String,
    address: String,
    /// It worked at least once.
    #[serde(default)]
    worked: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    phones: Vec<Saved>,
}

/// A call as it was last told.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Told {
    call: Call,
    incoming: bool,
    /// When it was answered, in Unix milliseconds.
    since: Option<i64>,
    /// It was declined or ended from here.
    ended_here: bool,
}

struct Phone {
    saved: Saved,
    line: Option<Line>,
    calls: Vec<Told>,
    muted: bool,
    link: Option<Arc<dyn radio::Phone>>,
}

impl Phone {
    fn new(saved: Saved) -> Phone {
        Phone { saved, line: None, calls: Vec::new(), muted: false, link: None }
    }

    /// Stays on while the iPhone is away, once it worked.
    fn part(&self) -> BridgePart {
        match self.line {
            Some(Line::NoService) => BridgePart::Blocked,
            _ if self.saved.worked => BridgePart::On,
            _ => BridgePart::Setup,
        }
    }

    /// The calls there are now; what is new about them, as any phone says it.
    fn take(
        &mut self,
        calls: Vec<Call>,
        now_ms: i64,
        name: &dyn Fn(&str) -> Option<String>,
    ) -> Vec<CallState> {
        let mut news = Vec::new();
        let gone = |told: &Told| !calls.iter().any(|c| c.id == told.call.id);
        for told in self.calls.extract_if(.., |t| gone(t)) {
            let missed = told.incoming && told.since.is_none() && !told.ended_here;
            news.push(CallState {
                state: "ended".into(),
                missed,
                controls: None,
                ..told.state(self.muted, name)
            });
        }
        for call in calls {
            let up = matches!(call.stage, Stage::Active | Stage::Held);
            let known = self.calls.iter_mut().find(|t| t.call.id == call.id);
            let told = match known {
                Some(told) if told.call == call => continue,
                Some(told) => {
                    told.call = call;
                    told
                }
                None => {
                    // Whether it came in shows only while it rings.
                    let incoming = call.stage == Stage::Ringing;
                    self.calls.push(Told { call, incoming, since: None, ended_here: false });
                    self.calls.last_mut().expect("just pushed")
                }
            };
            if up {
                told.since.get_or_insert(now_ms);
            }
            news.push(told.state(self.muted, name));
        }
        if self.calls.is_empty() {
            self.muted = false;
        }
        news
    }
}

impl Told {
    fn state(&self, muted: bool, name: &dyn Fn(&str) -> Option<String>) -> CallState {
        let ringing = self.call.stage == Stage::Ringing;
        let number = Some(self.call.number.clone()).filter(|n| !n.is_empty());
        let known = Some(self.call.name.clone()).filter(|n| !n.is_empty());
        CallState {
            id: format!("{HANDS_FREE_PREFIX}{}", self.call.id),
            state: if ringing { "ringing" } else { "active" }.into(),
            incoming: self.incoming,
            name: known.or_else(|| number.as_deref().and_then(name)),
            number,
            photo: None,
            missed: false,
            since: self.since,
            controls: (!ringing).then_some(CallControls {
                muted,
                speaker: false,
                held: self.call.stage == Stage::Held,
                can_hold: self.since.is_some(),
            }),
            app: None,
            quiet: None,
            silenced: false,
        }
    }
}

type Phones = BTreeMap<DeviceId, Phone>;

static PHONES: Mutex<Phones> = Mutex::new(BTreeMap::new());
static FILE: OnceLock<PathBuf> = OnceLock::new();

fn phones() -> MutexGuard<'static, Phones> {
    PHONES.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn save() {
    let Some(file) = FILE.get() else { return };
    let kept = File { phones: phones().values().map(|p| p.saved.clone()).collect() };
    let done =
        if kept.phones.is_empty() && !file.exists() { Ok(()) } else { state_file::write_json(file, &kept) };
    if let Err(e) = done {
        tracing::warn!(error = %e, "can't keep which iPhones call through this PC");
    }
}

/// Starts it for the iPhones it was on for. The bridges must be read already.
pub fn start(data_dir: &Path) {
    let file = data_dir.join("iphone-calls.json");
    if !SUPPORTED || FILE.set(file.clone()).is_err() {
        return;
    }
    let kept: File = state_file::read(&file).or_default();
    for saved in kept.phones {
        let Ok(phone) = saved.device.parse::<DeviceId>() else { continue };
        // It belongs to the iPhone's Bluetooth: gone with it.
        if crate::iphone_bridge::address(&phone).as_deref() == Some(saved.address.as_str()) {
            open(phone, saved);
        }
    }
}

/// Opens the line on a thread of its own: this is called by the user's click
/// and from async code, and neither can wait for D-Bus.
fn open(phone: DeviceId, saved: Saved) {
    let address = saved.address.clone();
    let old = phones().insert(phone, Phone::new(saved));
    nectarlink_core::threads::spawn("iphone-calls-open", move || {
        // The one before ends first: both would connect the iPhone.
        drop(old);
        let link = radio::start(&address, Box::new(move |heard| came(phone, heard)));
        let unwanted = {
            let mut all = phones();
            let ours = all.get_mut(&phone).filter(|p| p.link.is_none() && p.saved.address == address);
            match (ours, link) {
                (Some(p), Ok(link)) => {
                    p.link = Some(link.into());
                    None
                }
                (Some(p), Err(e)) => {
                    tracing::warn!(error = %e, "an iPhone's calls can't come through this PC");
                    p.line = Some(Line::NoService);
                    None
                }
                // Turned off, or on anew, while this was opening.
                (None, link) => link.ok(),
            }
        };
        drop(unwanted);
        crate::iphone_bridge::say_state(phone);
    });
    crate::iphone_bridge::say_state(phone);
}

/// Something came from the line of `phone`.
fn came(phone: DeviceId, heard: Heard) {
    let name = |number: &str| crate::iphone_texts::name_of(&phone, number);
    let (calls, stands, first) = {
        let mut all = phones();
        let Some(p) = all.get_mut(&phone) else { return };
        match heard {
            Heard::Calls(calls) => (p.take(calls, now_ms(), &name), false, false),
            Heard::Line(line) => {
                p.line = Some(line);
                let first = line == Line::On && !std::mem::replace(&mut p.saved.worked, true);
                (Vec::new(), true, first)
            }
        }
    };
    if first {
        save();
    }
    if stands {
        tracing::info!(phone = %phone.short(), "an iPhone's line to this PC changed");
        crate::iphone_bridge::say_state(phone);
    }
    let Some(node) = core_host::node() else { return };
    let over = calls.iter().any(|c| c.state == "ended");
    calls.into_iter().for_each(|call| node.bridge_call(phone, call));
    if over {
        unmute_if_quiet();
        crate::iphone_texts::call_ended(phone);
    }
}

/// Turns it on or off for `phone`, which is set up over Bluetooth.
pub fn set(phone: DeviceId, on: bool) {
    if !SUPPORTED {
        return;
    }
    if on {
        let Some(address) = crate::iphone_bridge::address(&phone) else { return };
        open(phone, Saved { device: phone.to_string(), address, worked: false });
    } else {
        let Some(mut old) = phones().remove(&phone) else { return };
        if let Some(node) = core_host::node() {
            old.take(Vec::new(), now_ms(), &|_| None).into_iter().for_each(|c| node.bridge_call(phone, c));
        }
        // Letting go of the line can take a moment.
        nectarlink_core::threads::spawn("iphone-calls-stop", move || {
            unmute_if_quiet();
            if let Some(link) = old.link.take() {
                link.let_go();
            }
        });
    }
    save();
    crate::iphone_bridge::say_state(phone);
}

/// The Bluetooth device at `address` is `phone` from now on: turned off for
/// whoever had it, and for `phone` with another one.
pub fn belongs_to(phone: DeviceId, address: &str) {
    let other = |(d, p): (&DeviceId, &Phone)| ((*d == phone) != (p.saved.address == address)).then_some(*d);
    let others: Vec<DeviceId> = phones().iter().filter_map(other).collect();
    others.into_iter().for_each(|d| set(d, false));
}

/// Adds how calls stand to how the bridge to `phone` does.
pub fn with(phone: &DeviceId, state: BridgeState) -> BridgeState {
    BridgeState { hfp: phones().get(phone).map(Phone::part).unwrap_or_default(), ..state }
}

/// How it stands, for the page; `None` while it's off.
pub fn view(phone: &DeviceId) -> Option<serde_json::Value> {
    let all = phones();
    let p = all.get(phone)?;
    Some(serde_json::json!({
        "calls": p.part().as_str(),
        "here": p.line == Some(Line::On),
    }))
}

/// Whether the line shows `phone`'s calls now, so its notifications needn't.
pub fn has_line(phone: &DeviceId) -> bool {
    phones().get(phone).is_some_and(|p| p.line == Some(Line::On))
}

/// Tries again at once: the user asked, or this PC woke up.
pub fn refresh() {
    let links: Vec<_> = phones().values().filter_map(|p| p.link.clone()).collect();
    links.iter().for_each(|l| l.retry());
}

/// What `command` is on the line, if it's one for it.
fn act(command: &BridgeCommand) -> Option<Result<Act, Error>> {
    let (id, command) = match command {
        BridgeCommand::Dial(number) => return Some(Ok(Act::Dial(number.clone()))),
        BridgeCommand::Call { id, command } => (id.strip_prefix(HANDS_FREE_PREFIX)?.to_owned(), command),
        _ => return None,
    };
    Some(match command {
        CallCommand::Answer => Ok(Act::Answer(id)),
        CallCommand::Decline => Ok(Act::HangUp(id)),
        CallCommand::Dtmf(tone) => Ok(Act::Tones(tone.to_string())),
        CallCommand::Hold(_) => Ok(Act::Swap),
        // Mute is this PC's own microphone; the rest is the iPhone's alone.
        _ => Err(Error::Unsupported),
    })
}

/// Does `command` on the line of `phone`; `None` when it isn't one for it.
pub fn run(phone: DeviceId, command: &BridgeCommand) -> Option<oneshot::Receiver<Result<(), Error>>> {
    if let BridgeCommand::Call { id, command: CallCommand::Mute(on) } = command
        && id.starts_with(HANDS_FREE_PREFIX)
    {
        let (say, hears) = oneshot::channel();
        let on = *on;
        // The sound server may take seconds.
        nectarlink_core::threads::spawn("iphone-call-mute", move || {
            let _ = say.send(mute(phone, on));
        });
        return Some(hears);
    }
    let act = match act(command)? {
        Ok(act) => act,
        Err(e) => return Some(said(Err(e))),
    };
    let link = {
        let mut all = phones();
        let p = all.get_mut(&phone);
        p.and_then(|p| {
            if let Act::HangUp(id) = &act {
                p.calls.iter_mut().filter(|t| t.call.id == *id).for_each(|t| t.ended_here = true);
            }
            p.link.clone()
        })
    };
    let Some(link) = link else { return Some(said(Err(Error::Offline))) };
    let (say, hears) = oneshot::channel();
    // The iPhone may take seconds.
    nectarlink_core::threads::spawn("iphone-call-act", move || {
        let _ = say.send(link.act(&act).map_err(|e| match e {
            Failed::Away => Error::Offline,
            Failed::NotNow => Error::NotFound,
            Failed::Refused => Error::Denied,
        }));
    });
    Some(hears)
}

fn said(result: Result<(), Error>) -> oneshot::Receiver<Result<(), Error>> {
    let (say, hears) = oneshot::channel();
    let _ = say.send(result);
    hears
}

/// Mutes this PC's microphone, which is the call's, and says so on the call.
fn mute(phone: DeviceId, on: bool) -> Result<(), Error> {
    if !microphone(on) {
        return Err(Error::Unsupported);
    }
    let name = |number: &str| crate::iphone_texts::name_of(&phone, number);
    let calls: Vec<CallState> = {
        let mut all = phones();
        let Some(p) = all.get_mut(&phone) else { return Err(Error::Offline) };
        p.muted = on;
        p.calls.iter().filter(|t| t.call.stage != Stage::Ringing).map(|t| t.state(on, &name)).collect()
    };
    if let Some(node) = core_host::node() {
        calls.into_iter().for_each(|call| node.bridge_call(phone, call));
    }
    Ok(())
}

/// The microphone that was muted for a call from here.
#[cfg(target_os = "linux")]
static MUTED: Mutex<crate::platform::bt_hfp::CallMute> = Mutex::new(crate::platform::bt_hfp::CallMute::new());

#[cfg(target_os = "linux")]
fn microphone(mute: bool) -> bool {
    MUTED.lock().unwrap_or_else(|e| e.into_inner()).set(mute)
}

#[cfg(not(target_os = "linux"))]
fn microphone(_: bool) -> bool {
    false
}

/// Gives the microphone back once no call needs it muted.
fn unmute_if_quiet() {
    if phones().values().all(|p| p.calls.is_empty()) {
        shutdown();
    }
}

/// Gives a microphone that was muted for a call back, also when one goes on: the app quits.
pub fn shutdown() {
    #[cfg(target_os = "linux")]
    MUTED.lock().unwrap_or_else(|e| e.into_inner()).give_back();
}
