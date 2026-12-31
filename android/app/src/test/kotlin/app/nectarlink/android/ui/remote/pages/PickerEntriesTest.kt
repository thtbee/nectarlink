// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.app.Application
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import app.nectarlink.core.DeckTile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What the picker offers and finds, what things are called, and where a dragged button lands. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PickerEntriesTest {
    private val resources = RuntimeEnvironment.getApplication().resources
    private val pages = PageKinds.standard()
    private val windows = PcAbilities("pc", "Desk PC", gestures = true)
    private val mac = PcAbilities("mac", "Mac", mac = true)

    private fun names(pc: PcAbilities) = ActNames(resources, pc, pages)

    private fun entries(pc: PcAbilities = windows, page: String = "touchpad", into: PickInto = PickInto.NewButton, asStep: Boolean = false) =
        PickerEntries(resources, names(pc), pc, pages, checkNotNull(pages.page(page)), into, asStep)

    private fun found(query: String, entries: PickerEntries = entries()) = entries.search(query).map { it.act }

    private fun named(id: String) = Act.Named(id)

    @Test
    fun `things are found by plain words, by their keys and by another word for them`() {
        assertEquals(named("refresh"), found("f5").first())
        assertEquals(named("refresh"), found("Reload").first())
        assertEquals(named("close_window"), found("alt+f4").single())
        assertEquals(named("close_window"), found("quit").single())
        assertEquals("on a Mac by its keys", named("close_window"), found("command w", entries(mac)).first { it == named("close_window") })
        assertTrue(named("screenshot") in found("print screen") && named("print_screen") in found("print screen"))
        assertEquals("in any order, accents or not", setOf(named("copy")), found("cópy").toSet())
        assertTrue(found("zzz").isEmpty() && found("  ").isEmpty())
    }

    @Test
    fun `only what makes sense is offered`() {
        fun all(entries: PickerEntries) = ActionGroup.entries.flatMap(entries::of).map { it.act }
        val touchpad = all(entries())
        assertFalse(named("keep_aiming") in touchpad || named("monitor") in touchpad || named("nothing") in touchpad)
        assertTrue(Act.GoTo("slides") in touchpad)
        assertFalse("not to where you are", Act.GoTo("touchpad") in touchpad)
        assertTrue(named("monitor") in all(entries(page = "screen")))
        assertTrue(named("nothing") in all(entries(into = PickInto.Gesture(PadGesture.TAP_3))))
        val steps = all(entries(asStep = true))
        assertTrue("a step goes to the PC", steps.none { it is Act.GoTo || Actions.of(it)?.does is Does.Waits || Actions.of(it)?.does is Does.OnPhone })
    }

    @Test
    fun `Deck's buttons are there but for the ones an older PC can't press from here`() {
        val tiles = listOf(
            DeckTile("8f1c", "Record", "bolt", "amber", "shortcut", image = null),
            DeckTile("tile_3", "Old", "bolt", "amber", "shortcut", image = null),
            DeckTile("pad", "Touchpad", "touchpad", "blue", "touchpad", image = null),
        ).associateBy { it.id }
        val entries = entries(windows.copy(deck = tiles))
        assertEquals(listOf(Act.Deck("pc", "8f1c")), entries.deck.map { it.act })
        assertEquals("Record", entries.deck.single().title)
        assertTrue(entries.deckNeedsUpdate)
        assertEquals(listOf(Act.Deck("pc", "8f1c")), found("record", entries))
    }

    @Test
    fun `each PC's keys go by its own names`() {
        val close = named("close_window")
        assertEquals("Alt+F4", names(windows).line(close))
        assertEquals("Command+W", names(mac).line(close))
        assertEquals("Mission Control", names(mac).title(named("task_view")))
        assertEquals("Ctrl+Shift+T", names(windows).keys(Chord.of("shift+ctrl+t")))
        assertEquals("a key says its name once", "", names(windows).line(Act.Combo(Chord.of("f5"))))
        assertEquals("Needs a newer NectarLink on Desk PC", names(windows).line(named("insert")))
        assertEquals("“A text that's too long t…”", names(windows).title(Act.Typed("A text that's too long to show on a button")))
        assertEquals("2 steps", names(windows).title(Act.Steps(listOf(named("copy"), named("paste")))))
        assertEquals("Copy, Paste", names(windows).line(Act.Steps(listOf(named("copy"), named("paste")))))
        // Every action has a name that fits what it says it is.
        for (action in Actions.all) assertTrue(action.id, names(windows).onButton(PageButton("b", named(action.id))).isNotBlank())
    }

    @Test
    fun `a button lands before or after the one it's dropped on, by the half and the way the row runs`() {
        val places = mapOf("a" to Rect(0f, 0f, 100f, 40f), "b" to Rect(110f, 0f, 210f, 40f))
        assertEquals(DropSpot("a", after = false), dropSpot(Offset(20f, 20f), places) { Runs.RIGHT })
        assertEquals(DropSpot("b", after = true), dropSpot(Offset(200f, 20f), places) { Runs.RIGHT })
        assertEquals(DropSpot("b", after = false), dropSpot(Offset(200f, 20f), places) { Runs.LEFT })
        assertEquals(DropSpot("a", after = true), dropSpot(Offset(20f, 30f), places) { Runs.DOWN })
        assertNull(dropSpot(Offset(105f, 20f), places) { Runs.RIGHT })
    }
}
