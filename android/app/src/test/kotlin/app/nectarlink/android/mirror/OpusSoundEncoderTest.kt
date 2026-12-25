// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.media.MediaCodec
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OpusSoundEncoderTest {
    @Test
    fun `opus goes only to a pc that plays it, on android 10 or later`() {
        assertTrue(OpusSoundEncoder.wanted(pcPlaysOpus = true, sdk = 29))
        assertTrue(OpusSoundEncoder.wanted(pcPlaysOpus = true, sdk = 36))
        // An older PC keeps getting PCM.
        assertFalse(OpusSoundEncoder.wanted(pcPlaysOpus = false, sdk = 36))
        // Android 9 has no Opus encoder; its Elevated sound stays PCM.
        assertFalse(OpusSoundEncoder.wanted(pcPlaysOpus = true, sdk = 28))
    }

    @Test
    fun `the codec header and empty buffers are not sent`() {
        assertTrue(OpusSoundEncoder.isSoundPacket(flags = 0, size = 160))
        assertTrue(OpusSoundEncoder.isSoundPacket(flags = MediaCodec.BUFFER_FLAG_KEY_FRAME, size = 160))
        assertFalse(OpusSoundEncoder.isSoundPacket(flags = MediaCodec.BUFFER_FLAG_CODEC_CONFIG, size = 19))
        assertFalse(OpusSoundEncoder.isSoundPacket(flags = 0, size = 0))
        assertFalse(OpusSoundEncoder.isSoundPacket(flags = MediaCodec.BUFFER_FLAG_END_OF_STREAM, size = 0))
    }

    @Test
    fun `a packet split across input buffers keeps its timing`() {
        // 10 ms of 48 kHz stereo is 1,920 bytes; its second half starts 5 ms in.
        assertEquals(1_000L, OpusSoundEncoder.chunkTimeUs(1_000L, offset = 0, bytesPerFrame = 4))
        assertEquals(6_000L, OpusSoundEncoder.chunkTimeUs(1_000L, offset = 960, bytesPerFrame = 4))
        assertEquals(11_000L, OpusSoundEncoder.chunkTimeUs(1_000L, offset = 1_920, bytesPerFrame = 4))
        // Mono: two bytes a sample frame.
        assertEquals(10_000L, OpusSoundEncoder.chunkTimeUs(0L, offset = 960, bytesPerFrame = 2))
    }

    @Test
    fun `an opus packet's length comes from its first byte`() {
        // CELT 20 ms (config 31), one frame: what Android's encoder makes.
        assertEquals(960, OpusSoundEncoder.packetFrames(byteArrayOf(0xF8.toByte(), 1, 2)))
        // CELT 10 ms (config 30), two frames.
        assertEquals(960, OpusSoundEncoder.packetFrames(byteArrayOf(0xF1.toByte(), 1, 2)))
        // CELT 2.5 ms (config 16), code 3 with 4 frames.
        assertEquals(480, OpusSoundEncoder.packetFrames(byteArrayOf(0x83.toByte(), 4, 0)))
        // SILK 60 ms (config 3), one frame; hybrid 10 ms (config 12), one frame.
        assertEquals(2_880, OpusSoundEncoder.packetFrames(byteArrayOf(0x18, 0)))
        assertEquals(480, OpusSoundEncoder.packetFrames(byteArrayOf(0x60, 0)))
        // Unreadable: taken as 20 ms.
        assertEquals(960, OpusSoundEncoder.packetFrames(ByteArray(0)))
        assertEquals(960, OpusSoundEncoder.packetFrames(byteArrayOf(0xFB.toByte())))
    }

    @Test
    fun `all 32 opus toc configs map to rfc 6716 frame durations`() {
        val expected = intArrayOf(
            // SILK NB/MB/WB (configs 0..11): 10, 20, 40, 60 ms
            480, 960, 1920, 2880,
            480, 960, 1920, 2880,
            480, 960, 1920, 2880,
            // Hybrid SWB/FB (configs 12..15): 10, 20 ms
            480, 960, 480, 960,
            // CELT NB/WB/SWB/FB (configs 16..31): 2.5, 5, 10, 20 ms
            120, 240, 480, 960,
            120, 240, 480, 960,
            120, 240, 480, 960,
            120, 240, 480, 960,
        )
        for (config in 0..31) {
            val toc = (config shl 3).toByte()
            assertEquals("config $config", expected[config], OpusSoundEncoder.packetFrames(byteArrayOf(toc)))
        }
    }

    @Test
    fun `packets carry the time their sound was captured, gaps and all`() {
        val times = CaptureTimes()
        // Two 10 ms packets captured back to back, then silence the gate left
        // out, then sound again a second later. The encoder sees 30 ms in a row.
        times.fed(480, 0L)
        times.fed(480, 10_000L)
        assertEquals(0L, times.next(960))
        times.fed(480, 1_020_000L)
        times.fed(480, 1_030_000L)
        // The packet that starts after the silence has the later capture time,
        // not the encoder's 20 ms, so the PC's recorder sees the gap.
        assertEquals(1_020_000L, times.next(960))
    }

    @Test
    fun `a packet that starts inside a fed run is timed from that run`() {
        val times = CaptureTimes()
        times.fed(480, 5_000L)
        // 2.5 ms packets: 120 sample frames each.
        assertEquals(5_000L, times.next(120))
        assertEquals(7_500L, times.next(120))
        assertEquals(10_000L, times.next(120))
        // One that straddles two runs takes its first sample's time.
        times.fed(960, 900_000L)
        assertEquals(12_500L, times.next(240))
        // The next one starts 120 sample frames (2.5 ms) into the second run.
        assertEquals(902_500L, times.next(120))
    }

    @Test
    fun `a packet before anything was fed is timed from the start`() {
        assertEquals(0L, CaptureTimes().next(960))
    }
}
