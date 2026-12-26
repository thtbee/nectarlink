// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Calls on Linux. BlueZ connects the iPhone as a phone (the Hands-Free
//! Profile), PipeWire plays the call and is its microphone, and says over the
//! session's D-Bus which calls there are.
//!
//! Whatever PipeWire says, everything is read again: there are never more than
//! a few calls, and nothing can be missed that way.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

use zbus::{
    blocking::{Connection, MessageIterator, connection::Builder},
    zvariant::OwnedObjectPath,
};

use super::{BLUEZ, Bus, DEVICE, OBJECTS, Objects, flag, kind, objects, string};
use crate::calls::{Act, Call, Failed, Heard, Line, Phone, Stage, Tell};

const TELEPHONY: &str = "org.pipewire.Telephony";
const TELEPHONY_PATH: &str = "/org/pipewire/Telephony";
const GATEWAY: &str = "org.pipewire.Telephony.AudioGateway1";
const CALL: &str = "org.pipewire.Telephony.Call1";
/// A phone, as the Hands-Free Profile calls it: the audio gateway.
const PHONE_UUID: &str = "0000111f-0000-1000-8000-00805f9b34fb";

/// How long the iPhone may take for an answer; dialing takes longest.
const ANSWER_WITHIN: Duration = Duration::from_secs(20);
/// How long BlueZ may take to connect.
const CONNECT_WITHIN: Duration = Duration::from_secs(40);
/// How often an iPhone that is there, but not as a phone, is asked again.
const AGAIN: [Duration; 4] =
    [Duration::from_secs(10), Duration::from_secs(30), Duration::from_secs(60), Duration::from_secs(5 * 60)];
/// Changes come in groups: read once for all of them.
const SETTLES: Duration = Duration::from_millis(40);

/// Connects the iPhone at `address` as a phone, now and whenever it's back.
pub fn start(address: &str, tell: Tell) -> Result<Box<dyn Phone>, String> {
    start_on(&(Arc::new(Builder::session) as Bus), &(Arc::new(Builder::system) as Bus), address, tell)
        .map(|phone| Box::new(phone) as Box<dyn Phone>)
}

pub(super) fn start_on(
    session: &Bus,
    system: &Bus,
    address: &str,
    mut tell: Tell,
) -> Result<LinuxPhone, String> {
    let sound = session()
        .and_then(|b| b.method_timeout(ANSWER_WITHIN).build())
        .map_err(|e| format!("no session bus: {}", kind(&e)))?;
    let bluez = system()
        .and_then(|b| b.method_timeout(CONNECT_WITHIN).build())
        .map_err(|e| format!("no system bus: {}", kind(&e)))?;
    let (poke, pokes) = channel();
    listen(&sound, Some(TELEPHONY), &poke)?;
    // The service itself comes and goes with PipeWire.
    listen(&sound, None, &poke)?;
    listen(&bluez, Some(BLUEZ), &poke)?;
    let shared = Arc::new(Shared { sound, bluez, address: address.to_uppercase(), poke: Mutex::new(poke) });
    let watched = shared.clone();
    std::thread::Builder::new()
        .name("iphone-calls".into())
        .spawn(move || watched.watch(&pokes, &mut tell))
        .map_err(|e| e.to_string())?;
    Ok(LinuxPhone(shared))
}

/// What [`Shared::watch`] waits for.
enum Poke {
    Changed,
    /// Connect the iPhone now, however long ago it was tried.
    Retry,
    End,
}

/// Pokes at every signal of `sender`, or when a name on the bus changes hands.
fn listen(conn: &Connection, sender: Option<&'static str>, poke: &Sender<Poke>) -> Result<(), String> {
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal);
    let rule = match sender {
        Some(sender) => rule.sender(sender),
        None => rule
            .sender("org.freedesktop.DBus")
            .and_then(|r| r.member("NameOwnerChanged"))
            .and_then(|r| r.arg(0, TELEPHONY)),
    };
    let signals = rule.and_then(|r| MessageIterator::for_match_rule(r.build(), conn, Some(256)));
    let signals = signals.map_err(|e| kind(&e))?;
    let poke = poke.clone();
    // Ends with the connection.
    std::thread::Builder::new()
        .name("iphone-calls-bus".into())
        .spawn(move || {
            for message in signals {
                if message.is_err() || poke.send(Poke::Changed).is_err() {
                    return;
                }
            }
        })
        .map(drop)
        .map_err(|e| e.to_string())
}

struct Shared {
    sound: Connection,
    bluez: Connection,
    /// In capitals, as both services write it.
    address: String,
    poke: Mutex<Sender<Poke>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What an object manager of PipeWire's has. `None` where there's none.
fn managed(conn: &Connection, path: &str) -> Option<Objects> {
    conn.call_method(Some(TELEPHONY), path, Some(OBJECTS), "GetManagedObjects", &())
        .and_then(|r| r.body().deserialize::<Objects>())
        .ok()
}

impl Shared {
    fn has_service(&self) -> bool {
        self.sound
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(TELEPHONY,),
            )
            .and_then(|r| r.body().deserialize::<bool>())
            .unwrap_or(false)
    }

    /// The iPhone among the phones PipeWire has.
    fn gateway(&self) -> Option<OwnedObjectPath> {
        let phones = managed(&self.sound, TELEPHONY_PATH)?;
        let ours = |i: &HashMap<String, super::Properties>| {
            i.get(GATEWAY).is_some_and(|p| string(p, "Address").eq_ignore_ascii_case(&self.address))
        };
        phones.into_iter().find(|(_, i)| ours(i)).map(|(path, _)| path)
    }

    fn look(&self) -> (Line, Vec<Call>) {
        if !self.has_service() {
            return (Line::NoService, Vec::new());
        }
        let Some(gateway) = self.gateway() else { return (Line::Away, Vec::new()) };
        let calls = managed(&self.sound, gateway.as_str()).unwrap_or_default();
        let mut calls: Vec<Call> = calls.iter().filter_map(|(path, i)| call(path, i.get(CALL)?)).collect();
        calls.sort_by(|a, b| a.id.cmp(&b.id));
        (Line::On, calls)
    }

    /// Whether BlueZ has the iPhone connected some way, and where.
    fn device(&self) -> Option<(OwnedObjectPath, bool)> {
        let all = objects(&self.bluez)?;
        all.into_iter().find_map(|(path, i)| {
            let device = i.get(DEVICE)?;
            let ours = string(device, "Address").eq_ignore_ascii_case(&self.address)
                && flag(device, "Paired").unwrap_or(false);
            ours.then(|| (path, flag(device, "Connected").unwrap_or(false)))
        })
    }

    /// Asks BlueZ to connect the iPhone as a phone.
    fn connect(&self, device: &OwnedObjectPath) {
        let asked =
            self.bluez.call_method(Some(BLUEZ), device, Some(DEVICE), "ConnectProfile", &(PHONE_UUID,));
        if let Err(e) = asked {
            tracing::debug!(error = %kind(&e), "an iPhone didn't connect as a phone");
        }
    }

    fn watch(&self, pokes: &Receiver<Poke>, tell: &mut Tell) {
        let mut before: (Option<Line>, Vec<Call>) = (None, Vec::new());
        let mut tries = 0;
        let mut next = Instant::now();
        loop {
            let (line, calls) = self.look();
            // Without the line its calls are over first.
            if before.0 != Some(line) && line == Line::On {
                tell(Heard::Line(line));
            }
            if before.1 != calls {
                tell(Heard::Calls(calls.clone()));
            }
            if before.0 != Some(line) && line != Line::On {
                tell(Heard::Line(line));
            }
            before = (Some(line), calls);
            if line == Line::On {
                tries = 0;
                next = Instant::now();
            }
            // In reach, but not as a phone: ask, ever more rarely. One that isn't
            // there connects by itself or shows up with BlueZ first.
            if line == Line::Away && Instant::now() >= next {
                match self.device() {
                    Some((device, true)) => {
                        next = Instant::now() + AGAIN[tries.min(AGAIN.len() - 1)];
                        tries += 1;
                        self.connect(&device);
                    }
                    _ => next = Instant::now() + AGAIN[0],
                }
            }
            let wait = if line == Line::Away {
                next.saturating_duration_since(Instant::now())
            } else {
                Duration::from_secs(3600)
            };
            match pokes.recv_timeout(wait) {
                Ok(Poke::End) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Poke::Retry) => (tries, next) = (0, Instant::now()),
                Ok(Poke::Changed) => {
                    std::thread::sleep(SETTLES);
                    for poke in pokes.try_iter() {
                        match poke {
                            Poke::End => return,
                            Poke::Retry => (tries, next) = (0, Instant::now()),
                            Poke::Changed => {}
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

fn call(path: &OwnedObjectPath, props: &super::Properties) -> Option<Call> {
    let stage = match string(props, "State").as_str() {
        "incoming" | "waiting" => Stage::Ringing,
        "dialing" | "alerting" => Stage::Calling,
        "active" => Stage::Active,
        "held" => Stage::Held,
        // "disconnected": over, and about to go.
        _ => return None,
    };
    let number = string(props, "LineIdentification");
    Some(Call {
        id: path.to_string(),
        stage,
        number: if number == "withheld" { String::new() } else { number },
        name: string(props, "Name"),
    })
}

pub(super) struct LinuxPhone(Arc<Shared>);

/// What PipeWire dials: `[0-9+*#,ABCD]{1,80}`, without what people write in between.
fn dialable(number: &str) -> Option<String> {
    let number: String =
        number.chars().filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '/' | '.' | '\u{A0}')).collect();
    let ok = |c: char| c.is_ascii_digit() || matches!(c, '+' | '*' | '#' | ',');
    ((1..=80).contains(&number.len()) && number.chars().all(ok)).then_some(number)
}

impl Phone for LinuxPhone {
    fn act(&self, act: &Act) -> Result<(), Failed> {
        let gateway = self.0.gateway().ok_or(Failed::Away)?;
        let sound = &self.0.sound;
        // A call of this iPhone's only, whatever the ID says.
        let ours =
            |id: &str| super::is_under(id, gateway.as_str()).then(|| OwnedObjectPath::try_from(id).ok());
        let on_call = |id: &str, method: &str| {
            let call = ours(id).flatten().ok_or(Failed::NotNow)?;
            sound.call_method(Some(TELEPHONY), &call, Some(CALL), method, &()).map(drop).map_err(failed)
        };
        let on_line = |method: &str, text: &str| {
            sound
                .call_method(Some(TELEPHONY), &gateway, Some(GATEWAY), method, &(text,))
                .map(drop)
                .map_err(failed)
        };
        let on_line0 = |method: &str| {
            sound.call_method(Some(TELEPHONY), &gateway, Some(GATEWAY), method, &()).map(drop).map_err(failed)
        };
        match act {
            Act::Answer(id) => {
                let calls = managed(sound, gateway.as_str()).unwrap_or_default();
                let state = calls.iter().find(|(path, _)| path.as_str() == id);
                let state = state.and_then(|(_, i)| i.get(CALL)).map(|p| string(p, "State"));
                // One that waits while another goes on: that one is held for it.
                if state.as_deref() == Some("waiting") {
                    on_line0("HoldAndAnswer")
                } else {
                    on_call(id, "Answer")
                }
            }
            Act::HangUp(id) => on_call(id, "Hangup"),
            Act::Dial(number) => on_line("Dial", &dialable(number).ok_or(Failed::NotNow)?),
            Act::Tones(tones) => on_line("SendTones", tones),
            Act::Swap => on_line0("SwapCalls"),
        }
    }

    fn retry(&self) {
        let _ = lock(&self.0.poke).send(Poke::Retry);
    }

    fn let_go(&self) {
        // First, or it would be asked to come back.
        let _ = lock(&self.0.poke).send(Poke::End);
        let Some((device, _)) = self.0.device() else { return };
        let bluez = &self.0.bluez;
        let gone = bluez.call_method(Some(BLUEZ), &device, Some(DEVICE), "DisconnectProfile", &(PHONE_UUID,));
        if let Err(e) = gone {
            tracing::debug!(error = %kind(&e), "an iPhone stays connected as a phone");
        }
    }
}

impl Drop for LinuxPhone {
    fn drop(&mut self) {
        let _ = lock(&self.0.poke).send(Poke::End);
        // The iPhone stays connected: its music or texts may use the same link.
        let _ = self.0.sound.clone().close();
        let _ = self.0.bluez.clone().close();
    }
}

fn failed(error: zbus::Error) -> Failed {
    let zbus::Error::MethodError(name, ..) = &error else { return Failed::Away };
    tracing::debug!(error = %name.as_str(), "an iPhone didn't do something on a call");
    match name.as_str().rsplit('.').next() {
        Some("InvalidState" | "InvalidFormat" | "InvalidArgs" | "InProgress") => Failed::NotNow,
        Some("UnknownObject" | "ServiceUnknown") => Failed::Away,
        _ => Failed::Refused,
    }
}

#[cfg(test)]
mod tests;
