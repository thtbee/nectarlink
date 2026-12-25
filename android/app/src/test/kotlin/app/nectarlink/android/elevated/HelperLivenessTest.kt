// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HelperLivenessTest {
    @Test
    fun anAnswerMeansItsAlive() {
        assertEquals(HelperLiveness.Next.ALIVE, HelperLiveness.afterPing(answered = true, missedBefore = 0))
        // An answer after misses still counts: it was only busy.
        assertEquals(HelperLiveness.Next.ALIVE, HelperLiveness.afterPing(answered = true, missedBefore = 2))
    }

    @Test
    fun aMissedAnswerIsAskedAgain() {
        assertEquals(HelperLiveness.Next.ASK_AGAIN, HelperLiveness.afterPing(answered = false, missedBefore = 0))
        assertEquals(
            HelperLiveness.Next.ASK_AGAIN,
            HelperLiveness.afterPing(answered = false, missedBefore = HelperLiveness.MISSES - 2),
        )
    }

    @Test
    fun onlyMissesInARowMakeItGone() {
        // #528: Elevated said it ran while the helper no longer answered.
        assertEquals(
            HelperLiveness.Next.GONE,
            HelperLiveness.afterPing(answered = false, missedBefore = HelperLiveness.MISSES - 1),
        )
        assertTrue(HelperLiveness.MISSES > 1)
    }

    @Test
    fun aHelperNeverHeardFromIsAsked() {
        assertTrue(HelperLiveness.due(now = 50_000L, heard = null, awaiting = false))
    }

    @Test
    fun aRecentAnswerNeedsNoAsking() {
        assertFalse(HelperLiveness.due(now = 50_000L, heard = 50_000L, awaiting = false))
        assertFalse(HelperLiveness.due(now = 50_000L, heard = 50_000L - HelperLiveness.RECENT_MS + 1, awaiting = false))
        assertTrue(HelperLiveness.due(now = 50_000L, heard = 50_000L - HelperLiveness.RECENT_MS, awaiting = false))
    }

    @Test
    fun itIsntAskedWhileAChangeWaitsForItsAnswer() {
        // Deleting a long conversation takes a while; its own answer says the helper's there.
        assertFalse(HelperLiveness.due(now = 50_000L, heard = null, awaiting = true))
        assertFalse(HelperLiveness.due(now = 50_000L, heard = 0L, awaiting = true))
    }

    @Test
    fun aGoneHelperIsNoticedWithinSeconds() {
        val worst = HelperLiveness.ANSWER_MS * HelperLiveness.MISSES
        assertTrue(worst <= 10_000L)
    }
}
