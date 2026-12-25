// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.telecom.Call
import org.junit.Assert.assertEquals
import org.junit.Test

class CallCompanionTargetTest {
    @Test
    fun switchingActiveCallsReplacesTheNumberAndTheFallbackName() {
        val call = PhoneCalls.Tracked("1", true, "111", "Sam", answered = true)
        assertEquals(true, call.updateCaller("222", null))
        assertEquals("222", call.number)
        assertEquals(null, call.name)
        assertEquals(true, call.updateCaller("222", "Alex"))
        assertEquals(false, call.updateCaller(null, null))
        assertEquals("Alex", call.name)
        assertEquals(true, call.updateCaller("111", "Sam"))
        assertEquals("Sam", call.name)
    }

    @Test
    fun waitingCallDoesNotTakeOverTheActiveOne() {
        assertEquals(0, controlledIndex(listOf(Call.STATE_ACTIVE, Call.STATE_RINGING)))
        assertEquals(0, controlledIndex(listOf(Call.STATE_HOLDING, Call.STATE_RINGING)))
        assertEquals(0, controlledIndex(listOf(Call.STATE_RINGING)))
    }

    @Test
    fun noCallToControlWhenAllAreGone() {
        assertEquals(-1, controlledIndex(emptyList()))
        assertEquals(-1, controlledIndex(listOf(Call.STATE_DISCONNECTED)))
    }

    @Test
    fun truncateUtf8RespectsByteLimitAndCodePointBoundaries() {
        val ascii = "a".repeat(80)
        assertEquals(64, PhoneCalls.truncateUtf8(ascii, 64).toByteArray(Charsets.UTF_8).size)
        // A call's number may be as long as the protocol's text (`calls::MAX_TEXT_BYTES`).
        val sip = "sip:" + "a".repeat(300)
        assertEquals(256, PhoneCalls.truncateUtf8(sip, PhoneCalls.MAX_NUMBER_BYTES).toByteArray(Charsets.UTF_8).size)

        // Each emoji is 4 UTF-8 bytes; 16 fit in 64 bytes, and a 65-byte limit still keeps 16 without splitting a surrogate pair.
        val emojis = "\uD83D\uDE00".repeat(20)
        val truncated = PhoneCalls.truncateUtf8(emojis, 65)
        assertEquals(64, truncated.toByteArray(Charsets.UTF_8).size)
        assertEquals("\uD83D\uDE00".repeat(16), truncated)
    }
}
