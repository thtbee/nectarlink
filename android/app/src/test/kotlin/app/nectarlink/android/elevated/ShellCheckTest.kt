// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class ShellCheckTest {
    private val word = "ab".repeat(32)
    private val ran = mutableListOf<String>()
    private val places = mutableMapOf<ShellCheck.Place, String>()

    /** A phone whose shell may write only [open]. */
    private fun phone(vararg open: ShellCheck.Place) = ShellCheck(
        run = { command ->
            ran += command
            if (command.contains("> ${ShellCheck.FILE}") && ShellCheck.Place.FILE in open) places[ShellCheck.Place.FILE] = "$word\n"
            if (command.contains("setprop ") && ShellCheck.Place.PROPERTY in open) places[ShellCheck.Place.PROPERTY] = "$word\n"
            if (command.contains("settings put ") && ShellCheck.Place.SETTING in open) places[ShellCheck.Place.SETTING] = word
        },
        read = { places[it] },
        sleep = {},
    )

    @Test
    fun onePlaceIsEnough() {
        for (place in ShellCheck.Place.entries) {
            places.clear()
            assertEquals(place, phone(place).passes(word))
        }
    }

    @Test
    fun settingsAreLeftAloneWhenAnotherPlaceShowsIt() {
        assertEquals(ShellCheck.Place.PROPERTY, phone(ShellCheck.Place.PROPERTY).passes(word))
        assertFalse(ran.any { it.contains("settings") })
    }

    @Test
    fun whatIsLeftFromBeforeOrFromSomethingElseDoesntCount() {
        ShellCheck.Place.entries.forEach { places[it] = "cd".repeat(32) }
        assertNull(phone().passes(word))
    }

    @Test
    fun aConnectionThatFailsIsNotTheShell() {
        assertNull(ShellCheck(run = { throw IOException("closed") }, read = { throw SecurityException("not allowed") }, sleep = {}).passes(word))
    }

    @Test
    fun theWordIsNewEachTime() {
        val words = List(2) {
            ran.clear()
            phone().passes()
            Regex("echo ([0-9a-f]{64}) ").find(ran.first())!!.groupValues[1]
        }
        assertTrue(words[0] != words[1])
    }
}
