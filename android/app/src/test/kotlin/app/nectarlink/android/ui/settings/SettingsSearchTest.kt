// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import app.nectarlink.android.notifications.PermissionAsks
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Settings search (#522): every row, by its words, landing on the row itself. */
class SettingsSearchTest {

    private fun search(query: String, context: RowContext = GITHUB, devices: List<SettingsDevice> = BOTH) =
        searchRows(query, context, devices, English::label)

    @Test
    fun searchSkipsRowsHiddenByTheCurrentSettings() {
        val hidden = GITHUB.copy(hiddenRows = setOf(SettingRow.AMOLED, SettingRow.LIMIT_SILENT))
        assertFalse(search("OLED", hidden).any { it.row == SettingRow.AMOLED })
        assertFalse(search("silent at night", hidden).any { it.row == SettingRow.LIMIT_SILENT })
        assertTrue(search("battery", hidden).any { it.row == SettingRow.BATTERY_LIMITS })
    }

    @Test
    fun everyRowIsFoundByItsTitleInEveryBuild() {
        for (context in listOf(GITHUB, PLAY, FDROID)) {
            for (row in SettingRow.entries.filter { context.allows(it.gate) }) {
                val hits = search(English.label(row.title), context).filter { it.row == row }
                val expected = when (val place = row.place) {
                    is RowPlace.OnDevice -> BOTH.count {
                        when (place.kind) {
                            DeviceKinds.ANY -> true
                            DeviceKinds.PC -> it.isPc
                            DeviceKinds.PEER -> !it.isPc
                        }
                    }
                    is RowPlace.OnDeviceSub -> BOTH.count { it.isPc }
                    else -> 1
                }
                assertEquals("${row.key} in $context", expected, hits.size)
            }
        }
    }

    @Test
    fun aResultLandsOnItsOwnRowAndPage() {
        val usb = search("usb only").single { it.row == SettingRow.USB_ONLY }
        assertEquals(SettingsLink(SettingsPage.Section(SettingsSection.CONNECTION), "conn.usb"), usb.link)
        assertEquals("Connection", usb.crumb)

        val unlock = search("fingerprint").single { it.row == SettingRow.DEV_UNLOCK }
        assertEquals(SettingsLink(SettingsPage.Device("studio"), "dev.unlock"), unlock.link)
        assertEquals("Studio PC", unlock.crumb)

        val away = search("hide notifications while").single { it.row == SettingRow.AWAY_NOTIFY }
        assertEquals(SettingsPage.Sub(SettingsSub.AWAY, "studio"), away.link.page)
        assertEquals("Studio PC › When you're away", away.crumb)

        val silent = search("silent at night").single { it.row == SettingRow.LIMIT_SILENT }
        assertEquals(SettingsLink(SettingsPage.Sub(SettingsSub.BATTERY_LIMITS), "lim.silent"), silent.link)
    }

    @Test
    fun plainWordsFindWhatTheyMean() {
        assertTrue(search("battery").any { it.row == SettingRow.BATTERY_LIMITS })
        assertTrue(search("battery").any { it.row == SettingRow.PERM_BACKGROUND })
        assertTrue(search("battery").any { it.row == SettingRow.DEVICE_BATTERY })
        assertTrue(search("fully charged").any { it.row == SettingRow.DEVICE_BATTERY })
        assertTrue(search("dark").any { it.row == SettingRow.MODE })
        assertTrue(search("OLED").any { it.row == SettingRow.AMOLED })
        assertTrue(search("adb").any { it.row == SettingRow.POWER_LEVEL })
        assertTrue(search("shizuku").any { it.row == SettingRow.POWER_ELEVATED })
        assertTrue(search("banking").any { it.row == SettingRow.BANKING })
        // A device's name finds what that device may do.
        val studio = search("studio")
        assertTrue(studio.any { it.row == SettingRow.DEV_MIC })
        assertTrue(search("bluetooth only").any { it.row == SettingRow.DEV_BLUETOOTH_ONLY })
        assertTrue(studio.none { it.row == SettingRow.DEV_CONTROL })
        assertTrue(search("pixel tablet").any { it.row == SettingRow.DEV_CONTROL })
    }

    /** What a row's hint said before it got shorter, or went, still finds the row. */
    @Test
    fun wordsTheHintsNoLongerSayStillFindTheRow() {
        val words = listOf(
            "wallpaper" to SettingRow.WALLPAPER_COLORS,
            "folder" to SettingRow.SAVE_FOLDER,
            "setup" to SettingRow.WALKTHROUGH,
            "permissions" to SettingRow.WALKTHROUGH,
            "pair" to SettingRow.WALKTHROUGH,
            "power level" to SettingRow.WALKTHROUGH,
            "game controller" to SettingRow.GAMEPAD_AUTO_HIDE,
            "source code" to SettingRow.GITHUB,
            "issues" to SettingRow.GITHUB,
            "notifications" to SettingRow.PC_MEDIA,
            "media controls" to SettingRow.PC_MEDIA,
            "wi-fi" to SettingRow.MOBILE_DATA,
            "lte" to SettingRow.MOBILE_DATA,
            "companion device" to SettingRow.COMPANION,
            "photos" to SettingRow.CLIP_SAVE_IMAGES,
            "share" to SettingRow.CLIP_SAVE_IMAGES,
            "elevated" to SettingRow.AUTO_WIRELESS,
            "elevated" to SettingRow.ON_DEMAND,
            "elevated" to SettingRow.DEV_MANAGE_APPS,
            "elevated" to SettingRow.DEV_AUTO_START,
            "assist" to SettingRow.HIDE_KEYBOARD,
            "notification" to SettingRow.PERM_OVERLAY,
            "mouse wheel" to SettingRow.WHEEL_FINGER,
            "touchpad" to SettingRow.WHEEL_FINGER,
            "speaker" to SettingRow.PAUSE_ON_PC_SOUND_STOP,
            "wi-fi" to SettingRow.USB_ONLY,
            "mobile data" to SettingRow.USB_ONLY,
        )
        for ((word, row) in words) assertTrue("$word finds ${row.key}", search(word).any { it.row == row })
    }

    @Test
    fun everythingAPcMayUseHasASwitchOnItsPage() {
        val rows = rowsOn(SettingsPage.Device(STUDIO.id), GITHUB)
        for (access in DeviceAccess.entries) assertTrue(access.name, access.row in rows)
        // Another phone only gets notifications of these.
        val tablet = search("pixel tablet").map { it.row }
        assertEquals(listOf(DeviceAccess.NOTIFICATIONS), DeviceAccess.entries.filter { it.row in tablet })
        // A PC's "Allow on phone" lands on the switch itself.
        val ask = "allow:messages"
        assertEquals(
            SettingsLink(SettingsPage.Device("studio"), SettingRow.DEV_USE_MESSAGES.key),
            settingsLinkFor(PermissionAsks.targetFor(ask)!!, PermissionAsks.rowFor(ask), "studio"),
        )
    }

    /** The PC's Files page asks for `storage`, whose switch is far down the page. */
    @Test
    fun aPcsAskForAnotherSwitchLandsOnItToo() {
        val rows = rowsOn(SettingsPage.Device(STUDIO.id), GITHUB)
        val asks = mapOf(
            "storage" to SettingRow.DEV_STORAGE,
            "mic" to SettingRow.DEV_MIC,
            "wifi_share" to SettingRow.DEV_WIFI,
            "clipboard_receive" to SettingRow.DEV_CLIP_ACCEPT,
            "links" to SettingRow.DEV_LINKS,
            "backup" to SettingRow.DEV_BACKUP,
            "contacts_backup" to SettingRow.DEV_BACKUP_CONTACTS,
            "unlock" to SettingRow.DEV_UNLOCK,
        )
        for ((toggle, row) in asks) {
            assertEquals(row.key, PermissionAsks.rowFor("allow:$toggle"))
            assertTrue(toggle, row in rows)
        }
        assertNull(PermissionAsks.rowFor("allow:something_new"))
    }

    @Test
    fun theBestMatchComesFirst() {
        assertEquals(SettingRow.RING_SOUND, search("ring").first().row)
        assertEquals(SettingRow.USB_ONLY, search("usb").first().row)
        assertEquals(SettingRow.BATTERY_LIMITS, search("battery").first().row)
    }

    @Test
    fun anyCaseEveryWordAndNothingForBlankOrNonsense() {
        assertEquals(search("RELAY servers").map { it.row }, search("relay SERVERS").map { it.row })
        assertTrue(search("relay servers").any { it.row == SettingRow.RELAY })
        assertTrue(search("   ").isEmpty())
        assertTrue(search("zzqxv").isEmpty())
    }

    @Test
    fun thisPhonesSectionsComeBeforePowerAndPagesOfTheirOwn() {
        val hits = search("notification")
        val firstPower = hits.indexOfFirst { it.link.page == SettingsPage.Section(SettingsSection.POWER) }
        val firstSection = hits.indexOfFirst {
            val page = it.link.page
            page is SettingsPage.Section && page.section != SettingsSection.POWER
        }
        assertTrue(firstSection >= 0)
        assertTrue(firstPower == -1 || firstSection < firstPower)
    }

    @Test
    fun onlyGithubOffersPcHistoryBackup() {
        for (context in listOf(GITHUB, PLAY, FDROID)) for (row in listOf(SettingRow.DEV_BACKUP, SettingRow.DEV_BACKUP_CONTACTS)) {
            val offered = context == GITHUB
            assertEquals(offered, context.backup)
            assertEquals(offered, row in rowsOn(SettingsPage.Device(STUDIO.id), context))
            assertEquals(offered, search(English.label(row.title), context).any { it.row == row })
        }
    }

    @Test
    fun eachBuildFindsOnlyItsOwnRows() {
        fun rows(context: RowContext) = SettingRow.entries.filter { context.allows(it.gate) }.toSet()
        val play = rows(PLAY)
        val github = rows(GITHUB)
        val fdroid = rows(FDROID)
        // What the Play build leaves out, and what only it has.
        listOf(
            SettingRow.KEEP_LISTED, SettingRow.GITHUB, SettingRow.SUPPORT, SettingRow.DEV_MANAGE_APPS,
            SettingRow.DEV_AUTO_START, SettingRow.PERM_OVERLAY, SettingRow.PERM_ALL_FILES,
            SettingRow.UPDATE_CHECK, SettingRow.UPDATE_AUTO_CHECK, SettingRow.UPDATE_AUTO_INSTALL, SettingRow.UPDATE_CHANNEL,
        ).forEach { assertFalse(it.key, it in play) }
        listOf(SettingRow.PERM_APPS, SettingRow.PRIVACY_POLICY).forEach {
            assertTrue(it.key, it in play)
            assertFalse(it.key, it in github)
            assertFalse(it.key, it in fdroid)
        }
        // Only the GitHub build updates itself.
        assertTrue(SettingRow.UPDATE_CHECK in github)
        assertFalse(SettingRow.UPDATE_CHECK in fdroid)
        // Search follows: Play doesn't find GitHub, GitHub finds it.
        assertTrue(search("github", PLAY).none { it.row == SettingRow.GITHUB })
        assertTrue(search("github", GITHUB).any { it.row == SettingRow.GITHUB })
        // A Play build made without the banking pause has neither it nor Assist on demand.
        val noPause = rows(PLAY.copy(bankingPause = false))
        listOf(SettingRow.BANKING, SettingRow.ON_DEMAND, SettingRow.BANKING_CHOOSE).forEach { assertFalse(it.key, it in noPause) }
        // With the system add-on covering Elevated, its setup isn't there to find.
        assertFalse(SettingRow.POWER_ELEVATED in rows(GITHUB.copy(elevatedSetupShown = false)))
    }

    @Test
    fun withNothingPairedDeviceRowsStayOut() {
        assertTrue(search("unlock", devices = emptyList()).none { it.row.place is RowPlace.OnDevice })
        assertTrue(search("pair a device", devices = emptyList()).any { it.row == SettingRow.PAIR })
    }
}
