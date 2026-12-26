// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.core.Core
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MagnifierPillTest {
    @Test
    fun `the pill shows only for a PC that offers the magnifier`() {
        assertEquals(MagnifierPill.Shown.Hidden, MagnifierPill.shown(offered = false, refused = false))
        // A PC that stopped offering it (another app version): hidden, whatever it said before.
        assertEquals(MagnifierPill.Shown.Hidden, MagnifierPill.shown(offered = false, refused = true))
        assertEquals(MagnifierPill.Shown.Controls, MagnifierPill.shown(offered = true, refused = false))
    }

    @Test
    fun `a PC that can't zoom right now says so instead of its buttons`() {
        assertEquals(MagnifierPill.Shown.Unavailable, MagnifierPill.shown(offered = true, refused = true))
        assertTrue(MagnifierPill.refuses(Core.RemoteAccess.Unsupported))
        // Remote input off, or the PC gone, is the remote's usual message, not "can't zoom".
        assertFalse(MagnifierPill.refuses(Core.RemoteAccess.Denied))
        assertFalse(MagnifierPill.refuses(Core.RemoteAccess.Offline))
        assertFalse(MagnifierPill.refuses(Core.RemoteAccess.Allowed))
    }

    @Test
    fun `the steps are the ones the PC takes, zoom out first`() {
        assertEquals(listOf("out", "off", "in"), MagnifierPill.steps)
        assertEquals("input.magnifier", MagnifierPill.FEATURE)
    }
}
