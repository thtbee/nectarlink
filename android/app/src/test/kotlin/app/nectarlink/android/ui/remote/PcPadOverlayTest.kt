// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core.PadAccess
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
import kotlin.math.max
import kotlin.math.min

/** The Gamepad over the PC's picture: its bar, its states and its look. With NECTARLINK_PICTURES set to a folder, it saves how it looks. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w873dp-h393dp-land-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcPadOverlayTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private lateinit var view: View

    private var shows by mutableStateOf(PcPadShows.PAD)
    private var access by mutableStateOf<PadAccess?>(PadAccess.Allowed)
    private var held by mutableStateOf(false)
    private var controller by mutableStateOf<String?>(null)
    private var choosing by mutableStateOf(false)
    private var pad by mutableStateOf(PadSnapshot())
    private var options by mutableStateOf(GamepadOptions(introSeen = true))
    private var look by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))
    private var picture by mutableStateOf(Color.White)
    private var draft by mutableStateOf<PadArrangement?>(null)
    private val did = mutableListOf<String>()

    private fun show(width: Int = 873, height: Int = 393) {
        compose.setContent {
            view = LocalView.current
            NectarlinkTheme(look) {
                CompositionLocalProvider(LocalDensity provides Density(1f), LocalReducedMotion provides true) {
                    Box(Modifier.requiredSize(width.dp, height.dp)) {
                        Box(Modifier.fillMaxSize().background(picture).clickable { did += "picture" })
                        PcPadOverlay(
                            pcName = "Desk PC",
                            shows = shows,
                            access = access,
                            held = held,
                            controllerName = controller,
                            choosing = choosing,
                            onChoosing = { choosing = it },
                            pad = { pad },
                            onTouch = { pad = it },
                            onPad = { shows = PcPadShows.PAD },
                            onMouse = { shows = PcPadShows.MOUSE },
                            onKeyboard = { shows = PcPadShows.NOTHING },
                            onRightClick = { did += "right" },
                            onEscape = { did += "escape" },
                            pointing = false,
                            options = options,
                            onOptions = { options = it },
                            autoHide = false,
                            onAutoHide = {},
                            onHideControls = { shows = PcPadShows.NOTHING },
                            onRetry = { did += "retry" },
                            onOpenDownload = { did += "download" },
                            onLeave = { did += "leave" },
                            draft = draft,
                            onDraft = { draft = it },
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun text(id: Int, vararg args: Any) = app.getString(id, *args)
    private fun button(id: Int, vararg args: Any) = compose.onNodeWithContentDescription(text(id, *args))
    private fun surface() = button(R.string.gamepad_title, "Desk PC")

    @Test
    fun `the bar swaps the pad for the mouse, and the picture takes its touches at once`() {
        show()
        button(R.string.gamepad_open).assertIsSelected()
        button(R.string.pc_mirror_right_click).assertDoesNotExist()
        surface().performTouchInput { down(0, Offset(200f, 200f)); moveTo(0, Offset(400f, 200f)) }
        compose.runOnIdle { assertEquals(PadSnapshot(lx = 32767), pad) }
        surface().performTouchInput { up(0) }
        compose.runOnIdle { assertTrue("the pad keeps its touches", did.isEmpty()) }

        button(R.string.pc_mirror_mode_mouse).performClick()
        button(R.string.pc_mirror_mode_mouse).assertIsSelected()
        surface().assertDoesNotExist()
        compose.onRoot().performTouchInput { click(Offset(200f, 200f)) }
        button(R.string.pc_mirror_right_click).performClick()
        button(R.string.remote_key_esc_desc).performClick()
        compose.runOnIdle { assertEquals(listOf("picture", "right", "escape"), did) }

        button(R.string.pc_mirror_keyboard).performClick()
        button(R.string.gamepad_open).assertDoesNotExist()
    }

    @Test
    fun `while Windows asks something the pad has no words of its own and presses nothing`() {
        show()
        access = null
        compose.onNodeWithText(text(R.string.gamepad_connecting, "Desk PC")).assertIsDisplayed()
        held = true
        compose.onNodeWithText(text(R.string.gamepad_connecting, "Desk PC")).assertDoesNotExist()
        surface().performTouchInput { down(0, Offset(200f, 200f)); moveTo(0, Offset(400f, 200f)) }
        compose.runOnIdle { assertTrue(pad.isNeutral) }
        surface().performTouchInput { up(0) }
        held = false
        access = PadAccess.Offline
        compose.onNodeWithText(text(R.string.gamepad_reconnects)).assertIsDisplayed()
    }

    @Test
    fun `the cards and the options leave the gamepad`() {
        show()
        access = PadAccess.DriverMissing
        compose.onNodeWithText(text(R.string.gamepad_open_download, "Desk PC")).performClick()
        compose.onNodeWithText(text(R.string.gamepad_retry)).performClick()
        compose.onNodeWithText(text(R.string.gamepad_close)).performClick()
        access = PadAccess.Allowed
        button(R.string.gamepad_options, "Desk PC").performClick()
        compose.onNodeWithText(text(R.string.gamepad_visibility_strong)).performScrollTo().performClick()
        compose.runOnIdle { assertEquals(82, options.visibility) }
        compose.onNodeWithText(text(R.string.gamepad_leave)).performScrollTo().performClick()
        compose.runOnIdle { assertEquals(listOf("download", "retry", "leave", "leave"), did) }
    }

    @Test
    fun `Customize saves for the pad over the picture alone`() {
        show()
        button(R.string.gamepad_options, "Desk PC").performClick()
        compose.onNodeWithText(text(R.string.desk_customize)).performScrollTo().performClick()
        surface().assertDoesNotExist()
        val home = PadLayout(IntSize(873, 393), 1f, overPicture = true).guide
        compose.onRoot().performTouchInput {
            down(home)
            for (step in 1..10) moveTo(home - Offset(0f, 10f * step))
            up()
        }
        button(R.string.action_done).performClick()
        compose.runOnIdle {
            assertEquals(null, draft)
            assertEquals(setOf(PadPart.GUIDE), options.arrangementOverPicture.tweaks.keys)
            assertTrue(options.arrangement.isUsual)
            assertTrue("nothing got to the PC or the picture", pad.isNeutral && did.isEmpty())
        }
        surface().assertExists()
    }

    private val looks = mapOf(
        "bloom-light" to Appearance(theme = "bloom", mode = "light", dynamicColor = false),
        "bloom-dark" to Appearance(theme = "bloom", mode = "dark", dynamicColor = false),
        "graphite-light" to Appearance(theme = "graphite", mode = "light", dynamicColor = false),
        "graphite-dark" to Appearance(theme = "graphite", mode = "dark", dynamicColor = false),
    )

    /** Every state in every look, over a white picture and a black one: its letters can be read on both. */
    private fun looksAt(width: Int, height: Int) {
        show(width, height)
        val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
        val layout = PadLayout(IntSize(width, height), 1f, overPicture = true)
        val pressed = PadSnapshot(PadSnapshot.A or PadSnapshot.UP or PadSnapshot.LTHUMB or PadSnapshot.BACK, lt = 255, rt = 150, lx = 20_000, ly = 20_000)
        fun take(look: String, over: Color, state: String, set: () -> Unit): Bitmap {
            compose.runOnUiThread {
                this.look = looks.getValue(look)
                picture = over
                access = PadAccess.Allowed
                shows = PcPadShows.PAD
                pad = PadSnapshot()
                choosing = false
                options = GamepadOptions(introSeen = true)
                set()
            }
            compose.waitForIdle()
            val taken = compose.runOnIdle {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
            }
            if (folder != null) {
                folder.mkdirs()
                val on = if (over == Color.White) "white" else "black"
                File(folder, "over-${width}x$height-$look-$on-$state.png").outputStream().use { taken.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
            return taken
        }
        fun face(bit: Int) = layout.faces.first { it.first == bit }.second
        for (over in listOf(Color.White, Color.Black)) {
            for (look in looks.keys) {
                val resting = take(look, over, "playing") {}
                fun key(of: Bitmap, bit: Int) = face(bit).let { of.getPixel((it.x - 16).toInt(), it.y.toInt()) }
                assertEquals("$look: A is filled like B", key(resting, PadSnapshot.B), key(resting, PadSnapshot.A))
                // The strongest pixel of X's letter against the key it lies on.
                val ground = Color(key(resting, PadSnapshot.X)).luminance()
                var contrast = 0f
                val at = face(PadSnapshot.X)
                for (x in -9..9) for (y in -9..9) {
                    val here = Color(resting.getPixel((at.x + x).toInt(), (at.y + y).toInt())).luminance()
                    contrast = max(contrast, (max(here, ground) + 0.05f) / (min(here, ground) + 0.05f))
                }
                assertTrue("$look: the letters have a contrast of $contrast", contrast >= 4.3f)
                assertFalse("$look: a press shows", key(resting, PadSnapshot.A) == key(take(look, over, "pressed") { pad = pressed }, PadSnapshot.A))
                assertFalse("$look: a lost link shows", resting.sameAs(take(look, over, "lost") { access = PadAccess.Offline }))
                take(look, over, "connecting") { access = null }
                take(look, over, "first-use") { options = GamepadOptions() }
                take(look, over, "faint") { options = GamepadOptions(introSeen = true, visibility = 54) }
                take(look, over, "mouse") { shows = PcPadShows.MOUSE }
                take(look, over, "no-driver") { access = PadAccess.DriverMissing }
                take(look, over, "options") { choosing = true }
            }
            // It lies on a picture, not on the page: light or dark makes no difference.
            for (theme in listOf("bloom", "graphite")) {
                assertTrue(theme, take("$theme-light", over, "playing") {}.sameAs(take("$theme-dark", over, "playing") {}))
            }
        }
    }

    @Test
    fun `it looks right on a usual phone`() = looksAt(873, 393)

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-mdpi")
    fun `it looks right on a small phone`() = looksAt(640, 360)

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun `it looks right on a tablet`() = looksAt(1280, 800)
}
