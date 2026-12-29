// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What presses send, to each kind of PC, and that nothing stays down that shouldn't. */
@OptIn(ExperimentalCoroutinesApi::class)
class PressesTest {
    private val windows017 = PcAbilities("pc", "Desk PC", gestures = true)
    private val windowsNew = windows017.copy(holds = true)
    private val mac018 = PcAbilities("mac", "Mac", mac = true)
    private val macNew = mac018.copy(holds = true)
    private val everyPc = listOf(windows017, windowsNew, mac018, macNew)
    private var pages = PageKinds.standard()

    private fun named(id: String) = Act.Named(id)
    private fun combo(keys: String) = Act.Combo(Chord.of(keys))
    private fun order(act: Act, pc: PcAbilities, waiting: Set<Mod> = emptySet(), fromPad: Boolean = false) =
        orderFor(act, pc, pages, waiting, fromPad)

    /** Writes down what a PC would get. */
    private inner class Line : PressLine {
        val got = mutableListOf<String>()
        var answer: Boolean? = true
        override fun send(order: Order.ToPc, done: (Boolean) -> Unit) {
            got += if (order is Order.Key) "key ${(order.mods + order.key).joinToString("+")}" else order.toString()
            answer?.let(done)
        }
        override fun deck(tile: String, done: (Boolean) -> Unit) {
            got += "deck $tile"
            answer?.let(done)
        }
        override fun goTo(page: String) { got += "page $page" }
        override fun onPhone(what: PhoneAction) { got += "phone $what" }
        override fun refused(why: Lack) { got += "refused $why" }
        override fun hold(held: Held) { got += "hold ${held.keys.joinToString("+")}|${held.buttons.joinToString("+")}" }
        override fun mouseButton(button: String, down: Boolean) { got += "$button ${if (down) "down" else "up"}" }
        fun take(): List<String> = got.toList().also { got.clear() }
    }

    private fun button(act: Act, press: Press = Press.ONCE, id: String = act.toString()) = PageButton(id, act, press = press)

    private fun presses(scope: TestScope, line: Line, pc: () -> PcAbilities) = Presses(line, scope.backgroundScope, pc) { pages }

    // ---- What goes to which PC ----

    @Test
    fun `the same action is each PC's own keys`() {
        assertEquals(Order.Key("f4", listOf("alt")), order(named("close_window"), windows017))
        assertEquals("the Mac's Command is ctrl on the wire", Order.Key("w", listOf("ctrl")), order(named("close_window"), mac018))
        assertEquals(Order.Key("f5"), order(named("refresh"), windows017))
        assertEquals(Order.Key("copy"), order(named("copy"), mac018))
        assertEquals(Order.Key("task_view"), order(named("task_view"), windows017))
        assertEquals("the pad does it as the PC's touchpad would", Order.Gesture("task_view"), order(named("task_view"), windows017, fromPad = true))
        assertEquals("a Mac gets the shortcut", Order.Key("task_view"), order(named("task_view"), mac018, fromPad = true))
        assertEquals(Order.Gesture("zoom_in"), order(named("zoom_in"), windows017))
        assertEquals(Order.Key("=", listOf("ctrl")), order(named("zoom_in"), macNew))
        assertEquals(Order.Media("media_next"), order(named("next_track"), windows017))
        assertEquals(Order.Key("media_next"), order(named("next_track"), macNew))
    }

    /** GNOME 46 to 49: Win+S is its quick settings, Win+N the newest notification, and Win+Shift+S and Ctrl+Win with an arrow nothing. */
    @Test
    fun `Linux does what its desktops have their own keys for in its own way`() {
        val linux = windowsNew.copy(linux = true)
        for (id in listOf("search", "notifications", "desktop_next", "desktop_previous")) {
            assertEquals(Order.Gesture(id), order(named(id), linux))
            assertTrue("$id on Windows", order(named(id), windowsNew) is Order.Key)
            assertTrue("$id with only wtype there", order(named(id), linux.copy(holds = false)) is Order.Key)
            assertNull("$id has no keys to hold here", heldFor(named(id), linux))
            assertFalse(canBeHeldOn(Board.ROWS, named(id), linux))
        }
        assertEquals("the PC knows which", Order.Key("task_view"), order(named("task_view"), linux))
        assertEquals(Order.Key("print_screen"), order(named("screenshot"), linux))
        assertEquals("one from before Print Screen came", Order.Key("s", listOf("win", "shift")), order(named("screenshot"), linux.copy(holds = false)))
        assertEquals("a combination somebody made is theirs", Order.Key("s", listOf("win")), order(combo("win+s"), linux))
    }

    @Test
    fun `on the picture only what its pointer doesn't do itself can be held`() {
        for (id in listOf("left_click", "right_click", "task_view")) {
            assertTrue(id, canBeHeldOn(Board.ROWS, named(id), windowsNew))
            assertFalse(id, canBeHeldOn(Board.BAR, named(id), windowsNew) || canBeHeldOn(Board.SIDES, named(id), windowsNew))
        }
        assertTrue(canBeHeldOn(Board.BAR, named("shift"), windowsNew) && canBeHeldOn(Board.SIDES, combo("ctrl+k"), windowsNew))
        assertFalse(canBeHeldOn(Board.ROWS, named("keyboard"), windowsNew))
    }

    @Test
    fun `a letter alone is typed on an older PC and is a key on a newer one`() {
        assertEquals(Order.Text("j"), order(combo("j"), windows017))
        assertEquals(Order.Key("j"), order(combo("j"), windowsNew))
        assertEquals("with Ctrl tapped before it, it's a shortcut", Order.Key("j", listOf("ctrl")), order(combo("j"), windows017, waiting = setOf(Mod.CTRL)))
        assertEquals(Order.Text("["), order(combo("["), windows017))
        assertEquals(Order.Refused(Lack.NEWER_PC), order(combo("["), windows017, waiting = setOf(Mod.CTRL)))
        assertEquals(Order.Key("space", listOf("shift")), order(named("space"), windows017, waiting = setOf(Mod.SHIFT)))
    }

    /** An older PC refuses a key it doesn't know, which the phone would show as the PC being away. */
    @Test
    fun `nothing an older PC doesn't know is ever sent to it`() {
        val known = Keys.named + ('a'..'z').map { "$it" } + ('0'..'9').map { "$it" } +
            listOf("copy", "paste", "cut", "undo", "select_all", "task_view", "lock")
        val acts = Actions.all.map { named(it.id) } +
            (Keys.named + Keys.newer + ('a'..'z').map { "$it" } + ('0'..'9').map { "$it" } + Keys.SIGNS.map { "$it" }).flatMap { key ->
                Mod.entries.map { Act.Combo(Chord(key, setOf(it))) } + Act.Combo(Chord(key))
            }
        for (pc in listOf(windows017, mac018, windows017.copy(gestures = false))) {
            for (act in acts) for (waiting in listOf(emptySet(), setOf(Mod.CTRL))) for (fromPad in listOf(true, false)) {
                val order = order(act, pc, waiting, fromPad)
                if (order !is Order.Key) continue
                assertTrue("$order from $act", order.key in known)
                if (order.key.length == 1) assertTrue("$order from $act", order.mods.isNotEmpty())
            }
        }
        // And everything works on a newer one, apart from what a Mac has no word for.
        for (act in acts) assertNull("$act", windowsNew.lacks(act, pages))
        assertEquals(listOf("notifications"), Actions.all.filter { macNew.lacks(named(it.id), pages) != null }.map { it.id })
    }

    @Test
    fun `a Deck button and a page are only there while they are`() {
        val deck = Act.Deck("pc", "8f1c")
        assertNull("not known yet", windows017.lacks(deck, pages))
        assertEquals(Lack.TILE_GONE, windows017.copy(deck = emptyMap()).lacks(deck, pages))
        assertEquals(Lack.OTHER_PC, mac018.lacks(deck, pages))
        assertNull(windows017.lacks(Act.GoTo("slides"), pages))
        assertEquals(Lack.PAGE_GONE, windows017.lacks(Act.GoTo("own_1"), pages))
        assertEquals("one step that can't is enough", Lack.NEWER_PC, windows017.lacks(Act.Steps(listOf(named("copy"), named("insert"))), pages))
    }

    // ---- Pressing ----

    @Test
    fun `Ctrl waits for the next key and is used up by it, but not by Copy`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windows017 }
        presses.tapped(button(named("ctrl")))
        presses.tapped(button(named("shift")))
        assertEquals(setOf(Mod.CTRL, Mod.SHIFT), presses.waiting)
        presses.tapped(button(named("copy")))
        assertEquals(setOf(Mod.CTRL, Mod.SHIFT), presses.waiting)
        presses.tapped(button(named("left")))
        assertEquals(listOf("key copy", "key ctrl+shift+left"), line.take())
        assertTrue(presses.waiting.isEmpty())
        presses.tapped(button(named("ctrl")))
        presses.tapped(button(named("ctrl")))
        assertTrue("tapped again, it doesn't wait", presses.waiting.isEmpty())
        assertTrue(line.take().isEmpty())
    }

    @Test
    fun `arrows repeat while held, and stop with the finger`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windows017 }
        val left = button(named("left"))
        for (id in listOf("left", "backspace", "delete", "page_up", "volume_up")) assertTrue(id, Presses.repeatsWhileHeld(button(named(id))))
        assertFalse(Presses.repeatsWhileHeld(button(named("copy"))))
        presses.pressed(left)
        advanceTimeBy(399)
        assertTrue("until then it's a tap", line.take().isEmpty() && presses.repeated == null)
        advanceTimeBy(1 + 90 * 3)
        assertEquals(3, line.take().size)
        assertEquals("lifting the finger isn't a tap then", left.id, presses.repeated)
        presses.released(left)
        advanceTimeBy(5_000)
        assertTrue(line.take().isEmpty())
    }

    @Test
    fun `held keys go over whole, on every change and every 100 ms`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windowsNew }
        val shift = button(named("shift"), Press.HELD)
        val save = button(named("save"), Press.STAYS)
        presses.pressed(shift)
        assertEquals(listOf("hold shift|"), line.take())
        advanceTimeBy(201)
        assertEquals(listOf("hold shift|", "hold shift|"), line.take())
        presses.tapped(save)
        assertEquals(listOf("hold shift+ctrl+s|"), line.take())
        assertEquals(setOf(shift.id, save.id), presses.down)
        presses.released(shift)
        assertEquals(listOf("hold ctrl+s|"), line.take())
        presses.tapped(save)
        assertEquals(listOf("hold |"), line.take())
        advanceTimeBy(1_000)
        assertTrue("quiet once nothing is down", line.take().isEmpty())
        assertTrue(presses.down.isEmpty())
    }

    /** Another page, editing, leaving, focus loss and a lost link all call [Presses.letGo]. */
    @Test
    fun `letting go lets go of everything, and nothing comes back`() = runTest {
        for (pc in everyPc) {
            val line = Line()
            val presses = presses(this, line) { pc }
            val stays = button(named("left_click"), Press.STAYS)
            presses.tapped(stays)
            presses.pressed(button(named("shift"), Press.HELD))
            presses.pressed(button(named("left")))
            presses.letGo()
            val last = line.take().last { it.startsWith("hold") || it.startsWith("left") }
            assertEquals(if (pc.holds) "hold |" else "left up", last)
            advanceTimeBy(5_000)
            assertTrue(line.take().isEmpty())
            assertTrue(presses.down.isEmpty() && presses.waiting.isEmpty())
            // The finger comes up after it: nothing more.
            presses.released(stays)
            presses.letGo()
            assertTrue(line.take().isEmpty())
        }
    }

    @Test
    fun `on an older PC held keys repeat, stays on presses once, and mouse buttons stay down`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windows017 }
        val up = button(named("up"), Press.HELD)
        presses.pressed(up)
        advanceTimeBy(241)
        presses.released(up)
        assertEquals(listOf("key up", "key up", "key up"), line.take())
        presses.tapped(button(named("save"), Press.STAYS))
        assertEquals(listOf("key ctrl+s"), line.take())
        assertTrue(presses.down.isEmpty())
        presses.pressed(button(named("shift"), Press.HELD))
        assertEquals(setOf(Mod.SHIFT), presses.waiting)
        val click = button(named("right_click"), Press.HELD)
        presses.pressed(click)
        advanceTimeBy(1_000)
        presses.released(click)
        assertEquals("never a hold it doesn't know", listOf("right down", "right up"), line.take())
    }

    @Test
    fun `one set to stay down is pressed once where only the desktop knows its keys`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windowsNew.copy(linux = true) }
        val search = button(named("search"), Press.HELD)
        presses.pressed(search)
        advanceTimeBy(1_000)
        presses.released(search)
        presses.tapped(button(named("search"), Press.STAYS))
        assertEquals(List(2) { "Gesture(name=search)" }, line.take())
        assertTrue(presses.down.isEmpty())
    }

    @Test
    fun `no more than eight keys and three buttons are down`() = runTest {
        val line = Line()
        val held = HeldKeys(line, { true }, backgroundScope)
        repeat(12) { held.press("k$it", Held(keys = listOf("f${it + 1}"), buttons = listOf("left", "middle", "right"))) }
        val (keys, buttons) = line.take().last().removePrefix("hold ").split('|')
        assertEquals((1..8).map { "f$it" }, keys.split('+'))
        assertEquals(listOf("left", "middle", "right"), buttons.split('+'))
        // The same key from two buttons comes up with the last of them.
        held.letGo()
        held.press("a", Held(keys = listOf("shift")))
        held.press("b", Held(keys = listOf("shift", "tab")))
        held.release("b")
        assertEquals("hold shift|", line.take().last())
        held.letGo()
    }

    @Test
    fun `what a PC can't do is said and not sent, also while held`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windows017 }
        presses.tapped(button(named("insert")))
        presses.pressed(button(named("insert"), Press.HELD))
        advanceTimeBy(2_000)
        assertEquals(listOf("refused NEWER_PC", "refused NEWER_PC"), line.take())
    }

    @Test
    fun `each step waits for the one before, and one that fails ends it`() = runTest {
        val line = Line()
        val presses = presses(this, line) { windows017 }
        val steps = button(Act.Steps(listOf(named("copy"), Act.Deck("pc", "8f1c"), Act.Typed("hi"))))
        presses.tapped(steps)
        runCurrent()
        assertEquals(listOf("key copy", "deck 8f1c", "Text(2 characters)"), line.take())
        line.answer = false
        presses.tapped(steps)
        runCurrent()
        assertEquals(listOf("key copy"), line.take())
        // No answer: it gives up, and doesn't go on later.
        line.answer = null
        presses.tapped(steps)
        advanceTimeBy(60_000)
        assertEquals(listOf("key copy"), line.take())
    }

    @Test
    fun `everything that can be held says what goes down`() {
        for (action in Actions.all) {
            val held = heldFor(named(action.id), windowsNew)
            when (action.does) {
                is Does.Keys, is Does.Waits, is Does.MouseButton -> assertTrue(action.id, held != null)
                is Does.Shortcut -> assertEquals(action.id, action.id != "lock", held != null)
                else -> assertNull(action.id, held)
            }
            held?.keys?.forEach { key -> assertTrue("$key of ${action.id}", Keys.isKey(key) || Mod.of(key) != null) }
        }
        assertEquals(Held(keys = listOf("ctrl", "c")), heldFor(named("copy"), windowsNew))
        assertEquals(Held(keys = listOf("ctrl", "[")), heldFor(combo("ctrl+["), windowsNew))
    }
}
