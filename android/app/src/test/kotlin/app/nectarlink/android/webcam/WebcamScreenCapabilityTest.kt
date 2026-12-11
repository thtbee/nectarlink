// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.webcam

import app.nectarlink.android.core.Core
import org.junit.Assert.assertTrue
import org.junit.Test

class WebcamScreenCapabilityTest {
    @Test
    fun `advertises camera screen capability alongside mirror capture`() {
        assertTrue(Core.CLIPBOARD_CAPABILITIES.contains("mirror.capture"))
        assertTrue(Core.CLIPBOARD_CAPABILITIES.contains("camera.screen"))
    }
}
