// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SpeakerCushionTest {
    @Test
    fun bytesAreWholeFrames() {
        assertEquals(192 * 40, SpeakerCushion.bytes(48_000, 2, 40))
        // 44.1 kHz: 1764 frames in 40 ms, not 1764.0 rounded per millisecond.
        assertEquals(1764 * 4, SpeakerCushion.bytes(44_100, 2, 40))
        assertEquals(0, SpeakerCushion.bytes(44_100, 1, 40) % 2)
    }

    @Test
    fun aBurstAfterAStallIsKeptUpToAFewBuffers() {
        // #600: the queue was cut to one buffer, so the burst after a stall was thrown away.
        val buffer = SpeakerCushion.refillBytes(48_000, 2, 40)
        val most = SpeakerCushion.mostQueuedBytes(48_000, 2, 40)
        assertEquals(SpeakerCushion.QUEUE_FACTOR * buffer, most)
        assertTrue(most > buffer)
    }

    @Test
    fun aRefillGathersAWholeBufferAndWaitsABoundedTime() {
        assertEquals(SpeakerCushion.bytes(48_000, 2, 100), SpeakerCushion.refillBytes(48_000, 2, 100))
        assertTrue(SpeakerCushion.refillWaitMs(40) in 41..80)
    }

    @Test
    fun onlyNewUnderrunsCountAsRunningDry() {
        assertFalse(SpeakerCushion.ranDry(seen = 3, now = 3))
        assertTrue(SpeakerCushion.ranDry(seen = 3, now = 4))
        // A new track starts counting again.
        assertFalse(SpeakerCushion.ranDry(seen = 0, now = 0))
    }
}
