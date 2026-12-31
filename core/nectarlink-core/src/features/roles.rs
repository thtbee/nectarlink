// SPDX-License-Identifier: MPL-2.0
//! Which kind of device each request is for. A phone gives its texts, calls,
//! contacts, photos, screen, camera and microphone to a PC only: a paired
//! phone or tablet shares files, links, the clipboard, notifications and
//! control with it ([`super::ANDROID_PAIR_FEATURES`]). A PC's power, sound,
//! radios, media and Deck answer a phone, not another PC
//! ([`super::DESKTOP_PAIR_FEATURES`]). The switches per device come after this.

use nectarlink_protocol::messages::types;

use super::Role;
use crate::session::rules::{Takes, rules_of};

/// How the types that a phone or tablet takes from a PC only begin, for one this
/// version doesn't know.
const PC_TO_PHONE: &[&str] = &[
    "sms.",
    "call.",
    "contacts.",
    "photos.",
    "backup.",
    "mirror.",
    "pointer.",
    "webcam.",
    "mic.",
    "camera.",
    "wallpaper.",
    "phone.toggle",
    "media.",
    "deck.",
    types::PC_OUTPUTS,
    types::REMOTE_RUMBLE,
    types::PC_BACKLIGHTS,
    "unlock.",
    "bridge.",
    "doorbell.",
    "wifi.",
    // A Windows PC's administrator prompt, shown on the phone.
    "sd.",
];

/// The services a phone opens streams for with a PC only.
const PC_SERVICES: &[&str] = &[
    nectarlink_protocol::messages::mirror::SERVICE,
    nectarlink_protocol::messages::media_watch::SERVICE,
    nectarlink_protocol::messages::photos::SERVICE,
    nectarlink_protocol::messages::mic::SERVICE,
    nectarlink_protocol::messages::calls::AUDIO_SERVICE,
    nectarlink_protocol::messages::webcam::SERVICE,
    nectarlink_protocol::messages::continuity_camera::SERVICE,
];

/// Whether both devices are known to be a phone or tablet.
pub(crate) fn are_phones(here: Option<Role>, peer: Option<Role>) -> bool {
    here == Some(Role::Phone) && peer == Some(Role::Phone)
}

/// Whether a device that plays `here` takes message `t` from one that plays
/// `peer` (as it was when they paired). One whose role isn't known counts as
/// no PC.
pub(crate) fn takes_message(here: Option<Role>, peer: Option<Role>, t: &str) -> bool {
    let known = rules_of(t).map(|rules| rules.takes);
    match here {
        Some(Role::Phone) => {
            let from_a_pc_only = match known {
                Some(takes) => matches!(takes, Takes::PhoneFromPc | Takes::PhoneAndPc),
                None => PC_TO_PHONE.iter().any(|start| t.starts_with(start)),
            };
            peer == Some(Role::Desktop) || !from_a_pc_only
        }
        Some(Role::Desktop) => {
            peer != Some(Role::Desktop) || !matches!(known, Some(Takes::PcFromPhone | Takes::PhoneAndPc))
        }
        None => true,
    }
}

/// [`takes_message`] for a stream of service `svc`.
pub(crate) fn takes_stream(here: Option<Role>, peer: Option<Role>, svc: &str) -> bool {
    here != Some(Role::Phone) || peer == Some(Role::Desktop) || !PC_SERVICES.contains(&svc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: Option<Role> = Some(Role::Phone);
    const PC: Option<Role> = Some(Role::Desktop);

    #[test]
    fn a_phone_gives_its_own_data_to_a_pc_only() {
        for t in [
            types::SMS_THREADS,
            types::SMS_SEND,
            types::CALL_LOG,
            types::CALL_DIAL,
            types::CALL_AUDIO_START,
            types::CONTACTS_LIST,
            types::PHOTOS_LIST,
            types::PHOTOS_DELETE,
            types::BACKUP_LIST,
            types::BACKUP_CONTACTS,
            types::MIRROR_START,
            types::MIRROR_INPUT,
            types::MIRROR_APPS,
            types::MIRROR_APP_ICONS,
            types::POINTER_ENTER,
            types::WEBCAM_START,
            types::MIC_START,
            types::CAMERA_CAPTURE_REQUEST,
            types::WALLPAPER_WATCH,
            types::PHONE_TOGGLE_SET,
            types::MEDIA_COMMAND,
            types::BRIDGE_STATE,
            types::PC_OUTPUTS,
            types::REMOTE_RUMBLE,
            types::PC_BACKLIGHTS,
            types::UNLOCK_REQUEST,
            types::LINUX_UNLOCK_SIGN,
            types::WIFI_OFFER,
            types::SD_HELLO,
            types::SD_PACKET,
            types::SD_ENROLL_START,
        ] {
            assert!(takes_message(PHONE, PC, t), "{t} from a PC");
            assert!(!takes_message(PHONE, PHONE, t), "{t} from a phone");
            assert!(!takes_message(PHONE, None, t), "{t} from a device of unknown kind");
        }
        for svc in PC_SERVICES {
            assert!(takes_stream(PHONE, PC, svc) && !takes_stream(PHONE, PHONE, svc), "{svc}");
        }
    }

    #[test]
    fn two_phones_share_what_they_did() {
        for t in [
            types::PING,
            types::EVENT_BATTERY,
            types::DEVICE_RING,
            types::NOTIFY_POSTED,
            types::NOTIFY_ACTION,
            types::CLIP_SET,
            types::LINK_OPEN,
            types::CHAT_MESSAGE,
            types::REMOTE_INPUT,
            types::STORAGE_LIST,
            types::FILES_CANCEL,
            types::PAIR_REVOKE,
        ] {
            assert!(takes_message(PHONE, PHONE, t), "{t}");
        }
        assert!(takes_stream(PHONE, PHONE, "files") && takes_stream(PHONE, PHONE, "clip"));
    }

    /// The doorbell is between a phone and a PC, whoever ends it.
    #[test]
    fn a_doorbell_is_between_a_phone_and_a_pc() {
        for t in [types::DOORBELL_SETUP, types::DOORBELL_FORGET] {
            assert!(takes_message(PC, PHONE, t) && !takes_message(PC, PC, t), "{t}");
        }
        assert!(takes_message(PHONE, PC, types::DOORBELL_FORGET));
        assert!(!takes_message(PHONE, PHONE, types::DOORBELL_FORGET));
    }

    #[test]
    fn a_pc_isnt_switched_off_by_another_pc() {
        for t in [
            types::PC_POWER,
            types::PC_AUDIO_SET,
            types::PC_OUTPUTS_WATCH,
            types::PC_OUTPUT_SET,
            types::PC_BACKLIGHTS_WATCH,
            types::PC_BACKLIGHT_SET,
            types::PC_RADIO_SET,
            types::MEDIA_COMMAND,
            types::DECK_PRESS,
            types::DECK_IMAGE,
            types::LINUX_UNLOCK_FROM_PHONE,
            types::MIRROR_VIEW_ASK,
            types::ADB_PROVE,
            types::SEND_HELPER_SET,
            types::SEND_HELPER_CLEAR,
            types::DOORBELL_SETUP,
            types::DOORBELL_FORGET,
            types::DOORBELL_VISIT,
            types::DOORBELL_ENOUGH,
            types::WIFI_OFFER,
            types::SD_JOIN,
            types::SD_PACKET,
            types::SD_END,
            types::SD_ENROLL_PHONE,
            types::SD_ENROLL_DONE,
            types::SD_ENROLL_END,
        ] {
            assert!(takes_message(PC, PHONE, t), "{t} from a phone");
            assert!(!takes_message(PC, PC, t), "{t} from a PC");
        }
        for t in
            [types::LINK_OPEN, types::CLIP_SET, types::DEVICE_RING, types::POINTER_ENTER, types::STORAGE_LIST]
        {
            assert!(takes_message(PC, PC, t), "{t}");
        }
    }
}
