// SPDX-License-Identifier: MPL-2.0
//! A PC's audio outputs, each with its own volume, on a phone
//! (`docs/protocol/deck.md` §2.8, #1731).
//!
//! A phone asks with `pc.outputs.watch` when its user opens the list, and the
//! PC sends `pc.outputs` right away and after every change until the phone
//! asks it to stop or the session ends. With no phone looking, the PC reads
//! and sends nothing. `pc.output.set` changes one output's volume or mute;
//! `pc.audio.set { output }` still picks the default one.

use std::sync::Arc;

pub use nectarlink_protocol::messages::{
    PcOutput, PcOutputSet, PcOutputs, PcOutputsWatch, deck::PC_AUDIO_OUTPUTS,
};
use nectarlink_protocol::{DeviceId, Envelope, ErrorCode, messages::types};

use super::watched::{self, State, Watched};
use crate::{
    Error, Result,
    config::Platform,
    events::NodeEvent,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
};

/// The PC's audio outputs, as a list phones look at ([`watched`]).
pub(crate) struct Outputs;

impl Watched for Outputs {
    type List = PcOutputs;
    const CAPABILITY: &'static str = PC_AUDIO_OUTPUTS;
    const MESSAGE: &'static str = types::PC_OUTPUTS;

    fn state(shared: &Shared) -> &Arc<State<Self>> {
        &shared.deck.outputs
    }
    fn read(platform: &dyn Platform) -> PcOutputs {
        PcOutputs { outputs: platform.pc_outputs() }.sanitized()
    }
    fn follow(platform: &dyn Platform, on: bool) {
        platform.watch_pc_outputs(on);
    }
}

/// Whether `id` is one of this PC's outputs now. The list the phones look
/// at is kept up to date; without one it's read.
async fn has_output(shared: &Shared, id: &str) -> bool {
    let known = |list: PcOutputs| list.outputs.iter().any(|o| o.id == id);
    shared.deck.outputs.latest().is_some_and(known)
        || watched::read::<Outputs>(shared).await.is_some_and(known)
}

/// PC: its outputs changed, or one's volume or mute. They're read and sent to
/// the phones that look, in the background; nothing happens while none does.
pub(crate) fn changed(shared: &Arc<Shared>) {
    watched::changed::<Outputs>(shared);
}

/// Phone: asks a PC for its outputs now and after every change (`on`), or to stop.
pub(crate) async fn watch(shared: &Arc<Shared>, session: &Arc<Session>, on: bool) -> Result<()> {
    let request = Envelope::new(types::PC_OUTPUTS_WATCH, &PcOutputsWatch { on })?;
    watched::watch::<Outputs>(shared, session, request, on).await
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
                Ok(watch) => watched::answer_watch::<Outputs>(shared, &peer, watch.on),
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

async fn run_set(shared: &Arc<Shared>, peer: &DeviceId, req: PcOutputSet) -> Envelope {
    if !req.is_valid() {
        return Envelope::error(ErrorCode::BadMessage, "invalid output, volume or mute");
    }
    if !shared.we_offer(PC_AUDIO_OUTPUTS) {
        return Envelope::error(ErrorCode::Unsupported, "this device doesn't list its audio outputs");
    }
    if !shared.may_use_controls(peer) {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    if !has_output(shared, &req.id).await {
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
