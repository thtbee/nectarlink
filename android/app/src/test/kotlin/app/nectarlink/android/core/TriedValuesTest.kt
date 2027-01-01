// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TriedValuesTest {
    @Test
    fun oneThatFailsGoesBackToWhatWasShown() {
        val tried = TriedValues<String>()
        tried.begin("pc", "speakers")
        assertEquals("speakers", tried.failed("pc"))
        // Over: the next one starts from what's shown then.
        tried.begin("pc", "headset")
        assertEquals("headset", tried.failed("pc"))
    }

    @Test
    fun twoQuickOnesThatFailGoBackToBeforeTheFirst() {
        val tried = TriedValues<String>()
        tried.begin("pc", "speakers")
        tried.begin("pc", "headset")
        assertNull("the second is still on its way", tried.failed("pc"))
        assertEquals("speakers", tried.failed("pc"))
    }

    @Test
    fun oneThatFailsAfterAnotherWasTakenGoesBackToThatOne() {
        val tried = TriedValues<Boolean>()
        tried.begin("pc speakers", false)
        tried.begin("pc speakers", true)
        tried.begin("pc headset", true)
        tried.took("pc speakers", true)
        assertEquals(true, tried.failed("pc speakers"))
        assertEquals("each on its own", true, tried.failed("pc headset"))
    }

    @Test
    fun nothingToGoBackToWhenNothingWasShown() {
        val tried = TriedValues<String>()
        tried.begin("pc", null)
        assertNull(tried.failed("pc"))
        assertNull(tried.failed("pc"))
    }
}
