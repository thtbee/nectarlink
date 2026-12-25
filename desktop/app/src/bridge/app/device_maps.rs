// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What `AppController` tells QML about a device: the selected one, why it
//! can't unlock this PC, its permissions and a feature's state.

use super::*;

/// Why `peer` can't unlock this PC (#36), or `None` when it can: the phone
/// keeps no key behind a strong biometric ("phone"), this Linux PC's
/// screen-lock part isn't running ("linux_setup"), or this isn't Windows or
/// Linux ("platform").
#[cfg(windows)]
pub(super) fn why_no_unlock(node: &nectarlink_core::Node, peer: DeviceId) -> Option<&'static str> {
    (!node.peer_offers(peer, nectarlink_core::unlock::KEY)).then_some("phone")
}

#[cfg(target_os = "linux")]
pub(super) fn why_no_unlock(node: &nectarlink_core::Node, peer: DeviceId) -> Option<&'static str> {
    if !node.peer_offers(peer, nectarlink_core::linux_unlock::KEY) {
        Some("phone")
    } else if !crate::platform::phone_unlock::available() {
        Some("linux_setup")
    } else {
        None
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn why_no_unlock(_node: &nectarlink_core::Node, _peer: DeviceId) -> Option<&'static str> {
    Some("platform")
}

/// The phone selected in the app. A taskbar task shows no name, so it acts
/// on this one and never on another that happens to be online.
pub(super) fn selected_device(current_device_idx: i32) -> Option<DeviceId> {
    let idx = current_device_idx.max(0) as usize;
    core_host::host().hub.read(|s| s.devices.get(idx).map(|d| d.id))
}

/// [`AppController::peer_permissions`]'s JSON.
pub(super) fn peer_permissions_json(p: &nectarlink_core::PeerPermissions) -> serde_json::Value {
    use nectarlink_core::PowerLevel;
    let power = match p.power {
        PowerLevel::Basic => "basic",
        PowerLevel::Assist => "assist",
        PowerLevel::Elevated => "elevated",
        _ => "",
    };
    serde_json::json!({
        "power": power,
        "permissions": p.permissions.iter()
            .map(|(perm, allowed)| serde_json::json!({ "id": perm.as_str(), "allowed": allowed }))
            .collect::<Vec<_>>(),
        "allows": p.allows.as_ref().map(|a| a.iter().collect::<Vec<_>>()),
        "canAsk": p.can_ask,
    })
}

pub(super) fn feature_state_map(state: Option<FeatureState>) -> QMap<QMapPair_QString_QVariant> {
    let mut map = QMap::<QMapPair_QString_QVariant>::default();
    let mut put = |key: &str, value: QVariant| map.insert(QString::from(key), value);
    let text = |s: &str| QVariant::from(&QString::from(s));
    let upgrade_fields = |put: &mut dyn FnMut(&str, QVariant), upgrade: &Upgrade| {
        let (action, target) = upgrade.action.describe();
        put("action", text(action));
        put("target", text(&target));
        put("minutes", QVariant::from(&i32::from(upgrade.effort.minutes())));
    };
    match state {
        None => put("state", text("unknown")),
        Some(FeatureState::Available) => put("state", text("available")),
        Some(FeatureState::Partial { limit, upgrade }) => {
            put("state", text("partial"));
            put("limit", text(limit));
            if let Some(upgrade) = upgrade {
                upgrade_fields(&mut put, &upgrade);
            }
        }
        Some(FeatureState::Locked { upgrade }) => {
            put("state", text("locked"));
            upgrade_fields(&mut put, &upgrade);
        }
        Some(FeatureState::Unsupported { reason }) => {
            put("state", text("unsupported"));
            put("reason", text(&reason.describe()));
        }
    }
    map
}
