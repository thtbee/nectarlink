// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EnterBySendTest {
    private val enter = EnterBySend()

    @Test
    fun `a window that was told rests a minute`() {
        assertTrue(enter.look("pc", 0u, 0))
        enter.told("pc", 0u, 600)
        assertFalse(enter.look("pc", 0u, 5_000))
        assertFalse(enter.look("pc", 0u, 600 + EnterBySend.AGAIN_MS - 1))
        assertTrue(enter.look("pc", 0u, 600 + EnterBySend.AGAIN_MS))
    }

    @Test
    fun `an app without a Send button is looked at again, but not for every quick Enter`() {
        assertTrue(enter.look("pc", 0u, 0))
        assertFalse(enter.look("pc", 0u, EnterBySend.LOOK_EVERY_MS - 1))
        assertTrue(enter.look("pc", 0u, EnterBySend.LOOK_EVERY_MS))
    }

    @Test
    fun `another window or PC is told too`() {
        enter.told("pc", 0u, 0)
        assertTrue(enter.look("pc", 3u, 2_000))
        assertTrue(enter.look("other", 0u, 4_000))
    }
}
