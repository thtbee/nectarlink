// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn format_marker_time(ms: u64) -> String {
    let total_secs = ms / 1000;
    let millis = ms % 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}.{millis:03}")
}

pub(crate) fn print_event(node: &Node, event: &NodeEvent) {
    let name = |id: &DeviceId| {
        node.paired_devices()
            .ok()
            .and_then(|ds| ds.into_iter().find(|d| d.id == *id).map(|d| d.info.name))
            .or_else(|| node.localsend_peers().into_iter().find(|p| p.id == *id).map(|p| p.alias))
            .unwrap_or_else(|| id.short())
    };
    match event {
        NodeEvent::LinkChanged { device, link } => say!("{}: {}", name(device), describe_link(link)),
        NodeEvent::Battery { device, battery } => say!(
            "{}: battery {}%{}",
            name(device),
            battery.level,
            if battery.charging { " (charging)" } else { "" }
        ),
        NodeEvent::RemoteRing { device, on: false } => say!("{}: stopped ringing", name(device)),
        NodeEvent::RemoteRing { .. } => {}
        NodeEvent::Ring { device, on } => {
            say!("{}: {}", name(device), if *on { "asked us to ring" } else { "stopped ringing" })
        }
        NodeEvent::DeviceAdded(d) => say!("Paired with {}", d.info.name),
        NodeEvent::DeviceRemoved(id) => say!("{} unpaired", id.short()),
        NodeEvent::PeerInfoChanged { device, info } => {
            say!("{} is now called {}", device.short(), info.name)
        }
        NodeEvent::Discovered(d) => {
            say!("Found nearby: {} ({})", d.name.as_deref().unwrap_or("unnamed"), d.id.short())
        }
        NodeEvent::Capabilities(m) => {
            let available = m.features.values().filter(|s| **s == FeatureState::Available).count();
            say!("{}: {available} of {} features available", name(&m.device), m.features.len())
        }
        NodeEvent::NotificationsReset { device, items } => {
            say!("{}: {} notifications showing", name(device), items.len())
        }
        NodeEvent::NotificationPosted { device, notification: n } => {
            let live = n
                .live
                .as_ref()
                .map(|l| {
                    let mut parts = Vec::new();
                    if let Some(chip) = &l.chip {
                        parts.push(format!("chip={chip:?}"));
                    }
                    if l.indeterminate {
                        parts.push("indeterminate".into());
                    } else if let (Some(p), Some(m)) = (l.progress, l.max) {
                        parts.push(format!("{p}/{m}"));
                    }
                    if !l.segments.is_empty() {
                        parts.push(format!("{} segs", l.segments.len()));
                    }
                    if !l.points.is_empty() {
                        parts.push(format!("{} pts", l.points.len()));
                    }
                    if l.chronometer {
                        parts.push(if l.countdown { "countdown".into() } else { "chrono".into() });
                    }
                    format!(" [live: {}]", parts.join(", "))
                })
                .unwrap_or_default();
            say!(
                "{}: {} · {}{}{}  [key {}]",
                name(device),
                n.app_name,
                n.title.as_deref().or(n.text.as_deref()).unwrap_or_default(),
                n.image.as_ref().map(|i| format!(" (with a picture, {} bytes)", i.len())).unwrap_or_default(),
                live,
                n.key
            );
            for a in &n.actions {
                say!("    action {}: {}{}", a.id, a.title, if a.reply { " (reply)" } else { "" });
            }
        }
        NodeEvent::NotificationRemoved { device, .. } => {
            say!("{}: a notification went away", name(device))
        }
        NodeEvent::ClipboardReceived { device } => {
            let chip = node
                .last_clip_suggestion()
                .filter(|(from, _)| from == device)
                .map(|(_, s)| format!(" [chip: {} ({})]", s.action_label(), s.kind.as_str()))
                .unwrap_or_default();
            say!("{}: sent its clipboard{chip}", name(device));
        }
        NodeEvent::Call { device, call } => say!(
            "{}: {} call {} {}{}{}",
            name(device),
            if call.incoming { "incoming" } else { "outgoing" },
            call.id,
            call.state,
            match (&call.name, &call.number) {
                (Some(n), Some(num)) => format!(" from {n} ({num})"),
                (None, Some(num)) => format!(" from {num}"),
                _ => String::new(),
            },
            match (call.missed, call.photo.is_some(), call.controls) {
                (true, ..) => ", missed".to_owned(),
                (_, _, Some(c)) => format!(
                    " [muted {}, speaker {}, held {}, can hold {}]",
                    c.muted, c.speaker, c.held, c.can_hold
                ),
                (_, true, _) => ", with photo".to_owned(),
                _ => String::new(),
            },
        ),
        NodeEvent::CallLogChanged { device } => say!("{}: call log changed", name(device)),
        NodeEvent::ContactsChanged { device } => say!("{}: contacts changed", name(device)),
        NodeEvent::PhotosChanged { device } => say!("{}: photo library changed", name(device)),
        NodeEvent::PhotoBackupWanted { device } => say!("{}: wants its photos backed up", name(device)),
        NodeEvent::PhotoBackup { device, state } => {
            say!("{}: photo backup {:?}, {} left", name(device), state.step, state.left);
        }
        NodeEvent::PhotoBackupSending { .. } => {}
        NodeEvent::PhoneToggles { device, toggles } => {
            say!("{}: toggles {}", name(device), summarize_toggles(toggles));
        }
        NodeEvent::DeckLayout { device, layout } => {
            let tiles: usize = layout.pages.iter().map(|p| p.tiles.len()).sum();
            say!("{}: deck layout ({} page(s), {tiles} tile(s))", name(device), layout.pages.len());
        }
        NodeEvent::DeckState { device, state } => {
            say!("{}: deck state {}", name(device), summarize_deck_state(state));
        }
        NodeEvent::PcOutputs { device, outputs } => {
            say!("{}: {} audio output(s)", name(device), outputs.len());
        }
        NodeEvent::PcBacklights { device, backlights } => {
            say!("{}: {} screen(s) with a brightness to set", name(device), backlights.len());
        }
        NodeEvent::Proximity { device, view } => match view {
            Some(v) => say!(
                "{}: proximity {} ({}){}",
                name(device),
                v.state.as_str(),
                v.reason.map_or("-", |r| r.as_str()),
                if v.notifications_held() { ", notifications held" } else { "" }
            ),
            None => say!("{}: proximity cleared", name(device)),
        },
        NodeEvent::PhoneWalked { device, away } => {
            say!("{}: {}", name(device), if *away { "moved away" } else { "came back" });
        }
        NodeEvent::ProximityAsked { pc } => {
            say!("{}: asks to change what this phone limits while away", name(pc));
        }
        NodeEvent::WakeInfoChanged { device, can_wake } => {
            let detail = node
                .wake_info(*device)
                .ok()
                .flatten()
                .map(|w| {
                    let b = if w.broadcasts.is_empty() {
                        "255.255.255.255".to_owned()
                    } else {
                        w.broadcasts.join(", ")
                    };
                    format!(" ({} adapter(s), broadcasts: {b})", w.macs.len())
                })
                .unwrap_or_default();
            say!("{}: Wake-on-LAN {}{detail}", name(device), if *can_wake { "ready" } else { "cleared" });
        }
        NodeEvent::RemoteInputRequested { device } => say!(
            "{}: asked to control mouse and keyboard (allow with: nectarlink toggle {} remote_input on)",
            name(device),
            device.short()
        ),
        NodeEvent::PcMirrorRequested { device, .. } => say!(
            "{}: asked to view this PC's screen (allow with: nectarlink toggle {} pc_mirror on, or pc_screen on for a PC)",
            name(device),
            device.short()
        ),
        NodeEvent::StorageRequested { device } => say!(
            "{}: asked to browse phone storage (allow with: nectarlink toggle {} storage on)",
            name(device),
            device.short()
        ),
        NodeEvent::StorageChanged { device, path } => say!(
            "{}: storage folder {} changed",
            name(device),
            if path.is_empty() { "/" } else { path.as_str() }
        ),
        NodeEvent::PhotoAdded { device, photo } => say!(
            "{}: new {} {} ({} bytes, preview {} bytes)",
            name(device),
            if photo.screenshot { "screenshot" } else { "photo" },
            photo.name,
            photo.size,
            photo.thumb.len()
        ),
        NodeEvent::CameraCaptureRequested { device, request_id, mode } => {
            say!("{}: requested Continuity Camera {:?} ({request_id})", name(device), mode)
        }
        NodeEvent::CameraCaptureReceived {
            device, request_id, mode, file_name, data, saved_path, ..
        } => {
            let where_str = saved_path.as_ref().map(|p| format!(" -> {}", p.display())).unwrap_or_default();
            say!(
                "{}: Continuity Camera {:?} {file_name} ({} bytes, {request_id}){where_str}",
                name(device),
                mode,
                data.len()
            );
        }
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => say!(
            "{}: Continuity Camera cancelled ({request_id}{})",
            name(device),
            reason.as_deref().map(|r| format!(": {r}")).unwrap_or_default()
        ),
        NodeEvent::MediaChanged { device, players } if players.is_empty() => {
            say!("{}: nothing playing", name(device));
        }
        NodeEvent::MediaChanged { device, players } => {
            for p in players {
                say!(
                    "{}: {} {} - {} ({}, {} of {}{}) [player {}]",
                    name(device),
                    if p.playing { "▶" } else { "⏸" },
                    p.title.as_deref().unwrap_or("?"),
                    p.artist.as_deref().unwrap_or("?"),
                    p.app,
                    clock(p.position.unwrap_or(0)),
                    clock(p.duration.unwrap_or(0)),
                    if p.art.is_some() { ", with artwork" } else { "" },
                    p.id,
                );
            }
        }
        NodeEvent::Transfer(t) if t.direction == Direction::Incoming => match &t.state {
            TransferState::Requested => {
                let accept = ACCEPT_LOCALSEND.load(std::sync::atomic::Ordering::Relaxed);
                say!(
                    "{}: incoming LocalSend transfer ({} file(s), {} bytes): {}; {}",
                    name(&t.device),
                    t.files,
                    t.total,
                    t.names.join(", "),
                    if accept { "accepting…" } else { "not accepted (use --localsend to take files)" }
                );
                if accept {
                    node.accept_transfer(&t.id);
                }
            }
            TransferState::Done { saved } => {
                for path in saved {
                    if t.recording {
                        if !t.markers.is_empty() {
                            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Recording");
                            let markers_path = path.with_file_name(format!("{stem}.markers.txt"));
                            let mut text = String::new();
                            for (i, m) in t.markers.iter().enumerate() {
                                let label = m.label.as_deref().unwrap_or_default();
                                if label.is_empty() {
                                    text.push_str(&format!(
                                        "{}  Marker {}\n",
                                        format_marker_time(m.at_ms),
                                        i + 1
                                    ));
                                } else {
                                    text.push_str(&format!("{}  {label}\n", format_marker_time(m.at_ms)));
                                }
                            }
                            let _ = std::fs::write(&markers_path, text);
                        }
                        let markers_summary = if t.markers.is_empty() {
                            String::new()
                        } else {
                            let list: Vec<String> = t
                                .markers
                                .iter()
                                .enumerate()
                                .map(|(i, m)| match &m.label {
                                    Some(l) if !l.is_empty() => {
                                        format!("{} ({l})", format_marker_time(m.at_ms))
                                    }
                                    _ => format!("{} (Marker {})", format_marker_time(m.at_ms), i + 1),
                                })
                                .collect();
                            format!(" [markers: {}]", list.join(", "))
                        };
                        say!("{}: received recording {}{markers_summary}", name(&t.device), path.display());
                    } else {
                        say!("{}: received {}", name(&t.device), path.display());
                    }
                }
            }
            TransferState::Failed(why) => say!("{}: a transfer failed ({why:?})", name(&t.device)),
            TransferState::Cancelled => say!("{}: a transfer was cancelled", name(&t.device)),
            _ => {}
        },
        _ => {}
    }
}

fn summarize_toggles(t: &nectarlink_core::PhoneToggles) -> String {
    let yn = |b: bool| if b { "on" } else { "off" };
    let yn_opt = |b: Option<bool>| match b {
        Some(true) => "on",
        Some(false) => "off",
        None => "n/a",
    };
    format!(
        "dnd={} ringer={} flash={} vol={}% bright={}% wifi={} bt={} location={}",
        yn(t.dnd),
        t.ringer,
        yn_opt(t.flashlight),
        t.volume,
        t.brightness,
        yn(t.wifi),
        yn(t.bluetooth),
        yn_opt(t.location),
    )
}

fn summarize_deck_state(state: &nectarlink_core::DeckState) -> String {
    let vol = if state.muted { format!("muted ({}%)", state.volume) } else { format!("{}%", state.volume) };
    let mic = match state.mic_muted {
        Some(true) => "muted",
        Some(false) => "live",
        None => "n/a",
    };
    let media = if state.playing { "playing" } else { "paused" };
    let out = state.default_output_name().map(|n| format!(" output={n:?}")).unwrap_or_default();
    format!("vol={vol} mic={mic} media={media}{out}")
}

pub(crate) fn print_deck(layout: &nectarlink_core::DeckLayout, state: &nectarlink_core::DeckState) {
    say!("State: {}", summarize_deck_state(state));
    if !state.output_devices.is_empty() {
        say!("Audio outputs:");
        for d in &state.output_devices {
            let mark = if d.is_default { "* " } else { "  " };
            say!("  {mark}{}", d.name);
        }
    }
    for (idx, page) in layout.pages.iter().enumerate() {
        if idx > 0 {
            println!();
        }
        say!("Page {}: {} [{}]", idx + 1, page.name, page.id);
        for tile in &page.tiles {
            let status = state.tile_status(&tile.kind).map(|s| format!("  ({s})")).unwrap_or_default();
            say!(
                "  {:<18} {:<22} [{}, {}, {}]{status}",
                tile.id,
                tile.label,
                tile.kind,
                tile.icon,
                tile.color
            );
        }
    }
}

pub(crate) fn print_phone_toggles(
    node: &Node,
    id: DeviceId,
    t: &nectarlink_core::PhoneToggles,
) -> Result<()> {
    let matrix = node.capabilities(id)?;
    let yn = |b: bool| if b { "on" } else { "off" }.to_owned();
    let yn_opt = |b: Option<bool>| match b {
        Some(true) => "on".to_owned(),
        Some(false) => "off".to_owned(),
        None => "n/a".to_owned(),
    };
    let rows = [
        ("dnd", yn(t.dnd), "toggles.dnd"),
        ("ringer", t.ringer.clone(), "toggles.ringer"),
        ("flashlight", yn_opt(t.flashlight), "toggles.flashlight"),
        ("volume", format!("{}%", t.volume), "toggles.volume"),
        ("brightness", format!("{}%", t.brightness), "toggles.brightness"),
        ("wifi", yn(t.wifi), "toggles.wifi"),
        ("bluetooth", yn(t.bluetooth), "toggles.bluetooth"),
        ("location", yn_opt(t.location), "toggles.location"),
    ];
    for (name, val, feat) in rows {
        let note = match matrix.state(feat) {
            Some(FeatureState::Available) => String::new(),
            Some(state) => format!("  ({})", describe_state(&state)),
            None => String::new(),
        };
        say!("{name:<12} {val:<10}{note}");
    }
    Ok(())
}

pub(crate) fn print_capabilities(node: &Node, id: DeviceId) -> Result<()> {
    let matrix = node.capabilities(id)?;
    let mut group = None;
    for def in FEATURES {
        if group != Some(def.group) {
            group = Some(def.group);
            say!("\n{:?}", def.group);
        }
        let state = matrix.state(def.id).context("feature missing from the matrix")?;
        say!("  {:<30} {}", def.id, describe_state(&state));
    }
    Ok(())
}

fn describe_state(state: &FeatureState) -> String {
    match state {
        FeatureState::Available => "✓ available".into(),
        FeatureState::Partial { limit, upgrade: Some(u) } => {
            format!("◐ partial ({limit}); unlock: {}", describe_upgrade(u))
        }
        FeatureState::Partial { limit, upgrade: None } => format!("◐ partial ({limit})"),
        FeatureState::Locked { upgrade } => format!("🔒 {}", describe_upgrade(upgrade)),
        FeatureState::Unsupported { reason } => format!("✗ {}", describe_reason(reason)),
    }
}

fn describe_upgrade(upgrade: &Upgrade) -> String {
    let action = match upgrade.action {
        UpgradeAction::RaisePower(level) => format!("raise the phone to {}", power_name(level)),
        UpgradeAction::GrantPermission(p) => format!("grant the {} permission on the phone", p.as_str()),
        UpgradeAction::EnableAddon("pc_screen") => "set up screen sharing on that PC".into(),
        UpgradeAction::EnableAddon(addon) => format!("install the {addon} add-on"),
        UpgradeAction::EnablePath(ConnectionPath::Relay) => "turn on Away mode".into(),
        UpgradeAction::EnablePath(path) => format!("enable the {path:?} connection"),
        UpgradeAction::EnableDeviceToggle(t) => format!("allow {t} (nectarlink toggle <device> {t} on)"),
        UpgradeAction::AllowOnPhone(t) => format!("allow {t} for this PC on the phone"),
        UpgradeAction::UpdateApp(Role::Phone) => "update the app on the phone".into(),
        UpgradeAction::UpdateApp(Role::Desktop) => "update the app on the PC".into(),
        UpgradeAction::SetUpBluetooth => "set the iPhone up over Bluetooth in the PC's app".into(),
    };
    match upgrade.effort {
        Effort::Instant => action,
        Effort::Minutes(n) => format!("{action} · ~{n} min"),
    }
}

fn describe_reason(reason: &UnsupportedReason) -> String {
    match reason {
        UnsupportedReason::DeviceKinds => "needs a phone paired with a PC".into(),
        UnsupportedReason::AndroidTooOld { needs } => format!("needs Android {needs} or newer"),
        UnsupportedReason::WindowsTooOld { needs_build } => {
            format!("needs Windows build {needs_build} or newer")
        }
        UnsupportedReason::NotOnThisDevice => "not available on this phone".into(),
        UnsupportedReason::HarmonyOs => "HarmonyOS doesn't allow it on this phone".into(),
        UnsupportedReason::Headless => "not on a server without a screen".into(),
        UnsupportedReason::NotOnIphone => "iPhone doesn't allow it".into(),
        UnsupportedReason::NotYetOnIphone => "not on iPhone yet".into(),
    }
}

fn power_name(level: PowerLevel) -> &'static str {
    match level {
        PowerLevel::Assist => "Assist",
        PowerLevel::Elevated => "Elevated",
        _ => "Basic",
    }
}

pub(crate) fn print_device(d: &PairedDevice) {
    let wake = if d.can_wake { "  [wake]" } else { "" };
    say!(
        "{:<24} {:<10} {}  {}{wake}",
        d.info.name,
        format!("{:?}", d.info.kind),
        describe_link(&d.link),
        d.id
    );
}

pub(crate) fn describe_link(link: &LinkState) -> String {
    match link {
        LinkState::Online { path, rtt_ms } => format!("online ({path:?}, {rtt_ms} ms)"),
        LinkState::Connecting => "connecting".into(),
        LinkState::Offline { .. } => "offline".into(),
    }
}

/// A link test in one line: "USB network, round trip 1.2 ms (p95 1.9 ms),
/// 310 Mbit/s up, 290 Mbit/s down".
pub(crate) fn link_test_line(test: &nectarlink_core::LinkTest) -> String {
    use nectarlink_core::ThroughputSkipped;
    let path = match test.path {
        ConnectionPath::Lan => "local network",
        ConnectionPath::Usb => "USB (adb)",
        ConnectionPath::UsbNetwork => "USB network",
        ConnectionPath::Relay => "relay",
        ConnectionPath::Bluetooth => "Bluetooth",
    };
    let mut line = format!("{path}, round trip {:.1} ms (p95 {:.1} ms)", test.rtt_p50_ms, test.rtt_p95_ms);
    if test.lost > 0 {
        line.push_str(&format!(", {} of {} pings lost", test.lost, test.lost + test.samples));
    }
    let speed = |mbps: Option<f64>| mbps.map_or_else(|| "?".to_owned(), |m| format!("{m:.0}"));
    match test.skipped {
        None => line.push_str(&format!(
            ", {} Mbit/s up, {} Mbit/s down",
            speed(test.up_mbps),
            speed(test.down_mbps)
        )),
        Some(ThroughputSkipped::Relay) => {
            line.push_str("; speed not tested through a relay (add --over-relay)")
        }
        Some(ThroughputSkipped::Internet) => {
            line.push_str("; speed not tested over the internet (add --over-relay)")
        }
        Some(ThroughputSkipped::Bluetooth) => line.push_str("; speed not tested over Bluetooth"),
        Some(ThroughputSkipped::Unsupported) => line.push_str("; speed not tested: the other app is too old"),
        Some(ThroughputSkipped::Busy) => line.push_str("; speed not tested: a test is already running"),
        Some(ThroughputSkipped::Failed) => line.push_str(&format!(
            "; the speed test broke off ({} Mbit/s up, {} Mbit/s down)",
            speed(test.up_mbps),
            speed(test.down_mbps)
        )),
    }
    line
}

pub(crate) fn print_qr(data: &str) {
    match qrcode::QrCode::new(data.as_bytes()) {
        Ok(code) => {
            let image = code
                .render::<qrcode::render::unicode::Dense1x2>()
                .dark_color(qrcode::render::unicode::Dense1x2::Light)
                .light_color(qrcode::render::unicode::Dense1x2::Dark)
                .quiet_zone(true)
                .build();
            say!("{image}");
        }
        Err(e) => tracing::warn!(error = %e, "could not render QR code"),
    }
}
