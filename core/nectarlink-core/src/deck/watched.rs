// SPDX-License-Identifier: MPL-2.0

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use nectarlink_protocol::{DeviceId, Envelope, ErrorCode, messages::types};
use serde::Serialize;

use super::INPUT_TOGGLE;
use crate::{
    Error, Result,
    config::Platform,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
};

const SEND_EVERY: Duration = Duration::from_millis(100);

pub(crate) trait Watched: Sized + 'static {
    type List: Clone + PartialEq + Serialize + Send + Sync + 'static;
    const CAPABILITY: &'static str;
    const MESSAGE: &'static str;

    fn state(shared: &Shared) -> &Arc<State<Self>>;
    fn read(platform: &dyn Platform) -> Self::List;
    fn follow(platform: &dyn Platform, on: bool);
}

pub(crate) struct State<W: Watched> {
    looking: Mutex<Looking<W::List>>,
    /// Held while the platform is told, so it hears the newest last.
    telling: Mutex<()>,
    /// The PCs whose list is open on this phone: one sent while it isn't is dropped.
    asked: Mutex<HashSet<DeviceId>>,
}

struct Looking<L> {
    /// The phones that look, with the list each got last.
    phones: HashMap<DeviceId, Option<L>>,
    /// The phones that look but may not at the moment: their switch was turned
    /// off since they asked. They get the list again once it's back on.
    denied: HashSet<DeviceId>,
    latest: Option<L>,
    /// A list is being read and sent.
    sending: bool,
    /// Something changed meanwhile: read it again.
    again: bool,
    /// What the platform was told last.
    told: bool,
}

impl<W: Watched> Default for State<W> {
    fn default() -> Self {
        Self {
            looking: Mutex::new(Looking {
                phones: HashMap::new(),
                denied: HashSet::new(),
                latest: None,
                sending: false,
                again: false,
                told: false,
            }),
            telling: Mutex::default(),
            asked: Mutex::default(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<W: Watched> State<W> {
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
            W::follow(&*platform, on);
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

    pub(super) fn was_asked(&self, pc: &DeviceId) -> bool {
        lock(&self.asked).contains(pc)
    }

    pub(super) fn latest(&self) -> Option<W::List> {
        lock(&self.looking).latest.clone()
    }
}

impl Shared {
    pub(super) fn may_use_controls(&self, peer: &DeviceId) -> bool {
        self.toggle_on(peer, crate::actions::POWER_TOGGLE) || self.toggle_on(peer, INPUT_TOGGLE)
    }
}

pub(super) async fn read<W: Watched>(shared: &Shared) -> Option<W::List> {
    let platform = shared.platform.clone();
    tokio::task::spawn_blocking(move || W::read(&*platform)).await.ok()
}

/// Sends `list` to the phones that look and don't have it yet.
async fn send<W: Watched>(shared: &Shared, list: &W::List) {
    let Ok(env) = Envelope::new(W::MESSAGE, list) else { return };
    let state = W::state(shared);
    let phones: Vec<DeviceId> = {
        let mut looking = lock(&state.looking);
        // The last phone may have stopped looking while it was read.
        looking.latest = (!looking.phones.is_empty()).then(|| list.clone());
        looking.phones.iter().filter(|(_, had)| had.as_ref() != Some(list)).map(|(id, _)| *id).collect()
    };
    for phone in phones {
        // Its switch can have been turned off since it asked.
        let Some(session) = shared.session(&phone).filter(|_| shared.may_use_controls(&phone)) else {
            continue;
        };
        if session.send(env.clone()).await.is_ok()
            && let Some(had) = lock(&state.looking).phones.get_mut(&phone)
        {
            *had = Some(list.clone());
        }
    }
}

pub(crate) fn changed<W: Watched>(shared: &Arc<Shared>) {
    {
        let mut looking = lock(&W::state(shared).looking);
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
            if let Some(list) = read::<W>(&shared).await {
                send::<W>(&shared, &list).await;
            }
            tokio::time::sleep(SEND_EVERY).await;
            let mut looking = lock(&W::state(&shared).looking);
            if !std::mem::take(&mut looking.again) || looking.phones.is_empty() {
                looking.sending = false;
                break;
            }
        }
    });
}

pub(crate) fn permission_changed<W: Watched>(shared: &Arc<Shared>, peer: &DeviceId) {
    let state = W::state(shared);
    if state.set_allowed(peer, || shared.may_use_controls(peer)) {
        // A switch can be turned from any thread, and `tell` starts work of its own.
        let _runtime = shared.runtime.enter();
        state.tell(&shared.platform);
        changed::<W>(shared);
    }
}

pub(super) async fn watch<W: Watched>(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    request: Envelope,
    on: bool,
) -> Result<()> {
    let pc = session.peer;
    if !shared.offers(&pc, W::CAPABILITY)? {
        return Err(Error::Unsupported);
    }
    let state = W::state(shared);
    // Before it goes: the list can come before the reply.
    state.set_asked(pc, on);
    let answer =
        session.request(request, REQUEST_TIMEOUT).await.and_then(|reply| Ok(reply.expect(types::OK)?));
    if answer.is_err() && on {
        state.set_asked(pc, false);
    }
    answer
}

pub(super) fn answer_watch<W: Watched>(shared: &Arc<Shared>, peer: &DeviceId, on: bool) -> Envelope {
    if !shared.we_offer(W::CAPABILITY) {
        return Envelope::error(ErrorCode::Unsupported, "this device doesn't have that list");
    }
    // Stopping needs no permission.
    if on && !shared.may_use_controls(peer) {
        return Envelope::error(ErrorCode::Denied, "PC actions are turned off for this device");
    }
    let state = W::state(shared);
    if on {
        state.add(*peer);
        // Turned off since it was checked above.
        state.set_allowed(peer, || shared.may_use_controls(peer));
    } else {
        state.remove_peer(peer);
    }
    state.tell(&shared.platform);
    changed::<W>(shared);
    Envelope::empty(types::OK)
}
