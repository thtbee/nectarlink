// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.app.Application
import android.content.Context
import app.nectarlink.android.ui.remote.ScreenAction
import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import app.nectarlink.android.ui.remote.ScreenControls
import app.nectarlink.android.ui.remote.asSaved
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

/** What's kept on the phone, what an older version left there, and what a settings file carries. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PagesStoreTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val store = PagesStore(context)
    private val prefs = context.getSharedPreferences(PagesStore.PREFS, Context.MODE_PRIVATE)
    private val old = context.getSharedPreferences("pc_viewer", Context.MODE_PRIVATE)

    private val changed = ScreenControls(
        normal = ScreenControls.Normal(actions = listOf(Builtin.Escape, ScreenAction.Deck("8f1c"), Builtin.Keyboard), touchpadVisible = false),
        fullscreen = ScreenControls.Fullscreen(leftActions = listOf(Builtin.Copy), rightActions = emptyList()),
    )
    private val plain = changed.copy(normal = changed.normal.copy(actions = listOf(Builtin.Escape, Builtin.Keyboard)))

    /** [pc] had [controls] when the app was updated. */
    private fun had(pc: String, controls: ScreenControls) = old.edit().putString("pc_screen_controls_$pc", controls.asSaved()).commit()

    private fun names(row: ButtonRow) = row.buttons.map { (it.act as? Act.Named)?.id ?: (it.act as Act.Deck).tile }

    @Test
    fun `nothing changed shows the standard pages and saves nothing`() {
        assertEquals(PageKinds.standard(), store.load(setOf("a", "b")))
        assertFalse(store.changed)
        assertTrue(prefs.all.isEmpty())
    }

    @Test
    fun `each PC keeps the Screen buttons it had where they differ, and the old ones stay on the phone`() {
        had("a", changed)
        val before = old.all.toMap()
        val pages = store.load(setOf("a", "b"))
        val screen = checkNotNull(pages.on("a").page("screen")?.screen)
        assertEquals(listOf("escape", "8f1c", "keyboard", "send_clipboard"), names(screen.bar))
        assertEquals(Act.Deck("a", "8f1c"), screen.bar.buttons[1].act)
        assertEquals(listOf("copy"), names(screen.left))
        assertEquals(emptyList<String>(), names(screen.right))
        assertEquals("what the bar's menu had before", setOf("right_click", "task_view", "monitor", "quality"), screen.inMenu.toSet())
        assertFalse(screen.touchpad)
        assertEquals(PageKinds.screen(), pages.on("b").page("screen")?.screen)

        // Saved with a change, and still there for an older version that's installed again.
        store.save(pages.copy(first = OpensFirst.Page("slides")))
        assertEquals(before, old.all)
        assertEquals(screen, PagesStore(context).load(setOf("a", "b")).on("a").page("screen")?.screen)
    }

    @Test
    fun `the same on every PC, they're everyone's`() {
        for (pc in listOf("a", "b")) had(pc, plain)
        val pages = store.load(setOf("a", "b"))
        assertTrue(pages.screens.isEmpty())
        assertEquals(listOf("escape", "keyboard", "send_clipboard"), names(checkNotNull(pages.on("new").page("screen")?.screen).bar))
        // A Deck button is one PC's own, so with one they stay apart.
        for (pc in listOf("a", "b")) had(pc, changed)
        assertEquals(setOf("a", "b"), store.load(setOf("a", "b")).screens.keys)
    }

    @Test
    fun `untouched controls come over as the standard ones`() {
        assertEquals(PageKinds.screen(), OldScreenControls.buttons("a", ScreenControls.Default))
        // Sides changed and the bar not: the bar showed what the sides have.
        val sides = ScreenControls(fullscreen = ScreenControls.Fullscreen(listOf(Builtin.Mode, Builtin.Undo), listOf(Builtin.LeftClick, Builtin.Copy)))
        val moved = OldScreenControls.buttons("a", sides)
        assertEquals(listOf("undo", "copy", "monitor", "send_clipboard"), names(moved.bar))
        assertEquals(listOf("touch_or_mouse", "undo"), names(moved.left))
        assertEquals(emptyList<String>(), moved.inMenu)
    }

    @Test
    fun `damaged or newer pages are kept aside, and the standard ones show`() {
        for (saved in listOf("{", PagesJson.write(PageKinds.standard()).replace("\"format\":1", "\"format\":2"))) {
            prefs.edit().putString(PagesStore.PAGES, saved).commit()
            assertEquals(PageKinds.standard(), store.load(setOf("a")))
            assertEquals(saved, prefs.getString(PagesStore.ASIDE, null))
            assertFalse(store.changed)
        }
    }

    @Test
    fun `it opens on the Touchpad until something is changed, then on the last page of that PC`() {
        val pages = PageKinds.standard()
        fun opening(all: ControlPages, changed: Boolean = true, last: String? = "slides") = PagesStore.opening(all, changed, last)
        assertEquals("touchpad", opening(pages, changed = false))
        assertEquals("slides", opening(pages))
        assertEquals("touchpad", opening(pages, last = null))
        assertEquals("touchpad", opening(pages, last = "gone"))
        assertEquals("screen", opening(pages.copy(first = OpensFirst.Page("screen"))))
        val hidden = PageListEdits.setHidden(PageListEdits.setHidden(pages, "slides", hidden = true), "touchpad", hidden = true)
        assertEquals("air_mouse", opening(hidden))
        assertEquals("air_mouse", opening(hidden, changed = false))
        store.setLastPage("a", "slides")
        assertEquals("slides", store.lastPage("a"))
        assertNull(store.lastPage("b"))
    }

    @Test
    fun `an unpaired PC leaves nothing of its own`() {
        store.save(PageKinds.standard().copy(screens = mapOf("a" to PageKinds.screen(), "b" to PageKinds.screen())))
        store.setLastPage("a", "slides")
        PagesStore.forget(context, "a")
        assertNull(store.lastPage("a"))
        assertEquals(setOf("b"), store.load(setOf("b")).screens.keys)
    }

    @Test
    fun `a settings file names no PC, and texts and steps from one come turned off`() {
        val typed = PageButton("b1", Act.Typed("Best regards"), name = "Sign")
        val steps = PageButton("b2", Act.Steps(listOf(Act.Named("copy"), Act.Named("paste"))))
        val deck = PageButton("b3", Act.Deck("SECRET", "8f1c"))
        val deckStep = PageButton("b4", Act.Steps(listOf(Act.Deck("SECRET", "8f1c"), Act.Named("copy"))))
        val mine = PageKinds.standard().let { all ->
            all.copy(
                pages = all.pages.map { page ->
                    if (page.id != "touchpad") return@map page
                    page.copy(rows = page.rows + ButtonRow(listOf(typed, steps, deck, deckStep)), volume = VolumeActs(up = deck.act))
                        .with(PadGesture.HOLD, Act.Typed("hi"))
                },
                screens = mapOf("SECRET" to PageKinds.screen()),
            )
        }
        val file = PagesJson.write(PagesFile.out(mine))
        assertFalse(file, "SECRET" in file)
        val there = PagesFile.into(checkNotNull(PagesJson.read(file)))
        val page = checkNotNull(there.page("touchpad"))
        assertEquals(listOf(typed.copy(act = Act.Typed("Best regards", off = true)), steps.copy(act = Act.Steps((steps.act as Act.Steps).steps, off = true))), page.rows.last().buttons)
        assertEquals(VolumeActs(), page.volume)
        assertEquals(listOf("Sign", null, null), PagesFile.turnedOff(there).map { it.name })
        assertEquals(Lack.TURNED_OFF, PcAbilities("a", "PC").lacks(page.rows.last().buttons[0].act, there))
        assertEquals(Order.Refused(Lack.TURNED_OFF), orderFor(page.does(PadGesture.HOLD), PcAbilities("a", "PC"), there, fromPad = true))

        // What this phone's PCs have of their own stays.
        store.save(PageKinds.standard().copy(screens = mapOf("a" to PageKinds.screen())))
        assertEquals(setOf("a"), checkNotNull(PagesJson.read(store.imported(PagesJson.write(there)))).screens.keys)
    }
}
