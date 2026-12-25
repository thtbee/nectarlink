// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenBackTest {
    @Test
    fun aCallOrAlarmLightsTheScreenOnceNotOnEveryUpdate() {
        // #1424: the screen turned off for a PC lights for a call or an alarm.
        val alerts = ScreenBack.Alerts(keep = 2)
        assertTrue(alerts.firstTime("0|com.android.dialer|1|null|10123", 1_000))
        assertFalse("the same ringing call, updated", alerts.firstTime("0|com.android.dialer|1|null|10123", 1_000))
        assertTrue("the alarm going off again", alerts.firstTime("0|com.google.android.deskclock|5|null|10200", 2_000))
        assertTrue(alerts.firstTime("0|com.google.android.deskclock|5|null|10200", 3_000))
        // Only the last few are kept.
        assertTrue(alerts.firstTime("0|com.android.dialer|1|null|10123", 1_000))
    }
}
