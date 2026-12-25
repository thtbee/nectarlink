// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Test

class PcMirrorStreamParamsTest {
    @Test
    fun eachResolutionAsksForItsLongSideAndBitrateAt30Fps() {
        assertEquals(PcMirrorStreamParams(854, 2_000_000), PcMirrorStreamParams.of(480, 30))
        assertEquals(PcMirrorStreamParams(1280, 4_000_000), PcMirrorStreamParams.of(720, 30))
        assertEquals(PcMirrorStreamParams(1920, 8_000_000), PcMirrorStreamParams.of(1080, 30))
        assertEquals(PcMirrorStreamParams(2560, 12_000_000), PcMirrorStreamParams.of(1440, 30))
    }

    @Test
    fun anUnknownResolutionStreamsAs720p() {
        assertEquals(PcMirrorStreamParams.of(720, 30), PcMirrorStreamParams.of(0, 30))
        assertEquals(PcMirrorStreamParams.of(720, 60), PcMirrorStreamParams.of(900, 60))
    }

    @Test
    fun higherFrameRatesRaiseTheBitrate() {
        // Up to 30 fps: the base rate.
        assertEquals(4_000_000, PcMirrorStreamParams.of(720, 24).bitrate)
        // 31 to 60 fps: half as much again.
        assertEquals(6_000_000, PcMirrorStreamParams.of(720, 60).bitrate)
        assertEquals(12_000_000, PcMirrorStreamParams.of(1080, 60).bitrate)
        // Above 60 fps: double, at most 20 Mbit/s.
        assertEquals(8_000_000, PcMirrorStreamParams.of(720, 90).bitrate)
        assertEquals(16_000_000, PcMirrorStreamParams.of(1080, 90).bitrate)
        assertEquals(20_000_000, PcMirrorStreamParams.of(1440, 90).bitrate)
        // The frame rate never changes the size.
        assertEquals(2560, PcMirrorStreamParams.of(1440, 90).maxSize)
    }

    @Test
    fun theDecoderMimeFollowsTheCodec() {
        assertEquals("video/avc", PcMirrorStreamParams.decoderMime("h264"))
        assertEquals("video/hevc", PcMirrorStreamParams.decoderMime("h265"))
        assertEquals("video/av01", PcMirrorStreamParams.decoderMime("av1"))
        // Anything else decodes as H.264.
        assertEquals("video/avc", PcMirrorStreamParams.decoderMime("vp9"))
    }
}
