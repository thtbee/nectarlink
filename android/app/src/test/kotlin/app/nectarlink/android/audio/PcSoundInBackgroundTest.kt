// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PcSoundInBackgroundTest {
    private fun muted(sdk: Int = 37, ignoresVolume: Boolean = false, exactAlarms: Boolean = false, assist: Boolean = false) =
        PcSoundInBackground.isMuted(sdk, ignoresVolume, exactAlarms, assist)

    @Test
    fun `the pc's sound is muted where android ignores the volume`() {
        assertTrue(muted(ignoresVolume = true))
        assertFalse(muted())
    }

    @Test
    fun `exact alarms let the volume through but not the pc's sound`() {
        assertTrue(muted(exactAlarms = true))
        assertFalse(muted(exactAlarms = true, assist = true))
        assertFalse(muted(sdk = 36, exactAlarms = true))
    }
}
