// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PcDecoderFeedTest {
    @Test
    fun `a shared window maximized past the decoder's size outgrows it`() {
        assertTrue(PcDecoderFeed.outgrew(640, 480, 1920, 1080))
        assertTrue(PcDecoderFeed.outgrew(1280, 720, 720, 1280))
    }

    @Test
    fun `the same size or smaller still fits`() {
        assertFalse(PcDecoderFeed.outgrew(1920, 1080, 1920, 1080))
        assertFalse(PcDecoderFeed.outgrew(1920, 1080, 640, 480))
        assertFalse(PcDecoderFeed.outgrew(64, 64, 10, 10))
    }

    @Test
    fun `an unknown size doesn't count`() {
        assertFalse(PcDecoderFeed.outgrew(640, 480, null, null))
    }

    @Test
    fun `packets dropped in front of the decoder are noticed`() {
        assertTrue(PcDecoderFeed.missed(10, 12))
        assertTrue(PcDecoderFeed.missed(10, 43))
    }

    @Test
    fun `the next packet, a repeat or the first one is no gap`() {
        assertFalse(PcDecoderFeed.missed(10, 11))
        assertFalse(PcDecoderFeed.missed(10, 10))
        assertFalse(PcDecoderFeed.missed(10, 4))
        assertFalse(PcDecoderFeed.missed(0, 57))
        assertFalse(PcDecoderFeed.missed(10, 0))
    }
}
