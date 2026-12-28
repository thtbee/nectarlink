// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Checks soon (at most every [`MIN_BETWEEN`]), not waiting for the next turn.
pub fn check_soon() {
    let (soon, wake) = &SOON;
    *soon.lock().unwrap_or_else(|e| e.into_inner()) = true;
    wake.notify_all();
}

/// Waits up to `limit`; true when [`check_soon`] asked meanwhile.
fn wait_for_soon(limit: Duration) -> bool {
    let (soon, wake) = &SOON;
    let guard = soon.lock().unwrap_or_else(|e| e.into_inner());
    let (mut guard, _) =
        wake.wait_timeout_while(guard, limit, |asked| !*asked).unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

/// How long until the next check: by channel, and twice as long on battery.
fn check_every() -> Duration {
    check_every_for(channel(), crate::platform::on_battery())
}

pub(super) fn check_every_for(channel: Channel, on_battery: bool) -> Duration {
    let every = match channel {
        Channel::Nightly => NIGHTLY_EVERY,
        Channel::Stable => STABLE_EVERY,
    };
    if on_battery { every * 2 } else { every }
}

/// Checks soon after startup, then on the channel's schedule ([`check_every`])
/// or sooner when asked ([`check_soon`]), while automatic checks are on.
/// Whether this copy updates itself is found on that thread, never the caller's.
pub fn start() {
    let spawned = std::thread::Builder::new().name("updates".into()).spawn(|| {
        if !can_update() {
            // No update checks here, but the daily count and a report that
            // couldn't be sent still go.
            std::thread::sleep(FIRST_CHECK);
            loop {
                crate::bridge::report::follow_up();
                std::thread::sleep(Duration::from_secs(6 * 3600));
            }
        }
        std::thread::sleep(FIRST_CHECK);
        loop {
            let checked = Instant::now();
            if AUTO.load(Ordering::Relaxed) {
                check_now(false);
            }
            crate::bridge::report::follow_up();
            tidy();
            // While an update waits to install itself, look for a quiet moment.
            let next_check = checked + check_every();
            while let Some(left) = next_check.checked_duration_since(Instant::now()) {
                if AUTO.load(Ordering::Relaxed)
                    && AUTO_INSTALL.load(Ordering::Relaxed)
                    && available().is_some_and(|update| attempt::may_try_now(&update.version))
                    && quiet()
                    && task_may_install()
                    && task_registered()
                {
                    tracing::info!("installing the update at a quiet moment");
                    if let Some((started, update)) = prepare_install() {
                        match stage(&update, |_, _| {}) {
                            // Without the shared folder the task downloads it for itself.
                            Ok(_) | Err(StageError::Folder(_))
                                if eligible(started, *revision(), channel(), &update)
                                    && AUTO.load(Ordering::Relaxed)
                                    && AUTO_INSTALL.load(Ordering::Relaxed) =>
                            {
                                install_by_itself();
                            }
                            Ok(_) | Err(StageError::Folder(_)) => {}
                            Err(e) => {
                                tracing::info!(error = %e, "the automatic update couldn't be downloaded yet")
                            }
                        }
                    }
                }
                if wait_for_soon(left.min(LOOK_FOR_QUIET)) {
                    // Asked early: check now, or once the minimum gap is over.
                    if let Some(wait) = (checked + MIN_BETWEEN).checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                    break;
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "won't check for updates");
    }
}

/// Installs the update that's downloaded, with nobody asking for it. A click on **Update** meanwhile
/// goes on with this one, and isn't lost when this one stops.
fn install_by_itself() {
    use crate::bridge::{app::emit_toast, updater};
    if !updater::begin_by_itself() {
        return;
    }
    // A panic would leave the update busy until a restart: it's a failure.
    let done = std::panic::catch_unwind(|| install_with_task(false))
        .unwrap_or_else(|_| Err(NotInstalled::Task("it panicked".into())));
    let Err(e) = done else { return };
    tracing::warn!(error = ?e, "the automatic update didn't start");
    if updater::end_by_itself() {
        match e {
            NotInstalled::Update(outcome) => emit_toast(stopped_text(result::stopped(outcome))),
            NotInstalled::Task(_) | NotInstalled::NotNow => updater::install_update_in_background(),
        }
    }
}

/// Checks now (blocking). `told`: the user asked, so say "up to date" too.
/// Returns what to tell the user.
pub fn check_now(told: bool) -> Option<String> {
    if CHECKING.swap(true, Ordering::AcqRel) {
        return None;
    }
    let started = *revision();
    let result = latest();
    let current = revision();
    CHECKING.store(false, Ordering::Release);
    if *current != started || matches!(&result, Ok(Some(u)) if !eligible(started, *current, channel(), u)) {
        return None;
    }
    match result {
        Ok(Some(update)) => {
            mark_checked();
            let new = found().as_ref() != Some(&update);
            *found() = Some(update.clone());
            core_host::host().hub.update(|_| Changes::UPDATE);
            if new {
                announce(&update);
            }
            Some(tr!("Updater", "NectarLink %1 is available.", title(&update)))
        }
        Ok(None) => {
            nothing_newer();
            told.then(|| tr!("Updater", "NectarLink is up to date."))
        }
        Err(e) => {
            tracing::info!(error = %e, "couldn't check for updates");
            told.then(|| tr!("Updater", "Couldn't check for updates. Check your internet connection."))
        }
    }
}

/// Nothing newer on this channel now (it may have just changed, or a release
/// was withdrawn): what was found before isn't for this install anymore.
pub(super) fn nothing_newer() {
    mark_checked();
    if found().take().is_some() {
        toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
        core_host::host().hub.update(|_| Changes::UPDATE);
    }
}

/// When the update feed last answered, in Unix seconds; 0 if it never has.
pub fn last_checked() -> u64 {
    let known = LAST_CHECKED.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let saved = std::fs::read_to_string(core_host::host().data_dir.join(LAST_CHECKED_FILE))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0);
    LAST_CHECKED.store(saved, Ordering::Relaxed);
    saved
}

pub(super) fn mark_checked() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    LAST_CHECKED.store(now, Ordering::Relaxed);
    if let Err(e) = std::fs::write(core_host::host().data_dir.join(LAST_CHECKED_FILE), now.to_string()) {
        tracing::debug!(error = %e, "couldn't keep the update check's time");
    }
    core_host::host().hub.update(|_| Changes::UPDATE);
}

fn announce(update: &Update) {
    toast::show(toast::Toast {
        device: TOAST_GROUP.into(),
        key: AVAILABLE_TOAST_KEY.into(),
        title: tr!("Updater", "NectarLink %1 is available", title(update)),
        body: tr!("Updater", "Update now, or later from Settings."),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_UPDATE.into(), tr!("Updater", "Update"))],
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// Nobody has used the PC for a while, and nothing is going on that an update
/// would cut off: what quitting would ask about ([`crate::quit::gather`]), a
/// screen or webcam still starting, or a call.
pub(super) fn quiet() -> bool {
    // Where the desktop can't say, a locked PC is one nobody uses.
    let in_use = crate::platform::input::user_active_within_ms(QUIET_FOR.as_millis() as u32)
        .unwrap_or_else(|| !crate::platform::session_locked());
    if in_use {
        return false;
    }
    // The mouse may be at work on a device beside this PC, and the system needn't count that as input.
    // Not `input_share`: a phone that used Control PC once stays the one there until it disconnects.
    #[cfg(any(windows, target_os = "macos"))]
    if crate::platform::pointer_hooks::has_the_mouse() {
        return false;
    }
    // The update closes every copy on the PC, and the above speaks for this
    // account only: another one may be in the middle of something.
    #[cfg(windows)]
    if crate::platform::programs::runs_in_another_session(APP_EXE) {
        return false;
    }
    let mirroring = crate::mirror::windows().iter().any(|(_, shown)| {
        matches!(shown.phase, crate::mirror::Phase::Asking | crate::mirror::Phase::Showing)
    });
    let calling = crate::calls::active_or_ringing(None).is_some();
    let webcam = !matches!(crate::webcam::phase(), crate::webcam::Phase::Idle);
    !(mirroring || calling || webcam || crate::pc_mirror::is_active())
        && crate::quit::gather(false).is_empty()
}

/// Whether setup registered [`TASK`] on this PC, with an updater that starts. Windows says it
/// started the task even when it can't start the program.
#[cfg(windows)]
pub(super) fn task_registered() -> bool {
    use nectarlink_update::installed::{registered_updater, works};
    nectarlink_update::tasks::exists(TASK) && registered_updater().is_some_and(|updater| works(&updater))
}

#[cfg(not(windows))]
pub(super) fn task_registered() -> bool {
    false
}
