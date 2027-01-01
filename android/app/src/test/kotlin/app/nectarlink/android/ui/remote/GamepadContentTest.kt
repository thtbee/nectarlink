// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.layout.Box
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
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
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
import org.junit.Assert.assertNotEquals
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

/** What the Gamepad shows in each state, and its options. With NECTARLINK_PICTURES set to a folder, it saves how it looks. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w873dp-h393dp-land-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class GamepadContentTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private lateinit var view: View
    private lateinit var backs: OnBackPressedDispatcher

    private var access by mutableStateOf<PadAccess?>(PadAccess.Allowed)
    private var controller by mutableStateOf<String?>(null)
    private var hidden by mutableStateOf(false)
    private var choosing by mutableStateOf(false)
    private var pad by mutableStateOf(PadSnapshot())
    private var options by mutableStateOf(GamepadOptions())
    private var appearance by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))
    private var autoHide by mutableStateOf(false)
    private var draft by mutableStateOf<PadArrangement?>(null)
    private var closed = 0
    private var retried = 0
    private var opened = 0

    private fun show(width: Int = 873, height: Int = 393) {
        compose.setContent {
            view = LocalView.current
            backs = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            NectarlinkTheme(appearance) {
                CompositionLocalProvider(LocalDensity provides Density(1f), LocalReducedMotion provides true) {
                    Box(Modifier.requiredSize(width.dp, height.dp)) {
                        GamepadContent(
                            pcName = "Desk PC",
                            access = access,
                            controllerName = controller,
                            controlsHidden = hidden,
                            choosing = choosing,
                            onChoosing = { choosing = it },
                            pad = { pad },
                            onTouch = { pad = it },
                            options = options,
                            onOptions = { options = it },
                            autoHide = autoHide,
                            onAutoHide = { autoHide = it },
                            onHideControls = { hidden = true },
                            onShowControls = { hidden = false },
                            onRetry = { retried++ },
                            onOpenDownload = { opened++ },
                            onClose = { closed++ },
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
    private fun surface() = compose.onNodeWithContentDescription(text(R.string.gamepad_title, "Desk PC"))
    private fun openOptions() {
        compose.onNodeWithContentDescription(text(R.string.gamepad_options, "Desk PC")).performClick()
        compose.waitForIdle()
    }

    private fun picture(): Bitmap {
        compose.waitForIdle()
        return compose.runOnIdle {
            Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
        }
    }

    @Test
    fun `how to hold it is said until the first touch`() {
        show()
        compose.onNodeWithText(text(R.string.gamepad_intro)).assertIsDisplayed()
        surface().performTouchInput {
            down(Offset(200f, 200f))
            up()
        }
        compose.waitForIdle()
        assertTrue(options.introSeen)
        compose.onNodeWithText(text(R.string.gamepad_intro)).assertDoesNotExist()
    }

    @Test
    fun `a lost link says that it comes back, and has nothing to press`() {
        show()
        access = PadAccess.Offline
        compose.onNodeWithText(text(R.string.gamepad_offline, "Desk PC")).assertIsDisplayed()
        compose.onNodeWithText(text(R.string.gamepad_reconnects)).assertIsDisplayed()
        compose.onNodeWithText(text(R.string.gamepad_retry)).assertDoesNotExist()
        access = PadAccess.OnlyBluetooth
        compose.onNodeWithText(text(R.string.gamepad_only_bluetooth, "Desk PC")).assertIsDisplayed()
    }

    @Test
    fun `each card has the buttons that help`() {
        show()
        access = PadAccess.Denied
        compose.onNodeWithText(text(R.string.remote_denied_title, "Desk PC")).assertIsDisplayed()
        compose.onNodeWithText(text(R.string.gamepad_retry)).assertDoesNotExist()
        compose.onNodeWithText(text(R.string.gamepad_close)).performClick()
        assertEquals(1, closed)
        access = PadAccess.DriverMissing
        compose.onNodeWithText(text(R.string.gamepad_open_download, "Desk PC")).performClick()
        compose.onNodeWithText(text(R.string.gamepad_retry)).performClick()
        assertEquals(1 to 1, opened to retried)
        access = PadAccess.Failed
        compose.onNodeWithText(text(R.string.gamepad_retry)).performClick()
        assertEquals(2, retried)
    }

    @Test
    fun `opening the options lets go of everything, and Back closes them first`() {
        options = GamepadOptions(introSeen = true)
        show()
        surface().performTouchInput {
            down(0, Offset(200f, 200f))
            moveTo(0, Offset(400f, 200f))
        }
        compose.runOnIdle { assertEquals(PadSnapshot(lx = 32767), pad) }
        // Not with a click: that finger is still down.
        compose.onNodeWithContentDescription(text(R.string.gamepad_options, "Desk PC")).performSemanticsAction(SemanticsActions.OnClick)
        compose.runOnIdle { assertEquals(PadSnapshot(), pad) }
        compose.onRoot().performTouchInput { up(0) }
        compose.onNodeWithText(text(R.string.gamepad_vibration)).performClick()
        compose.onNodeWithText(text(R.string.gamepad_partway)).performClick()
        compose.onNodeWithText(text(R.string.home_size_large)).performClick()
        compose.runOnIdle { assertEquals(GamepadOptions(size = 110, vibration = false, partway = true, introSeen = true), options) }
        compose.onNodeWithText(text(R.string.settings_gamepad_auto_hide)).assertDoesNotExist()
        compose.runOnUiThread { backs.onBackPressed() }
        compose.waitForIdle()
        compose.onNodeWithText(text(R.string.gamepad_vibration)).assertDoesNotExist()
        assertEquals(0, closed)
    }

    @Test
    fun `controls hide from the options and come back from the handle`() {
        show()
        openOptions()
        compose.onNodeWithText(text(R.string.gamepad_hide_controls)).performScrollTo().performClick()
        compose.runOnIdle { assertTrue(hidden) }
        compose.onNodeWithContentDescription(text(R.string.gamepad_show_controls)).performClick()
        compose.runOnIdle { assertFalse(hidden) }
        openOptions()
        compose.onNodeWithText(text(R.string.gamepad_leave)).performScrollTo().performClick()
        assertEquals(1, closed)
    }

    @Test
    fun `Customize saves for the Gamepad alone, and presses nothing meanwhile`() {
        options = GamepadOptions(introSeen = true)
        show()
        openOptions()
        compose.onNodeWithText(text(R.string.desk_customize)).performScrollTo().performClick()
        surface().assertDoesNotExist()
        val home = PadLayout(IntSize(873, 393), 1f).guide
        compose.onRoot().performTouchInput {
            down(home)
            for (step in 1..10) moveTo(home + Offset(0f, 10f * step))
            up()
        }
        compose.runOnIdle { assertTrue(pad.isNeutral) }
        // The part is still picked: its Done is an icon.
        compose.onNodeWithContentDescription(text(R.string.action_done)).performClick()
        compose.runOnIdle {
            assertEquals(null, draft)
            assertEquals(setOf(PadPart.GUIDE), options.arrangement.tweaks.keys)
            assertTrue(options.arrangementOverPicture.isUsual)
        }
        surface().assertExists()
    }

    private val looks = mapOf(
        "bloom-light" to Appearance(theme = "bloom", mode = "light", dynamicColor = false),
        "bloom-dark" to Appearance(theme = "bloom", mode = "dark", dynamicColor = false),
        "graphite-light" to Appearance(theme = "graphite", mode = "light", dynamicColor = false),
        "graphite-dark" to Appearance(theme = "graphite", mode = "dark", dynamicColor = false),
    )

    /** Every state in every look: each is drawn, and a press or a lost link looks different from resting. */
    private fun looksAt(width: Int, height: Int) {
        show(width, height)
        val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
        val held = PadSnapshot(PadSnapshot.A or PadSnapshot.UP or PadSnapshot.LTHUMB or PadSnapshot.RB, lt = 255, rt = 150, lx = 20_000, ly = 20_000)
        for ((name, look) in looks) {
            fun take(state: String, set: () -> Unit): Bitmap {
                compose.runOnUiThread {
                    appearance = look
                    access = PadAccess.Allowed
                    pad = PadSnapshot()
                    options = GamepadOptions(introSeen = true)
                    controller = null
                    set()
                }
                val taken = picture()
                if (folder != null) {
                    folder.mkdirs()
                    File(folder, "${width}x$height-$name-$state.png").outputStream().use { taken.compress(Bitmap.CompressFormat.PNG, 100, it) }
                }
                return taken
            }
            val resting = take("playing") {}
            val layout = PadLayout(IntSize(width, height), 1f)
            fun place(bit: Int) = layout.faces.first { it.first == bit }.second
            // Beside the letter, on the key.
            fun key(of: Bitmap, bit: Int = PadSnapshot.A) = place(bit).let { of.getPixel((it.x - 16).toInt(), it.y.toInt()) }
            // The same key as the other three, with nothing under its edge.
            fun edge(of: Bitmap, bit: Int) = place(bit).let { of.getPixel((it.x + 22 * layout.u).toInt(), (it.y + 22 * layout.u).toInt()) }
            for (other in listOf(PadSnapshot.B, PadSnapshot.X, PadSnapshot.Y)) {
                assertEquals("$name: A is filled like the others", key(resting, other), key(resting))
                assertEquals("$name: A has no shadow", edge(resting, other), edge(resting, PadSnapshot.A))
            }
            assertNotEquals("$name: a press shows", key(resting), key(take("pressed") { pad = held }))
            // The words in the middle: nearly as far from the page as text can be, in the dark looks too.
            fun strongest(of: Bitmap): Float {
                val page = Color(of.getPixel(1, height - 1)).luminance()
                var most = 0f
                for (x in width / 2 - 130..width / 2 + 130) for (y in 0 until 22) {
                    val at = Color(of.getPixel(x, (layout.guide.y - 20f).toInt() + y)).luminance()
                    most = max(most, (max(at, page) + 0.05f) / (min(at, page) + 0.05f))
                }
                return most
            }
            val waiting = strongest(take("connecting") { access = null })
            assertTrue("$name: the message has a contrast of $waiting", waiting >= 4.5f)
            val lost = take("lost") { access = PadAccess.Offline }
            assertFalse("$name: a lost link shows", resting.sameAs(lost))
            take("first-use") { options = GamepadOptions() }
            take("no-driver") { access = PadAccess.DriverMissing }
            take("controller") { controller = "Backbone One" }
        }
        compose.runOnUiThread { access = PadAccess.Allowed; controller = "Backbone One" }
        compose.waitForIdle()
        compose.onNodeWithContentDescription(text(R.string.gamepad_options, "Backbone One")).performClick()
        for ((name, look) in looks) {
            compose.runOnUiThread { appearance = look }
            val taken = picture()
            if (folder != null) {
                File(folder, "${width}x$height-$name-options.png").outputStream().use { taken.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
        compose.onNodeWithText(text(R.string.settings_gamepad_auto_hide)).assertExists()
    }

    @Test
    fun `it looks right on a usual phone`() = looksAt(873, 393)

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-mdpi")
    fun `it looks right on a small phone`() = looksAt(640, 360)

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun `it looks right on a tablet`() = looksAt(1280, 800)

    @Test
    @Config(qualifiers = "w800dp-h1280dp-port-mdpi")
    fun `it looks right on a tablet that doesn't turn`() = looksAt(800, 1280)
}
