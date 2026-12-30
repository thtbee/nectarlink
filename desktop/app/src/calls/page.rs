// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Calls page: call log, contacts and dialing ----

#[derive(Debug, Default)]
pub(super) struct PageState {
    pub(super) device: Option<DeviceId>,
    pub(super) log_status: Status,
    pub(super) log: Vec<CallLogEntry>,
    pub(super) more_log: bool,
    pub(super) loading_older: bool,
    pub(super) contacts_status: Status,
    pub(super) contacts: Vec<Contact>,
    pub(super) dialing: bool,
    /// The phone's SIMs, to pick which one calls (#112).
    pub(super) sims: CallSims,
    /// Caller photos saved, by call log entry ID.
    pub(super) log_photos: HashMap<String, PathBuf>,
    /// Contact photos saved, by contact ID.
    pub(super) contact_photos: HashMap<String, PathBuf>,
    /// Bumped when the phone changes, so late answers are dropped.
    pub(super) generation: u64,
}

static PAGE: Mutex<Option<PageState>> = Mutex::new(None);

pub(super) fn page_state<T>(f: impl FnOnce(&mut PageState) -> T) -> T {
    f(PAGE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub(super) fn page_changed() {
    core_host::host().hub.changed(Changes::CALLS);
}

/// Clears an unpaired phone's call log and contacts. The saved photos don't say
/// which phone they came from, so all of them go and another open phone fetches
/// its own again.
pub(super) fn forget_page_data(device: DeviceId) {
    remove_photos();
    let open = page_state(|s| s.device);
    if open == Some(device) {
        page_state(|s| *s = PageState { generation: s.generation.wrapping_add(1), ..PageState::default() });
        page_changed();
    } else if open.is_some() {
        reload();
    }
}

/// Deletes the saved photos of callers and contacts, and what the Calls page shows with
/// them: it asks the phone again when it's opened.
pub fn clear_photos() {
    remove_photos();
    release_idle_resources();
}

fn remove_photos() {
    if let Ok(entries) = std::fs::read_dir(crate::notifications::images_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("call-") || name.starts_with("contact-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Drops in-memory call logs and contacts while the window is closed to the
/// tray; active calls (`IN_PROGRESS`) are kept for notifications.
pub fn release_idle_resources() {
    let mut released = false;
    page_state(|s| {
        if !s.dialing && (s.device.is_some() || !s.log.is_empty() || !s.contacts.is_empty()) {
            let generation = s.generation.wrapping_add(1);
            *s = PageState { generation, ..PageState::default() };
            released = true;
        }
    });
    if released {
        page_changed();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub log_status: Status,
    pub call_log: Value,
    pub more_log: bool,
    pub loading_older: bool,
    pub contacts_status: Status,
    pub contacts: Value,
    pub dialing: bool,
    /// `[{ id, label }]` when the phone has more than one SIM to call with.
    pub sims: Value,
    /// The SIM calls go out on (an id from `sims`), or `""`.
    pub sim: String,
}

pub fn view() -> View {
    page_state(|s| {
        // The phone's contacts and this computer's as one list.
        let merged = local_contacts::merge(&s.contacts, &s.contact_photos, &local_contacts::entries());
        // Match call log numbers to contacts for photos and fallback names.
        let mut by_digits: HashMap<String, (&str, Option<&PathBuf>)> = HashMap::new();
        for m in &merged {
            for n in &m.contact.numbers {
                let d = digits(&n.number);
                if !d.is_empty() {
                    by_digits.entry(d).or_insert((m.contact.name.as_str(), m.photo.as_ref()));
                }
            }
        }
        View {
            device: s.device,
            log_status: s.log_status,
            call_log: Value::Array(
                s.log
                    .iter()
                    .map(|e| {
                        let matched = digits(&e.number);
                        let from_contact =
                            (!matched.is_empty()).then(|| by_digits.get(&matched).copied()).flatten();
                        let photo = s
                            .log_photos
                            .get(&e.id)
                            .or_else(|| from_contact.and_then(|(_, p)| p))
                            .map(|p| crate::icons::file_url(p))
                            .unwrap_or_default();
                        let name = e
                            .name
                            .as_deref()
                            .filter(|n| !n.trim().is_empty())
                            .or_else(|| from_contact.map(|(n, _)| n).filter(|n| !n.trim().is_empty()))
                            .unwrap_or_default();
                        log_entry_json(e, name, photo)
                    })
                    .collect(),
            ),
            more_log: s.more_log,
            loading_older: s.loading_older,
            // This computer's contacts are there whether the phone is or not.
            contacts_status: if merged.is_empty() { s.contacts_status } else { Status::Ready },
            contacts: Value::Array(
                merged.iter().map(|m| contact_json(&m.contact, m.photo.as_ref(), m.source)).collect(),
            ),
            dialing: s.dialing,
            sims: if s.sims.sims.len() > 1 {
                Value::Array(
                    s.sims.sims.iter().map(|sim| json!({ "id": sim.id, "label": sim.label })).collect(),
                )
            } else {
                Value::Array(Vec::new())
            },
            sim: s.device.and_then(|d| sim_from(&s.sims, chosen_sim(d).as_deref())).unwrap_or_default(),
        }
    })
}

// ---- SIM choice (#112) ----

/// The SIM picked for each phone, kept in `call-sims.json`.
static CHOSEN_SIMS: Mutex<Option<HashMap<DeviceId, String>>> = Mutex::new(None);

fn sims_file() -> PathBuf {
    core_host::host().data_dir.join("call-sims.json")
}

pub(super) fn load_chosen(path: &Path) -> HashMap<DeviceId, String> {
    let kept: HashMap<String, String> = nectarlink_core::state_file::read(path).or_default();
    kept.into_iter().filter_map(|(k, v)| Some((k.parse().ok()?, v))).collect()
}

pub(super) fn save_chosen(path: &Path, chosen: &HashMap<DeviceId, String>) -> std::io::Result<()> {
    let plain: HashMap<String, &String> = chosen.iter().map(|(k, v)| (k.to_string(), v)).collect();
    nectarlink_core::state_file::write_json(path, &plain)
}

fn chosen_sim(device: DeviceId) -> Option<String> {
    let mut guard = CHOSEN_SIMS.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(|| load_chosen(&sims_file())).get(&device).cloned()
}

/// The SIM to call on with `sims`: the one picked if it's still there, else
/// the phone's own default, else the first when there's a choice to make.
/// `None` when the phone has one SIM or doesn't list them.
pub(super) fn sim_from(sims: &CallSims, chosen: Option<&str>) -> Option<String> {
    if sims.sims.len() < 2 {
        return None;
    }
    chosen
        .filter(|c| sims.sims.iter().any(|s| s.id == *c))
        .or(sims.default.as_deref())
        .or(sims.sims.first().map(|s| s.id.as_str()))
        .map(str::to_owned)
}

/// Calls from this PC to `device` go out on `sim` from now on.
pub fn choose_sim(device: DeviceId, sim: String) {
    {
        let mut guard = CHOSEN_SIMS.lock().unwrap_or_else(|e| e.into_inner());
        let chosen = guard.get_or_insert_with(|| load_chosen(&sims_file()));
        chosen.insert(device, sim);
        if let Err(e) = save_chosen(&sims_file(), chosen) {
            tracing::warn!(error = %e, "can't save the SIM choice");
        }
    }
    page_changed();
}

/// The SIM picked for `old` goes to `new`, the same phone paired again.
pub fn move_chosen_sim(old: DeviceId, new: DeviceId) -> bool {
    let mut guard = CHOSEN_SIMS.lock().unwrap_or_else(|e| e.into_inner());
    let chosen = guard.get_or_insert_with(|| load_chosen(&sims_file()));
    let Some(sim) = chosen.remove(&old) else { return false };
    chosen.entry(new).or_insert(sim);
    if let Err(e) = save_chosen(&sims_file(), chosen) {
        tracing::warn!(error = %e, "can't save the SIM choice");
    }
    true
}

/// Drops the SIM picked for a phone that isn't paired any more.
pub fn forget_sim(device: DeviceId) {
    let mut guard = CHOSEN_SIMS.lock().unwrap_or_else(|e| e.into_inner());
    let chosen = guard.get_or_insert_with(|| load_chosen(&sims_file()));
    if chosen.remove(&device).is_some()
        && let Err(e) = save_chosen(&sims_file(), chosen)
    {
        tracing::warn!(error = %e, "can't save the SIM choice");
    }
}

fn load_sims() {
    let Some((device, generation)) = page_state(|s| s.device.map(|d| (d, s.generation))) else { return };
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let sims = match node.call_sims(device).await {
            Ok(sims) => sims,
            Err(e) => {
                tracing::debug!(error = %e, "can't list the phone's SIMs");
                return;
            }
        };
        page_state(|s| {
            if s.generation == generation {
                s.sims = sims;
            }
        });
        page_changed();
    });
}

fn log_entry_json(e: &CallLogEntry, name: &str, photo: String) -> Value {
    json!({
        "id": e.id,
        "number": e.number,
        "name": name,
        "photo": photo,
        "direction": e.direction,
        "date": e.date,
        "duration": e.duration,
    })
}

fn contact_json(c: &Contact, photo: Option<&PathBuf>, source: &str) -> Value {
    let numbers: Vec<Value> = c
        .numbers
        .iter()
        .map(|n| {
            json!({
                "number": n.number,
                "label": n.label.clone().unwrap_or_default(),
            })
        })
        .collect();
    json!({
        "id": c.id,
        "name": c.name,
        "numbers": numbers,
        "starred": c.starred,
        "photo": photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        // "phone", "computer" (only in this PC's address book) or "both".
        "source": source,
    })
}

/// Shows `device`'s call log and contacts (again: reloads).
pub fn open_device(device: DeviceId) {
    let same = page_state(|s| {
        let same = s.device == Some(device);
        if !same {
            *s = PageState { device: Some(device), generation: s.generation + 1, ..PageState::default() };
        }
        same
    });
    refresh_hfp_cache_async(Some(device));
    if !same {
        page_changed();
    }
    load_call_log(None);
    load_contacts();
    load_sims();
}

/// Loads `device`'s contacts in the background if not already loaded for it
/// (used by Messages' recipient autocomplete).
pub fn ensure_contacts(device: DeviceId) {
    let should_load = page_state(|s| {
        if s.device != Some(device) {
            *s = PageState { device: Some(device), generation: s.generation + 1, ..PageState::default() };
            true
        } else {
            s.contacts.is_empty() && s.contacts_status != Status::Loading
        }
    });
    local_contacts::refresh_if_stale();
    if should_load {
        load_contacts();
    }
}

pub fn reload() {
    let dev = page_state(|s| s.device);
    refresh_hfp_cache_async(dev);
    load_call_log(None);
    load_contacts();
    load_sims();
}

pub fn load_older() {
    let before = page_state(|s| {
        if s.loading_older || !s.more_log {
            return None;
        }
        s.loading_older = true;
        s.log.last().map(|e| e.date)
    });
    if before.is_some() {
        page_changed();
        load_call_log(before);
    }
}

pub(super) fn load_call_log(before: Option<i64>) {
    let Some((device, generation)) = page_state(|s| {
        if before.is_none() && s.log.is_empty() {
            s.log_status = Status::Loading;
        }
        s.device.map(|d| (d, s.generation))
    }) else {
        return;
    };
    page_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let result = asked_twice(
            || node.call_log(device, before, LOG_PAGE),
            || before.is_none() && page_state(|s| shows_calls(s, generation)),
        )
        .await;
        let photos = match &result {
            Ok(entries) => save_log_photos(device, entries),
            Err(_) => HashMap::new(),
        };
        page_state(|s| {
            // Only the older page's own load ends it: a refresh can finish first.
            if before.is_some() {
                s.loading_older = false;
            }
            if s.generation != generation {
                return;
            }
            match result {
                Ok(page) => {
                    if before.is_none() {
                        let older = older_than_page(&mut s.log, &page);
                        let had_older = !older.is_empty();
                        s.log = page;
                        s.log.extend(older);
                        // A short page can be one the phone cut to send it: the last is the
                        // one that brings nothing.
                        s.more_log = if had_older { s.more_log } else { !s.log.is_empty() };
                    } else {
                        let known: std::collections::HashSet<String> =
                            s.log.iter().map(|e| e.id.clone()).collect();
                        let had = s.log.len();
                        s.log.extend(page.into_iter().filter(|e| !known.contains(&e.id)));
                        s.more_log = s.log.len() > had;
                    }
                    s.log_photos.extend(photos);
                    s.log_status = Status::Ready;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't read call log");
                    s.log_status = if s.log.is_empty() { Status::of(&e) } else { Status::Ready };
                }
            }
        });
        page_changed();
    });
}

/// How long after a phone says there's nothing, where there was something, it's asked once
/// more before what's shown goes.
const NONE_ASKED_AGAIN: std::time::Duration = std::time::Duration::from_millis(1_500);

/// What `ask` gives, asked once more when that's nothing while something is `shown`: a phone on
/// 0.1.7 also says "none" when it couldn't read them just then.
pub(crate) async fn asked_twice<T, E, F: Future<Output = Result<Vec<T>, E>>>(
    ask: impl Fn() -> F,
    shown: impl Fn() -> bool,
) -> Result<Vec<T>, E> {
    let first = ask().await;
    if !first.as_ref().is_ok_and(|page| page.is_empty()) || !shown() {
        return first;
    }
    tokio::time::sleep(NONE_ASKED_AGAIN).await;
    ask().await
}

/// Whether the page still shows calls of the phone it did at `generation`.
pub(super) fn shows_calls(s: &PageState, generation: u64) -> bool {
    s.generation == generation && !s.log.is_empty()
}

/// The calls of `log` from before the newest `page`, which it doesn't replace. None when that
/// page is empty: the phone has no calls any more.
pub(super) fn older_than_page(log: &mut Vec<CallLogEntry>, page: &[CallLogEntry]) -> Vec<CallLogEntry> {
    let oldest = page.last().map(|e| e.date);
    log.drain(..).filter(|e| oldest.is_some_and(|oldest| e.date < oldest)).collect()
}

/// Whether the `had` contacts shown stay, when only `read` came before reading `failed`: a list
/// that couldn't be read whole isn't a shorter one.
pub(super) fn keeps_contacts(had: usize, read: usize, failed: bool) -> bool {
    failed && had > 0 && read <= had
}

pub(super) fn load_contacts() {
    let Some((device, generation)) = page_state(|s| {
        if s.contacts.is_empty() {
            s.contacts_status = Status::Loading;
        }
        s.device.map(|d| (d, s.generation))
    }) else {
        return;
    };
    page_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let mut all = Vec::new();
        let mut err = None;
        // Until a page brings nothing: the phone cuts one that's too large to send, so a short
        // one can be followed by more.
        while all.len() < MAX_CONTACTS {
            let offset = u32::try_from(all.len()).unwrap_or(u32::MAX);
            match node.contacts(device, None, offset, CONTACTS_PAGE).await {
                Ok(items) if items.is_empty() => break,
                Ok(items) => all.extend(items),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        let photos = save_contact_photos(device, &all);
        page_state(|s| {
            if s.generation != generation {
                return;
            }
            if let Some(e) = &err {
                tracing::info!(error = %e, read = all.len(), "can't list all the contacts");
            }
            if keeps_contacts(s.contacts.len(), all.len(), err.is_some()) {
                return;
            }
            s.contacts_status = match &err {
                Some(e) if all.is_empty() => Status::of(e),
                _ => Status::Ready,
            };
            s.contacts = all;
            s.contact_photos.extend(photos);
        });
        page_changed();
    });
}

fn save_log_photos(device: DeviceId, entries: &[CallLogEntry]) -> HashMap<String, PathBuf> {
    let dir = crate::notifications::images_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return HashMap::new();
    }
    entries
        .iter()
        .filter_map(|e| {
            let photo = e.photo.as_ref().filter(|p| crate::icons::is_picture(p))?;
            let path = dir.join(format!(
                "call-log-{:016x}.jpg",
                crate::photos::fingerprint(&format!("{device} {}", e.id))
                    ^ crate::photos::fingerprint_bytes(photo)
            ));
            if !path.exists() {
                std::fs::write(&path, photo).ok()?;
            }
            Some((e.id.clone(), path))
        })
        .collect()
}

fn save_contact_photos(device: DeviceId, contacts: &[Contact]) -> HashMap<String, PathBuf> {
    let dir = crate::notifications::images_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return HashMap::new();
    }
    contacts
        .iter()
        .filter_map(|c| {
            let photo = c.photo.as_ref().filter(|p| crate::icons::is_picture(p))?;
            let path = dir.join(format!(
                "contact-{:016x}.jpg",
                crate::photos::fingerprint(&format!("{device} {}", c.id))
                    ^ crate::photos::fingerprint_bytes(photo)
            ));
            if !path.exists() {
                std::fs::write(&path, photo).ok()?;
            }
            Some((c.id.clone(), path))
        })
        .collect()
}

/// Why a call couldn't be placed, for the user.
pub fn dial_problem(error: &Error) -> String {
    match error {
        Error::Denied => tr!("Calls", "Calls are turned off for this phone."),
        Error::Unsupported => tr!("Calls", "Allow calls for this PC in NectarLink on the phone."),
        Error::Offline | Error::NotPaired | Error::Timeout => tr!("Calls", "The phone isn't connected."),
        _ => tr!("Calls", "The phone couldn't place that call."),
    }
}

#[derive(Default)]
pub(super) struct DialStarts(Mutex<Vec<(DeviceId, String, Instant)>>);

impl DialStarts {
    pub(super) fn claim(&self, device: DeviceId, number: &str, now: Instant) -> bool {
        let mut starts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        starts.retain(|(_, _, at)| now.saturating_duration_since(*at) < Duration::from_secs(2));
        if starts.iter().any(|(d, n, _)| *d == device && n == number) {
            return false;
        }
        starts.push((device, number.to_owned(), now));
        true
    }
}

/// The SIM a call on `device` goes out on, with `chosen` the one picked for it.
pub(super) fn sim_to_dial(s: &PageState, device: DeviceId, chosen: Option<String>) -> Option<String> {
    // Messages and the command palette read a phone's contacts without its SIMs.
    if s.device == Some(device) && !s.sims.sims.is_empty() {
        sim_from(&s.sims, chosen.as_deref())
    } else {
        // A calling app (`app:...`) only for calls from the Calls page,
        // where it shows: a number from elsewhere may not be on it.
        chosen.filter(|sim| !sim.starts_with("app:"))
    }
}

/// Asks `device` to dial `number`.
pub fn dial(device: DeviceId, number: String) {
    static STARTS: DialStarts = DialStarts(Mutex::new(Vec::new()));
    let number = number.trim().to_owned();
    let Some(node) = core_host::node() else { return };
    if number.is_empty() || !STARTS.claim(device, &number, Instant::now()) {
        return;
    }
    // The SIM picked on the Calls page, also for a call started elsewhere
    // (Messages, the command palette).
    let sim = page_state(|s| {
        s.dialing = true;
        sim_to_dial(s, device, chosen_sim(device))
    });
    page_changed();
    core_host::spawn(async move {
        // Before asking: the phone may report the call before it answers this.
        *DIALED_HERE.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, std::time::Instant::now()));
        let result = node.call_dial(device, number, sim).await;
        page_state(|s| s.dialing = false);
        page_changed();
        if let Err(e) = result {
            DIALED_HERE.lock().unwrap_or_else(|e| e.into_inner()).take_if(|(d, _)| *d == device);
            show_message(dial_problem(&e));
        }
    });
}

/// Returns cached `(name, number)` pairs for `device` synchronously (0 ms) for
/// the Command Palette, and kicks off background loading of contacts/call log
/// if not yet cached. Another device's stay as they are: the Calls page may
/// be showing them.
pub fn palette_contacts(device: DeviceId) -> Vec<(String, String)> {
    let offered = log_available(device) || contacts_available(device);
    let (out, need_contacts, need_log) = page_state(|s| palette_page(s, device, offered));
    if need_contacts {
        load_contacts();
    }
    if need_log {
        load_call_log(None);
    }
    out
}

/// What `s` has of `device` for the Command Palette, and whether its contacts
/// and its call log have to be read. With no device in `s` it becomes `device`,
/// if that one has calls or contacts to show (`offered`).
pub(super) fn palette_page(
    s: &mut PageState,
    device: DeviceId,
    offered: bool,
) -> (Vec<(String, String)>, bool, bool) {
    if s.device.is_none() && offered {
        *s = PageState { device: Some(device), generation: s.generation + 1, ..PageState::default() };
        return (Vec::new(), true, true);
    }
    if s.device != Some(device) {
        return (Vec::new(), false, false);
    }
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for c in &s.contacts {
        let name = c.name.trim();
        if name.is_empty() {
            continue;
        }
        for num in &c.numbers {
            let raw = num.number.trim();
            if raw.is_empty() {
                continue;
            }
            let key = {
                let d = digits(raw);
                if d.is_empty() { raw.to_ascii_lowercase() } else { d }
            };
            if seen.insert(key) {
                list.push((name.to_owned(), raw.to_owned()));
            }
        }
    }
    for e in &s.log {
        let raw = e.number.trim();
        if raw.is_empty() {
            continue;
        }
        let key = {
            let d = digits(raw);
            if d.is_empty() { raw.to_ascii_lowercase() } else { d }
        };
        if seen.insert(key) {
            let name = e.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(raw);
            list.push((name.to_owned(), raw.to_owned()));
        }
    }
    let need_contacts = s.contacts.is_empty() && s.contacts_status != Status::Loading;
    let need_log = s.log.is_empty() && s.log_status != Status::Loading;
    (list, need_contacts, need_log)
}

/// Places a call from the Command Palette on `device`.
pub fn dial_from_palette(device: DeviceId, number: &str) {
    dial(device, number.to_owned());
}
