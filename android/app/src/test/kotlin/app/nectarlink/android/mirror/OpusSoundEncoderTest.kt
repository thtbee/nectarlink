// SPDX-License-Identifier: GPL-3.0-or-later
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
}
