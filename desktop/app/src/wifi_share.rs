// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Giving a phone one Wi-Fi network, or taking one it gives (#1781, docs/protocol/wifi.md):
//! what this PC's user is asked and told. Everything here follows a click in the app's own
//! window. No name goes into a log or a system notification, and a password never leaves Rust
//! except in the field where it's typed.

use std::{sync::Mutex, time::Duration};

use nectarlink_core::{
    DeviceId, Error, FeatureState, NodeEvent, WIFI_SHARE_TOGGLE, WifiNetwork, WifiOfferId, WifiOffered,
    WifiOutcome, WifiRefusal, WifiSecurity, WifiShareEnd, Zeroizing, features::UpgradeAction, shown_ssid,
};
use nectarlink_desktop_logic::wifi_profile::Kind;
use serde_json::json;

use crate::{
    bridge::app::{request_activation, show_message},
    core_host,
    i18n::tr,
    platform::{
        clipboard,
        toast::{self, Toast, ToastEvent},
        wifi_share as platform,
    },
    state::Changes,
};

/// The notifications' group.
pub const TOAST_GROUP: &str = "nectarlink-wifi";
const FEATURE: &str = "device.wifi_share";
/// A copied password leaves the clipboard after this.
const COPIED_FOR: Duration = Duration::from_secs(60);
/// What's said to the other device goes out before this PC changes networks.
const ANSWER_LEAVES: Duration = Duration::from_millis(500);

/// A network saved on this PC, without its password.
#[derive(Clone, PartialEq, Eq)]
pub struct Saved {
    /// What the system knows it by.
    pub id: String,
    pub ssid: Vec<u8>,
    pub kind: Kind,
    pub hidden: bool,
    pub connected: bool,
}

/// Never prints the name.
impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved").field("kind", &self.kind).finish_non_exhaustive()
    }
}

/// Why a network wasn't added here.
#[derive(Debug, Clone, PartialEq, Eq)]
// A Mac never adds one itself.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum AddError {
    Exists,
    /// One by that name is here, protected in another way. It's never replaced.
    OtherSecurity,
    NotAllowed,
    /// Nothing here that adds networks: another system, or no Wi-Fi.
    NotHere,
    #[cfg_attr(not(windows), allow(dead_code))]
    NoWpa3,
    /// For the log: no name or password in it.
    Failed(String),
}

/// Why a saved password wasn't read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The person said no to the question.
    #[cfg_attr(not(windows), allow(dead_code))]
    Declined,
    Failed,
}

// ---- What shows ----

/// A network a phone offers this PC.
struct Offer {
    device: DeviceId,
    offered: WifiOffered,
    stage: OfferStage,
}

enum OfferStage {
    Ask,
    /// The user agreed; it's being fetched and added.
    Working,
    /// This PC can't add it: the user copies the password.
    Copy(WifiNetwork),
}

/// Giving a phone one of this PC's networks.
struct Share {
    device: DeviceId,
    /// Which time the sheet was opened, so an answer for another one is dropped.
    turn: u64,
    stage: ShareStage,
}

enum ShareStage {
    /// Picking one. `None` while they're looked up.
    List(Option<Vec<Saved>>),
    /// Asked whether to give this one.
    Confirm(Saved),
    Reading(Saved),
    /// Typing one, with what went wrong before, if anything.
    Type {
        name: String,
        problem: String,
        /// The network they picked, when only its password couldn't be read.
        picked: Option<Saved>,
    },
    /// On its way (`sent` once the other device has the question), and good to take back.
    Offered {
        name: String,
        offer: WifiOfferId,
        sent: bool,
    },
    Ended {
        title: String,
        note: String,
    },
}

#[derive(Default)]
struct State {
    /// The first is asked about; at most one per phone.
    offers: Vec<Offer>,
    share: Option<Share>,
    turn: u64,
}

static STATE: Mutex<State> = Mutex::new(State { offers: Vec::new(), share: None, turn: 0 });

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let result = f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()));
    core_host::host().hub.changed(Changes::WIFI_SHARE);
    result
}

/// The device's name, told apart from another one that shows the same: it's what the user
/// goes by when they answer.
fn name_of(device: DeviceId) -> String {
    core_host::host().hub.read(|s| s.distinct_name(&device))
}

/// A name in a sentence, keeping its own direction, so it can't move the words around it.
fn apart(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
}

/// The question about an offered network, as JSON for the window; `{}` when there's none.
pub fn offer_json() -> String {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(offer) = state.offers.first() else { return "{}".into() };
    json!({
        "id": offer.offered.id.to_string(),
        "deviceName": name_of(offer.device),
        "network": shown_ssid(&offer.offered.ssid),
        "open": !offer.offered.security.has_key(),
        "hidden": offer.offered.hidden,
        "stage": match offer.stage {
            OfferStage::Ask => "ask",
            OfferStage::Working => "working",
            OfferStage::Copy(_) => "copy",
        },
    })
    .to_string()
}

/// The sheet for giving one, as JSON for the window; `{}` when it isn't open.
pub fn share_json() -> String {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(share) = &state.share else { return "{}".into() };
    let mut out = match &share.stage {
        ShareStage::List(None) => json!({ "stage": "list", "loading": true, "networks": [] }),
        ShareStage::List(Some(networks)) => json!({
            "stage": "list",
            "loading": false,
            "networks": networks.iter().map(|n| json!({
                "id": n.id,
                "name": shown_ssid(&n.ssid),
                "note": note_for(n),
                "shareable": is_shareable(n.kind),
            })).collect::<Vec<_>>(),
        }),
        ShareStage::Confirm(network) => json!({ "stage": "confirm", "network": shown_ssid(&network.ssid) }),
        ShareStage::Reading(network) => json!({ "stage": "reading", "network": shown_ssid(&network.ssid) }),
        ShareStage::Type { name, problem, .. } => {
            json!({ "stage": "type", "network": name, "problem": problem })
        }
        ShareStage::Offered { name, sent, .. } => {
            json!({ "stage": if *sent { "waiting" } else { "sending" }, "network": name })
        }
        ShareStage::Ended { title, note } => json!({ "stage": "ended", "title": title, "note": note }),
    };
    out["device"] = share.device.to_string().into();
    out["deviceName"] = name_of(share.device).into();
    out.to_string()
}

fn is_shareable(kind: Kind) -> bool {
    matches!(kind, Kind::Shared(security) if security.has_key())
}

fn note_for(network: &Saved) -> String {
    match network.kind {
        Kind::Work => tr!("WifiShare", "A work or school network can't be shared."),
        Kind::ByHand => tr!("WifiShare", "Can't be shared. Add it by hand."),
        Kind::Shared(security) if !security.has_key() => tr!("WifiShare", "No password"),
        Kind::Shared(_) if network.connected => tr!("WifiShare", "Connected"),
        Kind::Shared(_) => String::new(),
    }
}

/// Why nothing can go to or come from `device` now; empty when it can.
pub fn blocked(device: DeviceId) -> String {
    let (state, online) = core_host::host().hub.read(|s| {
        let online =
            s.device(&device).is_some_and(|d| matches!(d.link, nectarlink_core::LinkState::Online { .. }));
        (s.matrices.get(&device).and_then(|m| m.state(FEATURE)), online)
    });
    let name = name_of(device);
    match state {
        _ if !online => tr!("WifiShare", "%1 isn't connected.", name),
        Some(FeatureState::Available) => String::new(),
        Some(FeatureState::Locked { upgrade }) => match upgrade.action {
            UpgradeAction::AllowOnPhone(_) => tr!("WifiShare", "Turned off on %1.", name),
            UpgradeAction::EnableDeviceToggle(_) => tr!("WifiShare", "Turned off on this PC."),
            _ => tr!("WifiShare", "Update NectarLink on %1.", name),
        },
        _ => tr!("WifiShare", "Update NectarLink on %1.", name),
    }
}

/// Whether this PC may share networks with `device`, by its own switch.
pub fn allowed(device: DeviceId) -> bool {
    let toggles = core_host::node().and_then(|n| n.device_toggles(device).ok()).unwrap_or_default();
    toggles.iter().any(|(name, on)| *name == WIFI_SHARE_TOGGLE && *on)
}

// ---- A phone's network for this PC ----

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::WifiOffered { device, offer } => {
            with(|s| {
                s.offers.retain(|o| o.device != *device);
                s.offers.push(Offer { device: *device, offered: offer.clone(), stage: OfferStage::Ask });
            });
            notify(*device);
        }
        NodeEvent::WifiOfferEnded { device, offer } => {
            with(|s| s.offers.retain(|o| o.offered.id != *offer));
            toast::remove(TOAST_GROUP, &device.to_string());
        }
        NodeEvent::WifiShareEnded { device, offer, end } => {
            with(|s| {
                let Some(share) = s.share.as_mut().filter(|share| share.device == *device) else { return };
                let ShareStage::Offered { name, offer: open, .. } = &share.stage else { return };
                if open != offer {
                    return;
                }
                let name = name.clone();
                let (title, note) = end_words(*end, &apart(&name_of(*device)), &apart(&name));
                share.stage = ShareStage::Ended { title, note };
            });
        }
        NodeEvent::DeviceRemoved(device) => {
            with(|s| {
                s.offers.retain(|o| o.device != *device);
                if s.share.as_ref().is_some_and(|share| share.device == *device) {
                    s.share = None;
                }
            });
            toast::remove(TOAST_GROUP, &device.to_string());
        }
        _ => {}
    }
}

/// Says that a phone shares a network, without which: the system may show this on the lock
/// screen and keeps it in its list.
fn notify(device: DeviceId) {
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: device.to_string(),
        title: tr!("WifiShare", "%1 is sharing a Wi-Fi network", name_of(device)),
        body: tr!("WifiShare", "Open NectarLink to answer."),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// The notification was clicked: the question is in the window.
pub fn on_toast(event: &ToastEvent) {
    if let ToastEvent::Opened { .. } = event {
        request_activation();
    }
}

/// Takes offer `id` out of the questions, if it's still at `stage`.
fn take_offer(id: &str, stage: fn(&OfferStage) -> bool) -> Option<Offer> {
    let offer = with(|s| {
        let at = s.offers.iter().position(|o| o.offered.id.to_string() == id && stage(&o.stage))?;
        Some(s.offers.remove(at))
    })?;
    toast::remove(TOAST_GROUP, &offer.device.to_string());
    Some(offer)
}

fn finish(device: DeviceId, offer: WifiOfferId, outcome: WifiOutcome) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move { node.wifi_finish(device, offer, outcome).await });
}

/// The user said no to offer `id`, or closed the question.
pub fn decline(id: &str) {
    if let Some(offer) = take_offer(id, |stage| !matches!(stage, OfferStage::Working)) {
        finish(offer.device, offer.offered.id, WifiOutcome::Declined);
    }
}

/// The user agreed to offer `id`: adds it here, and joins it when `join`.
pub fn accept(id: &str, join: bool) {
    let taken = with(|s| {
        let offer = s.offers.iter_mut().find(|o| o.offered.id.to_string() == id)?;
        if !matches!(offer.stage, OfferStage::Ask) {
            return None;
        }
        offer.stage = OfferStage::Working;
        Some((offer.device, offer.offered.clone()))
    });
    let Some((device, offered)) = taken else { return };
    toast::remove(TOAST_GROUP, &device.to_string());
    let (id, offer) = (id.to_owned(), offered.id);
    // The system may take its time, and asks a person on some.
    let started = nectarlink_core::threads::spawn("wifi-add", move || add(&id, device, &offered, join));
    if started.is_none() {
        with(|s| s.offers.retain(|o| o.offered.id != offer));
        finish(device, offer, WifiOutcome::Failed);
    }
}

fn add(id: &str, device: DeviceId, offered: &WifiOffered, join: bool) {
    let name = apart(&shown_ssid(&offered.ssid));
    let done = |outcome: WifiOutcome, words: String| {
        with(|s| s.offers.retain(|o| o.offered.id != offered.id));
        finish(device, offered.id, outcome);
        show_message(words);
    };
    // Before the password comes, which one that's here already doesn't need.
    match platform::check(&offered.ssid, offered.security) {
        Err(AddError::Exists) => return done(WifiOutcome::Exists, already_here(&name)),
        Err(AddError::OtherSecurity) => return done(WifiOutcome::Failed, other_security(&name)),
        _ => {}
    }
    let Some(node) = core_host::node() else { return };
    let network = match core_host::host().runtime.block_on(node.wifi_accept(device, offered.id)) {
        // Only the one the question was about.
        Ok(network) if network.ssid() == offered.ssid && network.security() == offered.security => network,
        fetched => {
            if fetched.is_ok() {
                finish(device, offered.id, WifiOutcome::Failed);
            }
            let why = fetched.as_ref().err().map_or("another network", why);
            tracing::info!(why, "couldn't get a Wi-Fi network from a phone");
            with(|s| s.offers.retain(|o| o.offered.id != offered.id));
            return show_message(tr!(
                "WifiShare",
                "That didn't work. Share it again from %1.",
                name_of(device)
            ));
        }
    };
    match platform::add(&network) {
        Ok(saved) => {
            done(WifiOutcome::Saved, tr!("WifiShare", "%1 is saved.", name));
            if join {
                std::thread::sleep(ANSWER_LEAVES);
                show_message(match platform::join(&saved) {
                    Ok(()) => tr!("WifiShare", "Joined %1.", name),
                    Err(error) => {
                        tracing::info!(%error, "couldn't join a Wi-Fi network from a phone");
                        tr!(
                            "WifiShare",
                            "Saved %1, but couldn't join it: it's out of reach, or the password is wrong.",
                            name
                        )
                    }
                });
            }
        }
        Err(AddError::Exists) => done(WifiOutcome::Exists, already_here(&name)),
        Err(AddError::OtherSecurity) => done(WifiOutcome::Failed, other_security(&name)),
        Err(AddError::NoWpa3) => {
            done(WifiOutcome::Failed, tr!("WifiShare", "This PC can't use WPA3, which %1 needs.", name));
        }
        Err(error) => {
            tracing::info!(?error, "this PC doesn't add a Wi-Fi network by itself");
            if !network.security().has_key() {
                let words = tr!("WifiShare", "This PC can't save it. Pick %1 in its Wi-Fi list.", name);
                return done(WifiOutcome::Shown, words);
            }
            with(|s| {
                if let Some(offer) = s.offers.iter_mut().find(|o| o.offered.id.to_string() == id) {
                    offer.stage = OfferStage::Copy(network);
                }
            });
        }
    }
}

/// The password copied last, until it's off the clipboard.
static COPIED: Copied = Copied(Mutex::new((0, None)));

/// How many were copied, and the last one while it may still be there.
struct Copied(Mutex<(u64, Option<Zeroizing<String>>)>);

impl Copied {
    fn put(&self, key: &str) -> u64 {
        let mut copied = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *copied = (copied.0 + 1, Some(Zeroizing::new(key.to_owned())));
        copied.0
    }

    /// Hands the password to `clear`, once: copy number `copy`, or whichever is there.
    fn clear(&self, copy: Option<u64>, clear: impl FnOnce(&str)) {
        let mut copied = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if copy.is_none_or(|copy| copy == copied.0)
            && let Some(key) = copied.1.take()
        {
            clear(&key);
        }
    }
}

/// NectarLink stops: nothing would clear a copied password after it.
pub fn shutdown() {
    COPIED.clear(None, clipboard::clear_private);
}

fn already_here(name: &str) -> String {
    tr!("WifiShare", "%1 is on this PC already.", name)
}

fn other_security(name: &str) -> String {
    tr!(
        "WifiShare",
        "This PC kept its own %1, which has other security. If the new one is right, remove the old one first.",
        name
    )
}

/// Copies the password of offer `id`, which this PC can't add, and opens the Wi-Fi settings.
pub fn copy_password(id: &str) {
    let Some(offer) = take_offer(id, |stage| matches!(stage, OfferStage::Copy(_))) else { return };
    let OfferStage::Copy(network) = &offer.stage else { return };
    let Some(key) = network.key() else { return };
    // Marked private, and not sent on: the app doesn't sync what it copied itself.
    if let Err(reason) = clipboard::write_private(key) {
        tracing::warn!(reason, "can't copy a Wi-Fi password");
        finish(offer.device, offer.offered.id, WifiOutcome::Failed);
        return show_message(tr!("WifiShare", "Couldn't copy the password."));
    }
    let copy = COPIED.put(key);
    core_host::spawn(async move {
        tokio::time::sleep(COPIED_FOR).await;
        let _ = tokio::task::spawn_blocking(move || COPIED.clear(Some(copy), clipboard::clear_private)).await;
    });
    finish(offer.device, offer.offered.id, WifiOutcome::Shown);
    show_message(tr!("WifiShare", "Password copied. It leaves the clipboard in a minute."));
    platform::open_settings();
}

// ---- This PC's network for a phone ----

/// Opens the sheet for `device`: this PC's networks where it can read one, or the fields to
/// type one.
pub fn open(device: DeviceId) {
    let blocked = blocked(device);
    if !blocked.is_empty() {
        return show_message(blocked);
    }
    // One that still waits is taken back first.
    close();
    let turn = with(|s| {
        s.turn += 1;
        s.share = Some(Share { device, turn: s.turn, stage: ShareStage::List(None) });
        s.turn
    });
    request_activation();
    let listed = nectarlink_core::threads::spawn("wifi-list", move || {
        let networks = platform::networks();
        with(|s| {
            let Some(share) = s.share.as_mut().filter(|share| share.turn == turn) else { return };
            share.stage = if networks.is_empty() {
                ShareStage::Type { name: String::new(), problem: String::new(), picked: None }
            } else {
                ShareStage::List(Some(networks))
            };
        });
    });
    if listed.is_none() {
        type_one();
    }
}

/// The user picked `id` in the list.
pub fn pick(id: &str) {
    with(|s| {
        let Some(share) = &mut s.share else { return };
        let ShareStage::List(Some(networks)) = &share.stage else { return };
        if let Some(network) = networks.iter().find(|n| n.id == id && is_shareable(n.kind)).cloned() {
            share.stage = ShareStage::Confirm(network);
        }
    });
}

/// The user types a network instead.
pub fn type_one() {
    with(|s| {
        if let Some(share) = &mut s.share
            && matches!(share.stage, ShareStage::List(_))
        {
            share.stage = ShareStage::Type { name: String::new(), problem: String::new(), picked: None };
        }
    });
}

/// The user agreed to give the network they picked: reads its password, and offers it.
pub fn share_picked() {
    let picked = with(|s| {
        let share = s.share.as_mut()?;
        let ShareStage::Confirm(network) = &share.stage else { return None };
        let network = network.clone();
        share.stage = ShareStage::Reading(network.clone());
        Some((share.device, share.turn, network))
    });
    let Some((device, turn, network)) = picked else { return };
    let started = nectarlink_core::threads::spawn("wifi-read", move || {
        let name = shown_ssid(&network.ssid);
        let reason = tr!("WifiShare", "To share %1 with %2", name, name_of(device));
        match platform::read(&network, &reason) {
            Ok(found) => offer_network(device, turn, found),
            Err(error) => {
                tracing::info!(?error, "a saved Wi-Fi password wasn't read");
                set_stage(
                    turn,
                    match error {
                        ReadError::Declined => ShareStage::Confirm(network),
                        ReadError::Failed => ShareStage::Type {
                            name,
                            problem: tr!("WifiShare", "Couldn't read the password. Type it instead."),
                            picked: Some(network),
                        },
                    },
                );
            }
        }
    });
    if started.is_none() {
        close();
    }
}

/// The user typed a network: offers it, or says what's wrong with it.
pub fn share_typed(name: &str, password: &str) {
    let open = with(|s| {
        let share = s.share.as_ref()?;
        let ShareStage::Type { picked, .. } = &share.stage else { return None };
        Some((share.device, share.turn, picked.clone()))
    });
    let Some((device, turn, picked)) = open else { return };
    let key = Zeroizing::new(password.to_owned());
    match typed(name, key, picked.as_ref()) {
        Ok(network) => offer_network(device, turn, network),
        Err(_) => set_stage(
            turn,
            ShareStage::Type {
                name: name.to_owned(),
                problem: tr!(
                    "WifiShare",
                    "Enter the name, and a password of 8 to 63 letters, digits or signs."
                ),
                picked,
            },
        ),
    }
}

/// The network the user typed: the one they `picked`, while its name is still there as it's
/// shown. That can differ from the real one, so a mark in any other name isn't sent as a letter.
fn typed(name: &str, key: Zeroizing<String>, picked: Option<&Saved>) -> Result<WifiNetwork, WifiRefusal> {
    match picked {
        Some(Saved { ssid, kind: Kind::Shared(security), hidden, .. }) if shown_ssid(ssid) == name => {
            WifiNetwork::new(ssid.clone(), *security, *hidden, Some(key))
        }
        _ if name.contains(char::REPLACEMENT_CHARACTER) => Err(WifiRefusal::Name),
        _ => WifiNetwork::new(name.trim_end().into(), WifiSecurity::Psk, false, Some(key)),
    }
}

fn set_stage(turn: u64, stage: ShareStage) {
    with(|s| {
        if let Some(share) = s.share.as_mut().filter(|share| share.turn == turn) {
            share.stage = stage;
        }
    });
}

fn offer_network(device: DeviceId, turn: u64, network: WifiNetwork) {
    let (name, offer) = (network.shown_name(), WifiOfferId::new());
    let stage = |sent| ShareStage::Offered { name: name.clone(), offer, sent };
    let still = with(|s| {
        let share = s.share.as_mut().filter(|share| share.turn == turn)?;
        share.stage = stage(false);
        Some(())
    });
    // Closed meanwhile: the password goes nowhere.
    let (Some(()), Some(node)) = (still, core_host::node()) else { return };
    let sent = stage(true);
    core_host::spawn(async move {
        let result = node.wifi_offer(device, offer, network).await;
        let next = match &result {
            Ok(()) => sent,
            Err(error) => {
                tracing::info!(why = why(error), "a Wi-Fi network wasn't offered");
                let title = refusal_words(error, &apart(&name_of(device)));
                ShareStage::Ended { title, note: String::new() }
            }
        };
        with(|s| {
            let share = s.share.as_mut().filter(|share| share.turn == turn);
            // Its end may have come first.
            if let Some(share) = share
                && matches!(share.stage, ShareStage::Offered { sent: false, .. })
            {
                share.stage = next;
            }
        });
    });
}

/// What went wrong, for the log. The error itself can hold the other device's own words.
fn why(error: &Error) -> &'static str {
    match error {
        Error::NotPaired => "not paired",
        Error::Offline => "offline",
        Error::Denied => "denied",
        Error::Busy => "busy",
        Error::Timeout => "no answer in time",
        Error::Unsupported => "unsupported",
        Error::NotFound => "over",
        _ => "failed",
    }
}

fn refusal_words(error: &Error, device: &str) -> String {
    match error {
        Error::Offline | Error::NotPaired => tr!("WifiShare", "%1 isn't connected.", device),
        Error::Denied => tr!("WifiShare", "Turned off on %1.", device),
        Error::Unsupported => {
            tr!("WifiShare", "Update NectarLink on %1.", device)
        }
        Error::Busy => tr!("WifiShare", "%1 can't take a network now. Try again later.", device),
        _ => tr!("WifiShare", "Couldn't reach %1. Try again.", device),
    }
}

fn end_words(end: WifiShareEnd, device: &str, network: &str) -> (String, String) {
    let not_sent = || tr!("WifiShare", "The password wasn't sent.");
    // It says it didn't save it, which this PC can't check once the password left.
    let kept_or_not = |given: bool| {
        if given { tr!("WifiShare", "It got the password, but says it didn't save it.") } else { not_sent() }
    };
    match end {
        WifiShareEnd::Answered { outcome: WifiOutcome::Saved | WifiOutcome::Joined, .. } => (
            tr!("WifiShare", "%1 has %2 now", device, network),
            tr!("WifiShare", "It stays there until someone removes it."),
        ),
        WifiShareEnd::Answered { outcome: WifiOutcome::Exists, .. } => {
            (tr!("WifiShare", "%1 already has %2", device, network), tr!("WifiShare", "Nothing was changed."))
        }
        WifiShareEnd::Answered { outcome: WifiOutcome::Declined, given } => {
            (tr!("WifiShare", "%1 didn't save it", device), kept_or_not(given))
        }
        WifiShareEnd::Answered { outcome: WifiOutcome::Failed, given } => {
            let title = tr!("WifiShare", "%1 couldn't save it", device);
            if given {
                return (title, kept_or_not(true));
            }
            // A phone with no way to ask says this at once.
            let hint = tr!(
                "WifiShare",
                "If NectarLink's notifications are off there, turn them on and share it again."
            );
            (title, format!("{} {hint}", not_sent()))
        }
        WifiShareEnd::Answered { outcome: WifiOutcome::Shown, .. } | WifiShareEnd::Unheard => {
            (tr!("WifiShare", "Sent to %1", device), tr!("WifiShare", "It hasn't said whether it saved it."))
        }
        WifiShareEnd::NoAnswer => (tr!("WifiShare", "No answer from %1", device), not_sent()),
        WifiShareEnd::Closed => (tr!("WifiShare", "%1 isn't connected any more", device), not_sent()),
    }
}

/// The sheet was closed: takes back what nobody answered yet, and says so when the password
/// had left by then.
pub fn close() {
    let Some(share) = with(|s| s.share.take()) else { return };
    if let ShareStage::Offered { offer, .. } = share.stage
        && let Some(node) = core_host::node()
    {
        core_host::spawn(async move {
            if node.wifi_cancel(share.device, offer).await {
                let device = apart(&name_of(share.device));
                show_message(tr!("WifiShare", "%1 had already got the password.", device));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(kind: Kind, connected: bool) -> Saved {
        Saved { id: "Home".into(), ssid: b"Home".to_vec(), kind, hidden: false, connected }
    }

    #[test]
    fn only_a_network_with_a_password_of_its_own_can_be_picked() {
        for (kind, note, shareable) in [
            (Kind::Shared(WifiSecurity::Psk), "", true),
            (Kind::Shared(WifiSecurity::Sae), "", true),
            (Kind::Shared(WifiSecurity::Open), "No password", false),
            (Kind::Shared(WifiSecurity::Owe), "No password", false),
            (Kind::Work, "A work or school network can't be shared.", false),
            (Kind::ByHand, "Can't be shared. Add it by hand.", false),
        ] {
            assert_eq!((note_for(&saved(kind, false)).as_str(), is_shareable(kind)), (note, shareable));
        }
        assert_eq!(note_for(&saved(Kind::Shared(WifiSecurity::Psk), true)), "Connected");
        assert!(!format!("{:?}", saved(Kind::Work, true)).contains("Home"));
    }

    #[test]
    fn a_picked_network_whose_password_is_typed_stays_that_network() {
        let key = || Zeroizing::new("correct horse".to_owned());
        let ssid = "Home \u{2764}\u{FE0F}".as_bytes();
        let kind = Kind::Shared(WifiSecurity::Sae);
        let picked = Saved { ssid: ssid.to_vec(), hidden: true, ..saved(kind, false) };
        let shown = shown_ssid(ssid);
        let network = typed(&shown, key(), Some(&picked)).unwrap();
        assert_eq!((network.ssid(), network.security(), network.hidden()), (ssid, WifiSecurity::Sae, true));
        assert_eq!(network.key(), Some("correct horse"));
        // Another name is another network, which has none of that.
        let network = typed("Cafe ", key(), Some(&picked)).unwrap();
        let cafe: &[u8] = b"Cafe";
        assert_eq!((network.ssid(), network.security(), network.hidden()), (cafe, WifiSecurity::Psk, false));
        for picked in [Some(&picked), None] {
            assert_eq!(typed("My \u{FFFD}", key(), picked), Err(WifiRefusal::Name));
        }
    }

    #[test]
    fn every_end_says_whether_the_password_left() {
        let words = |end| end_words(end, "Pixel", "Cafe");
        let says = |outcome, given| words(WifiShareEnd::Answered { outcome, given });
        assert_eq!(says(WifiOutcome::Saved, true).0, "Pixel has Cafe now");
        assert_eq!(says(WifiOutcome::Exists, false).0, "Pixel already has Cafe");
        assert_eq!(says(WifiOutcome::Declined, false).1, "The password wasn't sent.");
        // It may have had no way to ask.
        let failed = says(WifiOutcome::Failed, false).1;
        assert!(failed.starts_with("The password wasn't sent. If NectarLink's notifications"), "{failed}");
        for outcome in [WifiOutcome::Declined, WifiOutcome::Failed] {
            assert_eq!(says(outcome, true).1, "It got the password, but says it didn't save it.");
        }
        // Whatever isn't known isn't claimed.
        assert_eq!(words(WifiShareEnd::Unheard), says(WifiOutcome::Shown, true));
        for end in [WifiShareEnd::Closed, WifiShareEnd::NoAnswer] {
            assert_eq!(words(end).1, "The password wasn't sent.");
        }
    }

    #[test]
    fn a_copied_password_is_cleared_once_also_at_the_end() {
        let copied = Copied(Mutex::new((0, None)));
        let clear = |copy| {
            let mut cleared = None;
            copied.clear(copy, |key| cleared = Some(key.to_owned()));
            cleared
        };
        let first = copied.put("first one");
        let second = copied.put("second one");
        assert_eq!(clear(Some(first)), None, "another was copied since");
        assert_eq!(clear(Some(second)).as_deref(), Some("second one"));
        assert_eq!(clear(None), None);
        copied.put("third one");
        assert_eq!(clear(None).as_deref(), Some("third one"), "NectarLink stops within the minute");
    }

    #[test]
    fn the_log_gets_no_words_of_the_other_device() {
        assert_eq!(why(&Error::Protocol("Cafe Lumen, correct horse".into())), "failed");
        assert_eq!(why(&Error::Busy), "busy");
    }
}
