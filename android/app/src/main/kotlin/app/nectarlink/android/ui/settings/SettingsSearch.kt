// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import androidx.annotation.StringRes
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R

/** A setting search can find (#522): the section it's in and its title. */
internal data class SettingsSearchEntry(val section: String, @StringRes val title: Int)

/**
 * What the Google Play build leaves out of Settings, so search doesn't find it either:
 * All files access, the GitHub and donation rows, starting the camera and microphone
 * without a tap, looking after apps from a PC, and keeping Assist listed (Play always lists it).
 */
private val PLAY_HIDDEN = setOf(
    R.string.storage_all_files_title,
    R.string.settings_assist_always_listed,
    R.string.community_github_title,
    R.string.support_title,
    R.string.start_without_asking_toggle,
    R.string.manage_apps_toggle,
)

/** What the Play build made without Assist on demand and Pause for banking apps leaves out. */
private val BANKING_PAUSE_ONLY = setOf(R.string.settings_assist_on_demand, R.string.banking_title)

/** Rows only the Google Play build has. */
private val PLAY_ONLY = setOf(R.string.disclosure_apps_title, R.string.disclosure_privacy_policy)

/** The update rows: only the GitHub build updates itself (src/storeUpdates shows nothing). */
private val UPDATES_ONLY = setOf(
    R.string.update_check_auto_title,
    R.string.update_auto_title,
    R.string.update_channel_title,
    R.string.update_check,
)

/**
 * Every setting's title, by section. Built from the titles SettingsScreen
 * shows; a new row's title belongs here too.
 */
internal val SETTINGS_SEARCH_INDEX: List<SettingsSearchEntry> = listOf(
    SettingsSearchEntry("appearance", R.string.settings_appearance),
    SettingsSearchEntry("appearance", R.string.settings_theme),
    SettingsSearchEntry("appearance", R.string.theme_hive),
    SettingsSearchEntry("appearance", R.string.theme_bloom),
    SettingsSearchEntry("appearance", R.string.theme_graphite),
    SettingsSearchEntry("appearance", R.string.settings_mode),
    SettingsSearchEntry("appearance", R.string.settings_language),
    SettingsSearchEntry("appearance", R.string.settings_comb_motion),
    SettingsSearchEntry("appearance", R.string.settings_amoled),
    SettingsSearchEntry("appearance", R.string.settings_theme_artwork_color),
    SettingsSearchEntry("appearance", R.string.settings_dynamic_color),
    SettingsSearchEntry("appearance", R.string.settings_home_card_color),
    SettingsSearchEntry("appearance", R.string.settings_show_now_playing),
    SettingsSearchEntry("appearance", R.string.settings_reset_home_all),
    SettingsSearchEntry("devices", R.string.settings_devices),
    SettingsSearchEntry("devices", R.string.settings_own_name),
    SettingsSearchEntry("devices", R.string.storage_pc_toggle),
    SettingsSearchEntry("devices", R.string.mic_pc_toggle),
    SettingsSearchEntry("devices", R.string.unlock_pc_toggle),
    SettingsSearchEntry("devices", R.string.start_without_asking_toggle),
    SettingsSearchEntry("devices", R.string.mirror_ask_toggle),
    SettingsSearchEntry("devices", R.string.manage_apps_toggle),
    SettingsSearchEntry("devices", R.string.clip_share_toggle),
    SettingsSearchEntry("devices", R.string.clip_accept_toggle),
    SettingsSearchEntry("devices", R.string.links_device_toggle),
    SettingsSearchEntry("devices", R.string.device_control_toggle),
    SettingsSearchEntry("devices", R.string.proximity_notify_title),
    SettingsSearchEntry("devices", R.string.proximity_control_title),
    SettingsSearchEntry("devices", R.string.proximity_clipboard_title),
    SettingsSearchEntry("devices", R.string.proximity_level_title),
    SettingsSearchEntry("devices", R.string.proximity_measure),
    SettingsSearchEntry("devices", R.string.guide_away_title),
    SettingsSearchEntry("devices", R.string.relay_settings_title),
    SettingsSearchEntry("devices", R.string.settings_usb_only_title),
    SettingsSearchEntry("devices", R.string.settings_bluetooth_link_title),
    SettingsSearchEntry("devices", R.string.reconnect_known_only_title),
    SettingsSearchEntry("devices", R.string.reconnect_give_up_title),
    SettingsSearchEntry("notifications", R.string.settings_notifications),
    SettingsSearchEntry("notifications", R.string.settings_quiet_while_using_pc),
    SettingsSearchEntry("notifications", R.string.settings_ring_sound),
    SettingsSearchEntry("notifications", R.string.notifications_title),
    SettingsSearchEntry("control", R.string.settings_control),
    SettingsSearchEntry("control", R.string.dnd_access_title),
    SettingsSearchEntry("control", R.string.elevated_title),
    SettingsSearchEntry("control", R.string.elevated_start_with),
    SettingsSearchEntry("control", R.string.elevated_method_wireless),
    SettingsSearchEntry("control", R.string.elevated_method_shizuku),
    SettingsSearchEntry("control", R.string.elevated_method_root),
    SettingsSearchEntry("control", R.string.write_settings_title),
    SettingsSearchEntry("control", R.string.settings_assist_on_demand),
    SettingsSearchEntry("control", R.string.banking_title),
    SettingsSearchEntry("control", R.string.elevated_turn_on_wireless),
    SettingsSearchEntry("control", R.string.settings_assist_always_listed),
    SettingsSearchEntry("control", R.string.settings_hide_phone_keyboard),
    SettingsSearchEntry("control", R.string.control_title),
    SettingsSearchEntry("control", R.string.disclosure_apps_title),
    SettingsSearchEntry("background", R.string.settings_background_title),
    SettingsSearchEntry("background", R.string.settings_run_in_background),
    SettingsSearchEntry("background", R.string.settings_hide_from_recents),
    SettingsSearchEntry("background", R.string.companion_wake_title),
    SettingsSearchEntry("background", R.string.companion_wake_associate),
    SettingsSearchEntry("background", R.string.background_title),
    SettingsSearchEntry("background", R.string.background_text),
    SettingsSearchEntry("background", R.string.battery_open_oem_settings),
    SettingsSearchEntry("background", R.string.battery_limits_title),
    SettingsSearchEntry("background", R.string.battery_limits_upper),
    SettingsSearchEntry("background", R.string.battery_limits_lower),
    SettingsSearchEntry("background", R.string.battery_limits_silent),
    SettingsSearchEntry("background", R.string.battery_limits_pc),
    SettingsSearchEntry("calls_contacts", R.string.settings_calls_and_contacts),
    SettingsSearchEntry("calls_contacts", R.string.calls_title),
    SettingsSearchEntry("calls_contacts", R.string.contacts_title),
    SettingsSearchEntry("calls_contacts", R.string.sms_title),
    SettingsSearchEntry("photos", R.string.settings_photos),
    SettingsSearchEntry("photos", R.string.storage_all_files_title),
    SettingsSearchEntry("photos", R.string.storage_saf_title),
    SettingsSearchEntry("photos", R.string.storage_add_folder),
    SettingsSearchEntry("photos", R.string.settings_open_shared_files),
    SettingsSearchEntry("photos", R.string.photos_title),
    SettingsSearchEntry("photos", R.string.settings_received_folder),
    SettingsSearchEntry("clipboard", R.string.settings_clipboard_title),
    SettingsSearchEntry("clipboard", R.string.settings_background_clipboard_title),
    SettingsSearchEntry("clipboard", R.string.settings_clipboard_passwords),
    SettingsSearchEntry("clipboard", R.string.settings_clipboard_suggestions),
    SettingsSearchEntry("clipboard", R.string.settings_clipboard_screenshots),
    SettingsSearchEntry("remote", R.string.settings_remote),
    SettingsSearchEntry("remote", R.string.settings_touchpad_sensitivity),
    SettingsSearchEntry("remote", R.string.settings_pc_media_notification),
    SettingsSearchEntry("remote", R.string.settings_volume_keys_control_pc),
    SettingsSearchEntry("remote", R.string.settings_pc_sound_buffer),
    SettingsSearchEntry("screen", R.string.remote_mode_screen),
    SettingsSearchEntry("screen", R.string.webcam_resolution_label),
    SettingsSearchEntry("screen", R.string.pc_mirror_frame_rate),
    SettingsSearchEntry("localsend", R.string.settings_localsend_title),
    SettingsSearchEntry("localsend", R.string.settings_localsend_subtitle),
    SettingsSearchEntry("data_storage", R.string.settings_data_storage_title),
    SettingsSearchEntry("data_storage", R.string.data_notifications_title),
    SettingsSearchEntry("data_storage", R.string.data_notifications_subtitle),
    SettingsSearchEntry("data_storage", R.string.data_clipboard_title),
    SettingsSearchEntry("data_storage", R.string.data_clipboard_subtitle),
    SettingsSearchEntry("data_storage", R.string.data_timeline_title),
    SettingsSearchEntry("data_storage", R.string.data_timeline_subtitle),
    SettingsSearchEntry("data_storage", R.string.data_messages_title),
    SettingsSearchEntry("data_storage", R.string.data_messages_subtitle),
    SettingsSearchEntry("data_storage", R.string.data_photos_title),
    SettingsSearchEntry("data_storage", R.string.data_photos_subtitle),
    SettingsSearchEntry("data_storage", R.string.data_received_files_title),
    SettingsSearchEntry("data_storage", R.string.data_received_files_subtitle),
    SettingsSearchEntry("data_storage", R.string.data_clear_everything_button),
    SettingsSearchEntry("about", R.string.settings_about),
    SettingsSearchEntry("about", R.string.guide_title),
    SettingsSearchEntry("about", R.string.disclosure_privacy_policy),
    SettingsSearchEntry("about", R.string.guide_open_walkthrough),
    SettingsSearchEntry("about", R.string.settings_daily_count_title),
    SettingsSearchEntry("about", R.string.update_check_auto_title),
    SettingsSearchEntry("about", R.string.update_auto_title),
    SettingsSearchEntry("about", R.string.update_channel_title),
    SettingsSearchEntry("about", R.string.update_check),
    SettingsSearchEntry("about", R.string.app_quit),
    SettingsSearchEntry("support", R.string.community_title),
    SettingsSearchEntry("support", R.string.community_discord_title),
    SettingsSearchEntry("support", R.string.community_x_title),
    SettingsSearchEntry("support", R.string.community_github_title),
    SettingsSearchEntry("support", R.string.support_title),
    SettingsSearchEntry("support", R.string.report_title),
    SettingsSearchEntry("support", R.string.your_reports_title),
).filter { entry ->
    // Per build: the Google Play build has no All files access, GitHub or donation rows,
    // and only it has the installed apps switch and the privacy page link.
    (if (BuildConfig.PLAY) entry.title !in PLAY_HIDDEN else entry.title !in PLAY_ONLY) &&
        (BuildConfig.BANKING_PAUSE || entry.title !in BANKING_PAUSE_ONLY) &&
        (BuildConfig.STORE == "github" || entry.title !in UPDATES_ONLY)
}

/** Which category chip shows [section], and its place in that category's list. */
internal fun settingsSectionPlace(section: String): Pair<String, Int> = when (section) {
    "appearance" -> "appearance" to 1
    "devices" -> "devices" to 1
    "notifications" -> "permissions" to 1
    "control" -> "permissions" to 2
    "background" -> "permissions" to 3
    "calls_contacts" -> "permissions" to 4
    "photos" -> "permissions" to 5
    "clipboard" -> "features" to 1
    "remote" -> "features" to 2
    "screen" -> "features" to 3
    "localsend" -> "features" to 4
    "data_storage" -> "features" to 5
    "about" -> "features" to 6
    "support" -> "features" to 7
    else -> "all" to 0
}

/**
 * The entries whose title, or section's title, has every word of [query]
 * (any case), each title once, at most [limit].
 */
internal fun searchSettings(
    query: String,
    entries: List<SettingsSearchEntry>,
    sectionTitle: (String) -> String,
    label: (Int) -> String,
    limit: Int = 8,
): List<SettingsSearchEntry> {
    val words = query.lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    if (words.isEmpty()) return emptyList()
    val seen = HashSet<String>()
    return entries.filter { entry ->
        val title = label(entry.title)
        val text = (title + " " + sectionTitle(entry.section)).lowercase()
        words.all { it in text } && seen.add(title)
    }.take(limit)
}
