// SPDX-License-Identifier: MPL-2.0
//! A phone's wallpaper on a PC's Home (`docs/protocol/wallpaper.md`).
//!
//! A PC set to show the phone's wallpaper asks with `wallpaper.watch` each
//! time the phone connects. The phone answers with `wallpaper.image` right
//! away and again whenever its app says the wallpaper changed
//! ([`crate::Node::wallpaper_changed`]), for as long as that session lasts.
//! Both sides go by their own `photos` toggle for the other: a phone with it
//! off for a PC sends no picture (`why: "off"`), and a PC with it off for a
//! phone neither asks nor keeps one.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};

pub use nectarlink_protocol::messages::{
    Wallpaper, WallpaperWatch,
    wallpaper::{ACCESS, LIVE, MAX_BYTES, MAX_SIDE, NONE, OFF, SEND, STORE, WHYS, is_valid_jpeg},
};
use nectarlink_protocol::{DeviceId, Envelope, ErrorCode, messages::types};

use crate::{
    Error, Result,
    events::NodeEvent,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
};

/// The device toggle both sides go by: a wallpaper is a picture like the
/// phone's photos.
pub(crate) const TOGGLE: &str = crate::photos::TOGGLE;

/// Who watches this phone's wallpaper and what it is now (phone side), and
/// which phones this PC asked (PC side).
#[derive(Default)]
pub(crate) struct State {
    /// The sessions of the PCs that asked, by PC. A session that ended (the
    /// PC asks again on its next one) is skipped and dropped.
    watchers: Mutex<HashMap<DeviceId, Weak<Session>>>,
    /// The wallpaper as last read, until the app says it changed. Held while
    /// reading, so PCs asking at once read it once.
    latest: tokio::sync::Mutex<Option<Wallpaper>>,
    /// The phones this PC asked for their wallpaper: what they send while
    /// not asked is dropped.
    asked: Mutex<HashSet<DeviceId>>,
    /// The PCs a picture is on its way to (phone side): one at a time each,
    /// as the one on its way reads the wallpaper as it is then.
    sending: Mutex<HashSet<DeviceId>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn watch(&self, pc: DeviceId, session: &Arc<Session>) {
        lock(&self.watchers).insert(pc, Arc::downgrade(session));
    }

    fn unwatch(&self, pc: &DeviceId) {
        lock(&self.watchers).remove(pc);
    }

    /// The live sessions that watch, dropping the ones that ended.
    fn watching(&self, shared: &Shared) -> Vec<Arc<Session>> {
        let mut watchers = lock(&self.watchers);
        watchers.retain(|pc, weak| current(shared, pc, weak).is_some());
        watchers.iter().filter_map(|(pc, weak)| current(shared, pc, weak)).collect()
    }

    /// The session of `pc` that watches, if it's still the current one.
    fn watching_session(&self, shared: &Shared, pc: &DeviceId) -> Option<Arc<Session>> {
        lock(&self.watchers).get(pc).and_then(|weak| current(shared, pc, weak))
    }

    fn set_asked(&self, phone: DeviceId, on: bool) {
        let mut asked = lock(&self.asked);
        if on {
            asked.insert(phone);
        } else {
            asked.remove(&phone);
        }
    }

    /// `peer` isn't paired any more.
    pub(crate) fn forget(&self, peer: &DeviceId) {
        lock(&self.watchers).remove(peer);
        lock(&self.asked).remove(peer);
    }

    fn was_asked(&self, phone: &DeviceId) -> bool {
        lock(&self.asked).contains(phone)
    }
}

/// `weak` when it's `pc`'s current, live session.
fn current(shared: &Shared, pc: &DeviceId, weak: &Weak<Session>) -> Option<Arc<Session>> {
    let session = weak.upgrade()?;
    let now = shared.session(pc)?;
    Arc::ptr_eq(&session, &now).then_some(session)
}

/// What a phone sends of what its app read: a picture that fits, or a known
/// reason.
fn checked(read: Wallpaper) -> Wallpaper {
    let checked = read.sanitized();
    if checked.jpeg.is_none() && checked.why.is_empty() {
        return Wallpaper::without(NONE);
    }
    checked
}

impl Shared {
    /// This phone's wallpaper as it is now, read once until it changes.
    async fn current_wallpaper(&self) -> Wallpaper {
        let mut latest = self.wallpaper.latest.lock().await;
        if let Some(known) = latest.as_ref() {
            return known.clone();
        }
        let platform = self.platform.clone();
        let read = tokio::task::spawn_blocking(move || platform.phone_wallpaper())
            .await
            .map(checked)
            .unwrap_or_else(|_| Wallpaper::without(NONE));
        *latest = Some(read.clone());
        read
    }

    /// Sends this phone's wallpaper to a PC that watches it, or why not.
    async fn send_wallpaper(&self, session: &Arc<Session>) {
        let body = if self.toggle_on(&session.peer, TOGGLE) {
            self.current_wallpaper().await
        } else {
            Wallpaper::without(OFF)
        };
        if let Ok(env) = Envelope::new(types::WALLPAPER_IMAGE, &body) {
            let _ = session.send(env).await;
        }
    }

    /// Phone: the `photos` toggle for `pc` changed. A PC that watches gets
    /// the picture, or the word that it's off.
    pub(crate) fn wallpaper_toggled(self: &Arc<Self>, pc: DeviceId) {
        if let Some(session) = self.wallpaper.watching_session(self, &pc) {
            let shared = self.clone();
            self.runtime.spawn(async move { shared.send_wallpaper(&session).await });
        }
    }
}

/// Phone: the wallpaper changed, or what may be read of it (a permission
/// came or went): read it again and send it to every PC that watches, if it
/// isn't what they already have. Android also says the wallpaper changed
/// when only its colours were worked out again (dark mode, some live and
/// rotating wallpapers), and resending the same picture each time added up.
pub(crate) async fn changed(shared: &Arc<Shared>) {
    let sessions = shared.wallpaper.watching(shared);
    // Forgotten even with nobody watching: the next PC to ask reads it anew.
    let before = shared.wallpaper.latest.lock().await.take();
    if sessions.is_empty() {
        return;
    }
    if let Some(before) = before
        && before == shared.current_wallpaper().await
    {
        tracing::debug!("the wallpaper read again is the same; not sent");
        return;
    }
    for session in sessions {
        shared.send_wallpaper(&session).await;
    }
}

/// PC: asks `session`'s phone for its wallpaper now and after every change,
/// or to stop. Only while this PC's `photos` toggle for it is on.
pub(crate) async fn watch(shared: &Arc<Shared>, session: &Arc<Session>, on: bool) -> Result<()> {
    let phone = session.peer;
    if on && !shared.toggle_on(&phone, TOGGLE) {
        return Err(Error::Denied);
    }
    if !shared.offers(&phone, SEND)? {
        return Err(Error::Unsupported);
    }
    // Before it goes: the picture can come before the reply.
    shared.wallpaper.set_asked(phone, on);
    let env = Envelope::new(types::WALLPAPER_WATCH, &WallpaperWatch { on })?;
    let answer = session.request(env, REQUEST_TIMEOUT).await.and_then(|reply| Ok(reply.expect(types::OK)?));
    if answer.is_err() && on {
        shared.wallpaper.set_asked(phone, false);
    }
    answer
}

/// Handles `wallpaper.watch` (on a phone) and `wallpaper.image` (on a PC).
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::WALLPAPER_WATCH => {
            let watch: WallpaperWatch = env.body()?;
            if !shared.we_offer(SEND) {
                if env.id.is_some() {
                    let reply =
                        Envelope::error(ErrorCode::Unsupported, "this device doesn't send its wallpaper");
                    session.send(reply.reply_to(env.id)).await?;
                }
                return Ok(true);
            }
            // With no other PC watching, the phone's app may not have been
            // listening for changes (it stops while no PC is connected), so
            // the picture kept from before can be out of date: read it anew.
            let fresh = watch.on && !shared.wallpaper.watching(shared).iter().any(|s| s.peer != peer);
            if watch.on {
                shared.wallpaper.watch(peer, session);
            } else {
                shared.wallpaper.unwatch(&peer);
            }
            if env.id.is_some() {
                session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
            }
            // Reading the picture takes a moment, and waits for a read already
            // going: not on the session's own loop. One on its way to this PC
            // already reads it as it is then.
            if watch.on && lock(&shared.wallpaper.sending).insert(peer) {
                let (shared, session) = (shared.clone(), session.clone());
                tokio::spawn(async move {
                    if fresh {
                        *shared.wallpaper.latest.lock().await = None;
                    }
                    shared.send_wallpaper(&session).await;
                    lock(&shared.wallpaper.sending).remove(&peer);
                });
            }
        }
        types::WALLPAPER_IMAGE => {
            let image: Wallpaper = env.body()?;
            if shared.wallpaper.was_asked(&peer) && shared.toggle_on(&peer, TOGGLE) {
                shared.emit(NodeEvent::Wallpaper { device: peer, wallpaper: checked(image) });
            } else {
                tracing::debug!(peer = %peer.short(), "dropped a wallpaper nobody asked for");
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(len: usize) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x03, 0x0C, 0x01, 0x68, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(len, 1);
        bytes
    }

    #[test]
    fn a_phone_sends_a_picture_that_fits_or_a_known_reason() {
        assert_eq!(checked(Wallpaper::picture(jpeg(30_000))), Wallpaper::picture(jpeg(30_000)));
        assert_eq!(checked(Wallpaper::picture(jpeg(MAX_BYTES + 1))), Wallpaper::without(NONE));
        assert_eq!(checked(Wallpaper::picture(vec![1, 2, 3, 4, 5])), Wallpaper::without(NONE));
        for why in WHYS {
            assert_eq!(checked(Wallpaper::without(why)), Wallpaper::without(why));
        }
        assert_eq!(checked(Wallpaper::default()), Wallpaper::without(NONE));
        assert_eq!(checked(Wallpaper::without("unheard of")), Wallpaper::without(NONE));
    }

    #[test]
    fn a_pc_keeps_what_it_asked_for_only() {
        let state = State::default();
        let phone = DeviceId([7; 32]);
        assert!(!state.was_asked(&phone));
        state.set_asked(phone, true);
        assert!(state.was_asked(&phone));
        state.set_asked(phone, false);
        assert!(!state.was_asked(&phone));
        state.set_asked(phone, true);
        state.forget(&phone);
        assert!(!state.was_asked(&phone), "it was unpaired");
    }

    #[test]
    fn the_toggle_is_the_photos_one() {
        assert_eq!(TOGGLE, "photos");
        assert_eq!(crate::features::toggle_default(TOGGLE), Some(true));
    }
}
