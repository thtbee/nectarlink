// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SecureSettingsGrantTest {
    @Test
    fun waits_for_the_helpers_grant() = runBlocking {
        var looks = 0
        // Granted on the third look, as when `pm grant` finishes a moment later.
        assertTrue(SecureSettingsGrant.await({ ++looks >= 3 }, steps = 10, stepMs = 1))
        assertEquals(3, looks)
    }

    @Test
    fun gives_up_when_it_never_comes() = runBlocking {
        var looks = 0
        assertFalse(SecureSettingsGrant.await({ looks++; false }, steps = 5, stepMs = 1))
        assertEquals(6, looks)
    }

    @Test
    fun the_play_build_gives_it_back_once_nothing_needs_it() {
        assertTrue(SecureSettingsGrant.givesBack(play = true, needed = false, granted = true))
        // Still needed (Wireless debugging back on, Assist on demand or banking pause on).
        assertFalse(SecureSettingsGrant.givesBack(play = true, needed = true, granted = true))
        // Nothing to give back.
        assertFalse(SecureSettingsGrant.givesBack(play = true, needed = false, granted = false))
        // The other builds keep it.
        assertFalse(SecureSettingsGrant.givesBack(play = false, needed = false, granted = true))
    }
}
