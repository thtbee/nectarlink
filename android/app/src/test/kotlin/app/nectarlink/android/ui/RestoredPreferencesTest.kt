// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.Application
import android.content.Context
import androidx.core.content.edit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Settings Android restored on another phone, without the pairings: setup runs again, the look stays. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class RestoredPreferencesTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val core = context.noBackupFilesDir.resolve(Preferences.CORE_FOLDER)

    private fun usedPhone() {
        context.getSharedPreferences("appearance", Context.MODE_PRIVATE).edit {
            putBoolean("walkthrough_completed", true)
            putInt("walkthrough_step", 4)
            putString("theme", "graphite")
        }
        Preferences.setOwnName(context, "Old phone")
        Preferences.setAppQuit(context, true)
    }

    @Test
    fun `restored on another phone, setup runs again and the look stays`() {
        usedPhone()
        assertFalse(core.exists())
        Preferences.forgetOldPhone(context)
        assertEquals("", Preferences.ownName(context))
        assertFalse(Preferences.isAppQuit(context))
        val preferences = Preferences(context)
        assertFalse(preferences.walkthrough.value.completed)
        assertEquals(0, preferences.walkthrough.value.currentStepIndex)
        assertEquals("graphite", preferences.appearance.value.theme)
    }

    @Test
    fun `a phone with its own identity keeps everything`() {
        usedPhone()
        assertTrue(core.mkdirs())
        Preferences.forgetOldPhone(context)
        assertEquals("Old phone", Preferences.ownName(context))
        assertTrue(Preferences.isAppQuit(context))
        assertTrue(Preferences(context).walkthrough.value.completed)
    }
}
