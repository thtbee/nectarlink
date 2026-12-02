// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.notifications

import app.nectarlink.android.notifications.PcBatteryAlerts.Action
import app.nectarlink.android.notifications.PcBatteryAlerts.LOW_AT
import app.nectarlink.android.notifications.PcBatteryAlerts.RECOVERY
import app.nectarlink.android.notifications.PcBatteryAlerts.decide
import org.junit.Assert.assertEquals
import org.junit.Test

/** When the phone says a laptop's battery is low, and when it may say it again. */
class PcBatteryAlertsTest {
    @Test
    fun aLowUnpluggedLaptopIsSaidOnce() {
        assertEquals(Action.Alert, decide(LOW_AT, powered = false, alreadyTold = false))
        assertEquals(Action.Alert, decide(3, powered = false, alreadyTold = false))
        // Draining further after it was said isn't news.
        assertEquals(Action.Nothing, decide(LOW_AT - 5, powered = false, alreadyTold = true))
    }

    @Test
    fun aboveTheLineOrPluggedInNothingIsSaid() {
        assertEquals(Action.Nothing, decide(LOW_AT + 1, powered = false, alreadyTold = false))
        assertEquals(Action.Nothing, decide(5, powered = true, alreadyTold = false))
    }

    @Test
    fun pluggingInOrChargingBackUpClearsItForNextTime() {
        assertEquals(Action.Clear, decide(LOW_AT, powered = true, alreadyTold = true))
        assertEquals(Action.Clear, decide(LOW_AT + RECOVERY, powered = false, alreadyTold = true))
        // A wobble just above the line, unplugged, doesn't re-arm it.
        assertEquals(Action.Nothing, decide(LOW_AT + RECOVERY - 1, powered = false, alreadyTold = true))
    }
}
