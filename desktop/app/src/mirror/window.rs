// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Where the phone's own screen keeps its window's place and size, beside its
/// apps': not a package name, so no app can have it.
pub const SCREEN_GEOMETRY: &str = "#screen";

/// The phone whose screen was shown last, if it's still paired.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn last_screen() -> Option<DeviceId> {
    state(|s| s.saved.last_screen.as_ref()?.parse().ok())
}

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

/// Whether `window` shows a phone's desktop rather than one app.
pub fn is_desktop(window: &Window) -> bool {
    state(|s| {
        s.windows.get(window).and_then(|w| w.pkg.as_deref()) == Some(nectarlink_core::MIRROR_DESKTOP_APP)
    })
}

/// Whether windows of `app_key` go on with what it has open on the phone.
pub fn continues_open(device: &DeviceId, app_key: &str) -> bool {
    state(|s| s.saved.continues.contains(&format!("{device}/{app_key}")))
}

/// Sets [`continues_open`], from the app's next window on.
pub fn set_continues_open(device: &DeviceId, app_key: &str, on: bool) {
    state(|s| {
        let key = format!("{device}/{app_key}");
        let changed = if on { s.saved.continues.insert(key) } else { s.saved.continues.remove(&key) };
        if changed {
            s.saved.save();
        }
    });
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
/// new asked for once it has ended ([`stop_then_ask`]).
pub(super) fn restart(window: Window) {
    if pc::shows(&window) {
        pc::again(window.device);
        return;
    }
    let started = state(|s| {
        let shown = s.windows.get_mut(&window)?;
        shown.restarting = true;
        shown.phase = Phase::Asking;
        Some(())
    });
    if started.is_none() {
        return;
    }
    // Goes on in another file with the new stream.
    with_recording(&window, |r| r.new_stream());
    clear_window_buffers(&window);
    ffi::video_clear(&window.key());
    core_host::host().hub.changed(Changes::MIRROR);
    if let Some(node) = core_host::node() {
        stop_then_ask(node, window, run_of(&window));
    }
}

/// Whether `device` goes by the numbers of mirrorings, as this PC does.
pub(super) fn numbers(device: &DeviceId) -> bool {
    core_host::node().is_some_and(|node| node.peer_offers(*device, nectarlink_core::MIRROR_RUN))
}

/// Stops `run`, which `window`'s phone still shares, and then asks for the window again.
///
/// A phone that goes by numbers answers the stop once it has closed the old one, and nothing it
/// says about that later reaches the new one. With any other, the old stream's end is the sign
/// (`on_event`), as that would end the new window; it may not come, so not for long.
pub(super) fn stop_then_ask(node: nectarlink_core::Node, window: Window, run: Option<u64>) {
    core_host::spawn(async move {
        if node.peer_offers(window.device, nectarlink_core::MIRROR_RUN) {
            let stop = node.mirror_stop_run(window.device, window.session, run);
            let _ = tokio::time::timeout(RESTART_FALLBACK, stop).await;
        } else {
            node.mirror_stop(window.device, window.session).await;
            tokio::time::sleep(RESTART_FALLBACK).await;
        }
        finish_restart(window);
    });
}

/// Whether `window`'s stream is starting over ([`restart`]).
pub(super) fn is_restarting(window: &Window) -> bool {
    state(|s| s.windows.get(window).is_some_and(|w| w.restarting))
}

/// How long a restart waits for the old one's end before asking anyway.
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

/// How big an app window's app draws, in percent (100 unless changed). With the
/// flexible display off it has a zoom of its own.
pub fn zoom(window: &Window) -> u32 {
    state(|s| {
        let pkg = s.windows.get(window).and_then(|w| w.pkg.as_deref())?;
        Some(s.saved.zoom_of(&format!("{}/{pkg}", window.device)))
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
        s.saved.set_zoom(format!("{}/{pkg}", window.device), new);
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
        s.returning.remove(&window);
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
    let options = with_frame_rate(app_options(quality, relayed, flexible(&window)), relayed);
    ffi::video_clear(&window.key());
    request(
        window,
        MirrorStart {
            audio: false,
            session: window.session,
            app: Some(raw_pkg.to_owned()),
            app_user,
            continue_open: continues_open(&window.device, &app_key),
            ..options
        },
    );
}

/// Android's baseline density (mdpi): at 160 dpi, 1 dp equals 1 pixel, so at
/// 100% zoom an Android dp matches one logical pixel on the PC.
const BASE_DPI: f64 = 160.0;

/// How many more pixels than the PC's own an app window asks for, sharpest first.
///
/// At exactly the PC's pixels, text is soft: the phone rounds the size to
/// steps of 16, so the picture is stretched by a few pixels, and video keeps
/// colour at half the resolution (#1832). Twice the pixels takes care of both.
/// The steps are fixed, not whatever just fits, because another density makes
/// many apps start their screen again: while a window is dragged within a
/// step, only its size changes. Below 1.25 there's no step: 1800 pixels made
/// 1920 cost more and look as soft as before.
const EXTRA_PIXELS: [f64; 3] = [2.0, 1.5, 1.25];

/// The most pixels per logical one that [`EXTRA_PIXELS`] go up to, as many as
/// PCs asked for before #1590. A PC at 200% has them without any extra.
const EXTRA_UP_TO: f64 = 2.0;

/// Whether an app window may ask for more pixels than the PC shows. Not where
/// the picture was chosen, or stepped down, to be light, and not over the
/// relay, which may be the phone's mobile data.
pub(super) fn extra_pixels(quality: Quality, on_relay: bool) -> bool {
    !on_relay && matches!(quality, Quality::Balanced | Quality::Sharper | Quality::Adaptive(0))
}

/// Pixel dimensions and density for a flexible app window of logical size
/// `width` x `height` on a PC display with `scale` (`devicePixelRatio`), at
/// `zoom` percent (50..=200), capped to `max_size` pixels on the long side.
/// With `extra`, one of [`EXTRA_PIXELS`] more than the display's own where it
/// fits. The density goes with the pixels, up as well as down, so text and
/// controls keep their physical size on screen.
///
/// Only a phone that `reads_dpi` (`mirror.resize.dpi`) gets a density. Any
/// other keeps its own whatever the PC says, so it gets twice the logical size
/// and no density, as PCs sent before #1590.
pub(super) fn resize_target(
    (width, height): (u32, u32),
    scale: f64,
    zoom: u32,
    max_size: u32,
    reads_dpi: bool,
    extra: bool,
) -> (u32, u32, Option<u32>) {
    if !reads_dpi {
        let (w, h) = doubled_target(width, height, max_size);
        return (w, h, None);
    }
    let scale = if scale.is_finite() && scale > 0.0 { scale.clamp(0.5, 8.0) } else { 1.0 };
    let zoom_range = nectarlink_core::MirrorResize::ZOOM;
    let zoom = zoom.clamp(*zoom_range.start(), *zoom_range.end());
    let max_size = max_size.clamp(240, 4096);
    let own_longest = f64::from(width.max(height)) * scale;
    let step = EXTRA_PIXELS
        .into_iter()
        .find(|step| extra && scale * step <= EXTRA_UP_TO && own_longest * step <= f64::from(max_size))
        .unwrap_or(1.0);
    let scale = scale * step;
    let raw_w = f64::from(width) * scale;
    let raw_h = f64::from(height) * scale;
    let longest = raw_w.max(raw_h);
    let cap_ratio = if longest > f64::from(max_size) { f64::from(max_size) / longest } else { 1.0 };
    let w = ((raw_w * cap_ratio).round() as u32 & !1).clamp(240, 4096);
    let h = ((raw_h * cap_ratio).round() as u32 & !1).clamp(240, 4096);
    let dpi_range = nectarlink_core::MirrorResize::DPI;
    let dpi = (BASE_DPI * scale * (f64::from(zoom) / 100.0) * cap_ratio)
        .round()
        .clamp(f64::from(*dpi_range.start()), f64::from(*dpi_range.end())) as u32;
    (w, h, Some(dpi))
}

/// Twice an app window's logical size, capped to `max_size` on the long side:
/// what a phone without `mirror.resize.dpi` is sent, which draws its app at its
/// own density scaled by the zoom.
fn doubled_target(width: u32, height: u32, max_size: u32) -> (u32, u32) {
    let (mut w, mut h) = (width.saturating_mul(2), height.saturating_mul(2));
    let longest = w.max(h);
    if longest > max_size {
        w = (u64::from(w) * u64::from(max_size) / u64::from(longest)) as u32;
        h = (u64::from(h) * u64::from(max_size) / u64::from(longest)) as u32;
    }
    ((w & !1).clamp(240, 4096), (h & !1).clamp(240, 4096))
}

/// Resizes an app window's display on the phone (`width` and `height` are the
/// window's logical dimensions on the PC, `scale` is its device pixel ratio).
pub fn resize(window: Window, width: u32, height: u32, scale: f64) {
    if window.session == MIRROR_SCREEN || width < 120 || height < 120 || !flexible(&window) {
        return;
    }
    let zoom = zoom(&window);
    let Some(node) = core_host::node() else { return };
    let reads_dpi = node.peer_offers(window.device, nectarlink_core::MIRROR_RESIZE_DPI);
    let quality = crate::settings::mirror_quality().for_device(&window.device);
    let extra = extra_pixels(quality, on_relay(&window.device));
    // The usual limit whatever the quality: the phone keeps to the one the
    // window was opened with (Smoother's 1280), and scales the density along.
    let (w, h, dpi) = resize_target((width, height), scale, zoom, OPTIONS.max_size, reads_dpi, extra);
    core_host::spawn(async move {
        if let Err(e) = node.mirror_resize(window.device, window.session, w, h, zoom, dpi).await {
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
        if let Err(e) = node.mirror_resize(window.device, window.session, width, height, zoom, None).await {
            tracing::debug!(error = %e, "zoom didn't reach the phone");
        }
    });
}
