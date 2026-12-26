// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import java.time.LocalDateTime
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The Desk clock's to-do list (#1470): what ticking, sorting, deleting and clearing do to it. */
class DeskTaskRulesTest {
    private val zone = ZoneId.of("Europe/Berlin")

    private fun task(id: String, done: Boolean = false, at: Long? = null) = DeskTask(id, "text $id", done, if (done) at ?: 1L else null)

    private fun at(text: String) = LocalDateTime.parse(text).atZone(zone).toInstant().toEpochMilli()

    private fun List<DeskTask>.ids() = joinToString("") { it.id }

    private val list = listOf(task("a"), task("b"), task("c"))

    @Test
    fun textBecomesOneShortLine() {
        assertEquals("Call the dentist", DeskTaskRules.clean("  Call\n the\t\u0000dentist "))
        assertEquals("", DeskTaskRules.clean(" \n "))
        assertEquals(DeskTaskRules.MAX_TEXT, DeskTaskRules.clean("x".repeat(500)).length)
        // An emoji on the edge goes whole.
        val cut = DeskTaskRules.clean("x".repeat(DeskTaskRules.MAX_TEXT - 1) + "\uD83D\uDE00")
        assertFalse(cut.last().isSurrogate())
    }

    @Test
    fun doneTasksComeLastTheNewestFirst() {
        val tasks = listOf(task("a", done = true, at = 10), task("b"), task("c", done = true, at = 20), task("d"))
        assertEquals("bdca", DeskTaskRules.ordered(tasks).ids())
    }

    @Test
    fun tickingKeepsThePlaceSoUntickingPutsItBack() {
        val ticked = DeskTaskRules.toggled(list, "a", now = 5, zone)
        assertTrue(ticked[0].done)
        assertEquals(5L, ticked[0].doneAt)
        assertEquals("bca", DeskTaskRules.ordered(ticked).ids())
        assertEquals(list, DeskTaskRules.toggled(ticked, "a", now = 9, zone))
        assertEquals(list, DeskTaskRules.toggled(list, "gone", now = 9, zone))
    }

    @Test
    fun movingGoesAmongTheOpenOnesAndStopsAtTheEnds() {
        val tasks = listOf(task("a"), task("x", done = true), task("b"), task("c"))
        assertEquals("bacx", DeskTaskRules.moved(tasks, "a", 1).ids())
        assertEquals("cabx", DeskTaskRules.moved(tasks, "c", -9).ids())
        assertSame(tasks, DeskTaskRules.moved(tasks, "a", -1))
        assertSame(tasks, DeskTaskRules.moved(tasks, "x", -1))
        // A task added meanwhile isn't lost to a drag that didn't know it.
        assertEquals("cabx", DeskTaskRules.reordered(tasks, listOf("c", "a")).ids())
    }

    @Test
    fun editingKeepsTheOldTextOverNothing() {
        assertEquals("new", DeskTaskRules.edited(list, "b", " new ", null, false)[1].text)
        assertEquals(list, DeskTaskRules.edited(list, "b", "  ", null, false))
    }

    @Test
    fun undoPutsTasksBackWhereTheyWere() {
        val gone = DeskTaskRules.removed(list) { it.id != "b" }
        assertEquals("abc", DeskTaskRules.restored(listOf(task("b")), gone).ids())
        // The list got shorter, or has one again: nothing doubles or breaks.
        assertEquals("ac", DeskTaskRules.restored(emptyList(), gone).ids())
        assertEquals("abc", DeskTaskRules.restored(list, gone).ids())
    }

    @Test
    fun theDailyClearTakesWhatWasDoneBeforeFourInTheMorning() {
        val tasks = listOf(
            task("a"),
            task("b", done = true, at = at("2026-12-21T23:00")),
            task("c", done = true, at = at("2026-12-22T03:30")),
            task("d", done = true, at = at("2026-12-22T08:00")),
        )
        assertEquals("ad", DeskTaskRules.clearedDaily(tasks, at("2026-12-22T09:00"), zone).ids())
        // Still up at half past three: last evening's stay until four.
        assertSame(tasks, DeskTaskRules.clearedDaily(tasks, at("2026-12-22T03:45"), zone))
    }

    @Test
    fun aTaskNeverPrintsWhatItSays() {
        assertFalse(DeskTask("id", "Therapy at 3").toString().contains("Therapy"))
        assertFalse(listOf(RemovedTask(0, DeskTask("id", "Therapy at 3"))).toString().contains("Therapy"))
        assertNull(DeskTask("id", "x").doneAt)
    }
}
