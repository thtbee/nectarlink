// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.sms

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** A text isn't sent on a SIM that was taken out or switched off since the PC listed it. */
class PhoneSmsSimTest {
    @Test
    fun aSimThatIsntInThePhoneIsGone() {
        assertTrue(PhoneSms.isGone("2", listOf(1)))
        assertFalse(PhoneSms.isGone("2", listOf(1, 2)))
    }

    @Test
    fun withoutAListOrARealSimNothingIsRefused() {
        assertFalse("just restarted", PhoneSms.isGone("2", emptyList()))
        assertFalse(PhoneSms.isGone("", listOf(1)))
        assertFalse(PhoneSms.isGone("-1", listOf(1)))
    }
}
