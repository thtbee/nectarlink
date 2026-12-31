// SPDX-License-Identifier: MPL-2.0
//! Screen mirroring (docs/protocol/mirror.md): a PC asks a phone for its
//! screen; once the phone's user agrees, the phone streams encoded video
//! on a stream of its own, which the PC decodes and shows.
//!
//! The phone side keeps latency low over throughput: when the network
//! can't keep up, frames are dropped (never queued for long) and the
//! encoder is asked for a keyframe to start clean from.
//!
//! When the PC asks for it and the phone can, the phone's sound comes on a
//! second stream (PCM), dropped rather than delayed in the same way.
//!
//! Each mirroring is a session the PC numbers: 0 for the phone's screen,
//! others for apps the phone runs on displays of their own (Elevated), each
//! in a window of its own on the PC.

use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use iroh::endpoint::{RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, MAX_FRAME_LEN, PacketKind,
    messages::{
        AppIconKey, AppIconsGet, AppIconsList, AppManage, AppsQuery, MirrorAudioConfig, MirrorConfig,
        MirrorDisplay, MirrorDisplays, MirrorInput, MirrorMouse, MirrorNotice, MirrorOpenNotification,
        MirrorPower, MirrorResize, MirrorRotate, MirrorRun, MirrorSession, MirrorSound, MirrorStart,
        MirrorStop, MirrorVolume, MirrorWindow, MirrorWindows, PhoneApp, PhoneAppIcon, PhoneApps, PointerAt,
        PointerEdge, PointerEnter, PointerMove, PointerScreen, StreamHeader, app_manage, is_icon_rev,
        is_valid_hd_icon, mirror, types,
    },
    read_sound_packet, read_video_packet, video_packet_header, write_frame,
};
use tokio::sync::mpsc;

use crate::{Error, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows phone-to-PC mirroring for a device.
pub(crate) const TOGGLE: &str = "mirroring";
/// The per-device toggle that allows PC-to-phone reverse mirroring (off by default).
pub const PC_MIRROR_TOGGLE: &str = "pc_mirror";
/// The per-device toggle that lets another PC view this PC's screen (off by
/// default). A PC never goes by [`PC_MIRROR_TOGGLE`], nor a phone by this.
pub const PC_SCREEN_TOGGLE: &str = "pc_screen";
/// The per-device toggle that lets a phone view this PC's webcam (off by
/// default), apart from its screen: it allows viewing only, no control.
pub const PC_CAMERA_TOGGLE: &str = "pc_camera";

/// The [`NodeEvent::MirrorNotice`] code this side gives itself, never sent: the
/// connection went, so the mirroring ends without anyone having stopped it.
pub const CONNECTION_LOST: &str = "connection_lost";
/// The same for a phone that sleeps: its system stopped the app, or it's out of reach.
/// It shares its screen again only when its user starts it.
pub const PHONE_ASLEEP: &str = "phone_asleep";

/// Why a phone's platform refuses a PC's mouse (and the phone answers, as
/// `unsupported`): it asks before it shares its screen, and doesn't share it
/// with that PC now.
pub const ASKS_FIRST: &str = "asks before sharing its screen";

fn is_local_desktop(shared: &Shared) -> bool {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    matches!(crate::features::role_of(&local.device), Some(crate::features::Role::Desktop))
}

/// The toggle by which `peer` may view this PC's screen.
pub(crate) fn screen_toggle(shared: &Shared, peer: &DeviceId) -> &'static str {
    if is_local_desktop(shared) && shared.is_desktop(peer) { PC_SCREEN_TOGGLE } else { PC_MIRROR_TOGGLE }
}

/// Whether `peer` may view this PC's screen: always, or allowed once.
pub(crate) fn pc_mirror_allowed(shared: &Shared, peer: &DeviceId) -> bool {
    shared.toggle_on(peer, screen_toggle(shared, peer))
        || shared.pc_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).contains(peer)
}

/// Whether `peer` may view this PC's webcam: always, or allowed once for this
/// connection.
pub(crate) fn pc_camera_allowed(shared: &Shared, peer: &DeviceId) -> bool {
    shared.toggle_on(peer, PC_CAMERA_TOGGLE)
        || shared.pc_camera_sessions.lock().unwrap_or_else(|e| e.into_inner()).contains(peer)
}

/// What another PC says when this one asks for its screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcViewAnswer {
    /// This PC may see it: the video follows.
    Starting,
    /// It asks its user now. The video follows a yes; `pc_refused` a no.
    Asking,
    /// It views this PC's screen itself, and only one of the two can.
    ViewsThisPc,
    /// Its user stopped the view while the connection was gone: a monitor doesn't
    /// come back by itself to that ([`MirrorStart::no_prompt`]).
    Stopped,
    /// Another device sees its screen now: a monitor doesn't come back by itself to that
    /// either, until that one is done.
    InUse,
}

/// Packets waiting to go out, at most. Beyond this the network is behind:
/// sending more would only add delay.
const QUEUE: usize = 4;
/// The same for a stream that's held back (`Pacer`): enough to ride out a
/// short wait, as overflowing costs a keyframe, which is what's slow to send.
const PACED_QUEUE: usize = 8;
/// Sound packets waiting to go out, at most (each is a few milliseconds).
const AUDIO_QUEUE: usize = 24;
/// Video stops going out once the oldest packet not yet reported received is
/// this much later than a round trip takes. QUIC would take megabytes more, and
/// on a slow link that's many seconds between moving the pointer and seeing it.
const MAX_LAG: Duration = Duration::from_millis(250);
/// How long a measured round trip stays in use: long enough to span a busy
/// spell, short enough to notice a move from Wi-Fi to a relay.
const TRIP_MEMORY: Duration = Duration::from_secs(10);
/// Icons in a `mirror.apps` answer, at most, in bytes: the rest go without
/// (the answer stays well inside a frame).
const ICONS_BUDGET: usize = 768 * 1024;
/// Room a `mirror.apps` answer leaves in its frame, for the envelope around
/// it: [`fit_apps`] drops icons, then apps, until the rest fits.
const APPS_FRAME_MARGIN: usize = 16 * 1024;
/// How long a PC waits for a phone to do something to one of its apps: it
/// checks the result before it answers.
pub(crate) const APP_MANAGE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a PC waits for every app of a phone (`AppsQuery::all`): the
/// phone reads each one's name, hundreds of them.
const ALL_APPS_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a phone didn't do what a PC asked of one of its apps
/// (`mirror.apps.manage`, #762), as its platform says.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppManageRefusal {
    /// The phone's "Manage apps from this PC" switch is off for that PC.
    #[error("Manage apps from this PC is off on the phone")]
    SwitchOff,
    /// The phone never does that to this app.
    #[error("the phone doesn't do this to that app")]
    Protected,
    /// Not on this phone, or not on its Android.
    #[error("the phone can't do this")]
    Unsupported,
    /// It tried and it didn't work. The reason is for logs and never names
    /// the app.
    #[error("it didn't work: {0}")]
    Failed(String),
}

/// Why a PC's `mirror.apps.manage` didn't happen: the phone's own reasons,
/// which the PC tells its user, or any other error.
#[derive(Debug, thiserror::Error)]
pub enum AppManageError {
    /// "Manage apps from this PC" is off on the phone.
    #[error("Manage apps from this PC is off on the phone")]
    SwitchOff,
    /// The phone never does that to this app.
    #[error("the phone doesn't do this to that app")]
    Protected,
    #[error(transparent)]
    Other(#[from] Error),
}

impl AppManageError {
    /// The phone's answer, read: its own refusals by code, anything else as
    /// any other request's would be.
    pub(crate) fn from_reply(reply: &Envelope) -> std::result::Result<(), Self> {
        match reply.expect(types::OK) {
            Ok(()) => Ok(()),
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == app_manage::SWITCH_OFF =>
            {
                Err(Self::SwitchOff)
            }
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == app_manage::PROTECTED =>
            {
                Err(Self::Protected)
            }
            Err(e) => Err(Self::Other(e.into())),
        }
    }
}

/// What the PC's app gets of a mirroring stream. Called from the core's
/// threads; must return quickly (hand the work to a thread of its own).
pub trait MirrorSink: Send + Sync {
    /// The stream's format: first, and again when it changes.
    fn config(&self, config: MirrorConfig);
    /// Encoded video (Annex B), `keyframe` when it starts fresh.
    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>);
    /// The stream ended (the phone stopped, or the connection dropped).
    fn ended(&self);
    /// The sound's format: first on the sound stream, and when it changes.
    fn audio_config(&self, _config: MirrorAudioConfig) {}
    /// Sound, in that format.
    fn audio(&self, _time_us: u64, _data: Vec<u8>) {}
    /// The sound stream ended.
    fn audio_ended(&self) {}
}

impl std::fmt::Debug for dyn MirrorSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MirrorSink")
    }
}

mod audio;
mod monitor;
mod pc;
mod phone;
mod run;
mod stream;

use audio::*;
pub(crate) use monitor::MonitorViews;
pub(crate) use pc::*;
pub use phone::*;
pub(crate) use run::{MirrorRuns, Seen};
pub use stream::*;

#[cfg(test)]
mod tests;
