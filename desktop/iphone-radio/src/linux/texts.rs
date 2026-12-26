// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Texts and the phone book on Linux: BlueZ connects a profile of the iPhone's
//! and hands over the socket (`org.bluez.Profile1`). The same way it hands
//! over an iPhone that connects to bring news.

use std::{
    collections::HashMap,
    os::unix::net::UnixStream,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

use nectarlink_iphone_texts::{ANSWER_WITHIN, Door, NEWS_UUID16, Reach, ReachError, Stream};
use zbus::{
    blocking::Connection,
    zvariant::{ObjectPath, OwnedFd, OwnedObjectPath, OwnedValue, Value},
};

use super::{ANSWER_WITHIN as BLUEZ_WITHIN, BLUEZ, Bus, DEVICE, SystemRadio, flag, kind, objects, string};
use crate::texts::{News, listen_to, uuid};

const PROFILES: &str = "org.bluez.ProfileManager1";
const NEWS_PATH: &str = "/app/nectarlink/iphone_news";
/// How long BlueZ may take to hand over a socket after it said it's connected.
const HANDS_OVER_WITHIN: Duration = Duration::from_secs(5);

const fn path_of(door: Door) -> &'static str {
    match door {
        Door::Messages => "/app/nectarlink/iphone_texts",
        Door::PhoneBook => "/app/nectarlink/iphone_book",
    }
}

fn uuid_of(short: u16) -> String {
    nectarlink_iphone_bt::uuid_text(uuid(short))
}

/// Sockets on their way from BlueZ to whoever asked for them.
type Waiting = Arc<Mutex<Option<(String, Sender<UnixStream>)>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A socket BlueZ gives is like any other, except that it may not wait.
fn stream(fd: OwnedFd, answers_within: Option<Duration>) -> std::io::Result<UnixStream> {
    let stream = UnixStream::from(std::os::fd::OwnedFd::from(fd));
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(answers_within)?;
    stream.set_write_timeout(Some(ANSWER_WITHIN))?;
    Ok(stream)
}

/// One of the iPhone's services this PC may open.
struct Outgoing(Waiting);

#[zbus::interface(name = "org.bluez.Profile1")]
impl Outgoing {
    fn release(&self) {}

    fn new_connection(&self, device: OwnedObjectPath, fd: OwnedFd, _properties: HashMap<String, OwnedValue>) {
        // One nobody waits for any more is closed.
        if let Some((_, to)) = lock(&self.0).take_if(|(wanted, _)| wanted == device.as_str())
            && let Ok(stream) = stream(fd, Some(ANSWER_WITHIN))
        {
            let _ = to.send(stream);
        }
    }

    fn request_disconnection(&self, _device: OwnedObjectPath) {}
}

/// What an iPhone connects to when a text comes.
struct Incoming(News);

#[zbus::interface(name = "org.bluez.Profile1")]
impl Incoming {
    fn release(&self) {}

    fn new_connection(&self, device: OwnedObjectPath, fd: OwnedFd, _properties: HashMap<String, OwnedValue>) {
        // Between news it says nothing, for days.
        if let Ok(stream) = stream(fd, None) {
            listen_to(Box::new(stream), crate::doorbell::address(device.as_str()), self.0.clone());
        }
    }

    fn request_disconnection(&self, _device: OwnedObjectPath) {}
}

struct Shared {
    conn: Connection,
    /// By door: one is opened at a time.
    waiting: [Waiting; 2],
    /// The BlueZ that has the profiles, by its bus name.
    registered: Mutex<Option<String>>,
    opening: Mutex<()>,
}

/// The way to iPhones, and the service they bring news to.
pub struct Doors(Arc<Shared>);

impl std::fmt::Debug for Doors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Doors")
    }
}

impl Doors {
    /// Without the service, new texts are found by their notifications.
    pub fn open(news: News) -> Result<Doors, String> {
        Doors::open_on(&SystemRadio::new().bus, news)
    }

    pub(super) fn open_on(bus: &Bus, news: News) -> Result<Doors, String> {
        let waiting: [Waiting; 2] = Default::default();
        let conn = bus()
            .map(|b| b.method_timeout(BLUEZ_WITHIN))
            .and_then(|b| b.serve_at(path_of(Door::Messages), Outgoing(waiting[0].clone())))
            .and_then(|b| b.serve_at(path_of(Door::PhoneBook), Outgoing(waiting[1].clone())))
            .and_then(|b| b.serve_at(NEWS_PATH, Incoming(news)))
            .and_then(|b| b.build())
            .map_err(|e| kind(&e))?;
        let shared =
            Arc::new(Shared { conn, waiting, registered: Mutex::default(), opening: Mutex::default() });
        // So an iPhone finds the service before this PC first calls it.
        shared.register();
        Ok(Doors(shared))
    }

    pub fn reach(&self) -> Box<dyn Reach> {
        Box::new(Profiles(self.0.clone()))
    }
}

impl Drop for Doors {
    fn drop(&mut self) {
        // BlueZ forgets the profiles with the connection.
        let _ = self.0.conn.clone().close();
    }
}

impl Shared {
    /// Gives BlueZ the profiles, unless the one that runs now has them.
    fn register(&self) -> bool {
        let Some(bluez) = super::doorbell::owner(&self.conn) else { return false };
        let mut registered = lock(&self.registered);
        if registered.as_deref() == Some(bluez.as_str()) {
            return true;
        }
        let give = |path: &'static str, short: u16, role: &str| {
            let options: HashMap<&str, Value<'_>> = HashMap::from([
                ("Name", Value::from("NectarLink")),
                ("Role", Value::from(role)),
                ("RequireAuthentication", Value::from(true)),
                ("AutoConnect", Value::from(false)),
            ]);
            let path = ObjectPath::from_static_str_unchecked(path);
            let body = (path, uuid_of(short), options);
            let given =
                self.conn.call_method(Some(BLUEZ), "/org/bluez", Some(PROFILES), "RegisterProfile", &body);
            if let Err(e) = &given {
                tracing::info!(error = %kind(e), short, "BlueZ didn't take a profile for iPhones");
            }
            given.is_ok()
        };
        // The system's own OBEX service may have the news already.
        give(NEWS_PATH, NEWS_UUID16, "server");
        let done = [Door::Messages, Door::PhoneBook]
            .map(|door| give(path_of(door), door.uuid16(), "client"))
            .contains(&true);
        *registered = done.then_some(bluez);
        done
    }
}

struct Profiles(Arc<Shared>);

impl Reach for Profiles {
    fn open(&mut self, address: &str, door: Door) -> Result<Box<dyn Stream>, ReachError> {
        let shared = &self.0;
        let all = objects(&shared.conn).ok_or(ReachError::Away)?;
        let device = all.iter().find(|(_, i)| {
            i.get(DEVICE).is_some_and(|d| {
                string(d, "Address").eq_ignore_ascii_case(address) && flag(d, "Paired").unwrap_or(false)
            })
        });
        let device = device.map(|(path, _)| path.clone()).ok_or(ReachError::NotPaired)?;
        let _turn = lock(&shared.opening);
        if !shared.register() {
            return Err(ReachError::Failed("BlueZ has no profile of ours".into()));
        }
        let waiting = &shared.waiting[usize::from(door == Door::PhoneBook)];
        let (to, socket): (_, Receiver<UnixStream>) = channel();
        *lock(waiting) = Some((device.to_string(), to));
        let body = (uuid_of(door.uuid16()),);
        let connected = shared.conn.call_method(Some(BLUEZ), &device, Some(DEVICE), "ConnectProfile", &body);
        let socket = match connected {
            Ok(_) => socket.recv_timeout(HANDS_OVER_WITHIN).map_err(|_| ReachError::Away),
            Err(e) => Err(why(&e)),
        };
        *lock(waiting) = None;
        Ok(Box::new(socket?))
    }
}

fn why(error: &zbus::Error) -> ReachError {
    let zbus::Error::MethodError(name, words, _) = error else { return ReachError::Failed(kind(error)) };
    let words = words.as_deref().unwrap_or_default();
    match name.as_str().strip_prefix("org.bluez.Error.") {
        // The iPhone doesn't have it for this PC.
        Some("NotAvailable" | "NotSupported" | "DoesNotExist") => ReachError::NotAllowed,
        Some(_) if words.contains("profile-unavailable") || words.contains("refused") => {
            ReachError::NotAllowed
        }
        Some(_) => ReachError::Away,
        None if name.as_str() == "org.freedesktop.DBus.Error.UnknownObject" => ReachError::NotPaired,
        None => ReachError::Failed(name.to_string()),
    }
}

#[cfg(test)]
mod tests;
