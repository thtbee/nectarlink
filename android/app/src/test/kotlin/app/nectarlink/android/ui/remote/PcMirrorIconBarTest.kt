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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertLeftPositionInRootIsEqualTo
import androidx.compose.ui.test.assertTopPositionInRootIsEqualTo
import androidx.compose.ui.test.assertWidthIsEqualTo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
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
