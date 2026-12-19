// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Where the phone's own screen keeps its window's place and size, beside its
/// apps': not a package name, so no app can have it.
pub const SCREEN_GEOMETRY: &str = "#screen";

/// Remembered window position and size for `(device, pkg)` (or the phone's
/// screen, [`SCREEN_GEOMETRY`]).
pub fn geometry(device: &DeviceId, pkg: &str) -> Option<WindowGeometry> {
    state(|s| s.saved.geometry.get(&format!("{device}/{pkg}")).copied())
}

/// Whether an app window's display follows the window's size (on unless
/// turned off for its app).
pub fn flexible(window: &Window) -> bool {
    window.session != MIRROR_SCREEN
        && state(|s| {
            let pkg = s.windows.get(window).and_then(|w| w.pkg.clone());
            pkg.is_none_or(|pkg| !s.saved.fixed.contains(&format!("{}/{pkg}", window.device)))
        })
}

/// What a window's saved choices are kept under: its app, or the screen.
fn saved_key(s: &State, window: &Window) -> Option<String> {
    if window.session == MIRROR_SCREEN {
        return Some(format!("{}/{SCREEN_GEOMETRY}", window.device));
    }
    let pkg = s.windows.get(window).and_then(|w| w.pkg.as_deref())?;
    Some(format!("{}/{pkg}", window.device))
}

/// Whether a window shows its picture with light and dark swapped.
pub fn dark(window: &Window) -> bool {
    state(|s| saved_key(s, window).is_some_and(|key| s.saved.dark.contains(&key)))
}

/// Swaps light and dark in a window's picture, or stops, for its app (or
/// the phone's screen) from now on. For apps with no dark mode, like a map
/// that stays white.
pub fn set_dark(window: Window, on: bool) {
    let changed = state(|s| {
        let Some(key) = saved_key(s, &window) else { return false };
        let changed = if on { s.saved.dark.insert(key) } else { s.saved.dark.remove(&key) };
        if changed {
            s.saved.save();
        }
        changed
    });
    if changed {
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

/// Turns an app window's flexible display on or off, for its app. Off, the
/// app starts again on a display of the phone's resolution; on, the window's
/// next resize (which the window sends) gives the display its size.
pub fn set_flexible(window: Window, on: bool) {
    if window.session == MIRROR_SCREEN || flexible(&window) == on {
        return;
    }
    state(|s| {
        let Some(pkg) = s.windows.get(&window).and_then(|w| w.pkg.clone()) else { return };
        let key = format!("{}/{pkg}", window.device);
        if on {
            s.saved.fixed.remove(&key);
        } else {
            s.saved.fixed.insert(key);
        }
        s.saved.save();
    });
    core_host::host().hub.changed(Changes::MIRROR);
    if !on {
        restart(window);
    }
}

/// Starts an app window's app again on a new display. The phone takes the
/// same session for the new one, so the old one is stopped first and the
/// new asked for once it has ended (or after a while, if no end arrives):
/// otherwise the old stream's end ended the new window.
pub(super) fn restart(window: Window) {
    let started = state(|s| {
        let shown = s.windows.get_mut(&window)?;
        shown.restarting = true;
        shown.phase = Phase::Asking;
        Some(())
    });
    if started.is_none() {
        return;
    }
    stop_recording(window);
    clear_window_buffers(&window);
    ffi::video_clear(&window.key());
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        node.mirror_stop(window.device, window.session).await;
        tokio::time::sleep(RESTART_FALLBACK).await;
        finish_restart(window);
    });
}

/// How long a restart waits for the old stream's end before asking anyway.
pub(super) const RESTART_FALLBACK: std::time::Duration = std::time::Duration::from_secs(2);

/// Asks for a restarting window again, once (its old stream ended, or the
/// fallback ran out); false if it isn't restarting.
pub(super) fn finish_restart(window: Window) -> bool {
    let was =
        state(|s| s.windows.get_mut(&window).is_some_and(|w| std::mem::replace(&mut w.restarting, false)));
    if was {
        reopen(window);
    }
    was
}

/// How big an app window's app draws, in percent (100 unless changed).
pub fn zoom(window: &Window) -> u32 {
    state(|s| {
        let pkg = s.windows.get(window).and_then(|w| w.pkg.as_deref())?;
        s.saved.zoom.get(&format!("{}/{pkg}", window.device)).copied()
    })
    .unwrap_or(100)
}

/// One step of zoom.
const ZOOM_STEP: u32 = 10;

/// `zoom` moved by `steps` of the mouse wheel, within what the phone takes.
pub(super) fn zoomed(zoom: u32, steps: i32) -> u32 {
    let range = nectarlink_core::MirrorResize::ZOOM;
    zoom.saturating_add_signed(steps.saturating_mul(ZOOM_STEP as i32)).clamp(*range.start(), *range.end())
}

/// Makes an app window's app draw bigger or smaller, for its app, by `steps`
/// of the mouse wheel; the window then applies it (`resize`, or
/// `zoom_display` when it isn't flexible). False when nothing changed (it's
/// at its limit already).
pub fn change_zoom(window: Window, steps: i32) -> bool {
    let old = zoom(&window);
    let new = zoomed(old, steps);
    if new == old {
        return false;
    }
    let saved = state(|s| {
        let pkg = s.windows.get(&window).and_then(|w| w.pkg.clone())?;
        let key = format!("{}/{pkg}", window.device);
        if new == 100 {
            s.saved.zoom.remove(&key);
        } else {
            s.saved.zoom.insert(key, new);
        }
        s.saved.save();
        Some(())
    });
    if saved.is_some() {
        set_notice(window, format!("{new}%"));
    }
    saved.is_some()
}

/// Saves a window's position and size on this PC: an app's, or the phone
/// screen's (#358), which the next one opens at.
pub fn save_geometry(window: Window, x: i32, y: i32, width: u32, height: u32) {
    if width < 200 || height < 200 {
        return;
    }
    state(|s| {
        let pkg = if window.session == MIRROR_SCREEN {
            Some(SCREEN_GEOMETRY.to_owned())
        } else {
            s.windows.get(&window).and_then(|w| w.pkg.clone())
        };
        let Some(pkg) = pkg else { return };
        let key = format!("{}/{pkg}", window.device);
        let geom = WindowGeometry { x, y, width, height };
        if s.saved.geometry.insert(key, geom) != Some(geom) {
            s.saved.save();
        }
    });
}

/// Reopens a mirroring window that ended (the screen or an app window).
pub fn reopen(window: Window) {
    if window.session == MIRROR_SCREEN {
        start(window.device);
        return;
    }
    let app_key = state(|s| {
        s.reset_screen_off(&window.device);
        let shown = s.windows.get_mut(&window)?;
        let app_key = shown.pkg.clone()?;
        shown.phase = Phase::Asking;
        record_recent(s, &window.device, &app_key);
        Some(app_key)
    });
    let Some(app_key) = app_key else { return };
    let Some((raw_pkg, app_user)) = nectarlink_core::parse_app_key(&app_key) else { return };
    let relayed = on_relay(&window.device);
    let quality = crate::settings::mirror_quality().for_device(&window.device);
    let options = with_frame_rate(app_options(quality, relayed), relayed);
    ffi::video_clear(&window.key());
    request(
        window,
        MirrorStart {
            audio: false,
            session: window.session,
            app: Some(raw_pkg.to_owned()),
            app_user,
            ..options
        },
    );
}

/// Resizes an app window's display on the phone (`width` and `height` are the
/// window's logical dimensions on the PC).
pub fn resize(window: Window, width: u32, height: u32) {
    if window.session == MIRROR_SCREEN || width < 120 || height < 120 || !flexible(&window) {
        return;
    }
    let (mut w, mut h) = (width.saturating_mul(2), height.saturating_mul(2));
    let longest = w.max(h);
    if longest > OPTIONS.max_size {
        w = (u64::from(w) * u64::from(OPTIONS.max_size) / u64::from(longest)) as u32;
        h = (u64::from(h) * u64::from(OPTIONS.max_size) / u64::from(longest)) as u32;
    }
    let w = (w & !1).clamp(240, 4096);
    let h = (h & !1).clamp(240, 4096);
    let zoom = zoom(&window);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_resize(window.device, window.session, w, h, zoom).await {
            tracing::debug!(error = %e, "resize didn't reach the phone");
        }
    });
}

/// Applies an app window's zoom to a display that keeps its size (flexible
/// display off): `width` x `height` are the picture's own pixels, so the
/// phone changes nothing but how big the app draws.
pub fn zoom_display(window: Window, width: u32, height: u32) {
    if window.session == MIRROR_SCREEN || flexible(&window) {
        return;
    }
    let zoom = zoom(&window);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_resize(window.device, window.session, width, height, zoom).await {
            tracing::debug!(error = %e, "zoom didn't reach the phone");
        }
    });
}
