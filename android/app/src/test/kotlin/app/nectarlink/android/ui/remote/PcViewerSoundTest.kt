// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PcViewerSoundTest {
    @Test
    fun thePcsSoundIsAskedForOnlyWithTheSwitchOn() {
        assertTrue(PcViewerSound.asks(switchOn = true, watching = false, pcSends = true))
        assertFalse(PcViewerSound.asks(switchOn = false, watching = false, pcSends = true))
    }

    @Test
    fun anOlderPcIsNeitherOfferedNorAsked() {
        assertFalse(PcViewerSound.offered(watching = false, pcSends = false))
        assertFalse(PcViewerSound.asks(switchOn = true, watching = false, pcSends = false))
    }

    @Test
    fun playOnPhoneKeepsItsOwnSoundAndNoSwitch() {
        assertFalse(PcViewerSound.offered(watching = true, pcSends = true))
        assertFalse(PcViewerSound.asks(switchOn = true, watching = true, pcSends = true))
    }

    @Test
    fun theCapabilityMatchesTheProtocol() {
        assertEquals("mirror.capture.sound", PcViewerSound.CAPABILITY)
    }
}
