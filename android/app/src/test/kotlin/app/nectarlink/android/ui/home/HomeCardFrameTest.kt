// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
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
}
