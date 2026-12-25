// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.app.Application
import android.content.Context
import android.os.Looper
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.desk.DeskStyle
import app.nectarlink.android.ui.home.HomeDeviceKind
import app.nectarlink.android.ui.home.HomeLayoutRules
import app.nectarlink.android.ui.home.HomeLayoutStore
import app.nectarlink.android.ui.theme.Appearance
import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** An import is saved whole, whenever the app stops, and can't turn on what it must not (#1709). */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SettingsImportTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val waiting get() = SettingsImport.file(context)

    @Before
    fun nothingWaiting() {
        waiting.delete()
        // Kept once for the process, with the preferences of the test before this one.
        HomeLayoutStore::class.java.getDeclaredField("repo").apply { isAccessible = true }.set(null, null)
    }

    private fun setting(key: String) = checkNotNull(CopiedSettings.byKey(key)) { key }

    private fun picked(vararg values: Pair<String, Any>) = values.associate { (key, value) -> setting(key) to value }

    private fun now(key: String) = SettingsNow(context, CoreState()).value(setting(key))

    /** One from each file the app keeps settings in, and all the core keeps. */
    private val everywhere = picked(
        "look.theme" to "graphite", "look.mode" to "dark", "look.homeCardColor" to "#7C3AED", "screen.touchpadSpeed" to 1.1f,
        "clipboard.saveImages" to true, "clipboard.screenshots" to true, "screen.hideKeyboard" to false, "stylus.pressure" to "firm",
        "connection.stopLookingMinutes" to 60, "battery.limits" to true, "battery.unplugAt" to 85, "battery.otherDevicesAlerts" to false,
        "desk.background" to "Accent", "desk.seconds" to true, "newPc.photos" to false, "updates.channel" to "nightly",
        "clipboard.history" to false, "privacy.timelineDays" to 30,
    )
    private val own = everywhere.filterKeys { it.place !is Place.InCore }
    private val inCore = everywhere.filterKeys { it.place is Place.InCore }

    private fun assertOwnSaved() {
        for ((setting, value) in own) assertEquals(setting.key, value, now(setting.key))
    }

    @Test
    fun `an imported direction counts at once, also in a screen that's open`() {
        val open = Preferences(context)
        assertTrue(SettingsImport.begin(context, picked("look.direction" to Appearance.LEFT_TO_RIGHT)))
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(Appearance.LEFT_TO_RIGHT, open.appearance.value.direction)
    }

    @Test
    fun `an import is saved where the app reads it, and the core's part waits for the core`() {
        assertTrue(SettingsImport.begin(context, everywhere))
        assertOwnSaved()
        assertEquals("graphite", Preferences(context).appearance.value.theme)
        assertEquals(DeskStyle.Background.Accent, DeskStyle.load(context).background)
        BatteryLimits.reload(context)
        assertEquals(85, BatteryLimits.current(context).unplugAt)
        assertTrue(PhoneClipboard.screenshotSyncSince(context) <= System.currentTimeMillis())

        assertTrue(waiting.exists())
        val saved = mutableMapOf<Place.InCore, Any>()
        SettingsImport.finishInCore(context) { place, value -> saved[place] = value }
        assertEquals(inCore.mapKeys { it.key.place }, saved.toMap())
        assertFalse("nothing is left to do", waiting.exists())
    }

    /**
     * The app dies right after the import was written down: none of the settings' own files
     * have changed. The next start, before anything reads a setting, saves all of them.
     */
    @Test
    fun `an app that stops before anything is saved finishes at the next start`() {
        waiting.writeText(SettingsFile.write(everywhere, "test"))
        assertEquals("system", now("look.mode"))
        SettingsImport.resume(context)
        assertOwnSaved()
        val saved = mutableMapOf<Place.InCore, Any>()
        SettingsImport.finishInCore(context) { place, value -> saved[place] = value }
        assertEquals(2, saved.size)
        assertFalse(waiting.exists())
    }

    @Test
    fun `an app that stops between two files finishes at the next start`() {
        waiting.writeText(SettingsFile.write(everywhere, "test"))
        // The first file made it to the disk, the others didn't.
        context.getSharedPreferences("appearance", 0).edit().putString("theme", "graphite").putString("mode", "dark").commit()
        SettingsImport.resume(context)
        assertOwnSaved()
    }

    @Test
    fun `an app that stops before the core has its part goes on with only that`() {
        assertTrue(SettingsImport.begin(context, everywhere))
        // The user changes one of the imported settings; the next start leaves it alone.
        context.getSharedPreferences("appearance", 0).edit().putString("mode", "light").commit()
        SettingsImport.resume(context)
        assertEquals("light", now("look.mode"))
        val saved = mutableMapOf<Place.InCore, Any>()
        SettingsImport.finishInCore(context) { place, value -> saved[place] = value }
        assertEquals(inCore.mapKeys { it.key.place }, saved.toMap())
    }

    @Test
    fun `what the core couldn't save is tried again, and only that`() {
        assertTrue(SettingsImport.begin(context, inCore))
        SettingsImport.finishInCore(context) { place, _ -> if (place == Place.InCore.TIMELINE_DAYS) throw IOException("full") }
        val again = mutableListOf<Place.InCore>()
        SettingsImport.finishInCore(context) { place, _ -> again += place }
        assertEquals(listOf(Place.InCore.TIMELINE_DAYS), again)
        assertFalse(waiting.exists())
    }

    @Test
    fun `an import that can't be written down changes nothing`() {
        // A folder in its place: the file can't be written.
        assertTrue(waiting.mkdirs())
        java.io.File(waiting, "in the way").writeText("x")
        val before = CopiedSettings.all.associate { it.key to now(it.key) }
        assertFalse(SettingsImport.begin(context, own))
        assertEquals(before, CopiedSettings.all.associate { it.key to now(it.key) })
        waiting.deleteRecursively()
    }

    @Test
    fun `nothing sensitive is turned on, not even from the file an import leaves for the next start`() {
        context.getSharedPreferences("reports", 0).edit().putBoolean("daily_count", false).commit()
        val on = CopiedSettings.all.filter { it.never != null }.associateWith { checkNotNull(it.never) }
        assertTrue(SettingsImport.begin(context, on))
        assertFalse(waiting.exists())
        waiting.writeText(SettingsFile.write(on, "test"))
        SettingsImport.resume(context)
        SettingsImport.finishInCore(context) { place, _ -> error("$place was turned on") }
        assertEquals(false, now("clipboard.passwords"))
        assertEquals(false, now("files.openReceived"))
        assertEquals(false, now("privacy.dailyCount"))
        assertTrue(context.getSharedPreferences(NewPcSwitches.PREFS, 0).all.isEmpty())
    }

    @Test
    fun `a damaged file is not acted on`() {
        waiting.writeText("{\"settings\":{\"look.mode\":\"da")
        SettingsImport.resume(context)
        SettingsImport.finishInCore(context) { place, _ -> error("$place changed") }
        assertEquals("system", now("look.mode"))
    }

    @Test
    fun `a Home layout becomes what a new device starts with`() {
        val default = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        val layout = HomeLayoutRules.toJson(HomeLayoutRules.normalizeLoaded(default.copy(columns = 3), HomeDeviceKind.PC).first)
        assertTrue(SettingsImport.begin(context, picked("home.pc" to layout)))
        assertEquals(layout, now("home.pc"))
        assertFalse(waiting.exists())
    }

    /** An open screen follows without being opened again. */
    @Test
    fun `the app's open screens show the imported settings`() {
        val preferences = Preferences(context)
        assertTrue(SettingsImport.begin(context, picked("look.mode" to "light", "screen.resolution" to 1080, "sound.pcMedia" to false)))
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals("light", preferences.appearance.value.mode)
        assertEquals(1080, preferences.screenResolution.value)
        assertFalse(preferences.pcMediaNotification.value)
    }
}
