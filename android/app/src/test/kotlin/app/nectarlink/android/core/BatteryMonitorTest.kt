// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import android.content.Intent
import android.os.BatteryManager
import android.os.Looper
import android.os.PowerManager
import app.nectarlink.core.Battery
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Battery saver going on or off reaches PCs with the last level, once each time (#1599). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class BatteryMonitorTest {
    private val app = RuntimeEnvironment.getApplication()
    private val told = mutableListOf<Battery>()

    private fun send(intent: Intent) {
        app.sendBroadcast(intent.setPackage(app.packageName))
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun saver(on: Boolean) {
        shadowOf(app.getSystemService(PowerManager::class.java)).setIsPowerSaveMode(on)
        send(Intent(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED))
    }

    @Test
    fun `battery saver is told with the last level`() {
        val monitor = BatteryMonitor(app) { told += it }
        monitor.start()
        send(
            Intent(Intent.ACTION_BATTERY_CHANGED)
                .putExtra(BatteryManager.EXTRA_LEVEL, 41)
                .putExtra(BatteryManager.EXTRA_SCALE, 100)
                .putExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_DISCHARGING),
        )
        told.clear()

        saver(true)
        saver(true)
        saver(false)
        monitor.stop()

        assertEquals(listOf(41 to true, 41 to false), told.map { it.level.toInt() to it.saver })
    }
}
