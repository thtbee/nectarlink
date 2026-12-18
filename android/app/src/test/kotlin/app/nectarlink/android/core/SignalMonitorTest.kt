// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import android.Manifest
import android.app.Application
import android.telephony.TelephonyDisplayInfo
import android.telephony.TelephonyManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SignalMonitorTest {

    @Test
    fun `start and updates never query dataNetworkType synchronously without READ_PHONE_STATE`() {
        val context = RuntimeEnvironment.getApplication()
        val telephony = context.getSystemService(TelephonyManager::class.java)!!
        shadowOf(telephony).setDataNetworkType(TelephonyManager.NETWORK_TYPE_NR)

        val snapshots = mutableListOf<SignalSnapshot>()
        val monitor = SignalMonitor(context) { snapshots += it }
        try {
            monitor.start()
            assertFalse(
                "DisplayInfoListener must not be registered without READ_PHONE_STATE",
                monitor.isDisplayInfoRegisteredForTest(),
            )
            monitor.updateWifiBars(1u)
            assertTrue(snapshots.isNotEmpty())
            assertEquals(1u.toUByte(), snapshots.last().wifiBars)
            assertNull(
                "Cell type must not fall back to synchronous telephony.dataNetworkType",
                snapshots.last().cellType,
            )
        } finally {
            monitor.stop()
        }
    }

    @Test
    fun `stop clears cached display info and override network type before restart`() {
        val context = RuntimeEnvironment.getApplication()
        shadowOf(context).grantPermissions(Manifest.permission.READ_PHONE_STATE)
        val telephony = context.getSystemService(TelephonyManager::class.java)!!
        shadowOf(telephony).setDataNetworkType(TelephonyManager.NETWORK_TYPE_NR)

        val snapshots = mutableListOf<SignalSnapshot>()
        val monitor = SignalMonitor(context) { snapshots += it }
        try {
            monitor.start()
            assertTrue(monitor.isDisplayInfoRegisteredForTest())

            monitor.onDisplayInfoUpdate(
                networkType = TelephonyManager.NETWORK_TYPE_LTE,
                overrideType = TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NR_NSA,
            )
            assertEquals("5G", snapshots.last().cellType)

            monitor.stop()
            val countAfterStop = snapshots.size
            // Late callbacks after stop must be ignored.
            monitor.onDisplayInfoUpdate(
                networkType = TelephonyManager.NETWORK_TYPE_LTE,
                overrideType = TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NONE,
            )
            monitor.updateWifiBars(4u)
            assertEquals(countAfterStop, snapshots.size)

            // Restarting must not retain the stale 5G override from the previous session.
            monitor.start()
            monitor.updateWifiBars(2u)
            assertEquals(2u.toUByte(), snapshots.last().wifiBars)
            assertNull(snapshots.last().cellType)
        } finally {
            monitor.stop()
        }
    }

    @Test
    @Config(application = Application::class, sdk = [28])
    fun `legacy API uses data connection callback without synchronous dataNetworkType lookup`() {
        val context = RuntimeEnvironment.getApplication()
        val telephony = context.getSystemService(TelephonyManager::class.java)!!
        shadowOf(telephony).setDataNetworkType(TelephonyManager.NETWORK_TYPE_LTE)

        val snapshots = mutableListOf<SignalSnapshot>()
        val monitor = SignalMonitor(context) { snapshots += it }
        try {
            monitor.start()
            monitor.updateWifiBars(1u)
            assertTrue(snapshots.isNotEmpty())
            assertNull(snapshots.last().cellType)

            monitor.onDataConnectionNetworkType(TelephonyManager.NETWORK_TYPE_LTE)
            assertEquals("LTE", snapshots.last().cellType)

            monitor.stop()
            monitor.start()
            monitor.updateWifiBars(2u)
            assertNull(snapshots.last().cellType)
        } finally {
            monitor.stop()
        }
    }
}
