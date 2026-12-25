// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.ScreenEncoder.Companion.CodecEntry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenCodecChoiceTest {
    private val hevc = "video/hevc"
    private val avc = "video/avc"
    private val hwAvc = CodecEntry("c2.qti.avc.encoder", isEncoder = true, types = listOf(avc), hardware = true)
    private val swHevc = CodecEntry("c2.android.hevc.encoder", isEncoder = true, types = listOf(hevc), hardware = false)
    private val hwHevc = CodecEntry("c2.qti.hevc.encoder", isEncoder = true, types = listOf(hevc), hardware = true)

    @Test
    fun `a software HEVC encoder alone means H264`() {
        assertEquals("h264", ScreenEncoder.selectCodec("h265", listOf(swHevc, hwAvc)))
    }

    @Test
    fun `a hardware HEVC encoder is used when asked for`() {
        assertEquals("h265", ScreenEncoder.selectCodec("h265", listOf(swHevc, hwHevc, hwAvc)))
        assertEquals("h264", ScreenEncoder.selectCodec("h264", listOf(hwHevc, hwAvc)))
    }

    @Test
    fun `a phone whose H265 arrives broken shares its screen as H264`() {
        val entries = listOf(hwHevc, hwAvc)
        assertEquals("h264", ScreenEncoder.selectCodec("h265", entries, "2209116AG"))
        assertEquals("h265", ScreenEncoder.selectCodec("h265", entries, "Pixel 9"))
    }

    @Test
    fun `before Android 10 the software codecs are told by name`() {
        val omx = CodecEntry("OMX.google.hevc.encoder", isEncoder = true, types = listOf(hevc), hardware = null)
        val c2 = CodecEntry("c2.android.hevc.encoder", isEncoder = true, types = listOf(hevc), hardware = null)
        val vendor = CodecEntry("OMX.qcom.video.encoder.hevc", isEncoder = true, types = listOf(hevc), hardware = null)
        assertEquals("h264", ScreenEncoder.selectCodec("h265", listOf(omx, c2, hwAvc)))
        assertEquals("h265", ScreenEncoder.selectCodec("h265", listOf(vendor, hwAvc)))
    }

    @Test
    fun `decoders and encoders are told apart`() {
        val hwHevcDecoder = CodecEntry("c2.qti.hevc.decoder", isEncoder = false, types = listOf(hevc), hardware = true)
        assertTrue(ScreenEncoder.hasHardwareCodec(listOf(hwHevcDecoder), hevc, encoder = false))
        assertFalse(ScreenEncoder.hasHardwareCodec(listOf(hwHevcDecoder), hevc, encoder = true))
        val swHevcDecoder = CodecEntry("c2.android.hevc.decoder", isEncoder = false, types = listOf(hevc), hardware = false)
        assertFalse(ScreenEncoder.hasHardwareCodec(listOf(swHevcDecoder), hevc, encoder = false))
    }
}
