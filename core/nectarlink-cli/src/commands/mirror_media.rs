// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Screen mirroring, remote input, the microphone, the webcam and media players.

use std::path::Path;

use crate::*;

/// `nectarlink input`: taps, swipes, scrolls or types on a paired phone's screen.
pub(crate) async fn input(
    cli: &Cli,
    node: &Node,
    device: &str,
    session: u32,
    action: &InputArg,
) -> Result<()> {
    use nectarlink_core::{MirrorInput, TouchAction};
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::MIRROR_VIEW.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    let touch = |action, x, y| MirrorInput::Touch { action, x, y, pointer: 0 };
    let inputs = match action {
        InputArg::Tap { x, y } => {
            vec![touch(TouchAction::Down, *x, *y), touch(TouchAction::Up, *x, *y)]
        }
        InputArg::Swipe { x1, y1, x2, y2 } => (0..=10)
            .map(|i| {
                let t = i as f32 / 10.0;
                let action = match i {
                    0 => TouchAction::Down,
                    10 => TouchAction::Up,
                    _ => TouchAction::Move,
                };
                touch(action, x1 + (x2 - x1) * t, y1 + (y2 - y1) * t)
            })
            .collect(),
        InputArg::Scroll { x, y, notches } => {
            vec![MirrorInput::Scroll { x: *x, y: *y, dx: 0.0, dy: *notches, page: false }]
        }
        InputArg::Key { key } => vec![MirrorInput::Key { key: key.clone() }],
        InputArg::Type { text } => vec![MirrorInput::Text { text: text.clone() }],
    };
    // Nothing shows the phone's screen here, so keys and text go as typing on it,
    // which the phone says it takes. Taps need a mirroring of that screen.
    let key = |name: &str| MirrorInput::Key { key: name.into() };
    let typing = session == nectarlink_core::MIRROR_SCREEN
        && matches!(action, InputArg::Key { .. } | InputArg::Type { .. });
    let inputs = if typing {
        std::iter::once(key(nectarlink_core::mirror_keys::KEYBOARD_ON))
            .chain(inputs)
            .chain([key(nectarlink_core::mirror_keys::KEYBOARD_OFF)])
            .collect()
    } else {
        inputs
    };
    for input in inputs {
        node.mirror_input(id, session, input).await.context("not sent")?;
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    // Let it leave before this client goes.
    tokio::time::sleep(Duration::from_millis(500)).await;
    say!("Sent.");
    Ok(())
}

/// `nectarlink remote`: moves a paired PC's mouse, types, or runs its presentation, as a phone.
pub(crate) async fn remote(cli: &Cli, node: &Node, device: &str, action: &RemoteArg) -> Result<()> {
    use nectarlink_core::{ButtonAction, KeyMod, MouseButton, RemoteInput, SlideAction};
    if !cli.as_phone {
        bail!("remote input is sent by phones: add --as-phone");
    }
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    match action {
        RemoteArg::Move { dx, dy } => {
            node.remote_check(id).await.context("the PC refused remote input")?;
            node.remote_move(id, *dx, *dy).await.context("move not sent")?;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        RemoteArg::Click { button, down, up } => {
            let button = match button {
                MouseButtonArg::Left => MouseButton::Left,
                MouseButtonArg::Right => MouseButton::Right,
                MouseButtonArg::Middle => MouseButton::Middle,
            };
            let action = if *down {
                ButtonAction::Down
            } else if *up {
                ButtonAction::Up
            } else {
                ButtonAction::Click
            };
            node.remote_input(id, RemoteInput::Button { button, action })
                .await
                .context("the PC refused remote input")?;
        }
        RemoteArg::Scroll { dx, dy } => {
            node.remote_input(id, RemoteInput::Scroll { dx: *dx, dy: *dy })
                .await
                .context("the PC refused remote input")?;
        }
        RemoteArg::Type { text } => {
            node.remote_input(id, RemoteInput::Text { text: text.clone() })
                .await
                .context("the PC refused remote input")?;
        }
        RemoteArg::Key { key, ctrl, alt, shift, win } => {
            let mut mods = Vec::new();
            if *ctrl {
                mods.push(KeyMod::Ctrl);
            }
            if *alt {
                mods.push(KeyMod::Alt);
            }
            if *shift {
                mods.push(KeyMod::Shift);
            }
            if *win {
                mods.push(KeyMod::Win);
            }
            node.remote_input(id, RemoteInput::Key { key: key.clone(), mods })
                .await
                .context("the PC refused remote input")?;
        }
        RemoteArg::Slide { action } => {
            let action = match action {
                SlideArg::Next => SlideAction::Next,
                SlideArg::Previous => SlideAction::Previous,
                SlideArg::Start => SlideAction::Start,
                SlideArg::Stop => SlideAction::Stop,
                SlideArg::Black => SlideAction::Black,
            };
            node.remote_input(id, RemoteInput::Slide { action })
                .await
                .context("the PC refused remote input")?;
        }
        RemoteArg::Laser { x, y, off } => {
            if *off {
                node.remote_laser(id, false, 0.0, 0.0).await.context("the PC refused remote input")?;
            } else {
                let (x, y) = (x.unwrap_or(0.5), y.unwrap_or(0.5));
                node.remote_check(id).await.context("the PC refused remote input")?;
                node.remote_laser(id, true, x, y).await.context("laser not sent")?;
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
    say!("Sent.");
    Ok(())
}

/// `nectarlink apps`: lists the apps a paired phone can open in windows of their own.
pub(crate) async fn apps(node: &Node, device: &str, at: &[SocketAddr]) -> Result<()> {
    let id = resolve(node, device)?;
    if !at.is_empty() {
        node.add_known_addrs(id, at);
    }
    wait_until_online(node, id).await?;
    for app in node.mirror_apps(id).await.context("no apps")? {
        say!(
            "{:<40} {}{}",
            app.pkg,
            app.label,
            app.icon.map(|i| format!(" ({} B icon)", i.len())).unwrap_or_default()
        );
    }
    Ok(())
}

/// The arguments of `nectarlink mirror`.
pub(crate) struct MirrorArgs<'a> {
    pub(crate) device: &'a str,
    pub(crate) out: &'a Path,
    pub(crate) seconds: u64,
    pub(crate) at: &'a [SocketAddr],
    pub(crate) sound: &'a Option<PathBuf>,
    pub(crate) app: &'a Option<String>,
    pub(crate) tap: &'a [String],
    pub(crate) resize: &'a Option<String>,
}

/// `nectarlink mirror`: saves a paired phone's screen to a file.
pub(crate) async fn mirror(cli: &Cli, node: &Node, args: MirrorArgs<'_>) -> Result<()> {
    let MirrorArgs { device, out, seconds, at, sound, app, tap, resize } = args;
    let recording = std::sync::Arc::new(Recording::default());
    *recording.file.lock().unwrap() = Some(std::fs::File::create(out).context("can't create the file")?);
    let _ = RECORDING.set(recording.clone());
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::MIRROR_VIEW.into());
    if sound.is_some() {
        offers.push(nectarlink_core::MIRROR_LISTEN.into());
    }
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let id = resolve(node, device)?;
    if !at.is_empty() {
        node.add_known_addrs(id, at);
    }
    wait_until_online(node, id).await?;
    // An app window is a session of its own.
    let session = u32::from(app.is_some());
    let options = nectarlink_core::MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: sound.is_some() && app.is_none(),
        session,
        app: app.clone(),
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };
    let mut events = node.events();
    node.mirror_start(id, options).await.context("the phone didn't ask its user")?;
    say!("Asked the phone; accept on the phone. Recording for {seconds} s after the first frame.");
    mirror_begins(&mut events, id).await?;
    let started = std::time::Instant::now();
    if let Some(dim) = resize {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let (w, h) = dim.split_once('x').context("--resize takes WxH")?;
        let (w, h): (u32, u32) = (w.trim().parse()?, h.trim().parse()?);
        node.mirror_resize(id, session, w, h, 100, None).await.context("resize not sent")?;
        say!("Resized to {w}x{h}.");
    }
    for at in tap {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let (x, y) = at.split_once(',').context("--tap takes x,y")?;
        let (x, y): (f32, f32) = (x.trim().parse()?, y.trim().parse()?);
        use nectarlink_core::{MirrorInput, TouchAction};
        for action in [TouchAction::Down, TouchAction::Up] {
            node.mirror_input(id, session, MirrorInput::Touch { action, x, y, pointer: 0 })
                .await
                .context("not sent")?;
        }
        say!("Tapped {x},{y}.");
    }
    let left = std::time::Duration::from_secs(seconds).saturating_sub(started.elapsed());
    let _ = tokio::time::timeout(left, async {
        loop {
            if let Ok(NodeEvent::Mirroring { session: s, on: false, .. }) = events.recv().await
                && s == session
            {
                break;
            }
        }
    })
    .await;
    node.mirror_stop(id, session).await;
    let RecordingStats { frames, keyframes, bytes, size } = *recording.stats.lock().unwrap();
    let secs = started.elapsed().as_secs_f64();
    say!(
        "{frames} frames ({keyframes} keyframes) in {secs:.1} s: {:.1} fps, {:.1} Mbit/s{}",
        f64::from(frames) / secs,
        bytes as f64 * 8.0 / secs / 1e6,
        size.map(|(w, h)| format!(", {w}x{h}")).unwrap_or_default()
    );
    if let Some(path) = sound {
        let (config, samples) = std::mem::take(&mut *recording.sound.lock().unwrap());
        match config {
            Some(config) => {
                let peak = samples
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| i16::from_le_bytes(*s).unsigned_abs())
                    .max()
                    .unwrap_or(0);
                let ms = samples.len() as u64 * 1000 / (u64::from(config.rate) * config.frame_bytes() as u64);
                write_wav(path, config.rate, config.channels, &samples).context("can't save the sound")?;
                say!("Sound: {ms} ms, peak {peak} of 32767.");
            }
            None => say!("No sound came."),
        }
    }
    Ok(())
}

/// `nectarlink mic`: the phone as a microphone, as a phone.
pub(crate) async fn mic(
    cli: &Cli,
    node: &Node,
    device: &str,
    seconds: u64,
    wav: &Option<PathBuf>,
    wait: u64,
) -> Result<()> {
    if !cli.as_phone {
        bail!("phones lend their microphone: add --as-phone");
    }
    // The WAV's samples, or silence made 10 ms at a time.
    let samples = match wav {
        Some(path) => {
            let bytes = std::fs::read(path).context("can't read the WAV")?;
            match read_wav(&bytes) {
                Some((48_000, 1, samples)) => Some(samples.to_vec()),
                _ => bail!("the WAV must be 16-bit mono at 48 kHz"),
            }
        }
        None => None,
    };
    let (asked, mut asks) = tokio::sync::mpsc::unbounded_channel();
    let _ = MIC_ASKS.set(asked);
    let mut caps = cli.offers.clone();
    caps.push(nectarlink_core::MIC_STREAM.into());
    node.update_power(node_power(cli), with_base_caps(caps)).await;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    say!("Waiting for the PC to ask for the microphone.");
    let asked_by = tokio::time::timeout(std::time::Duration::from_secs(wait), asks.recv())
        .await
        .ok()
        .flatten()
        .context("the PC didn't ask")?;
    if asked_by != id {
        bail!("another PC asked");
    }
    let stream = node.mic_open(id).await.context("can't open the microphone stream")?;
    let seconds = seconds as usize;
    // Sending waits for room, so it runs off the async threads.
    let sent = tokio::task::spawn_blocking(move || {
        let config = nectarlink_core::MirrorAudioConfig {
            codec: nectarlink_core::MIRROR_PCM.into(),
            rate: 48_000,
            channels: 1,
        };
        stream.send(nectarlink_core::PacketKind::Config, 0, config.to_cbor());
        let started = std::time::Instant::now();
        let mut sent = 0usize;
        // 10 ms at a time, in real time.
        let silence = [0u8; 960];
        let chunks: Box<dyn Iterator<Item = &[u8]>> = match &samples {
            Some(samples) => Box::new(samples.chunks(960)),
            None => Box::new(std::iter::repeat(&silence[..])),
        };
        for (i, chunk) in chunks.take(seconds.saturating_mul(100)).enumerate() {
            let due = std::time::Duration::from_millis(i as u64 * 10);
            if let Some(wait) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(wait);
            }
            if stream.send(nectarlink_core::PacketKind::Frame, i as u64 * 10_000, chunk.to_vec())
                == nectarlink_core::MirrorSend::Closed
            {
                say!("The PC stopped listening.");
                break;
            }
            sent += chunk.len();
        }
        stream.close();
        sent
    })
    .await?;
    node.mic_stop(id).await;
    say!("Sent {} ms of sound.", sent / 96);
    Ok(())
}

/// `nectarlink watch`: Play on phone, as a phone: saves what a PC streams.
pub(crate) async fn watch_playback(
    cli: &Cli,
    node: &Node,
    device: &str,
    out: &Path,
    seconds: u64,
    sound: &Option<PathBuf>,
    wait: u64,
) -> Result<()> {
    if !cli.as_phone {
        bail!("phones watch what a PC plays: add --as-phone");
    }
    let recording = std::sync::Arc::new(Recording::default());
    *recording.file.lock().unwrap() = Some(std::fs::File::create(out).context("can't create the file")?);
    let _ = RECORDING.set(recording.clone());
    let (offered, mut offers) = tokio::sync::mpsc::unbounded_channel();
    let _ = WATCH_OFFERS.set(offered);
    let mut caps = cli.offers.clone();
    caps.push(nectarlink_core::MEDIA_WATCH.into());
    caps.push(nectarlink_core::MIRROR_VIEW.into());
    node.update_power(node_power(cli), with_base_caps(caps)).await;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    say!("Waiting for the PC to offer something to watch (Play on phone on its media card).");
    let (player, file) = tokio::time::timeout(std::time::Duration::from_secs(wait), async {
        while let Some((from, player, _, file)) = offers.recv().await {
            if from == id {
                return Some((player, file));
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .context("no offer came")?;
    // A video file: read it all from the PC, as the phone's player would.
    if let Some(file) = file {
        use std::io::Write;
        drop(recording.file.lock().unwrap().take());
        let mut saved = std::fs::File::create(out).context("can't create the file")?;
        let started = std::time::Instant::now();
        let mut offset = 0u64;
        while offset < file.size {
            let (size, bytes) = node
                .watch_file_read(id, offset, nectarlink_core::MEDIA_WATCH_MAX_READ)
                .await
                .context("the PC didn't send the file")?;
            if bytes.is_empty() || size != file.size || offset + bytes.len() as u64 > file.size {
                bail!("the PC sent {} bytes at {offset} of {size}", bytes.len());
            }
            saved.write_all(&bytes)?;
            offset += bytes.len() as u64;
        }
        let secs = started.elapsed().as_secs_f64().max(0.001);
        say!(
            "Read {} ({offset} bytes) in {secs:.1} s, {:.1} MB/s; it plays from {} ms.",
            file.name,
            offset as f64 / secs / 1e6,
            file.position
        );
        return Ok(());
    }
    let mut events = node.events();
    let options = nectarlink_core::MirrorStart {
        max_size: 1920,
        fps: 30,
        bitrate: 8_000_000,
        audio: true,
        session: nectarlink_core::MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: Some(player.clone()),
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };
    node.mirror_start(id, options).await.context("the PC didn't stream it")?;
    say!("Watching {player}; recording for {seconds} s after the first frame.");
    mirror_begins(&mut events, id).await?;
    let started = std::time::Instant::now();
    let mut sound_bytes: Vec<u8> = Vec::new();
    let mut sound_format = None;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(seconds), async {
        loop {
            match events.recv().await {
                Ok(NodeEvent::PcAudioFrame { device, sample_rate, channels, pcm }) if device == id => {
                    sound_format = Some((sample_rate, channels));
                    sound_bytes.extend_from_slice(&pcm);
                }
                Ok(NodeEvent::Mirroring { on: false, .. }) => break,
                Err(RecvError::Closed) => break,
                _ => {}
            }
        }
    })
    .await;
    node.mirror_stop(id, nectarlink_core::MIRROR_SCREEN).await;
    let RecordingStats { frames, keyframes, bytes, size } = *recording.stats.lock().unwrap();
    let secs = started.elapsed().as_secs_f64();
    say!(
        "{frames} frames ({keyframes} keyframes) in {secs:.1} s: {:.1} fps, {:.1} Mbit/s{}",
        f64::from(frames) / secs,
        bytes as f64 * 8.0 / secs / 1e6,
        size.map(|(w, h)| format!(", {w}x{h}")).unwrap_or_default()
    );
    match sound_format {
        Some((rate, channels)) => {
            let ms = sound_bytes.len() as u64 * 1000 / (u64::from(rate) * u64::from(channels) * 2);
            say!("Sound: {ms} ms at {rate} Hz, {channels} channels.");
            if let Some(path) = sound {
                write_wav(path, rate, channels, &sound_bytes).context("can't save the sound")?;
            }
        }
        None => say!("No sound came."),
    }
    Ok(())
}

/// The arguments of `nectarlink screen`.
pub(crate) struct ScreenArgs<'a> {
    pub(crate) video: &'a Path,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) fps: u32,
    pub(crate) sound: &'a Option<PathBuf>,
    pub(crate) apps: bool,
}

/// `nectarlink screen`: shares a video as this phone's screen.
pub(crate) async fn screen(cli: &Cli, node: &Node, args: ScreenArgs<'_>) -> Result<()> {
    let ScreenArgs { video, width, height, fps, sound, apps } = args;
    if !cli.as_phone {
        bail!("screens are shared by phones: add --as-phone");
    }
    let stream = std::fs::read(video).context("can't read the video")?;
    let units = access_units(&stream);
    if units.is_empty() {
        bail!("no access unit delimiters in the video");
    }
    let sound = sound.as_deref().map(std::fs::read).transpose().context("can't read the sound")?;
    let sound = match &sound {
        Some(bytes) => {
            let (rate, channels, samples) = read_wav(bytes).context("not a 16-bit PCM WAV file")?;
            Some((rate, channels, std::sync::Arc::new(samples.to_vec())))
        }
        None => None,
    };
    let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let _ = SCREEN_ASKS.set(asks);
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::MIRROR_CAPTURE.into());
    if sound.is_some() {
        offers.push(nectarlink_core::MIRROR_AUDIO_PLAYBACK.into());
    }
    if apps {
        SCREEN_APPS.store(true, std::sync::atomic::Ordering::Relaxed);
        offers.push(nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into());
        offers.push(nectarlink_core::MIRROR_APP_PROFILES.into());
        offers.push("notify.mirror".into());
    }
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    if apps {
        if let Ok(paired) = node.paired_devices()
            && let Some(first) = paired.first()
        {
            let _ = tokio::time::timeout(Duration::from_secs(3), wait_until_online(node, first.id)).await;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        node.notification_posted(Notification {
            key: "cli|screen|chat".into(),
            app: "com.example.chat".into(),
            app_name: "Chat".into(),
            title: Some("Alice".into()),
            text: Some("Tap to open Chat in an app window".into()),
            sub: None,
            when: now_ms,
            actions: vec![NotificationAction {
                id: "read".into(),
                title: "Mark as read".into(),
                reply: false,
            }],
            silent: true,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: Some(sample_icon(2)),
            image: None,
            live: None,
            conversation: None,
        })
        .await;
    }
    say!("Sharing a {width}x{height} screen ({} frames) with PCs that ask.", units.len());
    let streamer = node.clone();
    let (width, height, fps) = (width, height, fps);
    tokio::spawn(async move {
        while let Some((pc, wants_sound, session)) = asked.recv().await {
            let mirror = match streamer.mirror_open(pc).await {
                Ok(mirror) => std::sync::Arc::new(mirror),
                Err(e) => {
                    say!("Couldn't open the stream: {e}");
                    continue;
                }
            };
            let pending = std::sync::Arc::new(std::sync::Mutex::new(None));
            {
                let mut sessions = SCREEN_SESSIONS.lock().unwrap();
                sessions.retain(|(s, _, old)| {
                    if *s == session {
                        old.close();
                        false
                    } else {
                        true
                    }
                });
                sessions.push((session, pending.clone(), mirror.clone()));
            }
            let units = units.clone();
            std::thread::spawn(move || stream_screen(&mirror, &units, width, height, fps, session, &pending));
            if let (true, Some((rate, channels, samples))) = (wants_sound, sound.clone()) {
                match streamer.mirror_open_audio(pc).await {
                    Ok(stream) => {
                        std::thread::spawn(move || stream_sound(&stream, rate, channels, &samples));
                    }
                    Err(e) => say!("Couldn't open the sound stream: {e}"),
                }
            }
        }
    });
    watch(node, false).await?;
    Ok(())
}

/// The arguments of `nectarlink webcam`.
pub(crate) struct WebcamArgs<'a> {
    pub(crate) video: &'a Path,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) fps: u32,
    pub(crate) camera: &'a str,
    pub(crate) to: &'a Option<String>,
}

/// `nectarlink webcam`: streams a video as this phone's camera.
pub(crate) async fn webcam(cli: &Cli, node: &Node, args: WebcamArgs<'_>) -> Result<()> {
    let WebcamArgs { video, width, height, fps, camera, to } = args;
    if !cli.as_phone {
        bail!("webcams are shared by phones: add --as-phone");
    }
    let stream = std::fs::read(video).context("can't read the video")?;
    let units = std::sync::Arc::new(access_units(&stream));
    if units.is_empty() {
        bail!("no access unit delimiters in the video");
    }
    let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let _ = WEBCAM_ASKS.set(asks.clone());
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::WEBCAM_STREAM.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    say!("Sharing a {width}x{height} webcam ({} frames) with PCs.", units.len());
    if let Some(target) = to {
        let pc = resolve(node, target)?;
        wait_until_online(node, pc).await?;
        let _ = asks.send((pc, camera.to_owned()));
    }
    let streamer = node.clone();
    let (width, height, fps) = (width, height, fps);
    tokio::spawn(async move {
        while let Some((pc, cam)) = asked.recv().await {
            let webcam = match streamer.webcam_open(pc).await {
                Ok(s) => std::sync::Arc::new(s),
                Err(e) => {
                    say!("Couldn't open the webcam stream: {e}");
                    continue;
                }
            };
            {
                let mut sessions = WEBCAM_SESSIONS.lock().unwrap();
                sessions.retain(|(p, old)| {
                    if *p == pc {
                        old.close();
                        false
                    } else {
                        true
                    }
                });
                sessions.push((pc, webcam.clone()));
            }
            let units = units.clone();
            std::thread::spawn(move || stream_webcam(&webcam, &units, width, height, fps, &cam));
        }
    });
    watch(node, false).await?;
    Ok(())
}

/// `nectarlink media`: controls what plays on a paired device.
pub(crate) async fn media(
    node: &Node,
    device: &str,
    action: &MediaCommandArg,
    player: &Option<String>,
    position: &Option<u64>,
) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    let player = match player {
        Some(player) => player.clone(),
        None => first_player(node, id).await?,
    };
    node.media_command(id, player.clone(), (*action).into(), position.map(|s| s * 1000))
        .await
        .context("media command failed")?;
    say!("Done ({player}).");
    Ok(())
}

/// `nectarlink play`: shares a song as playing here, as a phone.
pub(crate) async fn play_media(
    cli: &Cli,
    node: &Node,
    title: &str,
    artist: &str,
    app: &str,
    length: u64,
    art: &Option<PathBuf>,
) -> Result<()> {
    let mut offers = cli.offers.clone();
    offers.push("media.control".into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    play(node, title, artist, app, length, art.as_deref()).await?;
    Ok(())
}

/// How long the phone's request to share stays up.
const ASKED_FOR: Duration = Duration::from_secs(120);

/// Returns once `device`'s picture starts coming, or says why it doesn't:
/// its user said no, it went away, or nobody answered.
async fn mirror_begins(
    events: &mut tokio::sync::broadcast::Receiver<NodeEvent>,
    device: DeviceId,
) -> Result<()> {
    let begins = async {
        loop {
            match events.recv().await {
                Ok(NodeEvent::Mirroring { device: d, on, .. }) if d == device => {
                    if on {
                        return Ok(());
                    }
                    bail!("it was declined, or ended before it began");
                }
                Ok(NodeEvent::LinkChanged { device: d, link: LinkState::Offline { .. } }) if d == device => {
                    bail!("the device went offline")
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => bail!("node stopped"),
            }
        }
    };
    tokio::time::timeout(ASKED_FOR, begins).await.context("nobody answered on the device")?
}
