// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The service as BlueZ sees it: a pretend BlueZ on a private bus takes it,
//! writes a hello to it as an iPhone's, and hears its rings.

use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use zbus::blocking::connection::Builder;

use super::*;
use crate::linux::tests::TestBus;

const ADAPTER_PATH: &str = "/org/bluez/hci0";
const DEVICE_PATH: &str = "/org/bluez/hci0/dev_A4_83_E7_12_34_56";
const HEADSET_PATH: &str = "/org/bluez/hci0/dev_11_22_33_44_55_66";
const WITHIN: Duration = Duration::from_secs(10);
const IDS: Ids = Ids {
    service: "897a1ec5-cd77-489f-bd2e-103751a0e779",
    ring: "8785472e-418d-4a40-9b58-fb6b884b0af1",
    hello: "345adffc-753d-4349-9086-27e32313c8e3",
};

/// What this BlueZ is like, and what it was given.
#[derive(Default)]
struct Given {
    /// As before 5.64: it doesn't take what it doesn't know.
    old: bool,
    /// The adapter has room for the UUID alone.
    small: bool,
    unpowered: bool,
    pairable: bool,
    /// Who gave the service, once someone did.
    app: Option<String>,
    flags: Vec<String>,
    /// The advertisement: discoverable, and the service's data.
    ad: Option<(bool, bool)>,
    /// The service's ID is in it.
    names_itself: bool,
    agent: Option<String>,
    asks_ours: bool,
}

type Core = Arc<Mutex<Given>>;

fn given(core: &Core) -> std::sync::MutexGuard<'_, Given> {
    core.lock().unwrap_or_else(|e| e.into_inner())
}

struct Adapter(Core);

#[zbus::interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        !given(&self.0).unpowered
    }

    #[zbus(property)]
    fn pairable(&self) -> bool {
        given(&self.0).pairable
    }

    #[zbus(property)]
    fn set_pairable(&mut self, on: bool) {
        given(&self.0).pairable = on;
    }
}

struct Gatt(Core);

fn uuid(props: &Properties) -> String {
    super::super::string(props, "UUID")
}

#[zbus::interface(name = "org.bluez.GattManager1")]
impl Gatt {
    /// Asks for everything there is, like BlueZ does.
    async fn register_application(
        &self,
        app: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> Result<(), HelloError> {
        let from = header.sender().unwrap().to_string();
        let objects = conn
            .call_method(Some(from.as_str()), &app, Some(super::super::OBJECTS), "GetManagedObjects", &())
            .await?
            .body()
            .deserialize::<Objects>()?;
        let service = objects.iter().find_map(|(p, i)| Some((p, i.get(super::super::SERVICE)?)));
        let (service, props) = service.expect("a service");
        assert!(uuid(props) == IDS.service && flag(props, "Primary") == Some(true));
        let mut flags = Vec::new();
        for props in objects.values().filter_map(|i| i.get(CHARACTERISTIC)) {
            let of = <&ObjectPath<'_>>::try_from(&props["Service"]).unwrap();
            assert_eq!(of.as_str(), service.as_str());
            let has = Vec::<String>::try_from(props["Flags"].try_clone().unwrap()).unwrap();
            flags.push(format!("{} {}", uuid(props), has.join(" ")));
        }
        flags.sort();
        let mut given = given(&self.0);
        if given.old && flags.iter().any(|f| f.contains("encrypt-notify")) {
            return Err(HelloError::Failed("Failed to parse the flags".into()));
        }
        (given.app, given.flags) = (Some(from), flags);
        Ok(())
    }
}

struct Advertiser(Core);

#[zbus::interface(name = "org.bluez.LEAdvertisingManager1")]
impl Advertiser {
    async fn register_advertisement(
        &self,
        ad: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> Result<(), HelloError> {
        let from = header.sender().unwrap().to_string();
        let props = conn
            .call_method(
                Some(from.as_str()),
                &ad,
                Some(PROPERTIES),
                "GetAll",
                &("org.bluez.LEAdvertisement1",),
            )
            .await?
            .body()
            .deserialize::<Properties>()?;
        assert_eq!(super::super::string(&props, "Type"), "peripheral");
        let ids = Vec::<String>::try_from(props["ServiceUUIDs"].try_clone().unwrap()).unwrap();
        assert!(ids.is_empty() || ids == [IDS.service]);
        let data =
            HashMap::<String, OwnedValue>::try_from(props["ServiceData"].try_clone().unwrap()).unwrap();
        if let Some(value) = data.get(IDS.service) {
            assert_eq!(super::super::value_bytes(value).as_deref(), Some(&SERVICE_DATA[..]));
        }
        let mut given = given(&self.0);
        assert!(given.ad.is_none(), "one at a time");
        if given.small && !data.is_empty() {
            return Err(HelloError::Failed("Advertising data too long".into()));
        }
        given.ad = Some((flag(&props, "Discoverable").unwrap(), !data.is_empty()));
        given.names_itself = !ids.is_empty();
        Ok(())
    }

    fn unregister_advertisement(&self, _ad: OwnedObjectPath) {
        given(&self.0).ad = None;
    }
}

struct Agents(Core);

#[zbus::interface(name = "org.bluez.AgentManager1")]
impl Agents {
    fn register_agent(&self, agent: OwnedObjectPath, capability: String) {
        assert_eq!(capability, "DisplayYesNo");
        given(&self.0).agent = Some(agent.to_string());
    }

    fn request_default_agent(&self, agent: OwnedObjectPath) {
        let mut given = given(&self.0);
        assert_eq!(given.agent, Some(agent.to_string()));
        given.asks_ours = true;
    }

    fn unregister_agent(&self, _agent: OwnedObjectPath) {
        let mut given = given(&self.0);
        (given.agent, given.asks_ours) = (None, false);
    }
}

/// Paired with this PC long ago.
struct Headset;

#[zbus::interface(name = "org.bluez.Device1")]
impl Headset {
    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }
}

fn bluez(bus: &TestBus, given: Given) -> (Connection, Core) {
    let core: Core = Arc::new(Mutex::new(given));
    let conn = Builder::address(bus.address.as_str())
        .and_then(|b| b.serve_at("/", zbus::fdo::ObjectManager))
        .and_then(|b| b.serve_at("/org/bluez", Agents(core.clone())))
        .and_then(|b| b.serve_at(ADAPTER_PATH, Adapter(core.clone())))
        .and_then(|b| b.serve_at(ADAPTER_PATH, Gatt(core.clone())))
        .and_then(|b| b.serve_at(ADAPTER_PATH, Advertiser(core.clone())))
        .and_then(|b| b.serve_at(HEADSET_PATH, Headset))
        .and_then(|b| b.name(BLUEZ))
        .and_then(|b| b.build())
        .unwrap();
    (conn, core)
}

#[derive(Debug, PartialEq, Eq)]
enum Said {
    Hello(String, Vec<u8>),
    Gone(String),
    Asked(String),
    Stopped,
}

/// Knows one hello, and takes one number.
struct TestDesk(Mutex<Sender<Said>>);

impl TestDesk {
    fn start() -> (Arc<TestDesk>, Receiver<Said>) {
        let (say, said) = channel();
        (Arc::new(TestDesk(Mutex::new(say))), said)
    }

    fn say(&self, what: Said) {
        let _ = self.0.lock().unwrap().send(what);
    }
}

impl Desk for TestDesk {
    fn hello(&self, from: &str, hello: &[u8]) -> bool {
        self.say(Said::Hello(from.to_owned(), hello.to_vec()));
        hello == b"it's me"
    }

    fn gone(&self, from: &str) {
        self.say(Said::Gone(from.to_owned()));
    }

    fn may_pair(&self, code: &str) -> bool {
        self.say(Said::Asked(code.to_owned()));
        code == "000042"
    }

    fn stopped_pairing(&self) {
        self.say(Said::Stopped);
    }
}

/// What BlueZ does with a write from the iPhone.
fn write(conn: &Connection, core: &Core, hello: &[u8]) -> Result<(), String> {
    let app = given(core).app.clone().unwrap();
    let device = ObjectPath::from_static_str_unchecked(DEVICE_PATH);
    let options = HashMap::from([("device", Value::from(device)), ("type", Value::from("request"))]);
    let body = (hello, options);
    let wrote = conn.call_method(Some(app.as_str()), HELLO_PATH, Some(CHARACTERISTIC), "WriteValue", &body);
    wrote.map(drop).map_err(|e| kind(&e))
}

fn changed(conn: &Connection, interface: &str, name: &str, value: bool) {
    let path = if interface == ADAPTER { ADAPTER_PATH } else { DEVICE_PATH };
    let gone: [&str; 0] = [];
    let body = (interface, HashMap::from([(name, Value::from(value))]), gone.as_slice());
    conn.emit_signal(None::<&str>, path, PROPERTIES, "PropertiesChanged", &body).unwrap();
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let until = std::time::Instant::now() + WITHIN;
    while !done() {
        assert!(std::time::Instant::now() < until, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_iphone_says_who_it_is_and_is_rung() {
    let Some(bus) = TestBus::start() else { return };
    let (conn, core) = bluez(&bus, Given::default());
    let (desk, said) = TestDesk::start();
    let bell = serve_on(&bus.radio().bus, IDS, desk).unwrap();
    assert_eq!(
        given(&core).flags,
        [format!("{} encrypt-write", IDS.hello), format!("{} encrypt-notify", IDS.ring)]
    );
    assert_eq!(given(&core).ad, Some((false, false)), "only those that know it connect");
    assert!(!given(&core).names_itself, "a stranger can't tell that NectarLink is here");

    assert_eq!(write(&conn, &core, b"it's me"), Ok(()));
    assert_eq!(said.recv_timeout(WITHIN), Ok(Said::Hello(DEVICE_PATH.into(), b"it's me".to_vec())));
    assert_eq!(write(&conn, &core, b"who?"), Err("org.bluez.Error.Failed".into()));
    assert!(matches!(said.recv_timeout(WITHIN), Ok(Said::Hello(..))));

    let app = given(&core).app.clone().unwrap();
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(app)
        .unwrap()
        .path(RING_PATH)
        .unwrap()
        .build();
    let mut signals = MessageIterator::for_match_rule(rule, &conn, Some(8)).unwrap();
    for ring in [[3_u8; 16], [4; 16]] {
        assert!(bell.ring(DEVICE_PATH, &ring));
        let signal = signals.next().unwrap().unwrap();
        let (interface, changed, _) =
            signal.body().deserialize::<(String, Properties, Vec<String>)>().unwrap();
        assert_eq!(interface, CHARACTERISTIC);
        assert_eq!(super::super::value_bytes(&changed["Value"]), Some(ring.to_vec()));
    }

    changed(&conn, DEVICE, "Connected", false);
    assert_eq!(said.recv_timeout(WITHIN), Ok(Said::Gone(DEVICE_PATH.into())));
    assert!(bell.works());
    changed(&conn, ADAPTER, "Powered", false);
    eventually("it's over with Bluetooth off", || !bell.works());
}

/// While it can be found this PC answers for pairing, and only then.
#[test]
fn it_can_be_found_and_paired_with_only_during_setup() {
    let Some(bus) = TestBus::start() else { return };
    let (conn, core) = bluez(&bus, Given::default());
    let (desk, said) = TestDesk::start();
    let bell = serve_on(&bus.radio().bus, IDS, desk).unwrap();
    assert!(!given(&core).asks_ours);
    bell.show(true);
    {
        let given = given(&core);
        assert!(given.ad == Some((true, true)) && given.pairable && given.asks_ours);
        assert!(given.names_itself, "the iPhone finds it by that");
    }
    let app = given(&core).app.clone().unwrap();
    let device = ObjectPath::from_static_str_unchecked(DEVICE_PATH);
    let asks = |code: u32| {
        let how = (&device, code);
        conn.call_method(
            Some(app.as_str()),
            AGENT_PATH,
            Some("org.bluez.Agent1"),
            "RequestConfirmation",
            &how,
        )
    };
    assert!(asks(42).is_ok());
    assert_eq!(said.recv_timeout(WITHIN), Ok(Said::Asked("000042".into())));
    assert!(asks(7).is_err());
    assert_eq!(said.recv_timeout(WITHIN), Ok(Said::Asked("000007".into())));
    // The iPhone gave up: the question goes too.
    let agent = Some("org.bluez.Agent1");
    conn.call_method(Some(app.as_str()), AGENT_PATH, agent, "Cancel", &()).unwrap();
    assert_eq!(said.recv_timeout(WITHIN), Ok(Said::Stopped));
    // It shows no number: it's refused, and the user never hears of it.
    let without =
        conn.call_method(Some(app.as_str()), AGENT_PATH, agent, "RequestAuthorization", &(&device,));
    assert!(without.is_err());
    assert!(said.recv_timeout(Duration::from_millis(200)).is_err(), "nobody was asked");
    // Nothing else comes with a new pairing, and a headset from before goes on.
    let headset = ObjectPath::from_static_str_unchecked(HEADSET_PATH);
    let service = |device: &ObjectPath<'_>| {
        let body = (device, "0000110b-0000-1000-8000-00805f9b34fb");
        conn.call_method(Some(app.as_str()), AGENT_PATH, agent, "AuthorizeService", &body)
    };
    assert!(service(&device).is_err());
    assert!(service(&headset).is_ok());

    bell.show(false);
    let given = given(&core);
    assert!(given.ad == Some((false, false)) && !given.pairable && !given.asks_ours);
    assert!(!given.names_itself);
}

#[test]
fn an_older_bluez_and_a_small_adapter_do_too() {
    let Some(bus) = TestBus::start() else { return };
    let (_conn, core) = bluez(&bus, Given { old: true, small: true, pairable: true, ..Given::default() });
    let (desk, _said) = TestDesk::start();
    let bell = serve_on(&bus.radio().bus, IDS, desk).unwrap();
    assert!(given(&core).flags.contains(&format!("{} notify", IDS.ring)));
    assert_eq!(given(&core).ad, Some((false, false)));
    bell.show(true);
    assert_eq!(given(&core).ad, Some((true, false)), "no room for more than the ID");
    assert!(given(&core).names_itself);
    bell.show(false);
    assert!(given(&core).pairable, "it was before");
}

#[test]
fn no_bluetooth_and_bluetooth_off_are_told_apart() {
    let Some(bus) = TestBus::start() else { return };
    let (desk, _said) = TestDesk::start();
    let nothing = serve_on(&bus.radio().bus, IDS, desk.clone());
    assert_eq!(nothing.err(), Some(CantServe::Missing));
    let (_conn, _core) = bluez(&bus, Given { unpowered: true, ..Given::default() });
    assert_eq!(serve_on(&bus.radio().bus, IDS, desk).err(), Some(CantServe::Off));
}

/// BlueZ stops while an iPhone is there and pairs: the service says it's over,
/// and neither a ring nor letting go of it waits for an answer.
#[test]
fn bluez_may_go_away_in_the_middle() {
    let Some(bus) = TestBus::start() else { return };
    let (conn, core) = bluez(&bus, Given::default());
    let (desk, _said) = TestDesk::start();
    let bell = serve_on(&bus.radio().bus, IDS, desk).unwrap();
    bell.show(true);
    assert_eq!(write(&conn, &core, b"it's me"), Ok(()));
    conn.close().unwrap();
    eventually("it's over without BlueZ", || !bell.works());
    let started = std::time::Instant::now();
    bell.ring(DEVICE_PATH, &[1; 16]);
    bell.show(false);
    drop(bell);
    assert!(started.elapsed() < WITHIN, "it hung: {:?}", started.elapsed());
}
