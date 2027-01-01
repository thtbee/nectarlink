// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- The phone ----

/// Handles `mirror.*` on a session. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    // Between two phones nothing below counts, its switches least of all.
    if shared.both_phones(&peer) {
        return crate::phone_screen::handle(shared, session, env).await;
    }
    let platform = shared.platform.clone();
    match env.t.as_str() {
        // A phone asks this PC to play its sound (#398): the PC asks back
        // with mirror.start, so the phone's own consent still applies.
        types::MIRROR_LISTEN_ASK if is_local_desktop(shared) => {
            let reply = if shared.we_offer(mirror::LISTEN_ASK) && shared.toggle_on(&peer, TOGGLE) {
                tokio::task::spawn_blocking(move || platform.phone_sound_asked(&peer));
                Envelope::empty(types::OK)
            } else {
                Envelope::error(ErrorCode::Denied, "this PC doesn't play this phone's sound")
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        // A phone asks this PC to show its screen: the same, so its own user still
        // chooses what to share.
        types::MIRROR_VIEW_ASK if is_local_desktop(shared) => {
            let reply = if shared.we_offer(mirror::VIEW_ASK) && shared.toggle_on(&peer, TOGGLE) {
                tokio::task::spawn_blocking(move || platform.phone_offers_screen(&peer));
                Envelope::empty(types::OK)
            } else {
                Envelope::error(ErrorCode::Denied, "this PC doesn't show this phone's screen")
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_WINDOWS => {
            // A phone picks a window from it; another PC sees whole screens.
            let reply =
                if !is_local_desktop(shared) || shared.is_desktop(&peer) || !shared.we_offer(mirror::WINDOWS)
                {
                    Envelope::error(ErrorCode::Unsupported, "this device doesn't list windows")
                } else if !pc_mirror_allowed(shared, &peer) {
                    Envelope::error(ErrorCode::Denied, "this PC doesn't share its screen with this device")
                } else {
                    let request: MirrorWindows = env.body()?;
                    let mut windows =
                        tokio::task::spawn_blocking(move || platform.mirror_windows(request.want_previews))
                            .await
                            .unwrap_or_default();
                    windows.truncate(mirror::MAX_WINDOWS);
                    let body = MirrorWindows { windows, ..Default::default() };
                    if body.is_valid() {
                        Envelope::new(types::MIRROR_WINDOWS, &body)?
                    } else {
                        Envelope::error(ErrorCode::Internal, "invalid window list")
                    }
                };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_DISPLAYS => {
            // Only to a phone this PC shares its screen with.
            let reply = if !is_local_desktop(shared) || !shared.we_offer(mirror::DISPLAYS) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't list its screens")
            } else if !pc_mirror_allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "this PC doesn't share its screen with this device")
            } else {
                let request: MirrorDisplays = env.body()?;
                // Another PC sees this one's screens in its window only, where this PC says so.
                let previews = request.want_previews && !shared.is_desktop(&peer);
                let mut displays =
                    tokio::task::spawn_blocking(move || platform.mirror_displays(&peer, previews))
                        .await
                        .unwrap_or_default();
                displays.truncate(mirror::MAX_DISPLAYS);
                let body = MirrorDisplays { displays, ..Default::default() };
                if body.is_valid() {
                    Envelope::new(types::MIRROR_DISPLAYS, &body)?
                } else {
                    Envelope::error(ErrorCode::Internal, "invalid display list")
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_START => {
            let mut options: MirrorStart = env.body()?;
            options.run = options.run.filter(|_| shared.numbers_runs(&peer));
            // Which one it is, by the other side's number. It allows nothing.
            let run = options.run;
            let seen = Seen::of(&options);
            if run.is_some_and(|run| shared.mirror_runs().is_past(&peer, options.session, run, seen)) {
                // Its stop was quicker, or the next one: there's nothing to start any more.
                session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
                return Ok(true);
            }
            let desktop = is_local_desktop(shared);
            // Another PC views this PC's screen, not a phone.
            let pc_viewer = desktop && shared.is_desktop(&peer);
            // The PC's sound with its screen, while this PC sends it.
            let options = if desktop {
                let sound = if pc_viewer { mirror::CAPTURE_PC } else { mirror::CAPTURE_SOUND };
                pc_sound_if_offered(options, shared.we_offer(sound))
            } else {
                options
            };
            let options = without_unoffered_notification(options, shared.we_offer(mirror::NOTIFICATION_LINK));
            let options = without_unoffered_continue(options, shared.we_offer(mirror::APP_CONTINUE));
            // A PC that makes none shows a phone nothing in its place.
            let makes_no_monitor =
                desktop && !pc_viewer && options.monitor.is_some() && !shared.we_offer(mirror::MONITOR_PHONE);
            let options = without_unoffered_monitor(
                options,
                if pc_viewer { shared.we_offer(mirror::MONITOR) } else { desktop },
            );
            let needs = if desktop && options.window.is_some() {
                mirror::WINDOWS
            } else if desktop && options.camera {
                mirror::CAMERA
            } else if options.sound_only {
                mirror::SOUND
            } else if options.shows_desktop() {
                mirror::DESKTOP
            } else if options.app.is_some() {
                mirror::VIRTUAL_DISPLAY
            } else if desktop && options.watch.is_some() {
                nectarlink_protocol::messages::media_watch::STREAM
            } else if pc_viewer {
                mirror::CAPTURE_PC
            } else {
                mirror::CAPTURE
            };
            let asks_for_screen = pc_viewer && is_screen_view(&options);
            let allowed = match &options.watch {
                // Play on phone: only what this PC offered that phone.
                Some(player) if desktop => crate::media::watch_allowed(shared, &peer, player),
                Some(_) => false,
                // Sound on its own is the phone's (a PC shares its screen).
                None if desktop && options.sound_only => false,
                // The webcam has its own permission, apart from the screen.
                None if desktop && options.camera => pc_camera_allowed(shared, &peer),
                None if desktop => pc_mirror_allowed(shared, &peer),
                None => shared.toggle_on(&peer, TOGGLE),
            };
            // Lost a moment ago, not stopped: the yes it had counts on.
            let takes_monitor = asks_for_screen && options.monitor.is_some() && options.is_valid();
            // Nor to a screen that another device sees now: it goes on waiting, and what it
            // was allowed stays as it is. One that couldn't come back anyway hears that.
            let in_use = asks_for_screen
                && options.no_prompt
                && (allowed || (takes_monitor && shared.monitor_is_lost(&peer)))
                && shared.platform.screen_is_anothers(&peer);
            let came_back = !allowed && !in_use && takes_monitor && shared.monitor_comes_back(&peer).await;
            let allowed = allowed || came_back;
            // It may see it, but there's nothing to send.
            let mut cant_show = false;
            let mut stopped = false;
            if asks_for_screen {
                let by_itself = options.no_prompt;
                stopped = by_itself && shared.monitor_was_stopped(&peer);
                if !in_use {
                    let mut monitors = shared.pc_monitors.lock().unwrap_or_else(|e| e.into_inner());
                    monitors.asked(&peer, takes_monitor, by_itself);
                }
            }
            let reply = if !options.is_valid() || (!desktop && (options.window.is_some() || options.camera)) {
                Envelope::error(ErrorCode::BadMessage, "invalid mirroring options")
            } else if options.camera && !shared.we_offer(needs) {
                // A PC without a webcam to share says so, without asking its user first.
                Envelope::error(ErrorCode::Unsupported, "this device doesn't share a webcam")
            } else if makes_no_monitor {
                Envelope::error(ErrorCode::Unsupported, "this PC has no monitor for a phone")
            } else if asks_for_screen && !shared.we_offer(needs) {
                // Nor one that can't show its screen.
                Envelope::error(ErrorCode::Unsupported, "this PC doesn't show its screen to another PC")
            } else if asks_for_screen && shared.pc_view(&peer).is_some() {
                // Both at once would show each other in each other, and one's
                // stop (session 0) would end both.
                Envelope::error(ErrorCode::Other(mirror::ERR_VIEWS_YOU.into()), "this PC views yours")
            } else if stopped {
                // It hadn't heard of that, its connection being gone.
                Envelope::error(ErrorCode::Other(mirror::ERR_STOPPED.into()), "this PC's user stopped it")
            } else if in_use {
                Envelope::error(
                    ErrorCode::Other(mirror::ERR_IN_USE.into()),
                    "another device sees this screen",
                )
            } else if !allowed && asks_for_screen && options.no_prompt {
                // It comes back by itself, with nobody there who asked for anything.
                Envelope::error(ErrorCode::Denied, "this PC would have to ask its user")
            } else if !allowed {
                let give = |run| shared.mirror_runs().give(&peer, options.session, run, seen);
                // Its user is asked about this one: a stop takes the question away.
                if desktop && options.app.is_none() && options.watch.is_none() && run.is_none_or(give) {
                    shared.emit(NodeEvent::PcMirrorRequested { device: peer, options: options.clone() });
                }
                if asks_for_screen {
                    Envelope::error(ErrorCode::Other(mirror::ERR_ASKING.into()), "asking this PC's user")
                } else {
                    Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
                }
            } else if !shared.we_offer(needs) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't share that")
            } else if !desktop
                && options.session == mirror::SCREEN
                && !options.sound_only
                && shared.phone_screen_shown()
            {
                // One at a time sees this phone's screen, and its user said yes to that one.
                Envelope::error(ErrorCode::Busy, "this phone shows its screen to another phone")
            } else if options.app_user.is_some() && !shared.we_offer(mirror::APP_PROFILES) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't support app profiles")
            } else if let Some(Err(refusal)) = if desktop {
                None
            } else {
                let what = if options.sound_only {
                    crate::proximity::Trusted::Sound
                } else if options.app.is_some() {
                    crate::proximity::Trusted::AppWindow
                } else {
                    crate::proximity::Trusted::Mirror
                };
                Some(crate::proximity::check(shared, session, what).await)
            } {
                refusal
            } else {
                let requested_session = options.session;
                let camera = options.camera;
                let app = platform.clone();
                let taken = tokio::task::spawn_blocking(move || platform.mirror_requested(&peer, &options))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                // Stopped while the app took it: the app hears that now.
                let stopped = run.filter(|run| {
                    taken.is_ok() && !shared.mirror_runs().give(&peer, requested_session, *run, seen)
                });
                match taken {
                    Ok(()) if let Some(run) = stopped => {
                        let _ = tokio::task::spawn_blocking(move || {
                            app.mirror_run_stopped(&peer, requested_session, run, false);
                        })
                        .await;
                        Envelope::empty(types::OK)
                    }
                    Ok(()) => {
                        let replaces = shared.has_outgoing_mirror_session(&peer, requested_session);
                        shared.record_outgoing_mirror_session(peer, requested_session);
                        if desktop && requested_session == mirror::SCREEN {
                            // Between two with numbers there's no need to guess what this replaces.
                            let guesses = shared.mirror_runs().guesses(&peer, run.is_some());
                            shared.pc_view_is(peer, camera, replaces && guesses);
                            if let Some(run) = run {
                                shared.run_begins(&peer, run);
                            }
                        }
                        Envelope::empty(types::OK)
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't ask to share the screen");
                        if desktop {
                            cant_show = !pc_viewer;
                            Envelope::error(ErrorCode::Denied, reason)
                        } else {
                            Envelope::error(ErrorCode::Internal, "the phone couldn't ask")
                        }
                    }
                }
            };
            // Nothing came of it: with no view to end, that yes would stay for good.
            if came_back && reply.t != types::OK {
                shared.end_one_time_view(&peer);
            }
            session.send(reply.reply_to(env.id)).await?;
            if cant_show {
                // `DENIED` alone reads as a question that's open on this PC.
                super::pc::notice(session, mirror::SCREEN, mirror::NOTICE_PC_CAPTURE_FAILED, run).await?;
            }
        }
        types::MIRROR_STOP => {
            let mut stop: MirrorStop = env.body()?;
            // Why it ended, for the viewer's user; an overlong one is dropped,
            // the stop still counts.
            stop.reason = stop.reason.filter(|r| r.len() <= MirrorStop::MAX_REASON && !r.trim().is_empty());
            if let Some(run) = stop.run.filter(|_| shared.numbers_runs(&peer)) {
                super::run::stopped(shared, session, env, stop, run).await?;
                return Ok(true);
            }
            let MirrorStop { session: mirroring, reason, .. } = stop;
            shared.mirror_runs().stop_all(&peer, mirroring);
            let reason = reason.filter(|_| shared.we_offer(mirror::VIEW));
            // The other side ended it (#1113): on a phone, the PC stopped
            // watching; on a PC, the phone stopped sharing.
            tracing::info!(
                peer = %peer.short(),
                session = mirroring,
                with_reason = reason.is_some(),
                "the other device stopped a mirroring"
            );
            if let Some(reason) = reason {
                shared.emit(NodeEvent::MirrorEnded { device: peer, session: mirroring, reason });
            }
            // The PC's side: stop showing; the phone's: stop sharing.
            shared.stop_showing(&peer, mirroring);
            shared.remove_outgoing_mirror_session(&peer, mirroring);
            if mirroring == mirror::SCREEN {
                // A one-time allow ends with its own view: the webcam's or the screen's.
                let camera = shared.pc_camera_views.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
                if camera {
                    shared.pc_camera_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
                } else {
                    shared.end_one_time_view(&peer);
                }
                // Stopped before its video came, too.
                shared.pc_views.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
                // Watching stopped: the phone may come back to it for a while
                // (the screen rotated, the app went to the background).
                crate::media::renew_watch(shared, &peer);
            }
            shared.emit(NodeEvent::Mirroring { device: peer, session: mirroring, on: false });
            let ordered = mirroring == mirror::SCREEN && platform.ordered_pc_mirror_control();
            let stop = tokio::task::spawn_blocking(move || platform.mirror_stop_requested(&peer, mirroring));
            if ordered {
                // The next start must not be overtaken by this stop.
                let _ = stop.await;
            }
            session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
        }
        types::MIRROR_NOTICE => {
            let notice: MirrorNotice = env.body()?;
            let run = notice.run.filter(|_| shared.numbers_runs(&peer));
            if shared.mirror_runs().asked_since(&peer, notice.session, run) {
                // About one that isn't waited for any more.
                return Ok(true);
            }
            if notice.is_valid() && shared.we_offer(mirror::VIEW) {
                if [mirror::NOTICE_PC_REFUSED, mirror::NOTICE_PC_CAPTURE_FAILED]
                    .contains(&notice.code.as_str())
                {
                    shared.pc_views.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
                }
                shared.emit(NodeEvent::MirrorNotice {
                    device: peer,
                    session: notice.session,
                    code: notice.code,
                });
            }
        }
        types::MIRROR_KEYFRAME => {
            let MirrorSession { session: mirroring } = env.body()?;
            tokio::task::spawn_blocking(move || platform.mirror_keyframe_requested(&peer, mirroring));
        }
        types::MIRROR_OPEN_NOTIFICATION => {
            let request: MirrorOpenNotification = env.body()?;
            if request.is_valid()
                && shared.toggle_on(&peer, TOGGLE)
                && shared.we_offer(mirror::NOTIFICATION_LINK)
            {
                let MirrorOpenNotification { session: mirroring, key } = request;
                tokio::task::spawn_blocking(move || {
                    platform.mirror_open_notification(&peer, mirroring, &key)
                });
            }
        }
        types::MIRROR_RESIZE => {
            let resize: MirrorResize = env.body()?;
            let allowed = shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::VIRTUAL_DISPLAY);
            if allowed && resize.is_valid() {
                tokio::task::spawn_blocking(move || {
                    platform.mirror_resize_requested(
                        &peer,
                        resize.session,
                        resize.width,
                        resize.height,
                        resize.zoom,
                        resize.dpi,
                    );
                });
            }
        }
        types::MIRROR_SOUND => {
            let MirrorSound { on } = env.body()?;
            if shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::CAPTURE) {
                tokio::task::spawn_blocking(move || platform.mirror_sound_requested(&peer, on));
            }
        }
        types::MIRROR_VOLUME => {
            let volume: MirrorVolume = env.body()?;
            if volume.is_valid() && shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::VOLUME) {
                tokio::task::spawn_blocking(move || platform.mirror_volume_changed(&peer, volume.level));
            }
        }
        types::MIRROR_ROTATE => {
            let MirrorRotate { landscape } = env.body()?;
            if shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::CAPTURE) {
                tokio::task::spawn_blocking(move || platform.mirror_rotate_requested(&peer, landscape));
            }
        }
        types::MIRROR_POWER => {
            let power: MirrorPower = env.body()?;
            let allowed = shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::CAPTURE);
            if allowed {
                tokio::task::spawn_blocking(move || {
                    platform.mirror_power_requested(&peer, power.stay_awake, power.screen_off);
                });
            }
        }
        types::MIRROR_INPUT => {
            let input: MirrorInput = env.body()?;
            let MirrorSession { session: mirroring } = env.body()?;
            // App windows take input as they're Elevated; the screen, with mirror.input.
            let needs = if mirroring == mirror::SCREEN { mirror::INPUT } else { mirror::VIRTUAL_DISPLAY };
            let desktop = is_local_desktop(shared);
            // Another PC has its own ways: `mirror.mouse`, and `remote.input` for keys.
            if desktop && shared.is_desktop(&peer) {
                crate::input_drops::dropped(&peer, "screen", "not_offered");
                return Ok(true);
            }
            let mirror_on =
                if desktop { pc_mirror_allowed(shared, &peer) } else { shared.toggle_on(&peer, TOGGLE) };
            // A phone takes the PC's taps and keys only while it's near (#862).
            let remote_input_on = if desktop {
                crate::remote::allowed(shared, &peer)
            } else {
                shared.proximity_allows_now(&peer)
            };
            let has_cap = shared.we_offer(needs)
                && (!matches!(input, MirrorInput::Mouse { .. }) || shared.we_offer(mirror::INPUT_MOUSE));
            let allowed = mirror_on && remote_input_on && has_cap;
            if let Some(reason) =
                input_refusal(desktop, mirror_on, remote_input_on, has_cap, input.is_valid())
            {
                let kind = if mirroring == mirror::SCREEN { "screen" } else { "app_window" };
                crate::input_drops::dropped(&peer, kind, reason);
            }
            let typed = matches!(input, MirrorInput::Text { .. } | MirrorInput::Key { .. });
            if allowed && input.is_valid() && typed && crate::typed_late::is_too_late(env, &session.typed) {
                crate::input_drops::dropped(&peer, "screen", "late");
            } else if allowed && input.is_valid() {
                let _ =
                    tokio::task::spawn_blocking(move || platform.mirror_input(&peer, mirroring, input)).await;
            } else if mirroring == mirror::SCREEN && mirror_on && input.is_valid() {
                if desktop {
                    if !remote_input_on {
                        let first_time =
                            shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(peer);
                        if first_time {
                            shared.emit(NodeEvent::RemoteInputRequested { device: peer });
                        }
                    }
                } else if !has_cap
                    && shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(peer)
                {
                    shared.emit(NodeEvent::RemoteInputRequested { device: peer });
                }
            }
        }
        types::MIRROR_MOUSE => {
            let mouse: MirrorMouse = env.body()?;
            if !platform.takes_pc_mouse() {
                crate::input_drops::dropped(&peer, "screen", "not_offered");
                return Ok(true);
            }
            // Between two PCs only: a phone's fingers are `mirror.input`.
            let mirror_on =
                is_local_desktop(shared) && shared.is_desktop(&peer) && pc_mirror_allowed(shared, &peer);
            let control_on = crate::remote::allowed(shared, &peer);
            let offered = shared.we_offer(crate::remote::INPUT_INJECT);
            if let Some(reason) = input_refusal(true, mirror_on, control_on, offered, mouse.is_valid()) {
                crate::input_drops::dropped(&peer, "screen", reason);
                if mirror_on
                    && !control_on
                    && shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(peer)
                {
                    shared.emit(NodeEvent::RemoteInputRequested { device: peer });
                }
            } else {
                // Awaited, so moves, presses and the wheel keep their order.
                let _ = tokio::task::spawn_blocking(move || platform.mirror_mouse(&peer, mouse)).await;
            }
        }
        types::MIRROR_APP_UNINSTALL => {
            let request: nectarlink_protocol::messages::AppUninstall = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::APP_UNINSTALL) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't uninstall apps for a PC")
            } else if !shared.proximity_allows_now(&peer) {
                Envelope::error(
                    ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
                    "this phone is away from the PC",
                )
            } else if !request.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "not an app")
            } else {
                let pkg = request.pkg.clone();
                match tokio::task::spawn_blocking(move || platform.app_uninstall_requested(&peer, &pkg))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(()) => Envelope::empty(types::OK),
                    Err(reason) => {
                        tracing::info!(reason, "an app wasn't uninstalled");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't uninstall it")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_APP_MANAGE => {
            let request: AppManage = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::APP_MANAGE) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't look after its apps for a PC")
            } else if !shared.proximity_allows_now(&peer) {
                Envelope::error(
                    ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
                    "this phone is away from the PC",
                )
            } else if !request.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "not an app")
            } else if !app_manage::is_action(&request.action)
                || (app_manage::needs_all(&request.action) && !shared.we_offer(mirror::APP_LIST_ALL))
            {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't do that to its apps")
            } else {
                let AppManage { pkg, action } = request;
                // The action goes in logs; the app never does.
                let logged = action.clone();
                match tokio::task::spawn_blocking(move || platform.app_manage_requested(&peer, &pkg, &action))
                    .await
                    .unwrap_or_else(|e| Err(AppManageRefusal::Failed(e.to_string())))
                {
                    Ok(()) => Envelope::empty(types::OK),
                    Err(AppManageRefusal::SwitchOff) => Envelope::error(
                        ErrorCode::Other(app_manage::SWITCH_OFF.into()),
                        "Manage apps from this PC is off on the phone",
                    ),
                    Err(AppManageRefusal::Protected) => Envelope::error(
                        ErrorCode::Other(app_manage::PROTECTED.into()),
                        "the phone doesn't do this to that app",
                    ),
                    Err(AppManageRefusal::Unsupported) => {
                        Envelope::error(ErrorCode::Unsupported, "the phone can't do this")
                    }
                    Err(AppManageRefusal::Failed(reason)) => {
                        tracing::info!(action = %logged, reason, "a PC's request for an app didn't work");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::POINTER_ENTER => {
            let enter: PointerEnter = env.body()?;
            let reply = if let Err((code, why)) = pointer_taken(shared, &peer, true) {
                Envelope::error(code, why)
            } else if !enter.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "invalid pointer.enter")
            } else if !crate::pointer::let_in(shared, session) {
                tracing::info!(reason = crate::pointer::POINTER_BUSY, "the PC's mouse can't come over");
                pointer_busy()
            } else {
                crate::pointer::end(session).await;
                let p = platform.clone();
                let entered =
                    tokio::task::spawn_blocking(move || p.pointer_enter(&peer, enter.edge, enter.y))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                if !entered.as_ref().is_ok_and(PointerScreen::is_valid) {
                    crate::pointer::let_out(shared, session);
                }
                match entered {
                    Ok(screen) if screen.is_valid() => {
                        crate::pointer::begin(shared, session, enter.motion);
                        Envelope::new(types::POINTER_ENTER, &screen)?
                    }
                    Ok(_) => Envelope::error(ErrorCode::Internal, "the phone couldn't measure its pointer"),
                    Err(reason) if reason == crate::remote::ACCESSIBILITY_REQUIRED => {
                        tracing::info!(reason, "the PC's mouse can't come over");
                        Envelope::error(
                            ErrorCode::Other(crate::remote::ERR_ACCESSIBILITY_REQUIRED.into()),
                            reason,
                        )
                    }
                    Err(reason) if reason == crate::pointer::POINTER_BUSY => {
                        tracing::info!(reason, "the PC's mouse can't come over");
                        pointer_busy()
                    }
                    // `unsupported` with its own words: a PC from before them reads it as before.
                    Err(reason) if reason == super::ASKS_FIRST => {
                        tracing::info!(reason, "the PC's mouse can't come over");
                        Envelope::error(ErrorCode::Unsupported, reason)
                    }
                    Err(reason) => {
                        tracing::info!(reason, "the PC's mouse can't come over");
                        Envelope::error(ErrorCode::Unsupported, "the phone can't show a pointer right now")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::POINTER_MOVE => {
            let moved: PointerMove = env.body()?;
            if pointer_taken(shared, &peer, false).is_ok() && moved.is_valid() {
                // Awaited, so moves and clicks keep their order.
                let _ = tokio::task::spawn_blocking(move || platform.pointer_move(&peer, moved)).await;
            }
        }
        types::POINTER_MOTION => crate::pointer::handle_motion(session, env.body()?),
        // Awaited, so clicks and what comes after them keep their order.
        types::POINTER_ACT => crate::pointer::handle_act(shared, session, env.body()?).await,
        types::POINTER_WHERE => {
            let reply = if let Err((code, why)) = pointer_taken(shared, &peer, false) {
                Envelope::error(code, why)
            } else {
                crate::pointer::settled(shared, session).await;
                match tokio::task::spawn_blocking(move || platform.pointer_where(&peer)).await.ok().flatten()
                {
                    Some(at) if at.is_valid() => Envelope::new(types::POINTER_WHERE, &at)?,
                    _ => Envelope::error(ErrorCode::NotFound, "the phone's pointer isn't showing"),
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::POINTER_LEAVE => {
            crate::pointer::end(session).await;
            // Awaited, so a leave always finishes before a subsequent pointer.enter.
            let _ = tokio::task::spawn_blocking(move || platform.pointer_leave(&peer)).await;
            crate::pointer::let_out(shared, session);
        }
        types::MIRROR_APPS => {
            // A phone that looks after its apps lists them for a PC even
            // where it can't open them in windows (Android Go, #762).
            let manages = shared.we_offer(mirror::APP_MANAGE);
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::VIRTUAL_DISPLAY) && !manages {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't open apps in windows")
            } else {
                let peer_profiles = peer_offers(shared, &peer, mirror::APP_PROFILES);
                let query = env.body::<AppsQuery>().unwrap_or_default();
                // Every app only for a PC that asked, from a phone that lists them (#762).
                let all = query.all && manages && shared.we_offer(mirror::APP_LIST_ALL);
                // Turned-off apps only for a PC that asked: older ones would offer to open them.
                let with_off = manages && query.off;
                let listed = if all {
                    tokio::task::spawn_blocking(move || platform.all_phone_apps().map(fit_all_apps)).await
                } else {
                    tokio::task::spawn_blocking(move || platform.phone_apps(with_off)).await
                };
                match listed.unwrap_or_else(|e| Err(e.to_string())) {
                    Ok(apps) if all => {
                        tracing::info!(apps = apps.len(), "listed every app for a PC");
                        Envelope::new(types::MIRROR_APPS, &PhoneApps { apps })?
                    }
                    Ok(mut apps) => {
                        if !peer_profiles {
                            apps.retain(|a| a.user_id.is_none() || a.user_id == Some(0));
                        }
                        if !with_off {
                            apps.retain(|a| !a.off);
                        }
                        apps.retain(|a| !a.removed && !a.no_launcher);
                        Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: fit_apps(apps) })?
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't list the apps");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't list its apps")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_APP_ICONS => {
            let request: AppIconsGet = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::APP_ICONS) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't send app icons")
            } else if !request.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "not a list of apps")
            } else {
                // A secondary profile's only where both sides tell profiles apart.
                let profiles =
                    shared.we_offer(mirror::APP_PROFILES) && peer_offers(shared, &peer, mirror::APP_PROFILES);
                let asked = unique_icon_keys(request.apps);
                let wanted: Vec<AppIconKey> =
                    asked.iter().filter(|k| profiles || k.user_id.is_none()).cloned().collect();
                let found = if wanted.is_empty() {
                    Ok(Vec::new())
                } else {
                    tokio::task::spawn_blocking(move || platform.phone_app_icons(&wanted))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                };
                match found {
                    Ok(found) => {
                        let icons = answer_icons(asked, found, profiles);
                        Envelope::new(types::MIRROR_APP_ICONS_LIST, &AppIconsList { icons })?
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't get the apps' icons");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't get the icons")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

impl Shared {
    /// `peer` views this PC's webcam now (`camera`), or its screen. With `replaces`
    /// it viewed something before: a one-time allow for the other one ends with it.
    fn pc_view_is(&self, peer: DeviceId, camera: bool, replaces: bool) {
        let was_camera = {
            let mut views = self.pc_camera_views.lock().unwrap_or_else(|e| e.into_inner());
            if camera { !views.insert(peer) } else { views.remove(&peer) }
        };
        if replaces && was_camera != camera {
            if camera {
                self.end_one_time_view(&peer);
            } else {
                self.pc_camera_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
            }
        }
    }
}

/// Another mouse is here, or this device's own is on yet another one.
fn pointer_busy() -> Envelope {
    Envelope::error(ErrorCode::Other(crate::pointer::ERR_POINTER_BUSY.into()), crate::pointer::POINTER_BUSY)
}

/// Whether this device takes `peer`'s mouse: a phone with mirroring on for
/// that PC (#107); a PC, another PC's only with remote input on for it, like
/// a phone's touchpad, asking once when it's off (`ask`, D432).
pub(crate) fn pointer_taken(
    shared: &Shared,
    peer: &DeviceId,
    ask: bool,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    if !shared.we_offer(mirror::POINTER) {
        return Err((ErrorCode::Unsupported, "this device doesn't take the PC's mouse"));
    }
    // Only a PC taking another PC's mouse. A phone with Elevated offers
    // `input.inject` too, for another phone's touchpad (#651), but a PC's mouse
    // beside it goes by its mirroring switch, as before (#895).
    // A PC advertises `input.inject` only once `remote_input` is on for at least
    // one device, so desktop-to-desktop checks `remote_input` directly whenever
    // `mirror.pointer` is offered.
    if we_are_desktop(shared) {
        if !shared.is_desktop(peer) {
            return Err((ErrorCode::Denied, "only another PC can move its mouse here"));
        }
        return crate::remote::check_toggle(shared, peer, ask);
    }
    if !shared.proximity_allows_now(peer) {
        // The pointer crossing over is control from the PC (#862).
        return Err((
            ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
            "this phone is away from the PC",
        ));
    }
    if !shared.toggle_on(peer, TOGGLE) {
        return Err((ErrorCode::Denied, "mirroring is off for this device"));
    }
    Ok(())
}

/// Whether this device is a PC (desktop or laptop), not a phone or tablet.
fn we_are_desktop(shared: &Shared) -> bool {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    crate::features::role_of(&local.device) == Some(crate::features::Role::Desktop)
}

/// Why a `mirror.input` isn't applied, as [`crate::input_drops`] logs it, or
/// `None` when it is. On a PC: its screen not shared with the phone, or its
/// `remote_input` off; on a phone: mirroring off, or the PC not near (#862).
pub(super) fn input_refusal(
    desktop: bool,
    mirror_on: bool,
    remote_input_on: bool,
    has_cap: bool,
    valid: bool,
) -> Option<&'static str> {
    if !mirror_on {
        Some(if desktop { "screen_not_allowed" } else { "mirroring_off" })
    } else if !remote_input_on {
        Some(if desktop { "remote_input_off" } else { "not_near" })
    } else if !has_cap {
        Some("input_not_offered")
    } else if !valid {
        Some("invalid")
    } else {
        None
    }
}

/// Normalizes main user `0` -> `None`, drops invalid packages/users, clears
/// unknown profile kinds and malformed icon revisions, and keeps at most one
/// entry per `(pkg, user_id)`.
pub(super) fn sanitize_apps(apps: &mut Vec<PhoneApp>) {
    let mut seen = std::collections::HashSet::new();
    apps.retain_mut(|a| {
        if a.user_id == Some(0) {
            a.user_id = None;
        }
        if a.user_id.is_none() || !a.profile_kind.as_deref().is_some_and(mirror::is_profile_kind) {
            a.profile_kind = None;
        }
        if !a.icon_rev.as_deref().is_some_and(is_icon_rev) {
            a.icon_rev = None;
        }
        // Turned off, removed and the rest are for the main user's apps only (#762).
        if a.user_id.is_some() {
            a.system = false;
            a.no_launcher = false;
        }
        nectarlink_protocol::messages::is_package_name(&a.pkg)
            && a.user_id.is_none_or(|u| (1..=mirror::MAX_APP_USER).contains(&u))
            && !((a.off || a.removed) && a.user_id.is_some())
            && seen.insert((a.pkg.clone(), a.user_id))
    });
}

/// Main user `0` -> `None`, each app once, first-named order.
pub(super) fn unique_icon_keys(mut keys: Vec<AppIconKey>) -> Vec<AppIconKey> {
    let mut seen = std::collections::HashSet::new();
    keys.retain_mut(|k| {
        if k.user_id == Some(0) {
            k.user_id = None;
        }
        seen.insert(k.clone())
    });
    keys
}

/// Main user `0` -> `None`; drops an invalid icon along with its revision,
/// and a malformed revision alone.
fn sanitize_icon(icon: &mut PhoneAppIcon) {
    if icon.user_id == Some(0) {
        icon.user_id = None;
    }
    if !icon.png.as_deref().is_some_and(is_valid_hd_icon) {
        icon.png = None;
        icon.rev = None;
    } else if !icon.rev.as_deref().is_some_and(is_icon_rev) {
        icon.rev = None;
    }
}

/// The phone's `mirror.apps.icons.list`: one entry for each of `asked`, in its
/// order, with what `found` has for it. Blank for an app it has nothing for,
/// and for a secondary profile's unless `profiles`. Nothing else goes.
pub(super) fn answer_icons(
    asked: Vec<AppIconKey>,
    mut found: Vec<PhoneAppIcon>,
    profiles: bool,
) -> Vec<PhoneAppIcon> {
    for icon in &mut found {
        sanitize_icon(icon);
    }
    asked
        .into_iter()
        .map(|AppIconKey { pkg, user_id }| {
            let at = (profiles || user_id.is_none())
                .then(|| found.iter().position(|i| i.pkg == pkg && i.user_id == user_id))
                .flatten();
            match at {
                Some(at) => found.swap_remove(at),
                None => PhoneAppIcon { pkg, user_id, rev: None, png: None },
            }
        })
        .collect()
}

/// A phone's `mirror.apps.icons.list` as a PC takes it: only the apps in
/// `asked`, each once, without what isn't fit to keep. A blank entry stays: it
/// says the phone has no icon for that app.
pub(super) fn keep_asked_icons(asked: &[AppIconKey], icons: &mut Vec<PhoneAppIcon>) {
    let mut wanted: std::collections::HashSet<AppIconKey> = asked.iter().cloned().collect();
    icons.retain_mut(|icon| {
        sanitize_icon(icon);
        wanted.remove(&AppIconKey { pkg: icon.pkg.clone(), user_id: icon.user_id })
    });
}

/// Apps within the limits: at most [`mirror::MAX_APPS`], icons small and
/// within [`ICONS_BUDGET`] all together, and the whole answer inside one
/// frame ([`MAX_FRAME_LEN`]): icons go first, last ones first, then apps.
pub(super) fn fit_apps(apps: Vec<PhoneApp>) -> Vec<PhoneApp> {
    fit_within(apps, mirror::MAX_APPS)
}

/// Every app of the phone's main user for a PC that asked for them all
/// (#762): no icons or their revisions (the usual list has those), at most
/// [`mirror::MAX_ALL_APPS`], inside one frame.
pub(super) fn fit_all_apps(mut apps: Vec<PhoneApp>) -> Vec<PhoneApp> {
    for app in &mut apps {
        if app.user_id == Some(0) {
            app.user_id = None;
        }
        app.icon = None;
        app.icon_rev = None;
    }
    apps.retain(|a| a.user_id.is_none());
    fit_within(apps, mirror::MAX_ALL_APPS)
}

/// At most `max` of `apps`, as [`fit_apps`] says.
fn fit_within(mut apps: Vec<PhoneApp>, max: usize) -> Vec<PhoneApp> {
    sanitize_apps(&mut apps);
    apps.truncate(max);
    let mut budget = ICONS_BUDGET;
    for app in &mut apps {
        app.label = app.label.chars().take(100).collect();
        match app.icon.as_ref().map(Vec::len) {
            Some(len) if len <= mirror::MAX_ICON_BYTES && len <= budget => budget -= len,
            _ => app.icon = None,
        }
    }
    let limit = MAX_FRAME_LEN - APPS_FRAME_MARGIN;
    loop {
        let size = answer_size(&apps);
        if size <= limit || apps.is_empty() {
            return apps;
        }
        let mut over = size - limit;
        let mut dropped = false;
        for app in apps.iter_mut().rev() {
            if over == 0 {
                break;
            }
            if let Some(icon) = app.icon.take() {
                over = over.saturating_sub(icon.len());
                dropped = true;
            }
        }
        if !dropped {
            // No icons left: names alone, fewer of them. Can't happen
            // within MAX_APPS or MAX_ALL_APPS, but the frame's limit holds
            // regardless.
            let keep = apps.len().saturating_mul(limit) / size.max(1);
            apps.truncate(keep.min(apps.len().saturating_sub(1)));
        }
    }
}

/// The bytes a `mirror.apps` answer with `apps` takes on the wire.
fn answer_size(apps: &[PhoneApp]) -> usize {
    #[derive(serde::Serialize)]
    struct Answer<'a> {
        apps: &'a [PhoneApp],
    }
    Envelope::new(types::MIRROR_APPS, &Answer { apps }).map_or(usize::MAX, |env| env.to_cbor().len())
}

/// What became of a packet handed to [`MirrorStream::send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorSend {
    Queued,
    /// Sound dropped to keep the delay low (the next packet may go).
    Dropped,
    /// Dropped to keep the delay low: send a keyframe next (frames are
    /// dropped until one comes).
    NeedKeyframe,
    /// The PC stopped watching, or the connection is gone: stop sharing.
    Closed,
}

/// Why this side ended a stream ([`MirrorStream::close_because`]), for the
/// log: a fixed code, never a value (#1113).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorEndReason {
    /// Nothing more is known.
    Stopped,
    /// This device's user stopped it.
    StoppedHere,
    /// The viewer asked to stop (`mirror.stop`).
    StoppedByViewer,
    /// Paused for a banking app.
    BankingPause,
    /// What fed the stream (the screen capture, the Elevated helper) ended
    /// by itself.
    CaptureEnded,
    /// What fed the stream failed.
    CaptureFailed,
    /// What fed the stream sent something that can't be right.
    BadPacket,
    /// A new session for the same viewer took its place.
    Replaced,
}

impl MirrorEndReason {
    /// The code the log writes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::StoppedHere => "stopped_here",
            Self::StoppedByViewer => "stopped_by_viewer",
            Self::BankingPause => "banking_pause",
            Self::CaptureEnded => "capture_ended",
            Self::CaptureFailed => "capture_failed",
            Self::BadPacket => "bad_packet",
            Self::Replaced => "replaced",
        }
    }
}

/// How a stream's sending task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SendEnd {
    /// This side closed it.
    Here,
    /// The viewer finished its side: it stopped watching.
    ViewerStopped,
    /// The viewer's side failed (the connection went, or it reset).
    ViewerLost(String),
    /// A write didn't finish in time.
    WriteTimeout,
    /// A write failed.
    WriteFailed(String),
    /// The stream was dropped without being closed.
    Dropped,
}

impl SendEnd {
    /// The log's reason code and the error, if any; `here` is what this side
    /// said when it closed the stream.
    pub(super) fn describe(&self, here: Option<MirrorEndReason>) -> (&'static str, Option<&str>) {
        match self {
            Self::Here => (here.unwrap_or(MirrorEndReason::Stopped).code(), None),
            Self::ViewerStopped => ("viewer_stopped", None),
            Self::ViewerLost(error) => ("viewer_lost", Some(error.as_str())),
            Self::WriteTimeout => ("write_timeout", None),
            Self::WriteFailed(error) => ("write_failed", Some(error.as_str())),
            Self::Dropped => ("dropped", None),
        }
    }
}

/// Whether a stream can't be read any more because the connection it came over is gone.
pub(crate) fn connection_lost(error: &nectarlink_protocol::ProtocolError) -> bool {
    matches!(error, nectarlink_protocol::ProtocolError::Io(io)
        if io.get_ref().and_then(|inner| inner.downcast_ref::<iroh::endpoint::ReadError>())
            .is_some_and(|e| matches!(e, iroh::endpoint::ReadError::ConnectionLost(_))))
}

/// How this side stopped showing (or playing) a mirroring it received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ShowEnd {
    /// Stopped here: closed on this device, stopped by the sender's
    /// `mirror.stop`, or replaced by a newer stream.
    Here,
    /// The sender finished its stream.
    SenderEnded,
    /// The connection it came over is gone.
    ConnectionLost(String),
    /// The stream failed otherwise (the sender reset it).
    Failed(String),
    /// The sender changed to a format this side can't use.
    BadFormat,
    /// What arrived couldn't be reported back.
    ReportFailed,
}

impl ShowEnd {
    /// How a stream that can't be read any more ended.
    pub(super) fn failed(error: &nectarlink_protocol::ProtocolError) -> Self {
        if connection_lost(error) {
            Self::ConnectionLost(error.to_string())
        } else {
            Self::Failed(error.to_string())
        }
    }

    /// The log's reason code and the error, if any.
    pub(super) fn describe(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Here => ("stopped_here", None),
            Self::SenderEnded => ("sender_ended", None),
            Self::ConnectionLost(error) => ("connection_lost", Some(error.as_str())),
            Self::Failed(error) => ("stream_failed", Some(error.as_str())),
            Self::BadFormat => ("bad_format", None),
            Self::ReportFailed => ("report_failed", None),
        }
    }

    pub(super) fn log(
        &self,
        peer: &DeviceId,
        mirroring: u32,
        kind: &'static str,
        started: std::time::Instant,
    ) {
        let (reason, error) = self.describe();
        tracing::info!(
            peer = %peer.short(),
            session = mirroring,
            kind,
            reason,
            error,
            secs = started.elapsed().as_secs(),
            "a mirroring shown here ended"
        );
    }
}
