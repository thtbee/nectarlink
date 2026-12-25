// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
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
    fun editingBlocksBodyTapsButLetsHomeScroll() {
        var tapped = false
        val list = LazyListState()
        compose.setContent {
            LazyColumn(Modifier.height(500.dp), state = list) {
                item {
                    HomeCardFrame(
                        entry = HomeCardEntry(HomeCardIds.PC),
                        spec = CardSpec(HomeCardIds.PC, listOf(CardSize.M), CardSize.M),
                        title = "PC", position = 0, totalVisible = 1, editing = true,
                        canMoveUp = false, canMoveDown = false, onMoveUp = {}, onMoveDown = {},
                        onResize = {}, onToggleFold = {}, onEnterEdit = {},
                    ) {
                        Box(Modifier.fillMaxWidth().height(240.dp).testTag("body").clickable { tapped = true })
                    }
                }
                item { Box(Modifier.height(800.dp)) }
            }
        }
        val body = compose.onNodeWithTag("body", useUnmergedTree = true)
        body.performTouchInput { click() }
        compose.runOnIdle { assertFalse(tapped) }
        body.performTouchInput { swipeUp() }
        compose.runOnIdle { assertTrue(list.firstVisibleItemIndex > 0 || list.firstVisibleItemScrollOffset > 0) }
    }

    @OptIn(ExperimentalTestApi::class)
    private fun keysReachingTheBody(editing: Boolean): List<Key> {
        val focus = FocusRequester()
        val keys = mutableListOf<Key>()
        compose.setContent {
            HomeCardFrame(
                entry = HomeCardEntry(HomeCardIds.PC),
                spec = CardSpec(HomeCardIds.PC, listOf(CardSize.M), CardSize.M),
                title = "PC", position = 0, totalVisible = 1, editing = editing,
                canMoveUp = false, canMoveDown = false, onMoveUp = {}, onMoveDown = {},
                onResize = {}, onToggleFold = {}, onEnterEdit = {},
            ) {
                Box(
                    Modifier.fillMaxWidth().height(240.dp).focusRequester(focus)
                        .onKeyEvent { if (it.type == KeyEventType.KeyDown) keys += it.key; true }
                        .focusable(),
                )
            }
        }
        compose.runOnIdle { focus.requestFocus() }
        compose.onRoot().performKeyInput { listOf(Key.Enter, Key.Spacebar, Key.DirectionCenter, Key.A).forEach { pressKey(it) } }
        compose.waitForIdle()
        return keys
    }

    @Test
    fun whileArrangingAKeyboardPressesNothingOnACard() {
        assertEquals(listOf(Key.A), keysReachingTheBody(editing = true))
    }

    @Test
    fun otherwiseAKeyboardPressesACardsButtons() {
        assertEquals(listOf(Key.Enter, Key.Spacebar, Key.DirectionCenter, Key.A), keysReachingTheBody(editing = false))
    }

    @Test
    fun whileArrangingTheArrowsSayWhichCardTheyMove() {
        var moved = 0
        card(editing = true, onMoveDown = { moved++ })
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
