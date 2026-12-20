// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import android.media.AudioDeviceInfo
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
        assertEquals(Downlink.DOWNLINK_TELEPHONY, ways.next(Downlink.CALL, retry = false))
        assertEquals(Downlink.CALL_TELEPHONY, ways.next(Downlink.DOWNLINK_TELEPHONY, retry = false))
        assertNull(ways.next(Downlink.CALL_TELEPHONY, retry = false))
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
        assertEquals(Uplink.ASSISTANT_TELEPHONY, ways.next(Uplink.ASSISTANT, retry = true))
        assertEquals(Uplink.INCALL_MUSIC, ways.next(Uplink.ASSISTANT_TELEPHONY, retry = false))
        assertEquals(Uplink.INCALL_MUSIC, ways.next(Uplink.INCALL_MUSIC, retry = true))
        assertNull(ways.next(Uplink.INCALL_MUSIC, retry = true))
    }

    @Test
    fun uplinkTriesPreferredTelephonyFallbacksOnlyAfterExistingWays() {
        // #1492: existing REDIRECTED and ASSISTANT ways come first, then the telephony-pinned
        // fallbacks, ending cleanly with null so a failing fallback never loops.
        assertEquals(
            listOf(
                Uplink.REDIRECTED,
                Uplink.ASSISTANT,
                Uplink.ASSISTANT_TELEPHONY,
                Uplink.INCALL_MUSIC,
            ),
            Uplink.entries,
        )
        val ways = CallAudio.Fallback(Uplink.entries)
        var current: Uplink? = Uplink.entries.first()
        val tried = mutableListOf<Uplink>()
        while (current != null) {
            tried += current
            current = ways.next(current, retry = true)
        }
        assertEquals(
            listOf(
                Uplink.REDIRECTED,
                Uplink.REDIRECTED,
                Uplink.ASSISTANT,
                Uplink.ASSISTANT,
                Uplink.ASSISTANT_TELEPHONY,
                Uplink.ASSISTANT_TELEPHONY,
                Uplink.INCALL_MUSIC,
                Uplink.INCALL_MUSIC,
            ),
            tried,
        )
    }

    @Test
    fun telephonyOutputPicksOnlyTelephonySink() {
        data class FakeDevice(val id: Int, val type: Int, val sink: Boolean)

        val devices = listOf(
            FakeDevice(id = 2, type = AudioDeviceInfo.TYPE_BUILTIN_EARPIECE, sink = true),
            FakeDevice(id = 3, type = AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, sink = true),
            // Telephony downlink input has the same TYPE_TELEPHONY, but is a source, not a sink.
            FakeDevice(id = 20, type = AudioDeviceInfo.TYPE_TELEPHONY, sink = false),
            FakeDevice(id = 13, type = AudioDeviceInfo.TYPE_TELEPHONY, sink = true),
        )
        val picked = CallAudio.telephonyOutput(devices, FakeDevice::type, FakeDevice::sink)
        assertEquals(13, picked?.id)

        val withoutTx = devices.filterNot { it.id == 13 }
        assertNull(CallAudio.telephonyOutput(withoutTx, FakeDevice::type, FakeDevice::sink))
        assertNull(CallAudio.telephonyOutput(emptyList<FakeDevice>(), FakeDevice::type, FakeDevice::sink))
    }

    @Test
    fun routedDeviceCheckRejectsNonTelephonyOutputs() {
        assertTrue(CallAudio.routedToTelephonyOrUnknown(AudioDeviceInfo.TYPE_TELEPHONY))
        assertTrue(CallAudio.routedToTelephonyOrUnknown(null))
        assertFalse(CallAudio.routedToTelephonyOrUnknown(AudioDeviceInfo.TYPE_BUILTIN_EARPIECE))
        assertFalse(CallAudio.routedToTelephonyOrUnknown(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER))
    }

    @Test
    fun downlinkTriesPreferredTelephonyFallbacksOnlyAfterExistingWays() {
        assertEquals(
            listOf(
                Downlink.REDIRECTED,
                Downlink.DOWNLINK,
                Downlink.CALL,
                Downlink.DOWNLINK_TELEPHONY,
                Downlink.CALL_TELEPHONY,
            ),
            Downlink.entries,
        )
        val ways = CallAudio.Fallback(Downlink.entries)
        var current: Downlink? = Downlink.entries.first()
        val tried = mutableListOf<Downlink>()
        while (current != null) {
            tried += current
            current = ways.next(current, retry = true)
        }
        assertEquals(
            listOf(
                Downlink.REDIRECTED,
                Downlink.REDIRECTED,
                Downlink.DOWNLINK,
                Downlink.DOWNLINK,
                Downlink.CALL,
                Downlink.CALL,
                Downlink.DOWNLINK_TELEPHONY,
                Downlink.DOWNLINK_TELEPHONY,
                Downlink.CALL_TELEPHONY,
                Downlink.CALL_TELEPHONY,
            ),
            tried,
        )
    }

    @Test
    fun telephonyInputPicksOnlyTelephonySource() {
        data class FakeDevice(val id: Int, val type: Int, val source: Boolean)

        val devices = listOf(
            FakeDevice(id = 4, type = AudioDeviceInfo.TYPE_BUILTIN_MIC, source = true),
            // Telephony uplink output has the same TYPE_TELEPHONY, but is a sink, not a source.
            FakeDevice(id = 13, type = AudioDeviceInfo.TYPE_TELEPHONY, source = false),
            FakeDevice(id = 20, type = AudioDeviceInfo.TYPE_TELEPHONY, source = true),
        )
        val picked = CallAudio.telephonyInput(devices, FakeDevice::type, FakeDevice::source)
        assertEquals(20, picked?.id)

        val withoutRx = devices.filterNot { it.id == 20 }
        assertNull(CallAudio.telephonyInput(withoutRx, FakeDevice::type, FakeDevice::source))
        assertNull(CallAudio.telephonyInput(emptyList<FakeDevice>(), FakeDevice::type, FakeDevice::source))
    }

    @Test
    fun deviceTypesAreSortedDistinctInts() {
        data class FakeDevice(val type: Int)

        val devices = listOf(
            FakeDevice(AudioDeviceInfo.TYPE_TELEPHONY),
            FakeDevice(AudioDeviceInfo.TYPE_BUILTIN_EARPIECE),
            FakeDevice(AudioDeviceInfo.TYPE_TELEPHONY),
            FakeDevice(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER),
        )
        assertEquals(
            "${AudioDeviceInfo.TYPE_BUILTIN_EARPIECE},${AudioDeviceInfo.TYPE_BUILTIN_SPEAKER},${AudioDeviceInfo.TYPE_TELEPHONY}",
            CallAudio.deviceTypes(devices, FakeDevice::type),
        )
        assertEquals("", CallAudio.deviceTypes(emptyList<FakeDevice>(), FakeDevice::type))
    }

    @Test
    fun bufferBytesHonorsLargerHardwareMinimum() {
        val defaultBuf = CallAudio.CHUNK_BYTES * 4
        assertEquals(defaultBuf, CallAudio.bufferBytes(-2))
        assertEquals(defaultBuf, CallAudio.bufferBytes(0))
        assertEquals(defaultBuf, CallAudio.bufferBytes(1280))
        assertEquals(defaultBuf, CallAudio.bufferBytes(defaultBuf))
        assertEquals(4096, CallAudio.bufferBytes(4096))
    }

    @Test
    fun endReasonKeepsFirstCauseAndDeliversOnce() {
        val delivered = mutableListOf<String>()
        val empty = CallAudio.EndReason()
        empty.reportOnce { delivered += it }
        assertTrue(delivered.isEmpty())

        val reason = CallAudio.EndReason()
        reason.record("first cause")
        reason.record("second cause")
        reason.reportOnce { delivered += it }
        reason.reportOnce { delivered += it }
        assertEquals(listOf("first cause"), delivered)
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
        assertEquals(Downlink.DOWNLINK_TELEPHONY, ways.next(Downlink.CALL, retry = true))
        assertEquals(Downlink.CALL_TELEPHONY, ways.next(Downlink.DOWNLINK_TELEPHONY, retry = false))
        assertEquals(Downlink.CALL_TELEPHONY, ways.next(Downlink.CALL_TELEPHONY, retry = true))
        assertNull(ways.next(Downlink.CALL_TELEPHONY, retry = true))
    }

    @Test
    fun keepsWhyEachWayFailed() {
        val ways = CallAudio.Fallback(Uplink.entries)
        ways.failed(Uplink.REDIRECTED, "not initialized")
        ways.failed(Uplink.ASSISTANT, "didn't start playing")
        assertEquals("REDIRECTED: not initialized; ASSISTANT: didn't start playing", ways.reasons())
    }

    @Test
    fun keepsEveryTimeAWayFailedInOrder() {
        // #1429: a way that stopped mid-call and then wouldn't open again says both.
        val ways = CallAudio.Fallback(Downlink.entries)
        ways.failed(Downlink.REDIRECTED, CallAudio.stopped(-6, unfed = false))
        ways.failed(Downlink.DOWNLINK, CallAudio.stopped(0, unfed = false))
        ways.failed(Downlink.REDIRECTED, "java.lang.IllegalStateException: didn't start recording")
        assertEquals(
            "REDIRECTED: read error -6 DEAD_OBJECT, then java.lang.IllegalStateException: didn't start recording; " +
                "DOWNLINK: nothing for 2 s",
            ways.reasons(),
        )
    }

    @Test
    fun saysWhyASourceStopped() {
        assertEquals("read error -3 INVALID_OPERATION", CallAudio.stopped(-3, unfed = false))
        assertEquals("read error -6 DEAD_OBJECT", CallAudio.stopped(-6, unfed = false))
        assertEquals("read error -42", CallAudio.stopped(-42, unfed = false))
        assertEquals("nothing for 2 s", CallAudio.stopped(0, unfed = false))
        // Silence is what made it stop, though sound came in that read.
        assertEquals("only silence for 3 s", CallAudio.stopped(640, unfed = true))
        assertEquals("-1 ERROR", CallAudio.audioError(-1))
        assertEquals("-2 BAD_VALUE", CallAudio.audioError(-2))
    }

    @Test
    fun linesToTheAppStayOneLineAndShort() {
        assertEquals("CE\tnothing left: a b", CallAudio.appLine(CallAudio.ENDED, "nothing left:\na\tb"))
        val long = CallAudio.appLine(CallAudio.SAYS, "x".repeat(CallAudio.MAX_LINE_CHARS * 2))
        assertEquals(CallAudio.SAYS.length + CallAudio.MAX_LINE_CHARS, long.length)
        assertTrue(long.startsWith(CallAudio.SAYS))
        assertFalse(long.drop(CallAudio.SAYS.length).any { it == '\n' || it == '\t' })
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
        assertTrue(CallAudio.unfed(Downlink.DOWNLINK_TELEPHONY, long, heard = false))
        assertTrue(CallAudio.unfed(Downlink.CALL_TELEPHONY, long, heard = false))
        assertFalse(CallAudio.unfed(Downlink.DOWNLINK, long - 1, heard = false))
        assertFalse(CallAudio.unfed(Downlink.DOWNLINK, long, heard = true))
        // Android's own way for this is never second-guessed.
        assertFalse(CallAudio.unfed(Downlink.REDIRECTED, long * 10, heard = false))
        // Unfed fallback sources move straight on instead of retrying the same silent source.
        assertFalse(CallAudio.retryAfterStop(unfed = true))
        assertTrue(CallAudio.retryAfterStop(unfed = false))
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
            listOf(
                Downlink.REDIRECTED,
                Downlink.DOWNLINK,
                Downlink.DOWNLINK,
                Downlink.CALL,
                Downlink.CALL,
                Downlink.DOWNLINK_TELEPHONY,
                Downlink.DOWNLINK_TELEPHONY,
                Downlink.CALL_TELEPHONY,
                Downlink.CALL_TELEPHONY,
            ),
            tried,
        )
    }
}
