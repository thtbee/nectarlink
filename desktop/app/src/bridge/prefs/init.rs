// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Preferences::initialize` in steps: the settings read at startup set onto
//! the properties, then the change handlers connected one settings area at a
//! time. Every property is set before any handler is connected, so loading
//! runs no handler and rewrites nothing (`tests.rs` checks both steps).

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use super::{
    clipboard_excluded_apps_json, hidden_rail_pages_json, qobject, rail_devices_json, rail_pages_json,
    set_machine_auto_in_background,
};
use crate::{
    core_host,
    settings::{ColorMode, RecordingFormat, Settings},
};

impl qobject::Preferences {
    /// Sets every property from the settings read at startup, and hands the
    /// rest of the app its values. No handler is connected yet: nothing saves.
    pub(super) fn project_settings(mut self: Pin<&mut Self>, settings: Settings) {
        settings.apply_runtime();
        self.as_mut().set_theme(QString::from(settings.theme.name()));
        self.as_mut().set_seed(QString::from(&settings.seed));
        self.as_mut().set_color_mode(QString::from(match settings.color_mode {
            ColorMode::System => "system",
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
        }));
        self.as_mut().set_amoled(settings.amoled);
        self.as_mut().set_backdrop(settings.backdrop);
        self.as_mut().set_fluent_backdrop(QString::from(&settings.fluent_backdrop));
        self.as_mut().set_comb_motion(settings.comb_motion);
        self.as_mut().set_smooth_motion(settings.smooth_motion);
        self.as_mut().set_system_title_bar(settings.system_title_bar);
        self.as_mut().set_first_phone_off(QString::from(&settings.first_phone_off));
        self.as_mut().set_close_to_tray(settings.close_to_tray);
        self.as_mut().set_close_choice_made(settings.close_choice_made);
        self.as_mut().set_hide_tray_icon(settings.hide_tray_icon);
        self.as_mut().set_tray_one_colour(settings.tray_one_colour);
        self.as_mut().set_tray_left_click(QString::from(&settings.tray_left_click));
        self.as_mut().set_tray_double_click(QString::from(&settings.tray_double_click));
        self.as_mut().set_tray_middle_click(QString::from(&settings.tray_middle_click));
        self.as_mut().set_tray_middle_double_click(QString::from(&settings.tray_middle_double_click));
        self.as_mut().set_tray_wheel(QString::from(&settings.tray_wheel));
        self.as_mut().set_tray_hover(QString::from(&settings.tray_hover));
        self.as_mut().set_media_tray(settings.media_tray);
        self.as_mut().set_media_tray_keep(settings.media_tray_keep);
        self.as_mut().set_media_tray_hover(QString::from(&settings.media_tray_hover));
        self.as_mut().set_media_tray_wheel(QString::from(&settings.media_tray_wheel));
        self.as_mut().set_media_tray_left_click(QString::from(&settings.media_tray_left_click));
        self.as_mut().set_media_tray_double_click(QString::from(&settings.media_tray_double_click));
        self.as_mut().set_media_tray_middle_click(QString::from(&settings.media_tray_middle_click));
        self.as_mut()
            .set_media_tray_middle_double_click(QString::from(&settings.media_tray_middle_double_click));
        self.as_mut().set_skip_seconds(i32::from(settings.skip_seconds));
        self.as_mut().set_detailed_log(settings.detailed_log);
        self.as_mut().set_local_contacts_system(settings.local_contacts_system);
        self.as_mut().set_auto_clipboard(settings.auto_clipboard);
        crate::clipboard::set_auto_send(settings.auto_clipboard);
        self.as_mut().set_clipboard_history(settings.clipboard_history);
        crate::clipboard::set_history_enabled(settings.clipboard_history);
        self.as_mut().set_clipboard_move_to_top(settings.clipboard_move_to_top);
        crate::clipboard::set_move_to_top(settings.clipboard_move_to_top);
        let offline_retry =
            crate::settings::normalize_offline_clipboard_retry(&settings.offline_clipboard_retry);
        self.as_mut().set_offline_clipboard_retry(QString::from(offline_retry));
        crate::clipboard::set_offline_retry(offline_retry);
        self.as_mut().set_suggest_clipboard_actions(settings.suggest_clipboard_actions);
        crate::clipboard::set_suggest_actions(settings.suggest_clipboard_actions);
        self.as_mut().set_auto_copy_otp(settings.auto_copy_otp);
        crate::notifications::set_auto_copy_otp(settings.auto_copy_otp);
        self.as_mut().set_open_notifications_in_app(settings.open_notifications_in_app);
        crate::notifications::set_open_in_app(settings.open_notifications_in_app);
        self.as_mut().set_app_icon_badge(settings.app_icon_badge);
        crate::app_badge::set_enabled(settings.app_icon_badge);
        self.as_mut().set_clear_copied_otp(settings.clear_copied_otp);
        crate::otp::set_clear_copied(settings.clear_copied_otp);
        self.as_mut().set_mark_read_on_phone(settings.mark_read_on_phone);
        crate::messages::set_mark_read_on_phone(settings.mark_read_on_phone);
        self.as_mut().set_show_chat_apps_in_messages(settings.show_chat_apps_in_messages);
        crate::messages::set_show_chat_apps(settings.show_chat_apps_in_messages);
        self.as_mut().set_call_media(QString::from(&settings.call_media));
        self.as_mut().set_call_media_skip_quiet(settings.call_media_skip_quiet);
        self.as_mut().set_exclusive_playback(settings.exclusive_playback);
        crate::media::set_exclusive_playback(settings.exclusive_playback);
        self.as_mut().set_discord_presence(settings.discord_presence);
        self.as_mut().set_discord_cover(settings.discord_cover);
        crate::discord_presence::set_covers_enabled(settings.discord_cover);
        crate::discord_presence::set_enabled(settings.discord_presence);
        self.as_mut().set_mute_while_watched(settings.mute_while_watched);
        self.as_mut().set_boost_phone_speaker(settings.boost_phone_speaker);
        self.as_mut().set_pc_screen_resolution(crate::settings::sane_pc_screen_resolution(
            settings.pc_screen_resolution,
        ));
        self.as_mut().set_pc_screen_fps(crate::settings::sane_pc_screen_fps(settings.pc_screen_fps));
        self.as_mut().set_extra_monitor_follows(settings.extra_monitor_follows);
        self.as_mut().set_own_name(QString::from(&settings.own_name));
        self.as_mut().set_language(QString::from(&settings.language));
        self.as_mut().set_layout_direction(QString::from(&settings.layout_direction));
        let shown = crate::i18n::effective(&settings.language);
        self.as_mut().set_default_native_text(crate::i18n::native_text_here(
            "auto",
            &shown,
            settings.theme.name(),
        ));
        self.as_mut().set_ui_language(QString::from(&shown));
        self.as_mut().set_media_time(QString::from(&settings.media_time));
        self.as_mut().set_media_view(QString::from(&settings.media_view));
        self.as_mut().set_media_layout(QString::from(&settings.media_layout));
        self.as_mut().set_media_show_open_app(settings.media_show_open_app);
        self.as_mut().set_media_active_at_bottom(settings.media_active_at_bottom);
        self.as_mut().set_media_solid_colour(settings.media_solid_colour);
        self.as_mut().set_media_player_order(QString::from(&settings.media_player_order));
        let custom_order =
            serde_json::to_string(&settings.media_player_custom_order).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_media_player_custom_order(QString::from(&custom_order));
        self.as_mut().set_settings_layout(QString::from(&settings.settings_layout));
        self.as_mut().set_settings_layout_offer(settings.settings_layout_offer);
        self.as_mut().rust_mut().settings_layout_offer_done = settings.settings_layout_offer_done;
        crate::pc_mute::set_wanted(settings.mute_while_watched);
        crate::pc_audio_stream::set_boost(settings.boost_phone_speaker);
        crate::calls::set_call_media(&settings.call_media, settings.call_media_skip_quiet);
        self.as_mut().set_sync_dnd(settings.sync_dnd);
        self.as_mut().set_notification_media(QString::from(&settings.notification_media));
        self.as_mut().set_own_popup_seconds(settings.own_popup_seconds);
        crate::media_interruptions::set_notification_media(&settings.notification_media);
        crate::notifications::set_sync_dnd(settings.sync_dnd);
        self.as_mut().set_enter_sends(settings.enter_sends);
        // On already (0.1.7): chosen by hand, so there's nothing to ask.
        self.as_mut().set_enter_sends_asked(settings.enter_sends_asked || settings.enter_sends);
        self.as_mut().set_right_click_long_press(settings.right_click_long_press);
        self.as_mut().set_mirror_mouse(settings.mirror_mouse);
        self.as_mut().set_phone_desktop(settings.phone_desktop);
        self.as_mut().set_hide_mirror_toolbar(settings.hide_mirror_toolbar);
        self.as_mut().set_mirror_toolbar_bottom(settings.mirror_toolbar_bottom);
        self.as_mut().set_mirror_toolbar_left(settings.mirror_toolbar_left);
        self.as_mut().set_mirror_toolbar_outside(settings.mirror_toolbar_outside);
        self.as_mut().set_mirror_toolbar_layout(QString::from(settings.mirror_toolbar_layout.name()));
        self.as_mut().set_quiet_when_locked(settings.quiet_when_locked);
        crate::notifications::set_quiet_when_locked(settings.quiet_when_locked);
        self.as_mut().set_hold_when_locked(settings.hold_when_locked);
        crate::notifications::set_hold_when_locked(settings.hold_when_locked);
        self.as_mut().set_notification_sound(settings.notification_sound);
        self.as_mut().set_send_to_menu(settings.send_to_menu);
        self.as_mut().set_auto_update(settings.auto_update);
        self.as_mut().set_install_updates(settings.install_updates);
        self.as_mut().set_daily_count(settings.daily_count);
        // Shown as the channel in use, whether picked or the build's own.
        let channel =
            crate::version::Channel::parse(&settings.update_channel).unwrap_or_else(crate::updater::channel);
        self.as_mut().set_update_channel(QString::from(channel.as_str()));
        self.as_mut().set_battery_alerts(settings.battery_alerts);
        self.as_mut().set_disconnect_alerts(settings.disconnect_alerts);
        crate::disconnect_alerts::set_enabled(settings.disconnect_alerts);
        self.as_mut().set_battery_full_threshold(i32::from(settings.battery_full_threshold));
        self.as_mut().set_battery_low_threshold(i32::from(settings.battery_low_threshold));
        self.as_mut().set_phone_sound_buffer_ms(i32::from(settings.phone_sound_buffer_ms));
        self.as_mut().set_ui_scale(i32::from(settings.ui_scale));
        self.as_mut().set_text_size(i32::from(settings.text_size));
        // A face picked before the list showed families only is its family (#733).
        let font_family =
            crate::fonts::family_of(&settings.font_family, crate::bridge::native::ffi::font_family_installed);
        self.as_mut().set_font_family(QString::from(&font_family));
        self.as_mut().set_text_rendering(QString::from(&settings.text_rendering));
        self.as_mut().set_reduce_motion(QString::from(&settings.reduce_motion));
        self.as_mut().set_phone_picture(QString::from(&settings.phone_picture));
        crate::phone_picture::set_mode(&settings.phone_picture);
        self.as_mut().set_system_font(QString::from(&crate::bridge::native::ffi::system_ui_font()));
        self.as_mut().set_rail_devices(rail_devices_json(&settings.rail_devices));
        self.as_mut().set_rail_pages(rail_pages_json(&settings.rail_pages));
        self.as_mut().set_rail_pages_custom(!crate::settings::is_default_rail_pages(&settings.rail_pages));
        self.as_mut().set_hidden_rail_pages(hidden_rail_pages_json(&settings.hidden_rail_pages));
        let start_effective = crate::startup::effective(settings.start_with_windows);
        self.as_mut().set_start_with_windows(start_effective);
        self.as_mut().rust_mut().start_choice = settings.start_with_windows;
        let effective_folder = crate::recordings::effective_folder(settings.recordings_folder.as_deref());
        self.as_mut().set_recordings_folder(QString::from(&effective_folder.to_string_lossy().into_owned()));
        self.as_mut().set_recordings_folder_is_default(settings.recordings_folder.is_none());
        self.as_mut().rust_mut().custom_recordings_folder = settings.recordings_folder.clone();
        self.as_mut().set_recordings_format(QString::from(settings.recordings_format.as_str()));
        self.as_mut().show_ring_sound(settings.ring_sound.clone());
        self.as_mut().show_received_folder();
        self.as_mut().show_phones_folder();
        self.as_mut()
            .set_timeline_retention_days(i32::try_from(settings.timeline_retention_days).unwrap_or(i32::MAX));
        self.as_mut()
            .set_chat_retention_days(i32::try_from(settings.chat_retention_days).unwrap_or(i32::MAX));
        self.as_mut().set_start_empty(QString::from(&settings.start_empty));
        self.as_mut().set_continuity_photo_hotkey(QString::from(&settings.continuity_photo_hotkey));
        self.as_mut().set_continuity_scan_hotkey(QString::from(&settings.continuity_scan_hotkey));
        self.as_mut().set_command_palette_hotkey(QString::from(&settings.command_palette_hotkey));
        self.as_mut().set_shelf_hotkey(QString::from(&settings.shelf_hotkey));
        self.as_mut().set_shelf_controls(QString::from(
            &serde_json::to_string(&settings.shelf_controls).unwrap_or_default(),
        ));
        self.as_mut().set_shelf_geometry(QString::from(
            &serde_json::to_string(&settings.shelf_geometry).unwrap_or_default(),
        ));
        self.as_mut().set_type_otp_hotkey_on(settings.type_otp_hotkey_on);
        self.as_mut().set_type_otp_hotkey(QString::from(&settings.type_otp_hotkey));
        self.as_mut().set_beside_switch_hotkey(QString::from(&settings.beside_switch_hotkey));
        self.as_mut().set_beside_left_hotkey(QString::from(&settings.beside_left_hotkey));
        self.as_mut().set_beside_right_hotkey(QString::from(&settings.beside_right_hotkey));
        self.as_mut().set_beside_top_hotkey(QString::from(&settings.beside_top_hotkey));
        self.as_mut().set_mouse_stays_hotkey(QString::from(&settings.mouse_stays_hotkey));
        self.as_mut().set_lock_phone_hotkey(QString::from(&settings.lock_phone_hotkey));
        self.as_mut().set_mirror_back_hotkey(QString::from(&settings.mirror_back_hotkey));
        self.as_mut().set_mirror_home_hotkey(QString::from(&settings.mirror_home_hotkey));
        self.as_mut().set_mirror_recents_hotkey(QString::from(&settings.mirror_recents_hotkey));
        self.as_mut().set_mirror_notifications_hotkey(QString::from(&settings.mirror_notifications_hotkey));
        self.as_mut().set_taken_hotkeys(QString::from(&crate::hotkey_keys::taken().join("\n")));
        crate::otp::set_type_shortcut(settings.type_otp_hotkey_on, &settings.type_otp_hotkey);
        self.as_mut().set_agent_access_enabled(settings.agent_access_enabled);
        self.as_mut().set_agent_read_only(settings.agent_read_only);
        self.as_mut().set_local_api_enabled(settings.local_api_enabled);
        self.as_mut().set_local_api_port(i32::from(settings.local_api_port));
        self.as_mut().set_local_api_private(settings.local_api_private);
        let token_path = crate::local_api::token_file_path();
        self.as_mut().set_local_api_token_path(QString::from(&token_path.to_string_lossy().into_owned()));
        self.as_mut().set_clipboard_auto_copy_received_files(settings.clipboard_auto_copy_received_files);
        self.as_mut().set_open_shared_files(settings.open_shared_files);
        self.as_mut().set_screen_edge_drop(settings.screen_edge_drop);
        self.as_mut().set_screen_edge_drop_side(QString::from(&settings.screen_edge_drop_side));
        self.as_mut().set_sync_wifi_only(settings.sync_wifi_only);
        self.as_mut().set_folder_sync_interval_secs(crate::folder_sync::sane_interval_secs(
            settings.folder_sync_interval_secs,
        ) as i32);
        self.as_mut().set_sync_passwords(settings.sync_passwords);
        self.as_mut().set_smaller_copied_photo_png(settings.smaller_copied_photo_png);
        self.as_mut().set_clipboard_excluded_apps_supported(cfg!(windows));
        self.as_mut().set_clipboard_excluded_apps(clipboard_excluded_apps_json(
            &settings.clipboard_excluded_apps,
            &settings.clipboard_history_excluded_apps,
            false,
        ));
        self.as_mut().set_keep_popups_paused(settings.keep_popups_paused);
        self.as_mut().set_usb_debugging(settings.usb_debugging);
        self.as_mut().set_bluetooth_link(settings.bluetooth_link);
        self.as_mut().set_notification_history_days(settings.notification_history_days as i32);
        self.as_mut().set_notification_badge_all(settings.notification_badge_all);
        self.as_mut().set_mirror_quality(QString::from(crate::settings::mirror_quality().name()));
        self.as_mut().set_mirror_fps(crate::settings::sane_mirror_fps(settings.mirror_fps) as i32);
        self.as_mut().set_flow_follow_clipboard(settings.flow_follow_clipboard);
        self.as_mut().set_nectar_island(settings.nectar_island);
        self.as_mut().set_nectar_island_calls(settings.nectar_island_calls);
        self.as_mut().set_nectar_island_transfers(settings.nectar_island_transfers);
        self.as_mut().set_nectar_island_media(settings.nectar_island_media);
        self.as_mut().set_nectar_island_notifications(settings.nectar_island_notifications);
        self.as_mut().set_nectar_island_edge(QString::from(&settings.nectar_island_edge));
        self.as_mut().set_nectar_island_position(QString::from(&settings.nectar_island_position));
        self.as_mut().set_nectar_island_look(QString::from(&settings.nectar_island_look));
        self.as_mut().set_nectar_island_pc_media(settings.nectar_island_pc_media);
        self.as_mut().set_nectar_island_step_aside(settings.nectar_island_step_aside);
        self.as_mut().set_nectar_island_show(QString::from(&settings.nectar_island_show));
        self.as_mut().set_nectar_island_small(settings.nectar_island_small);
        self.as_mut().set_nectar_island_size(i32::from(settings.nectar_island_size));
        self.as_mut().set_menu_bar_status(settings.menu_bar_status);
        self.as_mut().set_stream_pc_audio_to_phone(settings.stream_pc_audio_to_phone);
        self.as_mut().set_share_pc_storage(settings.share_pc_storage);
        self.as_mut().set_forward_pc_notifications_to_phone(settings.forward_pc_notifications_to_phone);
        self.as_mut().set_beside_places(QString::from(
            &serde_json::to_string(&settings.beside_places).unwrap_or_else(|_| "[]".into()),
        ));
        self.as_mut().set_hide_cursor_on_phone(settings.hide_cursor_on_phone);
        self.as_mut().set_mouse_stays_here(settings.mouse_stays_here);
        self.as_mut().set_beside_options(QString::from(
            &serde_json::to_string(&settings.beside_options).unwrap_or_else(|_| "{}".into()),
        ));
        self.as_mut().set_away_mode(settings.away_mode);
        self.as_mut().set_network_interface(QString::from(&settings.network_interface));
        self.as_mut().set_walkthrough_completed(settings.walkthrough_completed);
        self.as_mut().set_walkthrough_step(i32::from(settings.walkthrough_step.min(6)));
        self.as_mut().set_whats_new_dismissed(settings.whats_new_dismissed);
        self.as_mut().rust_mut().seen_new_settings = settings.seen_new_settings.clone();
        self.as_mut()
            .set_new_settings(QString::from(&crate::new_settings::json(&settings.seen_new_settings)));
        self.as_mut().set_hive_invite_dismissed(settings.hive_invite_dismissed);
        self.as_mut().set_star_prompt_done(settings.star_prompt_done);
        self.as_mut().set_star_prompt_updated(settings.star_prompt_updated);
        self.as_mut().set_star_prompt_minutes(settings.star_prompt_minutes.min(i32::MAX as u32) as i32);
        self.as_mut().set_community_prompt_done(settings.community_prompt_done);
        self.as_mut().set_community_prompt_due(settings.community_prompt_due);
        self.as_mut().set_community_prompt_count(settings.community_prompt_count.min(100) as i32);
        self.as_mut().rust_mut().community_prompt_at = settings.community_prompt_at;
        let folder_rules_json =
            serde_json::to_string(&settings.folder_sync_rules).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_folder_sync_rules_json(QString::from(&folder_rules_json));
        let automation_rules_json =
            serde_json::to_string(&settings.automation_rules).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_automation_rules_json(QString::from(&automation_rules_json));
        self.as_mut().set_window_screen(QString::from(settings.window_screen.as_deref().unwrap_or("")));
        self.as_mut().set_has_window_position(settings.window_x.is_some() && settings.window_y.is_some());
        self.as_mut().set_window_x(settings.window_x.unwrap_or(0));
        self.as_mut().set_window_y(settings.window_y.unwrap_or(0));
        self.as_mut().set_window_width(settings.window_width as i32);
        self.as_mut().set_window_height(settings.window_height as i32);
        self.as_mut().set_window_maximized(settings.window_maximized);
        self.as_mut().set_hide_from_screen_capture_supported(
            crate::bridge::native::ffi::hide_from_screen_capture_supported(),
        );
        self.as_mut().set_hide_from_screen_capture(settings.hide_from_screen_capture);
        self.as_mut().set_clear_photo_thumbnails_on_disconnect(settings.clear_photo_thumbnails_on_disconnect);
        self.as_mut().set_iphone_photos_as_jpeg(settings.iphone_photos_as_jpeg);
        crate::platform::tray::update_hotkeys(
            &settings.continuity_photo_hotkey,
            &settings.continuity_scan_hotkey,
            &settings.command_palette_hotkey,
            &settings.shelf_hotkey,
        );
        crate::platform::tray::set_beside_hotkeys(crate::beside_shortcuts::Keys::of(&settings));
        crate::recordings::init(&settings);
    }

    /// Theme, colours and motion, and how the media and settings pages are laid out.
    pub(super) fn connect_appearance(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_theme_changed(|mut p| {
                let theme = String::from(&p.theme);
                let language = String::from(&p.ui_language);
                crate::i18n::apply_text_rendering(&String::from(&p.text_rendering), &language, &theme);
                p.as_mut().set_default_native_text(crate::i18n::native_text_here("auto", &language, &theme));
                p.save();
            })
            .release();
        self.as_mut().on_seed_changed(|p| p.save()).release();
        self.as_mut().on_color_mode_changed(|p| p.save()).release();
        self.as_mut().on_amoled_changed(|p| p.save()).release();
        self.as_mut().on_backdrop_changed(|p| p.save()).release();
        self.as_mut().on_fluent_backdrop_changed(|p| p.save()).release();
        self.as_mut().on_comb_motion_changed(|p| p.save()).release();
        self.as_mut()
            .on_smooth_motion_changed(|p| {
                crate::bridge::native::ffi::pace_animations(p.smooth_motion);
                p.save();
            })
            .release();
        self.as_mut().on_system_title_bar_changed(|p| p.save()).release();
        self.as_mut().on_first_phone_off_changed(|p| p.save()).release();
        self.as_mut().on_media_time_changed(|p| p.save()).release();
        self.as_mut().on_media_view_changed(|p| p.save()).release();
        self.as_mut().on_media_layout_changed(|p| p.save()).release();
        self.as_mut().on_media_show_open_app_changed(|p| p.save()).release();
        self.as_mut().on_media_active_at_bottom_changed(|p| p.save()).release();
        self.as_mut().on_media_solid_colour_changed(|p| p.save()).release();
        self.as_mut().on_media_player_order_changed(|p| p.save()).release();
        self.as_mut().on_media_player_custom_order_changed(|p| p.save()).release();
        self.as_mut().on_settings_layout_changed(|p| p.save()).release();
    }

    /// Closing to the tray, and what the tray icons do on each click.
    pub(super) fn connect_tray(mut self: Pin<&mut Self>) {
        self.as_mut().on_close_to_tray_changed(|p| p.save()).release();
        self.as_mut().on_close_choice_made_changed(|p| p.save()).release();
        self.as_mut()
            .on_hide_tray_icon_changed(|p| {
                crate::settings::set_hide_tray_icon(p.hide_tray_icon);
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_one_colour_changed(|p| {
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                crate::platform::tray::set_one_colour(p.tray_one_colour);
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_left_click_changed(|p| {
                crate::settings::set_tray_left_click(&String::from(&p.tray_left_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_double_click_changed(|p| {
                crate::settings::set_tray_double_click(&String::from(&p.tray_double_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_middle_click_changed(|p| {
                crate::settings::set_tray_middle_click(&String::from(&p.tray_middle_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_middle_double_click_changed(|p| {
                crate::settings::set_tray_middle_double_click(&String::from(&p.tray_middle_double_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_wheel_changed(|p| {
                crate::settings::set_tray_wheel(&String::from(&p.tray_wheel));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_hover_changed(|p| {
                crate::settings::set_tray_hover(&String::from(&p.tray_hover));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_changed(|p| {
                crate::settings::set_media_tray(p.media_tray, p.media_tray_keep);
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_keep_changed(|p| {
                crate::settings::set_media_tray(p.media_tray, p.media_tray_keep);
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_hover_changed(|p| {
                crate::settings::set_media_tray_hover(&String::from(&p.media_tray_hover));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_wheel_changed(|p| {
                crate::settings::set_media_tray_wheel(&String::from(&p.media_tray_wheel));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_left_click_changed(|p| {
                crate::settings::set_media_tray_left_click(&String::from(&p.media_tray_left_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_double_click_changed(|p| {
                crate::settings::set_media_tray_double_click(&String::from(&p.media_tray_double_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_middle_click_changed(|p| {
                crate::settings::set_media_tray_middle_click(&String::from(&p.media_tray_middle_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_middle_double_click_changed(|p| {
                crate::settings::set_media_tray_middle_double_click(&String::from(
                    &p.media_tray_middle_double_click,
                ));
                p.save();
            })
            .release();
        self.as_mut()
            .on_skip_seconds_changed(|p| {
                crate::settings::set_skip_seconds(u16::try_from(p.skip_seconds).unwrap_or_default());
                p.save();
            })
            .release();
    }

    /// Detailed logging and the system's contacts.
    pub(super) fn connect_logging_and_contacts(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_detailed_log_changed(|p| {
                crate::logging::set_detailed(p.detailed_log);
                p.save();
            })
            .release();
        self.as_mut()
            .on_local_contacts_system_changed(|p| {
                crate::local_contacts::configure(p.local_contacts_system);
                p.save();
            })
            .release();
    }

    /// Sending and keeping what's copied, and copied one-time codes.
    pub(super) fn connect_clipboard(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_auto_clipboard_changed(|p| {
                crate::clipboard::set_auto_send(p.auto_clipboard);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clipboard_history_changed(|p| {
                crate::clipboard::set_history_enabled(p.clipboard_history);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clipboard_move_to_top_changed(|p| {
                crate::clipboard::set_move_to_top(p.clipboard_move_to_top);
                p.save();
            })
            .release();
        self.as_mut()
            .on_offline_clipboard_retry_changed(|mut p| {
                let raw = String::from(&p.offline_clipboard_retry);
                let normalized = crate::settings::normalize_offline_clipboard_retry(&raw);
                if raw != normalized {
                    p.as_mut().set_offline_clipboard_retry(QString::from(normalized));
                    return;
                }
                crate::clipboard::set_offline_retry(normalized);
                p.save();
            })
            .release();
        self.as_mut()
            .on_suggest_clipboard_actions_changed(|p| {
                crate::clipboard::set_suggest_actions(p.suggest_clipboard_actions);
                p.save();
            })
            .release();
        self.as_mut()
            .on_auto_copy_otp_changed(|p| {
                crate::notifications::set_auto_copy_otp(p.auto_copy_otp);
                p.save();
            })
            .release();
        self.as_mut()
            .on_open_notifications_in_app_changed(|p| {
                crate::notifications::set_open_in_app(p.open_notifications_in_app);
                p.save();
            })
            .release();
        self.as_mut()
            .on_app_icon_badge_changed(|p| {
                crate::app_badge::set_enabled(p.app_icon_badge);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clear_copied_otp_changed(|p| {
                crate::otp::set_clear_copied(p.clear_copied_otp);
                p.save();
            })
            .release();
        self.as_mut()
            .on_type_otp_hotkey_on_changed(|p| {
                crate::otp::set_type_shortcut(p.type_otp_hotkey_on, &String::from(&p.type_otp_hotkey));
                p.save();
            })
            .release();
        self.as_mut()
            .on_type_otp_hotkey_changed(|p| {
                crate::otp::set_type_shortcut(p.type_otp_hotkey_on, &String::from(&p.type_otp_hotkey));
                p.save();
            })
            .release();
    }

    /// Messages, the app's language and this PC's name.
    pub(super) fn connect_messages_and_language(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_mark_read_on_phone_changed(|p| {
                crate::messages::set_mark_read_on_phone(p.mark_read_on_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_show_chat_apps_in_messages_changed(|p| {
                crate::messages::set_show_chat_apps(p.show_chat_apps_in_messages);
                p.save();
            })
            .release();
        self.as_mut()
            .on_language_changed(|mut p| {
                let shown =
                    crate::i18n::install(&String::from(&p.language), &String::from(&p.layout_direction));
                let theme = String::from(&p.theme);
                crate::i18n::apply_text_rendering(&String::from(&p.text_rendering), &shown, &theme);
                p.as_mut().set_default_native_text(crate::i18n::native_text_here("auto", &shown, &theme));
                p.as_mut().set_ui_language(QString::from(&shown));
                // The Deck's tile states and actions are put into words in Rust,
                // so QML's own retranslation doesn't reach them.
                if let Some(host) = crate::core_host::try_host() {
                    host.hub.update(|_| crate::state::Changes::DECK);
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_layout_direction_changed(|p| {
                crate::i18n::apply_direction(
                    &String::from(&p.ui_language),
                    &String::from(&p.layout_direction),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_own_name_changed(|p| {
                crate::settings::set_own_name(String::from(&p.own_name).trim().to_owned());
                crate::core_host::rename_this_pc();
                p.save();
            })
            .release();
    }

    /// Muting while watched, this PC's screen on the phone, playback and calls.
    pub(super) fn connect_media_and_calls(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_mute_while_watched_changed(|p| {
                crate::pc_mute::set_wanted(p.mute_while_watched);
                p.save();
            })
            .release();
        self.as_mut()
            .on_boost_phone_speaker_changed(|p| {
                crate::pc_audio_stream::set_boost(p.boost_phone_speaker);
                p.save();
            })
            .release();
        self.as_mut()
            .on_pc_screen_resolution_changed(|p| {
                crate::settings::set_pc_screen_quality(p.pc_screen_resolution, p.pc_screen_fps);
                p.save();
            })
            .release();
        self.as_mut()
            .on_pc_screen_fps_changed(|p| {
                crate::settings::set_pc_screen_quality(p.pc_screen_resolution, p.pc_screen_fps);
                p.save();
            })
            .release();
        self.as_mut()
            .on_extra_monitor_follows_changed(|p| {
                crate::settings::set_extra_monitor_follows(p.extra_monitor_follows);
                p.save();
            })
            .release();
        self.as_mut()
            .on_exclusive_playback_changed(|p| {
                crate::media::set_exclusive_playback(p.exclusive_playback);
                p.save();
            })
            .release();
        self.as_mut()
            .on_discord_presence_changed(|p| {
                crate::discord_presence::set_enabled(p.discord_presence);
                p.save();
            })
            .release();
        self.as_mut()
            .on_discord_cover_changed(|p| {
                crate::discord_presence::set_covers_enabled(p.discord_cover);
                p.save();
            })
            .release();
        self.as_mut()
            .on_call_media_changed(|p| {
                crate::calls::set_call_media(&String::from(&p.call_media), p.call_media_skip_quiet);
                p.save();
            })
            .release();
        self.as_mut()
            .on_call_media_skip_quiet_changed(|p| {
                crate::calls::set_call_media(&String::from(&p.call_media), p.call_media_skip_quiet);
                p.save();
            })
            .release();
    }

    /// Notifications while this PC is locked, and their sound.
    pub(super) fn connect_notifications(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_hold_when_locked_changed(|p| {
                crate::notifications::set_hold_when_locked(p.hold_when_locked);
                p.save();
            })
            .release();
        self.as_mut()
            .on_notification_sound_changed(|p| {
                crate::platform::toast::set_sound(p.notification_sound);
                p.save();
            })
            .release();
        self.as_mut()
            .on_quiet_when_locked_changed(|p| {
                crate::notifications::set_quiet_when_locked(p.quiet_when_locked);
                p.save();
            })
            .release();
    }

    /// Enter and long press on the phone, and the mirror window's toolbar.
    pub(super) fn connect_input_and_mirror_toolbar(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_enter_sends_changed(|mut p| {
                crate::settings::set_enter_sends(p.enter_sends);
                p.as_mut().set_enter_sends_asked(true);
                p.save();
            })
            .release();
        self.as_mut().on_enter_sends_asked_changed(|p| p.save()).release();
        self.as_mut().on_right_click_long_press_changed(|p| p.save()).release();
        self.as_mut().on_mirror_mouse_changed(|p| p.save()).release();
        self.as_mut().on_phone_desktop_changed(|p| p.save()).release();
        self.as_mut().on_hide_mirror_toolbar_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_bottom_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_left_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_outside_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_layout_changed(|p| p.save()).release();
    }

    /// Media paused for notifications, and Do Not Disturb in step.
    pub(super) fn connect_interruptions(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_notification_media_changed(|p| {
                crate::media_interruptions::set_notification_media(&String::from(&p.notification_media));
                p.save();
            })
            .release();
        self.as_mut().on_own_popup_seconds_changed(|p| p.save()).release();
        self.as_mut()
            .on_sync_dnd_changed(|p| {
                crate::notifications::set_sync_dnd(p.sync_dnd);
                p.save();
            })
            .release();
    }

    /// The Send to menu, updates and the daily count.
    pub(super) fn connect_send_to_and_updates(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_send_to_menu_changed(|p| {
                crate::send_to::set_enabled(p.send_to_menu);
                p.save();
            })
            .release();
        self.as_mut()
            .on_auto_update_changed(|p| {
                crate::updater::set_auto(p.auto_update);
                set_machine_auto_in_background(p.auto_update && p.install_updates);
                p.save();
            })
            .release();
        self.as_mut()
            .on_daily_count_changed(|p| {
                crate::bridge::report::set_daily_count(p.daily_count);
                p.save();
            })
            .release();
        self.as_mut()
            .on_install_updates_changed(|p| {
                crate::updater::set_auto_install(p.install_updates);
                set_machine_auto_in_background(p.auto_update && p.install_updates);
                p.save();
            })
            .release();
        self.as_mut()
            .on_update_channel_changed(|p| {
                if let Some(channel) = crate::version::Channel::parse(&String::from(&p.update_channel)) {
                    crate::updater::set_channel(channel);
                    p.save();
                }
            })
            .release();
    }

    /// Battery and disconnect alerts, and the phone sound buffer.
    pub(super) fn connect_alerts(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_battery_alerts_changed(|p| {
                crate::battery::set_enabled(p.battery_alerts);
                p.save();
            })
            .release();
        self.as_mut()
            .on_disconnect_alerts_changed(|p| {
                crate::disconnect_alerts::set_enabled(p.disconnect_alerts);
                p.save();
            })
            .release();
        self.as_mut()
            .on_battery_full_threshold_changed(|p| {
                let val = crate::settings::within(
                    p.battery_full_threshold,
                    &crate::settings::BATTERY_FULL_THRESHOLDS,
                );
                crate::settings::set_battery_full_threshold(val);
                p.save();
            })
            .release();
        self.as_mut()
            .on_phone_sound_buffer_ms_changed(|p| {
                crate::settings::set_phone_sound_buffer_ms(crate::settings::within(
                    p.phone_sound_buffer_ms,
                    &crate::settings::PHONE_SOUND_BUFFERS_MS,
                ));
                p.save();
            })
            .release();
        self.as_mut()
            .on_battery_low_threshold_changed(|p| {
                crate::settings::set_battery_low_threshold(crate::settings::within(
                    p.battery_low_threshold,
                    &crate::settings::BATTERY_LOW_THRESHOLDS,
                ));
                p.save();
            })
            .release();
    }

    /// Scale, text size, fonts and the phone picture.
    pub(super) fn connect_text_and_scale(mut self: Pin<&mut Self>) {
        self.as_mut().on_ui_scale_changed(|p| p.save()).release();
        self.as_mut().on_text_size_changed(|p| p.save()).release();
        self.as_mut()
            .on_phone_picture_changed(|p| {
                crate::phone_picture::set_mode(&crate::settings::normalize_phone_picture(&String::from(
                    &p.phone_picture,
                )));
                p.save();
            })
            .release();
        self.as_mut().on_font_family_changed(|p| p.save()).release();
        self.as_mut()
            .on_text_rendering_changed(|p| {
                crate::i18n::apply_text_rendering(
                    &String::from(&p.text_rendering),
                    &String::from(&p.ui_language),
                    &String::from(&p.theme),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_reduce_motion_changed(|p| {
                crate::settings::set_reduce_motion_choice(&String::from(&p.reduce_motion));
                p.save();
            })
            .release();
    }

    /// Starting at sign-in, and the recordings format.
    pub(super) fn connect_startup_and_recordings(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_start_with_windows_changed(|mut p| {
                let on = p.start_with_windows;
                p.as_mut().rust_mut().start_choice = Some(on);
                if p.start_put_back == Some(on) {
                    p.as_mut().rust_mut().start_put_back = None;
                } else {
                    // The sign-in entry is a registry or file write: off the
                    // GUI thread, in order with the other switches.
                    let qt = p.qt_thread();
                    crate::switch_worker::run(move || {
                        let Err(e) = crate::startup::apply(on) else { return };
                        tracing::warn!(error = %e, "can't change starting at sign-in");
                        let _ = qt.queue(move |mut p| {
                            // Changed again since: that change decides.
                            if p.start_with_windows != on {
                                return;
                            }
                            p.as_mut().rust_mut().start_put_back = Some(!on);
                            p.as_mut().set_start_with_windows(!on);
                            p.as_mut().switch_failed(
                                QString::from("startWithWindows"),
                                QString::from(&crate::startup::why_not(&e)),
                            );
                        });
                    });
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_recordings_format_changed(|p| {
                let fmt = RecordingFormat::from_str_lossy(&String::from(&p.recordings_format));
                crate::recordings::set_format(fmt);
                p.save();
            })
            .release();
    }

    /// How long the timeline and chats are kept.
    pub(super) fn connect_retention(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_timeline_retention_days_changed(|p| {
                let days = p.timeline_retention_days.max(0) as u32;
                if let Some(node) = core_host::node() {
                    let _ = node.set_timeline_retention(nectarlink_core::TimelineRetention {
                        max_days: days,
                        max_entries: nectarlink_core::DEFAULT_TIMELINE_MAX_ENTRIES,
                    });
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_chat_retention_days_changed(|p| {
                if let Some(node) = core_host::node()
                    && let Err(e) = node.set_chat_retention_days(p.chat_retention_days.max(0) as u32)
                {
                    tracing::warn!(error = %e, "can't apply chat retention");
                }
                p.save();
            })
            .release();
        // Only the next start reads it: nothing goes now.
        self.as_mut().on_start_empty_changed(|p| p.save()).release();
    }

    /// Registers the shortcuts for the phone beside the PC as they are now,
    /// and saves them.
    fn beside_hotkeys_changed(self: Pin<&mut Self>) {
        crate::platform::tray::set_beside_hotkeys(crate::beside_shortcuts::Keys {
            switch: String::from(&self.beside_switch_hotkey),
            lock: String::from(&self.lock_phone_hotkey),
            left: String::from(&self.beside_left_hotkey),
            right: String::from(&self.beside_right_hotkey),
            top: String::from(&self.beside_top_hotkey),
            stay: String::from(&self.mouse_stays_hotkey),
        });
        crate::settings::set_mouse_stays_keys(&String::from(&self.mouse_stays_hotkey));
        self.save();
    }

    /// The global shortcuts.
    pub(super) fn connect_hotkeys(mut self: Pin<&mut Self>) {
        self.as_mut().on_beside_switch_hotkey_changed(Self::beside_hotkeys_changed).release();
        self.as_mut().on_beside_left_hotkey_changed(Self::beside_hotkeys_changed).release();
        self.as_mut().on_beside_right_hotkey_changed(Self::beside_hotkeys_changed).release();
        self.as_mut().on_beside_top_hotkey_changed(Self::beside_hotkeys_changed).release();
        self.as_mut().on_mouse_stays_hotkey_changed(Self::beside_hotkeys_changed).release();
        self.as_mut().on_lock_phone_hotkey_changed(Self::beside_hotkeys_changed).release();
        // Their windows look at these themselves: nothing to register.
        self.as_mut().on_mirror_back_hotkey_changed(|p| p.save()).release();
        self.as_mut().on_mirror_home_hotkey_changed(|p| p.save()).release();
        self.as_mut().on_mirror_recents_hotkey_changed(|p| p.save()).release();
        self.as_mut().on_mirror_notifications_hotkey_changed(|p| p.save()).release();
        self.as_mut()
            .on_continuity_photo_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_continuity_scan_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_command_palette_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_shelf_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
    }

    /// Agent access and the local API.
    pub(super) fn connect_agents_and_local_api(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_agent_access_enabled_changed(|p| {
                // Agents are held to it now; saving, and starting or stopping
                // the server, follow off the GUI thread.
                crate::agents::set_switches_now(&p.current_settings());
                p.save();
            })
            .release();
        self.as_mut()
            .on_agent_read_only_changed(|p| {
                crate::agents::set_switches_now(&p.current_settings());
                p.save();
            })
            .release();
        self.as_mut()
            .on_local_api_enabled_changed(|mut p| {
                let token_path = crate::local_api::token_file_path();
                p.as_mut()
                    .set_local_api_token_path(QString::from(&token_path.to_string_lossy().into_owned()));
                // Off, or private data off, holds now; saving, the token file
                // and starting the server follow off the GUI thread.
                crate::local_api::set_switches_now(&p.current_settings());
                p.save();
            })
            .release();
        self.as_mut()
            .on_local_api_private_changed(|p| {
                crate::local_api::set_switches_now(&p.current_settings());
                p.save();
            })
            .release();
        self.as_mut()
            .on_local_api_port_changed(|mut p| {
                let token_path = crate::local_api::token_file_path();
                p.as_mut()
                    .set_local_api_token_path(QString::from(&token_path.to_string_lossy().into_owned()));
                p.save();
            })
            .release();
    }

    /// Received and shared files, and dropping at the screen edge.
    pub(super) fn connect_files(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_clipboard_auto_copy_received_files_changed(|p| {
                crate::settings::set_clipboard_auto_copy_received_files(p.clipboard_auto_copy_received_files);
                p.save();
            })
            .release();
        self.as_mut()
            .on_open_shared_files_changed(|p| {
                crate::settings::set_open_shared_files(p.open_shared_files);
                p.save();
            })
            .release();
        self.as_mut()
            .on_screen_edge_drop_changed(|p| {
                crate::settings::set_screen_edge_drop(
                    p.screen_edge_drop,
                    &String::from(&p.screen_edge_drop_side),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_screen_edge_drop_side_changed(|p| {
                crate::settings::set_screen_edge_drop(
                    p.screen_edge_drop,
                    &String::from(&p.screen_edge_drop_side),
                );
                p.save();
            })
            .release();
    }

    /// The mirror's frame rate and quality.
    pub(super) fn connect_mirror_quality(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_mirror_fps_changed(|p| {
                crate::settings::set_mirror_fps(u32::try_from(p.mirror_fps).unwrap_or(60));
                p.save();
            })
            .release();
        self.as_mut()
            .on_mirror_quality_changed(|p| {
                crate::settings::set_mirror_quality(&String::from(p.mirror_quality()));
                p.save();
            })
            .release();
    }

    /// Synced passwords, and the size of copied photos.
    pub(super) fn connect_passwords_and_photo_copies(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_sync_passwords_changed(|p| {
                crate::settings::set_sync_passwords(p.sync_passwords);
                p.save();
            })
            .release();
        self.as_mut()
            .on_smaller_copied_photo_png_changed(|p| {
                crate::settings::set_smaller_copied_photo_png(p.smaller_copied_photo_png);
                p.save();
            })
            .release();
    }

    /// Notification badges, and popups kept paused.
    pub(super) fn connect_badges_and_popups(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_notification_badge_all_changed(|p| {
                crate::settings::set_notification_badge_all(p.notification_badge_all);
                crate::badges::publish();
                p.save();
            })
            .release();
        self.as_mut()
            .on_keep_popups_paused_changed(|p| {
                crate::settings::set_keep_popups_paused(p.keep_popups_paused);
                p.save();
            })
            .release();
    }

    /// USB debugging and the Bluetooth link.
    pub(super) fn connect_next_start(mut self: Pin<&mut Self>) {
        // Saved for the next start: the core reads it once (#439).
        self.as_mut().on_usb_debugging_changed(|p| p.save()).release();
        self.as_mut().on_bluetooth_link_changed(|p| p.save()).release();
    }

    /// Notification history, syncing, and Flow following the clipboard.
    pub(super) fn connect_history_and_sync(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_notification_history_days_changed(|p| {
                crate::state::set_history_days(u32::try_from(p.notification_history_days).unwrap_or(1));
                // Shorter now: what's past it goes right away.
                let now = crate::state::unix_ms(std::time::SystemTime::now());
                crate::core_host::host().hub.update(|s| s.prune_history(now));
                p.save();
            })
            .release();
        self.as_mut()
            .on_sync_wifi_only_changed(|p| {
                crate::settings::set_sync_wifi_only(p.sync_wifi_only);
                p.save();
                crate::photo_backup::look_again();
            })
            .release();
        self.as_mut()
            .on_folder_sync_interval_secs_changed(|p| {
                let sane = crate::folder_sync::sane_interval_secs(
                    u32::try_from(p.folder_sync_interval_secs)
                        .unwrap_or(crate::folder_sync::DEFAULT_INTERVAL_SECS),
                );
                crate::settings::set_folder_sync_interval_secs(sane);
                p.save();
            })
            .release();
        self.as_mut()
            .on_flow_follow_clipboard_changed(|p| {
                crate::settings::set_flow_follow_clipboard(p.flow_follow_clipboard);
                p.save();
            })
            .release();
    }

    /// Nectar Island and the menu bar status.
    pub(super) fn connect_island(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_nectar_island_changed(|p| {
                crate::settings::set_nectar_island(p.nectar_island);
                p.save();
            })
            .release();
        self.as_mut()
            .on_nectar_island_calls_changed(|p| {
                crate::settings::set_nectar_island_calls(p.nectar_island_calls);
                p.save();
            })
            .release();
        self.as_mut().on_nectar_island_transfers_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_media_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_notifications_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_edge_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_position_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_look_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_pc_media_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_step_aside_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_show_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_small_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_size_changed(|p| p.save()).release();
        self.as_mut()
            .on_menu_bar_status_changed(|p| {
                crate::settings::set_menu_bar_status(p.menu_bar_status);
                p.save();
            })
            .release();
    }

    /// This PC's audio, storage and notifications on the phone, the phone beside it, away mode and
    /// the network interface.
    pub(super) fn connect_pc_and_phone(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_stream_pc_audio_to_phone_changed(|p| {
                // A phone may have turned it on or off, and this only shows it.
                if p.stream_pc_audio_to_phone != crate::pc_audio_stream::speaker_on() {
                    crate::settings::set_stream_pc_audio_to_phone(p.stream_pc_audio_to_phone);
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_share_pc_storage_changed(|p| {
                crate::settings::set_share_pc_storage(p.share_pc_storage);
                p.save();
            })
            .release();
        self.as_mut()
            .on_forward_pc_notifications_to_phone_changed(|p| {
                crate::settings::set_forward_pc_notifications_to_phone(p.forward_pc_notifications_to_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_beside_places_changed(|p| {
                if let Ok(places) = serde_json::from_str(&p.beside_places.to_string()) {
                    crate::settings::set_beside_places(places);
                    p.save();
                }
            })
            .release();
        self.as_mut()
            .on_hide_cursor_on_phone_changed(|p| {
                crate::settings::set_hide_cursor_on_phone(p.hide_cursor_on_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_mouse_stays_here_changed(|p| {
                crate::settings::set_mouse_stays_here(p.mouse_stays_here);
                p.save();
            })
            .release();
        self.as_mut()
            .on_away_mode_changed(|p| {
                crate::settings::set_away_mode(p.away_mode);
                p.save();
            })
            .release();
        self.as_mut().on_network_interface_changed(|p| p.save()).release();
    }

    /// The walkthrough, What's new and the one-time prompts.
    pub(super) fn connect_prompts(mut self: Pin<&mut Self>) {
        self.as_mut().on_walkthrough_completed_changed(|p| p.save()).release();
        self.as_mut()
            .on_walkthrough_step_changed(|mut p| {
                let clamped = p.walkthrough_step.clamp(0, 6);
                if p.walkthrough_step != clamped {
                    p.as_mut().set_walkthrough_step(clamped);
                    return;
                }
                p.save();
            })
            .release();
        self.as_mut().on_whats_new_dismissed_changed(|p| p.save()).release();
        self.as_mut().on_hive_invite_dismissed_changed(|p| p.save()).release();
        self.as_mut().on_star_prompt_done_changed(|p| p.save()).release();
        self.as_mut().on_star_prompt_minutes_changed(|p| p.save()).release();
        self.as_mut().on_community_prompt_done_changed(|p| p.save()).release();
        self.as_mut().on_community_prompt_due_changed(|p| p.save()).release();
        self.as_mut().on_community_prompt_count_changed(|p| p.save()).release();
    }

    /// Hiding from screen capture, and thumbnails cleared on disconnect.
    pub(super) fn connect_privacy(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_hide_from_screen_capture_changed(|p| {
                crate::bridge::native::ffi::set_hide_from_screen_capture(p.hide_from_screen_capture);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clear_photo_thumbnails_on_disconnect_changed(|p| {
                crate::settings::set_clear_photo_thumbnails_on_disconnect(
                    p.clear_photo_thumbnails_on_disconnect,
                );
                if p.clear_photo_thumbnails_on_disconnect {
                    crate::photos::clear_offline_devices_cache();
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_iphone_photos_as_jpeg_changed(|p| {
                crate::settings::set_iphone_photos_as_jpeg(p.iphone_photos_as_jpeg);
                p.save();
            })
            .release();
    }
}
