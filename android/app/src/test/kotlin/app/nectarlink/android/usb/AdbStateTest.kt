// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.usb

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AdbStateTest {
    @Test
    fun usbOnlyExplainsTheNextStepOnlyForAKnownCable() {
        assertEquals(AdbState.Wait.CABLE, AdbState.waitingFor(null, true))
        assertEquals(AdbState.Wait.CABLE, AdbState.waitingFor(false, false))
        assertEquals(AdbState.Wait.DEBUGGING, AdbState.waitingFor(true, false))
        assertEquals(AdbState.Wait.PC, AdbState.waitingFor(true, true))
        assertEquals(AdbState.Wait.PC, AdbState.waitingFor(true, null))
    }

    @Test
    fun usbDebuggingCountsWithACableIn() {
        assertTrue(AdbState.decide(usbDebugging = true, wirelessDebugging = false, cableIn = true))
        assertFalse(AdbState.decide(usbDebugging = true, wirelessDebugging = false, cableIn = false))
    }

    @Test
    fun anUnknownCableNeverStopsARealPc() {
        assertTrue(AdbState.decide(usbDebugging = true, wirelessDebugging = false, cableIn = null))
    }

    @Test
    fun wirelessDebuggingNeedsNoCable() {
        assertTrue(AdbState.decide(usbDebugging = false, wirelessDebugging = true, cableIn = false))
    }

    @Test
    fun aCableToAPcNeedsUsbDebuggingAndACable() {
        // Wireless debugging doesn't make a cable (#1272).
        assertTrue(AdbState.usbCable(usbDebugging = true, cableIn = true))
        assertTrue(AdbState.usbCable(usbDebugging = true, cableIn = null))
        assertFalse(AdbState.usbCable(usbDebugging = true, cableIn = false))
        assertFalse(AdbState.usbCable(usbDebugging = false, cableIn = true))
    }

    @Test
    fun noDebuggingMeansNoPc() {
        assertFalse(AdbState.decide(usbDebugging = false, wirelessDebugging = false, cableIn = true))
        assertFalse(AdbState.decide(usbDebugging = false, wirelessDebugging = false, cableIn = null))
    }
}
