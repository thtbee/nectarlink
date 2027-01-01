// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.ui.foldForSearch
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.searchWords

/**
 * Settings' sections, in the order the home list shows them: what this phone does
 * ([app] false), then the app itself. The PC app uses the same names where they overlap,
 * so a feature is called the same on both.
 */
internal enum class SettingsSection(
    val key: String,
    @StringRes val title: Int,
    @DrawableRes val icon: Int,
    val app: Boolean = false,
) {
    POWER("power", R.string.settings_section_power, NectarIcons.Pref.Power),
    NOTIFICATIONS("notifications", R.string.settings_notifications, NectarIcons.Pref.Notifications),
    CALLS("calls", R.string.settings_section_calls, NectarIcons.Pref.Calls),
    CLIPBOARD("clipboard", R.string.settings_clipboard_title, NectarIcons.Pref.Clipboard),
    FILES("files", R.string.settings_section_files, NectarIcons.Pref.Files),
    SCREEN("screen", R.string.settings_section_screen, NectarIcons.Pref.Screen),
    SOUND("sound", R.string.settings_section_sound, NectarIcons.Pref.Sound),
    CONNECTION("connection", R.string.settings_section_connection, NectarIcons.Pref.Connection),
    BATTERY("battery", R.string.settings_section_battery, NectarIcons.Pref.Battery),
    APPEARANCE("appearance", R.string.settings_appearance, NectarIcons.Pref.Appearance, app = true),
    STORAGE("storage", R.string.settings_section_storage, NectarIcons.Pref.Privacy, app = true),
    HELP("help", R.string.settings_section_help, NectarIcons.Pref.Help, app = true),
    ;

    companion object {
        fun byKey(key: String): SettingsSection? = entries.firstOrNull { it.key == key }
    }
}

/**
 * The heavier flows that get a page of their own. [parent] is the section they open
 * from; a device's own pages ([AWAY], [WIFI]) open from that device instead.
 */
internal enum class SettingsSub(val key: String, @StringRes val title: Int, val parent: SettingsSection?) {
    BANKING("banking", R.string.banking_title, SettingsSection.POWER),
    BATTERY_LIMITS("battery_limits", R.string.battery_limits_title, SettingsSection.BATTERY),
    RELAY("relay", R.string.settings_relay_servers, SettingsSection.CONNECTION),
    RECEIVED_FOLDER("received", R.string.settings_received_folder, SettingsSection.FILES),
    STYLUS("stylus", R.string.settings_stylus, SettingsSection.SCREEN),
    LICENSES("licenses", R.string.licenses_title, SettingsSection.HELP),
    AWAY("away", R.string.settings_away_page_title, null),
    WIFI("wifi", R.string.wifi_share_row, null),
    ;

    /** A device's own page, which needs its device; the others never have one. */
    val ofDevice: Boolean get() = parent == null

    companion object {
        fun byKey(key: String): SettingsSub? = entries.firstOrNull { it.key == key }
    }
}

/** A place in Settings. Each has a [token], so the back stack survives rotation. */
internal sealed interface SettingsPage {
    val token: String

    data object Home : SettingsPage {
        override val token = "home"
    }

    data object Search : SettingsPage {
        override val token = "search"
    }

    data class Section(val section: SettingsSection) : SettingsPage {
        override val token get() = "sec:${section.key}"
    }

    /** A paired device's page: what it may do on this phone. */
    data class Device(val id: String) : SettingsPage {
        override val token get() = "dev:$id"
    }

    /** A page of its own; [deviceId] for a device's ([SettingsSub.ofDevice]). */
    data class Sub(val sub: SettingsSub, val deviceId: String? = null) : SettingsPage {
        override val token get() = if (deviceId == null) "sub:${sub.key}" else "sub:${sub.key}:$deviceId"
    }

    /** One license's own page, above [SettingsSub.LICENSES]: what the app has from [name], [version] (empty for a font). */
    data class License(val name: String, val version: String) : SettingsPage {
        // The version has no colon; a library's name does.
        override val token get() = "lic:$version:$name"
    }

    companion object {
        fun parse(token: String): SettingsPage? {
            val parts = token.split(':', limit = 3)
            return when (parts[0]) {
                "home" -> Home
                "search" -> Search
                "sec" -> parts.getOrNull(1)?.let(SettingsSection::byKey)?.let(::Section)
                "dev" -> parts.getOrNull(1)?.takeIf { it.isNotEmpty() }?.let(::Device)
                "sub" -> parts.getOrNull(1)?.let(SettingsSub::byKey)?.let { sub ->
                    val device = parts.getOrNull(2)?.takeIf { it.isNotEmpty() }
                    if (sub.ofDevice != (device != null)) null else Sub(sub, device)
                }
                "lic" -> parts.getOrNull(2)?.takeIf { it.isNotEmpty() }?.let { License(it, parts[1]) }
                else -> null
            }
        }
    }
}

/** Where Back goes from this page: a device's own page to the device, a page to its section. */
internal fun SettingsPage.parent(): SettingsPage = when (this) {
    SettingsPage.Home -> SettingsPage.Home
    SettingsPage.Search, is SettingsPage.Section, is SettingsPage.Device -> SettingsPage.Home
    is SettingsPage.Sub -> deviceId?.let { SettingsPage.Device(it) }
        ?: sub.parent?.let { SettingsPage.Section(it) }
        ?: SettingsPage.Home
    is SettingsPage.License -> SettingsPage.Sub(SettingsSub.LICENSES)
}

/** The back stack that shows [page]: home, each page above it, then the page. */
internal fun stackFor(page: SettingsPage): List<SettingsPage> {
    val chain = ArrayDeque<SettingsPage>()
    var at = page
    while (at != SettingsPage.Home) {
        chain.addFirst(at)
        at = at.parent()
    }
    return listOf(SettingsPage.Home) + chain
}

/** A place to open, and the row to land on and light up there, if any. */
internal data class SettingsLink(val page: SettingsPage, val row: String? = null)

/** Where a row sits. Device rows show once for each paired device of the right kind. */
internal sealed interface RowPlace {
    data object Home : RowPlace
    data class InSection(val section: SettingsSection) : RowPlace
    data class OnSub(val sub: SettingsSub) : RowPlace
    data class OnDevice(val kind: DeviceKinds) : RowPlace
    data class OnDeviceSub(val sub: SettingsSub) : RowPlace
}

/** Which paired devices a device row is for. */
internal enum class DeviceKinds { ANY, PC, PEER }

/**
 * What the unlock switch says for a PC running [os]. Linux has nothing that asks the phone
 * until its lock screen is set up for it, so there the switch alone does nothing (#1581).
 */
@StringRes
internal fun unlockHint(os: String): Int =
    if (os.equals("linux", ignoreCase = true)) R.string.unlock_pc_toggle_hint_linux else R.string.unlock_pc_toggle_hint

/** What a build or phone must have for a row to be there. */
internal enum class RowGate { ALL, NOT_PLAY, PLAY, BACKUP, BANKING_PAUSE, OTHER_SERVICES, UPDATES, ALL_FILES, LANGUAGE, RIGHT_TO_LEFT, UNLOCK, ELEVATED_SETUP, PRIVACY_PAGE, STYLUS }

/** What the running build and phone offer, for [RowGate]. */
internal data class RowContext(
    val play: Boolean,
    val backup: Boolean,
    val bankingPause: Boolean,
    val updates: Boolean,
    val allFilesOffered: Boolean,
    val languagePicker: Boolean,
    val unlockSupported: Boolean,
    val elevatedSetupShown: Boolean,
    val privacyPage: Boolean,
    /** Pause for banking apps can pause other apps' accessibility services (GitHub and F-Droid, Android 12+). */
    val otherServices: Boolean = false,
    /** The phone has a stylus, or had one (#1247). */
    val stylus: Boolean = false,
    /** The app is in Arabic or Persian (#1696). */
    val rightToLeft: Boolean = false,
    val hiddenRows: Set<SettingRow> = emptySet(),
) {
    fun allows(gate: RowGate): Boolean = when (gate) {
        RowGate.ALL -> true
        RowGate.NOT_PLAY -> !play
        RowGate.PLAY -> play
        RowGate.BACKUP -> backup
        RowGate.BANKING_PAUSE -> bankingPause
        RowGate.OTHER_SERVICES -> bankingPause && otherServices
        RowGate.UPDATES -> updates
        RowGate.ALL_FILES -> allFilesOffered
        RowGate.LANGUAGE -> languagePicker
        RowGate.RIGHT_TO_LEFT -> rightToLeft
        RowGate.UNLOCK -> unlockSupported
        RowGate.ELEVATED_SETUP -> elevatedSetupShown
        RowGate.PRIVACY_PAGE -> privacyPage
        RowGate.STYLUS -> stylus
    }
}

/**
 * Every setting Settings has, where it sits, and the words search finds it by: its
 * title, its hint, the section's name, [also], and [words], a few terms that read the same
 * in every language (ADB, OLED, 5G). Each page lights its rows up by [key], so a search
 * result lands on the row itself. A new row belongs here, or search can't find it.
 */
internal enum class SettingRow(
    val key: String,
    val place: RowPlace,
    @StringRes val title: Int,
    @StringRes val hint: Int = 0,
    val words: String = "",
    val gate: RowGate = RowGate.ALL,
    /** More texts of the app that search finds it by, in the language it's in. */
    val also: List<Int> = emptyList(),
) {
    // Home
    PAIR("devices.pair", RowPlace.Home, R.string.settings_pair_device, words = "QR PC"),
    OWN_NAME("devices.name", RowPlace.Home, R.string.settings_own_name),

    // Power and permissions
    POWER_LEVEL("power.levels", sec(SettingsSection.POWER), R.string.settings_power_level, R.string.walkthrough_power_subtitle, "ADB Shizuku root"),
    POWER_ASSIST("power.assist", sec(SettingsSection.POWER), R.string.walkthrough_power_assist_title, R.string.control_title),
    POWER_ELEVATED("power.elevated", sec(SettingsSection.POWER), R.string.elevated_title, R.string.walkthrough_power_elevated_desc, "ADB Shizuku root", RowGate.ELEVATED_SETUP),
    KEEP_LISTED("power.keepListed", sec(SettingsSection.POWER), R.string.settings_assist_always_listed, R.string.settings_assist_always_listed_hint, gate = RowGate.NOT_PLAY),
    ON_DEMAND("power.onDemand", sec(SettingsSection.POWER), R.string.settings_assist_on_demand, R.string.settings_assist_on_demand_hint, gate = RowGate.BANKING_PAUSE, also = listOf(R.string.elevated_title)),
    BANKING("power.banking", sec(SettingsSection.POWER), R.string.banking_title, R.string.banking_row_hint, "UPI", RowGate.BANKING_PAUSE),
    AUTO_WIRELESS("power.autoWd", sec(SettingsSection.POWER), R.string.elevated_turn_on_wireless, R.string.elevated_turn_on_wireless_hint, "ADB", RowGate.ELEVATED_SETUP, listOf(R.string.elevated_title)),
    STAY_WITHOUT_WIFI("power.withoutWifi", sec(SettingsSection.POWER), R.string.elevated_without_wifi, R.string.elevated_without_wifi_hint, "ADB", RowGate.ELEVATED_SETUP),
    WATCHDOG("power.watchdog", sec(SettingsSection.POWER), R.string.elevated_watchdog_title, R.string.elevated_watchdog_hint, "watchdog background kill", RowGate.ELEVATED_SETUP),
    PERM_OVERLAY("perm.overlay", sec(SettingsSection.POWER), R.string.settings_perm_overlay, R.string.unlock_prompt_directly_hint, gate = RowGate.NOT_PLAY, also = listOf(R.string.settings_notifications)),
    PERM_APPS("perm.apps", sec(SettingsSection.POWER), R.string.disclosure_apps_title, gate = RowGate.PLAY),

    // Notifications
    PERM_NOTIFICATIONS("perm.notif", sec(SettingsSection.NOTIFICATIONS), R.string.notifications_title),
    QUIET("notif.quiet", sec(SettingsSection.NOTIFICATIONS), R.string.settings_quiet_while_using_pc, R.string.settings_quiet_while_using_pc_hint),

    // Calls and messages
    PERM_CALLS("perm.calls", sec(SettingsSection.CALLS), R.string.calls_title),
    PERM_CONTACTS("perm.contacts", sec(SettingsSection.CALLS), R.string.contacts_title),
    PERM_SMS("perm.sms", sec(SettingsSection.CALLS), R.string.sms_title, words = "SMS"),

    // Clipboard
    CLIP_BACKGROUND("clip.bg", sec(SettingsSection.CLIPBOARD), R.string.settings_background_sync, R.string.settings_background_sync_off),
    CLIP_STARTUP("clip.startup", sec(SettingsSection.CLIPBOARD), R.string.clipboard_startup_title, R.string.clipboard_startup_text, gate = RowGate.PLAY),
    CLIP_PASSWORDS("clip.pw", sec(SettingsSection.CLIPBOARD), R.string.settings_clipboard_passwords, R.string.settings_clipboard_passwords_hint),
    CLIP_SCREENSHOTS("clip.shots", sec(SettingsSection.CLIPBOARD), R.string.settings_clipboard_screenshots, R.string.settings_clipboard_screenshots_hint),
    CLIP_SAVE_IMAGES("clip.saveImages", sec(SettingsSection.CLIPBOARD), R.string.settings_clipboard_save_images, R.string.settings_clipboard_save_images_hint, "Photos Pictures share", also = listOf(R.string.timeline_filter_photos)),
    CLIP_SUGGEST("clip.suggest", sec(SettingsSection.CLIPBOARD), R.string.settings_clipboard_suggestions, R.string.settings_clipboard_suggestions_hint),

    // Files and photos
    PERM_PHOTOS("perm.photos", sec(SettingsSection.FILES), R.string.photos_title),
    PERM_ALL_FILES("perm.files", sec(SettingsSection.FILES), R.string.storage_all_files_title, gate = RowGate.ALL_FILES),
    FOLDERS("files.folders", sec(SettingsSection.FILES), R.string.storage_saf_title),
    OPEN_SHARED("files.open", sec(SettingsSection.FILES), R.string.settings_open_shared_files, R.string.settings_open_shared_files_hint),
    SAVE_FOLDER("files.saveTo", sec(SettingsSection.FILES), R.string.settings_save_folder, words = "Download SD", also = listOf(R.string.timeline_detail_folder)),
    RECEIVED_FOLDER("files.received", sec(SettingsSection.FILES), R.string.settings_received_folder, R.string.settings_received_folder_hint),
    LOCALSEND("files.localsend", sec(SettingsSection.FILES), R.string.settings_localsend_title, R.string.settings_localsend_subtitle),

    // Screen and control
    RESOLUTION("screen.res", sec(SettingsSection.SCREEN), R.string.webcam_resolution_label, words = "480p 720p 1080p 1440p"),
    FRAME_RATE("screen.fps", sec(SettingsSection.SCREEN), R.string.pc_mirror_frame_rate, words = "FPS 15 30 60 90"),
    TOUCHPAD("screen.touch", sec(SettingsSection.SCREEN), R.string.settings_touchpad_sensitivity),
    GAMEPAD_AUTO_HIDE(
        "screen.gamepadAutoHide",
        sec(SettingsSection.SCREEN),
        R.string.settings_gamepad_auto_hide,
        words = "gamepad controller backbone",
    ),
    STYLUS("screen.stylus", sec(SettingsSection.SCREEN), R.string.settings_stylus, R.string.settings_stylus_use_as_pen_hint, "S Pen", RowGate.STYLUS),
    HIDE_KEYBOARD("screen.kb", sec(SettingsSection.SCREEN), R.string.settings_hide_phone_keyboard, R.string.settings_hide_phone_keyboard_hint, "IME", also = listOf(R.string.walkthrough_power_assist_title)),
    WHEEL_FINGER("screen.wheel", sec(SettingsSection.SCREEN), R.string.settings_wheel_finger, R.string.settings_wheel_finger_hint, "mouse touchpad wheel"),
    PERM_DND("perm.dnd", sec(SettingsSection.SCREEN), R.string.dnd_access_title, words = "DND"),
    PERM_BRIGHTNESS("perm.brightness", sec(SettingsSection.SCREEN), R.string.write_settings_title),

    // Sound and media
    PC_MEDIA("sound.media", sec(SettingsSection.SOUND), R.string.settings_pc_media_notification, R.string.settings_pc_media_notification_hint, "media controls"),
    VOLUME_KEYS("sound.vol", sec(SettingsSection.SOUND), R.string.settings_volume_keys_control_pc, R.string.settings_volume_keys_control_pc_hint),
    PAUSE_ON_PC_SOUND_STOP("sound.pauseOnStop", sec(SettingsSection.SOUND), R.string.settings_pause_media_on_pc_sound_stop, R.string.settings_pause_media_on_pc_sound_stop_hint, also = listOf(R.string.media_where_phone_speaker)),
    SOUND_BUFFER("sound.buffer", sec(SettingsSection.SOUND), R.string.settings_pc_sound_buffer, R.string.settings_pc_sound_buffer_hint),
    RING_SOUND("sound.ring", sec(SettingsSection.SOUND), R.string.settings_ring_sound, R.string.settings_ring_sound_picker),

    // Connection
    MOBILE_DATA("conn.mobile", sec(SettingsSection.CONNECTION), R.string.guide_away_title, R.string.settings_mobile_data_body, "LTE 5G Wi-Fi"),
    RELAY("conn.relay", sec(SettingsSection.CONNECTION), R.string.settings_relay_servers, R.string.settings_relay_hint, "Iroh relay"),
    USB_ONLY("conn.usb", sec(SettingsSection.CONNECTION), R.string.settings_usb_only_title, R.string.settings_usb_only_body, "USB Wi-Fi", also = listOf(R.string.guide_away_title)),
    BLUETOOTH("conn.bt", sec(SettingsSection.CONNECTION), R.string.settings_bluetooth_link_title, R.string.settings_bluetooth_link_body, "Bluetooth"),
    KNOWN_NETWORKS("conn.known", sec(SettingsSection.CONNECTION), R.string.reconnect_known_only_title, R.string.reconnect_known_only_body, "Wi-Fi"),
    GIVE_UP("conn.giveup", sec(SettingsSection.CONNECTION), R.string.reconnect_give_up_title, R.string.reconnect_give_up_body),

    // Battery and background
    RUN_IN_BACKGROUND("bat.run", sec(SettingsSection.BATTERY), R.string.settings_run_in_background, R.string.settings_run_in_background_hint),
    PERM_BACKGROUND("perm.background", sec(SettingsSection.BATTERY), R.string.background_title, R.string.background_text),
    HIDE_RECENTS("bat.recents", sec(SettingsSection.BATTERY), R.string.settings_hide_from_recents, R.string.settings_hide_from_recents_hint),
    COMPANION("bat.companion", sec(SettingsSection.BATTERY), R.string.companion_wake_title, R.string.companion_wake_off, "Bluetooth Companion Device"),
    BATTERY_LIMITS("bat.limits", sec(SettingsSection.BATTERY), R.string.battery_limits_title, R.string.battery_limits_hint),
    DEVICE_BATTERY("bat.devices", sec(SettingsSection.BATTERY), R.string.device_battery_alerts_title, R.string.device_battery_alerts_hint),

    // Appearance
    LANGUAGE("app.lang", sec(SettingsSection.APPEARANCE), R.string.settings_language, gate = RowGate.LANGUAGE),
    DIRECTION("app.direction", sec(SettingsSection.APPEARANCE), R.string.settings_direction, R.string.settings_direction_hint, gate = RowGate.RIGHT_TO_LEFT),
    THEME("app.theme", sec(SettingsSection.APPEARANCE), R.string.settings_theme, words = "Hive Bloom Glass Graphite"),
    MODE("app.mode", sec(SettingsSection.APPEARANCE), R.string.settings_mode, R.string.mode_dark),
    WALLPAPER_COLORS("app.wall", sec(SettingsSection.APPEARANCE), R.string.settings_dynamic_color, words = "Material You"),
    SWATCHES("app.seed", sec(SettingsSection.APPEARANCE), R.string.settings_color_swatches),
    ARTWORK_COLOR("app.art", sec(SettingsSection.APPEARANCE), R.string.settings_theme_artwork_color, R.string.settings_theme_artwork_body),
    AMOLED("app.amoled", sec(SettingsSection.APPEARANCE), R.string.settings_amoled, R.string.settings_amoled_hint, "AMOLED OLED"),
    COMB("app.comb", sec(SettingsSection.APPEARANCE), R.string.settings_comb_motion, R.string.settings_comb_motion_hint),
    HOME_CARD_COLOR("app.homecard", sec(SettingsSection.APPEARANCE), R.string.settings_home_card_color),
    NOW_PLAYING("app.nowplaying", sec(SettingsSection.APPEARANCE), R.string.settings_show_now_playing),
    RESET_HOME("app.reset", sec(SettingsSection.APPEARANCE), R.string.settings_reset_home_all, R.string.settings_reset_home_all_hint),
    WIDGETS("app.widgets", sec(SettingsSection.APPEARANCE), R.string.widget_settings_title, R.string.widget_settings_hint),

    // Storage and privacy
    NOTIFICATION_HISTORY("storage.notif", sec(SettingsSection.STORAGE), R.string.data_notifications_title, R.string.data_notifications_subtitle),
    CLIPBOARD_HISTORY("storage.clipHist", sec(SettingsSection.STORAGE), R.string.data_clipboard_title, R.string.data_clipboard_subtitle),
    TIMELINE("storage.timeline", sec(SettingsSection.STORAGE), R.string.data_timeline_title, R.string.data_timeline_subtitle),
    DESK_TASKS("storage.deskTasks", sec(SettingsSection.STORAGE), R.string.data_desk_tasks_title, R.string.data_desk_tasks_subtitle),
    MESSAGE_CACHE("storage.msg", sec(SettingsSection.STORAGE), R.string.data_messages_title, R.string.data_messages_subtitle, "MMS"),
    PHOTO_CACHE("storage.photos", sec(SettingsSection.STORAGE), R.string.data_photos_title, R.string.data_photos_subtitle),
    RECEIVED_HISTORY("storage.recv", sec(SettingsSection.STORAGE), R.string.data_received_files_title, R.string.data_received_files_subtitle),
    START_EMPTY("storage.startEmpty", sec(SettingsSection.STORAGE), R.string.start_empty_title, R.string.start_empty_hint),
    CLEAR_EVERYTHING("storage.all", sec(SettingsSection.STORAGE), R.string.data_clear_everything_button, R.string.data_clear_everything_hint),
    EXPORT_SETTINGS("storage.export", sec(SettingsSection.STORAGE), R.string.settings_export, R.string.settings_export_hint, "JSON"),
    IMPORT_SETTINGS("storage.import", sec(SettingsSection.STORAGE), R.string.settings_import, R.string.settings_import_hint, "JSON"),
    DAILY_COUNT("storage.daily", sec(SettingsSection.STORAGE), R.string.settings_daily_count_title, R.string.settings_daily_count_body),
    PRIVACY_POLICY("storage.policy", sec(SettingsSection.STORAGE), R.string.disclosure_privacy_policy, gate = RowGate.PRIVACY_PAGE),

    // Help and about
    REPORT("help.report", sec(SettingsSection.HELP), R.string.report_title, R.string.report_entry_body),
    YOUR_REPORTS("help.reports", sec(SettingsSection.HELP), R.string.your_reports_title),
    GUIDE("help.guide", sec(SettingsSection.HELP), R.string.guide_title),
    WALKTHROUGH("help.walk", sec(SettingsSection.HELP), R.string.guide_open_walkthrough, also = listOf(R.string.walkthrough_permissions_title, R.string.settings_pair_device, R.string.settings_power_level)),
    LICENSES("help.licenses", sec(SettingsSection.HELP), R.string.licenses_title, words = "GPL open source"),
    UPDATE_CHECK("help.check", sec(SettingsSection.HELP), R.string.update_check, gate = RowGate.UPDATES),
    UPDATE_AUTO_CHECK("help.autoCheck", sec(SettingsSection.HELP), R.string.update_check_auto_title, R.string.update_check_auto_text, gate = RowGate.UPDATES),
    UPDATE_AUTO_INSTALL("help.autoInstall", sec(SettingsSection.HELP), R.string.update_auto_title, R.string.update_auto_text, gate = RowGate.UPDATES),
    UPDATE_CHANNEL("help.channel", sec(SettingsSection.HELP), R.string.update_channel_title, words = "Nightly", gate = RowGate.UPDATES),
    DISCORD("help.discord", sec(SettingsSection.HELP), R.string.community_discord_title, words = "Discord"),
    X("help.x", sec(SettingsSection.HELP), R.string.community_x_title, words = "X Twitter"),
    GITHUB("help.github", sec(SettingsSection.HELP), R.string.community_github_title, words = "GitHub issues releases", gate = RowGate.NOT_PLAY, also = listOf(R.string.licenses_source)),
    SUPPORT("help.support", sec(SettingsSection.HELP), R.string.support_title, R.string.support_body, gate = RowGate.NOT_PLAY),
    QUIT("help.quit", sec(SettingsSection.HELP), R.string.app_quit, R.string.settings_quit_hint),

    // A device's page
    DEV_USE_NOTIFICATIONS("dev.use.notifications", dev(DeviceKinds.ANY), R.string.device_use_notifications, R.string.device_use_notifications_hint),
    DEV_USE_MESSAGES("dev.use.messages", dev(DeviceKinds.PC), R.string.device_use_messages, R.string.device_use_messages_hint, "SMS MMS"),
    DEV_USE_CALLS("dev.use.calls", dev(DeviceKinds.PC), R.string.device_use_calls, R.string.device_use_calls_hint),
    DEV_USE_CONTACTS("dev.use.contacts", dev(DeviceKinds.PC), R.string.device_use_contacts, R.string.device_use_contacts_hint),
    DEV_USE_PHOTOS("dev.use.photos", dev(DeviceKinds.PC), R.string.device_use_photos, R.string.device_use_photos_hint),
    DEV_USE_SCREEN("dev.use.screen", dev(DeviceKinds.PC), R.string.device_use_screen, R.string.device_use_screen_hint),
    DEV_USE_CAMERA("dev.use.camera", dev(DeviceKinds.PC), R.string.device_use_camera, R.string.device_use_camera_hint, "webcam"),
    DEV_USE_QUICK_SETTINGS("dev.use.toggles", dev(DeviceKinds.PC), R.string.device_use_quick_settings, R.string.device_use_quick_settings_hint),
    DEV_USE_MEDIA("dev.use.media", dev(DeviceKinds.PC), R.string.device_use_media, R.string.device_use_media_hint),
    DEV_STORAGE("dev.storage", dev(DeviceKinds.ANY), R.string.storage_pc_toggle, R.string.storage_pc_toggle_hint, "File Explorer"),
    DEV_CONTROL("dev.control", dev(DeviceKinds.PEER), R.string.device_control_toggle),
    DEV_SCREEN_ASKS("dev.screenAsks", dev(DeviceKinds.PEER), R.string.phone_screen_toggle, R.string.phone_screen_toggle_hint),
    DEV_MIRROR_ASK("dev.mirrorAsk", dev(DeviceKinds.PC), R.string.mirror_ask_toggle, R.string.mirror_ask_hint),
    DEV_MANAGE_APPS("dev.manage", dev(DeviceKinds.PC), R.string.manage_apps_toggle, R.string.manage_apps_hint, gate = RowGate.NOT_PLAY, also = listOf(R.string.elevated_title)),
    DEV_MIC("dev.mic", dev(DeviceKinds.PC), R.string.mic_pc_toggle, R.string.mic_pc_toggle_hint),
    DEV_AUTO_START("dev.auto", dev(DeviceKinds.PC), R.string.start_without_asking_toggle, gate = RowGate.NOT_PLAY, also = listOf(R.string.elevated_title)),
    DEV_WIFI("dev.wifi", dev(DeviceKinds.PC), R.string.wifi_toggle, R.string.wifi_toggle_hint, "Wi-Fi WLAN"),
    DEV_WIFI_SHARE("dev.wifiShare", dev(DeviceKinds.PC), R.string.wifi_share_row, R.string.wifi_share_row_hint, "Wi-Fi WLAN WPA QR"),
    DEV_BLUETOOTH_ONLY("dev.bluetoothOnly", dev(DeviceKinds.PC), R.string.settings_bluetooth_only_title, R.string.settings_bluetooth_only_body, "Bluetooth"),
    DEV_CLIP_SHARE("dev.share", dev(DeviceKinds.ANY), R.string.clip_share_toggle, R.string.clip_share_hint),
    DEV_CLIP_ACCEPT("dev.accept", dev(DeviceKinds.ANY), R.string.clip_accept_toggle, R.string.clip_accept_hint),
    DEV_LINKS("dev.links", dev(DeviceKinds.ANY), R.string.links_device_toggle),
    DEV_BACKUP("dev.backup", dev(DeviceKinds.PC), R.string.backup_pc_toggle, R.string.backup_pc_toggle_hint, "SMS MMS", RowGate.BACKUP),
    DEV_BACKUP_CONTACTS("dev.contactsBackup", dev(DeviceKinds.PC), R.string.backup_contacts_pc_toggle, R.string.backup_contacts_pc_toggle_hint, "vCard VCF", RowGate.BACKUP),
    DEV_UNLOCK("dev.unlock", dev(DeviceKinds.PC), R.string.unlock_pc_toggle, R.string.unlock_pc_toggle_hint, gate = RowGate.UNLOCK),
    DEV_AWAY("dev.away", dev(DeviceKinds.PC), R.string.settings_away_page_title),
    DEV_UNPAIR("dev.unpair", dev(DeviceKinds.ANY), R.string.action_unpair),

    // When you're away from a PC
    AWAY_NOTIFY("away.notify", RowPlace.OnDeviceSub(SettingsSub.AWAY), R.string.proximity_notify_title),
    AWAY_CONTROL("away.control", RowPlace.OnDeviceSub(SettingsSub.AWAY), R.string.proximity_control_title),
    AWAY_CLIPBOARD("away.clip", RowPlace.OnDeviceSub(SettingsSub.AWAY), R.string.proximity_clipboard_title),
    AWAY_LEVEL("away.level", RowPlace.OnDeviceSub(SettingsSub.AWAY), R.string.proximity_level_title, words = "Bluetooth"),
    AWAY_MEASURE("away.measure", RowPlace.OnDeviceSub(SettingsSub.AWAY), R.string.proximity_measure),

    // Their own pages
    LIMIT_UPPER("lim.up", RowPlace.OnSub(SettingsSub.BATTERY_LIMITS), R.string.battery_limits_upper),
    LIMIT_LOWER("lim.lo", RowPlace.OnSub(SettingsSub.BATTERY_LIMITS), R.string.battery_limits_lower),
    LIMIT_SILENT("lim.silent", RowPlace.OnSub(SettingsSub.BATTERY_LIMITS), R.string.battery_limits_silent, R.string.battery_limits_silent_hint),
    LIMIT_PC("lim.pc", RowPlace.OnSub(SettingsSub.BATTERY_LIMITS), R.string.battery_limits_pc, R.string.battery_limits_pc_hint),
    STYLUS_PEN("stylus.pen", RowPlace.OnSub(SettingsSub.STYLUS), R.string.settings_stylus_use_as_pen, R.string.settings_stylus_use_as_pen_hint, gate = RowGate.STYLUS),
    STYLUS_BUTTON("stylus.button", RowPlace.OnSub(SettingsSub.STYLUS), R.string.settings_stylus_side_button, R.string.settings_stylus_side_button_eraser, gate = RowGate.STYLUS),
    STYLUS_PRESSURE("stylus.pressure", RowPlace.OnSub(SettingsSub.STYLUS), R.string.settings_stylus_pressure_feel, gate = RowGate.STYLUS),
    RELAY_CHECK("relay.check", RowPlace.OnSub(SettingsSub.RELAY), R.string.relay_check_all),
    RELAY_ADD("relay.add", RowPlace.OnSub(SettingsSub.RELAY), R.string.relay_add),
    BANKING_CHOOSE("banking.choose", RowPlace.OnSub(SettingsSub.BANKING), R.string.banking_choose, gate = RowGate.BANKING_PAUSE),
    BANKING_SERVICES(
        "banking.services",
        RowPlace.OnSub(SettingsSub.BANKING),
        R.string.banking_other_accessibility_title,
        R.string.banking_other_accessibility_choose,
        gate = RowGate.OTHER_SERVICES,
    ),
    ;

    companion object {
        fun byKey(key: String): SettingRow? = entries.firstOrNull { it.key == key }
    }
}

private fun sec(section: SettingsSection) = RowPlace.InSection(section)
private fun dev(kinds: DeviceKinds) = RowPlace.OnDevice(kinds)

/** A paired device as search and the home list need it. */
internal data class SettingsDevice(val id: String, val name: String, val isPc: Boolean, val online: Boolean)

/** One thing search can find: a row, where it lands, and the text it's found by. */
internal data class SearchHit(
    val row: SettingRow,
    val link: SettingsLink,
    val title: String,
    /** Where it is, as the result's second line: a section, a device, or "Studio PC › When you're away". */
    val crumb: String,
)

/**
 * The rows [query] finds: those with every word of it in their title, hint, place or
 * [SettingRow.words] and [SettingRow.also], any case. Rows in this phone's sections come first, then devices
 * and the home list, then Power and permissions, then pages of their own. A title shows
 * once per device. [label] turns a string resource into text.
 */
internal fun searchRows(
    query: String,
    context: RowContext,
    devices: List<SettingsDevice>,
    label: (Int) -> String,
): List<SearchHit> {
    val words = searchWords(query)
    if (words.isEmpty()) return emptyList()
    val typed = words.joinToString(" ")
    val hits = mutableListOf<Pair<Int, SearchHit>>()
    fun consider(row: SettingRow, link: SettingsLink, crumb: String, rank: Int) {
        val title = label(row.title)
        val hint = if (row.hint != 0) label(row.hint) else ""
        val also = row.also.joinToString(" ") { label(it) }
        val text = foldForSearch("$title $hint $crumb ${row.words} $also")
        if (words.all { it in text }) {
            // How well it fits first, then where it sits.
            hits += fit(typed, words, foldForSearch(title), foldForSearch(hint)) * 10 + rank to SearchHit(row, link, title, crumb)
        }
    }
    for (row in SettingRow.entries) {
        if (!context.allows(row.gate) || row in context.hiddenRows) continue
        when (val place = row.place) {
            RowPlace.Home -> consider(row, SettingsLink(SettingsPage.Home, row.key), label(R.string.settings_group_devices), 1)
            is RowPlace.InSection -> consider(
                row,
                SettingsLink(SettingsPage.Section(place.section), row.key),
                label(place.section.title),
                if (place.section == SettingsSection.POWER) 2 else 0,
            )
            is RowPlace.OnSub -> consider(row, SettingsLink(SettingsPage.Sub(place.sub), row.key), label(place.sub.title), 3)
            is RowPlace.OnDevice -> devices.filter { place.kind.includes(it) }.forEach { device ->
                consider(row, SettingsLink(SettingsPage.Device(device.id), row.key), device.name, 1)
            }
            is RowPlace.OnDeviceSub -> devices.filter { it.isPc }.forEach { device ->
                consider(
                    row,
                    SettingsLink(SettingsPage.Sub(place.sub, device.id), row.key),
                    device.name + " › " + label(place.sub.title),
                    3,
                )
            }
        }
    }
    val seen = HashSet<String>()
    return hits.sortedBy { it.first }.map { it.second }.filter { hit ->
        val perDevice = when (val page = hit.link.page) {
            is SettingsPage.Device -> page.id
            is SettingsPage.Sub -> page.deviceId.orEmpty()
            else -> ""
        }
        seen.add(hit.title.lowercase() + "|" + perDevice)
    }
}

private fun DeviceKinds.includes(device: SettingsDevice): Boolean = when (this) {
    DeviceKinds.ANY -> true
    DeviceKinds.PC -> device.isPc
    DeviceKinds.PEER -> !device.isPc
}

/**
 * How well a row fits what was typed, best first: its title starts with it, words of the title
 * start with it, it's somewhere in the title, in the hint, or only in where the row sits and the
 * extra terms. All folded ([foldForSearch]).
 */
private fun fit(query: String, words: List<String>, title: String, hint: String): Int = when {
    title.startsWith(query) -> 0
    words.all { word -> title.split(' ', '-', '(').any { it.startsWith(word) } } -> 1
    words.all { it in title } -> 2
    words.all { it in title || it in hint } -> 3
    else -> 4
}

/** The rows a page shows, for tests and for landing: every row placed on [page]. */
internal fun rowsOn(page: SettingsPage, context: RowContext): List<SettingRow> = SettingRow.entries.filter { row ->
    context.allows(row.gate) && when (val place = row.place) {
        RowPlace.Home -> page == SettingsPage.Home
        is RowPlace.InSection -> page == SettingsPage.Section(place.section)
        is RowPlace.OnSub -> page == SettingsPage.Sub(place.sub)
        is RowPlace.OnDevice -> page is SettingsPage.Device
        is RowPlace.OnDeviceSub -> page is SettingsPage.Sub && page.sub == place.sub && page.deviceId != null
    }
}
