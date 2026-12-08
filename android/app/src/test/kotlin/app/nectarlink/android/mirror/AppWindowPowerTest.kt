// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AppWindowPowerTest {
    @Test
    fun screenOffCanKeepOlderPhonesAwakeForTheirAppWindows() {
        assertTrue(appWindowNeedsScreenWakeLock(33, stayAwake = false, screenOff = true))
        assertTrue(appWindowNeedsScreenWakeLock(33, stayAwake = true, screenOff = false))
        assertFalse(appWindowNeedsScreenWakeLock(33, stayAwake = false, screenOff = false))
    }

    @Test
    fun appWindowsAloneDoNotWakeAndroid14OrLater() {
        assertFalse(appWindowNeedsScreenWakeLock(34, stayAwake = false, screenOff = true))
        assertFalse(appWindowNeedsScreenWakeLock(35, stayAwake = true, screenOff = true))
    }
}
