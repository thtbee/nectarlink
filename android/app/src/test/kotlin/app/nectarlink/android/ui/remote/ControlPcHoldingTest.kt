// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.Actions
import app.nectarlink.android.ui.remote.pages.PageButton
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PagesState
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.ui.remote.pages.PcAbilities
import app.nectarlink.android.ui.remote.pages.Press
import app.nectarlink.android.ui.remote.pages.pressNote
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Keys and mouse buttons that stay down on a PC that takes `input.hold`: from the real screen through the real core. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class ControlPcHoldingTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val store = PagesStore(app)
    private var device by mutableStateOf(ControlPcScene.holding())
    private var there by mutableStateOf(true)
    private val owner = object : LifecycleOwner {
        val registry = LifecycleRegistry(this).apply { currentState = Lifecycle.State.RESUMED }
        override val lifecycle: Lifecycle get() = registry
    }
    private var focused by mutableStateOf(true)
    private val window = object : WindowInfo {
        override val isWindowFocused: Boolean get() = focused
    }

    private fun show() {
        scene.paired(device)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalLifecycleOwner provides owner, LocalWindowInfo provides window) {
                    Box(Modifier.fillMaxSize()) {
                        if (there) {
                            RemoteScreen(
                                device = device, core = scene.core, sensitivity = 1f, onBack = {}, initialMode = RemoteMode.Touchpad,
                                defaultResolution = 720, defaultFrameRate = 30,
                            )
                        }
                    }
                }
            }
        }
        compose.waitForIdle()
        scene.sent()
    }

    private fun text(id: Int, vararg args: Any) = app.getString(id, *args)
    private fun called(name: String) = (hasText(name) or hasContentDescription(name)) and hasClickAction()
    private fun button(name: String): SemanticsNodeInteraction = compose.onNode(called(name))
    private fun tap(name: String) {
        button(name).performClick()
        compose.waitForIdle()
    }

    private fun tap(id: Int) = tap(text(id))
    private fun held(id: Int) = "${text(id)}. ${text(R.string.pages_press_held)}"
    private fun stays(id: Int) = "${text(id)}. ${text(R.string.pages_press_stays)}"
    private fun sentBy(what: () -> Unit): List<String> {
        what()
        compose.waitForIdle()
        return scene.sent()
    }

    /** Fingers anywhere on the screen, several at a time. */
    private fun fingers(block: TouchInjectionScope.() -> Unit) = sentBy { compose.onRoot().performTouchInput(block) }
    private fun middleOf(name: String): Offset = button(name).fetchSemanticsNode().boundsInRoot.center

    /** Some time later. What's held is said again meanwhile, which [ControlPcScene.sent] gives once. */
    private fun later(ms: Long): List<String> {
        compose.mainClock.advanceTimeBy(ms)
        return scene.sent()
    }

    private fun tab(id: Int) {
        compose.onNode(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab) and hasText(text(id))).performClick()
        compose.waitForIdle()
    }

    /** Adds the ready page [kind] as a user does, and shows it. */
    private fun addPage(kind: Int) {
        tap(R.string.pages_edit)
        tap(R.string.remote_more_controls)
        tap(R.string.pages_title)
        compose.onNode(called(text(R.string.pages_add))).performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNode(called(text(kind))).performScrollTo().performClick()
        compose.waitForIdle()
        tap(R.string.action_done)
        scene.sent()
    }

    /** The Touchpad with these buttons pressed as said. */
    private fun pressed(vararg presses: Pair<String, Press>) {
        val pages = PageKinds.standard()
        store.save(
            pages.copy(
                pages = pages.pages.map { page ->
                    if (page.id != "touchpad") return@map page
                    page.copy(rows = page.rows.map { row -> row.copy(buttons = row.buttons.map { it.copy(press = presses.toMap()[it.id] ?: it.press) }) })
                },
            ),
        )
    }

    /** The Touchpad with a Shift and a right button that stay on. */
    private fun staying() {
        val pages = PageKinds.standard()
        store.save(
            pages.copy(
                pages = pages.pages.map { page ->
                    if (page.id != "touchpad") return@map page
                    page.copy(
                        rows = page.rows.map { row ->
                            row.copy(buttons = row.buttons.map { if (it.id == "right_click" || it.id == "shift") it.copy(press = Press.STAYS) else it })
                        },
                    )
                },
            ),
        )
    }

    @Test
    fun `Drawing holds Ctrl and Shift under two fingers, and Space while another finger draws`() {
        show()
        addPage(R.string.pages_kind_drawing)
        val ctrl = middleOf(held(R.string.remote_key_ctrl))
        val shift = middleOf(held(R.string.remote_key_shift))
        val space = middleOf(held(R.string.pages_key_space))
        assertEquals(listOf("hold ctrl|"), fingers { down(0, ctrl) })
        assertEquals(listOf("hold ctrl+shift|"), fingers { down(1, shift) })
        assertEquals("said again and again", listOf("hold ctrl+shift|"), later(1_000))
        assertEquals(listOf("hold shift|"), fingers { up(0) })
        assertEquals(listOf("hold |"), fingers { up(1) })
        assertEquals("quiet once nothing is down", emptyList<String>(), later(1_000))

        assertEquals(listOf("hold space|"), fingers { down(0, space) })
        val drawn = fingers {
            down(1, Offset(space.x, 250f))
            repeat(10) {
                updatePointerBy(1, Offset(8f, 4f))
                move(16)
            }
            up(1)
        }
        assertTrue("$drawn", "move" in drawn)
        assertTrue("Space is still down: $drawn", drawn.none { it.startsWith("hold") && it != "hold space|" })
        assertEquals(listOf("hold |"), fingers { up(0) }.takeLast(1))
        assertEquals("a sign is a key there", listOf("key ["), sentBy { tap(R.string.pages_drawing_smaller) })
    }

    @Test
    fun `Game with keys holds an arrow and Shift, and a jump beside them`() {
        show()
        addPage(R.string.pages_kind_game)
        val right = middleOf(held(R.string.remote_key_right_desc))
        val shift = middleOf(held(R.string.remote_key_shift))
        val z = middleOf("Z. ${text(R.string.pages_press_held)}")
        assertEquals(listOf("hold right|"), fingers { down(0, right) })
        assertEquals(listOf("hold right+shift|"), fingers { down(1, shift) })
        assertEquals(listOf("hold right+shift+z|"), fingers { down(2, z) })
        assertEquals("a jump ends, the run goes on", listOf("hold right+shift|"), fingers { up(2) })
        assertEquals(listOf("hold shift|", "hold |"), fingers { up(0) } + fingers { up(1) })
        assertEquals("a tap is a short press", listOf("hold z|", "hold |"), sentBy { tap("Z. ${text(R.string.pages_press_held)}") })
        assertEquals(emptyList<String>(), later(2_000))
    }

    @Test
    fun `Stays on goes down with one tap and up with the next, keys and mouse buttons together`() {
        staying()
        show()
        val shift = stays(R.string.remote_key_shift)
        val right = stays(R.string.pc_mirror_right_click)
        assertEquals(listOf("hold shift|"), sentBy { tap(shift) })
        assertEquals(listOf("hold shift|right"), sentBy { tap(right) })
        assertEquals("used by it, not used up", listOf("hold shift|right", "key left", "hold shift|right"), (later(150) + sentBy { tap(R.string.remote_key_left_desc) } + later(150)).distinctRuns())
        assertEquals(listOf("hold |right"), sentBy { tap(shift) }.takeLast(1))
        assertEquals(listOf("hold |"), sentBy { tap(right) }.takeLast(1))
        assertEquals(emptyList<String>(), later(1_000))
    }

    private fun List<String>.distinctRuns() = filterIndexed { i, it -> i == 0 || this[i - 1] != it }

    /** A button gets another look as it goes down: the finger on it mustn't be lost with the old one. */
    @Test
    fun `a mouse button held with a finger stays down until the finger leaves`() {
        pressed("left_click" to Press.HELD, "middle_click" to Press.HELD, "right_click" to Press.HELD)
        show()
        val names = mapOf(R.string.pc_mirror_left_click to "left", R.string.pages_do_middle_click to "middle", R.string.pc_mirror_right_click to "right")
        for ((name, wire) in names) {
            val bounds = button(held(name)).fetchSemanticsNode().boundsInRoot
            assertEquals(listOf("hold |$wire"), fingers { down(0, bounds.center) })
            assertEquals("still down", listOf("hold |$wire"), later(1_000))
            assertEquals("no bigger or smaller", bounds, button(held(name)).fetchSemanticsNode().boundsInRoot)
            assertEquals(listOf("hold |"), fingers { up(0) }.takeLast(1))
        }
        // A PC from before `input.hold` too.
        compose.runOnUiThread { device = ControlPcScene.pc() }
        compose.waitForIdle()
        scene.sent()
        val right = middleOf(held(R.string.pc_mirror_right_click))
        assertEquals(listOf("right down"), fingers { down(0, right) })
        assertEquals(emptyList<String>(), later(1_000))
        assertEquals(listOf("right up"), fingers { up(0) })
    }

    @Test
    fun `what stays on lets go when its button goes from the page`() {
        pressed("home" to Press.STAYS, "shift" to Press.STAYS)
        show()
        tap(R.string.remote_keyboard)
        tap(stays(R.string.remote_key_shift))
        tap(stays(R.string.remote_key_home))
        assertEquals("hold shift+home|", scene.sent().last())
        // Its row shows only with the keyboard.
        tap(R.string.remote_keyboard)
        assertEquals("hold shift|", scene.sent().last())
    }

    @Test
    fun `nothing goes down while the PC is away, nor once it's back`() {
        staying()
        show()
        compose.runOnUiThread { device = device.copy(link = Link.Offline(null)) }
        compose.waitForIdle()
        scene.sent()
        assertEquals(emptyList<String>(), sentBy { tap(stays(R.string.remote_key_shift)) } + later(1_000))
        compose.runOnUiThread { device = ControlPcScene.holding() }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), later(1_000))
        assertEquals(listOf("hold shift|"), sentBy { tap(stays(R.string.remote_key_shift)) })
    }

    @Test
    fun `a held key the PC refuses says so, and it goes on once it's allowed again`() {
        staying()
        show()
        scene.refuses = true
        tap(stays(R.string.remote_key_shift))
        scene.sent()
        compose.waitForIdle()
        compose.onNode(hasText(text(R.string.remote_denied_title, "Studio PC"))).assertExists()
        scene.refuses = false
        compose.mainClock.advanceTimeBy(2_000)
        compose.waitForIdle()
        compose.onNode(hasText(text(R.string.remote_denied_title, "Studio PC"))).assertDoesNotExist()
    }

    @Test
    fun `everything is let go on another page, while editing, on leaving, on focus loss and when the link drops`() {
        staying()
        show()
        fun hold() {
            tap(stays(R.string.remote_key_shift))
            tap(stays(R.string.pc_mirror_right_click))
            assertEquals("hold shift|right", scene.sent().last())
        }
        fun gone(why: String) {
            // Slides puts its laser out as it goes.
            assertEquals(why, "hold |", scene.sent().last { it.startsWith("hold") })
            assertEquals("$why, and it stays so", emptyList<String>(), later(2_000))
        }
        hold()
        tab(R.string.remote_mode_slides)
        gone("another page")
        tab(R.string.remote_mode_touchpad)
        assertEquals("nothing comes back with the page", emptyList<String>(), scene.sent())
        hold()
        tap(R.string.pages_edit)
        gone("editing")
        tap(R.string.action_done)
        hold()
        compose.runOnUiThread { owner.registry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE) }
        gone("the app is left")
        compose.runOnUiThread { owner.registry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME) }
        compose.waitForIdle()
        hold()
        compose.runOnUiThread { focused = false }
        compose.waitForIdle()
        gone("something is over the app")
        compose.runOnUiThread { focused = true }
        compose.waitForIdle()
        hold()
        compose.runOnUiThread { device = device.copy(link = Link.Offline(null)) }
        compose.waitForIdle()
        gone("the link drops")
        compose.runOnUiThread { device = ControlPcScene.holding() }
        compose.waitForIdle()
        assertEquals("nor with the link", emptyList<String>(), later(500))
        hold()
        compose.runOnUiThread { there = false }
        compose.waitForIdle()
        gone("Control PC is closed")
    }

    @Test
    fun `a finger that's still down after the focus is lost holds nothing any more`() {
        show()
        addPage(R.string.pages_kind_game)
        val up = middleOf(held(R.string.remote_key_up_desc))
        assertEquals(listOf("hold up|"), fingers { down(0, up) })
        assertEquals("hold |", sentBy { compose.runOnUiThread { focused = false } }.last())
        assertEquals(emptyList<String>(), later(1_000))
        assertEquals(emptyList<String>(), fingers { up(0) })
    }

    @Test
    fun `no note says to update a PC that takes held keys`() {
        val old = listOf(R.string.pages_press_old_repeats, R.string.pages_press_old_once, R.string.pages_press_old_waits)
        for (action in Actions.all) for (press in listOf(Press.HELD, Press.STAYS)) {
            val button = PageButton("b", Act.Named(action.id), press = press)
            if (!PagesState.canBeHeld(button.act)) continue
            assertFalse(action.id, pressNote(button, PcAbilities.of(ControlPcScene.holding())) in old)
        }
        show()
        tap(R.string.pages_edit)
        tap(R.string.remote_key_shift)
        tap(R.string.pages_change)
        tap(R.string.pages_press_held)
        compose.onNode(hasText(text(R.string.pages_press_held_note))).assertExists()
        // The same button on a PC from before it says so.
        compose.runOnUiThread { device = ControlPcScene.pc() }
        compose.waitForIdle()
        compose.onNode(hasText(text(R.string.pages_press_old_waits, "Studio PC"))).assertExists()
        compose.runOnUiThread { device = ControlPcScene.holding() }
        compose.waitForIdle()
        for (note in old) compose.onNode(hasText(text(note, "Studio PC"))).assertDoesNotExist()
    }
}
