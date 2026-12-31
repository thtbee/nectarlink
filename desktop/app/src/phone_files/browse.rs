// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Browsing ----

/// Shows the phone's files: its root the first time, the folder shown again
/// after that.
pub fn open(device: DeviceId) {
    let connected = is_online(device);
    let (fresh, cancelled) = state(|s| {
        s.shown = true;
        if s.device == Some(device) {
            s.connected = connected;
            return (false, Vec::new());
        }
        if let Some(job) = &s.job {
            job.stop.cancel();
        }
        let cancelled: Vec<ThumbKey> = s.active_thumb_keys.drain().map(|(_, k)| k).collect();
        let thumb_revision = s.thumb_revision.wrapping_add(1);
        *s = State {
            device: Some(device),
            generation: s.generation.wrapping_add(1),
            connected,
            shown: true,
            options: Options { query: String::new(), ..s.options.clone() },
            last_job: s.last_job,
            opened: std::mem::take(&mut s.opened),
            thumb_revision,
            ..State::default()
        };
        s.relist();
        (true, cancelled)
    });
    for key in cancelled {
        storage_thumbs::cancel(&key);
    }
    if fresh {
        list(String::new(), false);
    } else {
        reload();
    }
}

/// The Files view left the screen.
pub fn hide() {
    let cancelled = state(|s| {
        s.shown = false;
        s.active_thumb_keys.drain().map(|(_, k)| k).collect::<Vec<_>>()
    });
    for key in cancelled {
        storage_thumbs::cancel(&key);
    }
}

/// Lists a folder of the phone ("" for its root).
pub fn open_folder(path: String) {
    list(path, false);
}

/// Lists the folder shown again, keeping it shown meanwhile.
pub fn refresh() {
    reload();
}

pub(super) fn reload() {
    let (path, quiet) = state(|s| (s.folder.path.clone(), s.folder.status == Status::Ready));
    list(path, quiet);
}

pub(super) fn list(path: String, quiet: bool) {
    let Some((device, generation, visit)) = begin_listing(&path, quiet) else { return };
    changed();
    let Some(node) = core_host::node() else {
        listed(generation, visit, &path, Err(Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let result = node.storage_list(device, path.clone()).await;
        listed(generation, visit, &path, result);
    });
}

/// Shows `path` as being listed: the phone, the generation and the visit
/// its answer is for.
fn begin_listing(path: &str, quiet: bool) -> Option<(DeviceId, u64, u64)> {
    if !nectarlink_core::is_valid_storage_dir_path(path) {
        return None;
    }
    let (result, cancelled) = state(|s| {
        let Some(device) = s.device else { return (None, Vec::new()) };
        s.path_problem.clear();
        s.folder.ask(Instant::now());
        s.navigated(path, quiet);
        let mut cancelled = Vec::new();
        if quiet && s.folder.path == path {
            s.folder.refreshing = true;
        } else {
            if s.folder.path != path {
                s.options.query.clear();
                s.untrashable.clear();
                s.thumbs.clear();
                s.wanted_thumbs.clear();
                cancelled = s.active_thumb_keys.drain().map(|(_, k)| k).collect();
                s.thumb_revision = s.thumb_revision.wrapping_add(1);
            }
            s.folder = Folder {
                status: Status::Loading,
                path: path.to_owned(),
                visit: s.folder.visit,
                asked: s.folder.asked,
                ..Folder::default()
            };
            s.relist();
        }
        (Some((device, s.generation, s.folder.visit)), cancelled)
    });
    for key in cancelled {
        storage_thumbs::cancel(&key);
    }
    result
}

/// Opens a folder typed or pasted in the path bar: "" when it's asked for,
/// or why it can't be a path. The phone is asked first, so a folder it
/// hasn't got leaves the one shown and says so in [`View::path_problem`].
pub fn go_to_path(text: String) -> String {
    let Some(path) = typed_path(&text) else {
        return tr!("PhoneFiles", "That isn't a path on the phone. Try one like /DCIM/Camera.");
    };
    let Some((device, generation, typed, current)) = state(|s| {
        s.path_problem.clear();
        let typed = s.ask_typed();
        Some((s.device?, s.generation, typed, s.folder.path.clone()))
    }) else {
        return String::new();
    };
    changed();
    if path == current {
        reload();
        return String::new();
    }
    let Some(node) = core_host::node() else { return why(&Error::Offline) };
    core_host::spawn(async move {
        let result = node.storage_list(device, path.clone()).await;
        // Another phone, another path typed or another folder opened since.
        if !state(|s| s.typed_still_wanted(generation, typed)) {
            return;
        }
        match result {
            Ok(entries) => {
                if let Some((_, generation, visit)) = begin_listing(&path, false) {
                    listed(generation, visit, &path, Ok(entries));
                }
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't open the path typed");
                let problem = match e {
                    Error::NotFound => {
                        tr!("PhoneFiles", "There's no folder at %1 on the phone.", shown_path(&path))
                    }
                    other => why(&other),
                };
                state(|s| {
                    if s.typed_still_wanted(generation, typed) {
                        s.path_problem = problem;
                    }
                });
                changed();
            }
        }
    });
    String::new()
}

/// The path bar was left or typed in again: what it said goes.
pub fn clear_path_problem() {
    let had = state(|s| !std::mem::take(&mut s.path_problem).is_empty());
    if had {
        changed();
    }
}

pub(super) fn listed(generation: u64, visit: u64, path: &str, result: Result<Vec<StorageEntry>, Error>) {
    let mut gone = false;
    let rest = state(|s| {
        if s.generation != generation || s.folder.visit != visit {
            return None;
        }
        let quiet = s.folder.refreshing;
        s.folder.refreshing = false;
        match result {
            Ok(entries) => {
                if path.is_empty() {
                    s.root = entries.clone();
                }
                // Drop cached thumbnail URLs for entries that left or changed size/mtime.
                let fresh_meta: HashMap<String, (u64, i64)> = entries
                    .iter()
                    .map(|e| (join(path, &e.name), (e.size, storage_thumbs::normalize_mtime(e.modified))))
                    .collect();
                let before_thumbs = s.thumbs.len();
                s.thumbs.retain(|p, (sz, mt, _)| fresh_meta.get(p) == Some(&(*sz, *mt)));
                if s.thumbs.len() != before_thumbs {
                    s.thumb_revision = s.thumb_revision.wrapping_add(1);
                }
                s.folder.entries = entries;
                s.folder.status = Status::Ready;
                s.connected = true;
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't list the phone's folder");
                if matches!(e, Error::Offline | Error::NotPaired | Error::Timeout) {
                    s.connected = false;
                }
                if quiet && matches!(e, Error::NotFound) && !path.is_empty() {
                    // The folder shown was deleted on the phone: on to the one above it.
                    gone = true;
                } else if !quiet {
                    s.folder.status = Status::of(&e);
                }
            }
        }
        s.relist();
        Some(s.folder.rest(Instant::now()))
    });
    let Some(rest) = rest else { return };
    changed();
    if gone {
        let above = path.rsplit_once('/').map(|(above, _)| above.to_owned()).unwrap_or_default();
        list(above, false);
        return;
    }
    core_host::spawn(async move {
        tokio::time::sleep(rest).await;
        // Not in view any more: it's listed again when it comes back.
        if state(|s| s.generation == generation && s.folder.rested(visit) && s.shown) {
            reload();
        }
    });
}

/// Sorts by `key` ("name", "date", "size" or "kind"); the same key again
/// turns the order round.
pub fn set_sort(key: &str) {
    let Some(key) = SortKey::parse(key) else { return };
    state(|s| {
        s.options.sort_by(key);
        s.relist();
    });
    changed();
}

/// Shows only the names in the folder with `query` in them.
pub fn set_query(query: String) {
    let differs = state(|s| {
        if s.options.query == query {
            return false;
        }
        s.options.query = query;
        s.relist();
        true
    });
    if differs {
        changed();
    }
}

pub fn set_show_hidden(show: bool) {
    state(|s| {
        s.options.show_hidden = show;
        s.relist();
    });
    changed();
}

pub fn on_event(event: &NodeEvent) {
    let device = state(|s| s.device);
    match event {
        NodeEvent::LinkChanged { device: d, link } => match link {
            LinkState::Online { .. } if Some(*d) == device => {
                let (back, shown) = state(|s| (!std::mem::replace(&mut s.connected, true), s.shown));
                if back {
                    changed();
                    if shown {
                        reload();
                    }
                }
                if storage_thumbs::link_allows_fetch(link, None) {
                    if shown {
                        retry_wanted_thumbs();
                    }
                } else {
                    cancel_active_thumbs();
                }
            }
            LinkState::Offline { .. } => {
                if Some(*d) == device {
                    let went = state(|s| std::mem::replace(&mut s.connected, false));
                    cancel_active_thumbs();
                    if went {
                        changed();
                    }
                }
                if crate::settings::clear_photo_thumbnails_on_disconnect() {
                    storage_thumbs::clear_device_cache(*d);
                    if Some(*d) == device {
                        state(|s| {
                            s.thumbs.clear();
                            s.thumb_revision = s.thumb_revision.wrapping_add(1);
                        });
                        changed();
                    }
                }
            }
            LinkState::Connecting | LinkState::Online { .. } => {}
        },
        NodeEvent::Proximity { device: d, view } if Some(*d) == device => {
            if view.as_ref().is_some_and(|p| p.state == nectarlink_core::ProximityState::Away) {
                cancel_active_thumbs();
            } else if state(|s| s.shown) {
                retry_wanted_thumbs();
            }
        }
        NodeEvent::Capabilities(matrix) if Some(matrix.device) == device => {
            if state(|s| s.shown) {
                retry_wanted_thumbs();
            }
        }
        NodeEvent::StorageChanged { device: d, path } if Some(*d) == device => {
            let refresh = state(|s| s.shown && s.folder.path == *path && s.folder.note_change());
            if refresh {
                reload();
            }
        }
        NodeEvent::DeviceRemoved(d) => {
            storage_thumbs::clear_device_cache(*d);
            if Some(*d) == device {
                let cancelled = state(|s| {
                    if let Some(job) = &s.job {
                        job.stop.cancel();
                    }
                    let cancelled: Vec<ThumbKey> = s.active_thumb_keys.drain().map(|(_, k)| k).collect();
                    let thumb_revision = s.thumb_revision.wrapping_add(1);
                    *s = State {
                        generation: s.generation.wrapping_add(1),
                        options: s.options.clone(),
                        last_job: s.last_job,
                        thumb_revision,
                        ..State::default()
                    };
                    s.relist();
                    cancelled
                });
                for key in cancelled {
                    storage_thumbs::cancel(&key);
                }
                changed();
            }
        }
        _ => {}
    }
}
