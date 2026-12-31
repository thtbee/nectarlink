// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- The registry ----

use Requirement::{AndroidAtLeast, DeviceToggle, Path, PowerAtLeast, WindowsBuildAtLeast};

const fn phone(id: &'static str, unlock: Unlock) -> Requirement {
    Requirement::Cap { role: Role::Phone, id, unlock }
}

const fn desktop(id: &'static str, unlock: Unlock) -> Requirement {
    Requirement::Cap { role: Role::Desktop, id, unlock }
}

const ELEVATED: Unlock = Unlock::Power(PowerLevel::Elevated);

const fn peer(id: &'static str) -> Requirement {
    Requirement::Peer { id, unlock: Unlock::UpdateApp }
}

const fn here(id: &'static str) -> Requirement {
    Requirement::Here { id, unlock: Unlock::UpdateApp }
}

/// What a phone and a tablet (or two phones) do for each other, from this
/// device's side: the other one's battery, ringing it, its notifications
/// shown here, and sending it the clipboard, files and links.
pub const ANDROID_PAIR_FEATURES: &[FeatureDef] = &[
    FeatureDef {
        id: "pair.battery",
        group: FeatureGroup::Device,
        requires: &[peer(cap::DEVICE_BATTERY)],
        partial: None,
    },
    FeatureDef {
        id: "pair.ring",
        group: FeatureGroup::Device,
        requires: &[peer(cap::DEVICE_RING)],
        partial: None,
    },
    FeatureDef {
        id: "pair.notifications",
        group: FeatureGroup::Notifications,
        requires: &[
            Requirement::Peer {
                id: cap::NOTIFY_MIRROR,
                unlock: Unlock::Permission(Permission::NotificationAccess),
            },
            here(cap::NOTIFY_SHOW),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "pair.clipboard",
        group: FeatureGroup::Clipboard,
        requires: &[peer(cap::CLIP_WRITE), DeviceToggle("clipboard")],
        partial: None,
    },
    FeatureDef {
        id: "pair.files",
        group: FeatureGroup::Files,
        requires: &[peer(cap::FILES_TRANSFER), DeviceToggle("files")],
        partial: None,
    },
    FeatureDef {
        id: "pair.links",
        group: FeatureGroup::Device,
        requires: &[peer(cap::LINK_OPEN)],
        partial: None,
    },
    // This device as a touchpad and keyboard for the other one, where it
    // takes input (Elevated there) and lets this device in (#651).
    FeatureDef {
        id: "pair.control",
        group: FeatureGroup::Input,
        requires: &[peer(cap::INPUT_INJECT)],
        partial: None,
    },
    // The other one's screen here, once someone allowed it there. Each time.
    FeatureDef {
        id: "pair.screen",
        group: FeatureGroup::Mirroring,
        requires: &[peer(cap::MIRROR_CAPTURE_PHONE), here(cap::MIRROR_VIEW_PHONE)],
        partial: None,
    },
];
/// What two PCs do for each other (#432), from this PC's side: the other
/// one's battery, ringing it, sending it the clipboard, files and links
/// (#731), and seeing its screen. Like [`ANDROID_PAIR_FEATURES`], the requirements name the other PC.
pub const DESKTOP_PAIR_FEATURES: &[FeatureDef] = &[
    FeatureDef {
        id: "pc.battery",
        group: FeatureGroup::Device,
        requires: &[peer(cap::DEVICE_BATTERY)],
        partial: None,
    },
    FeatureDef {
        id: "pc.ring",
        group: FeatureGroup::Device,
        requires: &[peer(cap::DEVICE_RING)],
        partial: None,
    },
    FeatureDef {
        id: "pc.clipboard",
        group: FeatureGroup::Clipboard,
        requires: &[peer(cap::CLIP_WRITE), DeviceToggle("clipboard")],
        partial: None,
    },
    FeatureDef {
        id: "pc.files",
        group: FeatureGroup::Files,
        requires: &[peer(cap::FILES_TRANSFER), DeviceToggle("files")],
        partial: None,
    },
    // The other PC opens it in its browser, unless its user turned links
    // off for this PC there (its `links` toggle, checked when it arrives).
    FeatureDef {
        id: "pc.links",
        group: FeatureGroup::Device,
        requires: &[peer(cap::LINK_OPEN)],
        partial: None,
    },
    // The other PC's screen in a window here, once its user agrees there
    // (its `pc_screen` toggle, or its question).
    FeatureDef {
        id: "pc.screen",
        group: FeatureGroup::Mirroring,
        requires: &[peer(cap::MIRROR_CAPTURE_PC), here(cap::MIRROR_VIEW)],
        partial: None,
    },
];
const ASSIST: Unlock = Unlock::Power(PowerLevel::Assist);
const UPDATE: Unlock = Unlock::UpdateApp;
pub(super) const LINUX_UNLOCK_REQUIREMENTS: &[Requirement] = &[
    phone(cap::UNLOCK_LINUX_KEY, UPDATE),
    desktop(cap::UNLOCK_LINUX_PC, UPDATE),
    Requirement::PhoneAllows(crate::unlock::TOGGLE),
    DeviceToggle(crate::unlock::TOGGLE),
];
/// `device.unlock_from_phone` with a Linux PC and an iPhone. The PC offers its part
/// only while its lock screen waits for the phone: nothing to update otherwise.
pub(super) const LINUX_UNLOCK_FROM_PHONE_REQUIREMENTS: &[Requirement] = &[
    phone(cap::UNLOCK_LINUX_KEY, UPDATE),
    desktop(cap::UNLOCK_LINUX_FROM_PHONE, UPDATE),
    Requirement::PhoneAllows(crate::unlock::TOGGLE),
    DeviceToggle(crate::unlock::TOGGLE),
];

/// Every feature, in display order. Capability IDs are listed in
/// docs/protocol/capabilities.md.
pub const FEATURES: &[FeatureDef] = &[
    // Device
    FeatureDef {
        id: "device.find_phone",
        group: FeatureGroup::Device,
        requires: &[phone(cap::DEVICE_RING, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.battery",
        group: FeatureGroup::Device,
        requires: &[phone(cap::DEVICE_BATTERY, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.unlock",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::UNLOCK_KEY, UPDATE),
            desktop(cap::UNLOCK_PC, UPDATE),
            Requirement::PhoneAllows("unlock"),
            DeviceToggle("unlock"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "device.unlock_from_phone",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::UNLOCK_KEY, UPDATE),
            desktop(cap::UNLOCK_PC_FROM_PHONE, UPDATE),
            Requirement::PhoneAllows("unlock"),
            DeviceToggle("unlock"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_actions",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::PC_POWER, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_hibernate",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::PC_POWER_HIBERNATE, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_shutdown",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::PC_POWER_SHUTDOWN, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_restart",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::PC_POWER_RESTART, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_screen_off",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::PC_POWER_SCREEN_OFF, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_brightness",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::PC_BRIGHTNESS, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.links_to_pc",
        group: FeatureGroup::Device,
        requires: &[desktop(cap::LINK_OPEN, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.links_to_phone",
        group: FeatureGroup::Device,
        requires: &[phone(cap::LINK_OPEN, UPDATE), Requirement::PhoneAllows("links")],
        partial: None,
    },
    // One Wi-Fi network from either to the other (#1781).
    FeatureDef {
        id: "device.wifi_share",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::WIFI_JOIN, UPDATE),
            desktop(cap::WIFI_JOIN, UPDATE),
            Requirement::PhoneAllows(crate::wifi_share::TOGGLE),
            DeviceToggle(crate::wifi_share::TOGGLE),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.dnd",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_DND, Unlock::Permission(Permission::DoNotDisturb)),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.ringer",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_RINGER, UPDATE),
            phone(cap::TOGGLES_DND, Unlock::Permission(Permission::DoNotDisturb)),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone(cap::TOGGLES_RINGER, UPDATE),
                desktop(cap::TOGGLES_SHOW, UPDATE),
                Requirement::PhoneAllows("toggles"),
                DeviceToggle("toggles"),
            ],
            limit: "toggles.limit.silent",
        }),
    },
    FeatureDef {
        id: "toggles.flashlight",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_FLASHLIGHT, Unlock::Power(PowerLevel::Basic)),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.volume",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_VOLUME, UPDATE),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    // Ring, notification and alarm volume (#1447).
    FeatureDef {
        id: "toggles.volumes",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_VOLUMES, UPDATE),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.brightness",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_BRIGHTNESS, Unlock::Permission(Permission::WriteSettings)),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    // Asks for the brightness too, so a phone without the permission says to
    // allow it, and one that has it but no such switch says to update.
    FeatureDef {
        id: "toggles.auto_brightness",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_BRIGHTNESS, Unlock::Permission(Permission::WriteSettings)),
            phone(cap::TOGGLES_AUTO_BRIGHTNESS, UPDATE),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.wifi",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_WIFI, ELEVATED),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.bluetooth",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_BLUETOOTH, ELEVATED),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.location",
        group: FeatureGroup::Device,
        requires: &[
            phone(cap::TOGGLES_LOCATION, ELEVATED),
            desktop(cap::TOGGLES_SHOW, UPDATE),
            Requirement::PhoneAllows("toggles"),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    // Notifications
    FeatureDef {
        id: "notifications.mirror",
        group: FeatureGroup::Notifications,
        requires: &[
            phone(cap::NOTIFY_MIRROR, Unlock::Permission(Permission::NotificationAccess)),
            Requirement::PhoneAllows("notifications"),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "notifications.reply",
        group: FeatureGroup::Notifications,
        requires: &[
            phone(cap::NOTIFY_REPLY, Unlock::Permission(Permission::NotificationAccess)),
            Requirement::PhoneAllows("notifications"),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "notifications.sensitive",
        group: FeatureGroup::Notifications,
        requires: &[
            phone(cap::NOTIFY_SENSITIVE, ELEVATED),
            Requirement::PhoneAllows("notifications"),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    // Messages & calls
    FeatureDef {
        id: "messages.sms",
        group: FeatureGroup::Messages,
        requires: &[
            phone(cap::SMS_READ, Unlock::Permission(Permission::Sms)),
            phone(cap::SMS_SEND, Unlock::Permission(Permission::Sms)),
            Requirement::PhoneAllows("messages"),
            DeviceToggle("messages"),
        ],
        partial: None,
    },
    // A copy of the phone's texts, picture messages and call history on the PC (#755).
    FeatureDef {
        id: "messages.backup",
        group: FeatureGroup::Messages,
        requires: &[
            phone(cap::BACKUP_READ, UPDATE),
            desktop(cap::BACKUP_SHOW, UPDATE),
            Requirement::PhoneAllows(crate::backup::TOGGLE),
            DeviceToggle(crate::backup::TOGGLE),
        ],
        partial: None,
    },
    // The phone's contacts as a vCard file on the PC (#1591).
    FeatureDef {
        id: "contacts.backup",
        group: FeatureGroup::Messages,
        requires: &[
            phone(cap::BACKUP_CONTACTS, UPDATE),
            desktop(cap::BACKUP_CONTACTS_SHOW, UPDATE),
            Requirement::PhoneAllows(crate::backup::CONTACTS_TOGGLE),
            DeviceToggle(crate::backup::CONTACTS_TOGGLE),
            phone(cap::CONTACTS_READ, Unlock::Permission(Permission::Contacts)),
            Requirement::PhoneAllows(crate::contacts::TOGGLE),
            DeviceToggle(crate::contacts::TOGGLE),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.alerts",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CALL_STATE, Unlock::Permission(Permission::Phone)),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.control",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CALL_STATE, Unlock::Permission(Permission::Phone)),
            phone(cap::CALL_CONTROL, Unlock::Permission(Permission::Phone)),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.log",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CALL_LOG, Unlock::Permission(Permission::Phone)),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.dial",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CALL_DIAL, Unlock::Permission(Permission::Phone)),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.audio",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CALL_CONTROL, Unlock::Permission(Permission::Phone)),
            // Android 13 lets the shell take a call's sound; before it, no power level helps (#970).
            AndroidAtLeast(13),
            phone(cap::CALL_AUDIO, ELEVATED),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
            DeviceToggle("call_audio"),
        ],
        partial: None,
    },
    // An app's voice chat: no phone call, so no phone permission. The PC must
    // play it too: Linux PCs and older apps don't (call.audio.app).
    FeatureDef {
        id: "calls.audio_app",
        group: FeatureGroup::Calls,
        requires: &[
            AndroidAtLeast(13),
            phone(cap::CALL_AUDIO_APP, ELEVATED),
            desktop(cap::CALL_AUDIO_APP, UPDATE),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
            DeviceToggle("call_audio"),
        ],
        partial: None,
    },
    // A PC's "Test call audio": no call, nothing the phone has to allow beyond the toggles.
    FeatureDef {
        id: "calls.audio_test",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CALL_AUDIO_TEST, UPDATE),
            Requirement::PhoneAllows("calls"),
            DeviceToggle("calls"),
            DeviceToggle("call_audio"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "contacts.read",
        group: FeatureGroup::Calls,
        requires: &[
            phone(cap::CONTACTS_READ, Unlock::Permission(Permission::Contacts)),
            Requirement::PhoneAllows("contacts"),
            DeviceToggle("contacts"),
        ],
        partial: None,
    },
    // Clipboard
    FeatureDef {
        id: "clipboard.pc_to_phone",
        group: FeatureGroup::Clipboard,
        requires: &[
            phone(cap::CLIP_WRITE, UPDATE),
            Requirement::PhoneAllows("clipboard"),
            DeviceToggle("clipboard"),
            Requirement::PhoneAllows("clipboard_receive"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "clipboard.auto_phone_to_pc",
        group: FeatureGroup::Clipboard,
        requires: &[
            phone(cap::CLIP_READ_AUTO, ELEVATED),
            Requirement::PhoneAllows("clipboard"),
            DeviceToggle("clipboard"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone(cap::CLIP_SHARE, UPDATE),
                Requirement::PhoneAllows("clipboard"),
                DeviceToggle("clipboard"),
            ],
            limit: "clipboard.limit.manual",
        }),
    },
    // Files & photos
    FeatureDef {
        id: "files.send",
        group: FeatureGroup::Files,
        requires: &[
            phone(cap::FILES_TRANSFER, UPDATE),
            desktop(cap::FILES_TRANSFER, UPDATE),
            DeviceToggle("files"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "files.recent_photos",
        group: FeatureGroup::Files,
        requires: &[
            phone(cap::PHOTOS_READ, Unlock::Permission(Permission::Photos)),
            Requirement::PhoneAllows("photos"),
            DeviceToggle("photos"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "files.recordings",
        group: FeatureGroup::Files,
        requires: &[
            phone(cap::FILES_TRANSFER, UPDATE),
            desktop(cap::RECORDER, UPDATE),
            DeviceToggle("recordings"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "files.storage",
        group: FeatureGroup::Files,
        requires: &[
            phone(cap::STORAGE_READ, Unlock::Permission(Permission::Storage)),
            phone(cap::STORAGE_WRITE, Unlock::Permission(Permission::Storage)),
            desktop(cap::STORAGE_MOUNT, UPDATE),
            Requirement::PhoneAllows("storage"),
            DeviceToggle("storage"),
        ],
        partial: None,
    },
    // The phone's folders in the PC app (the Files view, the Messages attach
    // picker), without mounting its storage: the PC's `storage` switch is
    // about the mount only.
    FeatureDef {
        id: "files.browse_phone",
        group: FeatureGroup::Files,
        requires: &[
            phone(cap::STORAGE_READ, Unlock::Permission(Permission::Storage)),
            Requirement::PhoneAllows("storage"),
        ],
        partial: None,
    },
    // Mirroring
    FeatureDef {
        id: "mirroring.view",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_CAPTURE, UPDATE),
            desktop(cap::MIRROR_VIEW, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirror.windows",
        group: FeatureGroup::Mirroring,
        requires: &[desktop(cap::MIRROR_WINDOWS, UPDATE), phone(cap::MIRROR_VIEW, UPDATE)],
        partial: None,
    },
    // The PC's webcam in the PC-screen viewer, instead of its screen.
    FeatureDef {
        id: "mirror.camera",
        group: FeatureGroup::Mirroring,
        requires: &[desktop(cap::MIRROR_CAMERA, UPDATE), phone(cap::MIRROR_VIEW, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.control",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_CAPTURE, UPDATE),
            phone(cap::MIRROR_INPUT, ASSIST),
            desktop(cap::MIRROR_VIEW, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.app_windows",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_VIRTUAL_DISPLAY, ELEVATED),
            PowerAtLeast(PowerLevel::Elevated),
            AndroidAtLeast(11),
            desktop(cap::MIRROR_VIEW, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.audio",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_AUDIO, ELEVATED),
            desktop(cap::MIRROR_LISTEN, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone(cap::MIRROR_AUDIO_PLAYBACK, UPDATE),
                desktop(cap::MIRROR_LISTEN, UPDATE),
                Requirement::PhoneAllows("mirroring"),
                DeviceToggle("mirroring"),
            ],
            limit: "mirroring.limit.audio_some_apps",
        }),
    },
    // Uninstalling a phone app from the PC (D349).
    FeatureDef {
        id: "mirroring.app_uninstall",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_APPS_UNINSTALL, ELEVATED),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Looking after a phone's apps from the PC (#762): App info, force stop,
    // clear storage, turn off and on. No app windows needed (Android Go).
    // Clearing and turning off also wait for the phone's own switch, which
    // the phone checks each time.
    FeatureDef {
        id: "mirroring.app_manage",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_APPS_MANAGE, ELEVATED),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Every app on the phone, preinstalled ones too, and removing an app for
    // the phone's user (keeping its data or not) and restoring it (#762).
    // The same switch on the phone guards removing and restoring.
    FeatureDef {
        id: "mirroring.app_list_all",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_APPS_ALL, ELEVATED),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Keys and mouse buttons as fingers on a mirrored game (#739): several at
    // once, which only the Elevated shell helper can hold down.
    FeatureDef {
        id: "mirroring.key_mapping",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_CAPTURE, UPDATE),
            phone(cap::MIRROR_TOUCH_MULTI, ELEVATED),
            desktop(cap::MIRROR_VIEW, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // The phone's screen on the PC, started from the phone.
    FeatureDef {
        id: "mirroring.view_from_phone",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_CAPTURE, UPDATE),
            desktop(cap::MIRROR_VIEW_ASK, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Started from the phone (#398).
    FeatureDef {
        id: "mirroring.sound_from_phone",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_SOUND, UPDATE),
            desktop(cap::MIRROR_LISTEN_ASK, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // The phone's sound on its own, played by the PC without a window.
    FeatureDef {
        id: "mirroring.sound",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone(cap::MIRROR_SOUND, UPDATE),
            desktop(cap::MIRROR_LISTEN, UPDATE),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Media
    FeatureDef {
        id: "media.phone_control",
        group: FeatureGroup::Media,
        requires: &[
            phone(cap::MEDIA_CONTROL, Unlock::Permission(Permission::NotificationAccess)),
            desktop(cap::MEDIA_REMOTE, UPDATE),
            Requirement::PhoneAllows("media"),
            DeviceToggle("media"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.pc_control",
        group: FeatureGroup::Media,
        requires: &[
            desktop(cap::MEDIA_CONTROL, UPDATE),
            phone(cap::MEDIA_REMOTE, UPDATE),
            Requirement::PhoneAllows("media"),
            DeviceToggle("media"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.play_on_phone",
        group: FeatureGroup::Media,
        requires: &[
            desktop(cap::MEDIA_STREAM, UPDATE),
            phone(cap::MEDIA_WATCH, UPDATE),
            Requirement::PhoneAllows("media"),
            DeviceToggle("media"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.pc_audio",
        group: FeatureGroup::Media,
        requires: &[desktop(cap::PC_AUDIO, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    // Camera
    FeatureDef {
        id: "camera.webcam",
        group: FeatureGroup::Camera,
        requires: &[
            phone(cap::CAMERA_STREAM, Unlock::Permission(Permission::Camera)),
            desktop(cap::CAMERA_VIRTUAL, UPDATE),
            desktop(cap::ADDON_VCAM, Unlock::Addon("vcam")),
            WindowsBuildAtLeast(19041),
            Requirement::PhoneAllows("webcam"),
            DeviceToggle("webcam"),
        ],
        partial: None,
    },
    // Phone screen as webcam (#1351): the PC feeds the phone's screen
    // mirroring stream into its virtual camera. The phone only shares its
    // screen as it does for a mirror window, so any phone that offers
    // `mirror.capture` (0.1.6 too) works with a PC that offers `camera.screen`.
    FeatureDef {
        id: "camera.webcam_screen",
        group: FeatureGroup::Camera,
        requires: &[
            phone(cap::MIRROR_CAPTURE, UPDATE),
            desktop(cap::CAMERA_SCREEN, UPDATE),
            desktop(cap::CAMERA_VIRTUAL, UPDATE),
            desktop(cap::MIRROR_VIEW, UPDATE),
            Requirement::PhoneAllows("webcam"),
            DeviceToggle("webcam"),
            Requirement::PhoneAllows("mirroring"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.phone_mic",
        group: FeatureGroup::Media,
        requires: &[
            phone(cap::MIC_STREAM, UPDATE),
            desktop(cap::MIC_LISTEN, UPDATE),
            Requirement::PhoneAllows("mic"),
            DeviceToggle("mic"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "camera.continuity",
        group: FeatureGroup::Camera,
        requires: &[
            phone(cap::CAMERA_CAPTURE, Unlock::Permission(Permission::Camera)),
            desktop(cap::CAMERA_CONTINUITY, UPDATE),
            Requirement::PhoneAllows("photos"),
            DeviceToggle("photos"),
        ],
        partial: None,
    },
    // Input
    FeatureDef {
        id: "input.remote",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::INPUT_INJECT, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.gamepad",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::INPUT_GAMEPAD, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.gestures",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::INPUT_GESTURES, UPDATE)],
        partial: None,
    },
    // Keys and mouse buttons that stay down on the PC.
    FeatureDef {
        id: "input.hold",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::INPUT_HOLD, UPDATE)],
        partial: None,
    },
    // The PC's screen magnifier, zoomed from the phone's remote.
    FeatureDef {
        id: "input.magnifier",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::INPUT_MAGNIFIER, UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.deck",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::DECK_ACTIONS, UPDATE)],
        partial: None,
    },
    // A phone's stylus drawing on the PC's screen it is viewing.
    FeatureDef {
        id: "input.pen",
        group: FeatureGroup::Input,
        requires: &[desktop(cap::MIRROR_PEN, UPDATE)],
        partial: None,
    },
    // Away
    FeatureDef {
        id: "remote.pc_files",
        group: FeatureGroup::Remote,
        requires: &[
            desktop(cap::FILES_BROWSE, UPDATE),
            Path(ConnectionPath::Relay),
            DeviceToggle("remote_files"),
        ],
        partial: None,
    },
];
