// SPDX-License-Identifier: MPL-2.0
//! A PC's audio outputs, each with its own volume, on a phone
//! (`docs/protocol/deck.md` §2.8, #1731).
//!
//! A phone asks with `pc.outputs.watch` when its user opens the list, and the
//! PC sends `pc.outputs` right away and after every change until the phone
//! asks it to stop or the session ends. With no phone looking, the PC reads
//! and sends nothing. `pc.output.set` changes one output's volume or mute;
//! `pc.audio.set { output }` still picks the default one.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

pub use nectarlink_protocol::messages::{
    PcOutput, PcOutputSet, PcOutputs, PcOutputsWatch, deck::PC_AUDIO_OUTPUTS,
};
use nectarlink_protocol::{DeviceId, Envelope, ErrorCode, messages::types};

use super::INPUT_TOGGLE;
use crate::{
    Error, Result,
    config::Platform,
    events::NodeEvent,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
};

/// The least time between two lists: a slider that's dragged changes the
/// volume many times a second.
const SEND_EVERY: Duration = Duration::from_millis(100);

/// Who looks at this PC's outputs (PC side), and which PCs this phone asked
/// (phone side).
#[derive(Default)]
pub(crate) struct State {
    looking: Mutex<Looking>,
    /// Held while the platform is told, so it hears the newest last.
    telling: Mutex<()>,
    /// The PCs whose list is open on this phone: one sent while it isn't is dropped.
    asked: Mutex<HashSet<DeviceId>>,
}

#[derive(Default)]
struct Looking {
    /// The phones that look, with the list each got last.
    phones: HashMap<DeviceId, Option<PcOutputs>>,
    /// The phones that look but may not at the moment: their switch was turned
    /// off since they asked. They get the list again once it's back on.
    denied: HashSet<DeviceId>,
    /// The outputs as last read for them; `None` while nobody looks.
    latest: Option<PcOutputs>,
    /// A list is being read and sent.
    sending: bool,
    /// Something changed meanwhile: read it again.
    again: bool,
    /// What the platform was told last.
    told: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn add(&self, phone: DeviceId) {
        let mut looking = lock(&self.looking);
        looking.denied.remove(&phone);
        // Asked again: it gets the list even if it's the one it had.
        looking.phones.insert(phone, None);
    }

    /// `peer` doesn't look any more, or this phone's session with it is over.
    pub(crate) fn remove_peer(&self, peer: &DeviceId) {
        self.stop_looking(peer);
        lock(&self.asked).remove(peer);
    }

    /// PC: `peer` doesn't look any more, as far as this PC knows. After a new session
    /// took the place of the one it asked over, it asks again if it still does.
    pub(crate) fn stop_looking(&self, peer: &DeviceId) {
        let mut looking = lock(&self.looking);
        looking.denied.remove(peer);
        looking.phones.remove(peer);
        if looking.phones.is_empty() {
            looking.latest = None;
        }
    }

    /// Goes by whether `peer` is `allowed` to look now, asked under the lock so the
    /// newest answer counts. Whether that changed anything for it.
    fn set_allowed(&self, peer: &DeviceId, allowed: impl FnOnce() -> bool) -> bool {
        let mut looking = lock(&self.looking);
        if allowed() {
            let back = looking.denied.remove(peer);
            if back {
                looking.phones.insert(*peer, None);
            }
            return back;
        }
        let gone = looking.phones.remove(peer).is_some();
        if gone {
            looking.denied.insert(*peer);
            if looking.phones.is_empty() {
                looking.latest = None;
            }
        }
        gone
    }

    /// Tells the platform when the first phone looks, or none does any more,
    /// so it follows the volume of every output only meanwhile.
    pub(crate) fn tell(self: &Arc<Self>, platform: &Arc<dyn Platform>) {
        {
            let looking = lock(&self.looking);
            let on = !looking.phones.is_empty();
            if looking.told == on {
                return;
            }
        }
        let (state, platform) = (self.clone(), platform.clone());
        tokio::task::spawn_blocking(move || {
            let _telling = lock(&state.telling);
            let on = {
                let mut looking = lock(&state.looking);
                let on = !looking.phones.is_empty();
                if looking.told == on {
                    return;
                }
                looking.told = on;
                on
            };
            platform.watch_pc_outputs(on);
        });
    }

    fn set_asked(&self, pc: DeviceId, on: bool) {
        let mut asked = lock(&self.asked);
        if on {
            asked.insert(pc);
        } else {
            asked.remove(&pc);
        }
    }

    fn was_asked(&self, pc: &DeviceId) -> bool {
        lock(&self.asked).contains(pc)
    }
}

impl Shared {
    /// Whether `peer` may see and change this PC's outputs: what its volume
    /// needs, PC actions or remote input on for that phone.
    fn may_use_outputs(&self, peer: &DeviceId) -> bool {
        self.toggle_on(peer, crate::actions::POWER_TOGGLE) || self.toggle_on(peer, INPUT_TOGGLE)
    }

    async fn read_outputs(&self) -> PcOutputs {
        let platform = self.platform.clone();
        let outputs = tokio::task::spawn_blocking(move || platform.pc_outputs()).await.unwrap_or_default();
        PcOutputs { outputs }.sanitized()
    }

    /// Whether `id` is one of this PC's outputs now. The list the phones look
    /// at is kept up to date; without one it's read.
    async fn has_output(&self, id: &str) -> bool {
        let known = |list: &PcOutputs| list.outputs.iter().any(|o| o.id == id);
        if lock(&self.deck.outputs.looking).latest.as_ref().is_some_and(known) {
            return true;
        }
        known(&self.read_outputs().await)
    }

    /// Sends `list` to the phones that look and don't have it yet.
    async fn send_outputs(&self, list: &PcOutputs) {
        let Ok(env) = Envelope::new(types::PC_OUTPUTS, list) else { return };
        let phones: Vec<DeviceId> = {
            let mut looking = lock(&self.deck.outputs.looking);
            // The last phone may have stopped looking while it was read.
            looking.latest = (!looking.phones.is_empty()).then(|| list.clone());
            looking.phones.iter().filter(|(_, had)| had.as_ref() != Some(list)).map(|(id, _)| *id).collect()
        };
        for phone in phones {
            // Its switch can have been turned off since it asked.
            let Some(session) = self.session(&phone).filter(|_| self.may_use_outputs(&phone)) else {
                continue;
            };
            if session.send(env.clone()).await.is_ok()
                && let Some(had) = lock(&self.deck.outputs.looking).phones.get_mut(&phone)
            {
                *had = Some(list.clone());
            }
        }
    }
}

/// PC: its outputs changed, or one's volume or mute. They're read and sent to
/// the phones that look, in the background; nothing happens while none does.
pub(crate) fn changed(shared: &Arc<Shared>) {
    {
        let mut looking = lock(&shared.deck.outputs.looking);
        if looking.phones.is_empty() {
            return;
        }
        if looking.sending {
            looking.again = true;
            return;
        }
        looking.sending = true;
        looking.again = false;
    }
    let shared = shared.clone();
    shared.runtime.clone().spawn(async move {
        loop {
            let list = shared.read_outputs().await;
            shared.send_outputs(&list).await;
            tokio::time::sleep(SEND_EVERY).await;
            let mut looking = lock(&shared.deck.outputs.looking);
            if !std::mem::take(&mut looking.again) || looking.phones.is_empty() {
                looking.sending = false;
                break;
            }
        }
    });
}

/// PC: a switch that lets `peer` use the outputs was turned on or off. Off, a
/// phone that looks doesn't count, so nothing is read for it.
pub(crate) fn permission_changed(shared: &Arc<Shared>, peer: &DeviceId) {
    let state = &shared.deck.outputs;
    if state.set_allowed(peer, || shared.may_use_outputs(peer)) {
        // A switch can be turned from any thread, and `tell` starts work of its own.
        let _runtime = shared.runtime.enter();
        state.tell(&shared.platform);
        changed(shared);
    }
}

/// Phone: asks a PC for its outputs now and after every change (`on`), or to stop.
pub(crate) async fn watch(shared: &Arc<Shared>, session: &Arc<Session>, on: bool) -> Result<()> {
    let pc = session.peer;
    if !shared.offers(&pc, PC_AUDIO_OUTPUTS)? {
        return Err(Error::Unsupported);
    }
    // Before it goes: the list can come before the reply.
    shared.deck.outputs.set_asked(pc, on);
    let env = Envelope::new(types::PC_OUTPUTS_WATCH, &PcOutputsWatch { on })?;
    let answer = session.request(env, REQUEST_TIMEOUT).await.and_then(|reply| Ok(reply.expect(types::OK)?));
    if answer.is_err() && on {
        shared.deck.outputs.set_asked(pc, false);
    }
    answer
}

/// Phone: changes the volume (`0..=100`) or mute of one of a PC's outputs.
pub(crate) async fn set(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    id: String,
    volume: Option<u8>,
    muted: Option<bool>,
) -> Result<()> {
    let req = PcOutputSet { id, volume, muted };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid PC output request".into()));
    }
    if !shared.offers(&session.peer, PC_AUDIO_OUTPUTS)? {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::PC_OUTPUT_SET, &req)?;
    session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Handles `pc.outputs.watch` and `pc.output.set` (on a PC) and `pc.outputs`
/// (on a phone).
pub(super) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::PC_OUTPUTS_WATCH => {
            let reply = match env.body::<PcOutputsWatch>() {
                Ok(watch) => answer_watch(shared, &peer, watch.on),
                Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid pc.outputs.watch body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::PC_OUTPUT_SET => {
            let reply = match env.body::<PcOutputSet>() {
                Ok(req) => run_set(shared, &peer, req).await,
                Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid pc.output.set body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::PC_OUTPUTS => {
            let list: PcOutputs = env.body()?;
            if shared.deck.outputs.was_asked(&peer) {
                shared.emit(NodeEvent::PcOutputs { device: peer, outputs: list.sanitized().outputs });
            } else {
                tracing::debug!(peer = %peer.short(), "dropped a list of outputs nobody asked for");
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn answer_watch(shared: &Arc<Shared>, peer: &DeviceId, on: bool) -> Envelope {
    if !shared.we_offer(PC_AUDIO_OUTPUTS) {
        return Envelope::error(ErrorCode::Unsupported, "this device doesn't list its audio outputs");
    }
    // Stopping needs no permission.
    if on && !shared.may_use_outputs(peer) {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    let state = &shared.deck.outputs;
    if on {
        state.add(*peer);
        // Turned off since it was checked above.
        state.set_allowed(peer, || shared.may_use_outputs(peer));
    } else {
        state.remove_peer(peer);
    }
    state.tell(&shared.platform);
    changed(shared);
    Envelope::empty(types::OK)
}

async fn run_set(shared: &Arc<Shared>, peer: &DeviceId, req: PcOutputSet) -> Envelope {
    if !req.is_valid() {
        return Envelope::error(ErrorCode::BadMessage, "invalid output, volume or mute");
    }
    if !shared.we_offer(PC_AUDIO_OUTPUTS) {
        return Envelope::error(ErrorCode::Unsupported, "this device doesn't list its audio outputs");
    }
    if !shared.may_use_outputs(peer) {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    if !shared.has_output(&req.id).await {
        return Envelope::error(ErrorCode::NotFound, "no such output");
    }
    let platform = shared.platform.clone();
    let from = *peer;
    let ran =
        tokio::task::spawn_blocking(move || platform.set_pc_output(&from, &req.id, req.volume, req.muted))
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
    match ran {
        Ok(()) => {
            changed(shared);
            Envelope::empty(types::OK)
        }
        Err(reason) => {
            tracing::warn!(reason, "pc.output.set failed");
            Envelope::error(ErrorCode::Internal, "failed")
        }
    }
}
