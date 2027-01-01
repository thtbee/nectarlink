// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A group of a phone's apps, opened together in windows of their own (#1085):
//! from the Apps page, and from a Deck tile, on this PC or on a phone.

use nectarlink_core::FeatureState;

use super::*;
use crate::settings::AppGroup;

/// The groups opening now: pressed again meanwhile, one isn't started twice.
static OPENING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// How often a window that opens is looked at, and for how long at most: past
/// that it has ended by itself ([`APP_START_TIMEOUT`]).
const LOOK_EVERY: Duration = Duration::from_millis(100);
const OPEN_WITHIN: Duration = Duration::from_secs(20);

/// Opens the apps of the group `id`, one after another. What's wrong, if nothing can open.
pub fn open_group(id: &str) -> Result<(), String> {
    let group = crate::settings::app_group(id)
        .ok_or_else(|| tr!("Mirror", "This app group isn't there any more."))?;
    let device: DeviceId =
        group.device.parse().map_err(|_| tr!("Mirror", "This app group isn't there any more."))?;
    let (online, opens) = core_host::host().hub.read(|s| {
        let online = s.device(&device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
        let state = s.matrices.get(&device).and_then(|m| m.state("mirroring.app_windows"));
        (online, matches!(state, Some(FeatureState::Available | FeatureState::Partial { .. })))
    });
    if !online {
        return Err(tr!("Mirror", "The phone isn't connected."));
    }
    if !opens {
        return Err(tr!(
            "Mirror",
            "Set up Wireless debugging in NectarLink on the phone to open its apps here."
        ));
    }
    let apps = to_open(&group, known_apps(&device).as_deref());
    if apps.is_empty() {
        return Err(tr!("Mirror", "None of this group's apps can open on the phone now."));
    }
    if !opening(|all| all.insert(group.id.clone())) {
        return Ok(());
    }
    core_host::spawn(async move {
        open_in_turn(device, apps).await;
        opening(|all| all.remove(&group.id));
    });
    Ok(())
}

fn opening<T>(f: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    f(OPENING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new))
}

/// The phone's apps as it listed them, now or in an earlier run; `None` when it never did.
fn known_apps(device: &DeviceId) -> Option<Vec<App>> {
    match apps(device) {
        Some(Apps::Ready(list)) => Some(list),
        _ => saved_apps(&core_host::host().data_dir, device),
    }
}

/// The group's apps to open, as (key, name), in its order: not one the phone
/// hasn't any more or has turned off.
pub(super) fn to_open(group: &AppGroup, known: Option<&[App]>) -> Vec<(String, String)> {
    group
        .apps
        .iter()
        .filter_map(|key| match known {
            None => Some((key.clone(), key.clone())),
            Some(list) => {
                list.iter().find(|a| !a.off && a.key() == *key).map(|a| (key.clone(), a.label.clone()))
            }
        })
        .collect()
}

/// Opens `apps` one at a time, each once the one before shows, so the phone never
/// starts ten at once. When the very first can't open, the phone said no or can't
/// now, and its window says so: the others aren't asked for.
async fn open_in_turn(device: DeviceId, apps: Vec<(String, String)>) {
    let mut shown = false;
    for (key, label) in apps {
        start_app(device, key.clone(), label);
        let until = tokio::time::Instant::now() + OPEN_WITHIN;
        let phase = loop {
            let phase = app_phase(&device, &key);
            if phase != Some(Phase::Asking) || tokio::time::Instant::now() >= until {
                break phase;
            }
            tokio::time::sleep(LOOK_EVERY).await;
        };
        match phase {
            Some(Phase::Showing) => shown = true,
            Some(Phase::Ended(_)) if !shown => return,
            _ => {}
        }
    }
}

/// Where the window of the app `key` stands (`None`: closed).
fn app_phase(device: &DeviceId, key: &str) -> Option<Phase> {
    state(|s| {
        s.windows
            .iter()
            .find(|(w, shown)| w.device == *device && shown.pkg.as_deref() == Some(key))
            .map(|(_, shown)| shown.phase.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(pkg: &str, label: &str, user_id: Option<u32>, off: bool) -> App {
        App {
            pkg: pkg.into(),
            label: label.into(),
            icon: None,
            icon_rev: None,
            user_id,
            profile_kind: None,
            off,
        }
    }

    #[test]
    fn a_group_opens_the_apps_the_phone_has_in_its_own_order() {
        let group = AppGroup {
            id: "updates".into(),
            device: "abc".into(),
            name: "Updates".into(),
            apps: ["com.b", "com.gone", "com.a.10", "com.off", "com.a"].map(str::to_owned).to_vec(),
        };
        let phone = [
            app("com.a", "Alpha", None, false),
            app("com.a", "Alpha at work", Some(10), false),
            app("com.b", "Beta", None, false),
            app("com.off", "Off", None, true),
        ];
        let names: Vec<_> = to_open(&group, Some(&phone)).into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["Beta", "Alpha at work", "Alpha"]);
        // The phone never listed its apps here: it says itself what it hasn't.
        assert_eq!(to_open(&group, None).len(), 5);
        assert!(to_open(&group, Some(&[])).is_empty());
    }
}
