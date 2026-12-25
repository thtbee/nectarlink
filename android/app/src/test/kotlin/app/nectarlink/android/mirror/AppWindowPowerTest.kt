// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AppWindowPowerTest {
    @Test
    fun olderPhonesStayAwakeForTheirAppWindows() {
        assertTrue(appWindowNeedsScreenWakeLock(33, stayAwake = false, screenOff = true))
        assertTrue(appWindowNeedsScreenWakeLock(33, stayAwake = true, screenOff = false))
        assertFalse(appWindowNeedsScreenWakeLock(33, stayAwake = false, screenOff = false))
    }

    @Test
    fun stayAwakeAloneDoesNothingForAppWindowsFromAndroid14() {
        assertFalse(appWindowNeedsScreenWakeLock(34, stayAwake = true, screenOff = false))
        assertFalse(appWindowNeedsScreenWakeLock(37, stayAwake = true, screenOff = false))
        assertFalse(appWindowNeedsScreenWakeLock(34, stayAwake = false, screenOff = false))
    }

    @Test
    fun screenOffKeepsThePhoneAwakeOnEveryRelease() {
        // A panel turned off on a phone that then sleeps can stay dark when it wakes.
        assertTrue(appWindowNeedsScreenWakeLock(34, stayAwake = false, screenOff = true))
        assertTrue(appWindowNeedsScreenWakeLock(37, stayAwake = true, screenOff = true))
    }
}
