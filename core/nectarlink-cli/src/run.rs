// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(crate) async fn run(cli: &Cli, node: &Node) -> Result<()> {
    match &cli.command {
        Command::Id => {
            println!("Device ID: {}", node.device_id());
            for addr in node.direct_addrs().await {
                println!("Address:   {addr}");
            }
        }
        Command::Pair => pair(node).await?,
        Command::Join { link } => {
            println!("Pairing…");
            node.pairing_join(link).await.context("pairing failed")?;
            println!("✓ Paired.");
        }
        Command::Nearby { device: None, wait } => {
            println!("Looking for devices on this network for {wait}s…");
            node.set_discovery_fast(true);
            tokio::time::sleep(Duration::from_secs(*wait)).await;
            let found = node.discovered_devices();
            if found.is_empty() {
                println!("No devices found. Make sure the other device is showing its pairing screen.");
            }
            for d in found {
                println!("{}  {}", d.id, d.name.as_deref().unwrap_or("(unnamed)"));
            }
        }
        Command::Nearby { device: Some(device), .. } => nearby(node, parse_id(device)?).await?,
        Command::Devices { wait } => {
            tokio::time::sleep(Duration::from_secs(*wait)).await;
            let devices = node.paired_devices()?;
            let localsend = node.localsend_peers();
            if devices.is_empty() && localsend.is_empty() {
                println!("No paired devices. Run `nectarlink pair` to pair one.");
            }
            for d in devices {
                print_device(&d);
            }
            for p in localsend {
                println!(
                    "{:<24} {:<10} LocalSend ({}://{}:{})  {}",
                    p.alias, p.device_type, p.protocol, p.ip, p.port, p.id
                );
            }
        }
        Command::Ring { device, off } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.ring(id, !off).await.context("ring failed")?;
            println!("{}", if *off { "Stopped ringing." } else { "Ringing…" });
        }
        Command::Send { device, files, open } => {
            let (id, is_localsend) = resolve_send_target(node, device, cli.localsend_port).await?;
            if !is_localsend {
                wait_until_online(node, id).await?;
            }
            send_files(node, id, files, *open).await?;
        }
        Command::Record { device, duration, file, markers } => {
            if !cli.as_phone {
                bail!("voice recordings are sent by phones: add --as-phone");
            }
            let parsed_markers: Vec<nectarlink_core::RecordingMarker> =
                markers.iter().map(|s| parse_recording_marker(s)).collect::<Result<Vec<_>>>()?;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            send_recording(node, id, *duration, file.as_deref(), parsed_markers).await?;
        }
        Command::Clip { device, text, image } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            match (text, image) {
                (_, Some(path)) => {
                    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase) {
                        Some(e) if e == "png" => "image/png",
                        Some(e) if e == "jpg" || e == "jpeg" => "image/jpeg",
                        _ => anyhow::bail!("only PNG and JPEG images can go on the clipboard"),
                    };
                    let bytes =
                        std::fs::read(path).with_context(|| format!("can't read {}", path.display()))?;
                    node.send_clipboard_image(id, mime.into(), bytes).await.context("clipboard failed")?;
                }
                (Some(text), None) => {
                    node.send_clipboard(id, text.clone()).await.context("clipboard failed")?
                }
                (None, None) => unreachable!("clap requires text or --image"),
            }
            println!("Sent.");
        }
        Command::Dismiss { device, key } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.dismiss_notification(id, key.clone()).await.context("dismiss failed")?;
            println!("Dismissed.");
        }
        Command::Act { device, key, action, reply } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.run_notification_action(id, key.clone(), action.clone(), reply.clone())
                .await
                .context("action failed")?;
            println!("Done.");
        }
        Command::Connect { device, addrs } => {
            let id = resolve(node, device)?;
            node.add_known_addrs(id, addrs);
            wait_until_online(node, id).await?;
            println!("✓ Connected.");
        }
        Command::Unpair { device } => {
            let id = resolve(node, device)?;
            node.unpair(id).await?;
            println!("✓ Unpaired.");
        }
        Command::LinkTest { device, over_relay } => {
            let id = match device {
                Some(device) => resolve(node, device)?,
                None => match node.paired_devices()?.as_slice() {
                    [one] => one.id,
                    [] => bail!("no paired device; pair one first"),
                    _ => bail!("more than one device is paired; name the one to test"),
                },
            };
            wait_until_online(node, id).await?;
            if *over_relay {
                println!("Over the internet the speed test can use up to 256 MiB of mobile data.");
            }
            println!("Testing…");
            let test = node.link_test(id, *over_relay).await.context("link test failed")?;
            println!("{}", link_test_line(&test));
        }
        Command::Caps { device, wait } => {
            let id = resolve(node, device)?;
            if *wait > 0
                && tokio::time::timeout(Duration::from_secs(*wait), wait_until_online(node, id))
                    .await
                    .is_err()
            {
                println!("(not connected; showing what the device offered last time)");
            }
            print_capabilities(node, id)?;
        }
        Command::Toggle { device, name: None, .. } => {
            let id = resolve(node, device)?;
            for (name, on) in node.device_toggles(id)? {
                println!("{name:<16} {}", if on { "on" } else { "off" });
            }
        }
        Command::Toggle { device, name: Some(name), state } => {
            let id = resolve(node, device)?;
            let current = node.device_toggles(id)?.into_iter().find(|(n, _)| n == name).map(|(_, on)| on);
            let Some(current) = current else {
                bail!("unknown toggle {name:?}; run without a name to list them")
            };
            let on = match state {
                Some(OnOff::On) => true,
                Some(OnOff::Off) => false,
                None => !current,
            };
            node.set_device_toggle(id, name, on)?;
            println!("{name} is now {}", if on { "on" } else { "off" });
        }
        Command::Toggles { device, action: None } => {
            let mut events = node.events();
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            let toggles = match node.phone_toggles(id) {
                Some(t) => t,
                None => {
                    let wait = async {
                        loop {
                            if let Ok(NodeEvent::PhoneToggles { device: d, toggles }) = events.recv().await
                                && d == id
                            {
                                return toggles;
                            }
                        }
                    };
                    tokio::time::timeout(Duration::from_secs(5), wait)
                        .await
                        .context("the phone didn't report its quick settings")?
                }
            };
            print_phone_toggles(node, id, &toggles)?;
        }
        Command::Toggles { device, action: Some(TogglesArg::Set { id: toggle_id, value }) } => {
            let parsed = parse_phone_toggle_value(toggle_id, value)?;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.set_phone_toggle(id, toggle_id.clone(), parsed)
                .await
                .with_context(|| format!("couldn't set {toggle_id}"))?;
            println!("{toggle_id} set to {value}.");
        }
        Command::Run => watch(node, false).await?,
        Command::Photos { device: None, .. } => {
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::PHOTOS_SHOW.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            watch(node, true).await?;
        }
        Command::Photos { device: Some(device), action } => {
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::PHOTOS_SHOW.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            match action.as_ref().unwrap_or(&PhotosArg::List { album: None, before: None, limit: 30 }) {
                PhotosArg::Albums => {
                    for a in node.photo_albums(id).await.context("can't list albums")? {
                        println!(
                            "{:<24} {:>5}  {} (cover {})",
                            a.id,
                            a.count,
                            a.name,
                            a.cover.as_deref().unwrap_or("-")
                        );
                    }
                }
                PhotosArg::List { album, before, limit } => {
                    for item in node
                        .photo_list(id, album.clone(), before.clone(), *limit)
                        .await
                        .context("can't list photos")?
                    {
                        let dim = if item.width > 0 && item.height > 0 {
                            format!(" {}x{}", item.width, item.height)
                        } else {
                            String::new()
                        };
                        let dur = item
                            .duration
                            .map(|ms| format!(" video {}", clock(u64::from(ms))))
                            .unwrap_or_default();
                        let alb = item.album.map(|a| format!(" [{a}]")).unwrap_or_default();
                        println!(
                            "{:<18} {:>9} B  {}  {}{}{}{}",
                            item.id, item.size, item.date, item.name, dim, dur, alb
                        );
                    }
                }
                PhotosArg::Thumbs { ids, out } => {
                    let dir = out.clone().unwrap_or_else(|| PathBuf::from("."));
                    std::fs::create_dir_all(&dir).context("can't create output directory")?;
                    let thumbs =
                        node.photo_thumbs(id, ids.clone()).await.context("can't fetch thumbnails")?;
                    for t in thumbs {
                        let safe = t.id.replace([':', '/', '\\'], "-");
                        let path = dir.join(format!("{safe}.jpg"));
                        std::fs::write(&path, &t.data).context("can't write thumbnail")?;
                        println!("{} ({} B) -> {}", t.id, t.data.len(), path.display());
                    }
                }
                PhotosArg::Get { ids } => {
                    let mut events = node.events();
                    let transfer_id =
                        node.fetch_photos(id, ids.clone()).await.context("can't download photos")?;
                    loop {
                        match events.recv().await {
                            Ok(NodeEvent::Transfer(t)) if t.id == transfer_id => match t.state {
                                TransferState::Done { saved } => {
                                    for path in saved {
                                        println!("{}", path.display());
                                    }
                                    break;
                                }
                                TransferState::Failed(why) => bail!("download failed: {why:?}"),
                                TransferState::Cancelled => bail!("download cancelled"),
                                _ => {}
                            },
                            Ok(_) | Err(RecvError::Lagged(_)) => {}
                            Err(RecvError::Closed) => bail!("node stopped"),
                        }
                    }
                }
            }
        }
        Command::Input { device, session, action } => {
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
                    vec![MirrorInput::Scroll { x: *x, y: *y, dx: 0.0, dy: *notches }]
                }
                InputArg::Key { key } => vec![MirrorInput::Key { key: key.clone() }],
                InputArg::Type { text } => vec![MirrorInput::Text { text: text.clone() }],
            };
            for input in inputs {
                node.mirror_input(id, *session, input).await.context("not sent")?;
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            // Let it leave before this client goes.
            tokio::time::sleep(Duration::from_millis(500)).await;
            println!("Sent.");
        }
        Command::Remote { device, action } => {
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
                        node.remote_laser(id, false, 0.0, 0.0)
                            .await
                            .context("the PC refused remote input")?;
                    } else {
                        let (x, y) = (x.unwrap_or(0.5), y.unwrap_or(0.5));
                        node.remote_check(id).await.context("the PC refused remote input")?;
                        node.remote_laser(id, true, x, y).await.context("laser not sent")?;
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
            println!("Sent.");
        }
        Command::Deck { device, action: None } => {
            let mut events = node.events();
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            let layout = match node.deck_layout(id) {
                Some(l) => l,
                None => {
                    let wait = async {
                        loop {
                            if let Ok(NodeEvent::DeckLayout { device: d, layout }) = events.recv().await
                                && d == id
                            {
                                return layout;
                            }
                        }
                    };
                    tokio::time::timeout(Duration::from_secs(5), wait)
                        .await
                        .context("the PC didn't report its deck layout")?
                }
            };
            let state = match node.deck_state(id) {
                Some(s) => s,
                None => {
                    let wait = async {
                        loop {
                            if let Ok(NodeEvent::DeckState { device: d, state }) = events.recv().await
                                && d == id
                            {
                                return state;
                            }
                        }
                    };
                    tokio::time::timeout(Duration::from_millis(500), wait)
                        .await
                        .ok()
                        .or_else(|| node.deck_state(id))
                        .unwrap_or_default()
                }
            };
            print_deck(&layout, &state);
        }
        Command::Deck { device, action: Some(DeckArg::Press { tile }) } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.deck_press(id, tile.clone())
                .await
                .with_context(|| format!("the PC refused deck tile {tile:?}"))?;
            println!("Pressed {tile}.");
        }
        Command::Deck { device, action: Some(DeckArg::Volume { level }) } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.set_pc_audio(id, Some(*level), None)
                .await
                .with_context(|| format!("couldn't set PC volume to {level}%"))?;
            println!("PC volume set to {level}%.");
        }
        Command::Deck { device, action: Some(DeckArg::Mute { state }) } => {
            let muted = matches!(state, OnOff::On);
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            node.set_pc_audio(id, None, Some(muted)).await.context("couldn't set PC mute")?;
            println!("PC speakers {}.", if muted { "muted" } else { "unmuted" });
        }
        Command::Storage { device, at, action } => {
            let id = resolve(node, device)?;
            if !at.is_empty() {
                node.add_known_addrs(id, at);
            }
            wait_until_online(node, id).await?;
            match action {
                StorageArg::Ls { path } => {
                    let entries = node
                        .storage_list(id, path.clone())
                        .await
                        .with_context(|| format!("failed to list {path:?}"))?;
                    if entries.is_empty() {
                        println!("(empty)");
                    }
                    for e in entries {
                        if e.is_dir {
                            println!("dir        {:>10}  {}/", "-", e.name);
                        } else {
                            println!("file  {:>10} B  {}", e.size, e.name);
                        }
                    }
                }
                StorageArg::Get { remote, local, offset, length } => {
                    let out = match local {
                        Some(p) => p.clone(),
                        None => {
                            let file_name = remote.rsplit('/').next().unwrap_or(remote.as_str());
                            if file_name.is_empty() {
                                bail!("specify a file path on the phone");
                            }
                            PathBuf::from(file_name)
                        }
                    };
                    let (_meta, bytes) = node
                        .storage_read(id, remote.clone(), *offset, *length)
                        .await
                        .with_context(|| format!("failed to read {remote:?}"))?;
                    std::fs::write(&out, &bytes)
                        .with_context(|| format!("failed to write {}", out.display()))?;
                    println!("Saved {} ({} bytes).", out.display(), bytes.len());
                }
                StorageArg::Put { local, remote } => {
                    let done = node
                        .storage_write(id, remote.clone(), local)
                        .await
                        .with_context(|| format!("failed to upload {} -> {remote}", local.display()))?;
                    println!("Uploaded {remote} ({} bytes).", done.size);
                }
                StorageArg::Mkdir { path } => {
                    node.storage_mkdir(id, path.clone())
                        .await
                        .with_context(|| format!("failed to create folder {path:?}"))?;
                    println!("Created {path}/");
                }
                StorageArg::Rm { path, unconfirmed } => {
                    node.storage_delete(id, path.clone(), !*unconfirmed)
                        .await
                        .with_context(|| format!("failed to delete {path:?}"))?;
                    println!("Deleted {path}");
                }
                StorageArg::Mv { from, to } => {
                    node.storage_rename(id, from.clone(), to.clone(), false)
                        .await
                        .with_context(|| format!("failed to rename {from:?} -> {to:?}"))?;
                    println!("Renamed {from} -> {to}");
                }
            }
        }
        Command::Apps { device, at } => {
            let id = resolve(node, device)?;
            if !at.is_empty() {
                node.add_known_addrs(id, at);
            }
            wait_until_online(node, id).await?;
            for app in node.mirror_apps(id).await.context("no apps")? {
                println!(
                    "{:<40} {}{}",
                    app.pkg,
                    app.label,
                    app.icon.map(|i| format!(" ({} B icon)", i.len())).unwrap_or_default()
                );
            }
        }
        Command::Mirror { device, out, seconds, at, sound, app, tap, resize } => {
            let recording = std::sync::Arc::new(Recording::default());
            *recording.file.lock().unwrap() =
                Some(std::fs::File::create(out).context("can't create the file")?);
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
            };
            node.mirror_start(id, options).await.context("the phone didn't ask its user")?;
            println!(
                "Asked the phone; accept on the phone. Recording for {seconds} s after the first frame."
            );
            let mut events = node.events();
            loop {
                if let Ok(NodeEvent::Mirroring { on: true, .. }) = events.recv().await {
                    break;
                }
            }
            let started = std::time::Instant::now();
            if let Some(dim) = resize {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let (w, h) = dim.split_once('x').context("--resize takes WxH")?;
                let (w, h): (u32, u32) = (w.trim().parse()?, h.trim().parse()?);
                node.mirror_resize(id, session, w, h, 100).await.context("resize not sent")?;
                println!("Resized to {w}x{h}.");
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
                println!("Tapped {x},{y}.");
            }
            let left = std::time::Duration::from_secs(*seconds).saturating_sub(started.elapsed());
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
            println!(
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
                        let ms = samples.len() as u64 * 1000
                            / (u64::from(config.rate) * config.frame_bytes() as u64);
                        write_wav(path, config.rate, config.channels, &samples)
                            .context("can't save the sound")?;
                        println!("Sound: {ms} ms, peak {peak} of 32767.");
                    }
                    None => println!("No sound came."),
                }
            }
        }
        Command::Mic { device, seconds, wav, wait } => {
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
            println!("Waiting for the PC to ask for the microphone.");
            let asked_by = tokio::time::timeout(std::time::Duration::from_secs(*wait), asks.recv())
                .await
                .ok()
                .flatten()
                .context("the PC didn't ask")?;
            if asked_by != id {
                bail!("another PC asked");
            }
            let stream = node.mic_open(id).await.context("can't open the microphone stream")?;
            let seconds = *seconds as usize;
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
                        println!("The PC stopped listening.");
                        break;
                    }
                    sent += chunk.len();
                }
                stream.close();
                sent
            })
            .await?;
            node.mic_stop(id).await;
            println!("Sent {} ms of sound.", sent / 96);
        }
        Command::Watch { device, out, seconds, sound, wait } => {
            if !cli.as_phone {
                bail!("phones watch what a PC plays: add --as-phone");
            }
            let recording = std::sync::Arc::new(Recording::default());
            *recording.file.lock().unwrap() =
                Some(std::fs::File::create(out).context("can't create the file")?);
            let _ = RECORDING.set(recording.clone());
            let (offered, mut offers) = tokio::sync::mpsc::unbounded_channel();
            let _ = WATCH_OFFERS.set(offered);
            let mut caps = cli.offers.clone();
            caps.push(nectarlink_core::MEDIA_WATCH.into());
            caps.push(nectarlink_core::MIRROR_VIEW.into());
            node.update_power(node_power(cli), with_base_caps(caps)).await;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            println!("Waiting for the PC to offer something to watch (Play on phone on its media card).");
            let (player, file) = tokio::time::timeout(std::time::Duration::from_secs(*wait), async {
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
                println!(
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
            };
            node.mirror_start(id, options).await.context("the PC didn't stream it")?;
            println!("Watching {player}; recording for {seconds} s after the first frame.");
            loop {
                if let Ok(NodeEvent::Mirroring { on: true, .. }) = events.recv().await {
                    break;
                }
            }
            let started = std::time::Instant::now();
            let mut sound_bytes: Vec<u8> = Vec::new();
            let mut sound_format = None;
            let _ = tokio::time::timeout(std::time::Duration::from_secs(*seconds), async {
                loop {
                    match events.recv().await {
                        Ok(NodeEvent::PcAudioFrame { device, sample_rate, channels, pcm })
                            if device == id =>
                        {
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
            println!(
                "{frames} frames ({keyframes} keyframes) in {secs:.1} s: {:.1} fps, {:.1} Mbit/s{}",
                f64::from(frames) / secs,
                bytes as f64 * 8.0 / secs / 1e6,
                size.map(|(w, h)| format!(", {w}x{h}")).unwrap_or_default()
            );
            match sound_format {
                Some((rate, channels)) => {
                    let ms = sound_bytes.len() as u64 * 1000 / (u64::from(rate) * u64::from(channels) * 2);
                    println!("Sound: {ms} ms at {rate} Hz, {channels} channels.");
                    if let Some(path) = sound {
                        write_wav(path, rate, channels, &sound_bytes).context("can't save the sound")?;
                    }
                }
                None => println!("No sound came."),
            }
        }
        Command::Screen { video, width, height, fps, sound, apps } => {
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
            if *apps {
                SCREEN_APPS.store(true, std::sync::atomic::Ordering::Relaxed);
                offers.push(nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into());
                offers.push(nectarlink_core::MIRROR_APP_PROFILES.into());
                offers.push("notify.mirror".into());
            }
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            if *apps {
                if let Ok(paired) = node.paired_devices()
                    && let Some(first) = paired.first()
                {
                    let _ =
                        tokio::time::timeout(Duration::from_secs(3), wait_until_online(node, first.id)).await;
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
                    icon: Some(sample_icon(2)),
                    image: None,
                    live: None,
                    conversation: None,
                })
                .await;
            }
            println!("Sharing a {width}x{height} screen ({} frames) with PCs that ask.", units.len());
            let streamer = node.clone();
            let (width, height, fps) = (*width, *height, *fps);
            tokio::spawn(async move {
                while let Some((pc, wants_sound, session)) = asked.recv().await {
                    let mirror = match streamer.mirror_open(pc).await {
                        Ok(mirror) => std::sync::Arc::new(mirror),
                        Err(e) => {
                            println!("Couldn't open the stream: {e}");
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
                    std::thread::spawn(move || {
                        stream_screen(&mirror, &units, width, height, fps, session, &pending)
                    });
                    if let (true, Some((rate, channels, samples))) = (wants_sound, sound.clone()) {
                        match streamer.mirror_open_audio(pc).await {
                            Ok(stream) => {
                                std::thread::spawn(move || stream_sound(&stream, rate, channels, &samples));
                            }
                            Err(e) => println!("Couldn't open the sound stream: {e}"),
                        }
                    }
                }
            });
            watch(node, false).await?;
        }
        Command::Webcam { video, width, height, fps, camera, to } => {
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
            println!("Sharing a {width}x{height} webcam ({} frames) with PCs.", units.len());
            if let Some(target) = to {
                let pc = resolve(node, target)?;
                wait_until_online(node, pc).await?;
                let _ = asks.send((pc, camera.clone()));
            }
            let streamer = node.clone();
            let (width, height, fps) = (*width, *height, *fps);
            tokio::spawn(async move {
                while let Some((pc, cam)) = asked.recv().await {
                    let webcam = match streamer.webcam_open(pc).await {
                        Ok(s) => std::sync::Arc::new(s),
                        Err(e) => {
                            println!("Couldn't open the webcam stream: {e}");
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
        }
        Command::Texts => {
            if !cli.as_phone {
                bail!("texts are on phones: add --as-phone");
            }
            sample_texts(3);
            sample_contacts();
            sample_call_log();
            let _ = TEXTS_NODE.set(node.clone());
            let _ = CALL_NODE.set(node.clone());
            CALL_CONTROLS.store(true, std::sync::atomic::Ordering::Relaxed);
            let mut offers = cli.offers.clone();
            offers.extend(
                [
                    "notify.mirror",
                    "notify.reply",
                    nectarlink_core::SMS_READ,
                    nectarlink_core::SMS_SEND,
                    nectarlink_core::CALLS_STATE,
                    nectarlink_core::CALLS_CONTROL,
                    nectarlink_core::CALLS_IN_CALL,
                    nectarlink_core::CALLS_LOG,
                    nectarlink_core::CALLS_DIAL,
                    nectarlink_core::CONTACTS_READ,
                ]
                .map(str::to_owned),
            );
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            for n in sample_chat_notifications() {
                node.notification_posted(n).await;
            }
            println!("Sharing sample conversations, contacts, and calls with paired PCs.");
            watch(node, false).await?;
        }
        Command::IncomingCall { number, caller, basic, answered, app } => {
            if !cli.as_phone {
                bail!("calls are on phones: add --as-phone");
            }
            let _ = CALL_NODE.set(node.clone());
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::CALLS_STATE.to_owned());
            if app.is_none() {
                offers.push(nectarlink_core::CALLS_CONTROL.to_owned());
            }
            CALL_CONTROLS.store(!*basic && app.is_none(), std::sync::atomic::Ordering::Relaxed);
            if !*basic && app.is_none() {
                offers.push(nectarlink_core::CALLS_IN_CALL.to_owned());
            }
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let call = nectarlink_core::CallState {
                id: if app.is_some() { format!("app:{now}") } else { now.to_string() },
                state: if *answered { "active" } else { "ringing" }.into(),
                incoming: true,
                number: app.is_none().then(|| number.clone()),
                name: caller.clone(),
                photo: None,
                missed: false,
                since: answered.then_some(now),
                controls: (*answered && !*basic && app.is_none())
                    .then(|| nectarlink_core::CallControls { can_hold: true, ..Default::default() }),
                app: app.clone(),
                quiet: None,
                silenced: false,
            };
            *CALL.lock().unwrap() = Some(call.clone());
            node.call_changed(call).await.context("can't tell PCs")?;
            println!("Ringing on connected PCs (and on others when they connect).");
            watch(node, false).await?;
        }
        Command::Demo { call, art, photos, messages } => {
            if !cli.as_phone {
                bail!("the demo is a phone: add --as-phone");
            }
            sample_texts(*messages);
            sample_contacts();
            sample_call_log();
            sample_photos(*photos);
            let _ = TEXTS_NODE.set(node.clone());
            let _ = CALL_NODE.set(node.clone());
            let _ = TOGGLES_NODE.set(node.clone());
            CALL_CONTROLS.store(true, std::sync::atomic::Ordering::Relaxed);
            let mut offers = cli.offers.clone();
            offers.extend(
                [
                    "notify.mirror",
                    "notify.reply",
                    "notify.live",
                    "media.control",
                    "clip.write",
                    "clip.share",
                    nectarlink_core::SMS_READ,
                    nectarlink_core::SMS_SEND,
                    nectarlink_core::CALLS_STATE,
                    nectarlink_core::CALLS_CONTROL,
                    nectarlink_core::CALLS_IN_CALL,
                    nectarlink_core::CALLS_LOG,
                    nectarlink_core::CALLS_DIAL,
                    nectarlink_core::CONTACTS_READ,
                    nectarlink_core::PHOTOS_READ,
                    nectarlink_core::CAMERA_CAPTURE,
                    nectarlink_core::TOGGLES_READ,
                    nectarlink_core::TOGGLES_RINGER,
                    nectarlink_core::TOGGLES_VOLUME,
                    nectarlink_core::TOGGLES_FLASHLIGHT,
                    nectarlink_core::TOGGLES_DND,
                    nectarlink_core::TOGGLES_BRIGHTNESS,
                    nectarlink_core::STORAGE_READ,
                    nectarlink_core::STORAGE_WRITE,
                ]
                .map(str::to_owned),
            );
            if node_power(cli) == PowerLevel::Elevated {
                SCREEN_APPS.store(true, std::sync::atomic::Ordering::Relaxed);
                offers.extend(
                    [
                        nectarlink_core::TOGGLES_WIFI,
                        nectarlink_core::TOGGLES_BLUETOOTH,
                        nectarlink_core::TOGGLES_LOCATION,
                        nectarlink_core::MIRROR_CAPTURE,
                        nectarlink_core::MIRROR_INPUT,
                        nectarlink_core::MIRROR_VIRTUAL_DISPLAY,
                    ]
                    .map(str::to_owned),
                );
            }
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let _ = node.toggles_changed(sample_toggles()).await;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let samples = [
                ("Messages", "Sam Rivera", "Are we still on for dinner tonight?", true),
                ("Calendar", "Design review", "Today 15:30 · Room 4", false),
                (
                    "Gmail",
                    "Alex Chen",
                    "Photos from Saturday: here they are, plus the ones from the lake",
                    false,
                ),
            ];
            for (i, (app, title, text, reply)) in samples.into_iter().enumerate() {
                let mut actions = vec![NotificationAction {
                    id: "read".into(),
                    title: "Mark as read".into(),
                    reply: false,
                }];
                if reply {
                    actions.insert(
                        0,
                        NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true },
                    );
                }
                node.notification_posted(Notification {
                    key: format!("demo|{i}"),
                    app: format!("dev.nectarlink.demo.{}", app.to_lowercase()),
                    app_name: app.into(),
                    title: Some(title.into()),
                    text: Some(text.into()),
                    sub: None,
                    when: now - 7 * 60_000 * i as i64,
                    actions,
                    silent: true,
                    ongoing: false,
                    sounded: false,
                    icon: None,
                    image: None,
                    live: None,
                    conversation: None,
                })
                .await;
            }
            for n in sample_chat_notifications() {
                node.notification_posted(n).await;
            }
            if *call {
                let call = nectarlink_core::CallState {
                    id: now.to_string(),
                    state: "active".into(),
                    incoming: true,
                    number: Some("+15550144".into()),
                    name: Some("Sam Rivera".into()),
                    photo: None,
                    missed: false,
                    since: Some(now - 83_000),
                    controls: Some(nectarlink_core::CallControls { can_hold: true, ..Default::default() }),
                    app: None,
                    quiet: None,
                    silenced: false,
                };
                *CALL.lock().unwrap() = Some(call.clone());
                node.call_changed(call).await.context("can't tell PCs")?;
            }
            println!("Showing sample content to paired PCs.");
            play(node, "Golden Hour Drive", "Lumen Coast", "Music", 215, art.as_deref()).await?;
        }
        Command::Sms { device, action } => {
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::SMS_SHOW.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            match action {
                SmsArg::Threads { limit } => {
                    for t in node.sms_threads(id, *limit).await.context("can't list conversations")? {
                        let who: Vec<String> = t
                            .addresses
                            .iter()
                            .zip(t.names.iter().map(Some).chain(std::iter::repeat(None)))
                            .map(|(a, n)| match n.filter(|n| !n.is_empty()) {
                                Some(n) => format!("{n} ({a})"),
                                None => a.clone(),
                            })
                            .collect();
                        println!(
                            "[{}] {}{}: {}{}",
                            t.id,
                            who.join(", "),
                            if t.unread > 0 { format!(" · {} unread", t.unread) } else { String::new() },
                            t.snippet,
                            if t.photo.is_some() { " (photo)" } else { "" }
                        );
                    }
                }
                SmsArg::Show { thread, limit } => {
                    let mut messages =
                        node.sms_messages(id, thread.clone(), None, *limit).await.context("can't read it")?;
                    messages.reverse();
                    for m in messages {
                        println!(
                            "{} {}: {}{}{}",
                            if m.outgoing { "→" } else { "←" },
                            m.address,
                            m.body,
                            m.parts.iter().map(|p| format!(" [{} {}]", p.mime, p.id)).collect::<String>(),
                            m.status.map(|s| format!(" ({s})")).unwrap_or_default()
                        );
                    }
                }
                SmsArg::Send { to, body, images } => {
                    if images.is_empty() {
                        node.sms_send(id, vec![to.clone()], body.clone()).await.context("not sent")?;
                    } else {
                        let mut attachments = Vec::with_capacity(images.len());
                        for path in images {
                            let data = std::fs::read(path)
                                .with_context(|| format!("can't read {}", path.display()))?;
                            let is_png = data.starts_with(b"\x89PNG\r\n\x1a\n")
                                || path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| e.eq_ignore_ascii_case("png"));
                            let mime = if is_png { "image/png" } else { "image/jpeg" }.to_owned();
                            attachments.push(SmsAttachment { mime, data });
                        }
                        node.send_sms_with_attachments(id, vec![to.clone()], body.clone(), attachments)
                            .await
                            .context("not sent")?;
                    }
                    println!("Sent.");
                }
            }
        }
        Command::Call { device, number, limit } => {
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::CALLS_SHOW.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            match number {
                Some(number) => {
                    node.call_dial(id, number.clone(), None).await.context("couldn't start the call")?;
                    println!("Calling {number}…");
                }
                None => {
                    for e in node.call_log(id, None, *limit).await.context("can't read recent calls")? {
                        let arrow = match e.direction.as_str() {
                            "incoming" => "↙",
                            "outgoing" => "↗",
                            "missed" => "✕",
                            "rejected" => "⊘",
                            _ => "•",
                        };
                        let who = match &e.name {
                            Some(n) if !n.is_empty() => format!("{n} ({})", e.number),
                            _ => e.number.clone(),
                        };
                        let dur = if e.duration > 0 {
                            format!(" · {}", clock(u64::from(e.duration) * 1000))
                        } else {
                            String::new()
                        };
                        println!(
                            "{arrow} {} {who}{dur}{}",
                            e.direction,
                            if e.photo.is_some() { " (photo)" } else { "" }
                        );
                    }
                    match node.call_sims(id).await {
                        Ok(sims) if sims.sims.is_empty() => println!("SIMs: none listed"),
                        Ok(sims) => {
                            for sim in &sims.sims {
                                let default =
                                    if sims.default.as_ref() == Some(&sim.id) { " (default)" } else { "" };
                                println!("SIM: {}{default}", sim.label);
                            }
                        }
                        Err(e) => println!("SIMs: {e}"),
                    }
                }
            }
        }
        Command::Contacts { device, query, offset, limit } => {
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::CONTACTS_SHOW.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            for c in node.contacts(id, query.clone(), *offset, *limit).await.context("can't list contacts")? {
                let nums: Vec<String> = c
                    .numbers
                    .iter()
                    .map(|n| match &n.label {
                        Some(l) if !l.is_empty() => format!("{} ({l})", n.number),
                        _ => n.number.clone(),
                    })
                    .collect();
                println!(
                    "{}{} · {}{}",
                    if c.starred { "★ " } else { "  " },
                    c.name,
                    nums.join(", "),
                    if c.photo.is_some() { " (photo)" } else { "" }
                );
            }
        }
        Command::Calls { auto, script } => {
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::CALLS_SHOW.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let command = auto.map(|a| match a {
                CallArg::Answer => nectarlink_core::CallCommand::Answer,
                CallArg::Decline => nectarlink_core::CallCommand::Decline,
                CallArg::Silence => nectarlink_core::CallCommand::Silence,
            });
            let mut events = node.events();
            let answerer = node.clone();
            let mut script = script.clone();
            tokio::spawn(async move {
                while let Ok(event) = events.recv().await {
                    if let (Some(steps), NodeEvent::Call { device, call }) = (script.as_ref(), &event)
                        && call.state == "ringing"
                        && call.incoming
                    {
                        use nectarlink_core::CallCommand as C;
                        for step in steps.split(',').map(str::trim) {
                            let command = match step {
                                "answer" => C::Answer,
                                "decline" | "end" => C::Decline,
                                "silence" => C::Silence,
                                "mute" => C::Mute(true),
                                "unmute" => C::Mute(false),
                                "speaker" => C::Speaker(true),
                                "earpiece" => C::Speaker(false),
                                "hold" => C::Hold(true),
                                "unhold" => C::Hold(false),
                                "up" => C::Volume(true),
                                "down" => C::Volume(false),
                                s if s.starts_with("wait:") => {
                                    let secs = s[5..].parse().unwrap_or(1);
                                    tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
                                    continue;
                                }
                                s if s.len() == 1 => C::Dtmf(s.chars().next().unwrap_or('0')),
                                other => {
                                    println!("Unknown step {other}");
                                    continue;
                                }
                            };
                            match answerer.call_command(*device, call.id.clone(), command).await {
                                Ok(()) => println!("Did it: {command:?}."),
                                Err(e) => println!("Couldn't {command:?}: {e}"),
                            }
                        }
                        script = None;
                    }
                    if let (Some(command), NodeEvent::Call { device, call }) = (command, &event)
                        && call.state == "ringing"
                        && call.incoming
                    {
                        // Long enough to see it ring.
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        match answerer.call_command(*device, call.id.clone(), command).await {
                            Ok(()) => println!("Did it: {command:?}."),
                            Err(e) => println!("Couldn't {command:?}: {e}"),
                        }
                    }
                }
            });
            watch(node, false).await?;
        }
        Command::Power { device, action } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            let action = match action {
                PowerArg::Lock => PowerAction::Lock,
                PowerArg::Sleep => PowerAction::Sleep,
                PowerArg::Hibernate => PowerAction::Hibernate,
                PowerArg::Shutdown => PowerAction::Shutdown,
            };
            node.pc_power(id, action).await.context("the PC didn't do it")?;
            println!("Done.");
        }
        Command::Wake { device } => {
            let id = resolve(node, device)?;
            if node.wake_info(id)?.is_none() {
                let mut events = node.events();
                let _ = tokio::time::timeout(Duration::from_secs(3), async {
                    loop {
                        if let Ok(NodeEvent::WakeInfoChanged { device: d, can_wake: true }) =
                            events.recv().await
                            && d == id
                        {
                            break;
                        }
                    }
                })
                .await;
            }
            let info = node.wake_info(id)?.context(
                "no Wake-on-LAN addresses stored for this PC (connect to it once with `pc_actions` on)",
            )?;
            node.wake(id).await.context("wake failed")?;
            let bcasts = if info.broadcasts.is_empty() {
                "255.255.255.255".to_owned()
            } else {
                format!("{}, 255.255.255.255", info.broadcasts.join(", "))
            };
            println!(
                "Sent Wake-on-LAN magic packets for {} ({} adapter{} -> {}).",
                device,
                info.macs.len(),
                if info.macs.len() == 1 { "" } else { "s" },
                bcasts,
            );
        }
        Command::Open { device, url, at_seconds } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            let resolved =
                nectarlink_core::extract_handoff_link(url).map(|h| h.url).unwrap_or_else(|| url.clone());
            let final_url = match at_seconds {
                Some(secs) => nectarlink_core::with_video_timestamp(&resolved, *secs),
                None => resolved,
            };
            node.open_link(id, final_url).await.context("the link didn't open")?;
            println!("Opened.");
        }
        Command::Media { device, action, player, position } => {
            let id = resolve(node, device)?;
            wait_until_online(node, id).await?;
            let player = match player {
                Some(player) => player.clone(),
                None => first_player(node, id).await?,
            };
            node.media_command(id, player.clone(), (*action).into(), position.map(|s| s * 1000))
                .await
                .context("media command failed")?;
            println!("Done ({player}).");
        }
        Command::Play { title, artist, app, length, art } => {
            let mut offers = cli.offers.clone();
            offers.push("media.control".into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            play(node, title, artist, app, *length, art.as_deref()).await?;
        }
        Command::Photo { path, preview } => {
            if !cli.as_phone {
                bail!("photos come from phones: add --as-phone");
            }
            let thumb =
                preview.as_deref().map(std::fs::read).transpose().context("can't read the preview")?;
            let size = std::fs::metadata(path).context("can't read the picture")?.len();
            let _ = PHOTO.set(path.clone());
            let mut offers = cli.offers.clone();
            offers.push(nectarlink_core::PHOTOS_READ.into());
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            // Only connected PCs hear of it.
            let first = node.paired_devices()?.first().map(|d| d.id).context("pair with a PC first")?;
            wait_until_online(node, first).await?;
            let name = nectarlink_core::safe_file_name(&path.to_string_lossy());
            let taken = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64;
            node.photo_taken(nectarlink_core::Photo {
                id: PHOTO_ID.into(),
                screenshot: name.to_ascii_lowercase().contains("screenshot"),
                name,
                size,
                taken,
                thumb: thumb.unwrap_or_default(),
            })
            .await
            .context("can't announce it")?;
            println!("Announced to connected PCs that show photos.");
            watch(node, false).await?;
        }
        Command::Notify {
            title,
            text,
            app,
            key,
            reply,
            silent,
            ongoing,
            image,
            also,
            progress,
            indeterminate,
            chip,
            segments,
            points,
            chronometer,
            countdown,
            updates,
            remove,
        } => {
            let image = image.as_deref().map(std::fs::read).transpose().context("can't read the picture")?;
            if !cli.as_phone {
                bail!("notifications come from phones: add --as-phone");
            }
            let live = build_cli_live(
                progress.as_deref(),
                *indeterminate,
                chip.as_deref(),
                segments.as_deref(),
                points.as_deref(),
                *chronometer,
                *countdown,
                updates,
            )?;
            let update_steps: Vec<(u64, u32)> =
                updates.iter().map(|s| parse_update_step(s)).collect::<Result<_>>()?;
            let mut offers = cli.offers.clone();
            offers.extend(["notify.mirror".to_owned(), "notify.reply".to_owned(), "notify.live".to_owned()]);
            node.update_power(node_power(cli), with_base_caps(offers)).await;
            let now_ms =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let when = match countdown {
                Some(secs) => now_ms + (*secs as i64) * 1000,
                None => now_ms,
            };
            let note_key = key.clone().unwrap_or_else(|| {
                if live.is_some() || *remove { "cli|live".to_owned() } else { format!("cli|{now_ms}") }
            });
            if let Some(first) = node.paired_devices()?.first() {
                let _ = tokio::time::timeout(Duration::from_secs(3), wait_until_online(node, first.id)).await;
            }
            if *remove && title.is_none() && text.is_none() && update_steps.is_empty() {
                node.notification_removed(note_key.clone()).await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                println!("Removed notification {note_key}.");
                return Ok(());
            }
            let mut actions =
                vec![NotificationAction { id: "read".into(), title: "Mark as read".into(), reply: false }];
            if *reply {
                actions
                    .insert(0, NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true });
            }
            let base_note = Notification {
                key: note_key.clone(),
                app: "dev.nectarlink.cli".into(),
                app_name: app.clone(),
                title: title.clone(),
                text: text.clone(),
                sub: None,
                when,
                actions,
                silent: *silent,
                ongoing: *ongoing,
                sounded: false,
                icon: None,
                image,
                live: live.clone(),
                conversation: None,
            };
            node.notification_posted(base_note.clone()).await;
            for (i, extra) in also.iter().enumerate() {
                let mut parts = extra.splitn(3, '|');
                let (Some(app), Some(title), Some(text)) = (parts.next(), parts.next(), parts.next()) else {
                    bail!("--also takes \"App|Title|Text\"");
                };
                node.notification_posted(Notification {
                    key: format!("cli|{now_ms}|{i}"),
                    app: format!("dev.nectarlink.cli.{i}"),
                    app_name: app.into(),
                    title: Some(title.into()),
                    text: Some(text.into()),
                    sub: None,
                    when: now_ms - 60_000 * (i as i64 + 1),
                    actions: Vec::new(),
                    silent: true,
                    ongoing: false,
                    sounded: false,
                    icon: None,
                    image: None,
                    live: None,
                    conversation: None,
                })
                .await;
            }
            if !update_steps.is_empty() || *remove {
                let updater = node.clone();
                let remove_after = *remove;
                let base_live = live.unwrap_or_else(|| NotificationLive {
                    v: notify_limits::LIVE_VERSION,
                    progress: Some(0),
                    max: Some(100),
                    indeterminate: false,
                    chip: None,
                    segments: Vec::new(),
                    points: Vec::new(),
                    chronometer: false,
                    countdown: false,
                });
                tokio::spawn(async move {
                    let mut prev_ms = 0u64;
                    for (delay_ms, prog) in update_steps {
                        // Each delay counts from the start, so one no later than the last is due now.
                        let wait_ms = delay_ms.saturating_sub(prev_ms);
                        prev_ms = delay_ms;
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                        let mut next_note = base_note.clone();
                        let mut next_live = base_live.clone();
                        next_live.progress = Some(prog);
                        if next_live.max.is_none() {
                            next_live.max = Some(100);
                        }
                        next_live.indeterminate = false;
                        next_note.live = next_live.sanitized();
                        updater.notification_posted(next_note).await;
                    }
                    if remove_after {
                        if prev_ms > 0 {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                        updater.notification_removed(note_key).await;
                    }
                });
            }
            println!("Notification sent to connected PCs (and to others when they connect).");
            watch(node, false).await?;
        }
        Command::NotifyWhen { .. }
        | Command::Mcp { .. }
        | Command::Do { .. }
        | Command::Actions { .. }
        | Command::Daemon { .. }
        | Command::Status
        | Command::Stop => unreachable!("handled in main"),
    }
    Ok(())
}
