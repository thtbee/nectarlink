// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import app.nectarlink.core.Battery
import org.junit.After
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

/** Settings › Battery and background › Other devices' battery alerts (#1693). */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcBatteryAlertsSwitchTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)

    @Before
    fun allowNotifications() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        PcBatteryAlerts.setEnabled(app, true)
    }

    @After
    fun forgetDevices() = listOf("laptop", "tablet").forEach { PcBatteryAlerts.forget(app, it) }

    private fun reports(id: String, level: Int, charging: Boolean) =
        PcBatteryAlerts.onBattery(app, id, id, Battery(level.toUByte(), charging, null, null))

    private fun shown() = manager.activeNotifications.size

    @Test
    fun offTakesAwayWhatShowsAndShowsNothingMore() {
        reports("laptop", 10, charging = false)
        assertEquals(1, shown())
        PcBatteryAlerts.setEnabled(app, false)
        assertEquals(0, shown())
        reports("tablet", 5, charging = false)
        reports("laptop", 90, charging = true)
        reports("laptop", 100, charging = true)
        assertEquals(0, shown())
        assertFalse("kept for the next start", app.getSharedPreferences("device_battery_alerts", 0).getBoolean("on", true))
    }

    @Test
    fun onAgainItTellsOnlyWhatIsNew() {
        PcBatteryAlerts.setEnabled(app, false)
        reports("laptop", 12, charging = false)
        PcBatteryAlerts.setEnabled(app, true)
        // Low since before: old by now.
        reports("laptop", 11, charging = false)
        assertEquals(0, shown())
        reports("laptop", 60, charging = true)
        reports("laptop", 15, charging = false)
        assertEquals(1, shown())
    }

    @Test
    fun offLeavesOtherNotificationsAlone() {
        val channel = android.app.NotificationChannel("other", "Other", NotificationManager.IMPORTANCE_DEFAULT)
        manager.createNotificationChannel(channel)
        manager.notify(7, android.app.Notification.Builder(app, "other").setSmallIcon(android.R.drawable.ic_dialog_info).build())
        reports("laptop", 10, charging = false)
        assertEquals(2, shown())
        PcBatteryAlerts.setEnabled(app, false)
        assertEquals(7, manager.activeNotifications.single().id)
    }

    @Test
    fun theirChannelTurnedOffInAndroidIsSeen() {
        assertTrue(PcBatteryAlerts.allowedByAndroid(app))
        manager.createNotificationChannel(
            android.app.NotificationChannel(PcBatteryAlerts.CHANNEL, "Device battery", NotificationManager.IMPORTANCE_NONE),
        )
        assertFalse(PcBatteryAlerts.allowedByAndroid(app))
    }
}
