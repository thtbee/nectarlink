// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Pairing`: drives the pairing screen. Shows a QR code that refreshes
//! itself until a phone pairs, lists nearby devices for code pairing, and
//! handles the 6-digit code check.

use std::{
    pin::Pin,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QHash, QHashPair_QString_QVariant, QList, QString, QVariant};
use nectarlink_core::{DeviceId, DeviceKind, PairingFailure};

use crate::{
    core_host, qr,
    state::{Changes, PairingView},
};

/// Matches the core's pairing window (PAIRING_TTL).
const QR_LIFETIME: Duration = Duration::from_secs(5 * 60);

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// "idle", "starting", "hosting", "connecting", "comparing",
        /// "confirmed", "paired" or "failed".
        #[qproperty(QString, state)]
        /// The QR code as an SVG path over a `qrSize`×`qrSize` grid.
        #[qproperty(QString, qr_path)]
        #[qproperty(i32, qr_size)]
        /// When the QR code expires (ms since the epoch); it refreshes itself.
        #[qproperty(f64, expires_at)]
        /// The 6-digit code to compare, and the device it's shared with.
        #[qproperty(QString, code)]
        #[qproperty(QString, peer_name)]
        /// What that device says it is: "phone" (or a tablet), "pc" or "".
        #[qproperty(QString, peer_kind)]
        /// The device asking to pair by comparing codes while the QR code
        /// shows ("" when none).
        #[qproperty(QString, ask_name)]
        #[qproperty(bool, asking)]
        /// Why pairing failed: "rejected", "declined", "expired",
        /// "unreachable", "not_pairing" or "other".
        #[qproperty(QString, failure)]
        /// What this PC knows keeps a phone from reaching it: "network",
        /// "firewall", "public", "elsewhere" or "". Read by `checkReach`.
        #[qproperty(QString, blocker)]
        /// The name of a VPN that's up on this PC, or "".
        #[qproperty(QString, vpn)]
        /// With "public": the network `makePrivate` is about, or "" where that's not known.
        #[qproperty(QString, public_network)]
        /// Looking, or waiting for the fix.
        #[qproperty(bool, reach_busy)]
        /// Devices nearby in pairing mode: `[{ id, name }]`.
        #[qproperty(QList_QVariant, nearby)]
        type Pairing = super::PairingRust;

        /// Shows a QR code (and accepts nearby pairing) until cancelled.
        #[qinvokable]
        fn start(self: Pin<&mut Pairing>);
        /// Pairs with a nearby device that shows its pairing screen.
        #[qinvokable]
        fn pair_nearby(self: Pin<&mut Pairing>, device: &QString);
        /// Shows the code of the device that asks to pair.
        #[qinvokable]
        fn compare_ask(self: Pin<&mut Pairing>);
        /// Turns down the device that asks to pair; the QR code stays.
        #[qinvokable]
        fn ignore_ask(self: Pin<&mut Pairing>);
        /// Answers the code comparison.
        #[qinvokable]
        fn confirm(self: Pin<&mut Pairing>, codes_match: bool);
        /// Looks again at whether a phone can reach this PC.
        #[qinvokable]
        fn check_reach(self: Pin<&mut Pairing>);
        /// Lets NectarLink through the firewall (asks for administrator
        /// rights), then looks again.
        #[qinvokable]
        fn allow_in_firewall(self: Pin<&mut Pairing>);
        /// Sets `publicNetwork` to Private in Windows (asks for administrator
        /// rights), then looks again.
        #[qinvokable]
        fn make_private(self: Pin<&mut Pairing>);
        /// Leaves pairing mode.
        #[qinvokable]
        fn cancel(self: Pin<&mut Pairing>);
        /// This PC's key can't be opened: tries it again.
        #[qinvokable]
        fn try_key_again(self: &Pairing);
        /// This PC's key can't be opened: starts over with a new one.
        #[qinvokable]
        fn make_new_key(self: &Pairing);
        /// Whether a pairing screen (with its list of nearby phones) is on
        /// screen: this PC then asks the LAN who's there often.
        #[qinvokable]
        #[cxx_name = "setNearbyShown"]
        fn set_nearby_shown(self: &Pairing, shown: bool);
        /// The QR code of the page to download the Android app from:
        /// `{ path, size }`, as `qrPath` and `qrSize` are for pairing.
        #[qinvokable]
        fn install_qr(self: &Pairing) -> QString;
    }

    impl cxx_qt::Threading for Pairing {}
    impl cxx_qt::Initialize for Pairing {}
}

#[derive(Default)]
pub struct PairingRust {
    state: QString,
    qr_path: QString,
    qr_size: i32,
    expires_at: f64,
    code: QString,
    peer_name: QString,
    peer_kind: QString,
    ask_name: QString,
    asking: bool,
    failure: QString,
    blocker: QString,
    vpn: QString,
    public_network: QString,
    /// What Windows knows that network by.
    public_network_id: String,
    reach_busy: bool,
    nearby: QList<QVariant>,
    /// The link currently shown, to re-encode only when it changes.
    shown_uri: String,
}

impl cxx_qt::Initialize for qobject::Pairing {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("Pairing");
        self.as_mut().set_state(QString::from("idle"));
        super::subscribe(
            self.qt_thread(),
            Changes::PAIRING | Changes::DISCOVERED | Changes::DEVICES,
            Self::refresh,
        );
    }
}

fn hub() -> &'static crate::state::Hub {
    &core_host::host().hub
}

/// What QML tells devices apart by.
fn kind_word(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone | DeviceKind::Tablet => "phone",
        DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Server => "pc",
        DeviceKind::Unknown => "",
    }
}

/// The download page's QR code, or an empty path if it can't be made.
fn install_qr_json() -> String {
    let (path, size) = match qr::encode(crate::setup::ANDROID_URL) {
        Ok(code) => (code.path, code.size),
        Err(e) => {
            tracing::error!(error = %e, "can't encode the download link");
            (String::new(), 0)
        }
    };
    serde_json::json!({ "path": path, "size": size }).to_string()
}

/// Asks the core for a fresh pairing link and shows it.
fn host_qr() {
    let mut skip = false;
    hub().update(|s| {
        if matches!(
            s.pairing,
            PairingView::Comparing { .. } | PairingView::Confirmed { .. } | PairingView::Connecting { .. }
        ) {
            skip = true;
            Changes::NONE
        } else {
            s.set_pairing(PairingView::Starting)
        }
    });
    if skip {
        return;
    }
    let Some(node) = core_host::node() else {
        hub().update(|s| s.set_pairing(PairingView::Failed(PairingFailure::Other("not ready".into()))));
        return;
    };
    core_host::spawn(async move {
        let next = match node.pairing_start_qr().await {
            Ok(uri) => {
                PairingView::Hosting { uri: uri.to_uri(), expires_at: SystemTime::now() + QR_LIFETIME }
            }
            Err(e) => {
                tracing::warn!(error = %e, "can't start pairing");
                PairingView::Failed(PairingFailure::Other(e.to_string()))
            }
        };
        // Don't resurrect a screen the user already left, or clobber a SAS code check.
        hub()
            .update(|s| if s.pairing == PairingView::Starting { s.set_pairing(next) } else { Changes::NONE });
    });
}

impl qobject::Pairing {
    fn refresh(mut self: Pin<&mut Self>) {
        let (view, ask, nearby, names) = hub().read(|s| {
            let peer = match &s.pairing {
                PairingView::Connecting { peer }
                | PairingView::Comparing { peer, .. }
                | PairingView::Confirmed { peer, .. } => Some(*peer),
                _ => None,
            };
            let nearby: Vec<(DeviceId, String)> =
                s.discovered.iter().map(|d| (d.id, d.name.clone().unwrap_or_else(|| d.id.short()))).collect();
            (s.pairing.clone(), s.pairing_ask.clone(), nearby, peer.and_then(|p| s.name_of(&p)))
        });
        let ask_name = ask.as_ref().map(|a| a.name.as_str()).unwrap_or_default();
        self.as_mut().set_ask_name(QString::from(ask_name));

        // An expired QR code is replaced right away; the user never sees
        // "expired" while the pairing screen is open.
        if view == PairingView::Failed(PairingFailure::Expired) && self.state == QString::from("hosting") {
            host_qr();
            return;
        }

        let state = match &view {
            PairingView::Idle => "idle",
            PairingView::Starting => "starting",
            PairingView::Hosting { .. } => "hosting",
            PairingView::Connecting { .. } => "connecting",
            PairingView::Comparing { .. } => "comparing",
            PairingView::Confirmed { .. } => "confirmed",
            PairingView::Paired { .. } => "paired",
            PairingView::Failed(_) => "failed",
        };
        match &view {
            PairingView::Hosting { uri, expires_at } => {
                if self.shown_uri != *uri {
                    match qr::encode(uri) {
                        Ok(code) => {
                            self.as_mut().set_qr_path(QString::from(&code.path));
                            self.as_mut().set_qr_size(code.size as i32);
                        }
                        Err(e) => tracing::error!(error = %e, "can't encode the pairing link"),
                    }
                    self.as_mut().rust_mut().shown_uri = uri.clone();
                }
                let ms = expires_at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64;
                self.as_mut().set_expires_at(ms);
            }
            PairingView::Comparing { code, kind, .. } => {
                self.as_mut().set_code(QString::from(code));
                self.as_mut().set_peer_kind(QString::from(kind_word(*kind)));
            }
            PairingView::Confirmed { code, .. } => self.as_mut().set_code(QString::from(code)),
            PairingView::Paired { name, kind, .. } => {
                self.as_mut().set_peer_name(QString::from(name));
                self.as_mut().set_peer_kind(QString::from(kind_word(*kind)));
            }
            PairingView::Failed(failure) => {
                let failure = match failure {
                    PairingFailure::Rejected => "rejected",
                    PairingFailure::Declined => "declined",
                    PairingFailure::Cancelled => "cancelled",
                    PairingFailure::Expired => "expired",
                    PairingFailure::Unreachable => "unreachable",
                    PairingFailure::NotPairing => "not_pairing",
                    PairingFailure::TooOld | PairingFailure::Other(_) => "other",
                };
                self.as_mut().set_failure(QString::from(failure));
            }
            _ => {}
        }
        if let Some(name) = names {
            self.as_mut().set_peer_name(QString::from(&name));
        }

        let mut list = QList::<QVariant>::default();
        for (id, name) in nearby {
            let mut item = QHash::<QHashPair_QString_QVariant>::default();
            item.insert(QString::from("id"), QVariant::from(&QString::from(&id.to_string())));
            item.insert(QString::from("name"), QVariant::from(&QString::from(&name)));
            list.append(QVariant::from(&item));
        }
        self.as_mut().set_nearby(list);
        // Last, so QML reacting to the state sees the details already set.
        self.as_mut().set_asking(ask.is_some());
        self.as_mut().set_state(QString::from(state));
    }

    pub fn start(self: Pin<&mut Self>) {
        host_qr();
    }

    pub fn try_key_again(&self) {
        core_host::try_key_again();
    }

    pub fn make_new_key(&self) {
        core_host::make_new_key();
    }

    pub fn pair_nearby(self: Pin<&mut Self>, device: &QString) {
        let (Some(peer), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        hub().update(|s| s.set_pairing(PairingView::Connecting { peer }));
        core_host::spawn(async move {
            // Success and failure arrive as pairing events.
            if let Err(e) = node.pairing_start_nearby(peer).await {
                tracing::info!(error = %e, "nearby pairing ended");
                hub().update(|s| match s.pairing {
                    PairingView::Connecting { .. } => {
                        s.set_pairing(PairingView::Failed(PairingFailure::Unreachable))
                    }
                    _ => Changes::NONE,
                });
            }
        });
    }

    pub fn confirm(self: Pin<&mut Self>, codes_match: bool) {
        let Some(node) = core_host::node() else { return };
        let comparing = hub().read(|s| match &s.pairing {
            PairingView::Comparing { peer, code, .. } => Some((*peer, code.clone())),
            _ => None,
        });
        let Some((peer, code)) = comparing else { return };
        if let Err(e) = node.pairing_answer(&peer, &code, codes_match) {
            tracing::warn!(error = %e, "can't answer the code check");
        }
        let next = if codes_match {
            PairingView::Confirmed { peer, code }
        } else {
            PairingView::Failed(PairingFailure::Declined)
        };
        hub().update(|s| s.set_pairing(next));
    }

    pub fn compare_ask(self: Pin<&mut Self>) {
        hub().update(|s| match s.take_pairing_ask() {
            Some(ask) => {
                s.set_pairing(PairingView::Comparing { peer: ask.peer, code: ask.code, kind: ask.kind })
            }
            None => Changes::NONE,
        });
    }

    pub fn ignore_ask(self: Pin<&mut Self>) {
        let mut ask = None;
        hub().update(|s| {
            ask = s.take_pairing_ask();
            if ask.is_some() { Changes::PAIRING } else { Changes::NONE }
        });
        if let (Some(ask), Some(node)) = (ask, core_host::node()) {
            node.pairing_ignore(&ask.peer, &ask.code);
        }
    }

    pub fn check_reach(self: Pin<&mut Self>) {
        self.read_reach(|| {});
    }

    pub fn allow_in_firewall(self: Pin<&mut Self>) {
        self.read_reach(|| {
            crate::doctor::fix("firewall");
        });
    }

    pub fn make_private(self: Pin<&mut Self>) {
        // The one that was named when the user said yes.
        let id = self.public_network_id.clone();
        if !id.is_empty() {
            self.read_reach(move || crate::doctor::set_private(&id));
        }
    }

    /// Runs `first`, then looks. Both ask the system, so on a thread of their own.
    fn read_reach(mut self: Pin<&mut Self>, first: impl FnOnce() + Send + 'static) {
        if self.reach_busy {
            return;
        }
        self.as_mut().set_reach_busy(true);
        let qt = self.qt_thread();
        let spawned = std::thread::Builder::new().name("pairing-reach".into()).spawn(move || {
            first();
            let reach = std::panic::catch_unwind(crate::doctor::pairing_reach).unwrap_or_default();
            let _ = qt.queue(move |mut object| {
                let (name, id) = reach.public_network.unwrap_or_default();
                object.as_mut().rust_mut().public_network_id = id;
                object.as_mut().set_public_network(QString::from(&name));
                object.as_mut().set_blocker(QString::from(reach.blocker.map_or("", |b| b.as_str())));
                object.as_mut().set_vpn(QString::from(&reach.vpn.unwrap_or_default()));
                object.set_reach_busy(false);
            });
        });
        if spawned.is_err() {
            self.set_reach_busy(false);
        }
    }

    pub fn set_nearby_shown(&self, shown: bool) {
        if let Some(node) = core_host::node() {
            node.set_discovery_fast(shown);
        }
    }

    pub fn install_qr(&self) -> QString {
        QString::from(&install_qr_json())
    }

    pub fn cancel(self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            node.pairing_cancel();
        }
        hub().update(|s| s.set_pairing(PairingView::Idle));
    }
}

#[cfg(test)]
mod tests {
    use super::install_qr_json;

    #[test]
    fn the_download_page_has_a_code() {
        let code: serde_json::Value = serde_json::from_str(&install_qr_json()).unwrap();
        assert!(code["path"].as_str().unwrap().starts_with('M'));
        assert!(code["size"].as_u64().unwrap() >= 21);
    }
}
