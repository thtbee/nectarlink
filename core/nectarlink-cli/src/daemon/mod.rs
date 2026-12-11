// SPDX-License-Identifier: GPL-3.0-or-later
//! `nectarlink daemon`: NectarLink on a server or NAS without a screen (#731).
//!
//! It keeps one node online with its own identity and data folder, offers
//! other devices only what it really does (files, ringing it, and text when
//! the config asks for it), and answers the one-shot commands (`status`,
//! `send`, `pair`…) over a private control channel ([`control`]), so they
//! never start a second node on its identity.

mod config;
mod control;
mod rpc;

use std::{
    collections::HashMap,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use nectarlink_core::{
    DeviceId, DeviceInfo, DeviceKind, Direction, LinkState, Node, NodeConfig, NodeEvent, PairingEvent,
    Platform, TransferState,
};
use tokio::sync::broadcast::error::RecvError;

pub(crate) use config::ClipboardMode;

/// The file a running daemon keeps locked in its data folder.
const LOCK_FILE: &str = "daemon.lock";

/// Runs the daemon until Ctrl+C, SIGTERM or `nectarlink stop`. With `check`,
/// prints the settings it would use and returns.
pub(crate) async fn run(config_flag: Option<&Path>, data_dir: Option<&Path>, check: bool) -> Result<()> {
    let (path, required) = config::config_path(config_flag)?;
    let config = config::load(&path, required, data_dir, &config::Defaults::of_this_computer())?;
    if check {
        print!("{}", config.describe());
        return Ok(());
    }

    std::fs::create_dir_all(&config.data_dir)
        .with_context(|| format!("can't create {}", config.data_dir.display()))?;
    let _lock = lock(&config.data_dir)?;
    std::fs::create_dir_all(&config.folder)
        .with_context(|| format!("can't create {}", config.folder.display()))?;

    let device = DeviceInfo {
        name: config.name.clone(),
        kind: DeviceKind::Server,
        os: std::env::consts::OS.into(),
        os_ver: String::new(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
    };
    let mut node_config = NodeConfig::new(config.data_dir.clone(), device, env!("CARGO_PKG_VERSION"));
    node_config.downloads_dir = Some(config.folder.clone());
    node_config.port = config.port;
    node_config.lan_discovery = config.lan;
    node_config.away_mode = config.away;
    // Only what it does: the core adds files and ringing for a server.
    node_config.capabilities = match config.clipboard {
        ClipboardMode::Off => Vec::new(),
        ClipboardMode::File(_) | ClipboardMode::Command(_) => vec!["clip.write".into()],
    };
    let platform = Arc::new(HeadlessPlatform::new(config.clipboard.clone()));
    let node = Node::start(node_config, platform).await.context("failed to start")?;

    let mut listener = match control::Listener::bind(&config.data_dir) {
        Ok(listener) => listener,
        Err(e) => {
            node.shutdown().await;
            return Err(e);
        }
    };
    eprintln!(
        "NectarLink is running as {} ({}). Received files go to {}.",
        config.name,
        node.device_id(),
        config.folder.display()
    );
    if node.paired_devices().map(|d| d.is_empty()).unwrap_or(false) {
        eprintln!("Nothing is paired yet: run `nectarlink pair` to pair a phone or PC.");
    }

    let stop = Arc::new(tokio::sync::Notify::new());
    let log = tokio::spawn(log_events(node.clone()));
    let state = Arc::new(rpc::DaemonState { config: config.clone(), stop: stop.clone() });
    // Listening for signals from the start, so none is missed between calls.
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    let result = loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(stream) => {
                    let node = node.clone();
                    let state = state.clone();
                    tokio::spawn(async move { rpc::serve(node, state, stream).await });
                }
                Err(e) => break Err(e),
            },
            () = stop.notified() => break Ok(()),
            () = &mut shutdown => break Ok(()),
        }
    };
    drop(listener);
    eprintln!("NectarLink is stopping.");
    log.abort();
    node.shutdown().await;
    result
}

/// Ctrl+C, or SIGTERM from systemd.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Locks `data_dir` for this daemon: a second one (or a one-shot command)
/// on the same identity refuses to start.
fn lock(data_dir: &Path) -> Result<std::fs::File> {
    let path = data_dir.join(LOCK_FILE);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .with_context(|| format!("can't open {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            bail!("a NectarLink daemon is already running for {}", data_dir.display())
        }
        Err(std::fs::TryLockError::Error(e)) => {
            Err(e).with_context(|| format!("can't lock {}", path.display()))
        }
    }
}

/// Fails when a daemon holds `data_dir`, so a one-shot command doesn't run
/// a second node on its identity.
pub(crate) fn ensure_no_daemon(data_dir: &Path) -> Result<()> {
    let Ok(file) = std::fs::OpenOptions::new().write(true).open(data_dir.join(LOCK_FILE)) else {
        return Ok(());
    };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => bail!(
            "`nectarlink daemon` is using {}; stop it first, or pass --data-dir for another identity",
            data_dir.display()
        ),
        // Unlocked when `file` closes.
        Ok(()) | Err(std::fs::TryLockError::Error(_)) => Ok(()),
    }
}

/// The data folder a command means: `--data-dir` (or `NECTARLINK_DATA_DIR`),
/// else the daemon's from its config. `None` when the config can't be read.
fn daemon_data_dir(data_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = data_dir {
        return Some(dir.to_path_buf());
    }
    let (path, required) = config::config_path(None).ok()?;
    config::load(&path, required, None, &config::Defaults::of_this_computer()).ok().map(|c| c.data_dir)
}

/// A one-shot command for the running daemon.
#[derive(Debug)]
pub(crate) enum Forward {
    Status,
    Devices,
    Ring { device: String, off: bool },
    Send { device: String, files: Vec<PathBuf>, open: bool },
    Clip { device: String, text: String },
    Toggle { device: String, name: Option<String>, on: Option<bool> },
    Unpair { device: String },
    Pair,
    Stop,
}

/// Sends `command` to a daemon if one runs for `data_dir` (see
/// [`daemon_data_dir`]). `Ok(None)`: no daemon answered, so the command runs
/// its own node as before. `unsupported` names a command a daemon can't run
/// yet: with one running, that's an error that says so.
pub(crate) async fn forward(
    data_dir: Option<&Path>,
    command: Option<Forward>,
    unsupported: &str,
) -> Result<Option<i32>> {
    let dir = daemon_data_dir(data_dir);
    let stream = match &dir {
        Some(dir) => control::connect(dir).await,
        None => None,
    };
    let Some(stream) = stream else {
        return match command {
            Some(Forward::Status | Forward::Stop) => {
                println!("No NectarLink daemon is running. Start one with `nectarlink daemon`.");
                Ok(Some(1))
            }
            _ => Ok(None),
        };
    };
    let Some(command) = command else {
        bail!(
            "`nectarlink daemon` is running, and `{unsupported}` doesn't go through it yet. Stop the daemon, \
             or pass --data-dir to use another identity."
        );
    };
    rpc::call(stream, command).await.map(Some)
}

/// The daemon's platform: no screen, no clipboard of its own.
#[derive(Debug)]
struct HeadlessPlatform {
    clipboard: ClipboardMode,
    /// One text at a time into the clipboard file.
    writing: Mutex<()>,
}

/// How long the clipboard command may run before it's stopped.
const CLIPBOARD_COMMAND_LIMIT: Duration = Duration::from_secs(60);

impl HeadlessPlatform {
    fn new(clipboard: ClipboardMode) -> Self {
        HeadlessPlatform { clipboard, writing: Mutex::new(()) }
    }
}

impl Platform for HeadlessPlatform {
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        match &self.clipboard {
            ClipboardMode::Off => Err("this server doesn't take text".into()),
            ClipboardMode::File(path) => {
                let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
                append_clip(path, text, now_secs())
                    .map_err(|e| format!("can't write the clipboard file: {e}"))
            }
            ClipboardMode::Command(argv) => run_clip_command(argv, text),
        }
    }

    /// Passwords and the like are never written to a file or given to a
    /// command on a server.
    fn set_clipboard_private(&self, _text: &str) -> Result<(), String> {
        Err("this server doesn't keep passwords".into())
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Adds `text` to the end of the clipboard file, under a line with the time.
fn append_clip(path: &Path, text: &str, at: u64) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    let mut entry = format!("--- {}\n{text}", utc_stamp(at));
    if !entry.ends_with('\n') {
        entry.push('\n');
    }
    file.write_all(entry.as_bytes())
}

/// Starts the clipboard command with `text` on its input. It runs on its
/// own; the sender doesn't wait for it.
fn run_clip_command(argv: &[String], text: &str) -> Result<(), String> {
    let (program, args) = argv.split_first().ok_or("no clipboard command")?;
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("can't run the clipboard command: {e}"))?;
    let mut stdin = child.stdin.take();
    let text = text.to_owned();
    std::thread::Builder::new()
        .name("clipboard-command".into())
        .spawn(move || {
            if let Some(stdin) = stdin.as_mut() {
                let _ = stdin.write_all(text.as_bytes());
            }
            drop(stdin);
            let started = std::time::Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(status)) if !status.success() => {
                        eprintln!("The clipboard command ended with {status}.");
                        return;
                    }
                    Ok(Some(_)) => return,
                    Ok(None) if started.elapsed() >= CLIPBOARD_COMMAND_LIMIT => {
                        let _ = child.kill();
                        let _ = child.wait();
                        eprintln!("The clipboard command took over a minute and was stopped.");
                        return;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                    Err(_) => return,
                }
            }
        })
        .map_err(|e| format!("can't wait for the clipboard command: {e}"))?;
    Ok(())
}

/// `secs` since 1970 as `YYYY-MM-DD HH:MM:SS UTC`.
fn utc_stamp(secs: u64) -> String {
    let days = secs / 86_400;
    let rest = secs % 86_400;
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", rest / 3600, (rest % 3600) / 60, rest % 60)
}

/// A paired device's name, for the log.
fn name_of(node: &Node, id: DeviceId) -> String {
    node.paired_devices()
        .ok()
        .and_then(|devices| devices.into_iter().find(|d| d.id == id))
        .map(|d| d.info.name)
        .unwrap_or_else(|| id.short())
}

/// Logs what happens to stderr (journald keeps it): connections, what
/// arrived and from whom. Never file names or texts.
async fn log_events(node: Node) {
    let mut events = node.events();
    let mut online: HashMap<DeviceId, bool> = HashMap::new();
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        match event {
            NodeEvent::LinkChanged { device, link } => {
                let now = matches!(link, LinkState::Online { .. });
                if online.insert(device, now).unwrap_or(false) != now {
                    let name = name_of(&node, device);
                    if now {
                        eprintln!("{name} connected.");
                    } else if matches!(link, LinkState::Offline { .. }) {
                        eprintln!("{name} disconnected.");
                    }
                }
            }
            NodeEvent::Pairing(PairingEvent::Paired(d)) => eprintln!("Paired with {}.", d.info.name),
            NodeEvent::DeviceRemoved(device) => {
                online.remove(&device);
                eprintln!("A device was unpaired.");
            }
            NodeEvent::Ring { device, on: true } => eprintln!("{} rang this server.", name_of(&node, device)),
            NodeEvent::ClipboardReceived { device } => {
                eprintln!("Kept text from {}.", name_of(&node, device));
            }
            NodeEvent::Transfer(t) if t.direction == Direction::Incoming => match t.state {
                TransferState::Done { .. } => {
                    eprintln!("Received {} file(s) from {}.", t.files, name_of(&node, t.device));
                }
                TransferState::Failed(_) => {
                    eprintln!("Files from {} didn't arrive.", name_of(&node, t.device));
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_in_utc() {
        assert_eq!(utc_stamp(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc_stamp(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(utc_stamp(1_797_072_005), "2026-12-12 10:40:05 UTC");
    }

    #[test]
    fn clipboard_text_is_added_to_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.txt");
        let platform = HeadlessPlatform::new(ClipboardMode::File(path.clone()));
        platform.set_clipboard("first").unwrap();
        platform.set_clipboard("second\n").unwrap();
        let kept = std::fs::read_to_string(&path).unwrap();
        let entries: Vec<&str> = kept.split("--- ").filter(|e| !e.is_empty()).collect();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].ends_with(" UTC\nfirst\n"), "{kept}");
        assert!(entries[1].ends_with(" UTC\nsecond\n"), "{kept}");
        // A password is never written.
        assert!(platform.set_clipboard_private("hunter2").is_err());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("hunter2"));
        // Off: refused, not dropped quietly.
        assert!(HeadlessPlatform::new(ClipboardMode::Off).set_clipboard("x").is_err());
    }

    #[test]
    fn one_daemon_per_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        ensure_no_daemon(dir.path()).unwrap();
        let held = lock(dir.path()).unwrap();
        assert!(lock(dir.path()).is_err());
        assert!(ensure_no_daemon(dir.path()).is_err());
        drop(held);
        ensure_no_daemon(dir.path()).unwrap();
        let _again = lock(dir.path()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_clipboard_command_gets_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.txt");
        let argv = vec!["/bin/sh".to_owned(), "-c".to_owned(), format!("cat > '{}'", out.display())];
        run_clip_command(&argv, "hello from the phone").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::fs::read_to_string(&out).unwrap_or_default() != "hello from the phone" {
            assert!(std::time::Instant::now() < deadline, "the command never got the text");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(run_clip_command(&["/no/such/program".to_owned()], "x").is_err());
    }
}
