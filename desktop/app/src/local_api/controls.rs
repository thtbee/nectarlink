// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone's switches and the sessions it can be in (API level 2):
//! `GET /v1/sessions`, `POST /v1/session`, `POST /v1/type` and
//! `POST /v1/phone-toggle`. Starting a session asks for it the way the app's
//! own buttons do; the phone may still ask its user. `accepted` never means
//! it's running yet. A session another phone holds is never moved over.
//!
//! The shape follows what @vladikchi's Noctalia plugin asks for (D511).

use nectarlink_core::{DeviceId, FeatureState, LinkState, PhoneToggleValue};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Reply, device_id, feature_access, leave, try_node, with_state};

/// The sessions, and the feature each needs on the phone.
const SESSIONS: &[(&str, &str)] = &[
    ("pc_audio", "media.pc_audio"),
    ("watch", "media.play_on_phone"),
    ("phone_audio", "mirroring.sound"),
    ("screen", "mirroring.view"),
    ("webcam", "camera.webcam"),
    ("keyboard", "mirroring.control"),
];

/// Longest text typed in one request.
const MAX_TYPED_BYTES: usize = 16 * 1024;

fn reply(code: u16, reason: &'static str, error: &str) -> Reply {
    (code, reason, json!({ "ok": false, "error": error }))
}

fn conflict(error: &str) -> Reply {
    reply(409, "Conflict", error)
}

fn bad(error: &str) -> Reply {
    reply(400, "Bad Request", error)
}

fn feature_of(kind: &str) -> Option<&'static str> {
    SESSIONS.iter().find(|(k, _)| *k == kind).map(|(_, feature)| *feature)
}

/// Whether the phone is online and `kind`'s feature works on it.
fn session_allowed(s: &crate::state::AppState, device: DeviceId, kind: &str) -> bool {
    feature_of(kind).is_some_and(|feature| feature_access(s, device, feature) == Some(true))
}

/// The phone watching one of this PC's players, if any.
fn watching() -> Option<DeviceId> {
    crate::pc_mirror::active_peer().filter(|_| crate::pc_mirror::is_watching())
}

/// Play on phone for `device`: `"off"`, `"asking"` or `"watching"`. Play on
/// phone always goes to the phone it picks (the first online one that can
/// watch), so only that phone can be asked.
fn watch_state(device: DeviceId, picked: Option<DeviceId>) -> &'static str {
    match crate::play_on_phone::state() {
        "watching" if watching() == Some(device) => "watching",
        "asking" if picked == Some(device) => "asking",
        _ => "off",
    }
}

fn screen_state(device: DeviceId) -> &'static str {
    match crate::mirror::phase(&crate::mirror::Window::screen(device)) {
        Some(crate::mirror::Phase::Asking) => "asking",
        Some(crate::mirror::Phase::Showing) => "showing",
        Some(crate::mirror::Phase::Ended(_)) => "ended",
        None => "off",
    }
}

/// The phone the webcam streams from or waits for.
fn webcam_device() -> Option<DeviceId> {
    match crate::webcam::phase() {
        crate::webcam::Phase::Asking { device, .. } | crate::webcam::Phase::Streaming { device, .. } => {
            device
        }
        _ => None,
    }
}

fn webcam_state(device: DeviceId) -> &'static str {
    match crate::webcam::phase() {
        crate::webcam::Phase::Asking { device: Some(d), .. } if d == device => "asking",
        crate::webcam::Phase::Streaming { device: Some(d), .. } if d == device => "streaming",
        _ => "off",
    }
}

/// The phone this PC's sound plays on, while it does: the one that asked, or
/// when the PC turned it on itself (no phone named), the first online phone,
/// as the stream picks it.
fn pc_audio_device() -> Option<DeviceId> {
    if !crate::pc_audio_stream::is_enabled() {
        return None;
    }
    crate::pc_audio_stream::target().or_else(|| {
        with_state(|s| s.devices.iter().find(|d| matches!(d.link, LinkState::Online { .. })).map(|d| d.id))
            .flatten()
    })
}

/// Calls off a start of the PC's sound on `device` that still waits for the
/// PC's approval, so approving it later doesn't start what was stopped.
#[cfg(not(test))]
fn cancel_pc_audio_prompt(device: DeviceId) {
    crate::core_host::host().hub.update(|s| s.withdraw_ask(device, crate::state::AskKind::Sound));
}

#[cfg(test)]
fn cancel_pc_audio_prompt(_device: DeviceId) {}

/// `GET /v1/sessions`: each paired phone's sessions, and which it can start.
pub(super) fn sessions() -> Reply {
    let phones = with_state(|s| {
        s.devices
            .iter()
            .map(|d| {
                let allowed =
                    SESSIONS.iter().map(|(kind, _)| ((*kind).to_owned(), session_allowed(s, d.id, kind)));
                (d.id, allowed.collect::<Vec<_>>())
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if phones.is_empty() {
        return (200, "OK", json!({ "ok": true, "devices": [] }));
    }
    // Each module reads the app state itself: not while it's read above.
    let picked = crate::play_on_phone::phone().map(|(id, _)| id);
    let watchable = crate::play_on_phone::watchable().is_some();
    let pc_audio = pc_audio_device();
    let keyboard = crate::mirror::keyboard_device();
    let devices = phones
        .into_iter()
        .map(|(id, allowed)| {
            let watch = watch_state(id, picked);
            let mut allowed = allowed.into_iter().map(|(kind, on)| (kind, json!(on))).collect::<Map<_, _>>();
            if watch == "off" && (!watchable || picked != Some(id)) {
                allowed.insert("watch".into(), json!(false));
            }
            json!({
                "id": id.to_string(),
                "allowed": allowed,
                "pc_audio": if pc_audio == Some(id) { "enabled" } else { "off" },
                "watch": watch,
                "phone_audio": crate::phone_sound::state(&id),
                "screen": screen_state(id),
                "webcam": webcam_state(id),
                "keyboard": if keyboard == Some(id) { "enabled" } else { "off" },
            })
        })
        .collect::<Vec<_>>();
    (200, "OK", json!({ "ok": true, "devices": devices }))
}

#[derive(Debug, Deserialize)]
struct SessionRequest {
    #[serde(deserialize_with = "device_id")]
    device: DeviceId,
    kind: String,
    on: bool,
}

/// One session change at a time.
static CHANGING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `POST /v1/session`: starts or stops one of a phone's sessions.
pub(super) async fn set_session(body: &[u8]) -> Reply {
    let Ok(request) = serde_json::from_slice::<SessionRequest>(body) else { return bad("invalid_json") };
    if feature_of(&request.kind).is_none() {
        return bad("invalid_session");
    }
    let device = request.device;
    if let Err(refused) = can_change(&request) {
        return refused;
    }
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(refused) => return refused,
    };
    let to = device.to_string();
    // The phone's screen in a window is asked about as for an agent, unless it's there already.
    let opens =
        request.kind == "screen" && request.on && !matches!(screen_state(device), "asking" | "showing");
    let granted = if opens {
        gateway.api("mirror.open", json!({ "device": to })).await
    } else {
        gateway.api("phone.session", json!({ "device": to, "kind": request.kind, "on": request.on })).await
    };
    let permit = match granted {
        Ok(permit) => permit,
        Err(e) => return leave::refused(&e, "invalid_session"),
    };
    let _changing = CHANGING.lock().await;
    // The user may have taken a while.
    let changed = can_change(&request).and_then(|()| change(device, &request.kind, request.on));
    permit.done(changed.is_ok());
    match changed {
        Ok(()) => (200, "OK", json!({ "ok": true, "accepted": true })),
        Err(refused) => refused,
    }
}

/// Whether the phone is paired, and can start the session or has it to stop.
fn can_change(request: &SessionRequest) -> Result<(), Reply> {
    let device = request.device;
    let allowed =
        with_state(|s| s.device(&device).map(|_| session_allowed(s, device, &request.kind))).flatten();
    let Some(allowed) = allowed else { return Err(conflict("no_device")) };
    // Stopping doesn't need the phone online: a session can outlast it.
    if (request.on && !allowed) || try_node().is_none() {
        return Err(conflict("unavailable"));
    }
    Ok(())
}

fn change(device: DeviceId, kind: &str, on: bool) -> Result<(), Reply> {
    let elsewhere = |holder: Option<DeviceId>| holder.is_some_and(|d| d != device);
    match kind {
        "pc_audio" => {
            if !on {
                cancel_pc_audio_prompt(device);
            }
            let holder = pc_audio_device();
            if elsewhere(holder) {
                return Err(conflict("another_device"));
            }
            // Already as asked.
            if on == (holder == Some(device)) {
                return Ok(());
            }
            // As when the phone asks: a phone this PC's sound hasn't gone to
            // before is asked about on the PC first.
            let level = if on {
                nectarlink_core::deck::PHONE_SPEAKER_ON
            } else {
                nectarlink_core::deck::PHONE_SPEAKER_OFF
            };
            crate::deck::handle_set_audio(&device, Some(level), None)
                .map_err(|_| reply(502, "Bad Gateway", "session_failed"))
        }
        "watch" => {
            let picked = crate::play_on_phone::phone().map(|(id, _)| id);
            let state = watch_state(device, picked);
            if on {
                if state != "off" {
                    return Ok(());
                }
                if elsewhere(watching()) || elsewhere(picked) {
                    return Err(conflict("another_device"));
                }
                if picked != Some(device) {
                    return Err(conflict("unavailable"));
                }
                let Some(player) = crate::play_on_phone::watchable() else {
                    return Err(conflict("nothing_playing"));
                };
                crate::play_on_phone::play(player);
            } else if state != "off" {
                crate::play_on_phone::set_on(false);
            }
            Ok(())
        }
        "phone_audio" => {
            let holder = crate::phone_sound::target();
            if elsewhere(holder) {
                return Err(conflict("another_device"));
            }
            // Already as asked: a second start would ask the phone again.
            if on != (holder == Some(device)) {
                crate::phone_sound::set_on(device, on);
            }
            Ok(())
        }
        "screen" => {
            let window = crate::mirror::Window::screen(device);
            let open = matches!(
                crate::mirror::phase(&window),
                Some(crate::mirror::Phase::Asking | crate::mirror::Phase::Showing)
            );
            if on && !open {
                crate::mirror::start(device);
            } else if !on && open {
                crate::mirror::stop(window);
            }
            Ok(())
        }
        "webcam" => {
            let holder = webcam_device();
            if elsewhere(holder) {
                return Err(conflict("another_device"));
            }
            if on && holder.is_none() {
                crate::webcam::start(Some(device));
            } else if !on && holder == Some(device) {
                crate::webcam::stop();
            }
            Ok(())
        }
        "keyboard" => {
            let holder = crate::mirror::keyboard_device();
            if elsewhere(holder) {
                return Err(conflict("another_device"));
            }
            if on {
                crate::mirror::set_remote_keyboard(Some(device));
            } else if holder == Some(device) {
                crate::mirror::set_remote_keyboard(None);
            }
            Ok(())
        }
        _ => Err(bad("invalid_session")),
    }
}

#[derive(Debug, Deserialize)]
struct TypeRequest {
    #[serde(deserialize_with = "device_id")]
    device: DeviceId,
    text: String,
}

/// `POST /v1/type`: types text on a phone whose keyboard session is on. The
/// text goes to the phone in order with everything else typed, in pieces the
/// protocol allows; the phone doesn't confirm it, so `sent` means sent.
pub(super) async fn type_text(body: &[u8]) -> Reply {
    let Ok(request) = serde_json::from_slice::<TypeRequest>(body) else { return bad("invalid_json") };
    if request.text.is_empty() || request.text.len() > MAX_TYPED_BYTES {
        return bad("invalid_text");
    }
    let device = request.device;
    if let Err(refused) = can_type(device) {
        return refused;
    }
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(refused) => return refused,
    };
    let args = json!({ "device": device.to_string(), "text": request.text });
    let permit = match gateway.api("phone.type", args).await {
        Ok(permit) => permit,
        Err(e) => return leave::refused(&e, "invalid_text"),
    };
    // The user may have taken a while.
    if let Err(refused) = can_type(device) {
        permit.done(false);
        return refused;
    }
    crate::mirror::keyboard_text(device, request.text);
    permit.done(true);
    (200, "OK", json!({ "ok": true, "sent": true, "confirmation": "transport_only" }))
}

fn can_type(device: DeviceId) -> Result<(), Reply> {
    let allowed = with_state(|s| session_allowed(s, device, "keyboard")).unwrap_or(false);
    if !allowed || try_node().is_none() {
        return Err(conflict("unavailable"));
    }
    if crate::mirror::keyboard_device() != Some(device) {
        return Err(conflict("keyboard_off"));
    }
    Ok(())
}

/// The phone feature behind each switch a tool may change.
fn toggle_feature(id: &str) -> Option<&'static str> {
    Some(match id {
        "dnd" => "toggles.dnd",
        "ringer" => "toggles.ringer",
        "flashlight" => "toggles.flashlight",
        "wifi" | "hotspot" => "toggles.wifi",
        "bluetooth" => "toggles.bluetooth",
        _ => return None,
    })
}

/// The switches tools may change, in the order `controls.allowed` lists them.
const TOGGLES: &[&str] = &["dnd", "ringer", "flashlight", "wifi", "bluetooth", "hotspot"];

/// Whether `id` can be changed on `device` now: online, allowed, and for the
/// flashlight, a phone that says it has one.
fn toggle_allowed(s: &crate::state::AppState, device: DeviceId, id: &str) -> bool {
    toggle_feature(id).is_some_and(|feature| {
        matches!(
            super::feature_state(s, device, feature),
            Some(FeatureState::Available | FeatureState::Partial { .. })
        )
    }) && (id != "flashlight" || s.toggles.get(&device).is_some_and(|t| t.flashlight.is_some()))
}

/// A phone's switches for `GET /v1/devices`: as the phone last reported them
/// (`state`), and which a tool may change (`allowed`). The hotspot isn't
/// reported, only changed.
pub(super) fn controls_json(s: &crate::state::AppState, device: DeviceId) -> Value {
    let allowed = TOGGLES
        .iter()
        .map(|id| ((*id).to_owned(), json!(toggle_allowed(s, device, id))))
        .collect::<Map<_, _>>();
    json!({ "state": s.toggles.get(&device), "allowed": allowed })
}

#[derive(Debug, Deserialize)]
struct ToggleRequest {
    #[serde(deserialize_with = "device_id")]
    device: DeviceId,
    id: String,
    #[serde(default)]
    on: Option<bool>,
    #[serde(default)]
    mode: Option<String>,
    /// Turning Wi-Fi off can cut the phone off: the tool says it knows.
    #[serde(default)]
    confirm_disconnect: bool,
}

/// The value to send: a ringer mode for the ringer, on or off for the rest.
fn toggle_value(request: &ToggleRequest) -> Option<PhoneToggleValue> {
    use nectarlink_core::ringer_modes as modes;
    if request.id == "ringer" {
        match (request.on, request.mode.as_deref()) {
            (None, Some(mode @ (modes::RING | modes::VIBRATE | modes::SILENT))) => {
                Some(PhoneToggleValue::Mode(mode.to_owned()))
            }
            _ => None,
        }
    } else if request.mode.is_none() {
        request.on.map(PhoneToggleValue::Bool)
    } else {
        None
    }
}

/// `POST /v1/phone-toggle`: changes one of a phone's switches.
pub(super) async fn set_toggle(body: &[u8]) -> Reply {
    let Ok(request) = serde_json::from_slice::<ToggleRequest>(body) else { return bad("invalid_json") };
    if toggle_feature(&request.id).is_none() {
        return bad("invalid_toggle");
    }
    let Some(value) = toggle_value(&request) else { return bad("invalid_toggle_value") };
    if request.id == "wifi" && request.on == Some(false) && !request.confirm_disconnect {
        return conflict("confirmation_required");
    }
    let device = request.device;
    if !with_state(|s| toggle_allowed(s, device, &request.id)).unwrap_or(false) {
        return conflict("unavailable");
    }
    let Some(node) = try_node() else { return conflict("unavailable") };
    let hotspot_on = request.id == "hotspot" && request.on == Some(true);
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(refused) => return refused,
    };
    let mut args = json!({ "device": device.to_string(), "setting": request.id });
    match &value {
        PhoneToggleValue::Bool(on) => args["on"] = json!(on),
        PhoneToggleValue::Mode(mode) => args["mode"] = json!(mode),
        PhoneToggleValue::Level(level) => args["level"] = json!(level),
    }
    let permit = match gateway.api("phone.settings_set", args).await {
        Ok(permit) => permit,
        Err(e) => return leave::refused(&e, "invalid_toggle_value"),
    };
    let set = node.set_phone_toggle(device, request.id, value).await;
    permit.done(set.is_ok());
    match set {
        Ok(()) => {
            // As from the app: join the phone's hotspot if a network is set for it.
            if hotspot_on {
                crate::hotspot::hotspot_turned_on(device);
            }
            (200, "OK", json!({ "ok": true }))
        }
        Err(_) => reply(502, "Bad Gateway", "toggle_failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::features::CapabilityMatrix;

    fn phone(id: DeviceId) -> String {
        id.to_string()
    }

    #[test]
    fn session_requests_take_display_ids_and_known_kinds() {
        let id = DeviceId([7; 32]);
        for (kind, _) in SESSIONS {
            let body = json!({ "device": phone(id), "kind": kind, "on": true });
            let parsed: SessionRequest = serde_json::from_value(body).unwrap();
            assert_eq!(parsed.device, id);
            assert!(feature_of(&parsed.kind).is_some());
        }
        assert!(feature_of("install_addon").is_none());
        assert!(
            serde_json::from_value::<SessionRequest>(json!({ "device": id, "kind": "screen", "on": true }))
                .is_err()
        );
        assert!(
            serde_json::from_value::<SessionRequest>(
                json!({ "device": phone(id), "kind": "screen", "on": "yes" })
            )
            .is_err()
        );
        let typed: TypeRequest =
            serde_json::from_value(json!({ "device": phone(id), "text": "Привет 🦀" })).unwrap();
        assert_eq!(typed.text, "Привет 🦀");
    }

    #[tokio::test]
    async fn nothing_starts_without_a_paired_phone() {
        let id = phone(DeviceId([7; 32]));
        assert_eq!(sessions().2["devices"], json!([]));
        assert_eq!(set_session(b"{}").await.2["error"], "invalid_json");
        let odd = json!({ "device": id, "kind": "install_addon", "on": true }).to_string();
        assert_eq!(set_session(odd.as_bytes()).await.2["error"], "invalid_session");
        for (kind, _) in SESSIONS {
            for on in [true, false] {
                let body = json!({ "device": id, "kind": kind, "on": on }).to_string();
                let (status, _, data) = set_session(body.as_bytes()).await;
                assert_eq!(status, 409, "{kind}");
                assert_eq!(data["error"], "no_device", "{kind}");
            }
        }
        let typed = json!({ "device": id, "text": "test" }).to_string();
        assert_eq!(type_text(typed.as_bytes()).await.2["error"], "unavailable");
        let empty = json!({ "device": id, "text": "" }).to_string();
        assert_eq!(type_text(empty.as_bytes()).await.2["error"], "invalid_text");
        let long = json!({ "device": id, "text": "x".repeat(MAX_TYPED_BYTES + 1) }).to_string();
        assert_eq!(type_text(long.as_bytes()).await.2["error"], "invalid_text");
    }

    fn toggle(fields: Value) -> ToggleRequest {
        let mut fields = fields;
        fields["device"] = json!(phone(DeviceId([0; 32])));
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn the_ringer_takes_a_mode_and_the_rest_on_or_off() {
        for mode in ["ring", "vibrate", "silent"] {
            let value = toggle_value(&toggle(json!({ "id": "ringer", "mode": mode })));
            assert!(matches!(value, Some(PhoneToggleValue::Mode(m)) if m == mode));
        }
        for fields in [
            json!({ "id": "ringer", "mode": "normal" }),
            json!({ "id": "ringer", "mode": "ring", "on": false }),
            json!({ "id": "ringer", "on": true }),
            json!({ "id": "dnd", "mode": "silent", "on": true }),
            json!({ "id": "dnd" }),
        ] {
            assert!(toggle_value(&toggle(fields.clone())).is_none(), "{fields}");
        }
        assert!(matches!(
            toggle_value(&toggle(json!({ "id": "wifi", "on": false }))),
            Some(PhoneToggleValue::Bool(false))
        ));
        assert!(toggle_feature("volume").is_none());
        assert!(toggle_feature("pc_active").is_none());
    }

    #[test]
    fn switches_follow_the_phone_s_features() {
        let id = DeviceId([0; 32]);
        let mut s = crate::state::AppState::default();
        let controls = controls_json(&s, id);
        assert!(controls["state"].is_null());
        for toggle in TOGGLES {
            assert_eq!(controls["allowed"][toggle], false, "{toggle}");
        }
        s.matrices.insert(
            id,
            CapabilityMatrix {
                device: id,
                features: std::collections::BTreeMap::from([
                    ("toggles.wifi", FeatureState::Available),
                    ("toggles.flashlight", FeatureState::Available),
                ]),
            },
        );
        // Not online: nothing can change.
        assert!(!toggle_allowed(&s, id, "wifi"));
    }

    #[tokio::test]
    async fn switch_requests_are_checked_before_anything_is_sent() {
        let id = phone(DeviceId([0; 32]));
        assert_eq!(set_toggle(b"{}").await.2["error"], "invalid_json");
        let volume = json!({ "device": id, "id": "volume", "on": true }).to_string();
        assert_eq!(set_toggle(volume.as_bytes()).await.2["error"], "invalid_toggle");
        let ringer = json!({ "device": id, "id": "ringer", "on": true }).to_string();
        assert_eq!(set_toggle(ringer.as_bytes()).await.2["error"], "invalid_toggle_value");
        let wifi_off = json!({ "device": id, "id": "wifi", "on": false }).to_string();
        assert_eq!(set_toggle(wifi_off.as_bytes()).await.2["error"], "confirmation_required");
        let confirmed =
            json!({ "device": id, "id": "wifi", "on": false, "confirm_disconnect": true }).to_string();
        assert_eq!(set_toggle(confirmed.as_bytes()).await.2["error"], "unavailable");
        let dnd = json!({ "device": id, "id": "dnd", "on": true }).to_string();
        assert_eq!(set_toggle(dnd.as_bytes()).await.0, 409);
    }
}
