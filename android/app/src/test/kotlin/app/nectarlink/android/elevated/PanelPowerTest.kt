// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PanelPowerTest {
    @Test
    fun displayControlComesFromTheWholeSystemServerClasspath() {
        val classpath = "/system/framework/com.android.location.provider.jar:/system/framework/services.jar"
        assertEquals(classpath, PanelPower.displayControlClasspath(classpath))
    }

    @Test
    fun displayControlFallsBackToServicesJar() {
        assertEquals(PanelPower.SERVICES_JAR, PanelPower.displayControlClasspath(null))
        assertEquals(PanelPower.SERVICES_JAR, PanelPower.displayControlClasspath(""))
        assertEquals(PanelPower.SERVICES_JAR, PanelPower.displayControlClasspath("  "))
    }

    @Test
    fun thePanelIsKeptOffFromAndroid16() {
        // #247: Android 16 turns a panel back on when the brightness updates.
        assertFalse(PanelPower.keepsOff(34))
        assertFalse(PanelPower.keepsOff(35))
        assertTrue(PanelPower.keepsOff(36))
        assertTrue(PanelPower.keepsOff(37))
    }

    @Test
    fun anAwakePhoneHasItsPanelTurnedOffAgainOnceASecond() {
        // #1264: adaptive brightness put the panel back on, dimmer.
        assertEquals(PanelPower.Step.WAIT, PanelPower.check(interactive = true, wasAwake = true, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.WAIT, PanelPower.check(interactive = true, wasAwake = false, now = 1_999, lastOff = 1_000))
        assertEquals(PanelPower.Step.TURN_OFF, PanelPower.check(interactive = true, wasAwake = true, now = 2_000, lastOff = 1_000))
        assertEquals(PanelPower.Step.TURN_OFF, PanelPower.check(interactive = true, wasAwake = false, now = 5_000, lastOff = 1_000))
    }

    @Test
    fun aPhonePutToSleepGetsItsScreenBack() {
        // Its power button was pressed: when it wakes, its screen lights up as usual.
        assertEquals(PanelPower.Step.LET_GO, PanelPower.check(interactive = false, wasAwake = true, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.LET_GO, PanelPower.check(interactive = false, wasAwake = true, now = 9_000, lastOff = 1_000))
    }

    @Test
    fun aPhoneStillWakingIsWaitedFor() {
        // Woken dark for app windows: not awake yet isn't a press of its power button.
        assertEquals(PanelPower.Step.WAIT, PanelPower.check(interactive = false, wasAwake = false, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.WAIT, PanelPower.check(interactive = false, wasAwake = false, now = 9_000, lastOff = 1_000))
    }

    @Test
    fun aPhoneThatCantSayIsLeftAlone() {
        assertEquals(PanelPower.Step.LET_GO, PanelPower.check(interactive = null, wasAwake = true, now = 2_000, lastOff = 1_000))
        assertEquals(PanelPower.Step.LET_GO, PanelPower.check(interactive = null, wasAwake = false, now = 2_000, lastOff = 1_000))
    }
}
