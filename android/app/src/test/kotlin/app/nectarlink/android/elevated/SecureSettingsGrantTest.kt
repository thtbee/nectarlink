// SPDX-License-Identifier: GPL-3.0-or-later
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
}
