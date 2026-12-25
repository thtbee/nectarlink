// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class WaitingUpdatesTest {
    @Test
    fun aNewerUpdateTakesThePlaceOfTheOneThatWaits() {
        val updates = WaitingUpdates<String>()
        val download = updates.add("download", "10 %")!!
        val chat = updates.add("chat", "hi")!!
        assertNull(updates.add("download", "20 %"))
        assertNull(updates.add("download", "30 %"))
        assertEquals("30 %", download.take())
        assertEquals("hi", chat.take())
        // Sent: the next one waits on its own.
        assertNotNull(updates.add("download", "40 %"))
    }

    @Test
    fun stepsAddUp() {
        val scrolls = WaitingUpdates<Int> { a, b -> a + b }
        val place = scrolls.add("pc", 1)!!
        scrolls.add("pc", 2)
        scrolls.add("pc", 3)
        assertEquals(6, place.take())
    }

    @Test
    fun anUpdateAfterARemovalGoesAfterIt() {
        val updates = WaitingUpdates<String>()
        val before = updates.add("chat", "first")!!
        updates.settle("chat")
        val after = updates.add("chat", "second")!!
        assertEquals("first", before.take())
        // Taking the one before leaves the one after it waiting.
        assertNull(updates.add("chat", "third"))
        assertEquals("third", after.take())
        updates.add("chat", "fourth")
        updates.settle()
        assertNotNull(updates.add("chat", "fifth"))
    }
}
