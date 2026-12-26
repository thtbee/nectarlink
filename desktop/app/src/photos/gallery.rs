// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Photos gallery page ----

/// What a cell of the gallery's grid holds (#388): a photo, or space that
/// ends a day's last row so the next day starts on a row of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellKind {
    #[default]
    Photo,
    Gap,
}

impl CellKind {
    pub fn name(self) -> &'static str {
        match self {
            CellKind::Photo => "photo",
            CellKind::Gap => "gap",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub kind: CellKind,
    /// The photo's ID, or the cell's own for a day's row or a gap.
    pub id: String,
    pub name: String,
    pub date: i64,
    pub prev_date: i64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub duration: u32,
    pub is_video: bool,
    pub album: String,
    pub thumb: String,
    pub full_url: String,
}

/// Gallery rows for the page: all of them, or the changes to what it shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Rows {
    All(Vec<ItemRow>),
    /// The first `keep` rows stay, some of them replaced by index; the rest
    /// go and `appended` follows.
    Patch {
        keep: usize,
        changed: Vec<(usize, ItemRow)>,
        appended: Vec<ItemRow>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub status: Status,
    pub albums: Value,
    pub album: String,
    pub rows: Rows,
    /// Photos and videos loaded, without the cells around them.
    pub photo_count: usize,
    pub more: bool,
    pub loading_older: bool,
    pub saving: bool,
    pub busy_item: String,
    /// The photo asked for to drag out, once it's here.
    pub drag_ready: String,
    pub save_folder: String,
    pub download: Value,
    /// The phone's user chose which photos it shares.
    pub limited: bool,
}

#[derive(Debug, Default)]
pub(super) struct GalleryState {
    pub(super) device: Option<DeviceId>,
    pub(super) status: Status,
    pub(super) albums: Vec<PhotoAlbum>,
    pub(super) album: String,
    pub(super) items: Vec<PhotoItem>,
    pub(super) more: bool,
    pub(super) loading_older: bool,
    /// The phone's user chose which photos it shares: there are more.
    pub(super) limited: bool,
    pub(super) thumbs: HashMap<String, PathBuf>,
    pub(super) failed_thumbs: HashSet<String>,
    pub(super) full_files: HashMap<String, PathBuf>,
    /// JPEGs a phone made of photos this PC can't show (#559), for the
    /// viewer only: saving, sharing or dragging out takes the photo as it is.
    pub(super) shown_files: HashMap<String, PathBuf>,
    /// Photos asked for to show that came as they are, in a format this PC
    /// can't show (from a phone app before 0.1.6): the viewer keeps the preview.
    pub(super) unshown: HashSet<String>,
    pub(super) wanted_thumbs: VecDeque<String>,
    pub(super) wanted_album_thumbs: VecDeque<String>,
    pub(super) in_flight_thumbs: usize,
    pub(super) active_thumb_rpcs: usize,
    /// The grid's columns, to start each day on a row of its own; 0 or 1
    /// lays photos out without day rows.
    pub(super) columns: u32,
    pub(super) saving: bool,
    pub(super) busy_item: Option<String>,
    /// The photo last asked for to drag out ([`prepare_drag`]).
    pub(super) drag_wanted: Option<String>,
    /// Files waiting for Qt's thread to open the share sheet.
    pub(super) share_ready: Option<Vec<PathBuf>>,
    #[cfg(windows)]
    pub(super) clipboard_ready: Option<GalleryClipboard>,
    pub(super) save_folder: Option<PathBuf>,
    pub(super) download: Option<Value>,
    /// A save that waits for its phone, which fell asleep in the middle.
    pub(super) held: Option<GalleryDownload>,
    /// Destination folder and saved paths for a finished download card (#1342),
    /// kept until the user closes the card or starts another save.
    pub(super) finished_download: Option<(PathBuf, Vec<PathBuf>)>,
    pub(super) generation: u64,
}

impl GalleryState {
    pub(super) fn has_active_download(&self) -> bool {
        self.download.as_ref().is_some_and(|d| !d["done"].as_bool().unwrap_or(false))
    }
}

static GALLERY: Mutex<Option<GalleryState>> = Mutex::new(None);

pub(super) fn gallery_state<T>(f: impl FnOnce(&mut GalleryState) -> T) -> T {
    f(GALLERY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub(super) fn gallery_changed() {
    core_host::host().hub.changed(Changes::PHOTOS);
}

/// The phone whose photos the gallery shows.
pub(crate) fn gallery_device() -> Option<DeviceId> {
    gallery_state(|s| s.device)
}

/// Android's IDs say what an item is, an iPhone's don't: its videos have a length.
pub(super) fn is_video(item: &PhotoItem) -> bool {
    item.duration.is_some() || item.id.starts_with("video:")
}

/// Whether `id` in the gallery is a video.
pub(crate) fn gallery_has_video(id: &str) -> bool {
    id.starts_with("video:") || gallery_state(|s| s.items.iter().any(|item| item.id == id && is_video(item)))
}

/// The whole gallery as rows, for a page showing nothing yet.
#[cfg(test)]
pub fn view() -> View {
    view_since(&[])
}

/// The gallery as changes to `shown`, the rows the page has now. While the
/// list only grows at the end, only rows whose thumbnail, file or details
/// changed are built again: with thousands of photos, building every row for
/// each thumbnail that arrived kept the whole app busy.
pub fn view_since(shown: &[ItemRow]) -> View {
    gallery_state(|s| {
        let cells = cells(s);
        let keep = cells.iter().zip(shown).take_while(|(cell, row)| cell.id() == row.id).count();
        let rows = if keep == 0 {
            Rows::All(cells.iter().map(|cell| cell.row(s)).collect())
        } else {
            let changed = cells[..keep]
                .iter()
                .zip(shown)
                .enumerate()
                .filter(|(_, (cell, row))| cell.differs(s, row))
                .map(|(i, (cell, _))| (i, cell.row(s)))
                .collect();
            Rows::Patch { keep, changed, appended: cells[keep..].iter().map(|cell| cell.row(s)).collect() }
        };
        let albums = Value::Array(
            s.albums
                .iter()
                .map(|a| {
                    let cover = a.cover.clone().unwrap_or_default();
                    let thumb = (!cover.is_empty())
                        .then(|| s.thumbs.get(&cover))
                        .flatten()
                        .map(|p| crate::icons::file_url(p))
                        .unwrap_or_default();
                    json!({
                        "id": a.id,
                        "name": a.name,
                        "count": a.count,
                        "cover": cover,
                        "thumb": thumb,
                    })
                })
                .collect(),
        );
        let save_folder = s
            .save_folder
            .as_deref()
            .map(core_host::folder_label)
            .unwrap_or_else(|| core_host::folder_label(&core_host::downloads_dir()));
        View {
            device: s.device,
            status: s.status,
            albums,
            album: s.album.clone(),
            rows,
            photo_count: s.items.len(),
            more: s.more,
            loading_older: s.loading_older,
            saving: s.saving || s.has_active_download(),
            download: s.download.clone().unwrap_or(Value::Null),
            limited: s.limited,
            busy_item: s.busy_item.clone().unwrap_or_default(),
            drag_ready: s.drag_wanted.clone().filter(|id| drag_source(s, id).is_some()).unwrap_or_default(),
            save_folder,
        }
    })
}

/// What the viewer shows at full size: a JPEG made to show it here, made only
/// when the photo itself can't be, or else the photo.
pub(super) fn full_url_of(s: &GalleryState, id: &str) -> String {
    s.shown_files
        .get(id)
        .filter(|p| p.exists())
        .or_else(|| s.full_files.get(id).filter(|p| p.exists()))
        .map(|p| crate::icons::photo_url(p))
        .unwrap_or_default()
}

/// A cell of the grid, before it's a row.
enum Cell<'a> {
    Photo { item: &'a PhotoItem, prev_date: i64 },
    Filler { kind: CellKind, id: String, date: i64 },
}

impl Cell<'_> {
    pub(super) fn id(&self) -> &str {
        match self {
            Cell::Photo { item, .. } => &item.id,
            Cell::Filler { id, .. } => id,
        }
    }

    pub(super) fn row(&self, s: &GalleryState) -> ItemRow {
        match self {
            Cell::Photo { item, prev_date } => item_row(s, item, *prev_date),
            Cell::Filler { kind, id, date } => ItemRow {
                kind: *kind,
                id: id.clone(),
                name: String::new(),
                date: *date,
                prev_date: 0,
                size: 0,
                width: 0,
                height: 0,
                duration: 0,
                is_video: false,
                album: String::new(),
                thumb: String::new(),
                full_url: String::new(),
            },
        }
    }

    fn differs(&self, s: &GalleryState, row: &ItemRow) -> bool {
        match self {
            Cell::Photo { item, prev_date } => row_differs(s, item, *prev_date, row),
            Cell::Filler { date, .. } => row.date != *date,
        }
    }
}

pub(super) const DAY_MS: i64 = 86_400_000;

/// The cells of the grid: with columns known, each day's last row is filled
/// up, so the next day starts on a row of its own.
fn cells(s: &GalleryState) -> Vec<Cell<'_>> {
    let columns = s.columns as usize;
    let mut cells = Vec::with_capacity(s.items.len() + if columns > 1 { s.items.len() / 4 } else { 0 });
    let mut prev_date = 0i64;
    let mut day_now: Option<i64> = None;
    let mut in_row = 0usize;
    // The local offset only changes with the clocks: look it up once an hour of photos.
    let mut offset: Option<(i64, i64)> = None;
    for item in &s.items {
        if columns > 1 {
            let hour = item.date.div_euclid(3_600_000);
            let off = match offset {
                Some((h, off)) if h == hour => off,
                _ => {
                    let off = crate::platform::local_offset_ms(item.date);
                    offset = Some((hour, off));
                    off
                }
            };
            let day = (item.date + off).div_euclid(DAY_MS);
            if day_now != Some(day) {
                if let Some(ended) = day_now
                    && in_row > 0
                {
                    for k in in_row..columns {
                        cells.push(Cell::Filler {
                            kind: CellKind::Gap,
                            id: format!("gap:{ended}:{k}"),
                            date: prev_date,
                        });
                    }
                }
                day_now = Some(day);
                in_row = 0;
            }
            in_row = (in_row + 1) % columns;
        }
        cells.push(Cell::Photo { item, prev_date });
        prev_date = item.date;
    }
    cells
}

/// Lays the grid out for `columns` (#388).
pub fn set_columns(columns: u32) {
    let changed = gallery_state(|s| std::mem::replace(&mut s.columns, columns) != columns);
    if changed {
        gallery_changed();
    }
}

fn item_row(s: &GalleryState, item: &PhotoItem, prev_date: i64) -> ItemRow {
    ItemRow {
        kind: CellKind::Photo,
        id: item.id.clone(),
        name: item.name.clone(),
        date: item.date,
        prev_date,
        size: item.size,
        width: item.width,
        height: item.height,
        duration: item.duration.unwrap_or(0),
        is_video: is_video(item),
        album: item.album.clone().unwrap_or_default(),
        thumb: s.thumbs.get(&item.id).map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        full_url: full_url_of(s, &item.id),
    }
}

/// Whether `row` no longer shows `item`, without building a new row. A
/// thumbnail's path depends only on the photo with its size and date, which
/// are compared, so having one or not is enough, and only photos with a full file are looked up on disk.
fn row_differs(s: &GalleryState, item: &PhotoItem, prev_date: i64, row: &ItemRow) -> bool {
    row.prev_date != prev_date
        || row.date != item.date
        || row.size != item.size
        || row.width != item.width
        || row.height != item.height
        || row.duration != item.duration.unwrap_or(0)
        || row.name != item.name
        || row.album != item.album.as_deref().unwrap_or_default()
        || row.thumb.is_empty() == s.thumbs.contains_key(&item.id)
        || ((!row.full_url.is_empty()
            || s.full_files.contains_key(&item.id)
            || s.shown_files.contains_key(&item.id))
            && row.full_url != full_url_of(s, &item.id))
}

pub(super) fn should_skip_reload(s: &GalleryState, device: DeviceId) -> bool {
    s.device == Some(device)
        && (s.status == Status::Loading || (s.status == Status::Ready && !s.items.is_empty()))
}

/// Opens the gallery for `device` (reloads albums and items when switching
/// devices or recovering from an unready state, and reuses loaded state on
/// tab revisits).
pub fn open_device(device: DeviceId) {
    let (same, already_loaded) = gallery_state(|s| {
        let same = s.device == Some(device);
        if !same {
            let download = s.download.take();
            let finished_download = s.finished_download.take();
            let held = s.held.take();
            let save_folder = s.save_folder.take();
            let in_flight_thumbs = s.in_flight_thumbs;
            let active_thumb_rpcs = s.active_thumb_rpcs;
            *s = GalleryState {
                device: Some(device),
                download,
                held,
                finished_download,
                save_folder,
                generation: s.generation + 1,
                in_flight_thumbs,
                active_thumb_rpcs,
                ..GalleryState::default()
            };
            return (false, false);
        }
        (true, should_skip_reload(s, device))
    });
    if !same {
        gallery_changed();
        core_host::spawn(async move {
            let _ = tokio::task::spawn_blocking(prune_cache).await;
        });
    }
    if already_loaded {
        gallery_changed();
        spawn_thumb_workers();
        return;
    }
    reload();
}

/// Switches to `album` (`""` for All photos) and loads its items.
pub fn select_album(album: String) {
    let changed_album = gallery_state(|s| {
        if s.album == album && !s.items.is_empty() {
            return false;
        }
        s.album = album;
        s.items.clear();
        s.more = false;
        s.loading_older = false;
        s.wanted_thumbs.clear();
        s.generation += 1;
        true
    });
    if changed_album {
        gallery_changed();
        load_items(None);
    }
}

pub fn reload() {
    load_albums();
    load_items(None);
}

pub(super) fn reload_quiet() {
    load_albums();
    load_items(None);
}

pub fn load_older() {
    let before = gallery_state(|s| {
        if s.loading_older || !s.more {
            return None;
        }
        s.loading_older = true;
        s.items.last().map(|i| (i.date, i.id.clone()))
    });
    if before.is_some() {
        gallery_changed();
        load_items(before);
    }
}

fn load_albums() {
    let Some((device, generation)) = gallery_state(|s| s.device.map(|d| (d, s.generation))) else {
        return;
    };
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let Ok(albums) = node.photo_albums(device).await else {
            return;
        };
        let covers: Vec<String> =
            albums.iter().filter_map(|a| a.cover.clone()).filter(|c| !c.is_empty()).collect();
        populate_disk_thumbs(device, covers.clone());
        let applied = gallery_state(|s| {
            if s.device != Some(device) || s.generation != generation {
                return false;
            }
            s.albums = albums;
            true
        });
        if !applied {
            return;
        }
        remember_seen(device);
        gallery_changed();
        // Queue missing cover thumbnails at lower priority than visible grid tiles.
        for cover in covers {
            need_album_thumb(cover);
        }
    });
}

fn load_items(before: Option<(i64, String)>) {
    let Some((device, album, generation)) = gallery_state(|s| {
        if before.is_none() && s.items.is_empty() {
            s.status = Status::Loading;
        }
        let album = (!s.album.is_empty()).then(|| s.album.clone());
        s.device.map(|d| (d, album, s.generation))
    }) else {
        return;
    };
    gallery_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let first_page = before.is_none();
        let result = list_page(&node, device, album, before, PAGE).await;
        if let Ok(ref page) = result {
            populate_disk_thumbs(device, page.items.iter().map(|i| i.id.clone()));
        }
        // Asleep before anything was loaded: what was here last time.
        let seen = match &result {
            Err(e) if first_page && Status::of(e) == Status::Offline => seen_before(device),
            _ => None,
        };
        gallery_state(|s| {
            s.loading_older = false;
            if s.device != Some(device) || s.generation != generation {
                return;
            }
            match result {
                Ok(PhotoItems { items: page, limited }) => {
                    s.limited = limited;
                    let full = page.len() as u32 >= PAGE;
                    if first_page {
                        // A refresh: keep the older pages already loaded
                        // beyond this one.
                        let oldest = page.last().map(|i| i.date).unwrap_or(i64::MAX);
                        let fresh: HashSet<&str> = page.iter().map(|i| i.id.as_str()).collect();
                        let older: Vec<PhotoItem> = s
                            .items
                            .drain(..)
                            .filter(|i| full && i.date <= oldest && !fresh.contains(i.id.as_str()))
                            .collect();
                        s.items = page;
                        s.items.extend(older);
                        s.more = full;
                    } else {
                        let existing: HashSet<String> = s.items.iter().map(|i| i.id.clone()).collect();
                        s.items.extend(page.into_iter().filter(|i| !existing.contains(&i.id)));
                        s.more = full;
                    }
                    s.status = Status::Ready;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't list photos");
                    s.status = Status::of(&e);
                    if let Some(seen) = seen
                        && s.items.is_empty()
                    {
                        seen.show(s);
                    }
                }
            }
        });
        remember_seen(device);
        gallery_changed();
    });
}
