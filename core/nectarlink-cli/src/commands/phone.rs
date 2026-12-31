// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone's quick settings, a PC's Deck, and the demo phone.

use crate::*;

/// `nectarlink toggles`: shows a paired phone's quick settings.
pub(crate) async fn quick_settings(node: &Node, device: &str) -> Result<()> {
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
    Ok(())
}

/// `nectarlink toggles`: changes one of a paired phone's quick settings.
pub(crate) async fn set_quick_setting(node: &Node, device: &str, toggle_id: &str, value: &str) -> Result<()> {
    let parsed = parse_phone_toggle_value(toggle_id, value)?;
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.set_phone_toggle(id, toggle_id.to_owned(), parsed)
        .await
        .with_context(|| format!("couldn't set {toggle_id}"))?;
    say!("{toggle_id} set to {value}.");
    Ok(())
}

/// `nectarlink deck`: shows a paired PC's deck and its live states.
pub(crate) async fn deck(node: &Node, device: &str) -> Result<()> {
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
    Ok(())
}

/// `nectarlink deck`: presses a tile on a paired PC's deck.
pub(crate) async fn deck_press(node: &Node, device: &str, tile: &str) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.deck_press(id, tile.to_owned())
        .await
        .with_context(|| format!("the PC refused deck tile {tile:?}"))?;
    say!("Pressed {tile}.");
    Ok(())
}

/// `nectarlink deck`: sets a paired PC's volume.
pub(crate) async fn deck_volume(node: &Node, device: &str, level: u8) -> Result<()> {
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.set_pc_audio(id, Some(level), None)
        .await
        .with_context(|| format!("couldn't set PC volume to {level}%"))?;
    say!("PC volume set to {level}%.");
    Ok(())
}

/// `nectarlink deck`: mutes or unmutes a paired PC's speakers.
pub(crate) async fn deck_mute(node: &Node, device: &str, state: &OnOff) -> Result<()> {
    let muted = matches!(state, OnOff::On);
    let id = resolve(node, device)?;
    wait_until_online(node, id).await?;
    node.set_pc_audio(id, None, Some(muted)).await.context("couldn't set PC mute")?;
    say!("PC speakers {}.", if muted { "muted" } else { "unmuted" });
    Ok(())
}

/// `nectarlink demo`: acts as a phone with sample content of every kind.
pub(crate) async fn demo(
    cli: &Cli,
    node: &Node,
    call: bool,
    art: &Option<PathBuf>,
    photos: usize,
    messages: usize,
) -> Result<()> {
    if !cli.as_phone {
        bail!("the demo is a phone: add --as-phone");
    }
    sample_texts(messages);
    sample_contacts();
    sample_call_log();
    sample_photos(photos);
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
            nectarlink_core::SMS_HISTORY,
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
            nectarlink_core::TOGGLES_VOLUMES,
            nectarlink_core::TOGGLES_FLASHLIGHT,
            nectarlink_core::TOGGLES_DND,
            nectarlink_core::TOGGLES_BRIGHTNESS,
            nectarlink_core::TOGGLES_AUTO_BRIGHTNESS,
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
        ("Gmail", "Alex Chen", "Photos from Saturday: here they are, plus the ones from the lake", false),
    ];
    for (i, (app, title, text, reply)) in samples.into_iter().enumerate() {
        let mut actions =
            vec![NotificationAction { id: "read".into(), title: "Mark as read".into(), reply: false }];
        if reply {
            actions.insert(0, NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true });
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
            lock_screen: Default::default(),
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
    if call {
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
    say!("Showing sample content to paired PCs.");
    play(node, "Golden Hour Drive", "Lumen Coast", "Music", 215, art.as_deref()).await?;
    Ok(())
}
