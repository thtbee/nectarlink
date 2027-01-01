// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.PcBacklight
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PcBacklightListsTest {
    private val lists = PcBacklightLists()

    private fun panel(level: Int) = listOf(PcBacklight("panel", "", true, level.toUByte()))

    @Test
    fun theLastListStaysWhileTheCardIsOutOfView() {
        assertTrue(lists.open("pc"))
        lists.came("pc", panel(60))
        assertTrue(lists.close("pc"))
        assertEquals("still there when the card is back", panel(60), lists.lists.value["pc"])
        assertTrue(lists.open("pc"))
        lists.came("pc", panel(30))
        assertEquals(panel(30), lists.lists.value["pc"])
    }

    @Test
    fun aListNobodyShowsIsDropped() {
        lists.came("pc", panel(60))
        assertNull(lists.lists.value["pc"])
        assertFalse("never opened", lists.close("pc"))
    }

    @Test
    fun thePcIsAskedOnceAndStopsAfterTheLastPlaceClosed() {
        assertTrue(lists.open("pc"))
        assertFalse("the sheet over the card", lists.open("pc"))
        assertFalse("the card still shows it", lists.close("pc"))
        assertTrue(lists.isOpen("pc"))
        lists.came("pc", panel(10))
        assertEquals(panel(10), lists.lists.value["pc"])
        assertTrue(lists.close("pc"))
        assertFalse(lists.isOpen("pc"))
    }

    @Test
    fun aPcThatGoesTakesOnlyItsOwnListAlong() {
        for (pc in listOf("desk", "laptop")) {
            lists.open(pc)
            lists.came(pc, panel(50))
        }
        lists.forget("desk")
        assertEquals(setOf("laptop"), lists.lists.value.keys)
        assertTrue("asked again once it's back", lists.isOpen("desk"))
        lists.forgetAll()
        assertTrue(lists.lists.value.isEmpty())
    }
}
