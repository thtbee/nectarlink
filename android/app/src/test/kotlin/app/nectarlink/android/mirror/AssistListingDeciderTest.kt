// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.AssistListingDecider.Listing
import app.nectarlink.android.mirror.AssistListingDecider.SETUP_WINDOW_MS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AssistListingDeciderTest {
    private fun decide(turnedOn: Boolean? = false, settingUp: Boolean = false, neverRuns: Boolean = false) =
        AssistListingDecider.decide(turnedOn, settingUp, neverRuns)

    @Test
    fun hiddenWhileAssistIsOff() {
        // Assist off by hand, never turned on, or taken out of the enabled
        // services by Assist on demand between PC sessions or by Pause while a
        // banking app is open: all the same to other apps, so all hidden.
        assertEquals(Listing.HIDE, decide(turnedOn = false))
    }

    @Test
    fun listedWhileAssistIsOn() {
        // On by hand, back on for a PC session, or kept on through an update.
        assertEquals(Listing.SHOW, decide(turnedOn = true))
        assertEquals(Listing.SHOW, decide(turnedOn = true, settingUp = true))
    }

    @Test
    fun listedWhileTheUserTurnsItOnInAndroidSettings() {
        assertEquals(Listing.SHOW, decide(turnedOn = false, settingUp = true))
    }

    @Test
    fun leftAsItIsWhenTheEnabledServicesCantBeRead() {
        assertEquals(Listing.LEAVE, decide(turnedOn = null))
        assertEquals(Listing.LEAVE, decide(turnedOn = null, settingUp = true))
    }

    @Test
    fun alwaysListedWhereTheSystemNeverRunsIt() {
        // HarmonyOS 5 and later: the listing is how NectarLink tells it won't run.
        assertEquals(Listing.SHOW, decide(turnedOn = false, neverRuns = true))
        assertEquals(Listing.SHOW, decide(turnedOn = null, neverRuns = true))
    }

    @Test
    fun aTripToTheSettingsEnds() {
        val start = 1_000_000L
        assertFalse(AssistListingDecider.settingUp(0L, start))
        assertTrue(AssistListingDecider.settingUp(start, start))
        assertTrue(AssistListingDecider.settingUp(start, start + SETUP_WINDOW_MS - 1))
        assertFalse(AssistListingDecider.settingUp(start, start + SETUP_WINDOW_MS))
        // A clock set back doesn't keep it listed.
        assertFalse(AssistListingDecider.settingUp(start, start - 1))
    }

    @Test
    fun backingOutOfTheSettingsHidesItAgain() {
        val start = 1_000_000L
        val during = AssistListingDecider.settingUp(start, start + 60_000L)
        assertEquals(Listing.SHOW, decide(turnedOn = false, settingUp = during))
        val after = AssistListingDecider.settingUp(start, start + SETUP_WINDOW_MS + 1)
        assertEquals(Listing.HIDE, decide(turnedOn = false, settingUp = after))
    }
}
