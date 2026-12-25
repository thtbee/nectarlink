// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import app.nectarlink.android.notifications.PcBatteryAlerts.Action
import app.nectarlink.android.notifications.PcBatteryAlerts.FULL_AT
import app.nectarlink.android.notifications.PcBatteryAlerts.FULL_DROP
import app.nectarlink.android.notifications.PcBatteryAlerts.LOW_AT
import app.nectarlink.android.notifications.PcBatteryAlerts.RECOVERY
import app.nectarlink.android.notifications.PcBatteryAlerts.Watch
import app.nectarlink.android.notifications.PcBatteryAlerts.decide
import org.junit.Assert.assertEquals
import org.junit.Test

/** When a device's battery alerts fire (low and full) and when they clear. */
class PcBatteryAlertsTest {
    @Test
    fun aLowUnpluggedDeviceIsSaidOnceEvenRightAfterConnecting() {
        val watch = Watch()
        assertEquals(Action.AlertLow, decide(LOW_AT, powered = false, watch))
        // Draining further after it was said isn't news.
        assertEquals(Action.Nothing, decide(LOW_AT - 5, powered = false, watch))
    }

    @Test
    fun aboveTheLineOrPluggedInNothingIsSaid() {
        val watch = Watch()
        assertEquals(Action.Nothing, decide(LOW_AT + 1, powered = false, watch))
        assertEquals(Action.Nothing, decide(5, powered = true, watch))
    }

    @Test
    fun pluggingInOrChargingBackUpClearsLowForNextTime() {
        val pluggedWatch = Watch()
        assertEquals(Action.AlertLow, decide(LOW_AT, powered = false, pluggedWatch))
        assertEquals(Action.Clear, decide(LOW_AT, powered = true, pluggedWatch))
        assertEquals(Action.AlertLow, decide(LOW_AT, powered = false, pluggedWatch))

        val recoveryWatch = Watch()
        assertEquals(Action.AlertLow, decide(LOW_AT, powered = false, recoveryWatch))
        // A wobble just above the line, unplugged, doesn't re-arm it.
        assertEquals(Action.Nothing, decide(LOW_AT + RECOVERY - 1, powered = false, recoveryWatch))
        assertEquals(Action.Nothing, decide(LOW_AT, powered = false, recoveryWatch))
        assertEquals(Action.Clear, decide(LOW_AT + RECOVERY, powered = false, recoveryWatch))
        assertEquals(Action.AlertLow, decide(LOW_AT, powered = false, recoveryWatch))
    }

    @Test
    fun fullChargeAlertsOnceAfterConnectingAndClearsWhenUnplugged() {
        // Already full on first report: sets the scene without alerting.
        val firstFull = Watch()
        assertEquals(Action.Nothing, decide(FULL_AT, powered = true, firstFull))
        assertEquals(Action.Nothing, decide(FULL_AT, powered = true, firstFull))

        // Reaching full while connected alerts once, clears on unplug, and re-arms.
        val watch = Watch()
        assertEquals(Action.Nothing, decide(95, powered = true, watch))
        assertEquals(Action.AlertFull, decide(FULL_AT, powered = true, watch))
        assertEquals(Action.Nothing, decide(FULL_AT, powered = true, watch))
        assertEquals(Action.Clear, decide(FULL_AT, powered = false, watch))
        assertEquals(Action.AlertFull, decide(FULL_AT, powered = true, watch))
    }

    @Test
    fun aFullBatteryDriftingOnItsChargerIsSaidOnce() {
        val watch = Watch()
        assertEquals(Action.Nothing, decide(90, powered = true, watch))
        assertEquals(Action.AlertFull, decide(FULL_AT, powered = true, watch))
        // Trickle charging: 99, 100, 98, 100 for hours, said once, never cleared.
        for (level in listOf(99, FULL_AT, 98, FULL_AT, 96, FULL_AT)) {
            assertEquals("at $level", Action.Nothing, decide(level, powered = true, watch))
        }
        // Falling well below full on the charger (a heavy load) makes the next full news.
        assertEquals(Action.Clear, decide(FULL_AT - FULL_DROP, powered = true, watch))
        assertEquals(Action.AlertFull, decide(FULL_AT, powered = true, watch))
    }
}
