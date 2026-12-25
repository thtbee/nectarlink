// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SilenceGateTest {
    private fun packet(vararg samples: Int): ByteArray {
        val out = ByteArray(samples.size * 2)
        samples.forEachIndexed { i, s ->
            out[i * 2] = (s and 0xFF).toByte()
            out[i * 2 + 1] = (s shr 8).toByte()
        }
        return out
    }

    private val silent = ByteArray(1920)
    private val sound = packet(0, 0, 1200, -900)

    @Test
    fun silence_from_the_start_is_never_sent() {
        val gate = SilenceGate()
        repeat(200) { assertFalse(gate.shouldSend(silent)) }
    }

    @Test
    fun sound_is_sent_then_half_a_second_of_silence_after_it_then_nothing() {
        val gate = SilenceGate()
        assertTrue(gate.shouldSend(sound))
        assertTrue(gate.lastPacketAudible)
        val sent = (1..200).count { gate.shouldSend(silent) }
        assertFalse(gate.lastPacketAudible)
        assertEquals(SilenceGate.TAIL_PACKETS, sent)
        assertTrue("sound coming back goes out at once", gate.shouldSend(sound))
        assertTrue(gate.lastPacketAudible)
        assertTrue("and its tail starts again", gate.shouldSend(silent))
        assertFalse(gate.lastPacketAudible)
    }

    @Test
    fun faint_noise_counts_as_silence_and_anything_louder_as_sound() {
        assertFalse(SilenceGate.hasSound(packet(1, -1, 2, -2, 0)))
        assertTrue(SilenceGate.hasSound(packet(0, 3)))
        assertTrue(SilenceGate.hasSound(packet(-3, 0)))
        assertTrue("the loudest negative sample", SilenceGate.hasSound(packet(-32768)))
        assertTrue("the loudest positive sample", SilenceGate.hasSound(packet(32767)))
    }

    @Test
    fun only_the_bytes_read_are_looked_at() {
        val buf = packet(0, 0, 5000)
        assertFalse(SilenceGate.hasSound(buf, length = 4))
        assertTrue(SilenceGate.hasSound(buf, length = 6))
        assertFalse("an odd trailing byte is ignored", SilenceGate.hasSound(byteArrayOf(0, 0, 100), length = 3))
    }
}
