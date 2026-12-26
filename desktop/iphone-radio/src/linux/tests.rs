// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The whole way through D-Bus: a pretend BlueZ on a private bus, with the
//! pretend iPhone behind it.

use std::{
    io::BufRead,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, Sender, channel},
};

use nectarlink_iphone_bt::{
    ancs::Action,
    clock::Now,
    fake::{self, Iphone, Note, Song},
    runner::{self, Handle, Out, Status},
    session::{Act, CallStage, Event, Part},
};

use super::*;

/// A private bus. Nothing on it is the user's.
pub(super) struct TestBus {
    daemon: Child,
    pub(super) address: String,
}

impl TestBus {
    /// `None`, with a word on stderr, where `dbus-daemon` isn't installed.
    pub(super) fn start() -> Option<TestBus> {
        let Ok(mut daemon) = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
        else {
            eprintln!("skipped: dbus-daemon isn't installed");
            return None;
        };
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take()?).read_line(&mut address).ok()?;
        Some(TestBus { daemon, address: address.trim().to_owned() })
    }

    pub(super) fn radio(&self) -> SystemRadio {
        let address = self.address.clone();
        SystemRadio { bus: Arc::new(move || Builder::address(address.as_str())), conn: None }
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

const ADAPTER_PATH: &str = "/org/bluez/hci0";
const DEVICE_PATH: &str = "/org/bluez/hci0/dev_A4_83_E7_12_34_56";

/// What the pretend BlueZ's objects share.
struct Core {
    phone: Iphone,
    link: Mutex<Option<Box<dyn Link>>>,
    say: Mutex<Sender<Heard>>,
    paired: AtomicBool,
    advertised: AtomicBool,
    discovering: AtomicBool,
}

impl Core {
    /// A link to the pretend iPhone, as BlueZ keeps one to every paired device.
    fn open(&self) {
        let say = self.say.lock().unwrap().clone();
        let link = self.phone.radio().open(
            fake::ADDRESS,
            Arc::new(move |heard| {
                let _ = say.send(heard);
            }),
        );
        *self.link.lock().unwrap() = link.ok();
    }

    fn connected(&self) -> bool {
        self.link.lock().unwrap().as_ref().is_some_and(|l| l.is_connected())
    }
}

struct FakeAdapter(Arc<Core>);

#[zbus::interface(name = "org.bluez.Adapter1")]
impl FakeAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }

    fn start_discovery(&self) {
        self.0.discovering.store(true, Ordering::SeqCst);
    }

    fn stop_discovery(&self) {
        self.0.discovering.store(false, Ordering::SeqCst);
    }
}

struct FakeAdvertiser(Arc<Core>);

#[zbus::interface(name = "org.bluez.LEAdvertisingManager1")]
impl FakeAdvertiser {
    fn register_advertisement(&self, _path: OwnedObjectPath, _options: HashMap<String, OwnedValue>) {
        self.0.advertised.store(true, Ordering::SeqCst);
    }

    fn unregister_advertisement(&self, _path: OwnedObjectPath) {
        self.0.advertised.store(false, Ordering::SeqCst);
    }
}

struct FakeDevice {
    core: Arc<Core>,
    trusted: bool,
}

#[zbus::interface(name = "org.bluez.Device1")]
impl FakeDevice {
    #[zbus(property)]
    fn address(&self) -> String {
        fake::ADDRESS.to_owned()
    }

    #[zbus(property)]
    fn alias(&self) -> String {
        "Anna's iPhone".to_owned()
    }

    #[zbus(property)]
    fn class(&self) -> u32 {
        0x007A_020C
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        self.core.paired.load(Ordering::SeqCst)
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.core.connected()
    }

    #[zbus(property)]
    fn services_resolved(&self) -> bool {
        self.core.connected()
    }

    #[zbus(property)]
    fn trusted(&self) -> bool {
        self.trusted
    }

    #[zbus(property)]
    fn set_trusted(&mut self, on: bool) {
        self.trusted = on;
    }

    /// Asks the agent of whoever wants to pair, like BlueZ does.
    async fn pair(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> Result<(), AgentError> {
        let asker = header.sender().unwrap().to_owned();
        let device = ObjectPath::from_static_str_unchecked(DEVICE_PATH);
        conn.call_method(
            Some(asker),
            AGENT_PATH,
            Some("org.bluez.Agent1"),
            "RequestConfirmation",
            &(device, 42_u32),
        )
        .await
        .map_err(|_| AgentError::AuthenticationRejected("no".into()))?;
        self.core.paired.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct FakeLowEnergy(Arc<Core>);

#[zbus::interface(name = "org.bluez.Bearer.LE1")]
impl FakeLowEnergy {
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.0.connected()
    }

    fn connect(&self) {
        if let Some(link) = self.0.link.lock().unwrap().as_mut() {
            link.reach();
        }
    }
}

struct FakeBattery;

#[zbus::interface(name = "org.bluez.Battery1")]
impl FakeBattery {
    #[zbus(property)]
    fn percentage(&self) -> u8 {
        80
    }
}

struct FakeService(u128);

#[zbus::interface(name = "org.bluez.GattService1")]
impl FakeService {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        uuid_text(self.0)
    }
}

struct FakeCharacteristic {
    core: Arc<Core>,
    channel: Channel,
}

impl FakeCharacteristic {
    fn run(&self, op: Op) -> Result<Vec<u8>, AgentError> {
        let mut link = self.core.link.lock().unwrap();
        let result = link.as_mut().ok_or(Fault::Gone).and_then(|l| l.run(&op));
        result.map_err(|fault| match fault {
            Fault::NotAllowed => AgentError::NotPermitted("Not paired".into()),
            Fault::Gone => AgentError::NotConnected("Not Connected".into()),
            Fault::Code(code) => AgentError::Failed(format!("Operation failed with ATT error: 0x{code:02x}")),
            Fault::Failed => AgentError::Failed("Operation failed".into()),
        })
    }
}

#[zbus::interface(name = "org.bluez.GattCharacteristic1")]
impl FakeCharacteristic {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        uuid_text(self.channel.uuid())
    }

    fn start_notify(&self) -> Result<(), AgentError> {
        self.run(Op::Subscribe(self.channel)).map(drop)
    }

    fn stop_notify(&self) -> Result<(), AgentError> {
        self.run(Op::Unsubscribe(self.channel)).map(drop)
    }

    fn write_value(&self, value: Vec<u8>, options: HashMap<String, OwnedValue>) -> Result<(), AgentError> {
        assert_eq!(string(&options, "type"), "request", "the iPhone must say that it took it");
        self.run(Op::Write(self.channel, value)).map(drop)
    }

    fn read_value(&self, _options: HashMap<String, OwnedValue>) -> Result<Vec<u8>, AgentError> {
        self.run(Op::Read(self.channel))
    }
}

struct FakeAgents;

#[zbus::interface(name = "org.bluez.AgentManager1")]
impl FakeAgents {
    fn register_agent(&self, _agent: OwnedObjectPath, capability: String) {
        assert_eq!(capability, "DisplayYesNo");
    }
}

fn channel_path(channel: Channel) -> String {
    format!("{DEVICE_PATH}/service{:04x}/char{:04x}", channel.service() as u8, channel as u8)
}

/// Serves the pretend BlueZ and passes on what the iPhone says, in order.
fn bluez(bus: &TestBus, phone: &Iphone, paired: bool) -> (Connection, Arc<Core>) {
    let (say, heard) = channel();
    let core = Arc::new(Core {
        phone: phone.clone(),
        link: Mutex::new(None),
        say: Mutex::new(say),
        paired: AtomicBool::new(paired),
        advertised: AtomicBool::new(false),
        discovering: AtomicBool::new(false),
    });
    core.open();
    let mut builder = Builder::address(bus.address.as_str())
        .unwrap()
        .serve_at("/", zbus::fdo::ObjectManager)
        .unwrap()
        .serve_at("/org/bluez", FakeAgents)
        .unwrap()
        .serve_at(ADAPTER_PATH, FakeAdapter(core.clone()))
        .unwrap()
        .serve_at(ADAPTER_PATH, FakeAdvertiser(core.clone()))
        .unwrap()
        .serve_at(DEVICE_PATH, FakeDevice { core: core.clone(), trusted: false })
        .unwrap()
        .serve_at(DEVICE_PATH, FakeLowEnergy(core.clone()))
        .unwrap()
        .serve_at(DEVICE_PATH, FakeBattery)
        .unwrap();
    for service in [Service::Notifications, Service::Media] {
        let path = format!("{DEVICE_PATH}/service{:04x}", service as u8);
        builder = builder.serve_at(path, FakeService(service.uuid())).unwrap();
    }
    for channel in Channel::ALL.into_iter().filter(|c| *c != Channel::BatteryLevel) {
        let object = FakeCharacteristic { core: core.clone(), channel };
        builder = builder.serve_at(channel_path(channel), object).unwrap();
    }
    let conn = builder.name(BLUEZ).unwrap().build().unwrap();
    let on = conn.clone();
    std::thread::spawn(move || pass_on(&on, &heard));
    (conn, core)
}

fn pass_on(conn: &Connection, heard: &Receiver<Heard>) {
    while let Ok(heard) = heard.recv() {
        let (path, interface, name, value) = match heard {
            Heard::Value(channel, value) => {
                (channel_path(channel), CHARACTERISTIC, "Value", Value::from(value))
            }
            Heard::Connected(on) => (DEVICE_PATH.to_owned(), LOW_ENERGY, "Connected", Value::from(on)),
            Heard::ServicesChanged => continue,
        };
        let changed = HashMap::from([(name, value)]);
        let gone: [&str; 0] = [];
        let _ = conn.emit_signal(
            None::<&str>,
            path,
            PROPERTIES,
            "PropertiesChanged",
            &(interface, changed, gone.as_slice()),
        );
    }
}

/// A bridge to the pretend iPhone through the pretend BlueZ, on the real clock.
fn bridge(bus: &TestBus) -> (Handle, Receiver<Out>) {
    let (out, inbox) = channel();
    let radio = bus.radio();
    let started = Instant::now();
    let clock = Box::new(move || {
        let at = started.elapsed();
        let unix_ms = fake::START * 1000 + at.as_millis() as i64;
        Now { at, unix_ms, local_secs: unix_ms / 1000 }
    });
    let handle = runner::start(
        move || radio,
        fake::ADDRESS,
        clock,
        None,
        move |o| {
            let _ = out.send(o);
        },
    )
    .unwrap();
    (handle, inbox)
}

/// Waits for something in what comes out.
fn wait<T>(inbox: &Receiver<Out>, what: &str, pick: impl Fn(&Out) -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(30);
    let mut seen = Vec::new();
    while let Ok(out) = inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if let Some(found) = pick(&out) {
            return found;
        }
        seen.push(out);
    }
    panic!("never came: {what}; instead {seen:?}");
}

#[test]
fn everything_comes_through_bluez_and_goes_back() {
    let Some(bus) = TestBus::start() else { return };
    let phone = Iphone::default();
    // Pieces as small as Bluetooth's smallest, so many signals in a row must stay in order.
    phone.how(|h| h.piece = 20);
    phone.post(Note { date: "20261224T080000".into(), ..Note::new("com.apple.MobileSMS", "Anna", "Old") });
    phone.play(Some(Song { app: "Music".into(), title: "A song".into(), playing: true, ..Song::default() }));
    let (_bluez, core) = bluez(&bus, &phone, true);
    let (handle, inbox) = bridge(&bus);

    let list = wait(&inbox, "the list", |o| match o {
        Out::Event(Event::Snapshot(alerts)) if !alerts.is_empty() => Some(alerts.clone()),
        _ => None,
    });
    assert_eq!((list.len(), list[0].title.as_str()), (1, "Anna"));
    assert!(!core.advertised.load(Ordering::SeqCst), "nothing to ask for once it's connected");

    let long = "Une très longue phrase. ".repeat(40);
    phone.post(Note::new("net.whatsapp.WhatsApp", "Ben", &long));
    let alert = wait(&inbox, "the new one", |o| match o {
        Out::Event(Event::Posted(alert)) => Some(alert.clone()),
        _ => None,
    });
    assert_eq!((alert.app_name.as_str(), alert.message.as_str()), ("WhatsApp", long.as_str()));

    let (done, went) = channel();
    let key = alert.key.clone();
    handle.act(Act::Clear(alert.key), move |r| {
        let _ = done.send(r);
    });
    assert_eq!(went.recv_timeout(Duration::from_secs(10)).unwrap(), Ok(()));
    wait(&inbox, "its removal", |o| (*o == Out::Event(Event::Removed(key.clone()))).then_some(()));
    assert_eq!(phone.titles(), ["Anna"]);

    phone.post(Note::call("com.apple.mobilephone", "Mum"));
    let call = wait(&inbox, "the call", |o| match o {
        Out::Event(Event::Call(call)) => Some(call.clone()),
        _ => None,
    });
    handle.act(Act::Call(call.id, Action::Positive), |_| {});
    wait(&inbox, "the answered call", |o| match o {
        Out::Event(Event::Call(c)) if c.stage == CallStage::Active && c.id == call.id => Some(()),
        _ => None,
    });
    handle.stop();
}

#[test]
fn it_asks_while_away_and_starts_over_when_it_comes_back() {
    let Some(bus) = TestBus::start() else { return };
    let phone = Iphone::default();
    phone.in_reach(false);
    phone.post(Note::new("com.apple.MobileSMS", "Anna", "Hi"));
    let (_bluez, core) = bluez(&bus, &phone, true);
    let (handle, inbox) = bridge(&bus);
    wait(&inbox, "away", |o| (*o == Out::Status(Status::Away)).then_some(()));
    let until = Instant::now() + Duration::from_secs(10);
    while !core.advertised.load(Ordering::SeqCst) {
        assert!(Instant::now() < until, "it never asked for the iPhone");
        std::thread::sleep(Duration::from_millis(50));
    }
    // The iPhone comes near and connects by itself.
    phone.in_reach(true);
    let snapshot = |o: &Out| match o {
        Out::Event(Event::Snapshot(alerts)) if alerts.len() == 1 => Some(alerts[0].key.clone()),
        _ => None,
    };
    let key = wait(&inbox, "the list", snapshot);
    phone.in_reach(false);
    wait(&inbox, "away again", |o| (*o == Out::Status(Status::Away)).then_some(()));
    phone.in_reach(true);
    wait(&inbox, "notifications working", |o| match o {
        Out::Status(Status::Connected(p)) if p.notifications == Part::On => Some(()),
        _ => None,
    });
    assert_eq!(wait(&inbox, "the same list", snapshot), key);
    handle.stop();
}

#[test]
fn a_phone_is_found_paired_after_a_yes_and_not_after_a_no() {
    let Some(bus) = TestBus::start() else { return };
    let phone = Iphone::default();
    let (_bluez, core) = bluez(&bus, &phone, false);
    let mut radio = bus.radio();
    assert_eq!(radio.adapter(), Adapter::On);
    let nobody = radio.open(fake::ADDRESS, Arc::new(|_| {}));
    assert!(matches!(nobody, Err(OpenError::NotPaired)));

    let (found, near) = channel();
    let search = search_on(&bus.radio(), move |p| {
        let _ = found.send(p);
    })
    .unwrap();
    let near = near.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((near.address.as_str(), near.name.as_str()), (fake::ADDRESS, "Anna's iPhone"));
    assert!(core.discovering.load(Ordering::SeqCst));
    drop(search);

    assert_eq!(pair_on(&bus.radio(), fake::ADDRESS, |_| false), Err(PairError::Declined));
    let shown = Arc::new(Mutex::new(String::new()));
    let sink = shown.clone();
    let yes = move |code: &str| {
        code.clone_into(&mut sink.lock().unwrap());
        true
    };
    assert_eq!(pair_on(&bus.radio(), fake::ADDRESS, yes), Ok(()));
    assert_eq!(*shown.lock().unwrap(), "000042", "always six digits");
    assert_eq!(pair_on(&bus.radio(), "00:00:00:00:00:01", |_| true), Err(PairError::NotFound));
}

#[test]
fn a_pc_without_bluez_has_no_bluetooth() {
    let Some(bus) = TestBus::start() else { return };
    let mut radio = bus.radio();
    assert_eq!(radio.adapter(), Adapter::Missing);
    assert!(matches!(radio.open(fake::ADDRESS, Arc::new(|_| {})), Err(OpenError::Failed(_))));
}

#[test]
fn bluezs_errors_are_read_as_the_iphones() {
    let Some(bus) = TestBus::start() else { return };
    let phone = Iphone::default();
    phone.allow(false);
    let (_bluez, _core) = bluez(&bus, &phone, true);
    let mut link = bus.radio().open(fake::ADDRESS, Arc::new(|_| {})).unwrap();
    link.reach();
    let until = Instant::now() + Duration::from_secs(10);
    while !link.is_connected() {
        assert!(Instant::now() < until, "never connected");
        std::thread::sleep(Duration::from_millis(50));
    }
    let found = link.look(false).unwrap();
    assert_eq!(found, Channel::ALL, "the battery comes from BlueZ itself");
    assert_eq!(link.run(&Op::Subscribe(Channel::NotificationSource)), Err(Fault::NotAllowed));
    assert_eq!(link.run(&Op::Write(Channel::ControlPoint, vec![2, 9, 0, 0, 0, 1])), Err(Fault::Code(0xA2)));
    assert_eq!(link.run(&Op::Read(Channel::BatteryLevel)), Ok(vec![80]));
}
