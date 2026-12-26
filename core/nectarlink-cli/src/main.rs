// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `nectarlink`: a command-line client for development, testing and scripting.
//!
//! It runs its own node with its own identity (separate from the desktop
//! app), so it can pair with phones, PCs or another CLI instance.

use std::{io::Write, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use nectarlink_core::{
    Battery, ConnectionPath, DeviceId, DeviceInfo, DeviceKind, Direction, FeatureState, LinkState, LivePoint,
    LiveSegment, MediaAction, MediaError, MediaPlayer, Node, NodeConfig, NodeEvent, Notification,
    NotificationAction, NotificationChatMessage, NotificationConversation, NotificationError,
    NotificationLive, PairedDevice, PairingEvent, Platform, PowerAction, PowerLevel, ScreenCorners,
    ScreenRect, ScreenShape, SmsAttachment, TaskNotify, TransferState,
    features::{Effort, FEATURES, Role, UnsupportedReason, Upgrade, UpgradeAction},
    notify_limits,
};
use tokio::sync::broadcast::error::RecvError;

/// `println!` for a line that may hold other people's text (a message, a
/// name): escape sequences in it could rewrite the terminal. A line that
/// moves the cursor or rings by itself, with only our own words, is a `println!`.
macro_rules! say {
    ($($arg:tt)*) => {
        println!("{}", $crate::helpers::shown(&format!($($arg)*)))
    };
}

mod daemon;

mod args;
mod commands;
mod demo;
mod helpers;
mod platform;
pub(crate) mod run;

use args::*;
use demo::*;
use helpers::*;
use platform::*;
use run::*;

struct CliWebcamSink {
    peer: DeviceId,
    frames: std::sync::atomic::AtomicU64,
}

impl nectarlink_core::WebcamSink for CliWebcamSink {
    fn config(&self, config: nectarlink_core::WebcamConfig) {
        println!(
            "Webcam stream from {}: {}x{} @ {} fps ({}, {})",
            self.peer.short(),
            config.width,
            config.height,
            config.fps,
            config.camera,
            config.codec
        );
    }
    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        let n = self.frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if keyframe || n <= 5 || n.is_multiple_of(30) {
            println!(
                "Webcam frame #{n} from {}: {} ({} B, pts {} us)",
                self.peer.short(),
                if keyframe { "keyframe" } else { "frame" },
                data.len(),
                time_us
            );
        }
    }
    fn ended(&self) {
        let total = self.frames.load(std::sync::atomic::Ordering::Relaxed);
        println!("Webcam stream from {} ended ({total} frames received).", self.peer.short());
    }
}

fn main() -> Result<()> {
    let code = std::thread::Builder::new()
        .name("main".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(|| -> Result<i32> {
            tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(async {
                let cli = Cli::parse();
                tracing_subscriber::fmt()
                    .with_env_filter(
                        tracing_subscriber::EnvFilter::try_new(&cli.log).unwrap_or_else(|_| "warn".into()),
                    )
                    .with_writer(std::io::stderr)
                    // Said on stderr too, that error would panic when stderr is what's gone.
                    .log_internal_errors(false)
                    .init();

                // Agent commands talk to the running app and never start a node.
                match &cli.command {
                    Command::Mcp { agent, dispatch, toolsets } => {
                        return nectarlink_mcp::cli::mcp(agent, *dispatch, toolsets).await;
                    }
                    Command::Do { action, agent, args, device, pretty } => {
                        return nectarlink_mcp::cli::run(
                            agent,
                            action,
                            args.as_deref(),
                            device.as_deref(),
                            *pretty,
                        )
                        .await;
                    }
                    Command::Actions { agent, pretty } => {
                        return nectarlink_mcp::cli::list(agent, *pretty).await;
                    }
                    Command::Events { agent, kinds, since, once } => {
                        return nectarlink_mcp::cli::events(agent, kinds, *since, *once).await;
                    }
                    _ => {}
                }

                if let Command::NotifyWhen { title, device, target } = &cli.command {
                    return Box::pin(run_notify_when(&cli, title.as_deref(), device.as_deref(), target))
                        .await;
                }

                if let Command::Daemon { config, check } = &cli.command {
                    return daemon::run(config.as_deref(), cli.data_dir.as_deref(), *check).await.map(|()| 0);
                }
                // With a daemon running, these go through it (#731). The
                // testing options configure a node of the command's own.
                let testing = cli.as_phone
                    || cli.localsend
                    || !cli.offers.is_empty()
                    || cli.battery.is_some()
                    || cli.storage_root.is_some()
                    || cli.usb_port.is_some()
                    || cli.adb_server.is_some();
                let (forward, name) = forwardable(&cli.command);
                if (!testing || matches!(cli.command, Command::Status | Command::Stop))
                    && let Some(code) = daemon::forward(cli.data_dir.as_deref(), forward, &name).await?
                {
                    let unused = ignored_by_daemon(&cli);
                    if !unused.is_empty() {
                        eprintln!("The running daemon did this, so {} had no effect.", unused.join(", "));
                    }
                    return Ok(code);
                }

                let node = Box::pin(start_node(&cli)).await?;
                let result = Box::pin(run(&cli, &node)).await;
                node.shutdown().await;
                result.map(|()| 0)
            })
        })?
        .join()
        .unwrap_or_else(|_| bail!("main thread panicked"))?;
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

/// The options that set up a node of the command's own, which a running daemon
/// has already.
fn ignored_by_daemon(cli: &Cli) -> Vec<&'static str> {
    [
        ("--port", cli.port != 0),
        ("--name", cli.name.is_some()),
        ("--away", cli.away),
        ("--downloads-dir", cli.downloads_dir.is_some()),
    ]
    .into_iter()
    .filter_map(|(option, given)| given.then_some(option))
    .collect()
}

/// What a running daemon does for `command`, and the command's name for
/// saying it doesn't.
fn forwardable(command: &Command) -> (Option<daemon::Forward>, String) {
    use daemon::Forward;
    let forward = match command {
        Command::Status => Some(Forward::Status),
        Command::Id => Some(Forward::Id),
        Command::Stop => Some(Forward::Stop),
        Command::Devices { .. } => Some(Forward::Devices),
        Command::Ring { device, off } => Some(Forward::Ring { device: device.clone(), off: *off }),
        Command::Send { device, files, open } => {
            Some(Forward::Send { device: device.clone(), files: files.clone(), open: *open })
        }
        Command::Clip { device, text: Some(text), image: None } => {
            Some(Forward::Clip { device: device.clone(), text: text.clone() })
        }
        Command::Toggle { device, name, state } => Some(Forward::Toggle {
            device: device.clone(),
            name: name.clone(),
            on: state.map(|s| matches!(s, OnOff::On)),
        }),
        Command::Unpair { device } => Some(Forward::Unpair { device: device.clone() }),
        Command::Pair => Some(Forward::Pair),
        _ => None,
    };
    (forward, command_name(command))
}

/// `LinkTest { .. }` → `link-test`, as typed on the command line.
fn command_name(command: &Command) -> String {
    let debug = format!("{command:?}");
    let mut name = String::new();
    for c in debug.chars().take_while(char::is_ascii_alphanumeric) {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push('-');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

async fn start_node(cli: &Cli) -> Result<Node> {
    let data_dir = match &cli.data_dir {
        Some(dir) => dir.clone(),
        None => dirs::data_local_dir().context("no local data directory")?.join("Nectarlink").join("cli"),
    };
    daemon::hold_for_command(&data_dir)?;
    let name = cli.name.clone().unwrap_or_else(|| {
        hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "NectarLink CLI".into())
    });
    let (kind, os, os_ver) = if cli.as_phone {
        (DeviceKind::Phone, "android".into(), "16".into())
    } else {
        (DeviceKind::Desktop, std::env::consts::OS.into(), String::new())
    };
    let is_demo = matches!(cli.command, Command::Demo { .. });
    let screen = if cli.as_phone {
        cli.screen.or_else(|| is_demo.then_some(PhoneScreen::CenterHole)).map(PhoneScreen::to_shape)
    } else {
        None
    };
    let accent = match &cli.accent {
        Some(raw) => Some(0xFF00_0000 | parse_hex_color(raw)?),
        None if cli.as_phone && is_demo => Some(0xFF3F_8F7B),
        None => None,
    };
    let device =
        DeviceInfo { name, kind, os, os_ver, model: None, accent, screen, install_id: None, app: None };
    let power = node_power(cli);
    let mut config = NodeConfig::new(data_dir.clone(), device, env!("CARGO_PKG_VERSION"));
    config.downloads_dir = cli.downloads_dir.clone();
    config.port = cli.port;
    config.localsend_port = cli.localsend_port;
    config.usb_port = cli.usb_port;
    config.adb_server = cli.adb_server;
    config.lan_discovery = !cli.no_lan;
    config.away_mode = cli.away;
    config.power = power;
    if cli.as_phone {
        let storage_root = cli.storage_root.clone().unwrap_or_else(|| data_dir.join("sample-storage"));
        let _ = std::fs::create_dir_all(&storage_root);
        sample_storage_tree(&storage_root);
        let trash_dir = data_dir.join("storage-trash");
        let _ =
            PHONE_STORAGE.set(nectarlink_core::FolderStorage::new(storage_root).with_trash_dir(trash_dir));
        config.capabilities.push(nectarlink_core::STORAGE_READ.into());
        config.capabilities.push(nectarlink_core::STORAGE_WRITE.into());
        config.capabilities.push(nectarlink_core::CAMERA_CAPTURE.into());
    } else {
        config.capabilities.push(nectarlink_core::RECORDER.into());
        config.capabilities.push(nectarlink_core::TOGGLES_SHOW.into());
        config.capabilities.push(nectarlink_core::PC_WAKE.into());
        config.capabilities.push(nectarlink_core::DECK_ACTIONS.into());
        config.capabilities.push(nectarlink_core::PC_AUDIO.into());
        config.capabilities.push(nectarlink_core::STORAGE_MOUNT.into());
        config.capabilities.push(nectarlink_core::WEBCAM_VIRTUAL.into());
        config.capabilities.push(nectarlink_core::WEBCAM_ADDON_VCAM.into());
    }
    let extra_caps = config.capabilities.clone();
    let _ = BASE_CAPS.set(extra_caps.clone());
    let node = Node::start(config, Arc::new(TerminalPlatform)).await.context("failed to start")?;
    if cli.localsend {
        node.use_localsend_for_now();
        ACCEPT_LOCALSEND.store(true, std::sync::atomic::Ordering::Relaxed);
    } else if cli.data_dir.is_none() && node.localsend_enabled() {
        // Earlier versions left it on for good after one use.
        node.set_localsend_enabled(false).context("failed to turn LocalSend off")?;
    }
    if cli.as_phone {
        let _ = TOGGLES_NODE.set(node.clone());
        let _ = node.toggles_changed(sample_toggles()).await;
    } else if is_demo {
        // Demo mode only: a sample PC for showing the phone app without a real one. A
        // normal start must never overwrite a phone's real wake details or Deck state.
        // Documentation-range addresses (RFC 7042 MAC, RFC 5737 network).
        node.set_wake_info(nectarlink_core::PcWakeInfo {
            macs: vec!["02:00:5e:10:00:01".into()],
            broadcasts: vec!["192.0.2.255".into()],
        })
        .await;
        let _ = node
            .set_deck_state(nectarlink_core::DeckState {
                playing: false,
                volume: 75,
                muted: false,
                mic_muted: Some(false),
                output_devices: vec![nectarlink_core::AudioOutputDevice {
                    id: "cli:speakers".into(),
                    name: "Speakers (CLI)".into(),
                    is_default: true,
                }],
                toggles_on: Vec::new(),
                wifi: None,
                bluetooth: None,
                locked: None,
            })
            .await;
    }
    if !cli.offers.is_empty() {
        let mut offers = extra_caps;
        for o in &cli.offers {
            if !offers.contains(o) {
                offers.push(o.clone());
            }
        }
        node.update_power(power, offers).await;
    }
    if let Some(level) = cli.battery.or_else(|| is_demo.then_some(78)) {
        let plugged = cli.charging.then(|| "ac".to_owned());
        node.update_battery(Battery {
            level,
            charging: cli.charging,
            plugged,
            full_in: cli.charging.then_some(cli.full_in).flatten(),
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        })
        .await;
    }
    Ok(node)
}

fn node_power(cli: &Cli) -> PowerLevel {
    match (cli.as_phone, cli.power) {
        (false, _) => PowerLevel::NotApplicable,
        (true, Power::Basic) => PowerLevel::Basic,
        (true, Power::Assist) => PowerLevel::Assist,
        (true, Power::Elevated) => PowerLevel::Elevated,
    }
}

#[cfg(test)]
mod tests;
