// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android

import app.nectarlink.android.ui.home.HomeCardIds
import app.nectarlink.android.ui.home.HomeCardItemIds
import app.nectarlink.android.ui.home.HomeDeviceKind
import app.nectarlink.android.ui.home.HomeLayoutRepository
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.DataInputStream

/**
 * The names the app saves people's data under: SharedPreferences files, their
 * keys, and the Home card and item IDs kept in saved layouts. Renaming any of
 * them loses what people set, so they're pinned before files are split or
 * moved. Each constant is read from its compiled class without running it.
 */
class SavedNamesTest {
    @Test
    fun prefsFilesKeepTheirNames() {
        assertConstants(PREFS_FILES)
        // Named in place where they're opened.
        for ((owner, name) in PREFS_FILES_IN_PLACE) {
            assertTrue("$owner still opens \"$name\"", name in strings(owner))
        }
    }

    @Test
    fun prefsKeysKeepTheirNames() {
        assertConstants(PREFS_KEYS)
    }

    @Test
    fun savedHomeLayoutsKeepTheirKeys() {
        assertEquals("home", HomeLayoutRepository.PREFS_HOME)
        assertEquals("layout_v1:abc", HomeLayoutRepository.deviceKey("abc"))
        assertEquals("layout_v1:default:pc", HomeLayoutRepository.defaultKey(HomeDeviceKind.PC))
        assertEquals("layout_v1:default:peer", HomeLayoutRepository.defaultKey(HomeDeviceKind.PEER))
        assertEquals("layout_v1_corrupt:abc", HomeLayoutRepository.corruptKey("abc"))
    }

    @Test
    fun homeCardIdsKeepTheirValues() {
        assertEquals(
            listOf(
                "pc", "peer", "nowPlaying", "control", "send", "sound", "systemPower", "localSend", "clipboard",
                "timeline",
            ),
            listOf(
                HomeCardIds.PC,
                HomeCardIds.PEER,
                HomeCardIds.NOW_PLAYING,
                HomeCardIds.CONTROL,
                HomeCardIds.SEND,
                HomeCardIds.SOUND,
                HomeCardIds.SYSTEM_POWER,
                HomeCardIds.LOCAL_SEND,
                HomeCardIds.CLIPBOARD,
                HomeCardIds.TIMELINE,
            ),
        )
    }

    @Test
    fun homeCardItemIdsKeepTheirValues() {
        assertEquals(
            listOf(
                "remote", "deck", "desk", "webcam",
                "sendFiles", "sendFolder", "sendClipboard", "browsePcFiles", "chat",
                "radios", "brightness", "record", "ring", "unlock", "lock", "sleep", "hibernate", "shutdown", "restart",
                "ring", "sendFiles", "sendClipboard", "chat", "control", "seeScreen",
            ),
            listOf(
                HomeCardItemIds.REMOTE,
                HomeCardItemIds.DECK,
                HomeCardItemIds.DESK,
                HomeCardItemIds.WEBCAM,
                HomeCardItemIds.SEND_FILES,
                HomeCardItemIds.SEND_FOLDER,
                HomeCardItemIds.SEND_CLIPBOARD,
                HomeCardItemIds.BROWSE_PC_FILES,
                HomeCardItemIds.CHAT,
                HomeCardItemIds.RADIOS,
                HomeCardItemIds.BRIGHTNESS,
                HomeCardItemIds.RECORD,
                HomeCardItemIds.RING,
                HomeCardItemIds.UNLOCK,
                HomeCardItemIds.LOCK,
                HomeCardItemIds.SLEEP,
                HomeCardItemIds.HIBERNATE,
                HomeCardItemIds.SHUTDOWN,
                HomeCardItemIds.RESTART,
                HomeCardItemIds.PEER_RING,
                HomeCardItemIds.PEER_SEND_FILES,
                HomeCardItemIds.PEER_SEND_CLIPBOARD,
                HomeCardItemIds.PEER_CHAT,
                HomeCardItemIds.PEER_CONTROL,
                HomeCardItemIds.PEER_SCREEN,
            ),
        )
    }

    private fun assertConstants(table: List<Triple<String, String, String>>) {
        for ((owner, field, value) in table) {
            assertEquals("$owner.$field", value, constants(owner)[field])
        }
    }

    // ---- Reading a compiled class's constants (no class is loaded or run) ----

    private class ClassConstants(val fields: Map<String, String>, val strings: Set<String>)

    private val parsed = HashMap<String, ClassConstants?>()

    /** The class's string constants by field name, with its companion's. */
    private fun constants(owner: String): Map<String, String> =
        (read(owner)?.fields.orEmpty()) + (read("$owner\$Companion")?.fields.orEmpty())

    /** Every string the class (or its companion) has in its constant pool. */
    private fun strings(owner: String): Set<String> =
        (read(owner)?.strings.orEmpty()) + (read("$owner\$Companion")?.strings.orEmpty())

    private fun read(owner: String): ClassConstants? = parsed.getOrPut(owner) {
        val path = "app/nectarlink/android/" + owner.replace('.', '/') + ".class"
        javaClass.classLoader!!.getResourceAsStream(path)?.use { parse(DataInputStream(it)) }
    }

    private fun parse(input: DataInputStream): ClassConstants {
        check(input.readInt() == 0xCAFEBABE.toInt()) { "not a class file" }
        input.readUnsignedShort()
        input.readUnsignedShort()
        val count = input.readUnsignedShort()
        val utf8 = arrayOfNulls<String>(count)
        val stringRef = IntArray(count)
        var i = 1
        while (i < count) {
            when (val tag = input.readUnsignedByte()) {
                1 -> utf8[i] = input.readUTF()
                8 -> stringRef[i] = input.readUnsignedShort()
                3, 4, 9, 10, 11, 12, 17, 18 -> input.skipBytes(4)
                5, 6 -> {
                    input.skipBytes(8)
                    i++
                }
                7, 16, 19, 20 -> input.skipBytes(2)
                15 -> input.skipBytes(3)
                else -> error("constant pool tag $tag")
            }
            i++
        }
        input.skipBytes(6)
        input.skipBytes(2 * input.readUnsignedShort())
        val fields = HashMap<String, String>()
        repeat(input.readUnsignedShort()) {
            input.readUnsignedShort()
            val name = utf8[input.readUnsignedShort()]
            input.readUnsignedShort()
            repeat(input.readUnsignedShort()) {
                val attribute = utf8[input.readUnsignedShort()]
                val length = input.readInt()
                if (attribute == "ConstantValue" && length == 2) {
                    val value = input.readUnsignedShort()
                    if (stringRef[value] != 0 && name != null) {
                        utf8[stringRef[value]]?.let { fields[name] = it }
                    }
                } else {
                    input.skipBytes(length)
                }
            }
        }
        val strings = stringRef.filter { it != 0 }.mapNotNull { utf8[it] }.toSet()
        return ClassConstants(fields, strings)
    }

    private companion object {
        /** SharedPreferences files, by the constant that names them. */
        val PREFS_FILES = listOf(
            Triple("banking.AssistOnDemand", "PREFS", "assist_on_demand"),
            Triple("banking.BankingPause", "PREFS", "banking_pause"),
            Triple("calls.CallEarpiece", "PREFS", "call_earpiece"),
            Triple("calls.PhoneCalls", "PREFS", "phone_calls"),
            Triple("clipboard.ClipboardPeers", "PREFS", "clipboard_peers"),
            Triple("clipboard.PhoneClipboard", "PREFS", "clipboard"),
            Triple("clipboard.SendActivity", "PREFS_INTERNAL", "send_activity_internal"),
            Triple("core.HarmonyOs", "PREFS", "harmony_os"),
            Triple("core.ReconnectPolicy", "PREFS", "reconnect"),
            Triple("core.Ringer", "PREFS", "ringer"),
            Triple("diag.Crashes", "PREFS", "diag"),
            Triple("diag.Reports", "PREFS", "reports"),
            Triple("elevated.Elevated", "PREFS", "elevated"),
            Triple("elevated.WheelAsFinger", "PREFS", "wheel_as_finger"),
            Triple("files.ReceiveDestination", "PREFS", "receive_folder"),
            Triple("files.ReceiveStarts", "PREFS", "receive_starts"),
            Triple("files.TransferNotifications", "PREFS", "transfers"),
            Triple("mirror.AppManage", "PREFS", "app_manage"),
            Triple("mirror.AssistListing", "PREFS", "assist_listing"),
            Triple("mirror.MirrorAsk", "PREFS", "mirror_ask"),
            Triple("mirror.PcSoundVolume", "PREFS", "pc_sound_volume"),
            Triple("mirror.PhoneQuiet", "PREFS", "phone_quiet"),
            Triple("mirror.SoftKeyboardHider", "PREFS", "soft_keyboard_hider"),
            Triple("mirror.ScreenNotice", "PREFS", "screen_seen"),
            Triple("service.PcAutoStart", "PREFS", "pc_auto_start"),
            Triple("settings.NewPcSwitches", "PREFS", "new_pc_switches"),
            Triple("storage.PhoneStorage", "PREFS_NAME", "nectarlink_storage_saf"),
            Triple("storage.PhoneStorage", "VOLUMES_PREFS", "nectarlink_storage_volumes"),
            Triple("ui.Disclosures", "PREFS", "disclosures"),
            Triple("ui.StarNotification", "PREFS", "star_notification"),
            Triple("ui.WhatsNew", "PREFS", "whats_new"),
            Triple("ui.remote.PcControlModePrefs", "PREFS", "pc_viewer"),
            Triple("ui.remote.pages.PagesStore", "PREFS", "control_pages"),
            Triple("ui.remote.PcViewerSound", "PREFS", "pc_viewer"),
            Triple("ui.remote.ScreenSwipeTips", "PREFS", "pc_viewer"),
            Triple("unlock.LinuxUnlockKeys", "PREFS", "linux_unlock_keys"),
            Triple("widget.Widgets", "PREFS", "widgets"),
            Triple("ui.home.HomeLayoutRepository", "PREFS_HOME", "home"),
        )

        /** Files opened by a name written where they're opened. */
        val PREFS_FILES_IN_PLACE = listOf(
            "ui.Preferences" to "appearance",
            "ui.desk.DeskStyle" to "desk",
            "ui.PairingLinks" to "pairing_links",
            "ui.remote.ScreenControlsPrefs" to "pc_viewer",
            "photos.RecentPhotos" to "photos",
        )

        /** Keys in those files, by the constant that names them. */
        val PREFS_KEYS = listOf(
            Triple("banking.AssistOnDemand", "BANKING_OFFERED", "banking_offered"),
            Triple("banking.AssistOnDemand", "BANKING_OFFER_PENDING", "banking_offer_pending"),
            Triple("banking.AssistOnDemand", "ENABLED", "enabled"),
            Triple("banking.AssistOnDemand", "OFF_BY_US", "off_by_us"),
            Triple("banking.BankingPause", "APPS", "apps"),
            Triple("banking.BankingPause", "PAUSED", "paused"),
            Triple("calls.CallEarpiece", "KEY_VOLUME", "volume"),
            Triple("calls.PhoneCalls", "MUTED_RINGER", "muted_ringer"),
            Triple("clipboard.ClipboardPeers", "NOT_SHARED", "not_shared"),
            Triple("clipboard.PhoneClipboard", "SCREENSHOT_SYNC_SINCE", "screenshot_sync_since"),
            Triple("clipboard.PhoneClipboard", "SYNC_PASSWORDS", "sync_passwords"),
            Triple("clipboard.SendActivity", "KEY_TOKEN", "token"),
            Triple("core.HarmonyOs", "KEY_FAILED_VISITS", "assist_failed_visits"),
            Triple("core.HarmonyOs", "KEY_VISIT_PENDING", "assist_visit_pending"),
            Triple("core.ReconnectPolicy", "GIVE_UP_MINUTES", "give_up_minutes"),
            Triple("core.ReconnectPolicy", "KNOWN_NETWORKS", "known_networks"),
            Triple("core.ReconnectPolicy", "KNOWN_ONLY", "known_only"),
            Triple("core.ReconnectPolicy", "KNOWN_ORDER", "known_order"),
            Triple("core.Ringer", "KEY_RING_SOUND", "ring_sound"),
            Triple("core.Ringer", "KEY_SAVED_ALARM_VOLUME", "saved_alarm_volume"),
            Triple("diag.Crashes", "BACKGROUND_KILLS", "background_kills"),
            Triple("diag.Crashes", "CLOSED_AT", "closed_at"),
            Triple("diag.Crashes", "LAST_EXIT_SEEN", "last_exit_seen"),
            Triple("diag.Reports", "KEY_DAILY_COUNT", "daily_count"),
            Triple("diag.Reports", "KEY_DAILY_COUNT_STARTED", "daily_count_started"),
            Triple("elevated.Elevated", "COMPILED_VERSION", "compiled_version"),
            Triple("elevated.Elevated", "HELD", "held"),
            Triple("elevated.Elevated", "PAIRED", "paired"),
            Triple("elevated.Elevated", "ROOT", "root"),
            Triple("elevated.Elevated", "SHIZUKU", "shizuku"),
            Triple("elevated.Elevated", "TURN_ON_WIRELESS", "turn_on_wireless_debugging"),
            Triple("elevated.Elevated", "WIRELESS_DECLINED", "wireless_debugging_declined"),
            Triple("elevated.Elevated", "WIRELESS_NETWORKS", "wireless_debugging_networks"),
            Triple("elevated.WheelAsFinger", "ENABLED", "enabled"),
            Triple("files.ReceiveDestination", "TREE", "tree"),
            Triple("files.ReceiveDestination", "LABEL", "label"),
            Triple("files.ReceiveDestination", "TREES", "trees"),
            Triple("files.ReceiveDestination", "TOLD", "told"),
            Triple("files.TransferNotifications", "OPEN_SHARED_FILES", "open_shared_files"),
            Triple("mirror.AppManage", "KEY", "pcs"),
            Triple("mirror.AssistListing", "SETUP_AT", "setup_at"),
            Triple("mirror.MirrorAsk", "KEY", "pcs"),
            Triple("mirror.PhoneQuiet", "KEY_SPEAKER", "volume"),
            Triple("mirror.SoftKeyboardHider", "ENABLED", "enabled"),
            Triple("photos.RecentPhotos", "LAST_ID", "lastId"),
            Triple("photos.RecentPhotos", "LAST_SEEN", "lastSeen"),
            Triple("photos.RecentPhotos", "PLACE_ASKED", "placeAsked"),
            Triple("service.PcAutoStart", "KEY", "pcs"),
            Triple("settings.NewPcSwitches", "KNOWN", "known_pcs"),
            Triple("settings.NewPcSwitches", "LEFT", "left_pcs"),
            Triple("storage.PhoneStorage", "KEY_TREES", "trees"),
            Triple("storage.PhoneStorage", "KEY_SEEN_VOLUMES", "seen"),
            Triple("ui.PairingLinks", "KEY", "used"),
            Triple("ui.Preferences", "AMOLED", "amoled_black"),
            Triple("ui.Preferences", "AWAY_MODE", "away_mode"),
            Triple("ui.Preferences", "BACKGROUND_SERVICE_ENABLED", "background_service_enabled"),
            Triple("ui.Preferences", "BLUETOOTH_LINK", "bluetooth_link"),
            Triple("ui.Preferences", "COMB_MOTION", "comb_motion"),
            Triple("ui.Preferences", "COMMUNITY_ARMED", "community_invite_armed"),
            Triple("ui.Preferences", "COMMUNITY_AT", "community_invite_at"),
            Triple("ui.Preferences", "COMMUNITY_COUNT", "community_invite_count"),
            Triple("ui.Preferences", "COMMUNITY_DONE", "community_invite_done"),
            Triple("ui.Preferences", "COMMUNITY_VERSION", "community_invite_version"),
            Triple("ui.Preferences", "DYNAMIC", "dynamic_color"),
            Triple("ui.Preferences", "HIDE_FROM_RECENTS", "hide_from_recents"),
            Triple("ui.Preferences", "HIVE_INVITE_LINE", "hive_invite_answered_line"),
            Triple("ui.Preferences", "HOME_CARD_SEED", "home_card_seed"),
            Triple("ui.Preferences", "MODE", "mode"),
            Triple("ui.Preferences", "OWN_NAME", "own_name"),
            Triple("ui.Preferences", "PAUSE_MEDIA_ON_PC_SOUND_STOP", "pause_media_on_pc_sound_stop"),
            Triple("ui.Preferences", "PC_MEDIA_NOTIFICATION", "pc_media_notification"),
            Triple("ui.Preferences", "PC_SOUND_BUFFER_MS", "pc_sound_buffer_ms"),
            Triple("ui.Preferences", "QUIET_WHILE_USING_PC", "quiet_while_using_pc"),
            Triple("ui.Preferences", "SCREEN_FRAME_RATE", "pc_screen_frame_rate"),
            Triple("ui.Preferences", "SCREEN_RESOLUTION", "pc_screen_resolution"),
            Triple("ui.Preferences", "SEED", "seed"),
            Triple("ui.Preferences", "SELECTED_HOME_DEVICE_ID", "selected_home_device_id"),
            Triple("ui.Preferences", "SHOW_NOW_PLAYING", "show_now_playing"),
            Triple("ui.Preferences", "START_EMPTY", "start_empty"),
            Triple("ui.Preferences", "SUGGEST_CLIPBOARD_ACTIONS", "suggest_clipboard_actions"),
            Triple("ui.Preferences", "THEME", "theme"),
            Triple("ui.Preferences", "TOUCHPAD_SENSITIVITY", "touchpad_sensitivity"),
            Triple("ui.Preferences", "USB_ONLY", "usb_only"),
            Triple("ui.Preferences", "VOLUME_KEYS_CONTROL_PC", "volume_keys_control_pc"),
            Triple("ui.Preferences", "WALKTHROUGH_COMPLETED", "walkthrough_completed"),
            Triple("ui.Preferences", "WALKTHROUGH_STEP", "walkthrough_step"),
            Triple("ui.Preferences", "WHATS_NEW_GUIDE_DISMISSED", "whats_new_guide_dismissed"),
            Triple("ui.StarNotification", "POSTED", "posted"),
            Triple("ui.WhatsNew", "VERSION_CODE", "version_code"),
            Triple("ui.desk.DeskStyle", "BACKGROUND", "background"),
            Triple("ui.desk.DeskStyle", "BATTERY", "battery"),
            Triple("ui.desk.DeskStyle", "DATE", "date"),
            Triple("ui.desk.DeskStyle", "FONT", "font"),
            Triple("ui.desk.DeskStyle", "MEDIA", "media"),
            Triple("ui.desk.DeskStyle", "SECONDS", "seconds"),
            Triple("ui.home.HomeFolds", "KEY", "folded_sections"),
            Triple("ui.home.HomeLayoutRepository", "KEY_SEEN_IDS", "layout_v1_seen_ids"),
            Triple("ui.home.HomeSetupPrompt", "KEY_HIDDEN", "setup_card_hidden"),
            Triple("ui.remote.PcControlModePrefs", "MOUSE_HINT", "mouse_mode_hint_shown"),
            Triple("ui.remote.PcViewerSound", "KEY", "sound_on_phone"),
            Triple("widget.Widgets", "KEY_PC", "pc_"),
            // Prefixes, with an ID after them.
            Triple("ui.home.HomeLayoutRepository", "PREFIX", "layout_v1:"),
            Triple("ui.home.HomeLayoutRepository", "CORRUPT_PREFIX", "layout_v1_corrupt:"),
            Triple("ui.remote.ScreenControlsPrefs", "PREFIX", "pc_screen_controls_"),
            Triple("ui.remote.pages.PagesStore", "PAGES", "pages_v1"),
            Triple("ui.remote.pages.PagesStore", "ASIDE", "pages_v1_aside"),
            Triple("ui.remote.pages.PagesStore", "LAST_PAGE", "last_page_"),
        )
    }
}
