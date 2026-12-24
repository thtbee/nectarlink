// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs `nectarlink-core` beside Qt: a small Tokio runtime owns the [`Node`],
//! core events are folded into the [`Hub`], and Qt objects issue commands
//! through [`spawn`]. The UI starts before the node, which comes up in the
//! background (startup is never blocked on the network).

use crate::i18n::tr;
use std::{
    future::Future,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

use nectarlink_core::{DeviceInfo, DeviceKind, LinkState, Node, NodeConfig, Platform};
use tokio::{
    runtime::Runtime,
    sync::{Notify, broadcast::error::RecvError},
};

use crate::state::{Changes, CoreStatus, Hub};

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct CoreHost {
    pub(crate) runtime: Runtime,
    node: OnceLock<Node>,
    /// Signaled once the node is up, or has failed to start.
    started: Notify,
    pub hub: Arc<Hub>,
    pub data_dir: PathBuf,
}

static HOST: OnceLock<CoreHost> = OnceLock::new();

/// The running host. Panics if called before [`start`].
pub fn host() -> &'static CoreHost {
    HOST.get().expect("core host is started in main before Qt")
}

/// The running host, if it has been started (unit tests run without one).
pub fn try_host() -> Option<&'static CoreHost> {
    HOST.get()
}

/// The running host's data directory, if the host has been started.
#[allow(dead_code)]
pub fn try_data_dir() -> Option<&'static std::path::Path> {
    HOST.get().map(|h| h.data_dir.as_path())
}

/// Whether phones on a USB cable are looked for through adb: not when the
/// user turned Use USB debugging off (#439). NECTARLINK_NO_ADB=1 keeps a
/// development copy from reaching phones plugged in over USB, unless
/// NECTARLINK_ADB_ONLY_SERIAL explicitly restricts ADB to an Android emulator.
pub fn adb_enabled() -> bool {
    let only_emulator =
        std::env::var("NECTARLINK_ADB_ONLY_SERIAL").is_ok_and(|s| s.trim().starts_with("emulator-"));
    only_emulator
        || (crate::settings::usb_debugging()
            && std::env::var_os("NECTARLINK_NO_ADB").is_none_or(|v| v != "1"))
}

/// The node, once it has started.
pub fn node() -> Option<Node> {
    HOST.get()?.node.get().cloned()
}

/// The node once it has started, or `None` if it couldn't.
pub async fn wait_for_node() -> Option<Node> {
    let host = host();
    loop {
        // Created before checking, so a signal in between isn't missed.
        let started = host.started.notified();
        if let Some(node) = node() {
            return Some(node);
        }
        if host.hub.read(|s| matches!(s.status, Some(CoreStatus::Failed(_)))) {
            return None;
        }
        started.await;
    }
}

/// Runs a command on the core's runtime.
pub fn spawn(fut: impl Future<Output = ()> + Send + 'static) {
    host().runtime.spawn(fut);
}

/// Creates the runtime and starts the node in the background.
pub fn start(data_dir: PathBuf, platform: Arc<dyn Platform>) -> std::io::Result<&'static CoreHost> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("nectarlink-core")
        .enable_all()
        .build()?;
    let host = CoreHost {
        runtime,
        node: OnceLock::new(),
        started: Notify::new(),
        hub: Hub::new(),
        data_dir: data_dir.clone(),
    };
    if HOST.set(host).is_err() {
        panic!("core host started twice");
    }
    let host = self::host();
    host.hub.update(|s| {
        s.status = Some(CoreStatus::Starting);
        Changes::STATUS
    });
    host.runtime.spawn(run(data_dir, platform));
    Ok(host)
}

/// Computes the PC's advertised capabilities, advertising capture (`mirror.capture`)
/// and input injection (`mirror.input`, `input.inject`) only when enabled for at
/// least one paired device (or actively sharing).
pub fn compute_capabilities(
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(unused_variables))] node: Option<&Node>,
) -> Vec<String> {
    let mut caps = vec![
        "pc.power".into(),
        // Another PC's clipboard lands here (#432); phones already send theirs.
        "clip.write".into(),
        nectarlink_core::PHOTOS_SHOW.into(),
        nectarlink_core::CAMERA_CONTINUITY.into(),
        nectarlink_core::CALLS_SHOW.into(),
        nectarlink_core::CONTACTS_SHOW.into(),
        nectarlink_core::SMS_SHOW.into(),
        nectarlink_core::TOGGLES_SHOW.into(),
        nectarlink_core::MIRROR_VIEW.into(),
        nectarlink_core::MIRROR_LISTEN.into(),
        nectarlink_core::MIRROR_LISTEN_ASK.into(),
        nectarlink_core::MIRROR_VOLUME.into(),
        nectarlink_core::MIC_LISTEN.into(),
        nectarlink_core::RECORDER.into(),
    ];
    #[cfg(target_os = "macos")]
    {
        caps.push(nectarlink_core::PC_AUDIO.into());
        caps.push(nectarlink_core::STORAGE_MOUNT.into());
        caps.push(nectarlink_core::STORAGE_READ.into());
        caps.push(nectarlink_core::STORAGE_WRITE.into());
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        caps.push(nectarlink_core::PC_WAKE.into());
        caps.push("media.control".into());
        caps.push(nectarlink_core::STORAGE_MOUNT.into());
        caps.push(nectarlink_core::STORAGE_READ.into());
        caps.push(nectarlink_core::STORAGE_WRITE.into());
        caps.push(nectarlink_core::DECK_ACTIONS.into());
        caps.push(nectarlink_core::PC_AUDIO.into());
        // Wi-Fi and Bluetooth for phones, where there are any (#636).
        if crate::win::radios::available() {
            caps.push(nectarlink_core::PC_RADIOS.into());
        }
        // Another PC's mouse, over the edge of its screen (D432).
        caps.push(nectarlink_core::MIRROR_POINTER.into());
        caps.push(nectarlink_core::PC_SHUTDOWN.into());
        // Only while hibernation is on: Windows can turn it off (#355).
        if crate::win::shell::can_hibernate() {
            caps.push(nectarlink_core::PC_HIBERNATE.into());
        }
        #[cfg(windows)]
        {
            caps.push(nectarlink_core::PC_RESTART.into());
            caps.push(nectarlink_core::WEBCAM_VIRTUAL.into());
            if crate::webcam::supports_hevc() {
                caps.push(nectarlink_core::WEBCAM_HEVC.into());
                caps.push(nectarlink_core::MIRROR_HEVC.into());
            }
            caps.push(nectarlink_core::MEDIA_STREAM.into());
        }
        #[cfg(target_os = "linux")]
        {
            if crate::win::h264::supports_hevc_hardware() {
                caps.push(nectarlink_core::MIRROR_HEVC.into());
            }
            if crate::win::vcam::dll_path().is_some() || crate::win::vcam::is_registered() {
                caps.push(nectarlink_core::WEBCAM_VIRTUAL.into());
            }
            if crate::win::window_capture::is_available() && crate::pc_mirror::is_capture_available() {
                caps.push(nectarlink_core::MEDIA_STREAM.into());
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if crate::win::vcam::is_available() {
            caps.push(nectarlink_core::WEBCAM_VIRTUAL.into());
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    let mut pc_mirror_enabled = crate::pc_mirror::is_active();
    #[cfg(any(windows, target_os = "linux"))]
    let mut remote_input_enabled = false;
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(node) = node
        && let Ok(devices) = node.paired_devices()
    {
        for d in devices {
            if let Ok(toggles) = node.device_toggles(d.id) {
                for (name, on) in toggles {
                    if on && name == nectarlink_core::PC_MIRROR_TOGGLE {
                        pc_mirror_enabled = true;
                    }
                    if on && name == "remote_input" {
                        remote_input_enabled = true;
                    }
                }
            }
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    if pc_mirror_enabled && crate::pc_mirror::is_capture_available() {
        caps.push(nectarlink_core::MIRROR_CAPTURE.into());
        // Second screen: this PC serving its own screen to a paired phone.
        caps.push(nectarlink_core::MIRROR_PC.into());
        // A phone viewing this PC picks which screen (#442).
        #[cfg(windows)]
        caps.push(nectarlink_core::MIRROR_DISPLAYS.into());
        // Second screen with a stylus (A-delta): Windows takes the pen
        // variant, and only with remote input on. The synthetic pen pointer is
        // still a fallback to touch.
        #[cfg(windows)]
        if remote_input_enabled {
            caps.push(nectarlink_core::MIRROR_PC_PEN.into());
        }
    }
    #[cfg(windows)]
    let input_available = true;
    #[cfg(target_os = "linux")]
    let input_available = crate::win::input::is_available();
    #[cfg(any(windows, target_os = "linux"))]
    if remote_input_enabled && input_available {
        caps.push(nectarlink_core::MIRROR_INPUT.into());
        caps.push(nectarlink_core::INPUT_INJECT.into());
        if crate::gamepad::is_supported() {
            caps.push(nectarlink_core::INPUT_GAMEPAD.into());
        }
        caps.push(nectarlink_core::INPUT_GESTURES.into());
    }
    if crate::win::vcam::is_registered() {
        caps.push(nectarlink_core::WEBCAM_ADDON_VCAM.into());
    }
    // Unlock with phone: only once the credential provider is in place.
    #[cfg(windows)]
    if crate::win::unlock::is_registered() {
        caps.push(nectarlink_core::unlock::PC.into());
        caps.push(nectarlink_core::unlock::FROM_PHONE.into());
        crate::win::unlock::serve();
    }
    #[cfg(target_os = "linux")]
    if crate::win::phone_unlock::available() {
        caps.push(nectarlink_protocol::messages::linux_unlock::CAP_PC.into());
    }
    caps
}

/// Recomputes and broadcasts this PC's advertised capabilities when feature toggles
/// (`pc_mirror`, `remote_input`) or active sessions change.
pub fn refresh_capabilities() {
    let Some(node) = node() else { return };
    spawn(async move {
        let caps = compute_capabilities(Some(&node));
        node.update_power(nectarlink_core::PowerLevel::Basic, caps).await;
    });
}

/// How many times a start that failed on the network is tried again, with
/// the wait before each: at sign-in the network may still be coming up (#466).
const START_RETRIES: [Duration; 3] =
    [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];

async fn run(data_dir: PathBuf, platform: Arc<dyn Platform>) {
    let host = host();
    let wake = crate::win::wol::query_wake_status();
    let config = || {
        let settings = crate::settings::Settings::load(&data_dir);
        // The core can start before the settings are applied: its name is read here.
        crate::settings::set_own_name(settings.own_name.clone());
        let mut config = NodeConfig::new(&data_dir, this_device(), env!("CARGO_PKG_VERSION"));
        config.downloads_dir = Some(downloads_dir());
        config.adb_server = adb_enabled().then_some(nectarlink_core::DEFAULT_ADB_ADDR);
        config.away_mode = settings.away_mode;
        #[cfg(target_os = "linux")]
        {
            config.network_interface = Some(settings.network_interface);
        }
        // This PC's own players, for phones (crate::win::media_sessions).
        config.capabilities = compute_capabilities(None);
        config
    };
    let first = config();
    let initial_caps = first.capabilities.clone();
    #[cfg(windows)]
    let hevc_probe = tokio::task::spawn_blocking(crate::webcam::probe_hevc);
    let mut started = Node::start(first, platform.clone()).await;
    for wait in START_RETRIES {
        match &started {
            Err(e @ nectarlink_core::Error::Network(_)) => {
                tracing::warn!(error = %e, retry_in_s = wait.as_secs(), "core couldn't start; trying again");
                tokio::time::sleep(wait).await;
                started = Node::start(config(), platform.clone()).await;
            }
            _ => break,
        }
    }
    let node = match started {
        Ok(node) => node,
        Err(e) => {
            tracing::error!(error = %e, "core failed to start");
            host.hub.update(|s| {
                s.status = Some(CoreStatus::Failed(e.to_string()));
                Changes::STATUS
            });
            host.started.notify_waiters();
            return;
        }
    };
    let post_start_caps = compute_capabilities(Some(&node));
    #[cfg(windows)]
    let post_start_has_hevc = post_start_caps.iter().any(|c| c == nectarlink_core::WEBCAM_HEVC);
    if post_start_caps != initial_caps {
        node.update_power(nectarlink_core::PowerLevel::Basic, post_start_caps).await;
    }
    node.set_wake_info(wake.info.clone()).await;
    crate::pc_battery::spawn(node.clone());
    // Subscribe before reading the initial state so no event is missed.
    let mut events = node.events();
    let devices = node.paired_devices().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "can't list paired devices");
        Vec::new()
    });
    // A device that never connected hasn't told us what it can do; its
    // features stay "unknown" (not "locked") until its first hello.
    let matrices: Vec<_> = devices
        .iter()
        .filter(|d| !matches!(d.link, LinkState::Offline { last_seen: None }))
        .filter_map(|d| node.capabilities(d.id).ok())
        .collect();
    let toggles: Vec<_> =
        devices.iter().filter_map(|d| node.phone_toggles(d.id).map(|t| (d.id, t))).collect();
    let send_queue = node.send_queue(None).unwrap_or_default();
    let status = CoreStatus::Ready { device_id: node.device_id(), name: this_device().name };
    crate::clipboard::apply_history_setting(&node);
    let mut saved_settings = crate::settings::Settings::load(&data_dir);
    let walkthrough_reconciled = saved_settings.reconcile_walkthrough_for_paired_devices(devices.len());
    if walkthrough_reconciled {
        let _ = saved_settings.save(&data_dir);
    }
    let _ = node.set_timeline_retention(nectarlink_core::TimelineRetention {
        max_days: saved_settings.timeline_retention_days,
        max_entries: nectarlink_core::DEFAULT_TIMELINE_MAX_ENTRIES,
    });
    let _ = host.node.set(node);
    // Existing phone enrollment can only be read after the node is published.
    #[cfg(windows)]
    crate::win::unlock::serve();
    #[cfg(windows)]
    if !post_start_has_hevc {
        spawn(async move {
            if matches!(hevc_probe.await, Ok(true)) {
                refresh_capabilities();
            }
        });
    }
    host.hub.update(|s| {
        let mut changes = s.set_devices(devices);
        for m in matrices {
            changes |= s.set_matrix(m);
        }
        for (id, t) in toggles {
            changes |= s.set_toggles(id, Some(t));
        }
        changes |= s.set_send_queue(send_queue);
        s.status = Some(status);
        s.wake = wake;
        changes |= Changes::STATUS | Changes::CAPABILITIES | Changes::CLIPBOARD | Changes::TIMELINE;
        if walkthrough_reconciled {
            changes |= Changes::PREFS;
        }
        changes
    });
    host.started.notify_waiters();

    host.runtime.spawn(async {
        let mut was_active = false;
        let mut last_sent_at = std::time::Instant::now() - std::time::Duration::from_secs(60);
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            let Some(node) = self::node() else { continue };
            let online_peers: Vec<_> = host.hub.read(|s| {
                s.devices
                    .iter()
                    .filter(|d| matches!(d.link, LinkState::Online { .. }))
                    .map(|d| d.id)
                    .collect()
            });
            if online_peers.is_empty() {
                was_active = false;
                continue;
            }
            // Active quiets the phone's own notification sounds, since this PC
            // shows them: not while its pop-ups are paused (#384).
            let active =
                crate::win::input::is_user_active_within_ms(30_000) && !crate::notifications::paused();
            let should_send = active != was_active
                || (active && last_sent_at.elapsed() >= std::time::Duration::from_secs(30));
            if should_send {
                was_active = active;
                last_sent_at = std::time::Instant::now();
                for peer in online_peers {
                    let node = node.clone();
                    tokio::spawn(async move {
                        let _ = node
                            .set_phone_toggle(
                                peer,
                                "pc_active".into(),
                                nectarlink_core::PhoneToggleValue::Bool(active),
                            )
                            .await;
                    });
                }
            }
        }
    });

    // What the UI was given, so after a lag it gets only what it missed.
    let mut given = nectarlink_core::Resync::new();
    loop {
        match events.recv().await {
            Ok(event) => {
                given.note(&event);
                dispatch(host, &event);
            }
            Err(RecvError::Lagged(missed)) => {
                // Resynchronize what can be re-read; transient events are lost.
                tracing::warn!(missed, "UI fell behind core events; resyncing");
                let devices =
                    host.node.get().map(|n| n.paired_devices().unwrap_or_default()).unwrap_or_default();
                let toggles: Vec<_> = host
                    .node
                    .get()
                    .map(|n| {
                        devices.iter().filter_map(|d| n.phone_toggles(d.id).map(|t| (d.id, t))).collect()
                    })
                    .unwrap_or_default();
                let send_queue =
                    host.node.get().map(|n| n.send_queue(None).unwrap_or_default()).unwrap_or_default();
                host.hub.update(|s| {
                    let mut changes = s.set_devices(devices);
                    for (id, t) in toggles {
                        changes |= s.set_toggles(id, Some(t));
                    }
                    changes |= s.set_send_queue(send_queue);
                    changes
                });
                // Transfers, rings and pairing only ever come as events.
                if let Some(node) = host.node.get() {
                    for event in given.missed(node.latest_state()) {
                        dispatch(host, &event);
                    }
                }
            }
            Err(RecvError::Closed) => return,
        }
    }
}

/// Hands one core event to everything in the app that follows it.
fn dispatch(host: &CoreHost, event: &nectarlink_core::NodeEvent) {
    if matches!(
        event,
        nectarlink_core::NodeEvent::QueueChanged | nectarlink_core::NodeEvent::QueueDroppedOnUnpair { .. }
    ) && let Some(node) = self::node()
    {
        let items = node.send_queue(None).unwrap_or_default();
        host.hub.update(|s| s.set_send_queue(items));
    }
    if let nectarlink_core::NodeEvent::QueueDroppedOnUnpair { peer_name, dropped_count, .. } = event
        && *dropped_count > 0
    {
        crate::bridge::app::show_message(tr!(
            "CoreHost",
            "Dropped %1 queued item(s) for %2 (device unpaired).",
            dropped_count,
            peer_name
        ));
    }
    crate::notifications::apply(event);
    crate::media::on_event(event);
    crate::notifications::update_toasts(event);
    crate::clipboard::on_event(event);
    crate::photos::on_event(event);
    crate::photo_backup::on_event(event);
    crate::continuity_camera::on_event(event);
    crate::calls::on_event(event);
    crate::messages::on_event(event);
    crate::chat::on_event(event);
    crate::badges::on_event(event);
    crate::mirror::on_event(event);
    crate::pc_mirror::on_event(event);
    crate::remote::on_event(event);
    crate::transfers::on_event(event);
    crate::send_to::on_event(event);
    crate::battery::on_event(event);
    crate::update_relay::on_event(event);
    crate::storage::on_event(event);
    crate::webcam::on_event(event);
    crate::phone_mic::on_event(event);
    crate::report_requests::on_event(event);
    crate::automations::on_event(event);
    crate::agents::on_event(event);
    #[cfg(windows)]
    crate::win::pointer_hooks::on_event(event);
    crate::bridge::app::on_home_event(event);
}

/// Where files from phones go: `Downloads\Nectarlink`.
pub fn downloads_dir() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| host().data_dir.join("received")).join("Nectarlink")
}

/// This PC's hostname, its name unless the user gave it another (#648).
pub fn host_name() -> String {
    hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "PC".into())
}

/// The name this PC goes by: the one the user gave it, or its hostname.
pub fn own_name() -> String {
    let given = crate::settings::own_name();
    let given = given.trim();
    if given.is_empty() { host_name() } else { given.to_owned() }
}

/// Tells connected devices this PC's name now, and shows it here (#648).
pub fn rename_this_pc() {
    let name = this_device().name;
    host().hub.update(|s| match &mut s.status {
        Some(CoreStatus::Ready { name: shown, .. }) if *shown != name => {
            *shown = name.clone();
            Changes::STATUS
        }
        _ => Changes::NONE,
    });
    let Some(node) = node() else { return };
    spawn(async move { node.update_device_info(this_device()).await });
}

/// How this PC presents itself to phones.
fn this_device() -> DeviceInfo {
    let name = own_name();
    DeviceInfo {
        name,
        kind: if crate::win::is_laptop() { DeviceKind::Laptop } else { DeviceKind::Desktop },
        os: std::env::consts::OS.into(),
        os_ver: crate::win::os_version(),
        model: None,
        accent: None,
        screen: None,
        install_id: crate::win::machine_guid().as_deref().and_then(nectarlink_core::install_id_from),
    }
}

/// Re-reads physical network adapters and their Wake-on-LAN settings, updates
/// the UI state, and sends updated `pc.wake_info` to connected phones if changed.
pub async fn refresh_wake() {
    let wake = crate::win::wol::query_wake_status();
    let info = wake.info.clone();
    // With no adapter up (Wi-Fi dropping as the PC goes to sleep, a network
    // change in progress) there's nothing to read, not a PC that can't be
    // woken: phones keep the addresses they have, which they need most then.
    let any_up = !wake.adapters.is_empty();
    host().hub.update(|s| s.set_wake(wake));
    if any_up && let Some(node) = node() {
        node.set_wake_info(info).await;
    }
}

/// Stops the node (telling connected devices) and the runtime.
pub fn shutdown() {
    let Some(host) = HOST.get() else { return };
    if let Some(node) = host.node.get().cloned() {
        let done =
            host.runtime.block_on(async { tokio::time::timeout(SHUTDOWN_TIMEOUT, node.shutdown()).await });
        if done.is_err() {
            tracing::warn!("core shutdown timed out");
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn macos_advertises_only_supported_capabilities() {
        let caps = compute_capabilities(None);
        // Ensure unsupported features on macOS are never advertised
        assert!(caps.contains(&nectarlink_core::MIRROR_VIEW.into()), "macOS must advertise mirror.view");
        assert!(caps.contains(&nectarlink_core::MIRROR_LISTEN.into()), "macOS must advertise mirror.listen");
        assert!(!caps.contains(&"media.control".into()), "macOS must not advertise media.control");
        assert_eq!(
            caps.contains(&nectarlink_core::WEBCAM_VIRTUAL.into()),
            crate::win::vcam::is_available(),
            "macOS must advertise camera.virtual only when the virtual camera extension is available"
        );
        assert!(caps.contains(&nectarlink_core::RECORDER.into()), "macOS must advertise recorder");
        assert!(
            !caps.contains(&nectarlink_core::DECK_ACTIONS.into()),
            "macOS must not advertise deck.actions"
        );
        assert!(
            !caps.contains(&nectarlink_core::MEDIA_STREAM.into()),
            "macOS must not advertise media.stream"
        );
        assert!(caps.contains(&nectarlink_core::MIC_LISTEN.into()), "macOS must advertise mic.listen");
        assert!(!caps.contains(&nectarlink_core::PC_WAKE.into()), "macOS must not advertise pc.wake");

        // Ensure supported features on macOS are advertised
        assert!(caps.contains(&"pc.power".into()));
        assert!(caps.contains(&nectarlink_core::PHOTOS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::CAMERA_CONTINUITY.into()));
        assert!(caps.contains(&nectarlink_core::CALLS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::CONTACTS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::SMS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::TOGGLES_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::PC_AUDIO.into()));
        assert!(caps.contains(&nectarlink_core::STORAGE_MOUNT.into()));
        assert!(caps.contains(&nectarlink_core::STORAGE_READ.into()));
        assert!(caps.contains(&nectarlink_core::STORAGE_WRITE.into()));
    }
}
