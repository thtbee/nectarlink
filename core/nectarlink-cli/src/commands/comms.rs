// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Clipboard, notifications, texts, calls and contacts.

use crate::*;

/// `nectarlink clip`: puts text or an image on a paired device's clipboard.
pub(crate) async fn clip(
    node: &Node,
    device: &str,
    text: &Option<String>,
    image: &Option<PathBuf>,
) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    match (text, image) {
        (_, Some(path)) => {
            let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase) {
                Some(e) if e == "png" => "image/png",
                Some(e) if e == "jpg" || e == "jpeg" => "image/jpeg",
                _ => anyhow::bail!("only PNG and JPEG images can go on the clipboard"),
            };
            let bytes = std::fs::read(path).with_context(|| format!("can't read {}", path.display()))?;
            node.send_clipboard_image(id, mime.into(), bytes).await.context("clipboard failed")?;
        }
        (Some(text), None) => node.send_clipboard(id, text.clone()).await.context("clipboard failed")?,
        (None, None) => unreachable!("clap requires text or --image"),
    }
    say!("Sent.");
    Ok(())
}

/// `nectarlink dismiss`: dismisses a phone's notification.
pub(crate) async fn dismiss(node: &Node, device: &str, key: &str) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.dismiss_notification(id, key.to_owned()).await.context("dismiss failed")?;
    say!("Dismissed.");
    Ok(())
}

/// `nectarlink act`: runs a notification's action, or replies to it.
pub(crate) async fn act(
    node: &Node,
    device: &str,
    key: &str,
    action: &str,
    reply: &Option<String>,
) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.run_notification_action(id, key.to_owned(), action.to_owned(), reply.clone())
        .await
        .context("action failed")?;
    say!("Done.");
    Ok(())
}

/// `nectarlink texts`: acts as a phone with a few sample conversations.
pub(crate) async fn texts(cli: &Cli, node: &Node) -> Result<()> {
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
            nectarlink_core::SMS_HISTORY,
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
    say!("Sharing sample conversations, contacts, and calls with paired PCs.");
    watch(node, false).await?;
    Ok(())
}

/// `nectarlink incoming-call`: acts as a phone with an incoming call.
pub(crate) async fn incoming_call(
    cli: &Cli,
    node: &Node,
    number: &str,
    caller: &Option<String>,
    basic: bool,
    answered: bool,
    app: &Option<String>,
) -> Result<()> {
    if !cli.as_phone {
        bail!("calls are on phones: add --as-phone");
    }
    let _ = CALL_NODE.set(node.clone());
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::CALLS_STATE.to_owned());
    if app.is_none() {
        offers.push(nectarlink_core::CALLS_CONTROL.to_owned());
    }
    CALL_CONTROLS.store(!basic && app.is_none(), std::sync::atomic::Ordering::Relaxed);
    if !basic && app.is_none() {
        offers.push(nectarlink_core::CALLS_IN_CALL.to_owned());
    }
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
    let call = nectarlink_core::CallState {
        id: if app.is_some() { format!("app:{now}") } else { now.to_string() },
        state: if answered { "active" } else { "ringing" }.into(),
        incoming: true,
        number: app.is_none().then(|| number.to_owned()),
        name: caller.clone(),
        photo: None,
        missed: false,
        since: answered.then_some(now),
        controls: (answered && !basic && app.is_none())
            .then(|| nectarlink_core::CallControls { can_hold: true, ..Default::default() }),
        app: app.clone(),
        quiet: None,
        silenced: false,
    };
    *CALL.lock().unwrap() = Some(call.clone());
    node.call_changed(call).await.context("can't tell PCs")?;
    say!("Ringing on connected PCs (and on others when they connect).");
    watch(node, false).await?;
    Ok(())
}

/// `nectarlink sms`: lists, shows or sends a paired phone's texts.
pub(crate) async fn sms(cli: &Cli, node: &Node, device: &str, action: &SmsArg) -> Result<()> {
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
                say!(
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
                say!(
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
                    let data =
                        std::fs::read(path).with_context(|| format!("can't read {}", path.display()))?;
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
            say!("Sent.");
        }
    }
    Ok(())
}

/// `nectarlink call`: lists a paired phone's recent calls, or calls a number.
pub(crate) async fn call(
    cli: &Cli,
    node: &Node,
    device: &str,
    number: &Option<String>,
    limit: u32,
) -> Result<()> {
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::CALLS_SHOW.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    match number {
        Some(number) => {
            node.call_dial(id, number.clone(), None).await.context("couldn't start the call")?;
            say!("Calling {number}…");
        }
        None => {
            for e in node.call_log(id, None, limit).await.context("can't read recent calls")? {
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
                say!("{arrow} {} {who}{dur}{}", e.direction, if e.photo.is_some() { " (photo)" } else { "" });
            }
            match node.call_sims(id).await {
                Ok(sims) if sims.sims.is_empty() => say!("SIMs: none listed"),
                Ok(sims) => {
                    for sim in &sims.sims {
                        let default = if sims.default.as_ref() == Some(&sim.id) { " (default)" } else { "" };
                        say!("SIM: {}{default}", sim.label);
                    }
                }
                Err(e) => say!("SIMs: {e}"),
            }
        }
    }
    Ok(())
}

/// `nectarlink contacts`: lists or searches a paired phone's contacts.
pub(crate) async fn contacts(
    cli: &Cli,
    node: &Node,
    device: &str,
    query: &Option<String>,
    offset: u32,
    limit: u32,
) -> Result<()> {
    let mut offers = cli.offers.clone();
    offers.push(nectarlink_core::CONTACTS_SHOW.into());
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    for c in node.contacts(id, query.clone(), offset, limit).await.context("can't list contacts")? {
        let nums: Vec<String> = c
            .numbers
            .iter()
            .map(|n| match &n.label {
                Some(l) if !l.is_empty() => format!("{} ({l})", n.number),
                _ => n.number.clone(),
            })
            .collect();
        say!(
            "{}{} · {}{}",
            if c.starred { "★ " } else { "  " },
            c.name,
            nums.join(", "),
            if c.photo.is_some() { " (photo)" } else { "" }
        );
    }
    Ok(())
}

/// `nectarlink calls`: shows paired phones' calls as this PC would, or answers them.
pub(crate) async fn calls(
    cli: &Cli,
    node: &Node,
    auto: &Option<CallArg>,
    script: &Option<String>,
) -> Result<()> {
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
                            say!("Unknown step {other}");
                            continue;
                        }
                    };
                    match answerer.call_command(*device, call.id.clone(), command).await {
                        Ok(()) => say!("Did it: {command:?}."),
                        Err(e) => say!("Couldn't {command:?}: {e}"),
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
                    Ok(()) => say!("Did it: {command:?}."),
                    Err(e) => say!("Couldn't {command:?}: {e}"),
                }
            }
        }
    });
    watch(node, false).await?;
    Ok(())
}

/// The arguments of `nectarlink notify`.
pub(crate) struct NotifyArgs<'a> {
    pub(crate) title: &'a Option<String>,
    pub(crate) text: &'a Option<String>,
    pub(crate) app: &'a str,
    pub(crate) key: &'a Option<String>,
    pub(crate) reply: bool,
    pub(crate) silent: bool,
    pub(crate) ongoing: bool,
    pub(crate) image: &'a Option<PathBuf>,
    pub(crate) also: &'a [String],
    pub(crate) progress: &'a Option<String>,
    pub(crate) indeterminate: bool,
    pub(crate) chip: &'a Option<String>,
    pub(crate) segments: &'a Option<String>,
    pub(crate) points: &'a Option<String>,
    pub(crate) chronometer: bool,
    pub(crate) countdown: &'a Option<u64>,
    pub(crate) updates: &'a [String],
    pub(crate) remove: bool,
}

/// `nectarlink notify`: shows a notification on paired PCs, as a phone.
pub(crate) async fn notify(cli: &Cli, node: &Node, args: NotifyArgs<'_>) -> Result<()> {
    let NotifyArgs {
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
    } = args;
    let image = image.as_deref().map(std::fs::read).transpose().context("can't read the picture")?;
    if !cli.as_phone {
        bail!("notifications come from phones: add --as-phone");
    }
    let live = build_cli_live(
        progress.as_deref(),
        indeterminate,
        chip.as_deref(),
        segments.as_deref(),
        points.as_deref(),
        chronometer,
        *countdown,
        updates,
    )?;
    let update_steps: Vec<(u64, u32)> =
        updates.iter().map(|s| parse_update_step(s)).collect::<Result<_>>()?;
    let mut offers = cli.offers.clone();
    offers.extend(["notify.mirror".to_owned(), "notify.reply".to_owned(), "notify.live".to_owned()]);
    node.update_power(node_power(cli), with_base_caps(offers)).await;
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
    let when = match countdown {
        Some(secs) => now_ms + (*secs as i64) * 1000,
        None => now_ms,
    };
    let note_key = key.clone().unwrap_or_else(|| {
        if live.is_some() || remove { "cli|live".to_owned() } else { format!("cli|{now_ms}") }
    });
    if let Some(first) = node.paired_devices()?.first() {
        let _ = tokio::time::timeout(Duration::from_secs(3), wait_until_online(node, first.id)).await;
    }
    if remove && title.is_none() && text.is_none() && update_steps.is_empty() {
        node.notification_removed(note_key.clone()).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        say!("Removed notification {note_key}.");
        return Ok(());
    }
    let mut actions =
        vec![NotificationAction { id: "read".into(), title: "Mark as read".into(), reply: false }];
    if reply {
        actions.insert(0, NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true });
    }
    let base_note = Notification {
        key: note_key.clone(),
        app: "dev.nectarlink.cli".into(),
        app_name: app.to_owned(),
        title: title.clone(),
        text: text.clone(),
        sub: None,
        when,
        actions,
        silent,
        ongoing,
        sounded: false,
        lock_screen: Default::default(),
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
            lock_screen: Default::default(),
            icon: None,
            image: None,
            live: None,
            conversation: None,
        })
        .await;
    }
    if !update_steps.is_empty() || remove {
        let updater = node.clone();
        let remove_after = remove;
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
    say!("Notification sent to connected PCs (and to others when they connect).");
    watch(node, false).await?;
    Ok(())
}
