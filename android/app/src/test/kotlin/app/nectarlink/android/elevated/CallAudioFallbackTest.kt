// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.CallAudio.Downlink
import app.nectarlink.android.elevated.CallAudio.Read
import app.nectarlink.android.elevated.CallAudio.Uplink
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** #1183: a source that fails during a real call is replaced, never taken for the call ending. */
class CallAudioFallbackTest {
    @Test
    fun playbackAndReleaseShareTheSameLock() {
        val released = mutableListOf<Int>()
        val speaking = CallAudio.Speaking<Int> { released.add(it) }
        assertTrue(speaking.swap(1, Uplink.REDIRECTED))
        assertEquals(1, speaking.withCurrent { track, _ ->
            assertTrue(Thread.holdsLock(speaking))
            track
        })
        speaking.close()
        assertNull(speaking.withCurrent { track, _ -> track })
        assertFalse(speaking.swap(2, Uplink.ASSISTANT))
        assertEquals(listOf(1, 2), released)
    }

    @Test
    fun startingMovesStraightToTheNextWay() {
        val ways = CallAudio.Fallback(Downlink.entries)
        assertEquals(Downlink.DOWNLINK, ways.next(Downlink.REDIRECTED, retry = false))
        assertEquals(Downlink.CALL, ways.next(Downlink.DOWNLINK, retry = false))
        assertNull(ways.next(Downlink.CALL, retry = false))
    }

    @Test
    fun midCallTriesTheSameWayOnceThenTheNext() {
        val ways = CallAudio.Fallback(Downlink.entries)
        assertEquals(Downlink.REDIRECTED, ways.next(Downlink.REDIRECTED, retry = true))
        assertEquals(Downlink.DOWNLINK, ways.next(Downlink.REDIRECTED, retry = true))
    }

    @Test
    fun aRetryThatWontOpenMovesOn() {
        // Mid-call the same way comes back once; when it won't open again, the next one.
        val ways = CallAudio.Fallback(Uplink.entries)
        assertEquals(Uplink.REDIRECTED, ways.next(Uplink.REDIRECTED, retry = true))
        assertEquals(Uplink.ASSISTANT, ways.next(Uplink.REDIRECTED, retry = false))
        assertEquals(Uplink.ASSISTANT, ways.next(Uplink.ASSISTANT, retry = true))
        assertNull(ways.next(Uplink.ASSISTANT, retry = true))
    }

    @Test
    fun neverGoesBackToAWayThatFailed() {
        val ways = CallAudio.Fallback(Downlink.entries)
        // Started on the plain source after the redirected one refused.
        assertEquals(Downlink.DOWNLINK, ways.next(Downlink.REDIRECTED, retry = false))
        // Later the plain one dies twice: on to VOICE_CALL, not back to the redirected one.
        assertEquals(Downlink.DOWNLINK, ways.next(Downlink.DOWNLINK, retry = true))
        assertEquals(Downlink.CALL, ways.next(Downlink.DOWNLINK, retry = true))
        assertEquals(Downlink.CALL, ways.next(Downlink.CALL, retry = true))
        assertNull(ways.next(Downlink.CALL, retry = true))
    }

    @Test
    fun keepsWhyEachWayFailed() {
        val ways = CallAudio.Fallback(Uplink.entries)
        ways.failed(Uplink.REDIRECTED, "not initialized")
        ways.failed(Uplink.ASSISTANT, "didn't start playing")
        assertEquals("REDIRECTED: not initialized; ASSISTANT: didn't start playing", ways.reasons())
    }

    @Test
    fun aReadErrorSwitchesSourcesInsteadOfEndingTheCall() {
        assertEquals(Read.SEND, CallAudio.afterRead(640, 0))
        assertEquals(Read.SWITCH, CallAudio.afterRead(-3, 0)) // ERROR_INVALID_OPERATION
        assertEquals(Read.SWITCH, CallAudio.afterRead(-6, 0)) // ERROR_DEAD_OBJECT
    }

    @Test
    fun nothingForAWhileCountsAsStopped() {
        assertEquals(Read.WAIT, CallAudio.afterRead(0, 0))
        assertEquals(Read.WAIT, CallAudio.afterRead(0, CallAudio.MAX_IDLE_READS - 2))
        assertEquals(Read.SWITCH, CallAudio.afterRead(0, CallAudio.MAX_IDLE_READS - 1))
        // Sound after a pause starts over.
        assertEquals(Read.SEND, CallAudio.afterRead(2, CallAudio.MAX_IDLE_READS - 1))
    }

    @Test
    fun onlyAFallbackSourceIsJudgedUnfedBySilence() {
        val long = CallAudio.MAX_SILENT_CHUNKS
        assertTrue(CallAudio.unfed(Downlink.DOWNLINK, long, heard = false))
        assertTrue(CallAudio.unfed(Downlink.CALL, long, heard = false))
        assertFalse(CallAudio.unfed(Downlink.DOWNLINK, long - 1, heard = false))
        assertFalse(CallAudio.unfed(Downlink.DOWNLINK, long, heard = true))
        // Android's own way for this is never second-guessed.
        assertFalse(CallAudio.unfed(Downlink.REDIRECTED, long * 10, heard = false))
    }

    @Test
    fun telecomDecidesWhetherTheCallGoesOn() {
        // #1183: a phone that reports the normal mode while the sound is redirected.
        assertTrue(CallAudio.inCall(true, 0))
        // Telecom says it's over: over, whatever the mode.
        assertFalse(CallAudio.inCall(false, 2))
        // Without Telecom, the audio mode decides as before.
        assertTrue(CallAudio.inCall(null, 5))
        assertFalse(CallAudio.inCall(null, 0))
    }

    @Test
    fun aSourceThatStopsMovesToTheNextWayUntilNoneIsLeft() {
        // #1290: sound still coming is never ended by the helper.
        assertFalse(CallAudio.ends(Read.SEND, null))
        assertFalse(CallAudio.ends(Read.WAIT, null))
        // #1343: on HiOS the helper's own look at the call says no call while there is one,
        // and a source stopping ended the sound there. Now it moves on, way after way: the
        // redirected source once more, then the plain ones, and ends only once none is left.
        val ways = CallAudio.Fallback(Downlink.entries)
        var stopped = Downlink.REDIRECTED
        val tried = mutableListOf<Downlink>()
        while (true) {
            val next = ways.next(stopped, retry = true)
            if (CallAudio.ends(Read.SWITCH, next)) break
            tried += next!!
            stopped = next
        }
        assertEquals(
            listOf(Downlink.REDIRECTED, Downlink.DOWNLINK, Downlink.DOWNLINK, Downlink.CALL, Downlink.CALL),
            tried,
        )
    }
}
