// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The doorbell's service on Linux: a GATT application and an advertisement
//! BlueZ is given over D-Bus.
//!
//! BlueZ notifies everyone who listens, not one of them, so the other iPhones
//! this PC is bonded with get a ring too. It isn't made with their key, and
//! their app lets it go.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use zbus::{
    blocking::{Connection, MessageIterator},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use super::{
    ADAPTER, ADVERTISER, ANSWER_WITHIN, BLUEZ, Bus, CHARACTERISTIC, DEVICE, LOW_ENERGY, Objects, PROPERTIES,
    Properties, SystemRadio, flag, kind, objects, powered,
};
use crate::doorbell::{Bell, CantServe, Desk, Ids, SERVICE_DATA};

const GATT: &str = "org.bluez.GattManager1";
const AGENTS: &str = "org.bluez.AgentManager1";
const APP_PATH: &str = "/app/nectarlink/doorbell";
const SERVICE_PATH: &str = "/app/nectarlink/doorbell/service0";
const RING_PATH: &str = "/app/nectarlink/doorbell/service0/ring";
const HELLO_PATH: &str = "/app/nectarlink/doorbell/service0/hello";
const AD_PATH: &str = "/app/nectarlink/doorbell_ad";
const AGENT_PATH: &str = "/app/nectarlink/doorbell_agent";

/// Starts the service. Blocks a moment.
pub fn serve(ids: Ids, desk: Arc<dyn Desk>) -> Result<Box<dyn Bell>, CantServe> {
    serve_on(&SystemRadio::new().bus, ids, desk).map(|bell| Box::new(bell) as Box<dyn Bell>)
}

pub(super) fn serve_on(bus: &Bus, ids: Ids, desk: Arc<dyn Desk>) -> Result<LinuxBell, CantServe> {
    let failed = |e: zbus::Error| CantServe::Failed(kind(&e));
    let shown = Arc::new(Shown { on: AtomicBool::new(false), data: AtomicBool::new(true), ids });
    // Two tries: a BlueZ before 5.64 doesn't know a notification that needs an
    // encrypted link.
    let mut last = CantServe::Missing;
    let before = Before::default();
    for ring_flag in ["encrypt-notify", "notify"] {
        let conn = bus()
            .map(|b| b.method_timeout(ANSWER_WITHIN))
            .and_then(|b| b.serve_at(APP_PATH, zbus::fdo::ObjectManager))
            .and_then(|b| b.serve_at(SERVICE_PATH, GattService(ids.service)))
            .and_then(|b| b.serve_at(RING_PATH, Ring { id: ids.ring, flag: ring_flag }))
            .and_then(|b| b.serve_at(HELLO_PATH, Hello { id: ids.hello, desk: desk.clone() }))
            .and_then(|b| b.serve_at(AD_PATH, Advertisement(shown.clone())))
            .and_then(|b| b.serve_at(AGENT_PATH, PairAgent { desk: desk.clone(), before: before.clone() }))
            .and_then(|b| b.build())
            .map_err(failed)?;
        let all = objects(&conn).ok_or(CantServe::Missing)?;
        let adapters = able(&all)?;
        match LinuxBell::new(conn, adapters, shown.clone(), desk.clone(), before.clone()) {
            Ok(bell) => return Ok(bell),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The adapters that are on and can have the service.
fn able(objects: &Objects) -> Result<Vec<OwnedObjectPath>, CantServe> {
    let can = |path: &OwnedObjectPath| {
        objects.get(path).is_some_and(|i| i.contains_key(GATT) && i.contains_key(ADVERTISER))
    };
    let on: Vec<OwnedObjectPath> = powered(objects).filter(|p| can(p)).cloned().collect();
    if !on.is_empty() {
        return Ok(on);
    }
    let off = objects.iter().any(|(_, i)| i.get(ADAPTER).and_then(|p| flag(p, "Powered")) == Some(false));
    Err(if off { CantServe::Off } else { CantServe::Missing })
}

// ---- What BlueZ is given ----

struct GattService(&'static str);

#[zbus::interface(name = "org.bluez.GattService1")]
impl GattService {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.0.to_owned()
    }

    #[zbus(property)]
    fn primary(&self) -> bool {
        true
    }
}

struct Ring {
    id: &'static str,
    flag: &'static str,
}

fn path(text: &'static str) -> OwnedObjectPath {
    ObjectPath::from_static_str_unchecked(text).into()
}

#[zbus::interface(name = "org.bluez.GattCharacteristic1")]
impl Ring {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.id.to_owned()
    }

    #[zbus(property)]
    fn service(&self) -> OwnedObjectPath {
        path(SERVICE_PATH)
    }

    #[zbus(property)]
    fn flags(&self) -> Vec<String> {
        vec![self.flag.to_owned()]
    }

    /// BlueZ doesn't say who listens; the hello after it does.
    fn start_notify(&self) {}

    fn stop_notify(&self) {}
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum HelloError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    InvalidOffset(String),
}

struct Hello {
    id: &'static str,
    desk: Arc<dyn Desk>,
}

#[zbus::interface(name = "org.bluez.GattCharacteristic1")]
impl Hello {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.id.to_owned()
    }

    #[zbus(property)]
    fn service(&self) -> OwnedObjectPath {
        path(SERVICE_PATH)
    }

    #[zbus(property)]
    fn flags(&self) -> Vec<String> {
        vec!["encrypt-write".to_owned()]
    }

    async fn write_value(
        &self,
        value: Vec<u8>,
        options: HashMap<String, OwnedValue>,
    ) -> Result<(), HelloError> {
        if options.get("offset").and_then(|v| u16::try_from(v).ok()).unwrap_or(0) != 0 {
            return Err(HelloError::InvalidOffset("in one piece".into()));
        }
        let device = options.get("device").and_then(|v| <&ObjectPath<'_>>::try_from(v).ok());
        let from = device.map(|d| d.as_str().to_owned()).ok_or(HelloError::Failed("no device".into()))?;
        let desk = self.desk.clone();
        // It reads the disk: not on the bus's own threads.
        let known = tokio::task::spawn_blocking(move || desk.hello(&from, &value)).await.unwrap_or(false);
        // As the attribute protocol's first error of an app's own, where BlueZ takes it.
        if known { Ok(()) } else { Err(HelloError::Failed("0x80".into())) }
    }
}

struct Shown {
    /// Someone sets it up: anyone may find this PC, by the service's ID. At any
    /// other time the ID isn't in the air, as it would tell a stranger that
    /// this is a PC with NectarLink. An iPhone that is bonded with it connects
    /// by its address.
    on: AtomicBool,
    /// There's room for the service's data.
    data: AtomicBool,
    ids: Ids,
}

struct Advertisement(Arc<Shown>);

#[zbus::interface(name = "org.bluez.LEAdvertisement1")]
impl Advertisement {
    fn release(&self) {}

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        "peripheral".to_owned()
    }

    #[zbus(property, name = "ServiceUUIDs")]
    fn service_uuids(&self) -> Vec<String> {
        let on = self.0.on.load(Ordering::SeqCst);
        on.then(|| self.0.ids.service.to_owned()).into_iter().collect()
    }

    #[zbus(property)]
    fn service_data(&self) -> HashMap<String, Value<'static>> {
        let data = self.0.data.load(Ordering::SeqCst) && self.0.on.load(Ordering::SeqCst);
        let entry = (self.0.ids.service.to_owned(), Value::from(SERVICE_DATA.to_vec()));
        data.then_some(entry).into_iter().collect()
    }

    #[zbus(property)]
    fn discoverable(&self) -> bool {
        self.0.on.load(Ordering::SeqCst)
    }
}

/// Answers for the desktop while this PC can be found: not every desktop has
/// something that asks when nobody has its Bluetooth page open.
struct PairAgent {
    desk: Arc<dyn Desk>,
    /// Who was paired with this PC before it could be found.
    before: Before,
}

/// Paths of BlueZ's devices.
type Before = Arc<Mutex<HashSet<String>>>;

impl PairAgent {
    async fn ask(&self, code: String) -> Result<(), super::AgentError> {
        let desk = self.desk.clone();
        let yes = tokio::task::spawn_blocking(move || desk.may_pair(&code)).await.unwrap_or(false);
        if yes { Ok(()) } else { Err(super::AgentError::Rejected("not this one".into())) }
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl PairAgent {
    fn release(&self) {}

    /// BlueZ doesn't wait for the answer any more.
    fn cancel(&self) {
        self.desk.stopped_pairing();
    }

    async fn request_confirmation(
        &self,
        _device: OwnedObjectPath,
        passkey: u32,
    ) -> Result<(), super::AgentError> {
        self.ask(format!("{passkey:06}")).await
    }

    /// A device that shows no number. It could be anyone's, and the user, who
    /// waits for a question about their iPhone, would say yes. An iPhone shows
    /// one.
    fn request_authorization(&self, device: OwnedObjectPath) -> Result<(), super::AgentError> {
        let _ = device;
        tracing::info!("refused to pair with a device that shows no number");
        Err(super::AgentError::Rejected("it shows no number".into()))
    }

    /// A headset or another device from before goes on as always. Whoever
    /// pairs now is here for the doorbell alone.
    fn authorize_service(&self, device: OwnedObjectPath, _uuid: String) -> Result<(), super::AgentError> {
        if self.before.lock().unwrap_or_else(|e| e.into_inner()).contains(device.as_str()) {
            return Ok(());
        }
        Err(super::AgentError::Rejected("only the doorbell".into()))
    }
}

// ---- The service ----

pub(super) struct LinuxBell {
    conn: Connection,
    adapters: Vec<OwnedObjectPath>,
    shown: Arc<Shown>,
    /// BlueZ's name on the bus: another one is another BlueZ, which knows
    /// nothing of this service.
    bluez: Option<String>,
    dead: Arc<AtomicBool>,
    /// The adapters that didn't let anyone pair before this did.
    opened: Mutex<Vec<OwnedObjectPath>>,
    before: Before,
}

pub(super) fn owner(conn: &Connection) -> Option<String> {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "GetNameOwner",
        &(BLUEZ,),
    )
    .and_then(|r| r.body().deserialize::<String>())
    .ok()
}

impl LinuxBell {
    fn new(
        conn: Connection,
        adapters: Vec<OwnedObjectPath>,
        shown: Arc<Shown>,
        desk: Arc<dyn Desk>,
        before: Before,
    ) -> Result<LinuxBell, CantServe> {
        let failed = |e: zbus::Error| CantServe::Failed(kind(&e));
        let dead = Arc::new(AtomicBool::new(false));
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(BLUEZ);
        let signals = rule.and_then(|r| MessageIterator::for_match_rule(r.build(), &conn, Some(1024)));
        let signals = signals.map_err(failed)?;
        let ended = dead.clone();
        // Ends with the connection, which the bell closes.
        std::thread::Builder::new()
            .name("doorbell-bluez".into())
            .spawn(move || {
                for message in signals {
                    let Ok(message) = message else { return };
                    signal(&message, &*desk, &ended);
                }
            })
            .map_err(|e| CantServe::Failed(e.to_string()))?;
        let mut bell =
            LinuxBell { bluez: owner(&conn), conn, adapters, shown, dead, opened: Mutex::default(), before };
        let options: HashMap<&str, Value<'_>> = HashMap::new();
        let mut last = None;
        // On every adapter that can: which one the iPhone knows, nobody says.
        bell.adapters.retain(|adapter| {
            let app = (path(APP_PATH), &options);
            let added = bell.conn.call_method(Some(BLUEZ), adapter, Some(GATT), "RegisterApplication", &app);
            added.map_err(|e| last = Some(kind(&e))).is_ok()
        });
        if bell.adapters.is_empty() {
            return Err(CantServe::Failed(last.unwrap_or_default()));
        }
        bell.advertise().map_err(CantServe::Failed)?;
        Ok(bell)
    }

    fn stop_advertising(&self) {
        for adapter in &self.adapters {
            let ad = (path(AD_PATH),);
            let _ =
                self.conn.call_method(Some(BLUEZ), adapter, Some(ADVERTISER), "UnregisterAdvertisement", &ad);
        }
    }

    /// Advertises as [`Shown`] says, on one adapter at least.
    fn advertise(&self) -> Result<(), String> {
        let options: HashMap<&str, Value<'_>> = HashMap::new();
        let ad = (path(AD_PATH), &options);
        let start = |adapter| {
            self.conn.call_method(Some(BLUEZ), adapter, Some(ADVERTISER), "RegisterAdvertisement", &ad)
        };
        let mut last = None;
        let mut works = false;
        for adapter in &self.adapters {
            self.shown.data.store(true, Ordering::SeqCst);
            let started = start(adapter).or_else(|_| {
                // The data doesn't fit into an older adapter's advertisement.
                self.shown.data.store(false, Ordering::SeqCst);
                start(adapter)
            });
            match started {
                Ok(_) => works = true,
                Err(e) => last = Some(kind(&e)),
            }
        }
        if works { Ok(()) } else { Err(last.unwrap_or_default()) }
    }

    /// Who is paired already, before anyone new can be.
    fn note_paired(&self) {
        let all = objects(&self.conn).unwrap_or_default();
        let is_paired =
            |i: &HashMap<String, Properties>| i.get(DEVICE).and_then(|d| flag(d, "Paired")) == Some(true);
        let paired = all.iter().filter(|(_, i)| is_paired(i)).map(|(path, _)| path.to_string()).collect();
        *self.before.lock().unwrap_or_else(|e| e.into_inner()) = paired;
    }

    fn agent(&self, on: bool) {
        let agent = path(AGENT_PATH);
        let done = |method: &str, answer: zbus::Result<zbus::Message>| {
            if let Err(e) = answer {
                tracing::debug!(error = %kind(&e), method, "BlueZ keeps the desktop's pairing agent");
            }
        };
        let to = (Some(BLUEZ), "/org/bluez", Some(AGENTS));
        if on {
            let how = (&agent, "DisplayYesNo");
            done("RegisterAgent", self.conn.call_method(to.0, to.1, to.2, "RegisterAgent", &how));
            let ours = self.conn.call_method(to.0, to.1, to.2, "RequestDefaultAgent", &(&agent,));
            done("RequestDefaultAgent", ours);
        } else {
            // The one before is asked again from here on.
            done("UnregisterAgent", self.conn.call_method(to.0, to.1, to.2, "UnregisterAgent", &(&agent,)));
        }
    }

    fn set_pairable(&self, adapter: &OwnedObjectPath, on: bool) {
        let what = (ADAPTER, "Pairable", Value::from(on));
        if let Err(e) = self.conn.call_method(Some(BLUEZ), adapter, Some(PROPERTIES), "Set", &what) {
            tracing::debug!(error = %kind(&e), on, "can't change whether devices can pair");
        }
    }

    /// Lets devices pair while this PC can be found, and puts it back after.
    fn pairable(&self, on: bool) {
        let mut opened = self.opened.lock().unwrap_or_else(|e| e.into_inner());
        if !on {
            opened.drain(..).for_each(|adapter| self.set_pairable(&adapter, false));
            return;
        }
        let all = objects(&self.conn).unwrap_or_default();
        for adapter in &self.adapters {
            let is = all.get(adapter).and_then(|i| i.get(ADAPTER)).and_then(|p| flag(p, "Pairable"));
            if is == Some(false) && !opened.contains(adapter) {
                self.set_pairable(adapter, true);
                opened.push(adapter.clone());
            }
        }
    }
}

/// Something BlueZ says: a device went away, or an adapter was turned off.
fn signal(message: &zbus::Message, desk: &dyn Desk, dead: &AtomicBool) {
    let header = message.header();
    let (Some(path), Some(member)) = (header.path(), header.member()) else { return };
    let body = message.body();
    match member.as_str() {
        "PropertiesChanged" => {
            let Ok((interface, changed, _)) = body.deserialize::<(String, Properties, Vec<String>)>() else {
                return;
            };
            match interface.as_str() {
                DEVICE | LOW_ENERGY if flag(&changed, "Connected") == Some(false) => {
                    desk.gone(path.as_str());
                }
                ADAPTER if flag(&changed, "Powered") == Some(false) => dead.store(true, Ordering::SeqCst),
                _ => {}
            }
        }
        "InterfacesRemoved" => {
            if let Ok(object) = body.deserialize_unchecked::<ObjectPath<'_>>() {
                desk.gone(object.as_str());
            }
        }
        _ => {}
    }
}

impl Bell for LinuxBell {
    fn show(&self, on: bool) {
        if self.shown.on.swap(on, Ordering::SeqCst) == on {
            return;
        }
        if on {
            self.note_paired();
        }
        self.pairable(on);
        self.agent(on);
        // BlueZ reads an advertisement once, when it's given.
        self.stop_advertising();
        if let Err(e) = self.advertise() {
            tracing::warn!(error = %e, on, "can't change whether iPhones find this PC");
            self.dead.store(true, Ordering::SeqCst);
        }
    }

    fn ring(&self, _to: &str, ring: &[u8]) -> bool {
        let changed = HashMap::from([("Value", Value::from(ring.to_vec()))]);
        let gone: [&str; 0] = [];
        let body = (CHARACTERISTIC, changed, gone.as_slice());
        self.conn.emit_signal(None::<&str>, RING_PATH, PROPERTIES, "PropertiesChanged", &body).is_ok()
    }

    fn works(&self) -> bool {
        !self.dead.load(Ordering::SeqCst) && self.bluez.is_some() && owner(&self.conn) == self.bluez
    }
}

impl Drop for LinuxBell {
    fn drop(&mut self) {
        if self.shown.on.load(Ordering::SeqCst) {
            self.pairable(false);
        }
        // BlueZ takes everything back when this connection ends.
        let _ = self.conn.clone().close();
    }
}

#[cfg(test)]
mod tests;
