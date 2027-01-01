// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import app.nectarlink.android.R
import app.nectarlink.android.core.CoreStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PowerTileTest {
    @Test
    fun `a tap on a running NectarLink quits it, and a tap after Quit starts it again`() {
        assertEquals(PowerTile.Tap.QUIT, PowerTile.tap(on = true))
        assertEquals(PowerTile.Tap.START, PowerTile.tap(on = false))
    }

    @Test
    fun `it's on while the core runs or is about to`() {
        val ready = CoreStatus.Ready("phone")
        assertTrue(PowerTile.isOn(quit = false, core = ready, startsItself = true))
        assertTrue(PowerTile.isOn(quit = false, core = ready, startsItself = false))
        assertTrue(PowerTile.isOn(quit = false, core = CoreStatus.Starting, startsItself = true))
        assertTrue(PowerTile.isOn(quit = false, core = null, startsItself = true))
    }

    @Test
    fun `it's off when nothing runs, quit or not`() {
        // Run in the background off with the app closed, or USB only without a cable: a stopped core says Starting.
        assertFalse(PowerTile.isOn(quit = false, core = CoreStatus.Starting, startsItself = false))
        assertFalse(PowerTile.isOn(quit = false, core = null, startsItself = false))
        assertFalse(PowerTile.isOn(quit = false, core = CoreStatus.Failed("no library"), startsItself = true))
        assertFalse(PowerTile.isOn(quit = true, core = CoreStatus.Ready("phone"), startsItself = false))
    }

    @Test
    fun `after Quit the tile is off whatever the core last said`() {
        for (online in listOf(false, true)) {
            val look = PowerTile.look(on = false, online = online)
            assertFalse(look.active)
            assertEquals(R.string.power_tile_off, look.subtitle)
            assertEquals(R.string.power_tile_state_off, look.state)
        }
    }

    @Test
    fun `running, the tile is on and says whether a PC is connected`() {
        val idle = PowerTile.look(on = true, online = false)
        assertTrue(idle.active)
        assertEquals(R.string.power_tile_on, idle.subtitle)
        assertEquals(R.string.power_tile_state_on, idle.state)

        val connected = PowerTile.look(on = true, online = true)
        assertTrue(connected.active)
        assertEquals(R.string.power_tile_connected, connected.subtitle)
        assertEquals(R.string.power_tile_state_on, connected.state)
    }
}
