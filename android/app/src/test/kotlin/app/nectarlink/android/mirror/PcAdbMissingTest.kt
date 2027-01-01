// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.PcAdbAccess.Missing
import org.junit.Assert.assertEquals
import org.junit.Test

/** What the phone says to a PC that may not tap on NectarLink's own screens (#1857). */
class PcAdbMissingTest {
    private fun missing(
        debugging: Boolean = true,
        asking: Boolean = false,
        shows: Boolean? = true,
        usesAdb: Boolean? = true,
    ): Missing = PcAdbAccess.missing(debugging, asking, shows, usesAdb)

    @Test
    fun itNamesTheOneThingToDo() {
        assertEquals(Missing.CONNECTION, missing())
        assertEquals(Missing.ANSWER, missing(asking = true))
        assertEquals(Missing.PC_SETTING, missing(shows = false, usesAdb = false))
        assertEquals("an older NectarLink there", Missing.PC_UPDATE, missing(shows = false))
        assertEquals("nothing is known of it", Missing.CONNECTION, missing(shows = null, usesAdb = null))
        // Without debugging here nothing else helps, and there's nothing to wait for.
        assertEquals(Missing.DEBUGGING, missing(debugging = false, asking = true, shows = false, usesAdb = false))
    }
}
