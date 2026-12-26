// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.CloneNames.Clone
import org.junit.Assert.assertEquals
import org.junit.Test

/** An app's clones, told apart by the name given on the phone or a number (#1513). */
class CloneNamesTest {
    private val labels = mapOf("com.chat" to setOf("Chat"), "com.maps" to setOf("Maps", "Timeline"))

    private fun numbers(vararg clones: Clone) = CloneNames.numbers(clones.toList()) { labels[it].orEmpty() }

    @Test
    fun clonesCountFromTwoInTheOrderOfTheirUsers() {
        val third = Clone("com.chat", 999, "Chat")
        val first = Clone("com.chat", 10, "Chat")
        val second = Clone("com.chat", 11, "Chat")
        assertEquals(mapOf(first to 2, second to 3, third to 4), numbers(third, first, second))
    }

    @Test
    fun eachAppCountsItsOwn() {
        val chat = Clone("com.chat", 11, "Chat")
        val maps = Clone("com.maps", 10, "Maps")
        assertEquals(mapOf(chat to 2, maps to 2), numbers(chat, maps))
    }

    @Test
    fun aNameGivenOnThePhoneStays() {
        val named = Clone("com.chat", 10, "Chat for work")
        val plain = Clone("com.chat", 11, "Chat")
        // The other keeps its place in the count.
        assertEquals(mapOf(named to null, plain to 3), numbers(named, plain))
    }

    @Test
    fun anotherLauncherEntryOfTheAppIsNotAGivenName() {
        val clone = Clone("com.maps", 10, "Timeline")
        assertEquals(mapOf(clone to 2), numbers(clone))
    }

    @Test
    fun withoutANameToCompareItIsNumbered() {
        val onlyCloned = Clone("com.other", 10, "Other")
        val blank = Clone("com.chat", 10, "")
        assertEquals(mapOf(onlyCloned to 2, blank to 2), numbers(onlyCloned, blank))
    }
}
