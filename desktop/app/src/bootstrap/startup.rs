// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use crate::*;

/// Rings the PC when a phone asks ("find my PC").
#[derive(Debug)]
pub(crate) struct DesktopPlatform;

impl Platform for DesktopPlatform {
    /// A phone cleared one of this PC's forwarded notifications (#705).
    fn dismiss_notification(&self, key: &str) -> Result<(), nectarlink_core::NotificationError> {
        if pc_notifications::dismiss(key) {
            Ok(())
        } else {
            Err(nectarlink_core::NotificationError::NotFound)
        }
    }

    fn diag_facts(&self) -> Option<(nectarlink_core::diag::report::DeviceFacts, Vec<(String, String)>)> {
        Some(bridge::report::own_facts())
    }
    fn start_ringing(&self) {
        ring_sound::ring();
    }
    fn stop_ringing(&self) {
        ring_sound::stop_ring();
    }
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        platform::clipboard::write(text)?;
        #[cfg(target_os = "macos")]
        mirror::note_remote_clipboard(text);
        Ok(())
    }
    fn set_clipboard_rich(&self, text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
        platform::clipboard::write_rich(text, html, rtf)?;
        #[cfg(target_os = "macos")]
        mirror::note_remote_clipboard(text);
        Ok(())
    }
    fn set_clipboard_private(&self, text: &str) -> Result<(), String> {
        platform::clipboard::write_private(text)
    }
    fn clear_clipboard_private(&self, text: &str) {
        platform::clipboard::clear_private(text);
    }
    fn set_clipboard_image(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        #[cfg(windows)]
        return platform::clipboard::write_received_image(mime, bytes, false);
        #[cfg(not(windows))]
        platform::clipboard::write_image(mime, bytes)
    }
    #[cfg(windows)]
    fn set_clipboard_image_no_history(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        platform::clipboard::write_received_image(mime, bytes, true)
    }
    #[cfg(windows)]
    fn set_clipboard_no_history(
        &self,
        text: &str,
        html: Option<&str>,
        rtf: Option<&str>,
    ) -> Result<(), String> {
        platform::clipboard::write_without_history(text, html, rtf)
    }
    #[cfg(windows)]
    fn unlock_from_phone(
        &self,
        phone: nectarlink_core::DeviceId,
    ) -> Result<(), nectarlink_core::unlock::FromPhoneRefusal> {
        platform::unlock::request_from_phone(phone)
    }
    #[cfg(target_os = "linux")]
    fn linux_unlock_from_phone(
        &self,
        phone: nectarlink_core::DeviceId,
    ) -> Result<(), nectarlink_core::unlock::FromPhoneRefusal> {
        platform::phone_unlock::start_from_phone(phone)
    }

    fn power(&self, action: PowerAction) -> Result<(), String> {
        links::power(action)
    }
    fn open_link(&self, _from: &nectarlink_core::DeviceId, url: &str) -> Result<(), String> {
        links::open_here(url)
    }
    fn media_command(
        &self,
        player: &str,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<(), MediaError> {
        platform::media_sessions::command(player, action, position)
    }
    #[cfg(target_os = "linux")]
    fn ordered_pc_mirror_control(&self) -> bool {
        // Screen sharing from PipeWire keeps one session open across switches.
        pc_mirror::wayland_session() || platform::gamescope::session()
    }
    fn mirror_requested(
        &self,
        peer: &nectarlink_core::DeviceId,
        options: &MirrorStart,
    ) -> Result<(), String> {
        if options.session != nectarlink_core::MIRROR_SCREEN {
            return Err("unsupported mirror session on PC".into());
        }
        pc_mirror::start(*peer, options.clone())
    }
    fn monitor_may_come_back(&self) -> bool {
        crate::pc_viewers::someone_is_here()
    }
    fn screen_is_anothers(&self, peer: &nectarlink_core::DeviceId) -> bool {
        pc_mirror::is_anothers(peer)
    }
    #[cfg(windows)]
    fn mirror_windows(&self, previews: bool) -> Vec<nectarlink_core::MirrorWindow> {
        platform::browser::shareable_windows(previews)
    }

    #[cfg(windows)]
    fn mirror_displays(
        &self,
        _peer: &nectarlink_core::DeviceId,
        want_previews: bool,
    ) -> Vec<nectarlink_core::MirrorDisplay> {
        static SNAPSHOTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let capture = want_previews.then(|| SNAPSHOTS.try_lock().ok()).flatten();
        platform::browser::use_physical_pixels();
        let displays = platform::displays::list();
        let labels = platform::displays::labels(&displays);
        // One that nobody looked at is off the desktop, and comes back when it's asked for.
        let away = platform::extra_monitor::away(&displays);
        // Numbers for all or for none, as for those that are there.
        let last = labels.iter().map(|label| label.number).max().flatten();
        let place = |primary: bool, left: i32, top: i32| (!primary, left, top);
        let mut all: Vec<_> = displays
            .into_iter()
            .zip(labels)
            .map(|(d, label)| {
                let display = nectarlink_core::MirrorDisplay {
                    id: platform::extra_monitor::id_of(d),
                    width: d.width(),
                    height: d.height(),
                    primary: d.primary,
                    preview: if capture.is_some() { pc_mirror::display_thumbnail(d) } else { Vec::new() },
                    number: label.number,
                    name: label.name,
                    is_virtual: label.is_virtual,
                };
                (place(d.primary, d.rect.left, d.rect.top), display)
            })
            .collect();
        all.extend(away.into_iter().zip(1..).filter_map(|(extra, further)| {
            let area = extra.away?.area;
            let display = nectarlink_core::MirrorDisplay {
                id: extra.id,
                width: area.width,
                height: area.height,
                primary: false,
                preview: Vec::new(),
                number: last
                    .map(|last| last + further)
                    .filter(|number| *number <= nectarlink_core::MirrorDisplay::MAX_NUMBER),
                name: extra.name,
                is_virtual: Some(true),
            };
            Some((place(false, area.left, area.top), display))
        }));
        // Each where it was before: of two alike, a viewer goes by that.
        all.sort_by_key(|(place, _)| *place);
        let most = nectarlink_protocol::messages::mirror::MAX_DISPLAYS;
        all.into_iter().take(most).map(|(_, display)| display).collect()
    }
    /// Only the monitors this phone's Wayland portal session was granted, and
    /// without previews: the portal offers no way to look at them first.
    #[cfg(target_os = "linux")]
    fn mirror_displays(
        &self,
        peer: &nectarlink_core::DeviceId,
        _want_previews: bool,
    ) -> Vec<nectarlink_core::MirrorDisplay> {
        pc_mirror::displays(peer)
    }
    fn mirror_stop_requested(&self, peer: &nectarlink_core::DeviceId, session: u32) {
        if session == nectarlink_core::MIRROR_SCREEN {
            pc_mirror::stop_for(peer);
        }
    }
    fn mirror_run_stopped(&self, peer: &nectarlink_core::DeviceId, session: u32, run: u64, asked_here: bool) {
        // What `peer` stopped sharing says so with its stream. What it sees of this PC goes on.
        if session == nectarlink_core::MIRROR_SCREEN && !asked_here {
            crate::pc_viewers::took_back(*peer, run);
            pc_mirror::stop_run(peer, run);
        }
    }
    fn mirror_keyframe_requested(&self, peer: &nectarlink_core::DeviceId, session: u32) {
        if session == nectarlink_core::MIRROR_SCREEN {
            pc_mirror::request_keyframe(peer);
        }
    }
    fn mirror_input(&self, peer: &nectarlink_core::DeviceId, session: u32, input: MirrorInput) {
        pc_mirror::handle_input(peer, session, input);
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn takes_pc_mouse(&self) -> bool {
        crate::pc_viewers::CONTROL
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn mirror_mouse(&self, peer: &nectarlink_core::DeviceId, mouse: nectarlink_core::MirrorMouse) {
        pc_mirror::handle_mouse(peer, mouse);
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn mirror_pen(&self, peer: &nectarlink_core::DeviceId, samples: &[nectarlink_core::PenSample]) {
        pc_mirror::handle_pen(peer, samples);
    }
    fn mirror_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
        session: u32,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MirrorSink>> {
        mirror::sink(peer, session)
    }
    fn mic_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MicSink>> {
        phone_mic::sink(peer)
    }
    fn call_audio_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MicSink>> {
        call_audio::sink(peer)
    }
    fn call_audio_test_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MicSink>> {
        call_audio_test::sink(peer)
    }
    fn call_audio_stop_requested(&self, peer: &nectarlink_core::DeviceId) {
        call_audio::end(*peer);
    }
    fn call_audio_lost(&self, peer: &nectarlink_core::DeviceId) {
        call_audio::lost(*peer);
    }
    fn mirror_volume_changed(&self, peer: &nectarlink_core::DeviceId, level: u8) {
        phone_sound::volume_from_phone(*peer, level);
    }
    fn phone_sound_asked(&self, peer: &nectarlink_core::DeviceId) {
        tracing::info!(peer = %peer.short(), "the phone asked to play its sound here");
        phone_sound::set_on(*peer, true);
    }
    fn phone_offers_screen(&self, peer: &nectarlink_core::DeviceId) {
        tracing::info!(peer = %peer.short(), "the phone asked to show its screen here");
        mirror::start_from_phone(*peer);
    }
    fn webcam_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::WebcamSink>> {
        webcam::sink(peer)
    }
    fn remote_input(
        &self,
        peer: &nectarlink_core::DeviceId,
        input: nectarlink_core::RemoteInput,
    ) -> Result<(), String> {
        // The magnifier answers whether it could: the phone shows "not available" otherwise.
        if let nectarlink_core::RemoteInput::Magnify { action } = input {
            return remote::magnify(peer, action);
        }
        remote::handle_input(peer, input)
    }
    fn remote_pad(
        &self,
        peer: &nectarlink_core::DeviceId,
        pad: Option<nectarlink_core::PadState>,
        wait: bool,
    ) -> Result<(), String> {
        match pad {
            Some(pad) => gamepad::set(*peer, pad, wait),
            None => {
                gamepad::off(*peer);
                Ok(())
            }
        }
    }
    #[cfg(windows)]
    fn remote_checked(&self, peer: &nectarlink_core::DeviceId) {
        remote::on_checked(peer);
    }
    #[cfg(windows)]
    fn secure_desktop_message(&self, peer: &nectarlink_core::DeviceId, env: nectarlink_protocol::Envelope) {
        platform::secure_desktop_service::relay::on_message(peer, env);
    }
    #[cfg(windows)]
    fn secure_desktop_peer_gone(&self, peer: &nectarlink_core::DeviceId) {
        platform::secure_desktop_service::relay::on_peer_gone(peer);
    }
    fn remote_hold(
        &self,
        peer: &nectarlink_core::DeviceId,
        hold: nectarlink_core::RemoteHold,
    ) -> Result<(), String> {
        remote::hold(peer, hold)
    }
    fn deck_press(&self, peer: &nectarlink_core::DeviceId, tile: &str) -> Result<(), String> {
        deck::handle_press(peer, tile)
    }
    fn set_pc_audio(
        &self,
        peer: &nectarlink_core::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_audio(peer, volume, muted)
    }
    fn set_pc_audio_by_keys(
        &self,
        peer: &nectarlink_core::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_audio_by_keys(peer, volume, muted)
    }
    fn set_pc_audio_output(&self, _peer: &nectarlink_core::DeviceId, id: &str) -> Result<(), String> {
        deck::handle_set_output(id)
    }
    fn pc_outputs(&self) -> Vec<nectarlink_core::PcOutput> {
        deck::outputs()
    }
    fn set_pc_output(
        &self,
        _peer: &nectarlink_core::DeviceId,
        id: &str,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_output_level(id, volume, muted)
    }
    fn watch_pc_outputs(&self, on: bool) {
        platform::audio::watch_outputs(on);
    }
    fn pc_backlights(&self) -> Vec<nectarlink_core::PcBacklight> {
        platform::brightness::displays()
    }
    fn set_pc_backlight(
        &self,
        _peer: &nectarlink_core::DeviceId,
        id: &str,
        brightness: u8,
    ) -> Result<(), String> {
        platform::brightness::set(id, brightness)
    }
    fn watch_pc_backlights(&self, on: bool) {
        deck::watch_brightness(on);
    }
    fn set_pc_radio(
        &self,
        _peer: &nectarlink_core::DeviceId,
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_radio(wifi, bluetooth)
    }
    // Another PC's mouse on this one (D432).
    fn pointer_enter(
        &self,
        peer: &nectarlink_core::DeviceId,
        edge: nectarlink_core::PointerEdge,
        y: f32,
    ) -> Result<nectarlink_core::PointerScreen, String> {
        pointer_in::enter(peer, edge, y)
    }
    fn pointer_move(&self, peer: &nectarlink_core::DeviceId, moved: nectarlink_core::PointerMove) {
        pointer_in::moved(peer, moved);
    }
    fn pointer_where(&self, peer: &nectarlink_core::DeviceId) -> Option<nectarlink_core::PointerAt> {
        pointer_in::at(peer)
    }
    fn pointer_leave(&self, peer: &nectarlink_core::DeviceId) {
        pointer_in::leave(peer);
    }
    fn storage_list(&self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        pc_storage::storage_list(path)
    }
    fn storage_open_read(&self, path: &str) -> Result<StorageReadFile, StorageError> {
        pc_storage::storage_open_read(path)
    }
}

/// Network changes come in bursts; tell the core once things settle.
pub(crate) fn watch_network() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    platform::net::watch(|| {
        if PENDING.swap(true, Ordering::AcqRel) {
            return;
        }
        core_host::spawn(async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            PENDING.store(false, Ordering::Release);
            core_host::refresh_wake().await;
            if let Some(node) = core_host::node() {
                tracing::debug!("network changed");
                node.network_changed().await;
            }
        });
    });
}

/// Phone notifications as Windows toasts, sent by "NectarLink" with the
/// app's icon (written as a PNG, which Windows needs as a file).
pub(crate) fn start_toasts() {
    let icon = core_host::host().data_dir.join("cache").join("nectarlink.png");
    platform::toast::start(icon, notifications::on_toast);
}

/// `--remove-user-entries`: [`remove_user_entries`] for the uninstaller.
#[cfg(windows)]
pub(crate) const REMOVE_USER_ENTRIES_ARG: &str = "--remove-user-entries";

/// Removes what the app set up in Windows: the "Send to" entries and the
/// notification sender registration. The uninstaller runs this with
/// administrator rights, and then the user's own things are left to a program
/// with the user's own rights.
pub(crate) fn uninstall() {
    tracing::info!("uninstalling");
    #[cfg(windows)]
    if let Err(e) = platform::unlock::unregister_hklm() {
        tracing::warn!(error = %e, "can't remove Phone unlock");
    }
    let _ = platform::vcam::unregister_hklm();
    #[cfg(windows)]
    if platform::elevated::has_more_rights_than_the_user() {
        let run = |exe: PathBuf| {
            platform::elevated::run_as_the_user(&exe, REMOVE_USER_ENTRIES_ARG, Duration::from_secs(30))
        };
        if let Err(e) = std::env::current_exe().map_err(|e| e.to_string()).and_then(run) {
            tracing::warn!(error = e, "can't remove this account's entries");
        }
        return;
    }
    remove_user_entries();
}

pub(crate) fn remove_user_entries() {
    // This account goes on with its own copy, which uses the same entries.
    #[cfg(windows)]
    if let Some(own) = platform::scope::own_copy_beside() {
        platform::autostart::hand_over_to(&own);
        return;
    }
    // First: the uninstaller doesn't wait long for this, and a full phone's folder takes a while.
    #[cfg(windows)]
    platform::extra_monitor::give_back_uninstalled(&default_data_dir());
    if let Err(e) = send_to::remove_all() {
        tracing::warn!(error = %e, "can't remove the Send to entries");
    }
    storage::unregister_all();
    platform::toast::unregister();
    platform::jumplist::unregister();
    startup::remove();
}

/// Marks this run as started and logs how the last one ended. A run that
/// ended badly without a crash record of its own may have crashed outside
/// Rust: its own note of that and Windows' record are looked for in the
/// background. Then this run notes such a crash too (#1099).
pub(crate) fn note_previous_run(diag_dir: &Path) {
    use nectarlink_core::diag::crash;
    let version = env!("CARGO_PKG_VERSION");
    use nectarlink_core::diag::health::{self, Code, Feature};
    health::init(diag_dir);
    // Before this run can write its own; it goes even after a clean run.
    let note = crash_events::take_note(diag_dir);
    crash_events::install(diag_dir);
    // The hardware video encoders the last run had in use, if it ended with one (#1282).
    #[cfg(windows)]
    let data_dir = diag_dir.parent().map(Path::to_path_buf);
    #[cfg(windows)]
    let encoders = data_dir.as_deref().map(platform::encoder_memory::take_in_use).unwrap_or_default();
    let Some(previous) = crash::begin_run(diag_dir, version, platform::uptime()) else { return };
    if previous.clean {
        return;
    }
    if let Some(record) = crash::crashed(&previous, &crash::records(diag_dir)) {
        tracing::warn!(sig = %record.sig, kind = %record.kind, version = %previous.version, "the last run crashed");
        health::count(Feature::Crash, Code::Ok);
        return;
    }
    // Asking Windows for its record of a crash starts a program, at the busiest time there is:
    // not after every ordinary shutdown.
    let told_to_end = previous.ending == Some(crash::Ending::Shutdown);
    std::thread::Builder::new()
        .name("crash-events".into())
        .spawn(move || match crash_events::native_crash_since(previous.started, &previous.version, note, told_to_end) {
            Some(record) => {
                tracing::warn!(sig = %record.sig, kind = %record.kind, version = %previous.version, "the last run crashed");
                // A crash in a vendor's video encoder: screen sharing steps around it from now on.
                #[cfg(windows)]
                if let Some(data_dir) = &data_dir {
                    platform::encoder_memory::blame_crash(
                        data_dir,
                        &encoders,
                        &record.location,
                        record.frames.as_deref(),
                        platform::encoder_memory::exception_code(&record.message),
                    );
                }
                crash::record(&record);
                health::count(Feature::Crash, Code::Ok);
            }
            None => {
                let code = previous.unclean_code(version);
                let why = code.map_or("not said", Code::as_str);
                tracing::info!(version = %previous.version, code = why, "the last run ended without quitting");
                if let Some(code) = code {
                    health::count(Feature::UncleanExit, code);
                }
            }
        })
        .ok();
}
