// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Linux: BlueZ over D-Bus.
//!
//! An iPhone connects by itself to a computer it is paired with that asks for
//! its notifications, so while it's away this PC advertises that it does (the
//! ANCS service as a solicited one). BlueZ 5.84 and later can also be told to
//! connect over Bluetooth Low Energy alone (`org.bluez.Bearer.LE1`). The older
//! `Device1.Connect` isn't used: for a phone it can connect the classic way
//! instead, and move the phone's sound to this PC.
//!
//! BlueZ keeps the battery service for itself and shows its level as
//! `org.bluez.Battery1`.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_iphone_bt::{
    Channel, Service,
    radio::{Adapter, Heard, Link, OpenError, Radio, Tell},
    session::{Fault, Op},
    uuid_text,
};
use zbus::{
    blocking::{Connection, MessageIterator, connection::Builder},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use crate::{PairError, Phone};

pub mod calls;
pub mod doorbell;
pub mod texts;

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const LOW_ENERGY: &str = "org.bluez.Bearer.LE1";
const BATTERY: &str = "org.bluez.Battery1";
const SERVICE: &str = "org.bluez.GattService1";
const CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";
const ADVERTISER: &str = "org.bluez.LEAdvertisingManager1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
const ADVERTISEMENT_PATH: &str = "/app/nectarlink/iphone";
const AGENT_PATH: &str = "/app/nectarlink/iphone_agent";

/// How long BlueZ may take for one answer: it gives up on a phone before that.
const ANSWER_WITHIN: Duration = Duration::from_secs(40);
/// How long the phone's user may take to answer a pairing question.
const PAIR_WITHIN: Duration = Duration::from_secs(90);
/// How long BlueZ may take to list the services of a phone that just connected.
const SERVICES_WITHIN: Duration = Duration::from_secs(5);

type Properties = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

/// How to get to the bus: the system's, or a test's own.
type Bus = Arc<dyn Fn() -> zbus::Result<Builder<'static>> + Send + Sync>;

/// This PC's Bluetooth.
pub struct SystemRadio {
    bus: Bus,
    /// For looking at the adapters.
    conn: Option<Connection>,
}

impl std::fmt::Debug for SystemRadio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SystemRadio")
    }
}

impl Default for SystemRadio {
    fn default() -> SystemRadio {
        SystemRadio::new()
    }
}

impl SystemRadio {
    pub fn new() -> SystemRadio {
        SystemRadio { bus: Arc::new(Builder::system), conn: None }
    }

    fn connect(&self) -> zbus::Result<Connection> {
        (self.bus)()?.method_timeout(ANSWER_WITHIN).build()
    }

    fn objects(&mut self) -> Option<Objects> {
        if self.conn.is_none() {
            self.conn = self.connect().ok();
        }
        let conn = self.conn.as_ref()?;
        let objects = objects(conn);
        if objects.is_none() && conn.is_closed() {
            self.conn = None;
        }
        objects
    }
}

/// Everything BlueZ has. Nothing where it doesn't run: a call would start it,
/// and it never comes up without an adapter.
fn objects(conn: &Connection) -> Option<Objects> {
    let runs = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(BLUEZ,),
        )
        .and_then(|r| r.body().deserialize::<bool>());
    if !runs.unwrap_or(false) {
        return None;
    }
    conn.call_method(Some(BLUEZ), "/", Some(OBJECTS), "GetManagedObjects", &())
        .and_then(|r| r.body().deserialize::<Objects>())
        .ok()
}

fn flag(props: &Properties, name: &str) -> Option<bool> {
    props.get(name).and_then(|v| bool::try_from(v).ok())
}

fn string(props: &Properties, name: &str) -> String {
    props.get(name).and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default().to_owned()
}

fn class(props: &Properties) -> u32 {
    props.get("Class").and_then(|v| u32::try_from(v).ok()).unwrap_or(0)
}

/// Whether BlueZ's object at `path` belongs to the device at `device`.
fn is_under(path: &str, device: &str) -> bool {
    path.strip_prefix(device).is_some_and(|rest| rest.starts_with('/'))
}

fn powered(objects: &Objects) -> impl Iterator<Item = &OwnedObjectPath> {
    objects
        .iter()
        .filter(|(_, i)| i.get(ADAPTER).and_then(|p| flag(p, "Powered")).unwrap_or(false))
        .map(|(path, _)| path)
}

impl Radio for SystemRadio {
    fn adapter(&mut self) -> Adapter {
        let Some(objects) = self.objects() else { return Adapter::Missing };
        if powered(&objects).next().is_some() {
            Adapter::On
        } else if objects.values().any(|i| i.contains_key(ADAPTER)) {
            Adapter::Off
        } else {
            Adapter::Missing
        }
    }

    fn open(&mut self, address: &str, tell: Tell) -> Result<Box<dyn Link>, OpenError> {
        let failed = |e: zbus::Error| OpenError::Failed(kind(&e));
        let objects = self.objects().ok_or_else(|| OpenError::Failed("BlueZ doesn't answer".into()))?;
        let device = objects
            .iter()
            .find(|(_, i)| {
                i.get(DEVICE).is_some_and(|d| {
                    string(d, "Address").eq_ignore_ascii_case(address) && flag(d, "Paired").unwrap_or(false)
                })
            })
            .map(|(path, _)| path.clone())
            .ok_or(OpenError::NotPaired)?;
        let conn = (self.bus)()
            .map(|b| b.method_timeout(ANSWER_WITHIN))
            .and_then(|b| b.serve_at(ADVERTISEMENT_PATH, Solicits))
            .and_then(|b| b.build())
            .map_err(failed)?;
        LinuxLink::new(conn, device, tell).map(|l| Box::new(l) as Box<dyn Link>).map_err(failed)
    }
}

/// "This PC asks for an iPhone's notifications."
struct Solicits;

#[zbus::interface(name = "org.bluez.LEAdvertisement1")]
impl Solicits {
    fn release(&self) {}

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        "peripheral".to_owned()
    }

    #[zbus(property, name = "SolicitUUIDs")]
    fn solicit_uuids(&self) -> Vec<String> {
        vec![uuid_text(Service::Notifications.uuid())]
    }
}

/// What the link's listening thread shares with it.
struct Shared {
    device: OwnedObjectPath,
    tell: Tell,
    connected: AtomicBool,
    /// Where each characteristic is.
    channels: Mutex<HashMap<Channel, OwnedObjectPath>>,
}

impl Shared {
    /// Whether the iPhone is connected over Bluetooth Low Energy.
    fn connected_in(&self, objects: &Objects) -> bool {
        let Some(interfaces) = objects.get(&self.device) else { return false };
        if let Some(le) = interfaces.get(LOW_ENERGY).and_then(|p| flag(p, "Connected")) {
            return le;
        }
        // An older BlueZ doesn't tell the two ways apart; only this one has services.
        let is = |name| interfaces.get(DEVICE).and_then(|p| flag(p, name)).unwrap_or(false);
        is("Connected")
            && objects
                .iter()
                .any(|(path, i)| i.contains_key(SERVICE) && is_under(path.as_str(), self.device.as_str()))
    }

    fn check(&self, conn: &Connection) {
        let on = objects(conn).is_some_and(|o| self.connected_in(&o));
        if self.connected.swap(on, Ordering::SeqCst) != on {
            (self.tell)(Heard::Connected(on));
        }
    }

    fn signal(&self, conn: &Connection, message: &zbus::Message) {
        let header = message.header();
        let (Some(path), Some(member)) = (header.path(), header.member()) else { return };
        let ours = path.as_str() == self.device.as_str();
        match member.as_str() {
            "PropertiesChanged" if ours || is_under(path.as_str(), self.device.as_str()) => {
                let Ok((interface, changed, _)) =
                    message.body().deserialize::<(String, Properties, Vec<String>)>()
                else {
                    return;
                };
                match interface.as_str() {
                    CHARACTERISTIC => {
                        let Some(value) = changed.get("Value").and_then(value_bytes) else { return };
                        let channel = self
                            .channels
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .iter()
                            .find(|(_, p)| p.as_str() == path.as_str())
                            .map(|(c, _)| *c);
                        if let Some(channel) = channel {
                            (self.tell)(Heard::Value(channel, value));
                        }
                    }
                    BATTERY => {
                        if let Some(level) = changed.get("Percentage").and_then(|v| u8::try_from(v).ok()) {
                            (self.tell)(Heard::Value(Channel::BatteryLevel, vec![level]));
                        }
                    }
                    DEVICE | LOW_ENERGY => {
                        self.check(conn);
                        if changed.get("ServicesResolved").is_some_and(|v| bool::try_from(v).unwrap_or(false))
                        {
                            (self.tell)(Heard::ServicesChanged);
                        }
                    }
                    _ => {}
                }
            }
            "InterfacesAdded" | "InterfacesRemoved" => {
                // Both name the object first; what it had doesn't matter here.
                let body = message.body();
                let Ok(object) = body.deserialize_unchecked::<ObjectPath<'_>>() else { return };
                if object.as_str() == self.device.as_str() {
                    self.check(conn);
                } else if is_under(object.as_str(), self.device.as_str())
                    && object.as_str().matches('/').count() == self.device.as_str().matches('/').count() + 1
                {
                    self.check(conn);
                    (self.tell)(Heard::ServicesChanged);
                }
            }
            _ => {}
        }
    }
}

fn value_bytes(value: &OwnedValue) -> Option<Vec<u8>> {
    Vec::<u8>::try_from(value.try_clone().ok()?).ok()
}

struct LinuxLink {
    conn: Connection,
    shared: Arc<Shared>,
    /// The adapter that has the advertisement.
    advertised: Option<OwnedObjectPath>,
    reaching: Arc<AtomicBool>,
    listening: std::collections::HashSet<Channel>,
}

impl LinuxLink {
    fn new(conn: Connection, device: OwnedObjectPath, tell: Tell) -> zbus::Result<LinuxLink> {
        let shared =
            Arc::new(Shared { device, tell, connected: AtomicBool::new(false), channels: Mutex::default() });
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(BLUEZ)?.build();
        let signals = MessageIterator::for_match_rule(rule, &conn, Some(1024))?;
        let (listener, on) = (shared.clone(), conn.clone());
        // Ends with the connection, which the link closes.
        std::thread::Builder::new()
            .name("iphone-bt-bluez".into())
            .spawn(move || {
                for message in signals {
                    let Ok(message) = message else { return };
                    listener.signal(&on, &message);
                }
            })
            .map_err(|e| zbus::Error::Failure(e.to_string()))?;
        shared.connected.store(objects(&conn).is_some_and(|o| shared.connected_in(&o)), Ordering::SeqCst);
        let link = LinuxLink {
            conn,
            shared,
            advertised: None,
            reaching: Arc::default(),
            listening: std::collections::HashSet::new(),
        };
        // It may connect by itself from now on, without being asked each time.
        let trusted = link.conn.call_method(
            Some(BLUEZ),
            &link.shared.device,
            Some(PROPERTIES),
            "Set",
            &(DEVICE, "Trusted", Value::from(true)),
        );
        if let Err(e) = trusted {
            tracing::debug!(error = %kind(&e), "BlueZ didn't mark the iPhone as trusted");
        }
        Ok(link)
    }

    fn advertise(&mut self, on: bool) {
        let path = ObjectPath::from_static_str_unchecked(ADVERTISEMENT_PATH);
        if let Some(adapter) = self.advertised.take_if(|_| !on) {
            let _ = self.conn.call_method(
                Some(BLUEZ),
                &adapter,
                Some(ADVERTISER),
                "UnregisterAdvertisement",
                &(path,),
            );
            return;
        }
        if !on || self.advertised.is_some() {
            return;
        }
        let Some(adapter) = self.shared.device.as_str().rsplit_once('/').map(|(a, _)| a.to_owned()) else {
            return;
        };
        let options: HashMap<&str, Value<'_>> = HashMap::new();
        let result = self.conn.call_method(
            Some(BLUEZ),
            adapter.as_str(),
            Some(ADVERTISER),
            "RegisterAdvertisement",
            &(path, options),
        );
        match result {
            Ok(_) => self.advertised = OwnedObjectPath::try_from(adapter).ok(),
            Err(e) => tracing::debug!(error = %kind(&e), "this PC can't advertise for the iPhone"),
        }
    }

    /// Where `channel` is.
    fn at(&self, channel: Channel) -> Result<OwnedObjectPath, Fault> {
        let channels = self.shared.channels.lock().unwrap_or_else(|e| e.into_inner());
        channels.get(&channel).cloned().ok_or(Fault::Failed)
    }

    /// `StartNotify` or `StopNotify`.
    fn notify(&self, channel: Channel, method: &str) -> Result<Vec<u8>, Fault> {
        self.conn
            .call_method(Some(BLUEZ), &self.at(channel)?, Some(CHARACTERISTIC), method, &())
            .map(|_| Vec::new())
            .map_err(fault)
    }

    fn battery(&self) -> Option<u8> {
        let objects = objects(&self.conn)?;
        u8::try_from(objects.get(&self.shared.device)?.get(BATTERY)?.get("Percentage")?).ok()
    }
}

impl Link for LinuxLink {
    fn is_connected(&self) -> bool {
        self.shared.connected.load(Ordering::SeqCst)
    }

    fn reach(&mut self) {
        self.shared.check(&self.conn);
        if self.is_connected() {
            return;
        }
        self.advertise(true);
        let can_ask = objects(&self.conn)
            .is_some_and(|o| o.get(&self.shared.device).is_some_and(|i| i.contains_key(LOW_ENERGY)));
        if !can_ask || self.reaching.swap(true, Ordering::SeqCst) {
            return;
        }
        // BlueZ answers once it connected or gave up, which takes a while.
        let (conn, device, reaching) = (self.conn.clone(), self.shared.device.clone(), self.reaching.clone());
        let spawned = std::thread::Builder::new().name("iphone-bt-reach".into()).spawn(move || {
            let _ = conn.call_method(Some(BLUEZ), &device, Some(LOW_ENERGY), "Connect", &());
            reaching.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() {
            self.reaching.store(false, Ordering::SeqCst);
        }
    }

    fn look(&mut self, _fresh: bool) -> Result<Vec<Channel>, Fault> {
        self.advertise(false);
        // The iPhone starts over only when it's told anew.
        for channel in std::mem::take(&mut self.listening) {
            let _ = self.notify(channel, "StopNotify");
        }
        let until = Instant::now() + SERVICES_WITHIN;
        let objects = loop {
            let objects = objects(&self.conn).ok_or(Fault::Gone)?;
            if !self.shared.connected_in(&objects) {
                return Err(Fault::Gone);
            }
            let resolved = objects
                .get(&self.shared.device)
                .and_then(|i| i.get(DEVICE))
                .and_then(|p| flag(p, "ServicesResolved"));
            if resolved.unwrap_or(false) || Instant::now() >= until {
                break objects;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let mut channels = HashMap::new();
        for (path, interfaces) in &objects {
            let Some(props) = interfaces.get(CHARACTERISTIC) else { continue };
            if !is_under(path.as_str(), self.shared.device.as_str()) {
                continue;
            }
            let uuid = string(props, "UUID").to_lowercase();
            if let Some(channel) = Channel::ALL.into_iter().find(|c| uuid_text(c.uuid()) == uuid) {
                channels.insert(channel, path.clone());
            }
        }
        // BlueZ reads the level itself: it's told of and read as that.
        channels.remove(&Channel::BatteryLevel);
        let mut found: Vec<Channel> = channels.keys().copied().collect();
        if objects.get(&self.shared.device).is_some_and(|i| i.contains_key(BATTERY)) {
            found.push(Channel::BatteryLevel);
        }
        found.sort();
        *self.shared.channels.lock().unwrap_or_else(|e| e.into_inner()) = channels;
        Ok(found)
    }

    fn run(&mut self, op: &Op) -> Result<Vec<u8>, Fault> {
        if !self.is_connected() {
            return Err(Fault::Gone);
        }
        match op {
            Op::Subscribe(Channel::BatteryLevel) | Op::Unsubscribe(Channel::BatteryLevel) => Ok(Vec::new()),
            Op::Read(Channel::BatteryLevel) => self.battery().map(|l| vec![l]).ok_or(Fault::Failed),
            Op::Subscribe(channel) => {
                self.listening.insert(*channel);
                self.notify(*channel, "StartNotify")
            }
            Op::Unsubscribe(channel) => {
                self.listening.remove(channel);
                self.notify(*channel, "StopNotify")
            }
            Op::Write(channel, value) => {
                let options = HashMap::from([("type", Value::from("request"))]);
                self.conn
                    .call_method(
                        Some(BLUEZ),
                        &self.at(*channel)?,
                        Some(CHARACTERISTIC),
                        "WriteValue",
                        &(value.as_slice(), options),
                    )
                    .map(|_| Vec::new())
                    .map_err(fault)
            }
            Op::Read(channel) => {
                let options: HashMap<&str, Value<'_>> = HashMap::new();
                self.conn
                    .call_method(
                        Some(BLUEZ),
                        &self.at(*channel)?,
                        Some(CHARACTERISTIC),
                        "ReadValue",
                        &(options,),
                    )
                    .map_err(fault)?
                    .body()
                    .deserialize::<Vec<u8>>()
                    .map_err(|_| Fault::Failed)
            }
        }
    }
}

impl Drop for LinuxLink {
    fn drop(&mut self) {
        self.advertise(false);
        // BlueZ lets go of what this connection listened to, and the thread ends.
        let _ = self.conn.clone().close();
    }
}

/// An error by its name alone: its words can have a phone's address in them.
fn kind(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, ..) => name.to_string(),
        other => other.to_string(),
    }
}

/// BlueZ's error as what the iPhone said.
fn fault(error: zbus::Error) -> Fault {
    let zbus::Error::MethodError(name, words, _) = &error else {
        tracing::debug!(error = %kind(&error), "a call to BlueZ failed");
        return Fault::Failed;
    };
    match name.as_str().strip_prefix("org.bluez.Error.") {
        Some("NotPermitted" | "NotAuthorized" | "NotPaired") => Fault::NotAllowed,
        Some("NotConnected") => Fault::Gone,
        Some("Failed") => {
            // "Operation failed with ATT error: 0xa2"
            let code = words.as_deref().and_then(|w| w.rsplit_once("0x"));
            match code.and_then(|(_, hex)| u8::from_str_radix(hex.trim(), 16).ok()) {
                Some(code) => Fault::from_att(code),
                None if words.as_deref() == Some("Not connected") => Fault::Gone,
                None => Fault::Failed,
            }
        }
        // The object went with the connection.
        _ if name.as_str() == "org.freedesktop.DBus.Error.UnknownObject" => Fault::Gone,
        _ => Fault::Failed,
    }
}

// ---- Pairing ----

/// The phones in `objects`, with whether each is paired.
fn phones(objects: &Objects) -> impl Iterator<Item = (&OwnedObjectPath, Phone)> {
    objects.iter().filter_map(|(path, interfaces)| {
        let device = interfaces.get(DEVICE)?;
        if !crate::is_phone_class(class(device)) && string(device, "Icon") != "phone" {
            return None;
        }
        let name = string(device, "Alias");
        Some((path, Phone { address: string(device, "Address"), name, paired: flag(device, "Paired")? }))
    })
}

/// The phones this PC is paired with over Bluetooth.
pub fn paired_phones() -> Vec<Phone> {
    let Some(objects) = SystemRadio::new().objects() else { return Vec::new() };
    phones(&objects).map(|(_, p)| p).filter(|p| p.paired).collect()
}

/// A search for phones near this PC. Ends when dropped.
#[derive(Debug)]
pub struct Search(Arc<AtomicBool>);

impl Drop for Search {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Looks for phones that can be paired; `found` is told of each once. A phone
/// only shows while its Bluetooth page is open.
pub fn search(found: impl Fn(Phone) + Send + Sync + 'static) -> Result<Search, String> {
    search_on(&SystemRadio::new(), found)
}

fn search_on(radio: &SystemRadio, found: impl Fn(Phone) + Send + Sync + 'static) -> Result<Search, String> {
    let conn = radio.connect().map_err(|e| e.to_string())?;
    let going = Arc::new(AtomicBool::new(true));
    let on = going.clone();
    std::thread::Builder::new()
        .name("iphone-bt-search".into())
        .spawn(move || {
            let mut told = std::collections::HashSet::new();
            let mut adapters: Vec<OwnedObjectPath> = Vec::new();
            while on.load(Ordering::SeqCst) {
                let objects = objects(&conn).unwrap_or_default();
                for adapter in powered(&objects) {
                    // One turned on meanwhile starts looking too. BlueZ stops
                    // when this connection does.
                    if !adapters.contains(adapter)
                        && conn
                            .call_method(Some(BLUEZ), adapter, Some(ADAPTER), "StartDiscovery", &())
                            .is_ok()
                    {
                        adapters.push(adapter.clone());
                    }
                }
                for (_, phone) in phones(&objects).filter(|(_, p)| !p.paired) {
                    if told.insert(phone.address.clone()) {
                        found(phone);
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            for adapter in adapters {
                let _ = conn.call_method(Some(BLUEZ), &adapter, Some(ADAPTER), "StopDiscovery", &());
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Search(going))
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    // The rest is what the tests' BlueZ answers with.
    #[cfg(test)]
    AuthenticationRejected(String),
    #[cfg(test)]
    NotPermitted(String),
    #[cfg(test)]
    NotConnected(String),
    #[cfg(test)]
    Failed(String),
}

/// Answers BlueZ's questions while this PC pairs.
struct Agent(Arc<dyn Fn(&str) -> bool + Send + Sync>);

impl Agent {
    async fn ask(&self, code: String) -> Result<(), AgentError> {
        let same = self.0.clone();
        // The user takes their time: not on the bus's own threads.
        let yes = tokio::task::spawn_blocking(move || same(&code)).await.unwrap_or(false);
        if yes { Ok(()) } else { Err(AgentError::Rejected("the numbers aren't the same".into())) }
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    fn release(&self) {}

    fn cancel(&self) {}

    async fn request_confirmation(&self, _device: OwnedObjectPath, passkey: u32) -> Result<(), AgentError> {
        self.ask(format!("{passkey:06}")).await
    }

    async fn request_authorization(&self, _device: OwnedObjectPath) -> Result<(), AgentError> {
        self.ask(String::new()).await
    }

    fn authorize_service(&self, _device: OwnedObjectPath, _uuid: String) {}
}

/// Pairs with the phone at `address`. Both show a number: `same` is asked, on
/// another thread, whether it's the same on both, and may take its time.
/// Blocks until the phone's user answered too.
pub fn pair(address: &str, same: impl Fn(&str) -> bool + Send + Sync + 'static) -> Result<(), PairError> {
    pair_on(&SystemRadio::new(), address, same)
}

fn pair_on(
    radio: &SystemRadio,
    address: &str,
    same: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Result<(), PairError> {
    let failed = |e: zbus::Error| PairError::Failed(kind(&e));
    let conn = (radio.bus)()
        .map(|b| b.method_timeout(PAIR_WITHIN))
        .and_then(|b| b.serve_at(AGENT_PATH, Agent(Arc::new(same))))
        .and_then(|b| b.build())
        .map_err(failed)?;
    let objects = objects(&conn).ok_or_else(|| PairError::Failed("BlueZ doesn't answer".into()))?;
    let (device, phone) =
        phones(&objects).find(|(_, p)| p.address.eq_ignore_ascii_case(address)).ok_or(PairError::NotFound)?;
    if phone.paired {
        return Ok(());
    }
    let agent = ObjectPath::from_static_str_unchecked(AGENT_PATH);
    // Used for what this connection pairs only: the desktop's own agent stays.
    conn.call_method(
        Some(BLUEZ),
        "/org/bluez",
        Some("org.bluez.AgentManager1"),
        "RegisterAgent",
        &(agent, "DisplayYesNo"),
    )
    .map_err(failed)?;
    let result = conn.call_method(Some(BLUEZ), device, Some(DEVICE), "Pair", &());
    match result {
        Ok(_) => Ok(()),
        Err(zbus::Error::MethodError(name, ..)) => match name.as_str().strip_prefix("org.bluez.Error.") {
            Some("AlreadyExists") => Ok(()),
            Some("AuthenticationCanceled" | "AuthenticationRejected" | "AuthenticationFailed") => {
                Err(PairError::Declined)
            }
            Some("AuthenticationTimeout") => Err(PairError::TimedOut),
            Some("ConnectionAttemptFailed" | "DoesNotExist") => Err(PairError::NotFound),
            _ => Err(PairError::Failed(name.to_string())),
        },
        Err(e) => Err(failed(e)),
    }
}

#[cfg(test)]
mod tests;
