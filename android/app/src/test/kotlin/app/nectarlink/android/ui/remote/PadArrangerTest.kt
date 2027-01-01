// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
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
import org.robolectric.annotation.GraphicsMode
import java.io.File

/** Customize: moving, resizing and hiding the Gamepad's parts. With NECTARLINK_PICTURES set to a folder, it saves how it looks. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w873dp-h393dp-land-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PadArrangerTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private lateinit var view: View
    private lateinit var backs: OnBackPressedDispatcher
    private var saved by mutableStateOf(PadArrangement.USUAL)
    private var draft by mutableStateOf(PadArrangement.USUAL)
    private var over by mutableStateOf<Float?>(null)
    private var arranging by mutableStateOf(true)
    private var pad by mutableStateOf(PadSnapshot())
    private var look by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))
    private var done = 0
    private var closed = 0

    private fun show(direction: LayoutDirection = LayoutDirection.Ltr, width: Int = 873, height: Int = 393) {
        compose.setContent {
            view = LocalView.current
            backs = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            NectarlinkTheme(look) {
                CompositionLocalProvider(LocalDensity provides Density(1f), LocalReducedMotion provides true, LocalLayoutDirection provides direction) {
                    Box(Modifier.requiredSize(width.dp, height.dp).background(if (over != null) Color.White else MaterialTheme.colorScheme.surface)) {
                        if (arranging) {
                            PadArranger(draft, { draft = it }, saved, scale = 1f, overPicture = over, onDone = { done++ }, onClose = { closed++ })
                        } else {
                            GamepadSurface("pad", layout(), live = true, takesTouches = { true }, pad = { pad }, onTouch = { pad = it }, overPicture = over)
                        }
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun layout() = PadLayout(IntSize(873, 393), 1f, overPicture = over != null, arrangement = draft)
    private fun at(part: PadPart) = layout().bounds(part).center
    private fun text(id: Int) = compose.onNodeWithText(app.getString(id))
    private fun button(id: Int) = compose.onNodeWithContentDescription(app.getString(id))
    private fun back() {
        compose.runOnUiThread { backs.onBackPressed() }
        compose.waitForIdle()
    }

    private fun drag(from: Offset, to: Offset) {
        compose.onRoot().performTouchInput {
            down(from)
            for (step in 1..10) moveTo(from + (to - from) * (step / 10f))
            up()
        }
        compose.waitForIdle()
    }

    private fun picture(): Bitmap {
        compose.waitForIdle()
        return compose.runOnIdle { Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) } }
    }

    @Test
    fun `a part goes where it's dragged, and a tap on it brings its size and Hide`() {
        show()
        text(R.string.gamepad_customize_hint).assertIsDisplayed()
        text(R.string.home_reset).assertIsNotEnabled()
        drag(at(PadPart.BACK) + Offset(5f, 0f), Offset(345f, 250f))
        assertTrue("${at(PadPart.BACK)}", (at(PadPart.BACK) - Offset(340f, 250f)).getDistance() < 1f)
        drag(at(PadPart.BACK), Offset(380f, 280f))
        assertTrue("again: ${at(PadPart.BACK)}", (at(PadPart.BACK) - Offset(380f, 280f)).getDistance() < 1f)

        compose.onRoot().performTouchInput { click(at(PadPart.DPAD)) }
        button(R.string.home_make_larger).performClick()
        button(R.string.home_make_larger).performClick()
        button(R.string.home_make_smaller).performClick()
        compose.runOnIdle { assertEquals(110, draft[PadPart.DPAD].size) }
        button(R.string.home_hide).performClick()
        compose.runOnIdle { assertTrue(draft[PadPart.DPAD].hidden) }
        button(R.string.desk_show).performClick()
        compose.runOnIdle { assertFalse(draft[PadPart.DPAD].hidden) }
        button(R.string.action_done).performClick()
        compose.runOnIdle { assertEquals(1 to 0, done to closed) }
    }

    @Test
    fun `dropped on the edge or on another part it lands beside it`() {
        show()
        drag(at(PadPart.LB), Offset(872f, 392f))
        val lb = layout().bounds(PadPart.LB)
        assertTrue("$lb", lb.right <= 873f && lb.bottom <= 393f)
        drag(at(PadPart.GUIDE), at(PadPart.FACES))
        val l = layout()
        assertEquals(PadControl.Faces, l.controlAt(at(PadPart.FACES)))
        assertEquals(PadControl.Button(PadSnapshot.GUIDE), l.controlAt(at(PadPart.GUIDE)))
    }

    @Test
    fun `Reset can be undone until the next change`() {
        val mine = layout().moved(PadPart.START, Offset(500f, 250f))
        draft = mine
        show()
        text(R.string.home_reset).performClick()
        compose.runOnIdle { assertEquals(PadArrangement.USUAL, draft) }
        text(R.string.home_undo).performClick()
        compose.runOnIdle { assertEquals(mine, draft) }
        text(R.string.home_reset).performClick()
        drag(at(PadPart.BACK), Offset(340f, 250f))
        compose.onRoot().performTouchInput { click(Offset(436f, 340f)) }
        text(R.string.home_undo).assertDoesNotExist()
        text(R.string.home_reset).assertIsDisplayed()
    }

    @Test
    fun `Back asks only when something changed`() {
        show()
        back()
        assertEquals(1, closed)
        drag(at(PadPart.BACK), Offset(340f, 250f))
        back()
        text(R.string.gamepad_save_changes).assertIsDisplayed()
        back()
        text(R.string.gamepad_save_changes).assertDoesNotExist()
        assertEquals("Back closed the question alone", 1, closed)
        back()
        text(R.string.gamepad_discard).performClick()
        text(R.string.chat_save).performClick()
        compose.runOnIdle { assertEquals(1 to 2, done to closed) }
    }

    @Test
    fun `TalkBack moves, resizes and hides every part, also right to left`() {
        show(LayoutDirection.Rtl)
        for (part in PadPart.entries) {
            val name = if (part.title != 0) app.getString(part.title) else part.print
            fun act(label: Int) {
                val node = compose.onNodeWithContentDescription(name).fetchSemanticsNode()
                val action = node.config[SemanticsActions.CustomActions].first { it.label == app.getString(label) }
                compose.runOnUiThread { assertTrue("$name: ${action.label}", action.action()) }
                compose.waitForIdle()
            }
            draft = PadArrangement.USUAL
            compose.waitForIdle()
            // In its own place in every language.
            val shown = compose.onNodeWithContentDescription(name).fetchSemanticsNode().boundsInRoot.center
            assertTrue("$name at $shown", (shown - at(part)).getDistance() < 1.5f)
            act(R.string.home_make_smaller)
            act(R.string.home_make_larger)
            act(R.string.home_hide)
            act(R.string.desk_show)
            // Towards the free middle there's always somewhere to go.
            act(if (at(part).x < 436f) R.string.gamepad_move_right else R.string.gamepad_move_left)
            act(R.string.home_move_down.takeIf { at(part).y < 200f } ?: R.string.home_move_up)
            assertFalse("$name moved", draft.isUsual)
        }
    }

    private val looks = mapOf(
        "bloom-light" to Appearance(theme = "bloom", mode = "light", dynamicColor = false),
        "bloom-dark" to Appearance(theme = "bloom", mode = "dark", dynamicColor = false),
        "graphite-light" to Appearance(theme = "graphite", mode = "light", dynamicColor = false),
        "graphite-dark" to Appearance(theme = "graphite", mode = "dark", dynamicColor = false),
    )

    /** The pad with all parts put exactly where they usually are takes the other way through the code, to the same picture. */
    @Test
    fun `a pad put together again looks like the usual one`() {
        arranging = false
        show()
        val held = PadSnapshot(PadSnapshot.A or PadSnapshot.UP or PadSnapshot.LB, rt = 150, lx = 20_000, ly = 20_000)
        for ((name, appearance) in looks) for (solid in listOf(null, 0.66f)) for (state in listOf(PadSnapshot(), held)) {
            // Bloom's shoulder buttons lie in one tray together, and in one each once somebody moved them.
            val parts = PadPart.entries.filter { solid != null || "graphite" in name || it > PadPart.RT }
            compose.runOnUiThread {
                look = appearance
                over = solid
                pad = state
                draft = PadArrangement.USUAL
            }
            val usual = picture()
            var again = PadArrangement.USUAL
            for (part in parts) again = layout().let { l -> again.with(part, l.moved(part, l.home(part))[part]) }
            compose.runOnUiThread { draft = again }
            assertTrue("$name, over $solid", parts.all { layout().spot(it) != null })
            assertTrue("$name, over $solid", usual.sameAs(picture()))
        }
    }

    @Test
    fun `it looks right`() {
        show()
        val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
        for ((name, appearance) in looks) for (solid in listOf(null, 0.66f)) {
            compose.runOnUiThread {
                look = appearance
                over = solid
                draft = PadArrangement.USUAL
            }
            val usual = picture()
            compose.runOnUiThread {
                draft = PadArrangement.USUAL
                    .with(PadPart.LB, PadTweak(PadPlace(PadEdge.LEFT, 300f, 230f), size = 120))
                    .with(PadPart.DPAD, PadTweak(size = 80))
                    .with(PadPart.START, PadTweak(hidden = true))
            }
            val arranged = picture()
            assertFalse(name, usual.sameAs(arranged))
            compose.onRoot().performTouchInput { click(at(PadPart.LB)) }
            val picked = picture()
            assertFalse("$name: the picked part shows", arranged.sameAs(picked))
            if (folder != null) {
                folder.mkdirs()
                for ((state, shot) in listOf("usual" to usual, "arranged" to arranged, "picked" to picked)) {
                    File(folder, "customize-$name-${if (solid == null) "page" else "over"}-$state.png").outputStream()
                        .use { shot.compress(Bitmap.CompressFormat.PNG, 100, it) }
                }
            }
            compose.onRoot().performTouchInput { click(Offset(436f, 300f)) }
        }
    }
}
