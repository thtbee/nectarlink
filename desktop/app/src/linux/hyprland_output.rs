// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A monitor of its own for a phone or tablet on Hyprland (#1908), whose portal
//! makes none: Hyprland makes one that exists only as a picture, and takes it
//! away again (`hyprctl output create headless`, `output remove`).
//!
//! There's one at a time, always called [`NAME`]. Nothing else is ever removed:
//! it goes by that name, and Hyprland itself refuses to remove a real one. One
//! that NectarLink left behind when it was ended goes at the next start.

use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{
    hyprland::{self, Api, accepted, api, hyprctl},
    input::output_pointer::{self, Output},
};

/// What it's called in Hyprland, and in the list of the sharing dialog.
const NAME: &str = "NectarLink";
/// The first version whose own source was read for this: it takes a name for the new
/// monitor. One that didn't would leave a monitor nobody finds again.
const SINCE: (u32, u32) = (0, 45);
/// How long Hyprland may take to have it, or to change its size.
const THERE_WITHIN: Duration = Duration::from_secs(3);
/// The portal hears of it from Hyprland too, and has to know it before it's asked.
const PORTAL_HEARS: Duration = Duration::from_millis(400);

/// Whether a phone has it now. Locked while it's made, changed or removed.
static IN_USE: Mutex<bool> = Mutex::new(false);

fn in_use() -> MutexGuard<'static, bool> {
    IN_USE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The monitor, there until this is dropped.
pub(crate) struct OwnOutput {
    /// What the desktop calls it ([`Output::global`]).
    pub(crate) global: u32,
}

impl OwnOutput {
    /// Makes it, `size` pixels large. `None` where Hyprland wouldn't, or is too old.
    /// Takes a moment: not for a thread that others wait for.
    pub(crate) fn make(size: (u32, u32)) -> Option<OwnOutput> {
        let mut in_use = in_use();
        let version = hyprctl(&["-j", "version"]).as_deref().and_then(hyprland::parse_version);
        if *in_use || version.is_none_or(|version| version < SINCE) {
            tracing::info!(?version, in_use = *in_use, "Hyprland makes no monitor for the phone");
            return None;
        }
        // One from before, which wouldn't be this size.
        remove_if_there();
        let outputs = without_own()?;
        let size = unlike_others(size, &outputs);
        set_rule(size)?;
        let answer = hyprctl(&["output", "create", "headless", NAME])?;
        if !accepted(&answer) {
            tracing::warn!(answer = answer.trim(), "Hyprland made no monitor for the phone");
            return None;
        }
        *in_use = true;
        // From here on it's removed, whatever comes.
        let mut own = OwnOutput { global: 0 };
        drop(in_use);
        let Some(there) = wait_for(|output| output.pixels == Some(size)) else {
            tracing::warn!(?size, "the monitor for the phone isn't there, or has another size");
            return None;
        };
        own.global = there.global;
        std::thread::sleep(PORTAL_HEARS);
        tracing::info!(?size, "Hyprland made a monitor for the phone");
        Some(own)
    }
}

impl Drop for OwnOutput {
    fn drop(&mut self) {
        let mut in_use = in_use();
        remove();
        *in_use = false;
    }
}

/// Gives it another size, as when the phone turned. The size it has after that; `None`
/// without one.
pub(crate) fn fit(size: (u32, u32)) -> Option<(u32, u32)> {
    let in_use = in_use();
    if !*in_use {
        return None;
    }
    let outputs = output_pointer::outputs();
    let now = outputs.iter().find(|output| is_own(output))?.pixels;
    let size = unlike_others(size, &outputs);
    if now == Some(size) {
        return now;
    }
    set_rule(size)?;
    wait_for(|output| output.pixels == Some(size)).map_or(now, |output| output.pixels)
}

/// The app starts: one that was left behind when it was ended goes.
pub(crate) fn clean_up() {
    if !hyprland::session() {
        return;
    }
    nectarlink_core::threads::spawn("hyprland-output", || {
        let in_use = in_use();
        // A phone may have been quicker.
        if !*in_use {
            remove_if_there();
        }
    });
}

/// The app ends: a phone's monitor goes with it.
pub(crate) fn shutdown() {
    // One that's being made or changed takes seconds; it goes at the next start then.
    if let Ok(mut in_use) = IN_USE.try_lock()
        && std::mem::take(&mut *in_use)
    {
        remove();
    }
}

fn is_own(output: &Output) -> bool {
    output.name.as_deref() == Some(NAME)
}

fn wait_for(ready: impl Fn(&Output) -> bool) -> Option<Output> {
    let from = Instant::now();
    loop {
        let found = output_pointer::outputs().into_iter().find(|output| is_own(output) && ready(output));
        if found.is_some() || from.elapsed() >= THERE_WITHIN {
            return found;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The monitors once the one before is gone from them too: it could be taken for the new one.
fn without_own() -> Option<Vec<Output>> {
    let from = Instant::now();
    loop {
        let outputs = output_pointer::outputs();
        if outputs.is_empty() || from.elapsed() >= THERE_WITHIN {
            return None;
        }
        if !outputs.iter().any(is_own) {
            return Some(outputs);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn remove_if_there() {
    if hyprctl(&["-j", "monitors", "all"]).is_some_and(|monitors| has_own(&monitors)) {
        remove();
    }
}

fn remove() {
    match hyprctl(&["output", "remove", NAME]) {
        Some(answer) if accepted(&answer) => tracing::info!("the monitor for the phone is gone"),
        answer => tracing::warn!(?answer, "Hyprland didn't remove the monitor for the phone"),
    }
}

/// Whether there's one of that name in `hyprctl -j monitors all`.
fn has_own(monitors_json: &str) -> bool {
    let monitors: Value = serde_json::from_str(monitors_json).unwrap_or_default();
    monitors.as_array().is_some_and(|all| all.iter().any(|monitor| monitor["name"].as_str() == Some(NAME)))
}

/// `size`, or a little less high where a monitor of the user's has the same: an older
/// portal says nothing but the size of what was chosen.
fn unlike_others((width, height): (u32, u32), outputs: &[Output]) -> (u32, u32) {
    let taken = |height: u32| {
        outputs
            .iter()
            .filter(|output| !is_own(output))
            .any(|output| output.pixels == Some((width, height)) || output.pixels == Some((height, width)))
    };
    // Video has even sides. There are fewer monitors than that.
    let height = (0..32).map(|less| height.saturating_sub(2 * less)).find(|&height| !taken(height));
    (width, height.unwrap_or_default())
}

/// Tells Hyprland the size to have it at, on the right of the others.
fn set_rule(size: (u32, u32)) -> Option<()> {
    let args = rule(api()?, size);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let answer = hyprctl(&args)?;
    if !accepted(&answer) {
        tracing::warn!(answer = answer.trim(), "Hyprland refused the size of the phone's monitor");
        return None;
    }
    Some(())
}

/// The `hyprctl` arguments for that.
fn rule(api: Api, (width, height): (u32, u32)) -> Vec<String> {
    match api {
        Api::Lua => vec![
            "eval".into(),
            format!(
                "hl.monitor({{ output = '{NAME}', mode = '{width}x{height}@60', position = 'auto', scale = '1' }})"
            ),
        ],
        Api::Dispatch | Api::Classic => {
            vec!["keyword".into(), "monitor".into(), format!("{NAME},{width}x{height}@60,auto,1")]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, pixels: (u32, u32)) -> Output {
        Output { name: Some(name.into()), pixels: Some(pixels), ..Output::default() }
    }

    #[test]
    fn only_the_monitor_of_that_name_is_ever_removed() {
        assert!(has_own(r#"[{"id":0,"name":"DP-1"},{"id":3,"name":"NectarLink"}]"#));
        for others in [r#"[{"id":0,"name":"DP-1"},{"id":1,"name":"HEADLESS-2"}]"#, "[]", "", "no JSON"] {
            assert!(!has_own(others), "{others}");
        }
    }

    #[test]
    fn its_size_is_no_other_monitors() {
        let outputs = [output("DP-1", (1920, 1080)), output("DP-2", (1078, 1920))];
        assert_eq!(unlike_others((1560, 720), &outputs), (1560, 720));
        // 1080 is taken, and 1078 by one that's upright.
        assert_eq!(unlike_others((1920, 1080), &outputs), (1920, 1076));
        // Its own from before the phone turned doesn't count.
        assert_eq!(unlike_others((720, 1560), &[output(NAME, (720, 1560))]), (720, 1560));
    }

    #[test]
    fn each_hyprland_is_told_the_size_its_own_way() {
        assert_eq!(rule(Api::Classic, (720, 1560)), ["keyword", "monitor", "NectarLink,720x1560@60,auto,1"]);
        assert_eq!(rule(Api::Dispatch, (720, 1560)), rule(Api::Classic, (720, 1560)));
        assert_eq!(
            rule(Api::Lua, (1560, 720)),
            [
                "eval",
                "hl.monitor({ output = 'NectarLink', mode = '1560x720@60', position = 'auto', scale = '1' })"
            ]
        );
    }
}
