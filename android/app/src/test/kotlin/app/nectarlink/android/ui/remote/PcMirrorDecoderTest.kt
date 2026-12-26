// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    fun `a static screen wakes the drainer at least 90 percent less than every 12 ms`() = runTest {
        val every12Ms = (SILENCE_MS / DecoderSession.DRAIN_MS).toInt()
        val wakeups = wakeupsOverSilence(LATENCY_MS)
        println("drainer wake-ups over ${SILENCE_MS / 1_000} s of silence: $wakeups (every 12 ms: $every12Ms)")
        assertTrue("$wakeups wake-ups", wakeups * 10 <= every12Ms)
        // Every 12 ms until the 40 ms decoder's frame is out at 48 ms, then at
        // 144, 336, 720 and 1,488 ms, then once a second.
        assertEquals(66, wakeups)
    }

    @Test
    fun `a decoder that never gives a frame back holds the drainer at 12 ms for 1 s at most`() = runTest {
        val wakeups = wakeupsOverSilence(latencyMs = 600_000)
        println("drainer wake-ups over ${SILENCE_MS / 1_000} s with a frame never given back: $wakeups")
        assertTrue("$wakeups wake-ups", wakeups * 10 <= (SILENCE_MS / DecoderSession.DRAIN_MS).toInt())
        // Every 12 ms up to 1,008 ms, then once a second.
        assertEquals(142, wakeups)
    }

    @Test
    fun `the drainer backs off 24, 48 ms and so on, up to 1 s`() {
        assertEquals(12L, DecoderSession.drainWait(0))
        assertEquals(12L, DecoderSession.drainWait(11))
        assertEquals(12L, DecoderSession.drainWait(-5))
        var idle = DecoderSession.DRAIN_MS
        val waits = mutableListOf<Long>()
        repeat(9) {
            val wait = DecoderSession.drainWait(idle)
            waits += wait
            idle += wait
        }
        assertEquals(listOf(24L, 48L, 96L, 192L, 384L, 768L, 1_000L, 1_000L, 1_000L), waits)
        assertEquals(DecoderSession.DRAIN_MAX_MS, DecoderSession.drainWait(Long.MAX_VALUE))
        // While the codec owes a frame: 12 ms, for up to 1 s.
        assertEquals(12L, DecoderSession.drainWait(5, owesFrames = true))
        assertEquals(12L, DecoderSession.drainWait(36, owesFrames = true))
        assertEquals(12L, DecoderSession.drainWait(999, owesFrames = true))
        assertEquals(DecoderSession.DRAIN_MAX_MS, DecoderSession.drainWait(1_000, owesFrames = true))
    }

    @Test
    fun `after the last packet the drainer wakes at 12 ms, then backs off`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        h.advance(4_000)
        assertEquals(listOf(12L, 36L, 84L, 180L, 372L, 756L, 1_524L, 2_524L, 3_524L), drainerWakeups(h, after = 0))
        h.stop()
    }

    @Test
    fun `a packet on a still screen wakes the backed-off drainer 12 ms after it`() = runTest {
        val h = DecoderHarness(this, latencyMs = LATENCY_MS)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        // Waking once a second by now.
        h.advance(5_000)
        val sentAt = h.now
        h.send(FakePackets.delta(seq = 2))
        h.advance(200)
        // 12 ms after it, then every 12 ms until its frame is out, then backing off.
        assertEquals(
            listOf(sentAt + 12, sentAt + 24, sentAt + 36, sentAt + 48, sentAt + 144),
            drainerWakeups(h, after = sentAt),
        )
        assertEquals(listOf(1_000L, 2_000L), h.codec.rendered)
        assertEquals(sentAt + 48, h.codec.renderedAt[1])
        h.stop()
    }

    @Test
    fun `a new surface starts its drainer at 12 ms again`() = runTest {
        val first = DecoderHarness(this)
        first.latestKeyframe = FakePackets.keyframe(seq = 1)
        first.start()
        first.advance(5_000)
        first.surfaceValid = false
        first.stop()
        val second = DecoderHarness(this)
        second.latestKeyframe = FakePackets.keyframe(seq = 1)
        val startedAt = second.now
        second.start()
        second.advance(100)
        assertEquals(listOf(startedAt + 12, startedAt + 36, startedAt + 84), drainerWakeups(second, after = startedAt))
        second.stop()
    }

    @Test
    fun `the final keyframe of a static screen is presented within 12 ms of being ready`() = runTest {
        val h = DecoderHarness(this, latencyMs = LATENCY_MS)
        h.start()
        val sentAt = h.now
        h.send(FakePackets.keyframe(seq = 1))
        // It isn't out yet when the packet is queued.
        assertTrue(h.codec.rendered.isEmpty())
        h.advance(SILENCE_MS)
        assertEquals(listOf(1_000L), h.codec.rendered)
        val late = h.codec.renderedAt[0] - (sentAt + LATENCY_MS)
        assertTrue("presented $late ms after it was ready", late in 0..DecoderSession.DRAIN_MS)
        assertEquals(1, h.firstFrames)
        h.stop()
    }

    @Test
    fun `frames still in the decoder when the packets stop are all presented`() = runTest {
        val h = DecoderHarness(this, latencyMs = LATENCY_MS)
        h.start()
        val sentAt = mutableListOf<Long>()
        sentAt += h.now
        h.send(FakePackets.keyframe(seq = 1))
        for (seq in 2L..6L) {
            h.advance(FRAME_MS)
            sentAt += h.now
            h.send(FakePackets.delta(seq = seq))
        }
        h.advance(SILENCE_MS)
        assertEquals((1L..6L).map { it * 1_000 }, h.codec.rendered)
        for (i in sentAt.indices) {
            val late = h.codec.renderedAt[i] - (sentAt[i] + LATENCY_MS)
            assertTrue("frame $i was presented $late ms after it was ready", late in 0..DecoderSession.DRAIN_MS)
        }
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
            assertTrue("swap $swap", h.codec.renderedAt[0] - (startedAt + LATENCY_MS) in 0..DecoderSession.DRAIN_MS)
            assertTrue("swap $swap", h.keyframeRequests.isEmpty())
            assertEquals("swap $swap", startedAt + DecoderSession.DRAIN_MS, drainerWakeups(h, after = startedAt).first())
            h.surfaceValid = false
            h.stop()
            assertFalse("swap $swap", h.running)
            assertTrue("swap $swap", h.codec.stopped && h.codec.released)
        }
    }

    /** When the drainer woke after [after], leaving out the drain a packet sent then made itself. */
    private fun drainerWakeups(h: DecoderHarness, after: Long): List<Long> =
        h.codec.outputDequeuedAt.filter { it > after }.distinct()

    /**
     * Drainer wake-ups over [SILENCE_MS] after a static screen's final
     * keyframe, on a decoder that takes [latencyMs] to give its frame back.
     */
    private fun TestScope.wakeupsOverSilence(latencyMs: Long): Int {
        val h = DecoderHarness(this, latencyMs = latencyMs)
        h.start()
        val sentAt = h.now
        h.send(FakePackets.keyframe(seq = 1))
        h.advance(SILENCE_MS)
        val wakeups = drainerWakeups(h, after = sentAt).size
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
