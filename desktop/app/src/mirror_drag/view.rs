// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- What QML shows ----

/// What the tray and the windows' chips show.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The window the tray is open in, or "".
    pub window: String,
    pub photos_status: Status,
    pub files_status: Status,
    /// `[{ key, name, size, video }]`, newest first.
    pub photos: Value,
    pub files: Value,
    /// Files the tray's phone sent lately, as `photos`.
    pub shared: Value,
    /// `{ key: file URL }`: the thumbnails here.
    pub thumbs: Value,
    /// `{ key: { state, progress, why } }` for items not idle: state
    /// "getting", "ready" or "failed"; progress 0 to 1, or -1 when not known.
    pub states: Value,
    /// `{ device: { key, name, thumb, serial } }`: each phone's file just
    /// shared, for its windows' chip.
    pub arrivals: Value,
    pub problem: String,
}

/// What blocks a section, from what the phone offers and both sides allow
/// (`None`: nothing).
pub(super) fn blocked(feature: Option<FeatureState>) -> Option<Status> {
    match feature {
        Some(FeatureState::Available | FeatureState::Partial { .. }) => None,
        Some(FeatureState::Locked { .. }) => Some(Status::Off),
        Some(FeatureState::Unsupported { .. }) | None => Some(Status::Unsupported),
    }
}

/// The tray's phone: whether it's connected, and what blocks its photos and
/// its files.
pub(super) fn gates(device: DeviceId) -> (bool, Option<Status>, Option<Status>) {
    core_host::host().hub.read(|s| {
        let online = s.device(&device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
        let feature = |id: &str| s.matrices.get(&device).and_then(|m| m.state(id));
        // Photos come as an ordinary transfer, so files must be allowed too.
        let photos = blocked(feature("files.recent_photos")).or_else(|| blocked(feature("files.send")));
        (online, photos, blocked(feature("files.browse_phone")))
    })
}

/// A section's status: the phone's link and what it allows first, then how
/// its listing went.
pub(super) fn section_status(online: bool, gate: Option<Status>, listing: Status) -> Status {
    if !online {
        Status::Offline
    } else if let Some(gate) = gate {
        gate
    } else {
        listing
    }
}

pub(super) fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes == 0 {
        String::new()
    } else if b >= GB {
        crate::i18n::size(&format!("{:.1}", b / GB), "GB")
    } else if b >= MB {
        crate::i18n::size(&format!("{:.1}", b / MB), "MB")
    } else if b >= KB {
        crate::i18n::size(&format!("{:.0}", b / KB), "KB")
    } else {
        crate::i18n::size(&bytes.to_string(), "B")
    }
}

fn rows(items: &[Item]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|i| json!({ "key": i.key, "name": i.name, "size": size_text(i.size), "video": i.video }))
            .collect(),
    )
}

/// Pictures a QML `Image` shows as their own thumbnail.
pub(super) fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
    })
}

fn shared_item(path: &Path) -> Item {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
    Item { key: key_of(Kind::Shared, &path.to_string_lossy()), name, size, video: false }
}

pub(super) fn state_json(item: &ItemState) -> Option<Value> {
    Some(match item {
        ItemState::Idle => return None,
        ItemState::Getting { done, total } => {
            let progress = if *total > 0 { (*done as f64 / *total as f64).clamp(0.0, 1.0) } else { -1.0 };
            json!({ "state": "getting", "progress": progress, "why": "" })
        }
        ItemState::Ready => json!({ "state": "ready", "progress": 1.0, "why": "" }),
        ItemState::Failed(why) => json!({ "state": "failed", "progress": 0.0, "why": why }),
    })
}

pub fn view() -> View {
    let device = state(|s| s.tray.as_ref().map(|t| t.window.device));
    let gated = device.map(gates);
    let exists = |p: &Path| p.exists();
    state(|s| {
        let now = Instant::now();
        let mut arrivals = Map::new();
        for (device, (serial, path, at)) in &s.arrivals {
            if now.duration_since(*at) > ARRIVAL_FRESH || !path.exists() {
                continue;
            }
            let item = shared_item(path);
            let thumb = if is_picture(path) { crate::icons::picture_url(path) } else { String::new() };
            arrivals.insert(
                device.to_string(),
                json!({ "key": item.key, "name": item.name, "thumb": thumb, "serial": serial }),
            );
        }
        let Some((tray, (online, photos_gate, files_gate))) = s.tray.as_ref().zip(gated) else {
            return View {
                window: String::new(),
                photos_status: Status::Idle,
                files_status: Status::Idle,
                photos: Value::Array(Vec::new()),
                files: Value::Array(Vec::new()),
                shared: Value::Array(Vec::new()),
                thumbs: Value::Object(Map::new()),
                states: Value::Object(Map::new()),
                arrivals: Value::Object(arrivals),
                problem: String::new(),
            };
        };
        let device = tray.window.device;
        let shared: Vec<Item> = s
            .shared
            .get(&device)
            .map(|paths| paths.iter().filter(|p| p.exists()).map(|p| shared_item(p)).collect())
            .unwrap_or_default();
        let mut thumbs = Map::new();
        for item in &tray.photos.items {
            if let Some((_, id)) = parse_key(&item.key)
                && tray.thumbs.contains(id)
            {
                thumbs
                    .insert(item.key.clone(), crate::icons::file_url(&photos::thumb_path(device, id)).into());
            }
        }
        for item in &shared {
            if let Some((_, path)) = parse_key(&item.key)
                && is_picture(Path::new(path))
            {
                thumbs.insert(item.key.clone(), crate::icons::picture_url(Path::new(path)).into());
            }
        }
        let mut states = Map::new();
        for item in tray.photos.items.iter().chain(&tray.files.items) {
            if let Some(json) = state_json(&s.state_of(device, &item.key, exists)) {
                states.insert(item.key.clone(), json);
            }
        }
        View {
            window: tray.window.key(),
            photos_status: section_status(online, photos_gate, tray.photos.status),
            files_status: section_status(online, files_gate, tray.files.status),
            photos: rows(&tray.photos.items),
            files: rows(&tray.files.items),
            shared: rows(&shared),
            thumbs: Value::Object(thumbs),
            states: Value::Object(states),
            arrivals: Value::Object(arrivals),
            problem: s.problem.clone(),
        }
    })
}

pub(super) fn why(error: &Error) -> String {
    match error {
        Error::Denied => tr!(
            "MirrorDrag",
            "The phone doesn't share that with this PC. Allow it in NectarLink on the phone."
        ),
        Error::PhoneAway => tr!("MirrorDrag", "The phone is away from this PC."),
        Error::Offline | Error::NotPaired | Error::Timeout => tr!("MirrorDrag", "The phone isn't connected."),
        Error::NotFound => tr!("MirrorDrag", "That file is gone from the phone."),
        Error::Io(_) | Error::NoSpace => not_kept(),
        _ => tr!("MirrorDrag", "The phone couldn't send that file."),
    }
}

pub(super) fn not_kept() -> String {
    tr!("MirrorDrag", "That file couldn't be kept on this PC.")
}
