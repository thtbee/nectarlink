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
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.ButtonRow
import app.nectarlink.android.ui.remote.pages.PadGesture
import app.nectarlink.android.ui.remote.pages.PageButton
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.ui.remote.pages.Press
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.DeviceKind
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
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** Changing Control PC's pages on the real screen, and what the changed buttons send. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class ControlPcEditingTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val store = PagesStore(app)
    private var device by mutableStateOf(ControlPcScene.pc())
    private var there by mutableStateOf(true)
    private val owner = object : LifecycleOwner {
        val registry = LifecycleRegistry(this).apply { currentState = Lifecycle.State.RESUMED }
        override val lifecycle: Lifecycle get() = registry
    }

    /** Another window over the app, such as the notification shade, takes the focus. */
    private var focused by mutableStateOf(true)
    private val window = object : WindowInfo {
        override val isWindowFocused: Boolean get() = focused
    }

    private fun show(mode: RemoteMode = RemoteMode.Touchpad) {
        scene.paired(device)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalLifecycleOwner provides owner, LocalWindowInfo provides window) {
                    Box(Modifier.fillMaxSize()) {
                        if (there) {
                            RemoteScreen(
                                device = device, core = scene.core, sensitivity = 1f, onBack = {}, initialMode = mode,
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

    private fun tap(id: Int, vararg args: Any) = tap(text(id, *args))

    /** A tab: while editing a page is also named by other things. */
    private fun tab(id: Int) {
        compose.onNode(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab) and hasText(text(id))).performClick()
        compose.waitForIdle()
    }

    private fun sent(name: String): List<String> {
        tap(name)
        return scene.sent()
    }

    @Test
    fun `F5 takes a pencil, Add a button, Refresh and Done, and works`() {
        show()
        tap(R.string.pages_edit)
        assertEquals("nothing goes to the PC while editing", emptyList<String>(), sent(text(R.string.remote_key_tab)))
        tap(R.string.remote_key_tab)
        tap(R.string.pages_add_button)
        compose.onAllNodes(called(text(R.string.action_refresh))).onFirst().performClick()
        compose.waitForIdle()
        tap(R.string.action_done)
        assertEquals(listOf("key f5"), sent(text(R.string.action_refresh)))
        assertEquals(listOf("ctrl", "alt", "shift", "win"), store.load(setOf("pc")).page("touchpad")!!.rows[2].buttons.dropLast(1).map { it.id })
        // It's there again after leaving.
        compose.runOnUiThread { there = false }
        compose.waitForIdle()
        compose.runOnUiThread { there = true }
        compose.waitForIdle()
        scene.sent()
        assertEquals(listOf("key f5"), sent(text(R.string.action_refresh)))
    }

    @Test
    fun `a button is moved, removed and brought back with the bar under the thumb`() {
        show()
        tap(R.string.pages_edit)
        tap(R.string.remote_key_tab)
        tap(R.string.pages_earlier)
        assertEquals(listOf("tab", "escape"), store.load(setOf("pc")).page("touchpad")!!.rows[3].buttons.take(2).map { it.id })
        for (name in listOf(R.string.pages_earlier, R.string.pages_later, R.string.pages_change, R.string.timeline_action_remove, R.string.home_undo, R.string.action_done)) {
            val touched = button(text(name)).fetchSemanticsNode().touchBoundsInRoot
            assertTrue("${text(name)}: $touched", touched.width >= 47.5f && touched.height >= 47.5f)
        }
        tap(R.string.timeline_action_remove)
        assertFalse(store.load(setOf("pc")).page("touchpad")!!.rows[3].buttons.any { it.id == "tab" })
        compose.onNode(hasText(text(R.string.pages_removed, text(R.string.remote_key_tab)))).assertExists()
        compose.onAllNodes(hasText(text(R.string.home_undo)) and hasClickAction()).onFirst().performClick()
        compose.waitForIdle()
        assertTrue(store.load(setOf("pc")).page("touchpad")!!.rows[3].buttons.any { it.id == "tab" })
    }

    @Test
    fun `dragging a button puts it beside another`() {
        show()
        tap(R.string.pages_edit)
        val esc = button(text(R.string.remote_key_esc_desc))
        val right = button(text(R.string.remote_key_right_desc)).fetchSemanticsNode().boundsInRoot
        val from = esc.fetchSemanticsNode().boundsInRoot
        esc.performTouchInput {
            down(center)
            repeat(20) { moveBy((right.centerRight - from.center + Offset(-4f, 0f)) / 20f) }
            up()
        }
        compose.waitForIdle()
        assertEquals(listOf("tab", "left", "up", "down", "right", "escape"), store.load(setOf("pc")).page("touchpad")!!.rows[3].buttons.map { it.id })
    }

    @Test
    fun `the last Left click stays and the app says why`() {
        val pages = PageKinds.standard()
        store.save(pages.copy(pages = pages.pages.map { if (it.id == "touchpad") it.with(PadGesture.TAP, Act.Named("enter")) else it }))
        show()
        tap(R.string.pages_edit)
        tap(R.string.pc_mirror_left_click)
        tap(R.string.timeline_action_remove)
        compose.onNode(hasText(text(R.string.pages_keep_left_click))).assertExists()
        button(text(R.string.pc_mirror_left_click)).assertExists()
    }

    @Test
    fun `a page is added, used, and gone with Undo`() {
        show()
        tap(R.string.pages_edit)
        tap(R.string.remote_more_controls)
        tap(R.string.pages_title)
        compose.onNode(called(text(R.string.pages_add))).performScrollTo().performClick()
        compose.waitForIdle()
        tap(R.string.pages_kind_video)
        tap(R.string.action_done)
        assertEquals("typed on this PC, which can't take the key alone", listOf("text j"), sent(text(R.string.pages_video_back)))
        assertEquals(listOf("key undo"), sent(text(R.string.remote_key_undo)))
        assertEquals("own_1", store.lastPage("pc"))
    }

    @Test
    fun `what this PC can't do is never sent`() {
        val pages = PageKinds.standard()
        val insert = PageButton("b1", Act.Named("insert"))
        store.save(pages.copy(pages = pages.pages.map { if (it.id == "touchpad") it.copy(rows = it.rows + ButtonRow(listOf(insert))) else it }))
        show()
        val name = "${text(R.string.pages_key_insert)}. ${text(R.string.pages_lack_newer, "Studio PC")}"
        assertEquals(emptyList<String>(), sent(name))
    }

    @Test
    fun `an arrow repeats while it's held, also on a page as it came, and a swipe over it does nothing`() {
        show()
        val left = button(text(R.string.remote_key_left_desc))
        left.performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(400 + 90 * 2 + 20)
        left.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(List(3) { "key left" }, scene.sent())
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        assertEquals("a tap is once", listOf("key left"), sent(text(R.string.remote_key_left_desc)))
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        left.performTouchInput {
            down(center)
            repeat(5) { moveBy(Offset(0f, 30f)) }
        }
        compose.mainClock.advanceTimeBy(2_000)
        left.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), scene.sent())
    }

    @Test
    fun `a button from a settings file asks before it types for the first time`() {
        val pages = PageKinds.standard()
        val sign = PageButton("b1", Act.Typed("Best regards, Robin, and more than fits on a button", off = true), name = "Sign")
        store.save(pages.copy(pages = pages.pages.map { if (it.id == "touchpad") it.copy(rows = it.rows + ButtonRow(listOf(sign))) else it }))
        show()
        val off = "Sign. ${text(R.string.pages_lack_turned_off)}"
        assertEquals(emptyList<String>(), sent(off))
        compose.onNode(hasText("Best regards, Robin, and more than fits on a button", substring = true)).assertExists()
        tap(R.string.action_cancel)
        assertEquals(emptyList<String>(), sent(off))
        tap(R.string.action_turn_on)
        assertEquals("turning it on types nothing yet", emptyList<String>(), scene.sent())
        assertEquals(listOf("text Best regards, Robin, and more than fits on a button"), sent("Sign"))
    }

    @Test
    fun `a text with several lines is typed as the typing field would, also as a step`() {
        val pages = PageKinds.standard()
        val text = Act.Typed("Best regards,\r\n\nBee")
        val buttons = listOf(PageButton("b1", text, name = "Sign"), PageButton("b2", Act.Steps(listOf(text, Act.Named("save"))), name = "Sign and save"))
        store.save(pages.copy(pages = pages.pages.map { if (it.id == "touchpad") it.copy(rows = it.rows + ButtonRow(buttons)) else it }))
        show()
        val typed = listOf("text Best regards,", "key enter", "key enter", "text Bee")
        assertEquals(typed, sent("Sign"))
        assertEquals("the next step comes after the last line", typed, sent("Sign and save"))
        compose.waitForIdle()
        assertEquals(listOf("key ctrl+s"), scene.sent())
    }

    @Test
    fun `a hidden page opens from its own button, and is left once it's edited no more`() {
        val pages = PageKinds.standard()
        val go = PageButton("b1", Act.GoTo("slides"), name = "My slides")
        store.save(
            pages.copy(
                pages = pages.pages.map {
                    when (it.id) {
                        "touchpad" -> it.copy(rows = it.rows + ButtonRow(listOf(go)))
                        "slides" -> it.copy(hidden = true)
                        else -> it
                    }
                },
            ),
        )
        show()
        tap("My slides")
        assertEquals("slides", store.lastPage("pc"))
        button(text(R.string.remote_slide_start)).assertExists()
        tap(R.string.pages_edit)
        tap(R.string.action_done)
        assertEquals("touchpad", store.lastPage("pc"))
    }

    @Test
    fun `whatever is down is let go on another page, while editing, when the app loses focus or is left, and when the link drops`() {
        val pages = PageKinds.standard()
        store.save(
            pages.copy(
                pages = pages.pages.map { page ->
                    if (page.id != "touchpad") return@map page
                    page.copy(rows = page.rows.map { row -> row.copy(buttons = row.buttons.map { if (it.id == "right_click") it.copy(press = Press.STAYS) else it }) })
                },
            ),
        )
        show()
        val right = "${text(R.string.pc_mirror_right_click)}. ${text(R.string.pages_press_stays)}"
        assertEquals(listOf("right down"), sent(right))
        assertEquals(listOf("right up"), sent(right))
        tap(right)
        tab(R.string.remote_mode_slides)
        assertEquals("another page", listOf("right down", "right up"), scene.sent())
        tab(R.string.remote_mode_touchpad)
        tap(right)
        tap(R.string.pages_edit)
        assertEquals("editing", listOf("right down", "right up"), scene.sent())
        tap(R.string.action_done)
        tap(right)
        compose.runOnUiThread { owner.registry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE) }
        assertEquals("the app is left", listOf("right down", "right up"), scene.sent())
        compose.runOnUiThread { owner.registry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME) }
        compose.waitForIdle()
        tap(right)
        compose.runOnUiThread { focused = false }
        compose.waitForIdle()
        assertEquals("something is over the app", listOf("right down", "right up"), scene.sent())
        compose.runOnUiThread { focused = true }
        compose.waitForIdle()
        tap(right)
        compose.runOnUiThread { device = device.copy(link = Link.Offline(null)) }
        compose.waitForIdle()
        assertEquals("the link drops", listOf("right down", "right up"), scene.sent())
    }

    @Test
    fun `another phone has the touchpad as it came, without a pencil`() {
        device = ControlPcScene.pc(features = listOf("pair.control"), kind = DeviceKind.PHONE, os = "android")
        show()
        compose.onNode(hasContentDescription(text(R.string.pages_edit))).assertDoesNotExist()
        assertEquals(listOf("left click"), sent(text(R.string.remote_left_click)))
    }

    @Test
    fun `the picker finds things by plain words and by keys`() {
        show()
        tap(R.string.pages_edit)
        tap(R.string.pages_add_button)
        val search = compose.onNode(hasSetTextAction())
        search.performTextInput("quit")
        compose.waitForIdle()
        button(text(R.string.pages_do_close_window)).assertExists()
        search.performTextInput("zz")
        compose.waitForIdle()
        compose.onNode(hasText(text(R.string.pages_nothing_found))).assertExists()
    }

    @Test
    fun `writing a text says what a new line does once there is one`() {
        show()
        tap(R.string.pages_edit)
        tap(R.string.pages_add_button)
        compose.onAllNodes(called(text(R.string.pages_text))).onFirst().performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNode(hasSetTextAction()).performTextInput("Best regards,")
        compose.waitForIdle()
        compose.onNode(hasText(text(R.string.pages_text_enter))).assertDoesNotExist()
        compose.onNode(hasSetTextAction()).performTextInput("\nBee")
        compose.waitForIdle()
        compose.onNode(hasText(text(R.string.pages_text_enter))).assertExists()
    }

    @Test
    fun `a combination is put together from its keys`() {
        show()
        tap(R.string.pages_edit)
        tap(R.string.pages_add_button)
        compose.onAllNodes(called(text(R.string.pages_combination))).onFirst().performScrollTo().performClick()
        compose.waitForIdle()
        button(text(R.string.pages_use)).assertIsNotEnabled()
        compose.onAllNodes(called(text(R.string.remote_key_ctrl))).onLast().performClick()
        compose.onNode(hasSetTextAction()).performTextInput("k")
        compose.waitForIdle()
        tap(R.string.pages_use)
        tap(R.string.action_done)
        assertEquals(listOf("key ctrl+k"), sent("Ctrl+K"))
    }
}
