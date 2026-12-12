// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.calls

import android.telephony.TelephonyManager
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneIdleTest {
    @Test
    fun either_service_can_confirm_idle_but_unknown_is_not_idle() {
        assertTrue(phoneIdle(TelephonyManager.CALL_STATE_IDLE, false))
        assertTrue(phoneIdle(TelephonyManager.CALL_STATE_IDLE, null))
        assertTrue(phoneIdle(null, false))
        assertFalse(phoneIdle(null, null))
    }

    @Test
    fun a_live_reading_always_wins() {
        assertFalse(phoneIdle(TelephonyManager.CALL_STATE_IDLE, true))
        assertFalse(phoneIdle(TelephonyManager.CALL_STATE_OFFHOOK, false))
        assertFalse(phoneIdle(TelephonyManager.CALL_STATE_RINGING, false))
        assertFalse(phoneIdle(null, true))
    }
}
