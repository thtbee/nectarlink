// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SendNeedsAssistTest {
    private val notice = SendNeedsAssist()

    private fun tell(pc: String = "pc", session: UInt = 0u, running: Boolean = false, comes: Boolean = false, at: Long = 0) =
        notice.tell(pc, session, running, comes, at)

    @Test
    fun `it is said once for a window, and again after a while`() {
        assertTrue(tell(at = 0))
        assertFalse(tell(at = 1_000))
        assertFalse(tell(at = SendNeedsAssist.AGAIN_MS - 1))
        assertTrue(tell(at = SendNeedsAssist.AGAIN_MS))
        assertFalse(tell(at = SendNeedsAssist.AGAIN_MS + 1_000))
    }

    @Test
    fun `another window or PC hears it too`() {
        assertTrue(tell())
        assertTrue(tell(session = 3u))
        assertTrue(tell(pc = "other"))
    }

    @Test
    fun `not while Assist runs or turns itself on`() {
        assertFalse(tell(running = true))
        assertFalse(tell(comes = true))
        assertTrue(tell())
    }
}
