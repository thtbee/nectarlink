// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, bail};
use nectarlink_core::{
    DeviceId, DeviceInfo, DeviceKind, Direction, LinkState, Node, NodeConfig, NodeEvent, PairingEvent,
    Platform, TransferState,
};
use tokio::sync::broadcast::error::RecvError;

pub(crate) use config::ClipboardMode;

/// A line on stderr (journald keeps it) that is dropped when nothing can take
/// it: a daemon goes on after its terminal closes, where `eprintln!` panics.
macro_rules! note {
    ($($arg:tt)*) => {{
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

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

    nectarlink_core::diag::terminal::outlive();
    prepare_data_dir(&config.data_dir)?;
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
        app: None,
    };
    let mut node_config = NodeConfig::new(config.data_dir.clone(), device, env!("CARGO_PKG_VERSION"));
    node_config.downloads_dir = Some(config.folder.clone());
    node_config.port = config.port;
    if cfg!(target_os = "linux") {
        node_config.first_port = Some(nectarlink_core::DEFAULT_PORT);
    }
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
    note!(
        "NectarLink is running as {} ({}). Received files go to {}.",
        config.name,
        node.device_id(),
        config.folder.display()
    );
    if node.paired_devices().map(|d| d.is_empty()).unwrap_or(false) {
        note!("Nothing is paired yet: run `nectarlink pair` to pair a phone or PC.");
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
                // Out of file handles for a moment, say: the node goes on.
                Err(e) => {
                    note!("Couldn't take a command: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            () = stop.notified() => break Ok(()),
            () = &mut shutdown => break Ok(()),
        }
    };
    drop(listener);
    note!("NectarLink is stopping.");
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

/// Makes `data_dir` if it's missing, private to this user (0700 on Unix),
/// and refuses one that belongs to another user: files written there would
/// be theirs to read, or theirs to lose.
fn prepare_data_dir(data_dir: &Path) -> Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(data_dir).with_context(|| format!("can't create {}", data_dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let folder =
            std::fs::metadata(data_dir).with_context(|| format!("can't read {}", data_dir.display()))?;
        if folder.uid() != effective_uid() {
            bail!(
                "{} belongs to another user; run NectarLink as that user, or pass --data-dir for a folder of your own",
                data_dir.display()
            );
        }
    }
    Ok(())
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn effective_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and can't fail.
    unsafe { libc::geteuid() }
}

/// Opens the lock file in `data_dir`, which the daemon and commands lock.
fn open_lock(data_dir: &Path) -> Result<(std::fs::File, PathBuf)> {
    let path = data_dir.join(LOCK_FILE);
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path).with_context(|| format!("can't open {}", path.display()))?;
    Ok((file, path))
}

/// Why a lock couldn't be taken, when it's not that someone holds it. A
/// filesystem without locks is refused rather than trusted.
fn lock_failed(e: std::io::Error, path: &Path) -> anyhow::Error {
    anyhow::Error::new(e).context(format!(
        "can't lock {}; the data folder must be on a filesystem that supports file locks",
        path.display()
    ))
}

/// Locks `data_dir` for this daemon: a second one, or a one-shot command
/// running a node of its own, on the same identity means it can't start.
fn lock(data_dir: &Path) -> Result<std::fs::File> {
    let (file, path) = open_lock(data_dir)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            bail!("a NectarLink daemon or command is already using {}; stop it first", data_dir.display())
        }
        Err(std::fs::TryLockError::Error(e)) => Err(lock_failed(e, &path)),
    }
}

/// Shares `data_dir` with other one-shot commands, never with a daemon.
fn lock_shared(data_dir: &Path) -> Result<std::fs::File> {
    let (file, path) = open_lock(data_dir)?;
    match file.try_lock_shared() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => bail!(
            "`nectarlink daemon` is using {}; stop it first, or pass --data-dir for another identity",
            data_dir.display()
        ),
        Err(std::fs::TryLockError::Error(e)) => Err(lock_failed(e, &path)),
    }
}

/// The locks a one-shot command holds until it exits.
static HELD: Mutex<Vec<std::fs::File>> = Mutex::new(Vec::new());

/// Before a one-shot command starts a node of its own on `data_dir`: fails
/// when a daemon holds it, and otherwise keeps it from starting one until
/// this command exits.
pub(crate) fn hold_for_command(data_dir: &Path) -> Result<()> {
    prepare_data_dir(data_dir)?;
    let file = lock_shared(data_dir)?;
    HELD.lock().unwrap_or_else(|e| e.into_inner()).push(file);
    Ok(())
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
    /// `nectarlink id`.
    Id,
    Devices,
    Ring {
        device: String,
        off: bool,
    },
    Send {
        device: String,
        files: Vec<PathBuf>,
        open: bool,
    },
    Clip {
        device: String,
        text: String,
    },
    Toggle {
        device: String,
        name: Option<String>,
        on: Option<bool>,
    },
    Unpair {
        device: String,
    },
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
    /// Clipboard commands still running.
    commands: Arc<AtomicUsize>,
}

/// How long the clipboard command may run before it's stopped.
const CLIPBOARD_COMMAND_LIMIT: Duration = Duration::from_secs(60);

/// How many clipboard commands may run at once. More are refused, so a
/// command that hangs can't pile up processes.
const CLIPBOARD_COMMANDS_AT_ONCE: usize = 4;

impl HeadlessPlatform {
    fn new(clipboard: ClipboardMode) -> Self {
        HeadlessPlatform { clipboard, writing: Mutex::new(()), commands: Arc::new(AtomicUsize::new(0)) }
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
            ClipboardMode::Command(argv) => {
                run_clip_command(argv, text, &self.commands, CLIPBOARD_COMMAND_LIMIT)
            }
        }
    }

    /// Text its sender keeps out of clipboard history is never written to
    /// the clipboard file (a record) or given to a command on a server.
    fn set_clipboard_no_history(
        &self,
        _text: &str,
        _html: Option<&str>,
        _rtf: Option<&str>,
    ) -> Result<(), String> {
        Err("this server doesn't keep text its sender keeps out of history".into())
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

/// One running clipboard command, counted in [`HeadlessPlatform::commands`]
/// until it's dropped.
struct RunningCommand(Arc<AtomicUsize>);

impl RunningCommand {
    /// Counts one more, or `None` when [`CLIPBOARD_COMMANDS_AT_ONCE`] run already.
    fn start(running: &Arc<AtomicUsize>) -> Option<Self> {
        running
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < CLIPBOARD_COMMANDS_AT_ONCE).then_some(n + 1)
            })
            .ok()
            .map(|_| RunningCommand(running.clone()))
    }
}

impl Drop for RunningCommand {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Starts the clipboard command with `text` on its input. It runs on its
/// own; the sender doesn't wait for it. The text is written on a thread of
/// its own, so a command that never reads it is still stopped after `limit`
/// ([`CLIPBOARD_COMMAND_LIMIT`]).
fn run_clip_command(
    argv: &[String],
    text: &str,
    running: &Arc<AtomicUsize>,
    limit: Duration,
) -> Result<(), String> {
    let (program, args) = argv.split_first().ok_or("no clipboard command")?;
    let slot = RunningCommand::start(running).ok_or("too many clipboard commands are still running")?;
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("can't run the clipboard command: {e}"))?;
    let stdin = child.stdin.take();
    let text = text.to_owned();
    let waiter = std::thread::Builder::new().name("clipboard-command".into()).spawn(move || {
        let _slot = slot;
        // Ends by itself once the text is in, or with an error when the
        // command exits (or is stopped) without reading it all. Not waited
        // for: something the command started could keep the pipe open.
        if let Some(mut stdin) = stdin {
            let _ = std::thread::Builder::new().name("clipboard-command-input".into()).spawn(move || {
                let _ = stdin.write_all(text.as_bytes());
            });
        }
        let started = std::time::Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        note!("The clipboard command ended with {status}.");
                    }
                    break;
                }
                Ok(None) if started.elapsed() >= limit => {
                    let _ = child.kill();
                    let _ = child.wait();
                    note!("The clipboard command took too long and was stopped.");
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    });
    // Not joined: it ends with the command.
    waiter.map(drop).map_err(|e| format!("can't wait for the clipboard command: {e}"))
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
        .map(|d| crate::helpers::shown(&d.info.name))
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
                        note!("{name} connected.");
                    } else if matches!(link, LinkState::Offline { .. }) {
                        note!("{name} disconnected.");
                    }
                }
            }
            NodeEvent::Pairing(PairingEvent::Paired(d)) => note!("Paired with {}.", d.info.name),
            NodeEvent::DeviceRemoved(device) => {
                online.remove(&device);
                note!("A device was unpaired.");
            }
            NodeEvent::Ring { device, on: true } => note!("{} rang this server.", name_of(&node, device)),
            NodeEvent::ClipboardReceived { device } => {
                note!("Kept text from {}.", name_of(&node, device));
            }
            NodeEvent::Transfer(t) if t.direction == Direction::Incoming => match t.state {
                TransferState::Done { .. } => {
                    note!("Received {} file(s) from {}.", t.files, name_of(&node, t.device));
                }
                TransferState::Failed(_) => {
                    note!("Files from {} didn't arrive.", name_of(&node, t.device));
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
        // Nor is text its sender keeps out of history.
        assert!(platform.set_clipboard_no_history("not for the record", None, None).is_err());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("not for the record"));
        // Off: refused, not dropped quietly.
        assert!(HeadlessPlatform::new(ClipboardMode::Off).set_clipboard("x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_clipboard_command_never_gets_text_kept_out_of_history() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.txt");
        let argv = vec!["/bin/sh".to_owned(), "-c".to_owned(), format!("cat > '{}'", out.display())];
        let platform = HeadlessPlatform::new(ClipboardMode::Command(argv));
        assert!(platform.set_clipboard_no_history("not for the record", None, None).is_err());
        assert!(!out.exists(), "the command never ran");
    }

    #[test]
    fn one_daemon_per_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        // Other tests spawn processes: between fork and exec a child briefly
        // shares this test's open lock file, so a lock just dropped can lag a
        // moment before it's free again.
        fn soon<T, E>(mut take: impl FnMut() -> Result<T, E>) -> Option<T> {
            (0..20).find_map(|_| {
                take().ok().or_else(|| {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    None
                })
            })
        }
        let held = lock(dir.path()).unwrap();
        assert!(lock(dir.path()).is_err());
        assert!(lock_shared(dir.path()).is_err(), "no command beside the daemon");
        drop(held);
        // Commands share it, and keep a daemon out while they run.
        let command =
            soon(|| lock_shared(dir.path())).expect("a command gets the folder once the daemon is gone");
        let another = lock_shared(dir.path()).unwrap();
        assert!(lock(dir.path()).is_err(), "no daemon while a command runs");
        drop(command);
        assert!(lock(dir.path()).is_err(), "nor while the other one does");
        drop(another);
        let again = soon(|| lock(dir.path()));
        assert!(again.is_some(), "the daemon gets the folder once no command holds it");
    }

    #[cfg(unix)]
    #[test]
    fn a_new_data_folder_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("a").join("data");
        prepare_data_dir(&data).unwrap();
        assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        // Already there is fine too.
        prepare_data_dir(&data).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_clipboard_command_gets_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.txt");
        let argv = vec!["/bin/sh".to_owned(), "-c".to_owned(), format!("cat > '{}'", out.display())];
        let running = Arc::new(AtomicUsize::new(0));
        run_clip_command(&argv, "hello from the phone", &running, CLIPBOARD_COMMAND_LIMIT).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::fs::read_to_string(&out).unwrap_or_default() != "hello from the phone" {
            assert!(std::time::Instant::now() < deadline, "the command never got the text");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            run_clip_command(&["/no/such/program".to_owned()], "x", &running, CLIPBOARD_COMMAND_LIMIT)
                .is_err()
        );
        wait_until_none_run(&running);
    }

    /// Waits until no clipboard command is counted as running.
    #[cfg(unix)]
    fn wait_until_none_run(running: &AtomicUsize) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while running.load(Ordering::Acquire) != 0 {
            assert!(std::time::Instant::now() < deadline, "a clipboard command is still counted");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// A command that never reads its input is still stopped at the limit,
    /// with more text waiting than the pipe holds.
    #[cfg(unix)]
    #[test]
    fn a_command_that_never_reads_is_stopped_in_time() {
        let running = Arc::new(AtomicUsize::new(0));
        let argv = vec!["/bin/sh".to_owned(), "-c".to_owned(), "exec sleep 30".to_owned()];
        let text = "x".repeat(4 << 20);
        let started = std::time::Instant::now();
        run_clip_command(&argv, &text, &running, Duration::from_millis(300)).unwrap();
        wait_until_none_run(&running);
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn only_a_few_clipboard_commands_run_at_once() {
        let running = Arc::new(AtomicUsize::new(0));
        let argv = vec!["/bin/sh".to_owned(), "-c".to_owned(), "exec sleep 30".to_owned()];
        let limit = Duration::from_secs(2);
        for _ in 0..CLIPBOARD_COMMANDS_AT_ONCE {
            run_clip_command(&argv, "x", &running, limit).unwrap();
        }
        assert!(run_clip_command(&argv, "x", &running, limit).is_err(), "one too many");
        // Once they're stopped, another may run.
        wait_until_none_run(&running);
        run_clip_command(&argv, "x", &running, Duration::from_millis(100)).unwrap();
        wait_until_none_run(&running);
    }
}
