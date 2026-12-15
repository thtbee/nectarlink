// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.AssistListingDecider.LIST_WAIT_MS
import app.nectarlink.android.mirror.AssistListingDecider.Listing
import app.nectarlink.android.mirror.AssistListingDecider.RETURN_WINDOW_MS
import app.nectarlink.android.mirror.AssistListingDecider.SETUP_WINDOW_MS
import app.nectarlink.android.mirror.AssistListingDecider.Wait
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AssistListingDeciderTest {
    private fun decide(
        turnedOn: Boolean? = false,
        settingUp: Boolean = false,
        waiting: Boolean = false,
        neverRuns: Boolean = false,
        play: Boolean = false,
        alwaysListed: Boolean = false,
    ) = AssistListingDecider.decide(turnedOn, settingUp, waiting, neverRuns, play, alwaysListed)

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

    @Test
    fun staysListedWhileWaitingToPutItBackOn() {
        // Assist on demand or Pause listed it to put it back on: the enabled
        // services don't have it yet, and hiding it now would undo that.
        assertEquals(Listing.SHOW, decide(turnedOn = false, waiting = true))
    }

    @Test
    fun writesOnlyOnceAndroidListsTheEnabledComponent() {
        assertTrue(AssistListingDecider.readyToWrite(componentEnabled = true, androidLists = true))
        // Just enabled again: Android's accessibility manager hasn't caught up
        // and would drop it from the enabled services.
        assertFalse(AssistListingDecider.readyToWrite(componentEnabled = true, androidLists = false))
        // Just hidden: the manager may still list it from before.
        assertFalse(AssistListingDecider.readyToWrite(componentEnabled = false, androidLists = true))
        assertFalse(AssistListingDecider.readyToWrite(componentEnabled = true, androidLists = null))
    }

    @Test
    fun waitsForAndroidThenGivesUp() {
        val start = 5_000L
        val deadline = start + LIST_WAIT_MS
        assertEquals(Wait.KEEP_WAITING, AssistListingDecider.waitStep(ready = false, nowMs = start, deadlineMs = deadline))
        assertEquals(Wait.WRITE, AssistListingDecider.waitStep(ready = true, nowMs = start + 300, deadlineMs = deadline))
        assertEquals(Wait.GIVE_UP, AssistListingDecider.waitStep(ready = false, nowMs = deadline, deadlineMs = deadline))
        // Listed on the last look still counts.
        assertEquals(Wait.WRITE, AssistListingDecider.waitStep(ready = true, nowMs = deadline + 50, deadlineMs = deadline))
    }

    @Test
    fun thePlayBuildNeverHidesIt() {
        // Every combination, including Assist off with nothing pending: the
        // Play build always lists it, so a reviewer finds it in Android's
        // settings and an install over a build that hid it shows it again.
        for (turnedOn in listOf(true, false, null)) {
            for (settingUp in listOf(true, false)) {
                for (waiting in listOf(true, false)) {
                    for (neverRuns in listOf(true, false)) {
                        assertEquals(Listing.SHOW, decide(turnedOn, settingUp, waiting, neverRuns, play = true))
                    }
                }
            }
        }
    }

    @Test
    fun hiddenAgainAfterGivingUpUnlessOn() {
        assertEquals(Listing.HIDE, decide(turnedOn = false, waiting = false))
        assertEquals(Listing.SHOW, decide(turnedOn = true, waiting = false))
    }

    @Test
    fun openingSettingsWaitsBrieflyForAndroidToListAssist() {
        val start = 5_000L
        val deadline = start + AssistListingDecider.SETUP_WAIT_MS
        assertTrue(AssistListingDecider.SETUP_POLL_MS in 1L..AssistListingDecider.SETUP_WAIT_MS)
        assertEquals(Wait.KEEP_WAITING, AssistListingDecider.waitStep(ready = false, nowMs = start, deadlineMs = deadline))
        assertEquals(Wait.WRITE, AssistListingDecider.waitStep(ready = true, nowMs = start + 150, deadlineMs = deadline))
        assertEquals(Wait.GIVE_UP, AssistListingDecider.waitStep(ready = false, nowMs = deadline, deadlineMs = deadline))
    }

    @Test
    fun alwaysListedWhenTheUserTurnsHidingOff() {
        // #892: the switch keeps it in Android's list whatever else holds.
        for (turnedOn in listOf(true, false, null)) {
            for (settingUp in listOf(true, false)) {
                for (waiting in listOf(true, false)) {
                    assertEquals(Listing.SHOW, decide(turnedOn, settingUp, waiting, alwaysListed = true))
                }
            }
        }
        // Off, as by default: hidden again while Assist is off.
        assertEquals(Listing.HIDE, decide(turnedOn = false, alwaysListed = false))
    }

    @Test
    fun comingBackWithAssistOffKeepsItListedAShortWhile() {
        // #892: Samsung's restricted settings send the user through App info,
        // and they may pass through NectarLink before going back to the list.
        val start = 1_000_000L
        val back = start + 30_000L
        assertTrue(AssistListingDecider.settingUp(start, back, backAtMs = back))
        assertTrue(AssistListingDecider.settingUp(start, back + RETURN_WINDOW_MS - 1, backAtMs = back))
        assertFalse(AssistListingDecider.settingUp(start, back + RETURN_WINDOW_MS, backAtMs = back))
        assertEquals(back + RETURN_WINDOW_MS, AssistListingDecider.tripEnd(start, back))
    }

    @Test
    fun leavingAgainAfterComingBackStartsTheShortWhileOver() {
        val start = 1_000_000L
        val back = start + 30_000L
        val leftAgain = back + RETURN_WINDOW_MS - 1_000L
        val inSettings = leftAgain + RETURN_WINDOW_MS - 1
        assertFalse(AssistListingDecider.settingUp(start, inSettings, backAtMs = back))
        assertTrue(AssistListingDecider.settingUp(start, inSettings, backAtMs = leftAgain))
    }

    @Test
    fun comingBackNeverOutlastsTheTrip() {
        val start = 1_000_000L
        val lateBack = start + SETUP_WINDOW_MS - 10_000L
        assertEquals(start + SETUP_WINDOW_MS, AssistListingDecider.tripEnd(start, lateBack))
        assertFalse(AssistListingDecider.settingUp(start, start + SETUP_WINDOW_MS, backAtMs = lateBack))
        // A return from before this trip (an earlier one) doesn't shorten it.
        assertEquals(start + SETUP_WINDOW_MS, AssistListingDecider.tripEnd(start, start - 1))
        assertEquals(start + SETUP_WINDOW_MS, AssistListingDecider.tripEnd(start, 0L))
    }
}
