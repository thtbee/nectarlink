// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The screen magnifier on Windows (`crate::magnifier`): the Magnification
//! API's full-screen transform, eased between steps and kept on the pointer
//! by one worker thread, so moving the phone's touchpad pans the zoomed
//! screen. Where the API won't work, Windows' own Magnifier is stepped with
//! its keys instead (Win+Plus, Win+Minus, Win+Esc), which follows the
//! pointer by itself.
#![allow(unsafe_code)]

use std::{
    sync::{Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MagnifyAction};
use windows::Win32::{
    Foundation::POINT,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LWIN, VK_RWIN},
        Magnification::{MagInitialize, MagSetFullscreenTransform, MagUninitialize},
        WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
    },
};

use crate::magnifier::{Screen, eased, next_level, view_origin};

/// One frame while zoomed or easing: the pointer is followed this often.
const FRAME: Duration = Duration::from_millis(16);
/// How long quitting waits for the screen to be put back.
const RESET_WAIT: Duration = Duration::from_millis(500);

enum Command {
    Step(Option<DeviceId>, MagnifyAction),
    Reset(Option<DeviceId>, Option<mpsc::Sender<()>>),
}

static WORKER: OnceLock<Mutex<mpsc::Sender<Command>>> = OnceLock::new();

/// Windows 8 and later have the full-screen transform; Windows' own Magnifier
/// is there as the fallback either way.
pub fn is_available() -> bool {
    true
}

pub fn apply(peer: Option<DeviceId>, action: MagnifyAction) -> Result<(), String> {
    send(Command::Step(peer, action));
    Ok(())
}

pub fn reset_for(peer: DeviceId) {
    if WORKER.get().is_some() {
        send(Command::Reset(Some(peer), None));
    }
}

pub fn reset() {
    // Nothing to put back if it was never used.
    if WORKER.get().is_none() {
        return;
    }
    let (done, wait) = mpsc::channel();
    send(Command::Reset(None, Some(done)));
    let _ = wait.recv_timeout(RESET_WAIT);
}

fn send(command: Command) {
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        if let Err(e) = std::thread::Builder::new().name("magnifier".into()).spawn(move || run(rx)) {
            tracing::warn!(error = %e, "can't start the magnifier");
        }
        Mutex::new(tx)
    });
    let _ = worker.lock().unwrap_or_else(|e| e.into_inner()).send(command);
}

/// The primary monitor, where the full-screen transform's offsets start.
fn primary_screen() -> Screen {
    // SAFETY: GetSystemMetrics only reads system values.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Screen { x: 0, y: 0, width: width.max(1), height: height.max(1) }
}

fn cursor() -> Option<(i32, i32)> {
    let mut at = POINT::default();
    // SAFETY: `at` is a valid POINT for the call to fill.
    unsafe { GetCursorPos(&mut at) }.ok().map(|()| (at.x, at.y))
}

/// Shows `level` at `origin`; false when Windows refused it.
fn transform(level: f32, origin: (i32, i32)) -> bool {
    // SAFETY: plain values; the API was initialized on this thread.
    unsafe { MagSetFullscreenTransform(level, origin.0, origin.1) }.as_bool()
}

/// Whether Windows' Magnifier may be open after its key for `action`: Win+Plus
/// opens it, Win+Esc closes it, and Win+Minus leaves it open (at 100%).
fn magnifier_open_after(open: bool, action: MagnifyAction) -> bool {
    match action {
        MagnifyAction::In => true,
        MagnifyAction::Off => false,
        MagnifyAction::Out => open,
    }
}

fn should_reset(owner: Option<DeviceId>, leaving: Option<DeviceId>) -> bool {
    leaving.is_none() || leaving == owner
}

fn escape_pressed() -> bool {
    // Win+Esc normally closes Magnify.exe, not our full-screen transform.
    // SAFETY: read only the current state of these three virtual keys.
    unsafe {
        GetAsyncKeyState(i32::from(VK_ESCAPE.0)) < 0
            && (GetAsyncKeyState(i32::from(VK_LWIN.0)) < 0 || GetAsyncKeyState(i32::from(VK_RWIN.0)) < 0)
    }
}

fn run(commands: mpsc::Receiver<Command>) {
    // SAFETY: called once, on the thread that makes every other call.
    let initialized = unsafe { MagInitialize() }.as_bool();
    let mut api = initialized;
    let mut owner = None;
    if !api {
        tracing::info!("the Magnification API isn't available; stepping Windows' Magnifier instead");
    }
    let (mut target, mut shown) = (1.0_f32, 1.0_f32);
    let mut last: Option<(f32, (i32, i32))> = None;
    // The step being shown, to hand to Windows' Magnifier if the API is refused.
    let mut stepping: Option<MagnifyAction> = None;
    // Whether Windows' Magnifier may be open from a step here (the fallback).
    let mut magnifier_open = false;
    let mut restoring = false;
    let mut frame_at = Instant::now();
    loop {
        // Zoomed or easing: a frame at a time. At normal size: wait for a step.
        let command = if restoring || (api && (target > 1.0 || shown != target)) {
            match commands.recv_timeout(FRAME) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match commands.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };
        let command = if (restoring || (api && target > 1.0 && escape_pressed()))
            && !matches!(command, Some(Command::Reset(..)))
        {
            Some(Command::Reset(None, None))
        } else {
            command
        };
        match command {
            Some(Command::Step(peer, action)) => {
                // A Deck macro can wake up after the phone has gone away.
                if let Some(id) = peer
                    && !crate::core_host::node().is_some_and(|node| {
                        node.session_epoch(&id).is_some()
                            && node.device_toggles(id).is_ok_and(|toggles| {
                                toggles.iter().any(|(name, on)| *name == "remote_input" && *on)
                            })
                    })
                {
                    continue;
                }
                if action == MagnifyAction::In {
                    owner = peer;
                }
                if api {
                    target = next_level(target, action);
                    stepping = Some(action);
                } else {
                    crate::platform::input::magnifier_keys(action);
                    magnifier_open = magnifier_open_after(magnifier_open, action);
                }
            }
            Some(Command::Reset(leaving, done)) => {
                if !should_reset(owner, leaving) {
                    continue;
                }
                owner = None;
                restoring = last.is_some_and(|(level, _)| level > 1.0) && !transform(1.0, (0, 0));
                if magnifier_open {
                    // Windows' Magnifier, opened from here: closed again.
                    crate::platform::input::magnifier_keys(MagnifyAction::Off);
                    magnifier_open = false;
                }
                target = 1.0;
                shown = 1.0;
                if !restoring {
                    last = None;
                }
                stepping = None;
                if let Some(done) = done {
                    let _ = done.send(());
                }
                continue;
            }
            None => {}
        }
        if !api {
            continue;
        }
        let now = Instant::now();
        let frame_ms = now.duration_since(frame_at).as_secs_f32() * 1000.0;
        frame_at = now;
        shown = eased(shown, target, frame_ms.min(50.0));
        let origin = cursor().map_or((0, 0), |at| view_origin(shown, at, primary_screen()));
        if last == Some((shown, origin)) {
            continue;
        }
        if transform(shown, origin) {
            last = Some((shown, origin));
        } else {
            // Refused (another magnifier holds the screen, or this session
            // can't): Windows' Magnifier from now on, starting with this step.
            tracing::info!("the full-screen magnifier was refused; stepping Windows' Magnifier instead");
            api = false;
            if let Some(action) = stepping.take() {
                crate::platform::input::magnifier_keys(action);
                magnifier_open = magnifier_open_after(magnifier_open, action);
            }
            target = 1.0;
            shown = 1.0;
        }
    }
    if initialized {
        transform(1.0, (0, 0));
        // SAFETY: the thread that initialized it, once, at the end.
        unsafe {
            let _ = MagUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_resets_only_the_phones_own_zoom_but_quit_resets_every_zoom() {
        let phone = Some(DeviceId([1; 32]));
        assert!(should_reset(phone, phone));
        assert!(!should_reset(phone, Some(DeviceId([2; 32]))));
        assert!(!should_reset(None, phone));
        assert!(should_reset(phone, None));
        assert!(should_reset(None, None));
    }

    #[test]
    fn windows_magnifier_is_known_open_until_its_close_key() {
        assert!(magnifier_open_after(false, MagnifyAction::In));
        assert!(magnifier_open_after(true, MagnifyAction::Out), "zoomed out to 100%, still open");
        assert!(!magnifier_open_after(false, MagnifyAction::Out));
        assert!(!magnifier_open_after(true, MagnifyAction::Off));
    }
}
