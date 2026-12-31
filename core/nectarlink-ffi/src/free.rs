// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

/// "At the desk": the enter level for a median reading measured where the
/// user sits (`clamp(median - 6, -85, -55)`).
#[uniffi::export]
pub fn proximity_desk_enter(median_dbm: i16) -> i16 {
    core::proximity::Thresholds::desk(median_dbm).enter
}

/// How long "Measure where I sit" listens, in milliseconds.
#[uniffi::export]
pub fn proximity_calibration_ms() -> u64 {
    core::proximity::tuning::CALIBRATION_MS
}

/// The RFCOMM service UUID NectarLink listens on.
#[uniffi::export]
pub fn bluetooth_service_uuid() -> String {
    core::bluetooth::SERVICE_UUID.to_owned()
}

/// Writes a change in this phone's Bluetooth link to the activity log at info
/// level, so a report shows what happened without a debug log. `state` is a
/// fixed word from the app: `off`, `no_adapter`, `no_permission`, `bt_off`,
/// `not_paired`, `ready`, `waiting` or `connected`.
#[uniffi::export]
pub fn log_bluetooth_link_state(state: String) {
    tracing::info!(state = %state, "Bluetooth link");
}

/// Writes input for a PC that this phone didn't send, and why, to the
/// activity log at info level (#1631), so a report shows it. The app sends
/// at most one line per PC and reason every 10 s, `count` being how many
/// since the last. `kind` and `reason` are fixed words from the app
/// (`control`, `screen`; `no_frame`, `pc_offline`, `denied`...); anything
/// else in them is left out.
#[uniffi::export]
pub fn log_input_not_sent(pc_id: String, kind: String, reason: String, count: u64) {
    let Ok(peer) = parse_id(&pc_id) else { return };
    tracing::info!(peer = %peer.short(), kind = %log_word(&kind), reason = %log_word(&reason), count, "input for a device was not sent");
}

/// Writes what became of keeping NectarLink unfrozen on a phone whose maker
/// freezes apps (#1784) to the activity log at info level, so a report shows
/// it. `state` is a fixed word from the app (`hiber_set`, `android_asked`...);
/// anything else in it is left out.
#[uniffi::export]
pub fn log_kept_unfrozen(state: String) {
    tracing::info!(state = %log_word(&state), "keeping NectarLink unfrozen");
}

/// A fixed word from the app for a log field: lowercase letters, digits and
/// `_`, at most 32 of them.
fn log_word(word: &str) -> String {
    word.chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_').take(32).collect()
}

/// The update feed inside a signed envelope (`<channel>.sig.json`), or `None`
/// unless its Ed25519 and ML-DSA-65 signatures hold against the keys built
/// into the app.
#[cfg(feature = "update-feed")]
#[uniffi::export]
pub fn open_signed_feed(envelope: Vec<u8>) -> Option<String> {
    nectarlink_feed_signature::open(&envelope).ok()
}

/// Classifies a text clip into a single context chip suggestion (`None` for
/// OTPs or plain text).
#[uniffi::export]
pub fn classify_clip(text: String) -> Option<ClipSuggestion> {
    core::classify_clip(&text).map(Into::into)
}

/// Builds a web search URL for a parcel tracking number.
#[uniffi::export]
pub fn tracking_search_url(tracking_number: String) -> String {
    core::tracking_search_url(&tracking_number)
}

/// Builds a web maps URL for a street address.
#[uniffi::export]
pub fn maps_web_url(address: String) -> String {
    core::maps_web_url(&address)
}

/// Kind of rich Handoff link (`docs/protocol/actions.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HandoffKind {
    WebLink,
    VideoLink,
    MapLocation,
}

impl From<core::HandoffKind> for HandoffKind {
    fn from(k: core::HandoffKind) -> Self {
        match k {
            core::HandoffKind::WebLink => HandoffKind::WebLink,
            core::HandoffKind::VideoLink => HandoffKind::VideoLink,
            core::HandoffKind::MapLocation => HandoffKind::MapLocation,
        }
    }
}

/// Rich Handoff link metadata extracted from a URL, `geo:` URI, or shared text.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct HandoffLink {
    pub kind: HandoffKind,
    pub url: String,
    pub label: String,
    pub timestamp_secs: Option<u32>,
    pub map_query: Option<String>,
}

impl From<core::HandoffLink> for HandoffLink {
    fn from(h: core::HandoffLink) -> Self {
        HandoffLink {
            kind: h.kind.into(),
            url: h.url,
            label: h.label,
            timestamp_secs: h.timestamp_secs,
            map_query: h.map_query,
        }
    }
}

/// Extracts and classifies a Handoff link (`http://`, `https://`, or `geo:`)
/// from a URL or shared text snippet.
#[uniffi::export]
pub fn extract_handoff_link(text: String) -> Option<HandoffLink> {
    core::extract_handoff_link(&text).map(Into::into)
}

/// Attaches or updates a playback timestamp (`?t=123` / `&t=123s`) on a
/// YouTube, Vimeo, or direct video link.
#[uniffi::export]
pub fn with_video_timestamp(url: String, seconds: u32) -> String {
    core::with_video_timestamp(&url, seconds)
}

/// Converts a `geo:` URI into a Google Maps `https://` URL.
#[uniffi::export]
pub fn geo_to_maps_https(uri: String) -> Option<String> {
    core::geo_to_maps_https(&uri)
}

/// Returns true when `name` is a safe document/media file (not an executable or
/// script) that may be opened automatically on arrival.
#[uniffi::export]
pub fn is_safe_handoff_document(name: String) -> bool {
    core::is_safe_handoff_document(&name)
}

/// 15 Material 3 / Bloom color roles (`0xRRGGBB` each) for light or dark mode.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRolePalette {
    pub primary: u32,
    pub on_primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub secondary_container: u32,
    pub on_secondary_container: u32,
    pub surface: u32,
    pub surface_container_low: u32,
    pub surface_container: u32,
    pub surface_container_high: u32,
    pub surface_container_highest: u32,
    pub on_surface: u32,
    pub on_surface_variant: u32,
    pub outline: u32,
    pub outline_variant: u32,
}

impl From<core::RolePalette> for FfiRolePalette {
    fn from(p: core::RolePalette) -> Self {
        Self {
            primary: p.primary,
            on_primary: p.on_primary,
            primary_container: p.primary_container,
            on_primary_container: p.on_primary_container,
            secondary_container: p.secondary_container,
            on_secondary_container: p.on_secondary_container,
            surface: p.surface,
            surface_container_low: p.surface_container_low,
            surface_container: p.surface_container,
            surface_container_high: p.surface_container_high,
            surface_container_highest: p.surface_container_highest,
            on_surface: p.on_surface,
            on_surface_variant: p.on_surface_variant,
            outline: p.outline,
            outline_variant: p.outline_variant,
        }
    }
}

/// Complete light + dark theme scheme generated by the shared Rust perceptual color engine.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThemeScheme {
    pub seed_rgb: u32,
    pub achromatic: bool,
    pub light: FfiRolePalette,
    pub dark: FfiRolePalette,
}

impl From<core::ThemeScheme> for FfiThemeScheme {
    fn from(s: core::ThemeScheme) -> Self {
        let to_role = |p: core::RolePalette| FfiRolePalette {
            primary: p.primary,
            on_primary: p.on_primary,
            primary_container: p.primary_container,
            on_primary_container: p.on_primary_container,
            secondary_container: p.secondary_container,
            on_secondary_container: p.on_secondary_container,
            surface: p.surface,
            surface_container_low: p.surface_container_low,
            surface_container: p.surface_container,
            surface_container_high: p.surface_container_high,
            surface_container_highest: p.surface_container_highest,
            on_surface: p.on_surface,
            on_surface_variant: p.on_surface_variant,
            outline: p.outline,
            outline_variant: p.outline_variant,
        };
        Self {
            seed_rgb: s.seed_rgb,
            achromatic: s.achromatic,
            light: to_role(s.light),
            dark: to_role(s.dark),
        }
    }
}

/// Downsamples an RGBA8 image buffer to `<= 112×112`, trims borders, extracts the
/// perceptual seed (or detects a monochrome cover), and returns its [`FfiThemeScheme`].
#[uniffi::export]
pub fn extract_artwork_scheme(
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    cache_key: Option<String>,
) -> Option<FfiThemeScheme> {
    core::extract_artwork_scheme_rgba(&rgba, width, height, cache_key.as_deref()).map(Into::into)
}

/// Builds a complete light + dark [`FfiThemeScheme`] from a `0xRRGGBB` seed color.
#[uniffi::export]
pub fn theme_scheme_from_seed(seed_rgb: u32) -> FfiThemeScheme {
    core::scheme_from_seed_rgb(seed_rgb).into()
}

/// This install's secret for a platform ID that survives reinstalls (Android's
/// `ANDROID_ID`): a salted hash, for [`DeviceInfo::install_id`]. Neither it nor the raw
/// ID ever leaves the device; each peer gets its own install ID made from it, once a
/// pairing is confirmed. `None` for an empty input.
#[uniffi::export]
pub fn install_id_from(platform_id: String) -> Option<String> {
    core::install_id_from(&platform_id)
}

/// Moves a device key this phone can't open any more out of the way (it's kept,
/// under another name), so the next start makes a new one: after a backup was
/// restored to another phone, where the key that sealed it didn't come along.
/// Every PC has to be paired again then. Only while no node runs on `data_dir`,
/// and never because the key can't be read right now (a phone that wasn't
/// unlocked since it restarted): that would lose every pairing.
#[uniffi::export]
pub fn set_device_key_aside(data_dir: String) -> Result<()> {
    Ok(core::set_device_key_aside(std::path::Path::new(&data_dir))?)
}

/// What's new (#461), kept in `dir` (the app's data folder): at start, after
/// an update or on a first install, so the dot shows when an update brought
/// something not seen yet.
#[uniffi::export]
pub fn whats_new_note_start(dir: String, updated: bool) {
    nectarlink_core::whats_new::note_start(std::path::Path::new(&dir), updated);
}

/// Whether What's new has something not seen yet (the dot).
#[uniffi::export]
pub fn whats_new_pending(dir: String) -> bool {
    nectarlink_core::whats_new::pending(std::path::Path::new(&dir))
}

/// What's new as JSON: `{version, mode, groups: [{title, items, more}], pc}`,
/// one short line per change. `groups` is about the phone, `pc` (the same
/// shape) is what only the PC app has. In `language`, the app's as a BCP 47
/// tag, where the changelog is translated, else in English.
#[uniffi::export]
pub fn whats_new_json(dir: String, language: String) -> String {
    nectarlink_core::whats_new::phone_json(std::path::Path::new(&dir), &language)
}

/// What's new was opened: the dot goes, and what it showed stays to show again.
#[uniffi::export]
pub fn whats_new_mark_seen(dir: String) {
    nectarlink_core::whats_new::mark_seen(std::path::Path::new(&dir));
}

/// `app.nectarlink.android.core.AndroidContext.nativeInstall(context)`: gives the
/// core the application's `Context`, so it reads the phone's DNS servers
/// (see `nectarlink_core::install_android_context`). The library is loaded
/// with `System.loadLibrary` for this; JNA's calls use the same copy.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_nectarlink_android_core_AndroidContext_nativeInstall(
    env: *mut jni_sys::JNIEnv,
    _class: jni_sys::jclass,
    context: jni_sys::jobject,
) {
    // Set only once it worked, so a failed call can be tried again.
    static INSTALLED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut installed = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    if *installed || env.is_null() || context.is_null() {
        return;
    }
    // SAFETY: `env` is the calling thread's JNI environment (checked
    // non-null), valid for this call; the global reference keeps `context`
    // alive for good, and the JavaVM lives as long as the process.
    unsafe {
        let functions = &**env;
        let mut vm: *mut jni_sys::JavaVM = std::ptr::null_mut();
        if (functions.v1_1.GetJavaVM)(env, &mut vm) != jni_sys::JNI_OK || vm.is_null() {
            return;
        }
        let global = (functions.v1_1.NewGlobalRef)(env, context);
        if global.is_null() {
            return;
        }
        nectarlink_core::install_android_context(vm.cast(), global.cast());
    }
    *installed = true;
}

/// What a sent or received file's timeline `detail` says, for the app to say it in its own
/// language; `None` for one that isn't about files.
#[uniffi::export]
pub fn timeline_file_detail(detail: String) -> Option<TimelineFileDetail> {
    let d = nectarlink_core::FileDetail::parse(&detail)?;
    use nectarlink_core::FileDetailKind as K;
    Some(TimelineFileDetail {
        folder: d.what == K::Folder,
        recording: d.what == K::Recording,
        document: d.what == K::Document,
        count: d.count,
        partly_of: d.partly_of,
        localsend: d.localsend,
    })
}

/// See [`timeline_file_detail`]. With none of `folder`, `recording` and `document`: plain files.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelineFileDetail {
    pub folder: bool,
    pub recording: bool,
    pub document: bool,
    /// How many files, or for a recording how many markers.
    pub count: u32,
    /// With only some of the files there: how many it was to be.
    pub partly_of: Option<u32>,
    pub localsend: bool,
}

/// The counter of a doorbell ring over Bluetooth, when it was made with `key` and is
/// newer than `last`, the counter of the last one taken; none otherwise. Needs no node:
/// iOS can wake the app before there is one.
#[uniffi::export]
pub fn doorbell_check_ring(key: Vec<u8>, last: u64, ring: Vec<u8>) -> Option<u64> {
    core::doorbell::check_ring(&key.try_into().ok()?, last, &ring)
}

/// What to write to a PC's doorbell after each connection, or none when `key` isn't 32
/// bytes. `counter` is the last one used plus one, or the time in Unix milliseconds if
/// that's more.
#[uniffi::export]
pub fn doorbell_hello(key: Vec<u8>, counter: u64) -> Option<Vec<u8>> {
    Some(core::doorbell::hello(&key.try_into().ok()?, counter).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_words_keep_only_fixed_words() {
        assert_eq!(log_word("no_frame"), "no_frame");
        assert_eq!(log_word("PC offline: Bob's phone"), "offlineobsphone");
        assert_eq!(log_word(&"a".repeat(40)).len(), 32);
    }
}
