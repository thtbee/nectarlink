// SPDX-License-Identifier: GPL-3.0-or-later
//! Hooks only this crate's own tests build with (the `test-support` feature,
//! which a release build never turns on).

use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};

/// Keeps a connection on the path it opened on for as long as that path is
/// open, and only then takes another (the first one listed).
///
/// Two test nodes on one machine always reach each other directly as well, and
/// iroh's own selector moves a session there from a slow USB or Bluetooth link
/// within seconds, so a test of that link would end up testing the direct path
/// instead (#1220's test did, in every run).
#[derive(Debug, Default)]
pub(crate) struct PinFirstPath;

impl PathSelector for PinFirstPath {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let current = ctx.current();
        let mut first = None;
        for path in ctx.paths() {
            if current.is_some_and(|current| same_path(current, path.network_path())) {
                // An empty selection keeps the current one.
                return PathSelection::none();
            }
            if first.is_none() {
                first = Some(path);
            }
        }
        let mut selection = PathSelection::none();
        if let Some(path) = first {
            selection.set(&path);
        }
        selection
    }
}

/// Whether `a` and `b` are the same path. An IP path is known by its remote
/// address: the local interface can be filled in after the path opened.
fn same_path(a: &FourTuple, b: &FourTuple) -> bool {
    match (a, b) {
        (FourTuple::Ip { remote: a, .. }, FourTuple::Ip { remote: b, .. }) => a == b,
        _ => a == b,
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
        assert!(same_path(&opened, &later));
        assert!(!same_path(&opened, &FourTuple::Ip { remote: direct, local: None }));
    }
}
