// SPDX-License-Identifier: GPL-3.0-or-later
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
}
