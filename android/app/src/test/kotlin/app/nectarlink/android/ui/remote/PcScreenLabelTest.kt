// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.core.PcDisplay
import org.junit.Assert.assertEquals
import org.junit.Test

class PcScreenLabelTest {
    private fun screen(number: UInt, name: String?) =
        PcDisplay(id = number, width = 1920u, height = 1080u, primary = false, preview = ByteArray(0), number = number, name = name)

    @Test
    fun `a screen has the number and name of the PC's own settings`() {
        val screens = listOf(screen(1u, null), screen(4u, "VDD by MTT"))
        assertEquals(4, screens.shownNumber(1))
        assertEquals("VDD by MTT · 1920 × 1080", screens[1].detail())
        assertEquals("1920 × 1080", screens[0].detail())
        assertEquals(3, screens.shownNumber(2))
    }
}
