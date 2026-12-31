// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// How long a fetch of sharper icons waits for more of them to be needed, so
/// what comes on screen together is asked for together.
const ICON_COALESCE: Duration = Duration::from_millis(25);
/// The wait after a request for icons failed.
const ICON_RETRY: Duration = Duration::from_millis(200);

/// Package names of recent apps on `device` (apps opened from this PC first,
/// followed by apps with active or recent notifications), most recent first.
pub fn recent_apps(device: &DeviceId) -> Vec<String> {
    let saved = state(|s| s.saved.recent.get(&device.to_string()).cloned().unwrap_or_default());
    let (notif_pkgs, hist_pkgs) = core_host::host().hub.read(|s| {
        let active: Vec<String> = s
            .notifications
            .iter()
            .filter(|n| &n.device == device && !n.notification.app.is_empty())
            .map(|n| n.notification.app.clone())
            .collect();
        let history: Vec<String> = s
            .history
            .iter()
            .filter(|h| &h.device == device && !h.notification.app.is_empty())
            .map(|h| h.notification.app.clone())
            .collect();
        (active, history)
    });
    merge_recent_apps(&saved, notif_pkgs, hist_pkgs)
}

pub(crate) fn merge_recent_apps(
    saved: &[String],
    active_notif_pkgs: impl IntoIterator<Item = String>,
    history_pkgs: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut out = Vec::with_capacity(12);
    for pkg in saved.iter().cloned().chain(active_notif_pkgs).chain(history_pkgs) {
        if !pkg.is_empty() && !out.contains(&pkg) {
            out.push(pkg);
            if out.len() >= 12 {
                break;
            }
        }
    }
    out
}

pub(super) fn record_recent(s: &mut State, device: &DeviceId, pkg: &str) {
    // The phone's desktop is no app of its list.
    if pkg == nectarlink_core::MIRROR_DESKTOP_APP {
        return;
    }
    let list = s.saved.recent.entry(device.to_string()).or_default();
    list.retain(|p| p != pkg);
    list.insert(0, pkg.to_owned());
    list.truncate(12);
    s.saved.save();
}

/// A phone's apps that open in windows, as last loaded.
pub fn apps(device: &DeviceId) -> Option<Apps> {
    state(|s| s.apps.get(device).cloned())
}

/// Monotonic version of the cached per-phone app lists.
pub fn apps_version() -> u64 {
    state(|s| s.apps.version())
}

/// Returns `(apps_version, apps(device))` atomically under the mirror state lock.
pub fn apps_with_version(device: &DeviceId) -> (u64, Option<Apps>) {
    state(|s| (s.apps.version(), s.apps.get(device).cloned()))
}

/// Up to 6 enabled apps matching `recent_pkgs` in order from `device`'s
/// cached app list, without cloning the full list.
pub fn recent_app_entries(device: &DeviceId, recent_pkgs: &[String]) -> Vec<App> {
    if recent_pkgs.is_empty() {
        return Vec::new();
    }
    state(|s| match s.apps.get(device) {
        Some(Apps::Ready(apps)) => recent_pkgs
            .iter()
            .filter_map(|key| apps.iter().find(|a| !a.off && a.key() == *key))
            .take(6)
            .cloned()
            .collect(),
        _ => Vec::new(),
    })
}

/// Monotonic version of the phones' sharper app icons.
pub fn icons_version() -> u64 {
    state(|s| s.icons_version)
}

/// `device`'s kept sharper icons with `icons_version()`, read atomically under
/// the mirror state lock.
pub fn hd_icons_with_version(device: &DeviceId) -> (u64, HashMap<String, PathBuf>) {
    state(|s| (s.icons_version, s.app_icons.get(device).map(|i| i.have().clone()).unwrap_or_default()))
}

pub fn hd_icon(device: &DeviceId, key: &str) -> Option<PathBuf> {
    state(|s| s.hd_icon(device, key).cloned())
}

/// Fetches the sharper icon of an app on screen if it isn't kept. Reads no
/// file, so the window thread may call it for every app it draws.
pub fn need_app_icon(device: DeviceId, key: String) {
    if let Some(generation) = state(|s| s.app_icons.entry(device).or_default().need(key)) {
        pump_app_icons(device, generation);
    }
}

fn pump_app_icons(device: DeviceId, generation: u64) {
    let Some(node) = core_host::node() else {
        state(|s| {
            if let Some(icons) = s.app_icons.get_mut(&device) {
                icons.mark_disabled(generation);
            }
        });
        return;
    };
    let data_dir = core_host::host().data_dir.clone();
    core_host::spawn(async move {
        loop {
            tokio::time::sleep(ICON_COALESCE).await;
            let next = state(|s| {
                s.app_icons.get_mut(&device)?.next_batch(generation, nectarlink_core::MIRROR_MAX_ICON_BATCH)
            });
            let Some(batch) = next else { break };
            let asked: Vec<AppIconKey> = batch
                .iter()
                .filter_map(|key| nectarlink_core::parse_app_key(key))
                .map(|(pkg, user_id)| AppIconKey { pkg: pkg.to_owned(), user_id })
                .collect();
            let icons = match node.mirror_app_icons(device, asked).await {
                Ok(icons) => icons,
                // Asking again changes nothing until the phone's next list.
                Err(
                    e @ (Error::Unsupported
                    | Error::Denied
                    | Error::PhoneAway
                    | Error::Offline
                    | Error::NotPaired),
                ) => {
                    tracing::debug!(error = %e, "not fetching app icons");
                    state(|s| {
                        if let Some(icons) = s.app_icons.get_mut(&device) {
                            icons.mark_disabled(generation);
                        }
                    });
                    break;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't fetch app icons");
                    let goes_on = state(|s| {
                        s.app_icons.get_mut(&device).is_some_and(|i| i.fail_transient(generation, batch))
                    });
                    if !goes_on {
                        break;
                    }
                    tokio::time::sleep(ICON_RETRY).await;
                    continue;
                }
            };
            let dir = data_dir.clone();
            let saved = tokio::task::spawn_blocking(move || save_app_icons(&dir, &device, icons))
                .await
                .unwrap_or_default();
            let finished = state(|s| {
                let (changed, goes_on) =
                    s.app_icons.get_mut(&device)?.finish_batch(generation, &batch, saved);
                if changed {
                    s.icons_changed();
                }
                Some((changed, goes_on))
            });
            let Some((changed, goes_on)) = finished else {
                // The phone was forgotten while they were saved: leave nothing behind.
                let dir = data_dir.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    crate::app_icons::remove_device(&dir, &device.to_string());
                })
                .await;
                break;
            };
            if changed {
                core_host::host().hub.changed(Changes::MIRROR);
            }
            if !goes_on {
                break;
            }
        }
    });
}

/// Saves the icons that carry a revision (without one, a stale icon couldn't
/// be told from a newer one): key, revision and file of each.
pub(super) fn save_app_icons(
    data_dir: &Path,
    device: &DeviceId,
    icons: Vec<PhoneAppIcon>,
) -> Vec<(String, String, PathBuf)> {
    let name = device.to_string();
    icons
        .into_iter()
        .filter_map(|icon| {
            let (rev, png) = (icon.rev?, icon.png?);
            let key = nectarlink_core::app_key(&icon.pkg, icon.user_id);
            let path = crate::app_icons::save(data_dir, &name, &key, &rev, &png)?;
            crate::app_shortcuts::refresh_menu_icon(data_dir, *device, &key, &path);
            Some((key, rev, path))
        })
        .collect()
}

fn icon_revs(apps: &[App]) -> HashMap<String, String> {
    apps.iter().filter_map(|a| Some((a.key(), a.icon_rev.clone()?))).collect()
}

/// Loads (or reloads) a phone's apps, with their icons. A list already
/// loaded (this run, or saved by an earlier one) shows at once and stays up
/// while the phone sends a fresh one: only the first load ever waits.
pub fn load_apps(device: DeviceId) {
    let data_dir = core_host::host().data_dir.clone();
    let ready = |s: &State| matches!(s.apps.get(&device), Some(Apps::Ready(_)));
    // The revisions of a saved list that's shown, to find its sharper icons.
    let mut saved_revs = None;
    let shown = state(|s| ready(s)) || {
        // Read without the lock, which every picture and key press needs.
        let saved = saved_apps(&data_dir, &device).map(|mut saved| {
            // Saved by a version that kept the phone's order.
            sort_apps(&mut saved);
            saved
        });
        state(|s| {
            if ready(s) {
                return true;
            }
            let found = saved.is_some();
            saved_revs = saved.as_deref().map(icon_revs);
            s.apps.insert(device, saved.map_or(Apps::Loading, Apps::Ready));
            found
        })
    };
    core_host::host().hub.changed(Changes::MIRROR);
    let node = core_host::node();
    // Turned-off apps too where the PC may turn them on again (#762).
    let with_off = core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("mirroring.app_manage"))
            == Some(nectarlink_core::FeatureState::Available)
    });
    core_host::spawn(async move {
        // Before the phone is asked, so its list can't be overtaken by the saved one.
        if let Some(revs) = saved_revs {
            let dir = crate::app_icons::device_dir(&data_dir, &device.to_string());
            let (revs, have) = tokio::task::spawn_blocking(move || {
                let have = crate::app_icons::scan(&dir, &revs, false);
                (revs, have)
            })
            .await
            .unwrap_or_default();
            let changed = state(|s| {
                let changed = s.app_icons.entry(device).or_default().apply_saved(revs, have);
                if changed {
                    s.icons_changed();
                }
                changed
            });
            if changed {
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        let Some(node) = node else { return };
        let started = Instant::now();
        let mut live_icons = None;
        let listed =
            if with_off { node.mirror_apps_with_off(device).await } else { node.mirror_apps(device).await };
        let loaded = match listed {
            Ok(apps) => {
                let (apps, revs, have, in_menu) = tokio::task::spawn_blocking(move || {
                    let mut apps: Vec<App> = apps
                        .into_iter()
                        .map(|a| {
                            let user_id = a.user_id.filter(|&u| u > 0);
                            let profile_kind = user_id.and(a.profile_kind);
                            let key = nectarlink_core::app_key(&a.pkg, user_id);
                            App {
                                icon: a.icon.and_then(|png| crate::icons::save(&data_dir, &key, &png).ok()),
                                icon_rev: a.icon_rev,
                                pkg: a.pkg,
                                label: a.label,
                                off: a.off && user_id.is_none(),
                                user_id,
                                profile_kind,
                            }
                        })
                        .collect();
                    sort_apps(&mut apps);
                    save_apps(&data_dir, &device, &apps);
                    let revs = icon_revs(&apps);
                    let dir = crate::app_icons::device_dir(&data_dir, &device.to_string());
                    // An empty list is no reason to throw every icon away.
                    let have = crate::app_icons::scan(&dir, &revs, !apps.is_empty());
                    let in_menu: Vec<String> = crate::app_shortcuts::menu_icon_keys(&data_dir, device)
                        .into_iter()
                        .filter(|key| revs.contains_key(key))
                        .collect();
                    for key in &in_menu {
                        if let Some(png) = have.get(key) {
                            crate::app_shortcuts::refresh_menu_icon(&data_dir, device, key, png);
                        }
                    }
                    (apps, revs, have, in_menu)
                })
                .await
                .unwrap_or_default();
                live_icons = Some((revs, have, in_menu));
                // Counts only: which apps a phone has is its user's business.
                tracing::info!(
                    apps = apps.len(),
                    off = apps.iter().filter(|a| a.off).count(),
                    ms = started.elapsed().as_millis() as u64,
                    "loaded a phone's apps"
                );
                Apps::Ready(apps)
            }
            // A list on screen stays: it is a moment old, not wrong.
            Err(e) if shown => {
                tracing::info!(error = %e, "can't refresh a phone's apps; keeping the last list");
                return;
            }
            Err(Error::Unsupported) => Apps::Failed(tr!(
                "Mirror",
                "Set up Wireless debugging in NectarLink on the phone to open its apps here."
            )),
            Err(e) => Apps::Failed(describe(&e)),
        };
        let supported = node.peer_offers(device, nectarlink_protocol::capabilities::MIRROR_APPS_ICONS);
        let fetch = state(|s| {
            s.apps.insert(device, loaded);
            let (revs, have, in_menu) = live_icons?;
            let icons = s.app_icons.entry(device).or_default();
            let (changed, mut fetch) = icons.apply_live(revs, have, supported);
            // The app menu shows these whether or not a page draws them.
            for key in in_menu {
                if let Some(generation) = icons.need(key) {
                    fetch = Some(generation);
                }
            }
            if changed {
                s.icons_changed();
            }
            fetch
        });
        core_host::host().hub.changed(Changes::MIRROR);
        if let Some(generation) = fetch {
            pump_app_icons(device, generation);
        }
    });
}

/// Monotonic version of the cached per-phone full app lists.
pub fn all_apps_version() -> u64 {
    state(|s| s.all_apps.version())
}

/// Every app of a phone's main user, as last loaded (#762), with
/// `all_apps_version()`, read atomically under the mirror state lock.
pub fn all_apps_with_version(device: &DeviceId) -> (u64, Option<AllApps>) {
    state(|s| (s.all_apps.version(), s.all_apps.get(device).cloned()))
}

/// Loads (or reloads) every app of a phone's main user, for System apps
/// (#762): preinstalled ones and ones without an icon too, turned off and
/// removed ones. Icons come from the usual list, saved already; the rest
/// show their initial. A list on screen stays while a fresh one comes.
pub fn load_all_apps(device: DeviceId) {
    let shown = state(|s| match s.all_apps.get(&device) {
        Some(AllApps::Ready(_)) => true,
        _ => {
            s.all_apps.insert(device, AllApps::Loading);
            false
        }
    });
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    let data_dir = core_host::host().data_dir.clone();
    core_host::spawn(async move {
        let started = Instant::now();
        let loaded = match node.mirror_all_apps(device).await {
            Ok(apps) => {
                let apps = tokio::task::spawn_blocking(move || listed_apps(&data_dir, apps))
                    .await
                    .unwrap_or_default();
                // Counts only: which apps a phone has is its user's business.
                tracing::info!(
                    apps = apps.len(),
                    system = apps.iter().filter(|a| a.system).count(),
                    removed = apps.iter().filter(|a| a.removed).count(),
                    ms = started.elapsed().as_millis() as u64,
                    "loaded every app of a phone"
                );
                AllApps::Ready(apps)
            }
            Err(e) if shown => {
                tracing::info!(error = %e, "can't refresh a phone's full app list; keeping the last one");
                return;
            }
            Err(Error::Unsupported) => AllApps::Failed(tr!(
                "Apps",
                "To see all apps here, update NectarLink on the phone and start Elevated."
            )),
            Err(e) => AllApps::Failed(describe(&e)),
        };
        state(|s| s.all_apps.insert(device, loaded));
        core_host::host().hub.changed(Changes::MIRROR);
    });
}

/// Reloads what shows of a phone's apps after one of them changed (turned
/// off or on, removed, restored, uninstalled): the usual list, and the full
/// one where System apps loaded it.
pub fn reload_apps_after_change(device: DeviceId) {
    load_apps(device);
    if state(|s| s.all_apps.contains_key(&device)) {
        load_all_apps(device);
    }
}

/// A phone's full list as the Apps page shows it: main-user apps, by name,
/// each with the icon the usual list saved for it.
pub(super) fn listed_apps(data_dir: &Path, apps: Vec<nectarlink_core::PhoneApp>) -> Vec<ListedApp> {
    let mut listed: Vec<ListedApp> = apps
        .into_iter()
        .filter(|a| a.user_id.is_none_or(|u| u == 0) && nectarlink_core::is_package_name(&a.pkg))
        .map(|a| ListedApp {
            app: App {
                icon: crate::icons::existing(data_dir, &nectarlink_core::app_key(&a.pkg, None)),
                icon_rev: None,
                label: if a.label.trim().is_empty() { a.pkg.clone() } else { a.label },
                pkg: a.pkg,
                user_id: None,
                profile_kind: None,
                // A removed app is neither on nor off: it isn't there.
                off: a.off && !a.removed,
            },
            system: a.system,
            removed: a.removed,
            no_launcher: a.no_launcher,
        })
        .collect();
    listed.sort_by_cached_key(|a| (crate::search::sort_key(&a.app.label), a.app.pkg.clone()));
    listed
}

/// Puts a phone's apps in name order, Chinese names by their pinyin among
/// the others (微信 under W), the way the phone's launcher lists them; the
/// phone itself sends them in code point order, which leaves Chinese names
/// in no order a reader can follow (#857). An app and its clone keep the
/// main profile first.
pub(super) fn sort_apps(apps: &mut [App]) {
    apps.sort_by_cached_key(|a| (crate::search::sort_key(&a.label), a.user_id.unwrap_or(0)));
}

/// Whether a clone's name already tells it from the app itself: the one given
/// on the phone, or its number (#1513).
pub fn told_apart(app: &App, apps: &[App]) -> bool {
    app.user_id.is_some()
        && apps.iter().any(|a| a.user_id.is_none() && a.pkg == app.pkg && a.label != app.label)
}

pub(super) fn saved_apps_path(data_dir: &Path, device: &DeviceId) -> PathBuf {
    data_dir.join("cache").join("apps").join(format!("{device}.json"))
}

/// Deletes the app list and icons of a phone that isn't paired any more, and
/// what its app windows were like.
pub fn forget_apps(device: DeviceId) {
    let data_dir = &core_host::host().data_dir;
    let _ = std::fs::remove_file(saved_apps_path(data_dir, &device));
    state(|s| {
        // Before the files go, so a fetch still saving sees the phone is gone.
        s.forget_hd_icons(&device);
        if s.saved.forget(&device) {
            s.saved.save();
        }
    });
    crate::app_icons::remove_device(data_dir, &device.to_string());
    crate::app_shortcuts::remove_device_menu_icons(data_dir, device);
}

/// Goes on with what's kept for the windows of `old`, paired again as `new`.
pub fn move_windows(old: DeviceId, new: DeviceId) -> bool {
    state(|s| {
        let moved = s.saved.move_device(&old, &new);
        if moved {
            s.saved.save();
        }
        moved
    })
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct SavedApp {
    pub(super) pkg: String,
    pub(super) label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) user_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) profile_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) icon_rev: Option<String>,
}

/// What a phone calls `app_key`, as its saved app list says.
pub fn saved_label(data_dir: &Path, device: &DeviceId, app_key: &str) -> Option<String> {
    saved_apps(data_dir, device)?.into_iter().find(|a| a.key() == app_key).map(|a| a.label)
}

/// Known secondary profile kind (`"work"` or `"clone"`) for a cached app key.
pub fn app_profile_kind(device: &DeviceId, app_key: &str) -> Option<String> {
    state(|s| match s.apps.get(device) {
        Some(Apps::Ready(list)) => {
            list.iter().find(|a| a.key() == app_key).and_then(|a| a.profile_kind.clone())
        }
        _ => None,
    })
}

/// The phone's apps as an earlier run saved them, with the icons it kept.
pub(super) fn saved_apps(data_dir: &Path, device: &DeviceId) -> Option<Vec<App>> {
    let bytes = std::fs::read(saved_apps_path(data_dir, device)).ok()?;
    let saved: Vec<SavedApp> = serde_json::from_slice(&bytes).ok()?;
    let apps: Vec<App> = saved
        .into_iter()
        .filter(|a| nectarlink_core::is_package_name(&a.pkg))
        .filter_map(|a| {
            let user_id = match a.user_id {
                None | Some(0) => None,
                Some(u) if u <= nectarlink_core::MIRROR_MAX_APP_USER => Some(u),
                Some(_) => return None,
            };
            let profile_kind = match (user_id, a.profile_kind.as_deref()) {
                (Some(_), Some("work")) => Some("work".to_owned()),
                (Some(_), Some("clone")) => Some("clone".to_owned()),
                _ => None,
            };
            let key = nectarlink_core::app_key(&a.pkg, user_id);
            Some(App {
                icon: crate::icons::existing(data_dir, &key),
                icon_rev: a.icon_rev.filter(|rev| nectarlink_core::is_icon_rev(rev)),
                pkg: a.pkg,
                label: a.label,
                user_id,
                profile_kind,
                off: false,
            })
        })
        .collect();
    (!apps.is_empty()).then_some(apps)
}

/// Keeps the apps that open for the next run; turned-off ones live only as
/// long as the list on screen (#762).
pub(super) fn save_apps(data_dir: &Path, device: &DeviceId, apps: &[App]) {
    let path = saved_apps_path(data_dir, device);
    let saved: Vec<SavedApp> = apps
        .iter()
        .filter(|a| !a.off)
        .map(|a| SavedApp {
            pkg: a.pkg.clone(),
            label: a.label.clone(),
            user_id: a.user_id,
            profile_kind: a.profile_kind.clone(),
            icon_rev: a.icon_rev.clone(),
        })
        .collect();
    let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&saved).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, &path)
    });
    if let Err(e) = written {
        tracing::warn!(error = %e, "can't save a phone's apps");
    }
}

/// Returns cached `(app_key, label, profile_kind)` tuples for `device`
/// synchronously (0 ms) for the Command Palette, placing recently mirrored apps
/// first and triggering a background app list load if not yet cached.
pub fn palette_apps(device: DeviceId) -> Vec<(String, String, Option<String>)> {
    let recent = recent_apps(&device);
    let current = apps(&device);
    let (app_names, can_load) = core_host::host().hub.read(|s| {
        let online = s
            .devices
            .iter()
            .any(|d| d.id == device && matches!(d.link, nectarlink_core::LinkState::Online { .. }));
        let avail = s.matrices.get(&device).and_then(|m| m.state("mirroring.app_windows"))
            == Some(nectarlink_core::FeatureState::Available);
        (s.app_names.clone(), online && avail)
    });

    if current.is_none() && can_load {
        load_apps(device);
    }

    // Turned-off apps don't open (#762).
    let (ready_list, off_keys): (Vec<App>, std::collections::HashSet<String>) = match current {
        Some(Apps::Ready(list)) => {
            let off = list.iter().filter(|a| a.off).map(App::key).collect();
            (list.into_iter().filter(|a| !a.off).collect(), off)
        }
        _ => (Vec::new(), std::collections::HashSet::new()),
    };

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();

    for key in &recent {
        let key_trim = key.trim();
        if key_trim.is_empty() || off_keys.contains(key_trim) {
            continue;
        }
        let raw_pkg = nectarlink_core::parse_app_key(key_trim).map_or(key_trim, |(pkg, _)| pkg);
        let matched = ready_list.iter().find(|a| a.key() == key_trim);
        let label = matched
            .map(|a| a.label.clone())
            .or_else(|| app_names.get(raw_pkg).cloned())
            .unwrap_or_else(|| raw_pkg.rsplit('.').next().unwrap_or(raw_pkg).to_owned());
        let profile_kind = matched.and_then(|a| a.profile_kind.clone()).or_else(|| {
            nectarlink_core::parse_app_key(key_trim).and_then(|(_, u)| u.map(|_| "clone".to_owned()))
        });
        if !label.trim().is_empty() && seen.insert(key_trim.to_owned()) {
            out.push((key_trim.to_owned(), label, profile_kind));
        }
    }

    for a in ready_list {
        let key = a.key();
        let label_trim = a.label.trim();
        if !key.trim().is_empty() && !label_trim.is_empty() && seen.insert(key.clone()) {
            out.push((key, label_trim.to_owned(), a.profile_kind));
        }
    }

    for (pkg, label) in app_names {
        let pkg_trim = pkg.trim();
        let label_trim = label.trim();
        if !pkg_trim.is_empty() && !label_trim.is_empty() && seen.insert(pkg_trim.to_owned()) {
            out.push((pkg_trim.to_owned(), label_trim.to_owned(), None));
        }
    }

    out
}
