// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What one-shot commands ask a running daemon, as JSON lines.
//!
//! One request per connection: the caller writes one line, the daemon
//! answers with zero or more `progress` (or pairing) lines and one final
//! line. Pairing is the one exchange that goes both ways: the caller sends
//! `confirm` once the user compared the code. This calls the node directly;
//! the agent gateway (`nectarlink-actions`) stays for agents only.

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use nectarlink_core::{Node, NodeEvent, PairingEvent, TransferState};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::broadcast::error::RecvError,
};

use super::{ClipboardMode, Forward, config::DaemonConfig, control::Stream};

/// The most a caller may send on one connection (a clipboard text included).
const MAX_REQUEST_BYTES: u64 = 4 * 1024 * 1024;

/// How long pairing waits for a device, as `nectarlink pair` does.
const PAIRING_WAIT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Request {
    Status {
        /// Also this server's direct addresses (`nectarlink id`). An older
        /// daemon leaves them out.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        addresses: bool,
    },
    Ring {
        device: String,
        off: bool,
    },
    Send {
        device: String,
        paths: Vec<PathBuf>,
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
    /// During pairing: whether the codes match.
    Confirm {
        matches: bool,
    },
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
enum Reply {
    /// Not the last line: how it's going.
    Progress {
        message: String,
    },
    /// Not the last line: the pairing link to show.
    PairLink {
        link: String,
    },
    /// Not the last line: the code to compare; answer with `confirm`.
    PairCode {
        code: String,
    },
    Status(Status),
    Toggles {
        toggles: Vec<(String, bool)>,
    },
    Done {
        message: String,
    },
    Error {
        message: String,
    },
}

impl Reply {
    fn is_last(&self) -> bool {
        !matches!(self, Reply::Progress { .. } | Reply::PairLink { .. } | Reply::PairCode { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Status {
    name: String,
    id: String,
    version: String,
    data_dir: PathBuf,
    folder: PathBuf,
    clipboard: String,
    devices: Vec<DeviceRow>,
    /// When asked for: the addresses it can be reached at directly.
    #[serde(default)]
    addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DeviceRow {
    id: String,
    name: String,
    kind: String,
    link: String,
}

/// What every connection to the daemon shares.
#[derive(Debug)]
pub(super) struct DaemonState {
    pub config: DaemonConfig,
    pub stop: Arc<tokio::sync::Notify>,
}

/// The daemon's side of one connection.
pub(super) async fn serve(node: Node, state: Arc<DaemonState>, stream: Box<dyn Stream>) {
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read.take(MAX_REQUEST_BYTES));
    let mut stopping = false;
    let reply = match read_line::<Request, _>(&mut lines).await {
        Ok(Some(request)) => {
            stopping = request == Request::Stop;
            handle(&node, &state, request, &mut lines, &mut write).await
        }
        Ok(None) => return,
        Err(e) => Err(e),
    };
    let last = reply.unwrap_or_else(|e| Reply::Error { message: format!("{e:#}") });
    let _ = send(&mut write, &last).await;
    // Only once the caller has its answer: stopping ends this task too.
    if stopping {
        state.stop.notify_one();
    }
}

async fn handle<R, W>(
    node: &Node,
    state: &DaemonState,
    request: Request,
    lines: &mut R,
    write: &mut W,
) -> Result<Reply>
where
    R: tokio::io::AsyncBufRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    Ok(match request {
        Request::Status { addresses } => {
            let mut status = status(node, &state.config)?;
            if addresses {
                status.addresses = node.direct_addrs().await.iter().map(ToString::to_string).collect();
            }
            Reply::Status(status)
        }
        Request::Ring { device, off } => {
            let id = crate::resolve(node, &device)?;
            crate::wait_until_online(node, id).await?;
            node.ring(id, !off).await.context("ring failed")?;
            Reply::Done { message: if off { "Stopped ringing." } else { "Ringing…" }.into() }
        }
        Request::Send { device, paths, open } => {
            if paths.is_empty() || paths.iter().any(|p| !p.is_absolute()) {
                bail!("give the daemon whole paths to send");
            }
            let id = crate::resolve(node, &device)?;
            crate::wait_until_online(node, id).await?;
            let mut events = node.events();
            // A folder is walked file by file: not on the runtime's own threads.
            let files = tokio::task::spawn_blocking(move || nectarlink_core::outgoing_paths(&paths))
                .await
                .context("can't read what to send")?
                .context("can't read what to send")?;
            let transfer = if open {
                node.send_handoff_files(id, files).await.context("can't send")?
            } else {
                node.send_files(id, files).await.context("can't send")?
            };
            let mut shown = None;
            loop {
                let event = tokio::select! {
                    event = events.recv() => event,
                    // The command was stopped (Ctrl+C): so is the transfer.
                    () = caller_gone(lines) => {
                        node.cancel_transfer(&transfer);
                        bail!("the command stopped waiting, so the transfer was cancelled");
                    }
                };
                // Fell behind: how the transfer stands now, as its missed events left it.
                let event = match event {
                    Err(RecvError::Lagged(_)) => match transfer_now(node.latest_state(), &transfer) {
                        Some(event) => Ok(event),
                        None => continue,
                    },
                    event => event,
                };
                match event {
                    Ok(NodeEvent::Transfer(t)) if t.id == transfer => {
                        let message = match t.state {
                            TransferState::Done { .. } => {
                                break Reply::Done {
                                    message: format!("Sent {} file(s), {} bytes.", t.files, t.total),
                                };
                            }
                            TransferState::Failed(why) => bail!("transfer failed: {why:?}"),
                            TransferState::Cancelled => bail!("transfer cancelled"),
                            TransferState::Requested | TransferState::Waiting => {
                                "Waiting for the device…".into()
                            }
                            TransferState::Paused => {
                                format!("Paused at {}%…", (t.done * 100).checked_div(t.total).unwrap_or(100))
                            }
                            TransferState::Running => {
                                format!("Sending… {}%", (t.done * 100).checked_div(t.total).unwrap_or(100))
                            }
                        };
                        if shown.as_ref() != Some(&message) {
                            send(write, &Reply::Progress { message: message.clone() }).await?;
                            shown = Some(message);
                        }
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => bail!("the daemon is stopping"),
                }
            }
        }
        Request::Clip { device, text } => {
            let id = crate::resolve(node, &device)?;
            crate::wait_until_online(node, id).await?;
            node.send_clipboard(id, text).await.context("clipboard failed")?;
            Reply::Done { message: "Sent.".into() }
        }
        Request::Toggle { device, name: None, .. } => {
            let id = crate::resolve(node, &device)?;
            let toggles = node.device_toggles(id)?.into_iter().map(|(n, on)| (n.to_owned(), on)).collect();
            Reply::Toggles { toggles }
        }
        Request::Toggle { device, name: Some(name), on } => {
            let id = crate::resolve(node, &device)?;
            let current = node.device_toggles(id)?.into_iter().find(|(n, _)| *n == name).map(|(_, on)| on);
            let Some(current) = current else {
                bail!("unknown toggle {name:?}; run without a name to list them")
            };
            let on = on.unwrap_or(!current);
            node.set_device_toggle(id, &name, on)?;
            Reply::Done { message: format!("{name} is now {}", if on { "on" } else { "off" }) }
        }
        Request::Unpair { device } => {
            let id = crate::resolve(node, &device)?;
            node.unpair(id).await?;
            Reply::Done { message: "✓ Unpaired.".into() }
        }
        Request::Pair => match tokio::time::timeout(PAIRING_WAIT, pair(node, lines, write)).await {
            Ok(Ok(reply)) => reply,
            Ok(Err(e)) => {
                node.pairing_cancel();
                return Err(e);
            }
            Err(_) => {
                node.pairing_cancel();
                bail!("no device paired within 5 minutes")
            }
        },
        Request::Confirm { .. } => bail!("there's no pairing to confirm"),
        // `serve` stops the daemon once this answer is out.
        Request::Stop => Reply::Done { message: "The daemon is stopping.".into() },
    })
}

/// Opens pairing on the daemon and sees it through with the caller.
async fn pair<R, W>(node: &Node, lines: &mut R, write: &mut W) -> Result<Reply>
where
    R: tokio::io::AsyncBufRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut events = node.events();
    // A pairing step from before this one, or one already handled, isn't news.
    let mut seen = pairing_now(node.latest_state(), None);
    let link = node.pairing_start_qr().await?;
    send(write, &Reply::PairLink { link: link.to_uri() }).await?;
    loop {
        // Ending the command (Ctrl+C) ends pairing: the caller ends it.
        let event = tokio::select! {
            event = events.recv() => event,
            () = caller_gone(lines) => bail!("the command stopped waiting"),
        };
        // Fell behind: the pairing step the missed events left, if it's new.
        let event = match event {
            Err(RecvError::Lagged(_)) => match pairing_now(node.latest_state(), seen.as_ref()) {
                Some(event) => Ok(event),
                None => continue,
            },
            event => event,
        };
        if let Ok(step @ NodeEvent::Pairing(_)) = &event {
            seen = Some(step.clone());
        }
        match event {
            Ok(NodeEvent::Pairing(PairingEvent::Paired(d))) => {
                // Let the first session connect so both sides know each other.
                let _ =
                    tokio::time::timeout(Duration::from_secs(3), crate::wait_until_online(node, d.id)).await;
                return Ok(Reply::Done { message: format!("✓ Paired with {}.", d.info.name) });
            }
            Ok(NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. })) => {
                send(write, &Reply::PairCode { code: code.clone() }).await?;
                let matches = match read_line::<Request, _>(lines).await? {
                    Some(Request::Confirm { matches }) => matches,
                    Some(_) => bail!("expected the answer to the pairing code"),
                    None => bail!("the command stopped waiting"),
                };
                node.pairing_answer(&peer, &code, matches)?;
            }
            Ok(NodeEvent::Pairing(PairingEvent::Failed(why))) => bail!("pairing failed: {why:?}"),
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => bail!("the daemon is stopping"),
        }
    }
}

/// `transfer` as it stands in the node's latest state.
fn transfer_now(latest: Vec<NodeEvent>, transfer: &str) -> Option<NodeEvent> {
    latest.into_iter().find(|e| matches!(e, NodeEvent::Transfer(t) if t.id == transfer))
}

/// The node's latest pairing step, unless it's still `before`.
fn pairing_now(latest: Vec<NodeEvent>, before: Option<&NodeEvent>) -> Option<NodeEvent> {
    latest.into_iter().find(|e| matches!(e, NodeEvent::Pairing(_))).filter(|e| Some(e) != before)
}

fn status(node: &Node, config: &DaemonConfig) -> Result<Status> {
    let devices = node
        .paired_devices()?
        .into_iter()
        .map(|d| DeviceRow {
            id: d.id.to_string(),
            name: d.info.name.clone(),
            kind: format!("{:?}", d.info.kind).to_lowercase(),
            link: crate::describe_link(&d.link),
        })
        .collect();
    let clipboard = match &config.clipboard {
        ClipboardMode::Off => "not taken".to_owned(),
        ClipboardMode::File(path) => format!("added to {}", path.display()),
        ClipboardMode::Command(argv) => {
            format!("given to {}", argv.first().map(String::as_str).unwrap_or(""))
        }
    };
    Ok(Status {
        name: config.name.clone(),
        id: node.device_id().to_string(),
        version: env!("CARGO_PKG_VERSION").into(),
        data_dir: config.data_dir.clone(),
        folder: config.folder.clone(),
        clipboard,
        devices,
        addresses: Vec::new(),
    })
}

async fn send<W: tokio::io::AsyncWrite + Unpin, T: Serialize>(write: &mut W, value: &T) -> Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    write.write_all(&line).await?;
    write.flush().await?;
    Ok(())
}

/// Returns once the caller has closed its side, or sent something while
/// it should only be waiting (which ends the exchange too). Reads nothing,
/// so it can be dropped and polled again.
async fn caller_gone<R: tokio::io::AsyncBufRead + Unpin>(lines: &mut R) {
    // Whatever is waiting there, or the end: both mean stop.
    let _ = lines.fill_buf().await;
}

/// The next line as `T`; `None` at the end.
async fn read_line<T: serde::de::DeserializeOwned, R: tokio::io::AsyncBufRead + Unpin>(
    lines: &mut R,
) -> Result<Option<T>> {
    let mut line = String::new();
    if lines.read_line(&mut line).await? == 0 {
        return Ok(None);
    }
    if !line.ends_with('\n') {
        bail!("the message is too long or was cut off");
    }
    Ok(Some(serde_json::from_str(line.trim_end()).context("not a message the daemon knows")?))
}

/// The caller's side: sends `command`, prints what comes back, and returns
/// the exit code.
pub(super) async fn call(stream: Box<dyn Stream>, command: Forward) -> Result<i32> {
    let shown = match command {
        Forward::Devices => Shown::Devices,
        Forward::Id => Shown::Id,
        _ => Shown::All,
    };
    let request = match command {
        Forward::Status | Forward::Devices => Request::Status { addresses: false },
        Forward::Id => Request::Status { addresses: true },
        Forward::Ring { device, off } => Request::Ring { device, off },
        Forward::Send { device, files, open } => {
            let paths = files
                .iter()
                .map(|f| std::path::absolute(f).with_context(|| format!("can't find {}", f.display())))
                .collect::<Result<Vec<_>>>()?;
            Request::Send { device, paths, open }
        }
        Forward::Clip { device, text } => Request::Clip { device, text },
        Forward::Toggle { device, name, on } => Request::Toggle { device, name, on },
        Forward::Unpair { device } => Request::Unpair { device },
        Forward::Pair => Request::Pair,
        Forward::Stop => Request::Stop,
    };
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read);
    send(&mut write, &request).await?;
    let mut progress = false;
    loop {
        let Some(reply) = read_line::<Reply, _>(&mut lines).await? else {
            bail!("the daemon closed the connection");
        };
        if progress && reply.is_last() {
            println!();
        }
        match reply {
            Reply::Progress { message } => {
                print!("\r{message}          ");
                std::io::Write::flush(&mut std::io::stdout())?;
                progress = true;
            }
            Reply::PairLink { link } => {
                crate::print_qr(&link);
                println!("\nScan this code in the NectarLink app, or run on another machine:");
                println!("  nectarlink join \"{link}\"\n");
                println!("Waiting for a device (pairing mode ends in 5 minutes)…");
            }
            Reply::PairCode { code } => {
                let matches = crate::confirm_code(code).await?;
                send(&mut write, &Request::Confirm { matches }).await?;
            }
            Reply::Status(status) => {
                print_status(&status, shown);
                return Ok(0);
            }
            Reply::Toggles { toggles } => {
                for (name, on) in toggles {
                    println!("{name:<16} {}", if on { "on" } else { "off" });
                }
                return Ok(0);
            }
            Reply::Done { message } => {
                println!("{message}");
                return Ok(0);
            }
            Reply::Error { message } => bail!("{message}"),
        }
    }
}

/// What of a daemon's status a command prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// `nectarlink status`.
    All,
    /// `nectarlink devices`.
    Devices,
    /// `nectarlink id`: as it prints without a daemon.
    Id,
}

fn print_status(status: &Status, shown: Shown) {
    if shown == Shown::Id {
        println!("Device ID: {}", status.id);
        for addr in &status.addresses {
            println!("Address:   {addr}");
        }
        return;
    }
    if shown == Shown::All {
        println!("NectarLink daemon {} ({})", status.name, status.version);
        println!("Device ID:      {}", status.id);
        println!("Data folder:    {}", status.data_dir.display());
        println!("Received files: {}", status.folder.display());
        println!("Clipboard text: {}", status.clipboard);
        println!();
    }
    if status.devices.is_empty() {
        println!("No paired devices. Run `nectarlink pair` to pair one.");
    }
    for d in &status.devices {
        println!("{:<24} {:<10} {}  {}", d.name, d.kind, d.link, d.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_that_fell_behind_finds_how_things_stand() {
        use nectarlink_core::{DeviceId, Direction, PairingFailure, Transfer};
        let transfer = |id: &str, state| {
            NodeEvent::Transfer(Transfer {
                id: id.into(),
                device: DeviceId([3; 32]),
                direction: Direction::Outgoing,
                names: vec!["a.txt".into()],
                files: 1,
                total: 10,
                done: 10,
                reading: None,
                state,
                recording: false,
                markers: Vec::new(),
                open_on_arrival: false,
                share_on_arrival: false,
            })
        };
        let done = transfer("t1", TransferState::Done { saved: Vec::new() });
        let latest = vec![transfer("t0", TransferState::Cancelled), done.clone()];
        assert_eq!(transfer_now(latest.clone(), "t1"), Some(done));
        assert_eq!(transfer_now(latest, "t2"), None);

        let old = NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Expired));
        let new = NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Declined));
        assert_eq!(pairing_now(vec![old.clone()], None), Some(old.clone()));
        assert_eq!(
            pairing_now(vec![old.clone()], Some(&old)),
            None,
            "an earlier pairing's end isn't this one's"
        );
        assert_eq!(pairing_now(vec![new.clone()], Some(&old)), Some(new));
        assert_eq!(pairing_now(Vec::new(), Some(&old)), None);
    }

    #[test]
    fn requests_and_replies_read_back() {
        for request in [
            Request::Status { addresses: false },
            Request::Status { addresses: true },
            Request::Ring { device: "pixel".into(), off: true },
            Request::Send { device: "pc".into(), paths: vec![PathBuf::from("/srv/a.txt")], open: false },
            Request::Clip { device: "pc".into(), text: "two\nlines".into() },
            Request::Toggle { device: "pc".into(), name: Some("files".into()), on: None },
            Request::Unpair { device: "pc".into() },
            Request::Pair,
            Request::Confirm { matches: true },
            Request::Stop,
        ] {
            let line = serde_json::to_string(&request).unwrap();
            assert!(!line.contains('\n'), "one line: {line}");
            assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), request);
        }
        // As older daemons read it.
        assert_eq!(
            serde_json::to_string(&Request::Status { addresses: false }).unwrap(),
            r#"{"cmd":"status"}"#
        );
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"cmd":"status"}"#).unwrap(),
            Request::Status { addresses: false }
        );
        assert!(!Reply::Progress { message: "x".into() }.is_last());
        assert!(!Reply::PairCode { code: "123456".into() }.is_last());
        assert!(Reply::Done { message: "x".into() }.is_last());
        assert!(Reply::Error { message: "x".into() }.is_last());
    }

    #[tokio::test]
    async fn a_caller_that_hangs_up_is_noticed() {
        let (client, server) = tokio::io::duplex(64);
        let mut lines = BufReader::new(server);
        // Still there: nothing yet.
        assert!(
            tokio::time::timeout(Duration::from_millis(100), caller_gone(&mut lines)).await.is_err(),
            "the caller is still waiting"
        );
        drop(client);
        tokio::time::timeout(Duration::from_secs(5), caller_gone(&mut lines)).await.expect("noticed");
    }

    #[tokio::test]
    async fn a_line_that_is_too_long_is_refused() {
        let (client, server) = tokio::io::duplex(64);
        let writer = tokio::spawn(async move {
            let mut client = client;
            let _ = client.write_all(&[b'a'; 100]).await;
        });
        let mut lines = BufReader::new(server.take(32));
        assert!(read_line::<Request, _>(&mut lines).await.is_err());
        writer.abort();
    }
}
