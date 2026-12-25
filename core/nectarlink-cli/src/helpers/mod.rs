// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

mod output;
mod parsers;
mod recording;
pub(crate) mod watch;

pub(crate) use output::*;
pub(crate) use parsers::*;
pub(crate) use recording::*;
pub(crate) use watch::*;

/// This command was started with `--localsend`: files from LocalSend devices
/// nearby are accepted while it runs. Sending to one by its address uses
/// LocalSend too, and doesn't open this door.
pub(crate) static ACCEPT_LOCALSEND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `text` as it may go to the terminal: without control characters other than
/// new lines and tabs, which are what escape sequences start with.
pub(crate) fn shown(text: &str) -> String {
    text.chars().map(|c| if c.is_control() && c != '\n' && c != '\t' { '\u{FFFD}' } else { c }).collect()
}

/// A temporary name of our own: a new file or folder never takes over
/// something already there (such as a link someone else planted).
fn temp_name(prefix: &str, n: u32) -> String {
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{prefix}-{}-{nanos}-{n}", std::process::id())
}

pub(crate) fn write_new_temp(prefix: &str, extension: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    sweep_old_temp(prefix);
    for n in 0.. {
        let path = std::env::temp_dir().join(format!("{}.{extension}", temp_name(prefix, n)));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => return file.write_all(bytes).map(|()| path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 16 => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Removes the files [`write_new_temp`] made for `prefix` more than a day ago: they're only
/// there to be looked at, and nothing else deletes them.
fn sweep_old_temp(prefix: &str) {
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    for entry in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(&format!("{prefix}-"));
        let old = || {
            entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|e| e > day))
        };
        if ours && entry.file_type().is_ok_and(|t| t.is_file()) && old() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn new_temp_dir(prefix: &str) -> std::io::Result<PathBuf> {
    for n in 0.. {
        let path = std::env::temp_dir().join(temp_name(prefix, n));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 16 => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// The capabilities the node started with: `update_power` replaces the
/// list, so later calls add to these rather than drop them.
pub(crate) static BASE_CAPS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

pub(crate) fn with_base_caps(offers: Vec<String>) -> Vec<String> {
    let mut caps = BASE_CAPS.get().cloned().unwrap_or_default();
    for offer in offers {
        if !caps.contains(&offer) {
            caps.push(offer);
        }
    }
    caps
}

pub(crate) async fn pair(node: &Node) -> Result<()> {
    let mut events = node.events();
    let link = node.pairing_start_qr().await?;
    let uri = link.to_uri();
    print_qr(&uri);
    say!("\nScan this code in the NectarLink app, or run on another machine:");
    say!("  nectarlink join \"{uri}\"\n");
    say!("Waiting for a device (pairing mode ends in 5 minutes)…");
    loop {
        match events.recv().await {
            Ok(NodeEvent::Pairing(PairingEvent::Paired(d))) => {
                // Let the pairing close frame flush and the first session
                // connect so both sides record addresses and capabilities.
                let _ = tokio::time::timeout(Duration::from_secs(3), wait_until_online(node, d.id)).await;
                say!("✓ Paired with {}.", d.info.name);
                return Ok(());
            }
            Ok(NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. })) => {
                answer_code(node, &peer, code).await?;
            }
            Ok(NodeEvent::Pairing(PairingEvent::Failed(why))) => bail!("pairing failed: {why:?}"),
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => bail!("node stopped"),
        }
    }
}

pub(crate) async fn nearby(node: &Node, peer: DeviceId) -> Result<()> {
    let mut events = node.events();
    if !node.discovered_devices().iter().any(|d| d.id == peer) {
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while let Ok(ev) = events.recv().await {
                if matches!(ev, NodeEvent::Discovered(ref d) if d.id == peer) {
                    break;
                }
            }
        })
        .await;
    }
    let mut task = {
        let node = node.clone();
        tokio::spawn(async move { node.pairing_start_nearby(peer).await })
    };
    loop {
        tokio::select! {
            result = &mut task => {
                result.context("pairing task failed")?.context("pairing failed")?;
                say!("✓ Paired.");
                return Ok(());
            }
            event = events.recv() => match event {
                Ok(NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. })) => {
                    answer_code(node, &peer, code).await?;
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => bail!("node stopped"),
            }
        }
    }
}

/// Asks the user to compare `peer`'s code and passes the answer on.
async fn answer_code(node: &Node, peer: &DeviceId, code: String) -> Result<()> {
    let matches = confirm_code(code.clone()).await?;
    Ok(node.pairing_answer(peer, &code, matches)?)
}

/// Asks the user to compare the 6-digit code (stdin is read off the runtime).
pub(crate) async fn confirm_code(code: String) -> Result<bool> {
    tokio::task::spawn_blocking(move || -> Result<bool> {
        print!("Does the other device show {} {}? [y/N] ", &code[..3], &code[3..]);
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
    })
    .await?
}

/// Sends files and shows progress until they've arrived.
pub(crate) async fn send_files(node: &Node, device: DeviceId, paths: &[PathBuf], open: bool) -> Result<()> {
    let mut events = node.events();
    let files = nectarlink_core::outgoing_paths(paths).context("can't read what to send")?;
    let id = if open {
        node.send_handoff_files(device, files).await.context("can't send")?
    } else {
        node.send_files(device, files).await.context("can't send")?
    };
    wait_for_outgoing_transfer(&mut events, &id).await
}

pub(crate) fn parse_recording_marker(s: &str) -> Result<nectarlink_core::RecordingMarker> {
    let (ms_str, label) = match s.split_once(':') {
        Some((ms, l)) => (ms, Some(l.trim()).filter(|l| !l.is_empty()).map(str::to_owned)),
        None => (s, None),
    };
    let at_ms: u64 =
        ms_str.trim().parse().with_context(|| format!("invalid marker timestamp in ms: {ms_str:?}"))?;
    Ok(nectarlink_core::RecordingMarker { at_ms, label })
}

pub(crate) async fn send_recording(
    node: &Node,
    device: DeviceId,
    duration_secs: u32,
    file: Option<&std::path::Path>,
    markers: Vec<nectarlink_core::RecordingMarker>,
) -> Result<()> {
    let mut events = node.events();
    let (name, path, cleanup) = match file {
        Some(p) => (nectarlink_core::safe_file_name(&p.to_string_lossy()), p.to_path_buf(), false),
        None => {
            let tmp = write_new_temp("nectarlink-recording", "m4a", &sample_m4a(duration_secs))
                .context("can't write temporary M4A recording")?;
            ("Recording.m4a".to_owned(), tmp, true)
        }
    };
    let outgoing = nectarlink_core::OutgoingFile {
        name,
        folder: None,
        source: nectarlink_core::FileSource::Path(path.clone()),
    };
    let marker_count = markers.len();
    let id = node.send_recording(device, outgoing, markers).await.context("can't send recording")?;
    let res = wait_for_outgoing_transfer(&mut events, &id).await;
    if cleanup {
        let _ = std::fs::remove_file(&path);
    }
    res?;
    if marker_count > 0 {
        say!("Sent voice recording with {marker_count} marker(s).");
    } else {
        say!("Sent voice recording.");
    }
    Ok(())
}

async fn wait_for_outgoing_transfer(
    events: &mut tokio::sync::broadcast::Receiver<NodeEvent>,
    id: &str,
) -> Result<()> {
    loop {
        match events.recv().await {
            Ok(NodeEvent::Transfer(t)) if t.id == id => match t.state {
                TransferState::Done { .. } => {
                    println!("\rSent {} file(s), {} bytes.          ", t.files, t.total);
                    return Ok(());
                }
                TransferState::Failed(why) => bail!("transfer failed: {why:?}"),
                TransferState::Cancelled => bail!("transfer cancelled"),
                TransferState::Requested | TransferState::Waiting => {
                    print!("\rWaiting for the device…          ")
                }
                TransferState::Paused => {
                    let percent = (t.done * 100).checked_div(t.total).unwrap_or(100);
                    print!("\rPaused at {percent}%…          ");
                }
                TransferState::Running => {
                    let percent = (t.done * 100).checked_div(t.total).unwrap_or(100);
                    print!("\rSending… {percent}%          ");
                }
            },
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => bail!("node stopped"),
        }
        std::io::stdout().flush()?;
    }
}

/// "3:07".
pub(crate) fn clock(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The first player a device reports (it reports them when connecting).
pub(crate) async fn first_player(node: &Node, device: DeviceId) -> Result<String> {
    if node.device_toggles(device)?.iter().any(|(name, on)| *name == "media" && !*on) {
        bail!("media is off for this device; turn it on with: nectarlink toggle {} media on", device.short());
    }
    let mut events = node.events();
    // It's on: setting it again has the device report again, in case that came
    // before we listened.
    node.set_device_toggle(device, "media", true)?;
    let wait = async {
        loop {
            if let Ok(NodeEvent::MediaChanged { device: d, players }) = events.recv().await
                && d == device
                && let Some(p) = players.first()
            {
                return p.id.clone();
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait).await.context("nothing is playing on that device")
}

/// A pretend player that follows the commands it gets.
pub(crate) async fn play(
    node: &Node,
    title: &str,
    artist: &str,
    app: &str,
    length: u64,
    art: Option<&std::path::Path>,
) -> Result<()> {
    let (sender, mut commands) = tokio::sync::mpsc::unbounded_channel();
    let _ = MEDIA_COMMANDS.set(sender);
    let art = art.map(std::fs::read).transpose().context("can't read the artwork")?;
    let art_key = art.as_ref().map(|a| format!("{:x}", a.len()));
    let length = length * 1000;
    let mut track = 1u32;
    let mut position = 0u64;
    let mut playing = true;
    let mut since = std::time::Instant::now();
    let player = |track: u32, position: u64, playing: bool| MediaPlayer {
        id: "cli.player".into(),
        app: app.into(),
        title: Some(if track == 1 { title.to_owned() } else { format!("{title} ({track})") }),
        artist: Some(artist.into()),
        album: Some("NectarLink Test Album".into()),
        playing,
        duration: Some(length),
        position: Some(position),
        actions: ["play", "pause", "next", "previous", "seek"].map(String::from).to_vec(),
        art_key: art_key.clone(),
        art: art.clone(),
    };
    node.media_changed(vec![player(track, position, playing)]).await;
    say!("Playing \"{title}\". Paired devices can control it; Ctrl+C to stop.");
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                node.media_changed(Vec::new()).await;
                return Ok(());
            }
            Some((action, to)) = commands.recv() => {
                if playing {
                    position = (position + since.elapsed().as_millis() as u64).min(length);
                }
                since = std::time::Instant::now();
                match action {
                    MediaAction::Play => playing = true,
                    MediaAction::Pause => playing = false,
                    MediaAction::Next => { track += 1; position = 0; }
                    MediaAction::Previous => { track = track.saturating_sub(1).max(1); position = 0; }
                    MediaAction::Seek => position = to.unwrap_or(position).min(length),
                }
                node.media_changed(vec![player(track, position, playing)]).await;
            }
        }
    }
}

/// Accepts a full device ID, or a unique prefix / name of a paired device.
pub(crate) fn resolve(node: &Node, query: &str) -> Result<DeviceId> {
    if let Ok(id) = query.parse::<DeviceId>() {
        return Ok(id);
    }
    let q = query.to_ascii_lowercase();
    let matches: Vec<_> = node
        .paired_devices()?
        .into_iter()
        .filter(|d| d.id.to_string().starts_with(&q) || d.info.name.to_ascii_lowercase() == q)
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.id),
        [] => bail!("no paired device matches {query:?}"),
        _ => bail!("{query:?} matches more than one device; use more of the ID"),
    }
}

/// Resolves a target for `send`: a paired NectarLink device, a discovered
/// LocalSend peer, or a `host[:port]` LocalSend address.
pub(crate) async fn resolve_send_target(
    node: &Node,
    query: &str,
    default_port: u16,
) -> Result<(DeviceId, bool)> {
    if let Ok(id) = resolve(node, query)
        && node.paired_devices()?.iter().any(|d| d.id == id)
    {
        return Ok((id, false));
    }
    // A bare IPv6 address has colons too: it isn't `host:port`.
    if query.parse::<std::net::IpAddr>().is_err()
        && let Some((host, port_str)) = query.rsplit_once(':')
        && !host.is_empty()
        && let Ok(port) = port_str.parse::<u16>()
    {
        if !node.localsend_enabled() {
            node.use_localsend_for_now();
        }
        let peer = node
            .probe_localsend_peer(host, port)
            .await
            .with_context(|| format!("no LocalSend peer responded at {host}:{port}"))?;
        return Ok((peer.id, true));
    }
    if query.parse::<std::net::IpAddr>().is_ok() {
        if !node.localsend_enabled() {
            node.use_localsend_for_now();
        }
        let peer = node
            .probe_localsend_peer(query, default_port)
            .await
            .with_context(|| format!("no LocalSend peer responded at {query}:{default_port}"))?;
        return Ok((peer.id, true));
    }
    if node.localsend_enabled() {
        let q = query.to_ascii_lowercase();
        let ls_matches: Vec<_> = node
            .localsend_peers()
            .into_iter()
            .filter(|p| {
                p.id.to_string().starts_with(&q)
                    || p.alias.to_ascii_lowercase() == q
                    || p.ip.eq_ignore_ascii_case(&q)
            })
            .collect();
        if let [one] = ls_matches.as_slice() {
            return Ok((one.id, true));
        }
    }
    resolve(node, query).map(|id| (id, false))
}

pub(crate) async fn wait_until_online(node: &Node, id: DeviceId) -> Result<()> {
    let mut events = node.events();
    let is_online = |node: &Node| {
        node.paired_devices()
            .map(|ds| ds.iter().any(|d| d.id == id && matches!(d.link, LinkState::Online { .. })))
            .unwrap_or(false)
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !is_online(node) {
        match tokio::time::timeout_at(deadline, events.recv()).await {
            Ok(Err(RecvError::Closed)) => bail!("node stopped"),
            Ok(_) => {}
            Err(_) => bail!("the device didn't come online within 20 seconds"),
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_cli_live(
    progress: Option<&str>,
    indeterminate: bool,
    chip: Option<&str>,
    segments: Option<&str>,
    points: Option<&str>,
    chronometer: bool,
    countdown: Option<u64>,
    updates: &[String],
) -> Result<Option<NotificationLive>> {
    let has_any = progress.is_some()
        || indeterminate
        || chip.is_some()
        || segments.is_some()
        || points.is_some()
        || chronometer
        || countdown.is_some()
        || !updates.is_empty();
    if !has_any {
        return Ok(None);
    }
    let segments = match segments {
        Some(s) => parse_segments(s)?,
        None => Vec::new(),
    };
    let points = match points {
        Some(p) => parse_points(p)?,
        None => Vec::new(),
    };
    let seg_total: u32 = segments.iter().map(|s| s.length).sum();
    let (prog, max) = if let Some(p) = progress {
        let (c, m) = parse_progress(p)?;
        (Some(c), Some(if seg_total > 0 { seg_total } else { m }))
    } else if seg_total > 0 {
        (Some(0), Some(seg_total))
    } else if !updates.is_empty() && !indeterminate {
        (Some(0), Some(100))
    } else {
        (None, None)
    };
    let chrono = chronometer || countdown.is_some();
    let cd = countdown.is_some();
    Ok(NotificationLive {
        v: notify_limits::LIVE_VERSION,
        progress: prog,
        max,
        indeterminate,
        chip: chip.map(str::to_owned),
        segments,
        points,
        chronometer: chrono,
        countdown: cd,
    }
    .sanitized())
}

fn now_unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn default_command_title(first_token: &str) -> String {
    std::path::Path::new(first_token)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(first_token)
        .to_owned()
}
