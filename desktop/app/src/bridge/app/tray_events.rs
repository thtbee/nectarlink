// SPDX-License-Identifier: GPL-3.0-or-later
//! What the tray icons do: their clicks, menus and hover, and the tooltip's
//! summary.

use super::*;

/// The media tray icon was turned on or off, set to stay when nothing plays
/// (#911), or its hover setting changed (#1241). Any thread.
pub fn media_tray_settings_changed() {
    #[cfg(any(windows, target_os = "linux"))]
    {
        if let Some(qt) = controller() {
            let _ = qt.queue(|object| object.refresh_media_tray());
        }
    }
}

/// A click, menu pick or hover on the media tray icon (#911). Clicks and
/// menu picks act on the player the tray acts on now, which the icon shows;
/// resting the pointer on it opens Now playing beside it (#1067) while its
/// hover setting is on (#1241). A click set to something else (#1100) does
/// what it does on the main icon, or opens the player's app.
#[cfg(any(windows, target_os = "linux"))]
pub(super) fn on_media_tray_event(qt: &CxxQtThread<qobject::AppController>, event: crate::media_tray::Event) {
    use crate::{
        media_tray::{Event, NowPlaying, click_action, menu_action},
        settings::TrayClickAction,
    };
    let item = match event {
        Event::OpenNowPlaying => {
            with_overlays(|mut object| {
                #[cfg(windows)]
                {
                    object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                }
                object.as_mut().open_media_flyout(false);
            });
            return;
        }
        Event::HoverOpen => {
            with_overlays(|mut object| {
                // Beside the media icon, unless it's already open by the
                // main one: it stays where it is rather than jump.
                #[cfg(windows)]
                {
                    if !*object.media_flyout_open() {
                        object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                    }
                }
                object.as_mut().open_media_flyout(true);
            });
            return;
        }
        Event::HoverClose => {
            with_overlays(|object| {
                if *object.media_flyout_open() && *object.media_flyout_hover() {
                    object.media_flyout_hover_left();
                }
            });
            return;
        }
        Event::Click(action) => {
            // Playing or pausing from the icon while Now playing is open on
            // hover keeps it open to show the change: leaving the icon no
            // longer closes it, a click elsewhere does.
            with_overlays(|mut object| {
                if *object.media_flyout_open() && *object.media_flyout_hover() {
                    object.as_mut().set_media_flyout_hover(false);
                }
            });
            match action {
                TrayClickAction::PlayPause | TrayClickAction::Previous | TrayClickAction::Next => {
                    Event::Click(action)
                }
                TrayClickAction::PlayerApp => {
                    open_player_app(true);
                    return;
                }
                // Now playing opens beside this icon.
                TrayClickAction::Flyout => {
                    with_overlays(|mut object| {
                        #[cfg(windows)]
                        {
                            if !*object.media_flyout_open() {
                                object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                            }
                        }
                        object.as_mut().toggle_media_flyout();
                    });
                    return;
                }
                other => {
                    run_tray_click(qt, other);
                    return;
                }
            }
        }
        other => other,
    };
    let Some(player) = crate::media::current_player() else { return };
    // This PC's player plays or pauses by what its session says now, not
    // what it last said (#1157).
    let play_pause = matches!(
        item,
        Event::Click(TrayClickAction::PlayPause) | Event::Menu(crate::media_tray::MenuCommand::PlayPause)
    );
    if play_pause && player.device == crate::media::LOCAL_DEVICE {
        crate::media::toggle_play_pause(player);
        return;
    }
    let now = NowPlaying::from_view(&player, None);
    let action = match item {
        Event::Click(click) => click_action(Some(&now), click),
        Event::Menu(command) => menu_action(Some(&now), command),
        Event::OpenNowPlaying | Event::HoverOpen | Event::HoverClose => None,
    };
    if let Some(action) = action {
        crate::media::command(now.device, now.player_id, action, None);
    }
}

/// Formats the tray tooltip summary for a single connected phone: battery level,
/// charging status, and optional Wi-Fi / cellular signal bars.
pub(crate) fn format_tray_device_summary(name: &str, b: &nectarlink_core::Battery) -> String {
    let mut parts = vec![if b.charging {
        tr!("App", "%1 · %2%, charging", name, b.level)
    } else {
        format!("{name} · {}%", b.level)
    }];
    if let Some(w) = b.wifi_bars {
        parts.push(tr!("App", "Wi-Fi %1/4", w));
    }
    if let Some(c) = b.cell_bars {
        parts.push(match b.cell_type.as_deref().filter(|s| !s.is_empty()) {
            Some(kind) => format!("{kind} {c}/4"),
            None => tr!("App", "Mobile signal %1/4", c),
        });
    }
    parts.join(" · ")
}

pub(super) fn on_tray_event(qt: &CxxQtThread<qobject::AppController>, event: tray::TrayEvent) {
    match event {
        tray::TrayEvent::Open => {
            let _ = qt.queue(|object| object.activate_requested());
        }
        #[cfg(not(target_os = "macos"))]
        tray::TrayEvent::Click(action) => run_tray_click(qt, action),
        #[cfg(target_os = "macos")]
        tray::TrayEvent::LeftClick => run_tray_click(qt, crate::settings::tray_left_click()),
        #[cfg(target_os = "macos")]
        tray::TrayEvent::MiddleClick => run_tray_click(qt, crate::settings::tray_middle_click()),
        tray::TrayEvent::HoverOpen => {
            if crate::settings::tray_hover() == crate::settings::TrayHoverAction::Flyout {
                with_overlays(|object| object.open_media_flyout(true));
            }
        }
        tray::TrayEvent::HoverClose => {
            with_overlays(|object| {
                if *object.media_flyout_open() && *object.media_flyout_hover() {
                    object.media_flyout_hover_left();
                }
            });
        }
        tray::TrayEvent::Wheel(steps) => {
            if crate::settings::tray_wheel() == crate::settings::TrayWheelAction::Volume {
                crate::media::adjust_volume_current(steps);
            }
        }
        tray::TrayEvent::NowPlaying => with_overlays(|object| object.open_media_flyout(false)),
        tray::TrayEvent::FlyoutDismiss => {
            with_overlays(|object| {
                if *object.media_flyout_open() {
                    object.close_media_flyout(true);
                }
            });
        }
        tray::TrayEvent::CommandPalette => open_command_palette(qt),
        tray::TrayEvent::Shelf => with_overlays(|object| object.toggle_shelf()),
        tray::TrayEvent::ShelfDismiss => {
            with_overlays(|object| {
                if *object.shelf_open() {
                    object.shelf_pressed_away();
                }
            });
        }
        #[cfg(windows)]
        tray::TrayEvent::TypeOtp => crate::otp::type_latest(),
        tray::TrayEvent::TakePhoto => crate::continuity_camera::start("photo"),
        tray::TrayEvent::ScanDocument => crate::continuity_camera::start("scan"),
        tray::TrayEvent::OpenLinkOnPhone => crate::links::open_copied_link_on_phone(),
        tray::TrayEvent::ToggleNotificationsPause => toggle_notifications_pause(),
        tray::TrayEvent::ShowIsland => {
            let _ = qt.queue(|object| object.island_show_requested());
        }
        #[cfg(any(windows, target_os = "linux"))]
        tray::TrayEvent::StopSharing => crate::pc_mirror::stop_all(),
        tray::TrayEvent::Quit => {
            let _ = qt.queue(|object| object.quit_asked());
        }
        tray::TrayEvent::FindPhone => {
            let _ = qt.queue(|mut object| {
                let current = (*object.current_device()).max(0) as usize;
                let phone = core_host::host().hub.read(|s| {
                    let selected = s.devices.get(current).map(|d| d.id);
                    let only = || {
                        let mut phones = s.devices.iter().filter(|d| !d.is_pc());
                        phones.next().filter(|_| phones.next().is_none())
                    };
                    s.the_phone(selected.as_ref()).or_else(only).map(|d| d.id)
                });
                match phone {
                    Some(phone) => ring_device(phone, true),
                    // Which one isn't clear: Home has a Ring button for each.
                    None => {
                        object.as_mut().set_current_page(QString::from("home"));
                        object.activate_requested();
                    }
                }
            });
        }
        tray::TrayEvent::Resumed => {
            tracing::info!("resumed from sleep; reconnecting");
            crate::pc_battery::wake();
            crate::platform::ble_beacon::wake();
            if let Some(node) = core_host::node() {
                core_host::spawn(async move { node.network_changed().await });
            }
        }
        tray::TrayEvent::AppearanceChanged => super::appearance::appearance_changed(),
        #[cfg(target_os = "macos")]
        tray::TrayEvent::IslandPanel => {
            let _ = qt.queue(|object| object.island_panel_toggled());
        }
        #[cfg(target_os = "macos")]
        tray::TrayEvent::PanelDismiss => {
            let _ = qt.queue(|object| object.island_panel_dismissed());
        }
    }
}

/// Does what a click on the tray icon is set to do (#914). The menu is the
/// tray's own to show, so it never gets here from Windows; elsewhere it does
/// nothing.
pub(super) fn run_tray_click(
    qt: &CxxQtThread<qobject::AppController>,
    action: crate::settings::TrayClickAction,
) {
    use crate::settings::TrayClickAction;
    match action {
        TrayClickAction::Open => {
            let _ = qt.queue(|object| object.activate_requested());
        }
        TrayClickAction::ToggleWindow => {
            let _ = qt.queue(|object| object.toggle_main_requested());
        }
        TrayClickAction::CommandPalette => open_command_palette(qt),
        TrayClickAction::PageMessages
        | TrayClickAction::PageCalls
        | TrayClickAction::PageNotifications
        | TrayClickAction::PagePhotos
        | TrayClickAction::PageApps
        | TrayClickAction::PageDeck => {
            let page = action.page().unwrap_or("home");
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_current_page(QString::from(page));
                object.activate_requested();
            });
        }
        TrayClickAction::Flyout => with_overlays(|object| object.toggle_media_flyout()),
        TrayClickAction::Shelf => with_overlays(|object| object.toggle_shelf()),
        TrayClickAction::SendFiles => dispatch_jump_task(qt, "send-files".to_owned()),
        TrayClickAction::Mirror => {
            let _ = qt.queue(|mut object| match screen_phone(object.current_device) {
                Some(device) => crate::mirror::start(device),
                // Home says why: no phone connected, or what its screen needs.
                None => {
                    let online = core_host::host()
                        .hub
                        .read(|s| s.devices.iter().any(|d| matches!(d.link, LinkState::Online { .. })));
                    object.as_mut().set_current_page(QString::from("home"));
                    object.as_mut().activate_requested();
                    if !online {
                        object.toast(QString::from(&tr!("App", "No paired phone is connected.")));
                    }
                }
            });
        }
        TrayClickAction::PlayPause => crate::media::toggle_play_pause_current(),
        TrayClickAction::Previous | TrayClickAction::Next => {
            let Some(player) = crate::media::current_player() else { return };
            let now = crate::media_tray::NowPlaying::from_view(&player, None);
            if let Some(media) = crate::media_tray::click_action(Some(&now), action) {
                crate::media::command(now.device, now.player_id, media, None);
            }
        }
        TrayClickAction::PlayerApp => open_player_app(false),
        TrayClickAction::Menu | TrayClickAction::None => {}
    }
}

/// Open the player's app, from a tray icon (#1100): a player on this PC
/// opens or comes to the front; a phone's, or one this PC can't open, shows
/// Now playing, beside the media icon when the click came from there.
pub(super) fn open_player_app(from_media_tray: bool) {
    use crate::media_tray::{NowPlaying, PlayerApp, player_app};
    let now = crate::media::current_player().map(|player| NowPlaying::from_view(&player, None));
    match player_app(now.as_ref(), crate::media::can_open_app()) {
        PlayerApp::Pc { player_id, title } => {
            let _ = std::thread::Builder::new().name("open-player-app".into()).spawn(move || {
                if !crate::platform::media_sessions::open_app(&player_id, &title) {
                    show_now_playing(from_media_tray);
                }
            });
        }
        PlayerApp::NowPlaying => show_now_playing(from_media_tray),
    }
}

/// Opens Now playing, beside the media icon when `from_media_tray` (Windows).
pub(super) fn show_now_playing(from_media_tray: bool) {
    with_overlays(move |mut object| {
        #[cfg(windows)]
        {
            if from_media_tray && !*object.media_flyout_open() {
                object.as_mut().rust_mut().media_flyout_from_media_tray = true;
            }
        }
        #[cfg(not(windows))]
        let _ = from_media_tray;
        object.as_mut().open_media_flyout(false);
    });
}

/// Opens the main window with the Command palette, from the tray's menu or a click on it.
pub(super) fn open_command_palette(qt: &CxxQtThread<qobject::AppController>) {
    crate::command_palette::open();
    let _ = qt.queue(move |mut object| {
        object.as_mut().set_command_palette_open(true);
        object.activate_requested();
    });
}

/// The phone whose screen a tray click shows: the one picked on Home if it's
/// connected and can show it, else the first connected one that can.
pub(super) fn screen_phone(current_device_idx: i32) -> Option<DeviceId> {
    core_host::host().hub.read(|s| {
        let can_show = |d: &&crate::state::DeviceView| {
            matches!(d.link, LinkState::Online { .. })
                && !matches!(
                    s.matrices.get(&d.id).and_then(|m| m.state("mirroring.view")),
                    Some(FeatureState::Locked { .. } | FeatureState::Unsupported { .. })
                )
        };
        let idx = current_device_idx.max(0) as usize;
        s.devices.get(idx).filter(&can_show).or_else(|| s.devices.iter().find(&can_show)).map(|d| d.id)
    })
}

/// With one phone connected, the tray shows its battery and signal strength.
pub(super) fn tray_battery(
    s: &crate::state::AppState,
    connected: &[&crate::state::DeviceView],
) -> Option<String> {
    match connected {
        [one] => one.battery.as_ref().map(|b| {
            let name = s.name_of(&one.id).unwrap_or_else(|| one.info.name.clone());
            format_tray_device_summary(&name, b)
        }),
        _ => None,
    }
}

/// Queued items still to go, counted the same way as the queue panel and
/// the sync badge: an item already sending with its own row in Transfers is
/// not counted.
pub(super) fn waiting_in_queue(s: &crate::state::AppState) -> usize {
    s.send_queue.iter().filter(|i| crate::transfers::counts_as_waiting(s, i)).count()
}
