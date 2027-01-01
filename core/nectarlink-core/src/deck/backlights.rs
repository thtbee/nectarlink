// SPDX-License-Identifier: MPL-2.0
//! The brightness of a PC's screens, on a phone (`docs/protocol/deck.md` §2.9).
//!
//! It works as the audio outputs do ([`super::outputs`]): a phone asks with
//! `pc.backlights.watch` while it shows the sliders, and the PC sends
//! `pc.backlights` right away and after every change. `pc.backlight.set` sets
//! one screen's brightness.

use std::sync::Arc;

pub use nectarlink_protocol::messages::{
    PcBacklight, PcBacklightSet, PcBacklights, PcBacklightsWatch, deck::PC_BRIGHTNESS,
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

/// The PC's screens with a brightness to set, as a list phones look at ([`watched`]).
pub(crate) struct Backlights;

impl Watched for Backlights {
    type List = PcBacklights;
    const CAPABILITY: &'static str = PC_BRIGHTNESS;
    const MESSAGE: &'static str = types::PC_BACKLIGHTS;

    fn state(shared: &Shared) -> &Arc<State<Self>> {
        &shared.deck.backlights
    }
    fn read(platform: &dyn Platform) -> PcBacklights {
        PcBacklights { backlights: platform.pc_backlights() }.sanitized()
    }
    fn follow(platform: &dyn Platform, on: bool) {
        platform.watch_pc_backlights(on);
    }
}

/// Whether `id` is one of this PC's screens now. The list the phones look at is
/// kept up to date; without one it's read.
async fn has_backlight(shared: &Shared, id: &str) -> bool {
    let known = |list: PcBacklights| list.backlights.iter().any(|d| d.id == id);
    shared.deck.backlights.latest().is_some_and(known)
        || watched::read::<Backlights>(shared).await.is_some_and(known)
}

/// PC: its screens changed, or one's brightness. They're read and sent to the
/// phones that look, in the background; nothing happens while none does.
pub(crate) fn changed(shared: &Arc<Shared>) {
    watched::changed::<Backlights>(shared);
}

/// Phone: asks a PC for its screens now and after every change (`on`), or to stop.
pub(crate) async fn watch(shared: &Arc<Shared>, session: &Arc<Session>, on: bool) -> Result<()> {
    let request = Envelope::new(types::PC_BACKLIGHTS_WATCH, &PcBacklightsWatch { on })?;
    watched::watch::<Backlights>(shared, session, request, on).await
}

/// Phone: sets the brightness (`0..=100`) of one of a PC's screens.
pub(crate) async fn set(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    id: String,
    brightness: u8,
) -> Result<()> {
    let req = PcBacklightSet { id, brightness };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid PC backlight request".into()));
    }
    if !shared.offers(&session.peer, PC_BRIGHTNESS)? {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::PC_BACKLIGHT_SET, &req)?;
    session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Handles `pc.backlights.watch` and `pc.backlight.set` (on a PC) and
/// `pc.backlights` (on a phone).
pub(super) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::PC_BACKLIGHTS_WATCH => {
            let reply = match env.body::<PcBacklightsWatch>() {
                Ok(watch) => watched::answer_watch::<Backlights>(shared, &peer, watch.on),
                Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid pc.backlights.watch body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::PC_BACKLIGHT_SET => {
            let reply = match env.body::<PcBacklightSet>() {
                Ok(req) => run_set(shared, &peer, req).await,
                Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid pc.backlight.set body"),
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::PC_BACKLIGHTS => {
            let list: PcBacklights = env.body()?;
            if shared.deck.backlights.was_asked(&peer) {
                shared
                    .emit(NodeEvent::PcBacklights { device: peer, backlights: list.sanitized().backlights });
            } else {
                tracing::debug!(peer = %peer.short(), "dropped a list of screens nobody asked for");
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

async fn run_set(shared: &Arc<Shared>, peer: &DeviceId, req: PcBacklightSet) -> Envelope {
    if !req.is_valid() {
        return Envelope::error(ErrorCode::BadMessage, "invalid screen or brightness");
    }
    if !shared.we_offer(PC_BRIGHTNESS) {
        return Envelope::error(ErrorCode::Unsupported, "this device can't set its screens' brightness");
    }
    if !shared.may_use_controls(peer) {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    if !has_backlight(shared, &req.id).await {
        return Envelope::error(ErrorCode::NotFound, "no such screen");
    }
    let platform = shared.platform.clone();
    let from = *peer;
    let ran = tokio::task::spawn_blocking(move || platform.set_pc_backlight(&from, &req.id, req.brightness))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    match ran {
        Ok(()) => {
            changed(shared);
            Envelope::empty(types::OK)
        }
        Err(reason) => {
            tracing::warn!(reason, "pc.backlight.set failed");
            Envelope::error(ErrorCode::Internal, "failed")
        }
    }
}
