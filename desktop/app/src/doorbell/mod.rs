// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The doorbell (docs/protocol/doorbell.md): this PC wakes NectarLink on a
//! paired iPhone over Bluetooth. The core has the keys and says when to ring;
//! this keeps the Bluetooth service iPhones connect to, knows which of them is
//! there, and lets the user wake one.
//!
//! Off until an iPhone sets it up. The service only runs while one has, or
//! while one is setting it up, so nobody else's Bluetooth changes.

#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    DeviceId, Error, Node, NodeEvent,
    doorbell::{Doorbell, HELLO_UUID, LEN, NoBluetooth, RING_UUID, SERVICE_UUID, Wants},
};
use nectarlink_iphone_radio::doorbell::{self as radio, Bell, CantServe, Desk, Ids};

use crate::{core_host, i18n::tr, state::Changes};

const IDS: Ids = Ids { service: SERVICE_UUID, ring: RING_UUID, hello: HELLO_UUID };

/// How long an iPhone finds this PC after it asked to set the doorbell up.
const FOUND_FOR: Duration = Duration::from_secs(3 * 60);
/// How often the service is looked after: Bluetooth can be turned off and on.
const LOOK_EVERY: Duration = Duration::from_secs(20);
/// How long starting it may hold up the iPhone that asked.
const STARTS_WITHIN: Duration = Duration::from_secs(12);
/// How long the question about a number waits: Bluetooth gives up then too.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);
/// How long a woken iPhone gets to come.
pub const WAKE_WITHIN: Duration = Duration::from_secs(25);

/// What the core knows, or a test's stand-in.
trait Keys: Send + Sync {
    /// Which paired iPhone a hello is from.
    fn whose(&self, hello: &[u8]) -> Option<DeviceId>;
    /// Whether any iPhone has it set up.
    fn any(&self) -> bool;
    /// This iPhone can be rung from now on.
    fn ready(&self, phone: &DeviceId);
    /// A ring for it was taken here and never went out.
    fn missed(&self, phone: &DeviceId);
}

impl Keys for Node {
    fn whose(&self, hello: &[u8]) -> Option<DeviceId> {
        self.doorbell_hello(hello)
    }

    fn any(&self) -> bool {
        self.paired_devices().unwrap_or_default().iter().any(|d| self.doorbell_is_set(&d.id))
    }

    fn ready(&self, phone: &DeviceId) {
        self.doorbell_ready(phone);
    }

    fn missed(&self, phone: &DeviceId) {
        self.doorbell_missed(phone);
    }
}

/// Starts the Bluetooth service.
type Serve = Box<dyn Fn(Arc<dyn Desk>) -> Result<Box<dyn Bell>, CantServe> + Send>;

enum Job {
    /// Something changed: see whether the service is wanted and works.
    Look,
    /// This iPhone said hello, and hears that it was taken about now.
    Ready(DeviceId),
    /// This iPhone sets it up: be found, and say whether that works.
    Show(DeviceId, Sender<Result<(), NoBluetooth>>),
    #[cfg(test)]
    End,
}

/// The number an iPhone shows while it pairs, waiting for the user.
struct Question {
    code: String,
    answer: Sender<bool>,
}

#[derive(Default)]
struct Now {
    bell: Option<Arc<dyn Bell>>,
    /// Why there's none, while one is wanted.
    cant: Option<CantServe>,
    /// What Bluetooth calls each iPhone that is there.
    here: BTreeMap<DeviceId, String>,
    /// The iPhone setting it up, and until when this PC can be found.
    setting_up: Option<(DeviceId, Instant)>,
    question: Option<Question>,
    /// Whose ring the system hasn't taken yet.
    ringing: Option<DeviceId>,
}

/// This PC's side of every doorbell.
struct Doorbells {
    keys: Box<dyn Keys>,
    now: Mutex<Now>,
    jobs: Mutex<Sender<Job>>,
    changed: Box<dyn Fn() + Send + Sync>,
    /// Shows the user the question about a number, wherever the app is.
    asks: Box<dyn Fn() + Send + Sync>,
}

impl Doorbells {
    fn new(
        keys: Box<dyn Keys>,
        changed: Box<dyn Fn() + Send + Sync>,
        asks: Box<dyn Fn() + Send + Sync>,
        serve: Serve,
    ) -> std::io::Result<Arc<Doorbells>> {
        let (jobs, inbox) = mpsc::channel();
        let this = Arc::new(Doorbells { keys, now: Mutex::default(), jobs: Mutex::new(jobs), changed, asks });
        let doorbells = this.clone();
        std::thread::Builder::new()
            .name("doorbell".into())
            .spawn(move || look_after(&doorbells, &serve, &inbox))?;
        Ok(this)
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn job(&self, job: Job) {
        let _ = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).send(job);
    }

    /// Starts, stops or changes the service as it's wanted now. On its own
    /// thread; the lock is never held while the system does something, as the
    /// system calls back meanwhile.
    fn tend(self: &Arc<Self>, serve: &Serve) {
        let (bell, finding) = {
            let mut now = self.now();
            now.setting_up = now.setting_up.filter(|(_, until)| *until > Instant::now());
            (now.bell.clone(), now.setting_up.is_some())
        };
        let wanted = finding || self.keys.any();
        if let Some(bell) = bell {
            if wanted && bell.works() {
                bell.show(finding);
                return;
            }
            let (old, unrung) = {
                let mut now = self.now();
                now.here.clear();
                // Whoever was pairing went with Bluetooth: nothing to compare.
                now.question = None;
                (now.bell.take(), now.ringing.take())
            };
            drop(old);
            drop(bell);
            if let Some(phone) = unrung {
                self.keys.missed(&phone);
            }
            tracing::info!(wanted, "the doorbell's Bluetooth service ended");
            (self.changed)();
        }
        if !wanted {
            self.now().cant = None;
            (self.changed)();
            return;
        }
        let made = serve(self.clone());
        let news = {
            let mut now = self.now();
            let before = now.cant.take();
            match made {
                Ok(bell) => {
                    let bell: Arc<dyn Bell> = bell.into();
                    now.bell = Some(bell.clone());
                    drop(now);
                    bell.show(finding);
                    tracing::info!("the doorbell's Bluetooth service runs");
                    true
                }
                Err(e) => {
                    let news = before.as_ref() != Some(&e);
                    if news {
                        tracing::info!(reason = ?e, "no Bluetooth service for the doorbell");
                    }
                    now.cant = Some(e);
                    news
                }
            }
        };
        if news {
            (self.changed)();
        }
    }

    fn show_for(self: &Arc<Self>, phone: DeviceId, serve: &Serve) -> Result<(), NoBluetooth> {
        self.now().setting_up = Some((phone, Instant::now() + FOUND_FOR));
        self.tend(serve);
        let mut now = self.now();
        if now.bell.is_some() {
            return Ok(());
        }
        now.setting_up = None;
        Err(if now.cant == Some(CantServe::Off) { NoBluetooth::Off } else { NoBluetooth::Missing })
    }

    /// The address Bluetooth knows `phone` by, while it's there.
    fn address(&self, phone: &DeviceId) -> Option<String> {
        radio::address(self.now().here.get(phone)?)
    }

    fn answer(&self, same: bool) {
        if let Some(question) = self.now().question.take() {
            let _ = question.answer.send(same);
        }
        (self.changed)();
    }
}

/// The thread everything about the service happens on.
fn look_after(doorbells: &Arc<Doorbells>, serve: &Serve, inbox: &Receiver<Job>) {
    loop {
        doorbells.tend(serve);
        let wait = {
            let now = doorbells.now();
            match now.setting_up {
                Some((_, until)) => Some(until.saturating_duration_since(Instant::now()).min(LOOK_EVERY)),
                None => (now.bell.is_some() || now.cant.is_some()).then_some(LOOK_EVERY),
            }
        };
        let job = match wait {
            Some(wait) => inbox.recv_timeout(wait),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match job {
            Ok(Job::Look) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Job::Ready(phone)) => doorbells.keys.ready(&phone),
            Ok(Job::Show(phone, answer)) => {
                let _ = answer.send(doorbells.show_for(phone, serve));
            }
            #[cfg(test)]
            Ok(Job::End) => return,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl Desk for Doorbells {
    fn hello(&self, from: &str, hello: &[u8]) -> bool {
        let Some(phone) = self.keys.whose(hello) else {
            tracing::info!("a doorbell hello that no paired iPhone made");
            return false;
        };
        let set_up = {
            let mut now = self.now();
            now.here.insert(phone, from.to_owned());
            now.setting_up.take_if(|(who, _)| *who == phone).is_some()
        };
        tracing::info!(phone = %phone.short(), set_up, "an iPhone is at the doorbell");
        // Not from here: the iPhone waits for its answer.
        self.job(Job::Ready(phone));
        if set_up {
            // Found: nobody else needs to be able to.
            self.job(Job::Look);
        }
        (self.changed)();
        true
    }

    fn gone(&self, from: &str) {
        let mut now = self.now();
        let before = now.here.len();
        now.here.retain(|_, f| f != from);
        let changed = now.here.len() != before;
        drop(now);
        if changed {
            (self.changed)();
        }
    }

    fn may_pair(&self, code: &str) -> bool {
        // Without a number nobody can tell whose device it is.
        if code.is_empty() {
            return false;
        }
        let (answer, answered) = mpsc::channel();
        {
            let mut now = self.now();
            if now.setting_up.is_none() {
                return false;
            }
            // Another one that asked before gets no answer: it's a no.
            now.question = Some(Question { code: code.to_owned(), answer });
        }
        (self.changed)();
        (self.asks)();
        let same = answered.recv_timeout(ANSWER_WITHIN);
        if matches!(same, Err(RecvTimeoutError::Timeout)) {
            self.now().question = None;
            (self.changed)();
        }
        same.unwrap_or(false)
    }

    fn stopped_pairing(&self) {
        // Whoever waits for the answer hears a no.
        if self.now().question.take().is_some() {
            (self.changed)();
        }
    }
}

/// What the core asks for.
struct Hand(Arc<Doorbells>);

impl Doorbell for Hand {
    fn show(&self, phone: DeviceId) -> Result<(), NoBluetooth> {
        let (answer, answered) = mpsc::channel();
        self.0.job(Job::Show(phone, answer));
        answered.recv_timeout(STARTS_WITHIN).unwrap_or(Err(NoBluetooth::Missing))
    }

    /// The core may ask from anywhere, also from where nothing may wait: the
    /// system gets the ring on a thread of its own. While it still has the one
    /// before, there's something wrong with Bluetooth, and no other follows.
    fn ring(&self, phone: DeviceId, ring: [u8; LEN]) -> bool {
        let (bell, to) = {
            let mut now = self.0.now();
            let (Some(bell), Some(to)) = (now.bell.clone(), now.here.get(&phone).cloned()) else {
                return false;
            };
            if now.ringing.is_some() {
                return false;
            }
            now.ringing = Some(phone);
            (bell, to)
        };
        let doorbells = self.0.clone();
        let spawned = std::thread::Builder::new().name("doorbell-ring".into()).spawn(move || {
            let rang = bell.ring(&to, &ring);
            {
                let mut now = doorbells.now();
                // Bluetooth was started anew meanwhile: that ring was given up
                // then, and who is there now is another matter.
                if !now.bell.as_ref().is_some_and(|b| Arc::ptr_eq(b, &bell)) {
                    return;
                }
                now.ringing = None;
            }
            drop(bell);
            if !rang {
                // It isn't there after all.
                doorbells.gone(&to);
                doorbells.keys.missed(&phone);
            }
        });
        if spawned.is_err() {
            self.0.now().ringing = None;
        }
        spawned.is_ok()
    }

    fn forget(&self, phone: DeviceId) {
        {
            let mut now = self.0.now();
            now.here.remove(&phone);
            // Its setup is over too: nobody needs to find this PC any more.
            if now.setting_up.take_if(|(who, _)| *who == phone).is_some() {
                now.question = None;
            }
        }
        self.0.job(Job::Look);
        (self.0.changed)();
    }
}

// ---- In the app ----

static DOORBELLS: OnceLock<Arc<Doorbells>> = OnceLock::new();
/// The iPhones being woken for the user, by their button.
static WAKING: Mutex<Vec<DeviceId>> = Mutex::new(Vec::new());

fn waking() -> MutexGuard<'static, Vec<DeviceId>> {
    WAKING.lock().unwrap_or_else(|e| e.into_inner())
}

fn changed() {
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::IPHONE_BLUETOOTH);
    }
}

/// Starts looking after the doorbells. The node must run.
pub fn start(node: &Node) {
    #[cfg(target_os = "macos")]
    let serve = |desk| crate::platform::doorbell::serve(IDS, desk);
    #[cfg(not(target_os = "macos"))]
    let serve = |desk| radio::serve(IDS, desk);
    // The window may be closed to the tray.
    let asks = crate::bridge::app::request_activation;
    match Doorbells::new(Box::new(node.clone()), Box::new(changed), Box::new(asks), Box::new(serve)) {
        Ok(doorbells) => {
            let hand = Hand(doorbells.clone());
            if DOORBELLS.set(doorbells).is_ok() {
                node.set_doorbell(Arc::new(hand));
            }
        }
        Err(e) => tracing::warn!(error = %e, "can't look after the doorbell"),
    }
}

/// Looks at once whether Bluetooth still has the service: this PC woke up.
pub fn refresh() {
    if let Some(doorbells) = DOORBELLS.get() {
        doorbells.job(Job::Look);
    }
}

pub fn on_event(event: &NodeEvent) {
    if let NodeEvent::DoorbellChanged { .. } = event {
        refresh();
        changed();
    }
}

/// Whether `phone` can be woken right now: set up, and in Bluetooth's reach.
pub fn reaches(phone: &DeviceId) -> bool {
    DOORBELLS.get().is_some_and(|d| d.now().here.contains_key(phone))
}

/// The Bluetooth address of `phone`, if it's at the doorbell and the system
/// says: it proved there which paired iPhone it is.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn address(phone: &DeviceId) -> Option<String> {
    DOORBELLS.get()?.address(phone)
}

/// How the doorbell of `phone` stands, for its row.
pub fn view(phone: DeviceId) -> serde_json::Value {
    let set = core_host::node().is_some_and(|node| node.doorbell_is_set(&phone));
    let now = DOORBELLS.get().map(|d| d.now());
    let status = match now.as_deref() {
        Some(now) if now.here.contains_key(&phone) => "near",
        Some(now) => match now.cant {
            Some(CantServe::Off) => "bluetoothOff",
            Some(_) => "noBluetooth",
            None => "away",
        },
        None => "away",
    };
    serde_json::json!({ "set": set, "status": status, "waking": waking().contains(&phone) })
}

/// The number to compare, with the iPhone it's for; `null` for none.
pub fn question() -> serde_json::Value {
    let Some(doorbells) = DOORBELLS.get() else { return serde_json::Value::Null };
    let now = doorbells.now();
    match (&now.question, now.setting_up) {
        (Some(question), Some((phone, _))) => {
            serde_json::json!({ "device": phone.to_string(), "code": question.code })
        }
        _ => serde_json::Value::Null,
    }
}

/// Whether the iPhone shows the same number.
pub fn answer(same: bool) {
    if let Some(doorbells) = DOORBELLS.get() {
        doorbells.answer(same);
    }
}

/// Ends the doorbell with `phone` on both sides.
pub fn end(phone: DeviceId) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.end_doorbell(phone).await {
            tracing::warn!(error = %e, "can't end a doorbell");
        }
    });
}

/// Asks `phone` to open for an unlock, and waits until it did or time is up.
#[cfg(windows)]
pub async fn call_for_unlock(node: &Node, phone: DeviceId) {
    let mut events = node.events();
    let until = tokio::time::Instant::now() + WAKE_WITHIN;
    let wants = Wants { ring: false, unlock: true };
    if node.ring_doorbell(phone, wants, WAKE_WITHIN).await.is_err() {
        return;
    }
    // It may have come by with its app closed: its owner taps what it shows.
    while node.session_epoch(&phone).is_none() {
        match tokio::time::timeout_at(until, events.recv()).await {
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            _ => return,
        }
    }
}

/// Why `phone` wasn't woken, for the user.
pub fn describe(phone: DeviceId, error: &Error) -> String {
    let name = core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&phone)));
    let name = name.unwrap_or_else(|| tr!("Doorbell", "The iPhone"));
    match error {
        Error::Offline => tr!("Doorbell", "%1 isn't in Bluetooth range. Open NectarLink on it.", name),
        Error::Timeout => tr!("Doorbell", "%1 was called but didn't answer. Open NectarLink on it.", name),
        other => crate::bridge::app::describe_for(phone, other),
    }
}

/// Wakes `phone` because the user asked, and with `ring` lets it ring too.
/// `Unsupported` when it isn't set up.
pub async fn wake(node: &Node, phone: DeviceId, ring: bool) -> Result<(), Error> {
    if !node.doorbell_is_set(&phone) {
        return Err(Error::Unsupported);
    }
    waking().push(phone);
    changed();
    let woken = node.ring_doorbell(phone, Wants { ring, unlock: false }, WAKE_WITHIN).await;
    waking().retain(|p| *p != phone);
    changed();
    woken?;
    // It came by with its app closed and rings by itself, or it's all here.
    if ring && node.session_epoch(&phone).is_some() { node.ring(phone, true).await } else { Ok(()) }
}
