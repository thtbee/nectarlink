// SPDX-License-Identifier: MPL-2.0
//! Hooks only this crate's own tests build with (the `test-support` feature,
//! which a release build never turns on).

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};
use tokio::sync::oneshot;

/// Keeps a connection on the path it opened on for as long as that path is
/// open and pinned, and once unpinned moves onto another open path.
///
/// Two test nodes on one machine always reach each other directly as well, and
/// iroh's own selector moves a session there from a slow USB or Bluetooth link
/// within seconds, so a test of that link would end up testing the direct path
/// instead (#1220's test did, in every run). Unpinning lets a test start on the
/// link and then watch the session move onto the direct path on demand.
#[derive(Debug)]
pub(crate) struct PinFirstPath {
    pinned: Arc<AtomicBool>,
    first_remote: Mutex<Option<SocketAddr>>,
}

impl PinFirstPath {
    pub(crate) fn new(pinned: Arc<AtomicBool>) -> Self {
        Self { pinned, first_remote: Mutex::new(None) }
    }

    fn remember_first(&self, path: &FourTuple) {
        if let FourTuple::Ip { remote, .. } = path {
            let mut remembered = self.first_remote.lock().unwrap_or_else(|e| e.into_inner());
            if remembered.is_none() {
                *remembered = Some(*remote);
            }
        }
    }
}

impl PathSelector for PinFirstPath {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let current = ctx.current();
        if self.pinned.load(Ordering::Relaxed) {
            let mut first = None;
            for path in ctx.paths() {
                if current.is_some_and(|current| same_path(current, path.network_path())) {
                    self.remember_first(path.network_path());
                    // An empty selection keeps the current one.
                    return PathSelection::none();
                }
                if first.is_none() {
                    first = Some(path);
                }
            }
            let mut selection = PathSelection::none();
            if let Some(path) = first {
                self.remember_first(path.network_path());
                selection.set(&path);
            }
            return selection;
        }

        // Unpinned: prefer any open path other than the first (pinned) one, and
        // stay on it once moved so we don't bounce back to the pinned link.
        let pinned_remote = {
            let mut remembered = self.first_remote.lock().unwrap_or_else(|e| e.into_inner());
            if remembered.is_none()
                && let Some(FourTuple::Ip { remote, .. }) = current
            {
                *remembered = Some(*remote);
            }
            *remembered
        };
        let mut other = None;
        for path in ctx.paths() {
            let is_pinned = pinned_remote.is_some_and(|pinned| {
                matches!(path.network_path(), FourTuple::Ip { remote, .. } if same_addr(*remote, pinned))
            });
            if !is_pinned {
                if current.is_some_and(|current| same_path(current, path.network_path())) {
                    return PathSelection::none();
                }
                if other.is_none() {
                    other = Some(path);
                }
            }
        }
        let mut selection = PathSelection::none();
        if let Some(path) = other {
            selection.set(&path);
        }
        selection
    }
}

/// Whether `a` and `b` are the same path. An IP path is known by its remote
/// address: the local interface can be filled in after the path opened.
fn same_path(a: &FourTuple, b: &FourTuple) -> bool {
    match (a, b) {
        (FourTuple::Ip { remote: a, .. }, FourTuple::Ip { remote: b, .. }) => same_addr(*a, *b),
        _ => a == b,
    }
}

fn same_addr(a: SocketAddr, b: SocketAddr) -> bool {
    a.ip().to_canonical() == b.ip().to_canonical() && a.port() == b.port()
}

/// How a node's last session with a peer ended ([`crate::Node::last_session_end`]),
/// so a test that sees a session end can say why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEnd {
    /// The session's number ([`crate::Node::session_epoch`]).
    pub epoch: u64,
    /// Whether it was still the peer's session when it ended: one replaced
    /// by another isn't.
    pub current: bool,
    /// Who closed the connection, as far as QUIC and this node can tell.
    pub closed_by: ClosedBy,
    /// The close code: the application's, or QUIC's own for a transport error.
    pub code: Option<u64>,
    /// The reason given with the close, or what QUIC says happened.
    pub reason: String,
}

/// Who closed a session's connection ([`SessionEnd::closed_by`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedBy {
    /// This node: it closed the session (the code and reason it gave), or
    /// dropped its connection.
    ThisDevice,
    /// The other device, or its QUIC stack (a reset, a transport error it sent).
    Peer,
    /// Neither: QUIC gave up on it (an idle timeout, a protocol failure seen here).
    Quic,
    /// The connection was still open: the session ended on its own side
    /// (its control stream, its task).
    StillOpen,
}

impl std::fmt::Display for SessionEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = self.code.map_or_else(|| "none".to_owned(), |c| c.to_string());
        write!(
            f,
            "epoch {} ({}) closed by {:?}, code {code}, reason {:?}",
            self.epoch,
            if self.current { "current" } else { "replaced" },
            self.closed_by,
            self.reason
        )
    }
}

/// The last [`SessionEnd`] with each peer.
#[derive(Debug, Default)]
pub(crate) struct SessionEnds(Mutex<HashMap<crate::DeviceId, SessionEnd>>);

impl SessionEnds {
    /// Notes how `ended` ended; `current` as `on_session_end` found it.
    pub(crate) fn record(&self, ended: &crate::session::Session, current: bool) {
        use iroh::endpoint::ConnectionError as E;
        let (closed_by, code, reason) = match ended.conn.close_reason() {
            Some(E::ApplicationClosed(c)) => (
                ClosedBy::Peer,
                Some(c.error_code.into_inner()),
                String::from_utf8_lossy(&c.reason).into_owned(),
            ),
            Some(E::ConnectionClosed(c)) => (
                ClosedBy::Peer,
                Some(u64::from(c.error_code)),
                String::from_utf8_lossy(&c.reason).into_owned(),
            ),
            Some(E::Reset) => (ClosedBy::Peer, None, "reset by peer".to_owned()),
            Some(E::LocallyClosed) => match ended.closed_with() {
                Some((code, reason)) => (ClosedBy::ThisDevice, Some(u64::from(code)), reason),
                None => (ClosedBy::ThisDevice, None, "closed here without a reason".to_owned()),
            },
            Some(other) => (ClosedBy::Quic, None, other.to_string()),
            None => match ended.closed_with() {
                Some((code, reason)) => (ClosedBy::ThisDevice, Some(u64::from(code)), reason),
                None => (ClosedBy::StillOpen, None, "the session ended with its connection open".to_owned()),
            },
        };
        let end = SessionEnd { epoch: ended.epoch, current, closed_by, code, reason };
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(ended.peer, end);
    }

    pub(crate) fn last(&self, peer: &crate::DeviceId) -> Option<SessionEnd> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(peer).cloned()
    }
}

/// Named places in the node's code where a test can stop it ([`crate::Node::hold_at`]).
///
/// Each hold stops the first pass through its place and no other.
#[derive(Debug, Default)]
pub(crate) struct Holds(Mutex<HashMap<String, Held>>);

/// A held place: where to say it was reached, and what lets it go on.
type Held = (oneshot::Sender<()>, oneshot::Receiver<()>);

impl Holds {
    /// Stops here while a test holds `place`, until it lets go.
    pub(crate) async fn pass(&self, place: &str) {
        let held = self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(place);
        if let Some((reached, release)) = held {
            let _ = reached.send(());
            // A dropped hold lets go too.
            let _ = release.await;
        }
    }

    /// [`Self::pass`] in code that isn't async. Needs a multi-thread runtime.
    pub(crate) fn pass_blocking(&self, place: &str) {
        let held = self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(place);
        if let Some((reached, release)) = held {
            let _ = reached.send(());
            let _ = tokio::task::block_in_place(|| release.blocking_recv());
        }
    }

    pub(crate) fn hold(&self, place: &str) -> Hold {
        let (reached_tx, reached) = oneshot::channel();
        let (release, release_rx) = oneshot::channel();
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(place.to_owned(), (reached_tx, release_rx));
        Hold { reached: Some(reached), release: Some(release) }
    }
}

/// A test's hold on one place in the node's code ([`crate::Node::hold_at`]).
/// Dropping it lets the node go on.
#[derive(Debug)]
pub struct Hold {
    reached: Option<oneshot::Receiver<()>>,
    release: Option<oneshot::Sender<()>>,
}

impl Hold {
    /// Waits until the node stops at the place.
    pub async fn reached(&mut self) {
        if let Some(reached) = self.reached.take() {
            let _ = reached.await;
        }
    }

    /// Lets the node go on.
    pub fn release(mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ip_path_is_known_by_its_remote_address() {
        let link: std::net::SocketAddr = "127.0.0.1:4000".parse().unwrap();
        let direct: std::net::SocketAddr = "192.168.1.5:5000".parse().unwrap();
        let opened = FourTuple::Ip { remote: link, local: None };
        let later = FourTuple::Ip { remote: link, local: Some("127.0.0.1".parse().unwrap()) };
        let mapped = FourTuple::Ip { remote: "[::ffff:127.0.0.1]:4000".parse().unwrap(), local: None };
        assert!(same_path(&opened, &later));
        assert!(same_path(&opened, &mapped));
        assert!(!same_path(&opened, &FourTuple::Ip { remote: direct, local: None }));
    }
}
