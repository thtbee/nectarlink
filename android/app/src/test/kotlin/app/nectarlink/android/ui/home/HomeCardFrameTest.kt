// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w400dp-h800dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class HomeCardFrameTest {
    @get:Rule val compose = createComposeRule()

    private fun card(editing: Boolean, onMoveDown: () -> Unit = {}, onBody: () -> Unit = {}) {
        compose.setContent {
            MaterialTheme {
                HomeCardFrame(
                    entry = HomeCardEntry(HomeCardIds.SOUND),
                    spec = HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SOUND)!!,
                    title = "Sound", position = 1, totalVisible = 3, editing = editing,
                    canMoveUp = false, canMoveDown = true, onMoveUp = {}, onMoveDown = onMoveDown,
                    onResize = {}, onToggleFold = {}, onEnterEdit = {},
                ) {
                    Box(Modifier.fillMaxWidth().height(240.dp).testTag("body").clickable(onClick = onBody))
                }
            }
        }
    }

    @Test
    fun whileArrangingACardIsOneRowWithNamedArrows() {
        var moved = 0
        card(editing = true, onMoveDown = { moved++ })
        // Its content isn't there to be tapped by mistake, and the next card is near.
        compose.onNodeWithTag("body", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithContentDescription("Move Sound up").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Move Sound down").performClick()
        assertEquals(1, moved)
    }

    @Test
    fun otherwiseItsContentTakesTaps() {
        var tapped = 0
        card(editing = false, onBody = { tapped++ })
        compose.onNodeWithTag("body", useUnmergedTree = true).assertIsDisplayed().performClick()
        assertEquals(1, tapped)
    }

    @Test
    fun thePressHighlightHasRoomAroundATitleThatStaysInLine() {
        card(editing = false)
        val body = compose.onNodeWithTag("body", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val title = compose.onNodeWithText("Sound", useUnmergedTree = true).getUnclippedBoundsInRoot()
        // The clickable row, with the title merged into it.
        val row = compose.onNode(hasText("Sound") and hasClickAction()).getUnclippedBoundsInRoot()
        assertEquals(body.left.value, title.left.value, 0.5f)
        assertEquals(8f, (title.left - row.left).value, 0.5f)
        assertEquals(8f, (row.right - body.right).value, 0.5f)
    }
}
