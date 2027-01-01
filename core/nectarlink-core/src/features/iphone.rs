// SPDX-License-Identifier: MPL-2.0
//! What an iPhone (or iPad) does and doesn't do (docs/architecture/capabilities.md,
//! "iPhone"). iOS has no power levels and no such things as notification
//! access, so what a phone lacks can't be read like an Android phone's:
//! every feature in [`FEATURES`](super::FEATURES) is either in
//! [`IPHONE_NEVER`], in [`IPHONE_LATER`], or works.

use super::{Permission, UnsupportedReason};
use nectarlink_protocol::{
    capabilities as cap,
    messages::{BridgePart, BridgeState},
};

/// `DeviceInfo.os` of an iPhone or iPad.
pub(super) const OS: &str = "ios";

/// Features iOS lets no app do.
pub(super) const IPHONE_NEVER: &[&str] = &[
    "toggles.dnd",
    "toggles.ringer",
    "toggles.flashlight",
    "toggles.volume",
    "toggles.volumes",
    "toggles.brightness",
    "toggles.auto_brightness",
    "toggles.wifi",
    "toggles.bluetooth",
    "toggles.location",
    "notifications.reply",
    "notifications.sensitive",
    "messages.backup",
    "calls.audio_app",
    "calls.audio_test",
    "mirroring.control",
    "mirroring.app_windows",
    "mirroring.app_uninstall",
    "mirroring.app_manage",
    "mirroring.app_list_all",
    "mirroring.key_mapping",
    "mirroring.sound",
    "mirroring.sound_from_phone",
];

/// Features the iPhone app doesn't have yet, each with the capabilities that
/// say it does after all: one of them announced, and the feature is worked
/// out like any other, so an app newer than this one isn't held back. With
/// none, the feature waits until it leaves this list.
pub(super) const IPHONE_LATER: &[(&str, &[&str])] = &[
    ("camera.continuity", &[cap::CAMERA_CAPTURE]),
    ("remote.pc_files", &[]),
    ("input.gamepad", &[]),
    ("input.magnifier", &[]),
    ("input.hold", &[]),
    ("device.pc_brightness", &[]),
    ("device.wifi_share", &[cap::WIFI_JOIN]),
    ("mirroring.view", &[cap::MIRROR_CAPTURE]),
    ("mirroring.view_from_phone", &[cap::MIRROR_CAPTURE]),
    ("mirroring.audio", &[cap::MIRROR_CAPTURE]),
    ("camera.webcam_screen", &[cap::MIRROR_CAPTURE]),
    ("mirror.windows", &[cap::MIRROR_VIEW]),
    ("mirror.camera", &[cap::MIRROR_VIEW]),
    ("camera.webcam", &[cap::CAMERA_STREAM]),
    ("media.phone_mic", &[cap::MIC_STREAM]),
    ("media.play_on_phone", &[cap::MEDIA_WATCH]),
    ("files.storage", &[cap::STORAGE_READ]),
    ("files.browse_phone", &[cap::STORAGE_READ]),
    ("files.recordings", &[]),
    ("input.pen", &[]),
    // These come from the iPhone over Bluetooth, not from the app: some already
    // ([`over_bluetooth`]), where the PC can.
    ("notifications.mirror", &[]),
    ("calls.alerts", &[]),
    ("calls.control", &[]),
    ("media.phone_control", &[]),
    ("messages.sms", &[]),
    ("calls.log", &[]),
    ("calls.dial", &[]),
    ("calls.audio", &[]),
];

/// Features of two phones that never work from an iPhone to the other phone:
/// it shows its notifications to no app, and nothing controls it.
const PAIR_NEVER: &[&str] = &["pair.notifications", "pair.control"];

/// What gives `feature` over Bluetooth, and what it can't do that way.
pub(super) fn over_bluetooth(feature: &str, bridge: &BridgeState) -> Option<(BridgePart, &'static str)> {
    Some(match feature {
        // Through the PC a call has everything but video.
        "calls.alerts" | "calls.control" if bridge.hfp == BridgePart::On => {
            (bridge.hfp, "calls.limit.hands_free")
        }
        "calls.dial" => (bridge.hfp, "calls.limit.hands_free"),
        "notifications.mirror" => (bridge.ancs, "notifications.limit.bluetooth"),
        "calls.alerts" | "calls.control" => (bridge.ancs, "calls.limit.bluetooth"),
        "media.phone_control" => (bridge.ams, "media.limit.bluetooth"),
        "messages.sms" => (bridge.map, "messages.limit.bluetooth"),
        "calls.log" => (bridge.pbap, "calls.limit.recent_bluetooth"),
        _ => return None,
    })
}

/// What a PC has to offer for `feature` to come over Bluetooth: not every one
/// can be a hands-free set.
pub(super) fn bridge_cap(feature: &str) -> &'static str {
    if feature == "calls.dial" { cap::BRIDGE_IOS_CALLS } else { cap::BRIDGE_IOS }
}

/// Whether `feature` is one the iPhone app doesn't have yet.
pub(super) fn is_later(feature: &str) -> bool {
    IPHONE_LATER.iter().any(|(id, _)| *id == feature)
}

/// Why `feature` can't work with an iPhone that announces `caps`, whatever
/// else holds; `None` when its requirements decide.
pub(super) fn blocks(feature: &str, announces: impl Fn(&str) -> bool) -> Option<UnsupportedReason> {
    if IPHONE_NEVER.contains(&feature) {
        return Some(UnsupportedReason::NotOnIphone);
    }
    let (_, unless) = IPHONE_LATER.iter().find(|(id, _)| *id == feature)?;
    (!unless.iter().any(|cap| announces(cap))).then_some(UnsupportedReason::NotYetOnIphone)
}

/// Why a feature of two phones can't work here, by which of them is an iPhone.
pub(super) fn blocks_pair(feature: &str, here: bool, there: bool) -> Option<UnsupportedReason> {
    if there && PAIR_NEVER.contains(&feature) {
        return Some(UnsupportedReason::NotOnIphone);
    }
    // An iPhone doesn't show another phone's notifications, and shows its screen to a PC only.
    ((here && feature == "pair.notifications") || ((here || there) && feature == "pair.screen"))
        .then_some(UnsupportedReason::NotYetOnIphone)
}

/// Whether the iPhone app asks for this permission, so a phone that doesn't
/// have it can be told to allow it.
pub(super) fn asks_for(permission: Permission) -> bool {
    matches!(permission, Permission::Photos | Permission::Contacts)
}

/// Whether a missing capability of `feature` means the iPhone itself lacks
/// something: the app offers its unlock key wherever there's Face ID or Touch ID.
pub(super) fn needs_hardware(feature: &str) -> bool {
    matches!(feature, "device.unlock" | "device.unlock_from_phone")
}

/// Whether iOS asks its user for this permission too. The others are
/// Android's alone.
pub(super) fn has_permission(permission: Permission) -> bool {
    match permission {
        Permission::Photos | Permission::Camera | Permission::Microphone | Permission::Contacts => true,
        Permission::NotificationAccess
        | Permission::DoNotDisturb
        | Permission::WriteSettings
        | Permission::Sms
        | Permission::Phone
        | Permission::Storage => false,
    }
}
