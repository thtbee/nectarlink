// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The pretend iPhone's texts through a pretend BlueZ: it takes the profiles,
//! connects one, and hands over a socket.

use std::{
    io::{Read, Write},
    sync::atomic::{AtomicBool, Ordering},
};

use nectarlink_iphone_texts::{
    fake::{ADDRESS, Iphone, Pipe},
    runner::{self, Clock, Out, State},
};
use zbus::blocking::connection::Builder;

use super::*;
use crate::linux::tests::TestBus;

const DEVICE_PATH: &str = "/org/bluez/hci0/dev_A4_83_E7_12_34_56";
const WITHIN: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Core {
    phone: Iphone,
    /// By UUID: who has it, where, and its role.
    profiles: Mutex<HashMap<String, (String, String, String)>>,
    away: AtomicBool,
}

struct Profiles1(Arc<Core>);

#[zbus::interface(name = "org.bluez.ProfileManager1")]
impl Profiles1 {
    fn register_profile(
        &self,
        path: OwnedObjectPath,
        uuid: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        let from = header.sender().unwrap().to_string();
        lock(&self.0.profiles).insert(uuid, (from, path.to_string(), string(&options, "Role")));
    }
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum ConnectError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    NotAvailable(String),
}

struct Device(Arc<Core>);

#[zbus::interface(name = "org.bluez.Device1")]
impl Device {
    #[zbus(property)]
    fn address(&self) -> String {
        ADDRESS.to_owned()
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }

    async fn connect_profile(
        &self,
        uuid: String,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> Result<(), ConnectError> {
        if self.0.away.load(Ordering::SeqCst) {
            return Err(ConnectError::Failed("br-connection-page-timeout".into()));
        }
        let door =
            [Door::Messages, Door::PhoneBook].into_iter().find(|d| uuid_of(d.uuid16()) == uuid).unwrap();
        let link = self.0.phone.reach().open(ADDRESS, door);
        let link =
            link.map_err(|_| ConnectError::NotAvailable("br-connection-profile-unavailable".into()))?;
        let (from, path, role) = lock(&self.0.profiles)[&uuid].clone();
        assert_eq!(role, "client");
        hand_over(conn, &from, &path, link).await?;
        Ok(())
    }
}

/// Gives `link`, as a socket, to the profile at `path`.
async fn hand_over(
    conn: &zbus::Connection,
    to: &str,
    path: &str,
    link: Box<dyn Stream>,
) -> zbus::Result<zbus::Message> {
    let (ours, theirs) = UnixStream::pair().unwrap();
    // As BlueZ's: reads don't wait unless they're told to.
    theirs.set_nonblocking(true).unwrap();
    std::thread::spawn(move || pass_on(ours, link));
    let device = ObjectPath::from_static_str_unchecked(DEVICE_PATH);
    let fd = zbus::zvariant::Fd::from(std::os::fd::OwnedFd::from(theirs));
    let none: HashMap<String, Value<'_>> = HashMap::new();
    conn.call_method(Some(to), path, Some("org.bluez.Profile1"), "NewConnection", &(device, fd, none)).await
}

/// One OBEX packet from here to there.
fn packet(from: &mut dyn Read, to: &mut dyn Write) -> std::io::Result<()> {
    let mut head = [0; 3];
    from.read_exact(&mut head)?;
    let mut rest = vec![0; usize::from(u16::from_be_bytes([head[1], head[2]])) - 3];
    from.read_exact(&mut rest)?;
    to.write_all(&[&head[..], &rest].concat())
}

/// Both ways between a socket and a link in memory. Each question of OBEX has
/// one answer, so one thread does.
fn pass_on(mut socket: UnixStream, mut link: Box<dyn Stream>) {
    while packet(&mut socket, &mut link).is_ok() && packet(&mut link, &mut socket).is_ok() {}
}

fn bluez(bus: &TestBus) -> (Connection, Arc<Core>) {
    let core = Arc::new(Core::default());
    let conn = Builder::address(bus.address.as_str())
        .and_then(|b| b.serve_at("/", zbus::fdo::ObjectManager))
        .and_then(|b| b.serve_at("/org/bluez", Profiles1(core.clone())))
        .and_then(|b| b.serve_at(DEVICE_PATH, Device(core.clone())))
        .and_then(|b| b.name(BLUEZ))
        .and_then(|b| b.build())
        .unwrap();
    (conn, core)
}

#[test]
fn texts_come_through_bluez() {
    let Some(bus) = TestBus::start() else { return };
    let (_conn, core) = bluez(&bus);
    core.phone.gets("Anna", "+1555", &"A long one. ".repeat(300), "20261224T080000");
    let doors = Doors::open_on(&bus.radio().bus, Arc::new(|_| {})).unwrap();
    let (out, inbox) = channel();
    let clock = Clock { unix_ms: Box::new(|| 0), offset_ms: Box::new(|_| 0) };
    let handle = runner::start(doors.reach(), ADDRESS, clock, move |o| {
        let _ = out.send(o);
    })
    .unwrap();
    assert_eq!(inbox.recv_timeout(WITHIN), Ok(Out::State(State::On)));
    assert_eq!(inbox.recv_timeout(WITHIN), Ok(Out::Changed { new: Vec::new() }));
    assert_eq!(handle.store().threads(5)[0].last.body.len(), 3600);
    let (done, went) = channel();
    handle.contacts(move |r| {
        let _ = done.send(r.map(|c| c.len()));
    });
    assert_eq!(went.recv_timeout(WITHIN), Ok(Ok(0)));
    handle.stop();
}

#[test]
fn a_no_an_absence_and_a_stranger_are_told_apart() {
    let Some(bus) = TestBus::start() else { return };
    let (_conn, core) = bluez(&bus);
    let doors = Doors::open_on(&bus.radio().bus, Arc::new(|_| {})).unwrap();
    let mut reach = doors.reach();
    core.phone.how(|h| h.gives_texts = false);
    let mut asks = |address: &str| reach.open(address, Door::Messages).err();
    assert_eq!(asks(ADDRESS), Some(ReachError::NotAllowed));
    core.away.store(true, Ordering::SeqCst);
    assert_eq!(asks(ADDRESS), Some(ReachError::Away));
    assert_eq!(asks("02:00:00:00:00:01"), Some(ReachError::NotPaired));
}

#[test]
fn an_iphone_that_brings_news_is_heard() {
    let Some(bus) = TestBus::start() else { return };
    let (conn, core) = bluez(&bus);
    let (say, said) = channel();
    let say = Mutex::new(say);
    let news: News = Arc::new(move |from| {
        let _ = lock(&say).send(from.map(str::to_owned));
    });
    let _doors = Doors::open_on(&bus.radio().bus, news).unwrap();
    let (to, path, role) = lock(&core.profiles)[&uuid_of(NEWS_UUID16)].clone();
    assert_eq!(role, "server");
    // Here the iPhone asks, and this PC answers.
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut link: Pipe = core.phone.brings_news();
    std::thread::spawn(move || {
        let mut ours = ours;
        while packet(&mut link, &mut ours).is_ok() && packet(&mut ours, &mut link).is_ok() {}
    });
    let device = ObjectPath::from_static_str_unchecked(DEVICE_PATH);
    let fd = zbus::zvariant::Fd::from(std::os::fd::OwnedFd::from(theirs));
    let none: HashMap<String, Value<'_>> = HashMap::new();
    let body = (device, fd, none);
    conn.call_method(Some(to.as_str()), path.as_str(), Some("org.bluez.Profile1"), "NewConnection", &body)
        .unwrap();
    assert_eq!(said.recv_timeout(WITHIN), Ok(Some(ADDRESS.to_owned())));
}
