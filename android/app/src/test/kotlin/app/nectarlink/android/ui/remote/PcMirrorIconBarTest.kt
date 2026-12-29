// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertLeftPositionInRootIsEqualTo
import androidx.compose.ui.test.assertTopPositionInRootIsEqualTo
import androidx.compose.ui.test.assertWidthIsEqualTo
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.pages.ButtonHold
import app.nectarlink.android.ui.remote.pages.CorePressLine
import app.nectarlink.android.ui.remote.pages.Mod
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PcAbilities
import app.nectarlink.android.ui.remote.pages.Presses
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h900dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcMirrorIconBarTest {
    @get:Rule val compose = createComposeRule()

    private val more = RuntimeEnvironment.getApplication().getString(R.string.remote_more_controls)
    private val showControls = "Show controls"

    @Test
    fun `in the card the more button has the bar's own button colours`() {
        for (scheme in listOf(lightColorScheme(), darkColorScheme())) {
            val card = moreButtonColors(scheme, inCard = true)
            assertEquals(iconBarColors(scheme, selected = false, dark = false), card)
            assertEquals(IconBarColors(scheme.surfaceContainerHigh, scheme.onSurface), card)
        }
    }

    @Test
    fun `in the full-screen bar the more button keeps the dark overlay style`() {
        val scheme = lightColorScheme()
        val overlay = moreButtonColors(scheme, inCard = false)
        assertEquals(IconBarColors(Color.Black.copy(alpha = 0.58f), Color.White), overlay)
        assertNotEquals(moreButtonColors(scheme, inCard = true), overlay)
    }

    @Test
    fun `in the card the more button is the same size as the other buttons and opens its menu`() {
        compose.setContent {
            MaterialTheme(colorScheme = lightColorScheme()) {
                IconBar(
                    buttons = listOf(ViewerButton("Esc") {}),
                    menu = listOf(ViewerButton("Task View") {}),
                    dark = false,
                )
            }
        }
        compose.onNodeWithText("Esc").assertWidthIsEqualTo(ICON_BAR_BUTTON).assertHeightIsEqualTo(ICON_BAR_BUTTON)
        compose.onNodeWithContentDescription(more)
            .assertWidthIsEqualTo(ICON_BAR_BUTTON)
            .assertHeightIsEqualTo(ICON_BAR_BUTTON)
            .performClick()
        compose.onNodeWithText("Task View").assertIsDisplayed()
    }

    @Test
    fun `a finger stays on the button it holds when one comes before it`() {
        val done = mutableListOf<String>()
        fun held(name: String) = ViewerButton(name, id = name, onHold = ButtonHold(down = { done += "$name down" }, up = { done += "$name up" })) {}
        var buttons by mutableStateOf(listOf(held("Shift")))
        compose.setContent {
            MaterialTheme(colorScheme = lightColorScheme()) { IconBar(buttons = buttons, menu = emptyList(), dark = false) }
        }
        val shift = compose.onNodeWithText("Shift").fetchSemanticsNode().boundsInRoot.center
        compose.onRoot().performTouchInput { down(shift) }
        compose.runOnIdle { buttons = listOf(held("Ctrl"), held("Shift")) }
        compose.waitForIdle()
        assertEquals(listOf("Shift down"), done)
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(listOf("Shift down", "Shift up"), done)
    }

    @Test
    fun `Ctrl waits for the key typed under the picture`() {
        val scene = ControlPcScene(RuntimeEnvironment.getApplication())
        val line = CorePressLine(scene.core, "pc", {}, { _, _ -> }, {}, {}, {})
        val presses = Presses(line, CoroutineScope(Dispatchers.Unconfined), { PcAbilities("pc", "PC", holds = true) }) { PageKinds.standard() }
        val typed = mutableStateOf(TextFieldValue(""))
        compose.setContent {
            MaterialTheme(colorScheme = lightColorScheme()) {
                PcMirrorKeysRow(typed, "pc", "PC", scene.core, true, false, remember { FocusRequester() }, presses) {}
            }
        }
        presses.use(setOf(Mod.CTRL))
        compose.onNode(hasSetTextAction()).performTextInput("C")
        compose.waitForIdle()
        assertEquals(listOf("key ctrl+c"), scene.sent())
        assertEquals("a shortcut isn't text", "", typed.value.text)
        assertEquals("used up", emptySet<Mod>(), presses.waiting)
        presses.use(setOf(Mod.SHIFT))
        compose.onNodeWithContentDescription(RuntimeEnvironment.getApplication().getString(R.string.pc_mirror_enter)).performClick()
        compose.waitForIdle()
        assertEquals(listOf("key shift+enter"), scene.sent())
    }

    @Test
    fun `the show controls handle sits below a top cutout upright`() {
        compose.setContent {
            Box(Modifier.size(width = 400.dp, height = 800.dp)) {
                OverlayHandle(
                    description = showControls,
                    onClick = {},
                    insets = WindowInsets(top = 40.dp, bottom = 24.dp),
                    modifier = Modifier.align(Alignment.TopCenter),
                )
            }
        }
        compose.onNodeWithContentDescription(showControls)
            .assertTopPositionInRootIsEqualTo(40.dp)
            .assertLeftPositionInRootIsEqualTo(168.dp)
    }

    @Test
    fun `the show controls handle stays clear of a side cutout sideways`() {
        compose.setContent {
            Box(Modifier.size(width = 800.dp, height = 400.dp)) {
                OverlayHandle(
                    description = showControls,
                    onClick = {},
                    insets = WindowInsets(left = 48.dp),
                    modifier = Modifier.align(Alignment.TopCenter),
                )
            }
        }
        // Centred in what the cutout leaves: 48 + (800 - 48 - 64) / 2.
        compose.onNodeWithContentDescription(showControls)
            .assertTopPositionInRootIsEqualTo(0.dp)
            .assertLeftPositionInRootIsEqualTo(392.dp)
    }
}
