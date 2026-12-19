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
        requires: &[peer("device.battery")],
        partial: None,
    },
    FeatureDef {
        id: "pair.ring",
        group: FeatureGroup::Device,
        requires: &[peer("device.ring")],
        partial: None,
    },
    FeatureDef {
        id: "pair.notifications",
        group: FeatureGroup::Notifications,
        requires: &[
            Requirement::Peer {
                id: "notify.mirror",
                unlock: Unlock::Permission(Permission::NotificationAccess),
            },
            here("notify.show"),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "pair.clipboard",
        group: FeatureGroup::Clipboard,
        requires: &[peer("clip.write"), DeviceToggle("clipboard")],
        partial: None,
    },
    FeatureDef {
        id: "pair.files",
        group: FeatureGroup::Files,
        requires: &[peer("files.transfer"), DeviceToggle("files")],
        partial: None,
    },
    FeatureDef {
        id: "pair.links",
        group: FeatureGroup::Device,
        requires: &[peer("link.open")],
        partial: None,
    },
    // This device as a touchpad and keyboard for the other one, where it
    // takes input (Elevated there) and lets this device in (#651).
    FeatureDef {
        id: "pair.control",
        group: FeatureGroup::Input,
        requires: &[peer(crate::remote::INPUT_INJECT)],
        partial: None,
    },
];
/// What two PCs do for each other (#432), from this PC's side: the other
/// one's battery, ringing it, and sending it the clipboard, files and links
/// (#731). Like [`ANDROID_PAIR_FEATURES`], the requirements name the other PC.
pub const DESKTOP_PAIR_FEATURES: &[FeatureDef] = &[
    FeatureDef {
        id: "pc.battery",
        group: FeatureGroup::Device,
        requires: &[peer("device.battery")],
        partial: None,
    },
    FeatureDef {
        id: "pc.ring",
        group: FeatureGroup::Device,
        requires: &[peer("device.ring")],
        partial: None,
    },
    FeatureDef {
        id: "pc.clipboard",
        group: FeatureGroup::Clipboard,
        requires: &[peer("clip.write"), DeviceToggle("clipboard")],
        partial: None,
    },
    FeatureDef {
        id: "pc.files",
        group: FeatureGroup::Files,
        requires: &[peer("files.transfer"), DeviceToggle("files")],
        partial: None,
    },
    // The other PC opens it in its browser, unless its user turned links
    // off for this PC there (its `links` toggle, checked when it arrives).
    FeatureDef { id: "pc.links", group: FeatureGroup::Device, requires: &[peer("link.open")], partial: None },
];
const ASSIST: Unlock = Unlock::Power(PowerLevel::Assist);
const UPDATE: Unlock = Unlock::UpdateApp;
pub(super) const LINUX_UNLOCK_REQUIREMENTS: &[Requirement] = &[
    phone(crate::linux_unlock::KEY, UPDATE),
    desktop(crate::linux_unlock::PC, UPDATE),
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
        requires: &[phone("device.ring", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.battery",
        group: FeatureGroup::Device,
        requires: &[phone("device.battery", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.unlock",
        group: FeatureGroup::Device,
        requires: &[
            phone("unlock.key", UPDATE),
            desktop("unlock.pc", UPDATE),
            Requirement::PhoneAllows("unlock"),
            DeviceToggle("unlock"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "device.unlock_from_phone",
        group: FeatureGroup::Device,
        requires: &[
            phone("unlock.key", UPDATE),
            desktop("unlock.pc.from-phone", UPDATE),
            Requirement::PhoneAllows("unlock"),
            DeviceToggle("unlock"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_actions",
        group: FeatureGroup::Device,
        requires: &[desktop("pc.power", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_hibernate",
        group: FeatureGroup::Device,
        requires: &[desktop("pc.power.hibernate", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_shutdown",
        group: FeatureGroup::Device,
        requires: &[desktop("pc.power.shutdown", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_restart",
        group: FeatureGroup::Device,
        requires: &[desktop(crate::PC_RESTART, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_screen_off",
        group: FeatureGroup::Device,
        requires: &[desktop(crate::PC_SCREEN_OFF, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.links_to_pc",
        group: FeatureGroup::Device,
        requires: &[desktop("link.open", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.links_to_phone",
        group: FeatureGroup::Device,
        requires: &[phone("link.open", UPDATE), Requirement::PhoneAllows("links")],
        partial: None,
    },
    FeatureDef {
        id: "toggles.dnd",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.dnd", Unlock::Permission(Permission::DoNotDisturb)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.ringer",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.ringer", UPDATE),
            phone("toggles.dnd", Unlock::Permission(Permission::DoNotDisturb)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone("toggles.ringer", UPDATE),
                desktop("toggles.show", UPDATE),
                DeviceToggle("toggles"),
            ],
            limit: "toggles.limit.silent",
        }),
    },
    FeatureDef {
        id: "toggles.flashlight",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.flashlight", Unlock::Power(PowerLevel::Basic)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.volume",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.volume", UPDATE),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.brightness",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.brightness", Unlock::Permission(Permission::WriteSettings)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.wifi",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.wifi", ELEVATED),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.bluetooth",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.bluetooth", ELEVATED),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.location",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.location", ELEVATED),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    // Notifications
    FeatureDef {
        id: "notifications.mirror",
        group: FeatureGroup::Notifications,
        requires: &[
            phone("notify.mirror", Unlock::Permission(Permission::NotificationAccess)),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "notifications.reply",
        group: FeatureGroup::Notifications,
        requires: &[
            phone("notify.reply", Unlock::Permission(Permission::NotificationAccess)),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "notifications.sensitive",
        group: FeatureGroup::Notifications,
        requires: &[phone("notify.sensitive", ELEVATED), DeviceToggle("notifications")],
        partial: None,
    },
    // Messages & calls
    FeatureDef {
        id: "messages.sms",
        group: FeatureGroup::Messages,
        requires: &[
            phone("sms.read", Unlock::Permission(Permission::Sms)),
            phone("sms.send", Unlock::Permission(Permission::Sms)),
            DeviceToggle("messages"),
        ],
        partial: None,
    },
    // A copy of the phone's texts, picture messages and call history on the PC (#755).
    FeatureDef {
        id: "messages.backup",
        group: FeatureGroup::Messages,
        requires: &[
            phone(crate::backup::READ, UPDATE),
            desktop(crate::backup::SHOW, UPDATE),
            Requirement::PhoneAllows(crate::backup::TOGGLE),
            DeviceToggle(crate::backup::TOGGLE),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.alerts",
        group: FeatureGroup::Calls,
        requires: &[phone("call.state", Unlock::Permission(Permission::Phone)), DeviceToggle("calls")],
        partial: None,
    },
    FeatureDef {
        id: "calls.control",
        group: FeatureGroup::Calls,
        requires: &[
            phone("call.state", Unlock::Permission(Permission::Phone)),
            phone("call.control", Unlock::Permission(Permission::Phone)),
            DeviceToggle("calls"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.log",
        group: FeatureGroup::Calls,
        requires: &[phone("call.log", Unlock::Permission(Permission::Phone)), DeviceToggle("calls")],
        partial: None,
    },
    FeatureDef {
        id: "calls.dial",
        group: FeatureGroup::Calls,
        requires: &[phone("call.dial", Unlock::Permission(Permission::Phone)), DeviceToggle("calls")],
        partial: None,
    },
    FeatureDef {
        id: "calls.audio",
        group: FeatureGroup::Calls,
        requires: &[
            phone("call.control", Unlock::Permission(Permission::Phone)),
            // Android 13 lets the shell take a call's sound; before it, no power level helps (#970).
            AndroidAtLeast(13),
            phone("call.audio", ELEVATED),
            DeviceToggle("calls"),
            DeviceToggle("call_audio"),
        ],
        partial: None,
    },
    // A PC's "Test call audio": no call, nothing the phone has to allow beyond the toggles.
    FeatureDef {
        id: "calls.audio_test",
        group: FeatureGroup::Calls,
        requires: &[phone("call.audio.test", UPDATE), DeviceToggle("calls"), DeviceToggle("call_audio")],
        partial: None,
    },
    FeatureDef {
        id: "contacts.read",
        group: FeatureGroup::Calls,
        requires: &[
            phone("contacts.read", Unlock::Permission(Permission::Contacts)),
            DeviceToggle("contacts"),
        ],
        partial: None,
    },
    // Clipboard
    FeatureDef {
        id: "clipboard.pc_to_phone",
        group: FeatureGroup::Clipboard,
        requires: &[
            phone("clip.write", UPDATE),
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
            phone("clip.read.auto", ELEVATED),
            Requirement::PhoneAllows("clipboard"),
            DeviceToggle("clipboard"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone("clip.share", UPDATE),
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
            phone("files.transfer", UPDATE),
            desktop("files.transfer", UPDATE),
            DeviceToggle("files"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "files.recent_photos",
        group: FeatureGroup::Files,
        requires: &[phone("photos.read", Unlock::Permission(Permission::Photos)), DeviceToggle("photos")],
        partial: None,
    },
    FeatureDef {
        id: "files.recordings",
        group: FeatureGroup::Files,
        requires: &[phone("files.transfer", UPDATE), desktop("recorder", UPDATE), DeviceToggle("recordings")],
        partial: None,
    },
    FeatureDef {
        id: "files.storage",
        group: FeatureGroup::Files,
        requires: &[
            phone("storage.read", Unlock::Permission(Permission::Storage)),
            phone("storage.write", Unlock::Permission(Permission::Storage)),
            desktop("storage.mount", UPDATE),
            Requirement::PhoneAllows("storage"),
            DeviceToggle("storage"),
        ],
        partial: None,
    },
    // Choosing a file from the phone's folders in a PC app (the Messages
    // attach picker), without mounting its storage.
    FeatureDef {
        id: "files.browse_phone",
        group: FeatureGroup::Files,
        requires: &[
            phone("storage.read", Unlock::Permission(Permission::Storage)),
            Requirement::PhoneAllows("storage"),
            DeviceToggle("storage"),
        ],
        partial: None,
    },
    // Mirroring
    FeatureDef {
        id: "mirroring.view",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.capture", UPDATE),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirror.windows",
        group: FeatureGroup::Mirroring,
        requires: &[desktop("mirror.windows", UPDATE), phone("mirror.view", UPDATE)],
        partial: None,
    },
    // The PC's webcam in the PC-screen viewer, instead of its screen.
    FeatureDef {
        id: "mirror.camera",
        group: FeatureGroup::Mirroring,
        requires: &[desktop("mirror.camera", UPDATE), phone("mirror.view", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.control",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.capture", UPDATE),
            phone("mirror.input", ASSIST),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.app_windows",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.virtual_display", ELEVATED),
            PowerAtLeast(PowerLevel::Elevated),
            AndroidAtLeast(11),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.audio",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.audio", ELEVATED),
            desktop("mirror.listen", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone("mirror.audio.playback", UPDATE),
                desktop("mirror.listen", UPDATE),
                DeviceToggle("mirroring"),
            ],
            limit: "mirroring.limit.audio_some_apps",
        }),
    },
    // Uninstalling a phone app from the PC (D349).
    FeatureDef {
        id: "mirroring.app_uninstall",
        group: FeatureGroup::Mirroring,
        requires: &[phone("mirror.apps.uninstall", ELEVATED), DeviceToggle("mirroring")],
        partial: None,
    },
    // Looking after a phone's apps from the PC (#762): App info, force stop,
    // clear storage, turn off and on. No app windows needed (Android Go).
    // Clearing and turning off also wait for the phone's own switch, which
    // the phone checks each time.
    FeatureDef {
        id: "mirroring.app_manage",
        group: FeatureGroup::Mirroring,
        requires: &[phone("mirror.apps.manage", ELEVATED), DeviceToggle("mirroring")],
        partial: None,
    },
    // Every app on the phone, preinstalled ones too, and removing an app for
    // the phone's user (keeping its data or not) and restoring it (#762).
    // The same switch on the phone guards removing and restoring.
    FeatureDef {
        id: "mirroring.app_list_all",
        group: FeatureGroup::Mirroring,
        requires: &[phone("mirror.apps.all", ELEVATED), DeviceToggle("mirroring")],
        partial: None,
    },
    // Keys and mouse buttons as fingers on a mirrored game (#739): several at
    // once, which only the Elevated shell helper can hold down.
    FeatureDef {
        id: "mirroring.key_mapping",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.capture", UPDATE),
            phone("mirror.touch.multi", ELEVATED),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Started from the phone (#398).
    FeatureDef {
        id: "mirroring.sound_from_phone",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.sound", UPDATE),
            desktop("mirror.listen.ask", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // The phone's sound on its own, played by the PC without a window.
    FeatureDef {
        id: "mirroring.sound",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.sound", UPDATE),
            desktop("mirror.listen", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Media
    FeatureDef {
        id: "media.phone_control",
        group: FeatureGroup::Media,
        requires: &[
            phone("media.control", Unlock::Permission(Permission::NotificationAccess)),
            desktop("media.remote", UPDATE),
            DeviceToggle("media"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.pc_control",
        group: FeatureGroup::Media,
        requires: &[desktop("media.control", UPDATE), phone("media.remote", UPDATE), DeviceToggle("media")],
        partial: None,
    },
    FeatureDef {
        id: "media.play_on_phone",
        group: FeatureGroup::Media,
        requires: &[desktop("media.stream", UPDATE), phone("media.watch", UPDATE), DeviceToggle("media")],
        partial: None,
    },
    FeatureDef {
        id: "media.pc_audio",
        group: FeatureGroup::Media,
        requires: &[desktop("pc.audio", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    // Camera
    FeatureDef {
        id: "camera.webcam",
        group: FeatureGroup::Camera,
        requires: &[
            phone("camera.stream", Unlock::Permission(Permission::Camera)),
            desktop("camera.virtual", UPDATE),
            desktop("addon.vcam", Unlock::Addon("vcam")),
            WindowsBuildAtLeast(19041),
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
            phone("mirror.capture", UPDATE),
            desktop(crate::WEBCAM_SCREEN, UPDATE),
            desktop("camera.virtual", UPDATE),
            desktop("mirror.view", UPDATE),
            DeviceToggle("webcam"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.phone_mic",
        group: FeatureGroup::Media,
        requires: &[
            phone("mic.stream", UPDATE),
            desktop("mic.listen", UPDATE),
            Requirement::PhoneAllows("mic"),
            DeviceToggle("mic"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "camera.continuity",
        group: FeatureGroup::Camera,
        requires: &[
            phone("camera.capture", Unlock::Permission(Permission::Camera)),
            desktop("camera.continuity", UPDATE),
            DeviceToggle("photos"),
        ],
        partial: None,
    },
    // Input
    FeatureDef {
        id: "input.remote",
        group: FeatureGroup::Input,
        requires: &[desktop("input.inject", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.gamepad",
        group: FeatureGroup::Input,
        requires: &[desktop("input.gamepad", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.gestures",
        group: FeatureGroup::Input,
        requires: &[desktop("input.gestures", UPDATE)],
        partial: None,
    },
    // The PC's screen magnifier, zoomed from the phone's remote.
    FeatureDef {
        id: "input.magnifier",
        group: FeatureGroup::Input,
        requires: &[desktop("input.magnifier", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.deck",
        group: FeatureGroup::Input,
        requires: &[desktop("deck.actions", UPDATE)],
        partial: None,
    },
    // A phone's stylus drawing on the PC's screen it is viewing.
    FeatureDef {
        id: "input.pen",
        group: FeatureGroup::Input,
        requires: &[desktop("mirror.pen", UPDATE)],
        partial: None,
    },
    // Away
    FeatureDef {
        id: "remote.pc_files",
        group: FeatureGroup::Remote,
        requires: &[
            desktop("files.browse", UPDATE),
            Path(ConnectionPath::Relay),
            DeviceToggle("remote_files"),
        ],
        partial: None,
    },
];
