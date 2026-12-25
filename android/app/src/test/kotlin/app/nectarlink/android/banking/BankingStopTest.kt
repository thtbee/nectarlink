// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.provider.Settings
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.service.ConnectionService
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class BankingStopTest {
    @Test
    fun explicitStopRestoresOnlySavedSettingsWithoutOtherServices() {
        assumeTrue(BuildConfig.BANKING_PAUSE)
        val context = RuntimeEnvironment.getApplication()
        val resolver = context.contentResolver
        Settings.Global.putInt(resolver, Settings.Global.DEVELOPMENT_SETTINGS_ENABLED, 0)
        Settings.Global.putInt(resolver, Settings.Global.ADB_ENABLED, 0)
        Settings.Global.putInt(resolver, "adb_wifi_enabled", 0)
        context.getSharedPreferences("banking_pause", Context.MODE_PRIVATE).edit()
            .putBoolean("paused", true)
            .putBoolean("was_developer", true)
            .putBoolean("was_usb_debugging", true)
            .commit()

        ConnectionService.stop(context)
        assertFalse(BankingPause.isPaused(context))
        assertEquals(1, Settings.Global.getInt(resolver, Settings.Global.DEVELOPMENT_SETTINGS_ENABLED))
        assertEquals(1, Settings.Global.getInt(resolver, Settings.Global.ADB_ENABLED))
        assertEquals(0, Settings.Global.getInt(resolver, "adb_wifi_enabled"))
    }

    @Test
    fun missingServiceCannotWatchAShortcut() {
        val context = object : ContextWrapper(RuntimeEnvironment.getApplication()) {
            override fun startService(service: Intent): ComponentName? = null
        }
        assertFalse(ConnectionService.start(context, fromForeground = true))
    }
}
