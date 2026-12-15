// SPDX-License-Identifier: MPL-2.0
//! Hooks only this crate's own tests build with (the `test-support` feature,
//! which a release build never turns on).

use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};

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
