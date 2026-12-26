// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.media.MediaCodec
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DecoderSessionTest {
    @Test
    fun `an H264 keyframe goes in as codec config, then its IDR slice`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        val queued = h.codec.queued
        assertEquals(2, queued.size)
        assertEquals(MediaCodec.BUFFER_FLAG_CODEC_CONFIG, queued[0].flags)
        assertArrayEquals(FakePackets.sps + FakePackets.pps, queued[0].data)
        assertEquals(MediaCodec.BUFFER_FLAG_KEY_FRAME, queued[1].flags)
        assertArrayEquals(FakePackets.idrSlice, queued[1].data)
        assertEquals(listOf(1_000L), h.codec.rendered)
        assertEquals(1, h.firstFrames)
        h.stop()
    }

    @Test
    fun `other codecs' keyframes go in whole`() = runTest {
        val h = DecoderHarness(this, h264 = false)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        assertEquals(1, h.codec.queued.size)
        assertEquals(MediaCodec.BUFFER_FLAG_KEY_FRAME, h.codec.queued[0].flags)
        assertArrayEquals(FakePackets.h264Keyframe, h.codec.queued[0].data)
        h.stop()
    }

    @Test
    fun `delta frames go in with no flags, and every input waits 10 ms for a buffer`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        h.send(FakePackets.delta(seq = 2))
        h.send(FakePackets.delta(seq = 3))
        assertEquals(listOf(MediaCodec.BUFFER_FLAG_CODEC_CONFIG, MediaCodec.BUFFER_FLAG_KEY_FRAME, 0, 0), h.codec.queued.map { it.flags })
        assertEquals(listOf(1_000L, 2_000L, 3_000L), h.codec.rendered)
        assertTrue(h.codec.inputTimeouts.isNotEmpty())
        assertTrue(h.codec.inputTimeouts.all { it == DecoderSession.INPUT_TIMEOUT_US })
        assertEquals(10_000L, DecoderSession.INPUT_TIMEOUT_US)
        h.stop()
    }

    @Test
    fun `the latest keyframe is replayed on subscribing, and its repeat is no gap`() = runTest {
        val h = DecoderHarness(this)
        h.latestKeyframe = FakePackets.keyframe(seq = 7)
        h.start()
        assertEquals(listOf(7_000L), h.codec.rendered)
        assertEquals(1, h.firstFrames)
        h.send(FakePackets.keyframe(seq = 7))
        h.send(FakePackets.delta(seq = 8))
        assertEquals(listOf(7_000L, 7_000L, 8_000L), h.codec.rendered)
        assertTrue(h.keyframeRequests.isEmpty())
        h.stop()
    }

    @Test
    fun `a gap in the packets waits for the next keyframe, asking for it once`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        h.send(FakePackets.delta(seq = 2))
        h.send(FakePackets.delta(seq = 4))
        h.send(FakePackets.delta(seq = 5))
        assertEquals(3, h.codec.queued.size)
        assertEquals(1, h.keyframeRequests.size)
        h.send(FakePackets.keyframe(seq = 6))
        h.send(FakePackets.delta(seq = 7))
        assertEquals(6, h.codec.queued.size)
        assertEquals(listOf(1_000L, 2_000L, 6_000L, 7_000L), h.codec.rendered)
        assertEquals(1, h.keyframeRequests.size)
        h.stop()
    }

    @Test
    fun `after a screen switch only a keyframe of the new screen gets in`() = runTest {
        val h = DecoderHarness(this, since = 5)
        h.start()
        // The new screen's delta frame: fresh, but the picture needs a keyframe first.
        h.send(FakePackets.delta(seq = 1, configSeq = 6))
        assertEquals(1, h.keyframeRequests.size)
        // The old screen's keyframe: not fresh.
        h.send(FakePackets.keyframe(seq = 2, configSeq = 5))
        assertTrue(h.codec.queued.isEmpty())
        h.send(FakePackets.keyframe(seq = 3, configSeq = 6))
        assertEquals(2, h.codec.queued.size)
        assertEquals(listOf(3_000L), h.codec.rendered)
        assertEquals(1, h.keyframeRequests.size)
        h.stop()
    }

    @Test
    fun `no free input buffer asks for a keyframe`() = runTest {
        val h = DecoderHarness(this, h264 = false)
        h.codec.inputAvailable = false
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        assertTrue(h.codec.queued.isEmpty())
        assertEquals(1, h.keyframeRequests.size)
        assertNull(h.failure)
        h.stop()
    }

    @Test
    fun `after a packet that didn't go in, the ones that lean on it wait for a keyframe`() = runTest {
        val h = DecoderHarness(this, h264 = false)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        val before = h.codec.queued.size
        h.codec.inputAvailable = false
        h.send(FakePackets.delta(seq = 2))
        h.codec.inputAvailable = true
        h.send(FakePackets.delta(seq = 3))
        h.send(FakePackets.delta(seq = 4))
        assertEquals(before, h.codec.queued.size)
        assertEquals("asked for once", 1, h.keyframeRequests.size)
        h.send(FakePackets.keyframe(seq = 5))
        h.send(FakePackets.delta(seq = 6))
        assertEquals(before + 2, h.codec.queued.size)
        h.stop()
    }

    @Test
    fun `a keyframe too big for an outgrown decoder ends the session`() = runTest {
        val h = DecoderHarness(this, h264 = false)
        h.codec.inputCapacity = 4
        h.outgrown = true
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        assertTrue(h.failure is DecoderOutgrown)
        assertFalse(h.running)
        // The buffer goes back empty.
        assertEquals(1, h.codec.queued.size)
        assertEquals(0, h.codec.queued[0].data.size)
        h.stop()
        assertTrue(h.codec.released)
    }

    @Test
    fun `a keyframe too big for a decoder that didn't outgrow asks for another`() = runTest {
        val h = DecoderHarness(this, h264 = false)
        h.codec.inputCapacity = 4
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        assertNull(h.failure)
        assertTrue(h.running)
        assertEquals(1, h.keyframeRequests.size)
        h.stop()
    }

    @Test
    fun `the watchdog asks for a keyframe every 1500 ms until a frame shows`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.advance(1_499)
        assertTrue(h.keyframeRequests.isEmpty())
        h.advance(1)
        assertEquals(listOf(1_500L), h.keyframeRequests)
        h.advance(1_500)
        assertEquals(listOf(1_500L, 3_000L), h.keyframeRequests)
        h.send(FakePackets.keyframe(seq = 1))
        h.advance(10_000)
        assertEquals(2, h.keyframeRequests.size)
        h.stop()
    }

    @Test
    fun `another PC's packets are ignored`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1).copy(pcId = "pc-2"))
        assertTrue(h.codec.queued.isEmpty())
        h.stop()
    }

    @Test
    fun `a destroyed surface takes no packets and stops the drainer`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.surfaceValid = false
        h.advance(100)
        val dequeues = h.codec.outputDequeues
        h.send(FakePackets.keyframe(seq = 1))
        h.advance(5_000)
        assertTrue(h.codec.queued.isEmpty())
        assertEquals(dequeues, h.codec.outputDequeues)
        h.stop()
    }

    @Test
    fun `the first frame is reported once`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        h.send(FakePackets.keyframe(seq = 2))
        h.advance(100)
        assertEquals(1, h.firstFrames)
        assertEquals(2, h.codec.rendered.size)
        h.stop()
    }

    @Test
    fun `stopping cancels the session and releases the codec`() = runTest {
        val h = DecoderHarness(this)
        h.start()
        h.send(FakePackets.keyframe(seq = 1))
        assertTrue(h.running)
        h.stop()
        assertFalse(h.running)
        assertTrue(h.codec.stopped)
        assertTrue(h.codec.released)
        assertNull(h.failure)
    }
}
