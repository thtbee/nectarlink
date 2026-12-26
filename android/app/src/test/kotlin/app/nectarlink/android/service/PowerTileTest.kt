// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import app.nectarlink.android.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PowerTileTest {
    @Test
    fun `a tap on a running NectarLink quits it, and a tap after Quit starts it again`() {
        assertEquals(PowerTile.Tap.QUIT, PowerTile.tap(quit = false))
        assertEquals(PowerTile.Tap.START, PowerTile.tap(quit = true))
    }

    @Test
    fun `after Quit the tile is off whatever the core last said`() {
        for (online in listOf(false, true)) {
            val look = PowerTile.look(quit = true, online = online)
            assertFalse(look.active)
            assertEquals(R.string.power_tile_off, look.subtitle)
            assertEquals(R.string.power_tile_state_off, look.state)
        }
    }

    @Test
    fun `running, the tile is on and says whether a PC is connected`() {
        val idle = PowerTile.look(quit = false, online = false)
        assertTrue(idle.active)
        assertEquals(R.string.power_tile_on, idle.subtitle)
        assertEquals(R.string.power_tile_state_on, idle.state)

        val connected = PowerTile.look(quit = false, online = true)
        assertTrue(connected.active)
        assertEquals(R.string.power_tile_connected, connected.subtitle)
        assertEquals(R.string.power_tile_state_on, connected.state)
    }
}
