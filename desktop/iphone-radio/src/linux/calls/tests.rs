// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A pretend PipeWire with a phone and its calls, and a BlueZ that connects it,
//! both on one private bus.

use zbus::zvariant::OwnedValue;

use super::*;
use crate::linux::tests::TestBus;

const ADDRESS: &str = "A4:83:E7:12:34:56";
const DEVICE_PATH: &str = "/org/bluez/hci0/dev_A4_83_E7_12_34_56";
const GATEWAY_PATH: &str = "/org/pipewire/Telephony/ag0";
const WITHIN: Duration = Duration::from_secs(10);

/// What the iPhone was asked, in order.
type Asked = Arc<Mutex<Vec<String>>>;

struct FakeGateway(&'static str, Asked);

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.pipewire.Telephony.Error")]
enum LineError {
    #[zbus(error)]
    ZBus(zbus::Error),
    InvalidState(String),
}

#[zbus::interface(name = "org.pipewire.Telephony.AudioGateway1")]
impl FakeGateway {
    #[zbus(property)]
    fn address(&self) -> String {
        self.0.to_owned()
    }

    /// The new call shows by itself.
    async fn dial(
        &self,
        number: String,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> Result<(), LineError> {
        lock(&self.1).push(format!("dial {number}"));
        server.at(call_path(9), FakeCall::new("dialing", &number, &self.1)).await?;
        Ok(())
    }

    fn send_tones(&self, tones: String) {
        lock(&self.1).push(format!("tones {tones}"));
    }

    fn hold_and_answer(&self) {
        lock(&self.1).push("hold and answer".into());
    }

    fn swap_calls(&self) -> Result<(), LineError> {
        Err(LineError::InvalidState("nothing to swap".into()))
    }
}

fn call_path(n: u8) -> String {
    format!("{GATEWAY_PATH}/call{n}")
}

struct FakeCall {
    state: String,
    number: String,
    asked: Asked,
}

impl FakeCall {
    fn new(state: &str, number: &str, asked: &Asked) -> FakeCall {
        FakeCall { state: state.into(), number: number.into(), asked: asked.clone() }
    }
}

#[zbus::interface(name = "org.pipewire.Telephony.Call1")]
impl FakeCall {
    #[zbus(property)]
    fn state(&self) -> String {
        self.state.clone()
    }

    #[zbus(property)]
    fn line_identification(&self) -> String {
        self.number.clone()
    }

    #[zbus(property)]
    fn name(&self) -> String {
        String::new()
    }

    async fn answer(
        &mut self,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> Result<(), LineError> {
        lock(&self.asked).push("answer".into());
        self.state = "active".into();
        self.state_changed(&emitter).await?;
        Ok(())
    }

    async fn hangup(
        &mut self,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> Result<(), LineError> {
        lock(&self.asked).push("hang up".into());
        self.state = "disconnected".into();
        self.state_changed(&emitter).await?;
        Ok(())
    }
}

/// Among what was asked: BlueZ takes its time to connect.
const HANGS: &str = "take your time";

struct FakeDevice(Asked);

#[zbus::interface(name = "org.bluez.Device1")]
impl FakeDevice {
    #[zbus(property)]
    fn address(&self) -> String {
        ADDRESS.to_owned()
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        true
    }

    fn disconnect_profile(&self, uuid: String) {
        lock(&self.0).push(format!("disconnect {uuid}"));
    }

    async fn connect_profile(&self, uuid: String) {
        lock(&self.0).push(format!("connect {uuid}"));
        // One that is asked and never answers.
        if lock(&self.0).iter().any(|a| a == HANGS) {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    }
}

struct World {
    /// PipeWire's connection; gone, it has stopped.
    sound: Option<Connection>,
    _bluez: Connection,
    asked: Asked,
    bus: TestBus,
}

impl World {
    fn new() -> Option<World> {
        let bus = TestBus::start()?;
        let asked = Asked::default();
        let bluez = Builder::address(bus.address.as_str())
            .and_then(|b| b.serve_at("/", zbus::fdo::ObjectManager))
            .and_then(|b| b.serve_at(DEVICE_PATH, FakeDevice(asked.clone())))
            .and_then(|b| b.name(BLUEZ))
            .and_then(|b| b.build())
            .unwrap();
        Some(World { sound: None, _bluez: bluez, asked, bus })
    }

    fn start_sound(&mut self) {
        let sound = Builder::address(self.bus.address.as_str())
            .and_then(|b| b.serve_at(TELEPHONY_PATH, zbus::fdo::ObjectManager))
            .and_then(|b| {
                b.serve_at("/org/pipewire/Telephony/ag7", FakeGateway("11:22:33:44:55:66", Asked::default()))
            })
            .and_then(|b| b.name(TELEPHONY))
            .and_then(|b| b.build())
            .unwrap();
        self.sound = Some(sound);
    }

    /// The iPhone connects as a phone.
    fn gateway(&self) {
        let server = self.sound.as_ref().unwrap().object_server();
        server.at(GATEWAY_PATH, FakeGateway("a4:83:e7:12:34:56", self.asked.clone())).unwrap();
        server.at(GATEWAY_PATH, zbus::fdo::ObjectManager).unwrap();
    }

    fn rings(&self, n: u8, state: &str, number: &str) {
        let server = self.sound.as_ref().unwrap().object_server();
        server.at(call_path(n), FakeCall::new(state, number, &self.asked)).unwrap();
    }

    fn phone(&self) -> (LinuxPhone, Receiver<Heard>) {
        let (say, heard) = channel();
        let bus = self.bus.radio().bus;
        let tell: Tell = Box::new(move |h| {
            let _ = say.send(h);
        });
        (start_on(&bus, &bus, ADDRESS, tell).unwrap(), heard)
    }

    fn was_asked(&self, what: &str) {
        let until = Instant::now() + WITHIN;
        while !lock(&self.asked).iter().any(|a| a == what) {
            assert!(Instant::now() < until, "never asked: {what}; only {:?}", lock(&self.asked));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn next(heard: &Receiver<Heard>) -> Heard {
    heard.recv_timeout(WITHIN).expect("something new")
}

/// The calls, as what is said next about them.
fn calls(heard: &Receiver<Heard>) -> Vec<(Stage, String)> {
    match next(heard) {
        Heard::Calls(calls) => calls.into_iter().map(|c| (c.stage, c.number)).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_call_rings_is_answered_and_ends() {
    let Some(mut world) = World::new() else { return };
    let (phone, heard) = world.phone();
    assert_eq!(next(&heard), Heard::Line(Line::NoService), "an older PipeWire");
    world.start_sound();
    assert_eq!(next(&heard), Heard::Line(Line::Away), "someone else's phone isn't this one");
    world.was_asked(&format!("connect {PHONE_UUID}"));
    assert_eq!(phone.act(&Act::Dial("123".into())), Err(Failed::Away));
    world.gateway();
    assert_eq!(next(&heard), Heard::Line(Line::On));

    world.rings(1, "incoming", "+15550101");
    assert_eq!(calls(&heard), [(Stage::Ringing, "+15550101".to_owned())]);
    phone.act(&Act::Answer(call_path(1))).unwrap();
    assert_eq!(calls(&heard), [(Stage::Active, "+15550101".to_owned())]);
    // A second one, from a hidden number.
    world.rings(2, "waiting", "withheld");
    assert_eq!(calls(&heard).last(), Some(&(Stage::Ringing, String::new())));
    phone.act(&Act::Answer(call_path(2))).unwrap();
    assert_eq!(lock(&world.asked).last().map(String::as_str), Some("hold and answer"));
    phone.act(&Act::Tones("5#".into())).unwrap();
    assert_eq!(phone.act(&Act::Swap), Err(Failed::NotNow));
    phone.act(&Act::HangUp(call_path(2))).unwrap();
    assert_eq!(calls(&heard).len(), 1);
    phone.act(&Act::HangUp(call_path(1))).unwrap();
    assert_eq!(calls(&heard), []);
    assert_eq!(lock(&world.asked).iter().filter(|a| *a == "hang up").count(), 2);

    phone.act(&Act::Dial("+49 (170) 123-45".into())).unwrap();
    assert_eq!(calls(&heard), [(Stage::Calling, "+4917012345".to_owned())]);
    // PipeWire stops: the call goes before the line does.
    drop(world.sound.take().map(|s| s.close()));
    assert_eq!(calls(&heard), []);
    assert_eq!(next(&heard), Heard::Line(Line::NoService));
}

#[test]
fn nothing_but_numbers_and_this_iphones_calls_goes_out() {
    let Some(mut world) = World::new() else { return };
    world.start_sound();
    world.gateway();
    let (phone, heard) = world.phone();
    assert_eq!(next(&heard), Heard::Line(Line::On));
    for number in ["", "Anna", "12;ls", &"1".repeat(81), "\n1"] {
        assert_eq!(phone.act(&Act::Dial(number.into())), Err(Failed::NotNow), "{number:?}");
    }
    for id in ["/org/pipewire/Telephony/ag7/call1", "", "x", GATEWAY_PATH] {
        assert_eq!(phone.act(&Act::HangUp(id.into())), Err(Failed::NotNow), "{id:?}");
    }
    assert_eq!(phone.act(&Act::Answer(call_path(5))), Err(Failed::Away), "that one is over");
    assert!(lock(&world.asked).iter().all(|a| a.starts_with("connect")));
    phone.let_go();
    world.was_asked(&format!("disconnect {PHONE_UUID}"));
}

#[test]
fn every_state_of_a_call_has_a_stage() {
    let path = OwnedObjectPath::try_from(call_path(1)).unwrap();
    let stage = |state: &str| {
        let props = HashMap::from([(
            "State".to_owned(),
            OwnedValue::try_from(zbus::zvariant::Value::from(state)).unwrap(),
        )]);
        call(&path, &props).map(|c| c.stage)
    };
    assert_eq!(stage("alerting"), Some(Stage::Calling));
    assert_eq!(stage("held"), Some(Stage::Held));
    assert_eq!(stage("disconnected"), None);
    assert_eq!(stage("something new"), None);
}

/// BlueZ is busy with an iPhone that doesn't answer, or isn't there at all:
/// letting go of the line waits for neither.
#[test]
fn letting_go_waits_for_nobody() {
    let Some(mut world) = World::new() else { return };
    lock(&world.asked).push(HANGS.into());
    world.start_sound();
    let (phone, heard) = world.phone();
    assert_eq!(next(&heard), Heard::Line(Line::Away));
    world.was_asked(&format!("connect {PHONE_UUID}"));
    let started = Instant::now();
    drop(phone);
    // Its thread ends too, and with it whoever told of the line.
    assert!(matches!(heard.recv_timeout(WITHIN), Err(RecvTimeoutError::Disconnected)));
    assert!(started.elapsed() < WITHIN, "it hung: {:?}", started.elapsed());

    let Some(bus) = TestBus::start() else { return };
    let (say, heard) = channel();
    let tell: Tell = Box::new(move |h| {
        let _ = say.send(h);
    });
    let phone = start_on(&bus.radio().bus, &bus.radio().bus, ADDRESS, tell).unwrap();
    assert_eq!(next(&heard), Heard::Line(Line::NoService), "no BlueZ and no PipeWire");
    assert_eq!(phone.act(&Act::Dial("1".into())), Err(Failed::Away));
    phone.let_go();
}
