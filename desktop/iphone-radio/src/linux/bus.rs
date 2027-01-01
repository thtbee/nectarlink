// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! D-Bus for the threads here, which wait for its answers. zbus is async only:
//! all of it runs on the runtime behind `zbus::block_on`, whose own threads
//! answer for what a connection serves and take in what arrives while nobody
//! waits. None of it may be called on a Tokio worker. The app has the same for
//! the rest of the desktop (`desktop/app/src/linux/dbus.rs`).

use std::{future::poll_fn, num::NonZeroUsize, pin::Pin};

use serde::Serialize;
use zbus::{
    AsyncDrop, DBusError as _, DynamicType, Error, MatchRule, Message, MessageStream, ObjectPath, Result,
    connection::Builder,
    export::futures_core::Stream,
    names::{BusName, InterfaceName, MemberName},
};

/// A connection to a bus. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Connection(zbus::Connection);

impl Connection {
    pub(crate) fn open(builder: Builder<'_>) -> Result<Connection> {
        zbus::block_on(builder.build()).map(Connection)
    }

    /// Calls a method and waits for the answer.
    pub(crate) fn call_method<'d, 'p, 'i, 'm, D, P, I, M, B>(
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
    pub(crate) fn emit_signal<'d, 'p, 'i, 'm, D, P, I, M, B>(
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

    /// The messages `rule` matches, from now on. `room` of them wait for whoever takes them;
    /// more hold up the whole connection, and with it an answer that's waited for.
    pub(crate) fn matching(&self, rule: MatchRule<'_>, room: usize) -> Result<Matching> {
        let room = NonZeroUsize::new(room);
        zbus::block_on(MessageStream::for_match_rule(rule, &self.0, room)).map(|s| Matching(Some(s)))
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.0.is_closed()
    }

    /// Closes the connection, for its clones too.
    pub(crate) fn close(self) -> Result<()> {
        zbus::block_on(self.0.close())
    }

    /// Serves `object` at `path` on a connection that's open already.
    #[cfg(test)]
    pub(crate) fn serve_at<I: zbus::object_server::Interface>(&self, path: &str, object: I) {
        zbus::block_on(self.0.object_server().at(path, object)).unwrap();
    }
}

/// Messages as an iterator that waits for each. It ends when the connection does.
pub(crate) struct Matching(Option<MessageStream>);

impl Iterator for Matching {
    type Item = Result<Message>;

    fn next(&mut self) -> Option<Self::Item> {
        let stream = self.0.as_mut()?;
        zbus::block_on(poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)))
    }
}

impl Drop for Matching {
    fn drop(&mut self) {
        // Takes the rule off the bus.
        if let Some(stream) = self.0.take() {
            zbus::block_on(stream.async_drop());
        }
    }
}

/// The name of the error a method answered with, and its words. `None` for anything else, as
/// when the connection is gone. zbus keeps D-Bus's own errors apart from everyone else's.
pub(crate) fn answered(error: &Error) -> Option<(String, Option<String>)> {
    match error {
        Error::MethodError(name, words, _) => Some((name.to_string(), words.clone())),
        Error::FDO(error) => match &**error {
            zbus::fdo::Error::ZBus(_) => None,
            error => Some((error.name().to_string(), error.description().map(str::to_owned))),
        },
        _ => None,
    }
}
