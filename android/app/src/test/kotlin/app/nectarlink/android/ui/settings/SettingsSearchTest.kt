// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsSearchTest {
    private val entries = listOf(
        SettingsSearchEntry("clipboard", 1),
        SettingsSearchEntry("clipboard", 2),
        SettingsSearchEntry("remote", 3),
        SettingsSearchEntry("control", 4),
        SettingsSearchEntry("control", 5),
    )
    private val labels = mapOf(
        1 to "Clipboard",
        2 to "Sync copied passwords",
        3 to "Volume buttons control your PC",
        4 to "Control from your PC",
        5 to "Clipboard",
    )
    private val sections = mapOf("clipboard" to "Clipboard", "remote" to "Remote", "control" to "Control your PC")

    private fun search(query: String) =
        searchSettings(query, entries, { sections[it].orEmpty() }, { labels.getValue(it) }).map { it.title }

    @Test
    fun findsByEveryWordInTitleOrSectionAnyCase() {
        assertEquals(listOf(2), search("PASSWORDS"))
        // 5 is in the "Control your PC" section, so the section name finds it too.
        assertEquals(listOf(3, 4, 5), search("control pc"))
        // A section's name finds what's in it; a title shows once.
        assertEquals(listOf(1, 2), search("clipboard"))
        assertTrue(search("   ").isEmpty())
        assertTrue(search("bluetooth").isEmpty())
    }

    @Test
    fun everySectionHasAPlaceInItsCategory() {
        SETTINGS_SEARCH_INDEX.map { it.section }.toSet().forEach { section ->
            val (category, index) = settingsSectionPlace(section)
            assertTrue(section, category != "all" && index > 0)
        }
    }

    @Test
    fun findsTheRowsItUsedToMiss() {
        val titles = SETTINGS_SEARCH_INDEX.map { it.title }.toSet()
        listOf(
            R.string.settings_usb_only_title,
            R.string.settings_bluetooth_link_title,
            R.string.reconnect_known_only_title,
            R.string.reconnect_give_up_title,
            R.string.proximity_notify_title,
            R.string.settings_received_folder,
            R.string.battery_limits_upper,
            R.string.settings_daily_count_title,
            R.string.your_reports_title,
            R.string.app_quit,
        ).forEach { assertTrue(it.toString(), it in titles) }
        // Pause for banking apps was filtered for the Play build but never indexed.
        assertEquals(BuildConfig.BANKING_PAUSE, R.string.banking_title in titles)
        assertEquals(BuildConfig.STORE == "github", R.string.update_check in titles)
    }
}
