// SPDX-License-Identifier: GPL-3.0-or-later
//! `Prompts`: what asks the user to act now: this PC ringing, a phone asking
//! to control this PC, view its screen or webcam, or play its sound, and the
//! screen this PC shares.

use std::{pin::Pin, time::Instant};

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList};

use crate::{
    core_host,
    state::{Ask, AskKind, Changes, OPEN_FOR},
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Name of the device making this PC ring ("" when not ringing).
        #[qproperty(QString, ringing_from)]
        #[qproperty(QStringList, ringing_devices)]
        /// Device ID and name of a phone asking to control this PC for the
        /// first time while `remote_input` is off ("" when none).
        #[qproperty(QString, remote_prompt_device_id)]
        #[qproperty(QString, remote_prompt_device_name)]
        /// Device ID and name of a phone asking to view this PC's screen
        /// while `pc_mirror` is off ("" when none), plus active sharing indicator.
        #[qproperty(QString, pc_mirror_prompt_device_id)]
        #[qproperty(QString, pc_mirror_prompt_device_name)]
        /// Whether that phone asks for this PC's webcam rather than its screen.
        #[qproperty(bool, pc_mirror_prompt_camera)]
        /// Device ID and name of a phone asking to play this PC's sound on
        /// itself, not allowed here yet ("" when none).
        #[qproperty(QString, pc_audio_prompt_device_id)]
        #[qproperty(QString, pc_audio_prompt_device_name)]
        /// Which question is open, a new number for each; 0 when none. At
        /// most one of the three devices above is set.
        #[qproperty(i32, ask_id)]
        #[qproperty(bool, pc_mirror_active)]
        #[qproperty(QString, pc_mirror_device_name)]
        #[qproperty(bool, pc_mirror_camera)]
        type Prompts = super::PromptsRust;

        /// Asks a paired device to ring (or stop).
        #[qinvokable]
        fn ring(self: Pin<&mut Prompts>, device: &QString, on: bool);
        /// Stops this PC ringing.
        #[qinvokable]
        fn stop_ringing(self: Pin<&mut Prompts>);
        /// Allows a paired phone to control this PC's mouse and keyboard (from
        /// the one-time prompt sheet).
        #[qinvokable]
        fn allow_remote_input(self: Pin<&mut Prompts>, device: &QString);
        /// Dismisses the one-time remote input prompt without enabling the toggle.
        #[qinvokable]
        fn dismiss_remote_prompt(self: Pin<&mut Prompts>);
        /// Lets a paired phone view this PC's screen, or its webcam with `camera`,
        /// for this session only. Each allow counts only while that very
        /// question is open.
        #[qinvokable]
        fn allow_pc_mirror_once(self: Pin<&mut Prompts>, device: &QString, camera: bool);
        /// The same, and turns on `pc_mirror` (or `pc_camera`) for that device.
        #[qinvokable]
        fn allow_pc_mirror_device(self: Pin<&mut Prompts>, device: &QString, camera: bool);
        /// Dismisses the reverse-mirror consent prompt without allowing screen capture.
        #[qinvokable]
        fn dismiss_pc_mirror_prompt(self: Pin<&mut Prompts>);
        /// Plays this PC's sound on the phone that asked, this time.
        #[qinvokable]
        fn allow_pc_audio_once(self: Pin<&mut Prompts>, device: &QString);
        /// Plays this PC's sound on the phone that asked, and lets it start that itself from now on.
        #[qinvokable]
        fn allow_pc_audio_device(self: Pin<&mut Prompts>, device: &QString);
        /// Turns down a phone's ask to play this PC's sound.
        #[qinvokable]
        fn dismiss_pc_audio_prompt(self: Pin<&mut Prompts>);
        /// Immediately stops sharing this PC's screen with any phone.
        #[qinvokable]
        fn stop_pc_mirror(self: Pin<&mut Prompts>);
    }

    impl cxx_qt::Threading for Prompts {}
    impl cxx_qt::Initialize for Prompts {}
}

#[derive(Default)]
pub struct PromptsRust {
    ringing_from: QString,
    ringing_devices: QStringList,
    remote_prompt_device_id: QString,
    remote_prompt_device_name: QString,
    pc_mirror_prompt_device_id: QString,
    pc_mirror_prompt_device_name: QString,
    pc_mirror_prompt_camera: bool,
    pc_audio_prompt_device_id: QString,
    pc_audio_prompt_device_name: QString,
    ask_id: i32,
    pc_mirror_active: bool,
    pc_mirror_device_name: QString,
    pc_mirror_camera: bool,
}

impl cxx_qt::Initialize for qobject::Prompts {
    fn initialize(self: Pin<&mut Self>) {
        // What AppController's refresh listened to when it set these.
        // Subscribing queues the first refresh: a ring or an ask already
        // waiting at startup shows once App.qml's Connections on Prompts,
        // which attach after this returns, are there to raise the window.
        super::subscribe(
            self.qt_thread(),
            Changes::STATUS
                | Changes::DEVICES
                | Changes::CAPABILITIES
                | Changes::RINGING
                | Changes::REMOTE
                | Changes::TOGGLES
                | Changes::QUEUE,
            Self::refresh,
        );
    }
}

impl qobject::Prompts {
    fn refresh(mut self: Pin<&mut Self>) {
        let (ringing, ringing_devices, ask, pc_mirror_peer_name) = core_host::host().hub.read(|s| {
            let ringing =
                s.ringing_from.map(|id| s.name_of(&id).unwrap_or_else(|| id.short())).unwrap_or_default();
            let ringing_devices: QStringList =
                s.ringing_devices.iter().map(|id| QString::from(&id.to_string())).collect();
            let ask = s.asks.open().map(|a| (a.id, a.kind, a.device.to_string(), s.distinct_name(&a.device)));
            let pc_mirror_peer_name = crate::pc_mirror::active_peer().map(|id| s.distinct_name(&id));
            (ringing, ringing_devices, ask, pc_mirror_peer_name)
        });
        let asked = |kinds: &[AskKind]| {
            let ask = ask.as_ref().filter(|(_, kind, ..)| kinds.contains(kind));
            ask.map(|(_, _, id, name)| (id.clone(), name.clone())).unwrap_or_default()
        };
        let ask_id = ask.as_ref().map_or(0, |(id, ..)| i32::try_from(*id).unwrap_or(i32::MAX));
        let control_asked = ask.as_ref().is_some_and(|(_, kind, ..)| *kind == AskKind::Control);
        let new_ask = ask_id != 0 && ask_id != *self.ask_id();
        self.as_mut().set_ringing_from(QString::from(&ringing));
        self.as_mut().set_ringing_devices(ringing_devices);
        let (prompt_id, prompt_name) = asked(&[AskKind::Control]);
        self.as_mut().set_remote_prompt_device_id(QString::from(&prompt_id));
        self.as_mut().set_remote_prompt_device_name(QString::from(&prompt_name));
        let (mirror_prompt_id, mirror_prompt_name) = asked(&[AskKind::Screen, AskKind::Webcam]);
        let mirror_prompt_camera = ask.as_ref().is_some_and(|(_, kind, ..)| *kind == AskKind::Webcam);
        self.as_mut().set_pc_mirror_prompt_device_id(QString::from(&mirror_prompt_id));
        self.as_mut().set_pc_mirror_prompt_device_name(QString::from(&mirror_prompt_name));
        self.as_mut().set_pc_mirror_prompt_camera(mirror_prompt_camera);
        let (audio_prompt_id, audio_prompt_name) = asked(&[AskKind::Sound]);
        self.as_mut().set_pc_audio_prompt_device_id(QString::from(&audio_prompt_id));
        self.as_mut().set_pc_audio_prompt_device_name(QString::from(&audio_prompt_name));
        // Last of the question's: the sheets open and wait by it.
        self.as_mut().set_ask_id(ask_id);
        if new_ask {
            // App.qml brings the window up for the control question itself.
            if !control_asked {
                super::app::request_activation();
            }
            core_host::spawn(async {
                tokio::time::sleep(OPEN_FOR + std::time::Duration::from_millis(50)).await;
                core_host::host()
                    .hub
                    .update(|s| if s.asks.expire(Instant::now()) { Changes::REMOTE } else { Changes::NONE });
            });
        }
        self.as_mut().set_pc_mirror_active(pc_mirror_peer_name.is_some());
        self.as_mut().set_pc_mirror_device_name(QString::from(&pc_mirror_peer_name.unwrap_or_default()));
        self.as_mut().set_pc_mirror_camera(crate::pc_mirror::is_camera_active());
    }

    pub fn ring(self: Pin<&mut Self>, device: &QString, on: bool) {
        if let Some(id) = super::parse_device(device) {
            super::app::ring_device(id, on);
        }
    }

    pub fn stop_ringing(self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            core_host::spawn(async move { node.stop_ringing().await });
        }
    }

    pub fn allow_remote_input(self: Pin<&mut Self>, device: &QString) {
        if allowed(device, AskKind::Control).is_some() {
            super::app::set_device_switch(device, &QString::from("remote_input"), true);
        }
    }

    pub fn dismiss_remote_prompt(self: Pin<&mut Self>) {
        refuse(&[AskKind::Control]);
    }

    pub fn allow_pc_mirror_once(self: Pin<&mut Self>, device: &QString, camera: bool) {
        if let Some(ask) = allowed(device, view_kind(camera)) {
            show_this_pc(ask, camera);
        }
    }

    pub fn allow_pc_mirror_device(self: Pin<&mut Self>, device: &QString, camera: bool) {
        let Some(ask) = allowed(device, view_kind(camera)) else { return };
        let toggle =
            if camera { nectarlink_core::PC_CAMERA_TOGGLE } else { nectarlink_core::PC_MIRROR_TOGGLE };
        super::app::set_device_switch(device, &QString::from(toggle), true);
        show_this_pc(ask, camera);
    }

    pub fn dismiss_pc_mirror_prompt(self: Pin<&mut Self>) {
        refuse(&[AskKind::Screen, AskKind::Webcam]);
    }

    pub fn allow_pc_audio_once(self: Pin<&mut Self>, device: &QString) {
        if let Some(ask) = allowed(device, AskKind::Sound) {
            crate::deck::play_on_phone(Some(ask.device));
        }
    }

    pub fn allow_pc_audio_device(self: Pin<&mut Self>, device: &QString) {
        if let Some(ask) = allowed(device, AskKind::Sound) {
            crate::deck::allow_pc_audio_phone(ask.device);
            crate::deck::play_on_phone(Some(ask.device));
        }
    }

    pub fn dismiss_pc_audio_prompt(self: Pin<&mut Self>) {
        refuse(&[AskKind::Sound]);
    }

    pub fn stop_pc_mirror(self: Pin<&mut Self>) {
        crate::pc_mirror::stop_all();
    }
}

fn view_kind(camera: bool) -> AskKind {
    if camera { AskKind::Webcam } else { AskKind::Screen }
}

/// The open question, taken with a yes, if it's still `device`'s about `kind`;
/// otherwise nothing is allowed.
fn allowed(device: &QString, kind: AskKind) -> Option<Ask> {
    let id = super::parse_device(device)?;
    let mut ask = None;
    core_host::host().hub.update(|s| {
        ask = s.asks.answer(id, kind, true, Instant::now());
        if ask.is_some() { Changes::REMOTE } else { Changes::NONE }
    });
    if ask.is_none() {
        tracing::info!(?kind, "an answer came for a question that isn't open any more");
    }
    ask
}

/// A no to the open question, if it's one of `kinds`.
fn refuse(kinds: &[AskKind]) {
    core_host::host().hub.update(|s| {
        let open = s.asks.open().map(|a| (a.device, a.kind)).filter(|(_, kind)| kinds.contains(kind));
        let Some((device, kind)) = open else { return Changes::NONE };
        s.asks.answer(device, kind, false, Instant::now());
        Changes::REMOTE
    });
}

/// Lets the device that asked view this PC now. The webcam and the screen are
/// allowed apart.
fn show_this_pc(ask: Ask, camera: bool) {
    if let Some(node) = core_host::node() {
        if camera {
            node.set_pc_camera_session_allowed(ask.device, true);
        } else {
            node.set_pc_mirror_session_allowed(ask.device, true);
        }
    }
    let Some(options) = ask.options else { return core_host::refresh_capabilities() };
    if let Err(reason) = crate::pc_mirror::start(ask.device, options) {
        tracing::warn!(%reason, "can't share this PC's screen");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{bridge_members, camel, initialize_sets, owned, sorted, sources};

    const SOURCES: &[&str] = &["src/bridge/prompts.rs"];

    /// Every property QML reads on Prompts, with its type.
    const PROPERTIES: &[&str] = &[
        "ringingFrom: QString",
        "ringingDevices: QStringList",
        "remotePromptDeviceId: QString",
        "remotePromptDeviceName: QString",
        "pcMirrorPromptDeviceId: QString",
        "pcMirrorPromptDeviceName: QString",
        "pcMirrorPromptCamera: bool",
        "pcAudioPromptDeviceId: QString",
        "pcAudioPromptDeviceName: QString",
        "askId: i32",
        "pcMirrorActive: bool",
        "pcMirrorDeviceName: QString",
        "pcMirrorCamera: bool",
    ];

    #[test]
    fn prompts_keeps_every_property_qml_reads() {
        let members = bridge_members(&sources(SOURCES));
        assert_eq!(sorted(members.properties), sorted(owned(PROPERTIES)));
    }

    #[test]
    fn prompts_keeps_every_invokable_and_signal_qml_calls() {
        let members = bridge_members(&sources(SOURCES));
        let invokables = [
            "ring(&QString, bool)",
            "stopRinging()",
            "allowRemoteInput(&QString)",
            "dismissRemotePrompt()",
            "allowPcMirrorOnce(&QString, bool)",
            "allowPcMirrorDevice(&QString, bool)",
            "dismissPcMirrorPrompt()",
            "allowPcAudioOnce(&QString)",
            "allowPcAudioDevice(&QString)",
            "dismissPcAudioPrompt()",
            "stopPcMirror()",
        ];
        assert_eq!(sorted(members.invokables), sorted(owned(&invokables)));
        assert!(members.signals.is_empty());
    }

    // Before `initialize` runs, every property holds its type's default.
    #[test]
    fn prompts_properties_start_empty() {
        let p = PromptsRust::default();
        let mut declared = Vec::new();
        for (name, value) in [
            ("ringing_from", &p.ringing_from),
            ("remote_prompt_device_id", &p.remote_prompt_device_id),
            ("remote_prompt_device_name", &p.remote_prompt_device_name),
            ("pc_mirror_prompt_device_id", &p.pc_mirror_prompt_device_id),
            ("pc_mirror_prompt_device_name", &p.pc_mirror_prompt_device_name),
            ("pc_audio_prompt_device_id", &p.pc_audio_prompt_device_id),
            ("pc_audio_prompt_device_name", &p.pc_audio_prompt_device_name),
            ("pc_mirror_device_name", &p.pc_mirror_device_name),
        ] {
            assert_eq!(*value, QString::default(), "{name}");
            declared.push(format!("{}: QString", camel(name)));
        }
        for (name, value) in [
            ("pc_mirror_prompt_camera", p.pc_mirror_prompt_camera),
            ("pc_mirror_active", p.pc_mirror_active),
            ("pc_mirror_camera", p.pc_mirror_camera),
        ] {
            assert!(!value, "{name}");
            declared.push(format!("{}: bool", camel(name)));
        }
        assert_eq!(p.ask_id, 0);
        declared.push("askId: i32".to_owned());
        assert_eq!(p.ringing_devices, QStringList::default());
        declared.push("ringingDevices: QStringList".to_owned());
        assert_eq!(sorted(declared), sorted(owned(PROPERTIES)));
    }

    // App.qml raises the window from `Connections { target: Prompts }` on
    // onRingingFromChanged and onRemotePromptDeviceIdChanged. Reading
    // `Prompts` there makes the singleton, and the Connections attach only
    // after initialize returns: a ring or an ask already waiting at startup
    // that initialize set would never reach those handlers. So initialize
    // sets nothing itself and leaves the first refresh to the subscription,
    // which queues it (as AppController did).
    #[test]
    fn prompts_shows_what_is_waiting_after_qml_connects() {
        let source = sources(SOURCES);
        assert!(initialize_sets(&source, "Prompts").is_empty());
        let body = crate::bridge::pins::fn_body(
            &source,
            "impl cxx_qt::Initialize for qobject::Prompts",
            "initialize",
        );
        let code: String = body.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
        assert!(!code.contains(".refresh()"), "initialize refreshes before QML connects:\n{body}");
        assert!(code.contains("super::subscribe(") && code.contains("Self::refresh,"), "{body}");
        let app =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("qml/App.qml"))
                .unwrap();
        let connections = &app[app.find("target: Prompts").expect("App.qml connects to Prompts")..];
        assert!(connections.contains("function onRingingFromChanged()"));
        assert!(connections.contains("function onRemotePromptDeviceIdChanged()"));
    }
}
