// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import android.telephony.TelephonyDisplayInfo
import android.telephony.TelephonyManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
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
    fun `API 31+ registers DisplayInfoListener without READ_PHONE_STATE and never queries dataNetworkType`() {
        val context = RuntimeEnvironment.getApplication()
        val telephony = context.getSystemService(TelephonyManager::class.java)!!
        shadowOf(telephony).setDataNetworkType(TelephonyManager.NETWORK_TYPE_NR)

        val snapshots = mutableListOf<SignalSnapshot>()
        val monitor = SignalMonitor(context) { snapshots += it }
        try {
            monitor.start()
            assertTrue(
                "DisplayInfoListener must register on API 31+ without READ_PHONE_STATE",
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
    fun `stop clears sensor fields while keeping last emitted snapshot so restart emits clearing update`() {
        val context = RuntimeEnvironment.getApplication()
        val telephony = context.getSystemService(TelephonyManager::class.java)!!
        shadowOf(telephony).setDataNetworkType(TelephonyManager.NETWORK_TYPE_NR)

        val snapshots = mutableListOf<SignalSnapshot>()
        val monitor = SignalMonitor(context) { snapshots += it }
        try {
            monitor.start()
            monitor.updateWifiBars(4u)
            monitor.onDisplayInfoUpdate(
                networkType = TelephonyManager.NETWORK_TYPE_LTE,
                overrideType = TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NR_NSA,
            )
            assertEquals("5G", snapshots.last().cellType)
            assertEquals(4u.toUByte(), snapshots.last().wifiBars)

            monitor.stop()
            val countAfterStop = snapshots.size
            // Late callbacks after stop must be ignored.
            monitor.onDisplayInfoUpdate(
                networkType = TelephonyManager.NETWORK_TYPE_LTE,
                overrideType = TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NONE,
            )
            monitor.updateWifiBars(2u)
            assertEquals(countAfterStop, snapshots.size)

            // Restarting must emit a fresh clearing snapshot immediately (no stale 5G or old Wi-Fi bars).
            monitor.start()
            assertEquals(countAfterStop + 1, snapshots.size)
            assertNull(snapshots.last().cellType)
            assertNotEquals(4u.toUByte(), snapshots.last().wifiBars)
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
            val countAfterStop = snapshots.size
            monitor.start()
            assertEquals(countAfterStop + 1, snapshots.size)
            assertNull(snapshots.last().cellType)
        } finally {
            monitor.stop()
        }
    }
}
