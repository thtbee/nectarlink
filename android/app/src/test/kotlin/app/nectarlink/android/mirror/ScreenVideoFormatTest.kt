// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.media.MediaFormat
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ScreenVideoFormatTest {
    @Test
    fun `a 120 Hz screen is encoded at the rate the pc asked for`() {
        val format = ScreenEncoder.videoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, 1280, 720, 8_000_000, fps = 60)
        assertEquals(60f, format.getFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER))
        assertEquals(60, format.getInteger(MediaFormat.KEY_FRAME_RATE))
    }
}
