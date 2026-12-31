// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! D-Bus for code that waits for its answers. zbus is async only, so the
//! threads here that ask the bus something and wait go through these.
//!
//! All of it runs on the runtime behind `zbus::block_on`, which keeps threads
//! of its own (zbus's `tokio-multithread` feature): what a connection serves
//! is answered, and what it listens for arrives, while nobody waits. None of
//! it may be called on a Tokio worker; see [`super::non_tokio`].

use std::{future::poll_fn, pin::Pin};

use serde::Serialize;
use zbus::{
    AsyncDrop, DynamicType, Error, MatchRule, Message, MessageStream, ObjectPath, Result, Type,
    export::futures_core::Stream,
    fdo::DBusProxy,
    names::{BusName, InterfaceName, MemberName, WellKnownName},
    proxy::SignalStream,
    wire::DynamicDeserialize,
};

/// A connection to a bus. Clones share it; it closes with the last one.
#[derive(Debug, Clone)]
pub struct Connection(zbus::Connection);

impl From<zbus::Connection> for Connection {
    fn from(conn: zbus::Connection) -> Self {
        Self(conn)
    }
}

impl Connection {
    /// Connects as `builder` says.
    pub fn open(builder: zbus::connection::Builder<'_>) -> Result<Self> {
        zbus::block_on(builder.build()).map(Self)
    }

    /// The async connection behind this one.
    pub fn inner(&self) -> &zbus::Connection {
        &self.0
    }

    /// Calls a method and waits for the answer.
    pub fn call_method<'d, 'p, 'i, 'm, D, P, I, M, B>(
        &self,
        destination: Option<D>,
        path: P,
        interface: Option<I>,
        method: M,
        body: &B,
    ) -> Result<Message>
    where
        D: TryInto<BusName<'d>>,
        P: TryInto<ObjectPath<'p>>,
        I: TryInto<InterfaceName<'i>>,
        M: TryInto<MemberName<'m>>,
        D::Error: Into<Error>,
        P::Error: Into<Error>,
        I::Error: Into<Error>,
        M::Error: Into<Error>,
        B: Serialize + DynamicType,
    {
        zbus::block_on(self.0.call_method(destination, path, interface, method, body))
    }

    /// Sends a signal, to everyone without a `destination`.
    pub fn emit_signal<'d, 'p, 'i, 'm, D, P, I, M, B>(
        &self,
        destination: Option<D>,
        path: P,
        interface: I,
        signal: M,
        body: &B,
    ) -> Result<()>
    where
        D: TryInto<BusName<'d>>,
        P: TryInto<ObjectPath<'p>>,
        I: TryInto<InterfaceName<'i>>,
        M: TryInto<MemberName<'m>>,
        D::Error: Into<Error>,
        P::Error: Into<Error>,
        I::Error: Into<Error>,
        M::Error: Into<Error>,
        B: Serialize + DynamicType,
    {
        zbus::block_on(self.0.emit_signal(destination, path, interface, signal, body))
    }

    /// Takes the well-known `name`.
    pub fn request_name<'w, W>(&self, name: W) -> Result<()>
    where
        W: TryInto<WellKnownName<'w>>,
        W::Error: Into<Error>,
    {
        zbus::block_on(self.0.request_name(name))
    }

    /// Gives up the well-known `name`. False when it wasn't this connection's.
    pub fn release_name<'w, W>(&self, name: W) -> Result<bool>
    where
        W: TryInto<WellKnownName<'w>>,
        W::Error: Into<Error>,
    {
        zbus::block_on(self.0.release_name(name))
    }

    /// Asks the bus for the messages `rule` matches, for [`Self::messages`].
    pub fn add_match_rule(&self, rule: MatchRule<'_>) -> Result<()> {
        zbus::block_on(async {
            DBusProxy::new(&self.0).await?.add_match_rule(rule).await.map_err(Error::from)
        })
    }

    /// Every message that arrives from now on. Taken without a pause: what
    /// nobody takes holds up the whole connection.
    pub fn messages(&self) -> Waiting<MessageStream> {
        Waiting::new(MessageStream::from(&self.0))
    }

    /// The messages `rule` matches, from now on.
    pub fn matching(&self, rule: MatchRule<'_>) -> Result<Waiting<MessageStream>> {
        zbus::block_on(MessageStream::for_match_rule(rule, &self.0, None)).map(Waiting::new)
    }

    /// Closes the connection, for its clones too.
    pub fn close(self) -> Result<()> {
        zbus::block_on(self.0.close())
    }
}

/// A stream as an iterator that waits for each item. It ends when the
/// connection does, and takes its match rules off the bus when dropped.
#[derive(Debug)]
pub struct Waiting<S: AsyncDrop>(Option<S>);

impl<S: AsyncDrop> Waiting<S> {
    pub fn new(stream: S) -> Self {
        Self(Some(stream))
    }
}

impl<S: AsyncDrop + Stream + Unpin> Iterator for Waiting<S> {
    type Item = S::Item;

    fn next(&mut self) -> Option<S::Item> {
        let stream = self.0.as_mut()?;
        zbus::block_on(poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)))
    }
}

impl<S: AsyncDrop> Drop for Waiting<S> {
    fn drop(&mut self) {
        if let Some(stream) = self.0.take() {
            zbus::block_on(stream.async_drop());
        }
    }
}

/// An interface of an object on the bus.
#[derive(Debug)]
pub struct Proxy<'a>(zbus::Proxy<'a>);

impl<'a> Proxy<'a> {
    pub fn new(conn: &Connection, destination: &'a str, path: &'a str, interface: &'a str) -> Result<Self> {
        zbus::block_on(zbus::Proxy::new(&conn.0, destination, path, interface)).map(Self)
    }

    /// Calls a method and waits for the answer's message.
    pub fn call_method<B>(&self, method: &str, body: &B) -> Result<Message>
    where
        B: Serialize + DynamicType,
    {
        zbus::block_on(self.0.call_method(method, body))
    }

    /// Calls a method and waits for what it returns.
    pub fn call<B, R>(&self, method: &str, body: &B) -> Result<R>
    where
        B: Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d>,
    {
        zbus::block_on(self.0.call(method, body))
    }

    pub fn get_property<T>(&self, name: &str) -> Result<T>
    where
        T: serde::de::DeserializeOwned + Type,
    {
        zbus::block_on(self.0.get_property(name))
    }

    /// The `signal`s of this object from now on, from its owner only.
    pub fn receive_signal(&self, signal: &'static str) -> Result<Waiting<SignalStream<'static>>> {
        zbus::block_on(self.0.receive_signal(signal)).map(Waiting::new)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        os::unix::net::{UnixListener, UnixStream},
        time::Duration,
    };

    use zbus::{message::PrimaryHeader, wire::LE};

    use super::*;

    const BUS: &str = "org.freedesktop.DBus";

    /// A signal with a header field (200) and a flag (0x80) that D-Bus doesn't
    /// define. Any program may send one, and a bus may pass it on.
    fn signal_with_unknown_parts() -> Vec<u8> {
        let signal = Message::signal("/", "org.example.Test", "Ping").sender(":1.9").endian(LE).build(&());
        // Without a body it ends on 8 bytes, where the next field starts.
        let mut bytes = signal.unwrap().data().to_vec();
        assert_eq!(bytes.len() % 8, 0);
        bytes[2] |= 0x80;
        // The field: its code, then a variant that holds the string "hi".
        bytes.extend_from_slice(&[200, 1, b's', 0, 2, 0, 0, 0, b'h', b'i', 0]);
        let fields = u32::try_from(bytes.len() - 16).unwrap();
        bytes[12..16].copy_from_slice(&fields.to_le_bytes());
        bytes.resize(bytes.len().next_multiple_of(8), 0);
        bytes
    }

    fn read_message(from: &mut impl Read) -> Option<Message> {
        let mut bytes = vec![0; 16];
        from.read_exact(&mut bytes).ok()?;
        let (_, len) = PrimaryHeader::parse_with_len(&bytes).unwrap();
        bytes.resize(len, 0);
        from.read_exact(&mut bytes[16..]).ok()?;
        Some(Message::from_parts(bytes, &mut Vec::new()).unwrap())
    }

    /// A bus for one program, which sends it [`signal_with_unknown_parts`]
    /// before each answer. `dbus-daemon` passes no such message on.
    fn serve(stream: UnixStream) {
        let mut to = stream.try_clone().unwrap();
        let mut from = BufReader::new(stream);
        let mut line = String::new();
        while !line.ends_with("BEGIN\r\n") {
            line.clear();
            assert_ne!(from.read_line(&mut line).unwrap(), 0, "it left during the handshake");
            if line.contains("AUTH ") {
                to.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n").unwrap();
            } else if line.starts_with("NEGOTIATE_UNIX_FD") {
                to.write_all(b"AGREE_UNIX_FD\r\n").unwrap();
            }
        }
        while let Some(call) = read_message(&mut from) {
            let header = call.header();
            let hello = header.member().is_some_and(|m| m.as_str() == "Hello");
            if !hello {
                to.write_all(&signal_with_unknown_parts()).unwrap();
            }
            let answer = Message::method_return(&header).sender(BUS);
            let answer = answer.build(&if hello { ":1.1" } else { "answer" }).unwrap();
            to.write_all(answer.data()).unwrap();
        }
    }

    /// RUSTSEC-2026-0724: zbus before 6.9 stopped reading at such a message.
    #[test]
    fn a_message_with_unknown_header_parts_doesnt_end_the_connection() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("bus");
        let listener = UnixListener::bind(&socket).unwrap();
        let bus = std::thread::spawn(move || serve(listener.accept().unwrap().0));

        let address = format!("unix:path={}", socket.display());
        let builder = zbus::connection::Builder::address(address.as_str());
        let conn = Connection::open(builder.method_timeout(Duration::from_secs(5))).unwrap();
        for _ in 0..2 {
            let reply = conn.call_method(Some(BUS), "/", Some(BUS), "GetId", &()).unwrap();
            assert_eq!(reply.body().deserialize::<String>().unwrap(), "answer");
        }
        conn.close().unwrap();
        bus.join().unwrap();
    }
}
