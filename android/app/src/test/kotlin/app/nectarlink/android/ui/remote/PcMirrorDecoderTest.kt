// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** When the PC mirror's output drainer wakes, on a fake codec and a virtual clock. */
class PcMirrorDecoderTest {
    @Test
    fun `a static screen wakes the drainer every 12 ms`() = runTest {
        val wakeups = wakeupsOverSilence()
        println("drainer wake-ups over ${SILENCE_MS / 1_000} s of silence: $wakeups")
        assertEquals((SILENCE_MS / DecoderSession.DRAIN_MS).toInt(), wakeups)
    }

    @Test
    fun `the final keyframe of a static screen is presented`() = runTest {
        val h = DecoderHarness(this, latencyMs = LATENCY_MS)
        h.start()
        val sentAt = h.now
        h.send(FakePackets.keyframe(seq = 1))
        // It isn't out yet when the packet is queued.
        assertTrue(h.codec.rendered.isEmpty())
        h.advance(SILENCE_MS)
        assertEquals(listOf(1_000L), h.codec.rendered)
        assertTrue(h.codec.renderedAt[0] - sentAt <= 2 * LATENCY_MS + DecoderSession.DRAIN_MS)
        assertEquals(1, h.firstFrames)
        h.stop()
    }

    @Test
    fun `frames still in the decoder when the packets stop are all presented`() = runTest {
        val h = DecoderHarness(this, latencyMs = LATENCY_MS)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        for (seq in 2L..6L) {
            h.advance(FRAME_MS)
            h.send(FakePackets.delta(seq = seq))
        }
        h.advance(SILENCE_MS)
        assertEquals((1L..6L).map { it * 1_000 }, h.codec.rendered)
        h.stop()
    }

    @Test
    fun `while frames come each is presented within 12 ms of being ready`() = runTest {
        val latency = 5L
        val h = DecoderHarness(this, latencyMs = latency)
        h.start()
        val sentAt = mutableListOf<Long>()
        sentAt += h.now
        h.send(FakePackets.keyframe(seq = 1))
        for (seq in 2L..120L) {
            h.advance(FRAME_MS)
            sentAt += h.now
            h.send(FakePackets.delta(seq = seq))
        }
        h.advance(1_000)
        assertEquals(120, h.codec.rendered.size)
        for (i in sentAt.indices) {
            val late = h.codec.renderedAt[i] - (sentAt[i] + latency)
            assertTrue("frame $i was presented $late ms after it was ready", late in 0..DecoderSession.DRAIN_MS)
        }
        h.stop()
    }

    @Test
    fun `100 surface swaps each present the replayed keyframe and release their codec`() = runTest {
        repeat(SURFACE_SWAPS) { swap ->
            val h = DecoderHarness(this, latencyMs = LATENCY_MS)
            val seq = swap + 1L
            // A new surface starts a new session, which gets the latest keyframe first.
            h.latestKeyframe = FakePackets.keyframe(seq = seq)
            val startedAt = h.now
            h.start()
            h.advance(SWAP_SILENCE_MS)
            assertEquals("swap $swap", listOf(seq * 1_000), h.codec.rendered)
            assertTrue("swap $swap", h.codec.renderedAt[0] - startedAt <= 2 * LATENCY_MS + DecoderSession.DRAIN_MS)
            assertTrue("swap $swap", h.keyframeRequests.isEmpty())
            h.surfaceValid = false
            h.stop()
            assertFalse("swap $swap", h.running)
            assertTrue("swap $swap", h.codec.stopped && h.codec.released)
        }
    }

    /** Drainer wake-ups over [SILENCE_MS] after a static screen's final keyframe. */
    private fun TestScope.wakeupsOverSilence(): Int {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        assertEquals(1, h.codec.rendered.size)
        val before = h.codec.outputDequeues
        h.advance(SILENCE_MS)
        // Nothing is ready, so each wake-up dequeues once.
        val wakeups = h.codec.outputDequeues - before
        h.stop()
        return wakeups
    }

    private companion object {
        const val SILENCE_MS = 60_000L
        const val LATENCY_MS = 40L
        const val FRAME_MS = 16L
        const val SURFACE_SWAPS = 100
        const val SWAP_SILENCE_MS = 5_000L
    }
}
