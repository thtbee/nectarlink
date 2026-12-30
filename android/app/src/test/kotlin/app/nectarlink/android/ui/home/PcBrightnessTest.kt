// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertRangeInfoEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performSemanticsAction
import app.nectarlink.android.R
import app.nectarlink.core.PcBacklight
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcBrightnessTest {
    @get:Rule
    val compose = createComposeRule()

    private val panel = PcBacklight("panel", "", true, 60u)
    private val dell = PcBacklight("dell", "Dell U2720Q", false, 35u)
    private val unnamed = PcBacklight("ddcci5", "", false, 80u)

    private fun text(id: Int, vararg args: Any): String = RuntimeEnvironment.getApplication().getString(id, *args)

    @Test
    fun aLaptopsOwnScreenStartsAtItsLevelAndIsSet() {
        val sent = mutableListOf<Pair<String, Int>>()
        compose.setContent {
            MaterialTheme { PcBrightnessSliders(listOf(panel), onSet = { id, level -> sent += id to level }) }
        }
        val slider = compose.onNodeWithContentDescription(text(R.string.home_item_brightness))
        slider.assertRangeInfoEquals(ProgressBarRangeInfo(60f, 0f..100f, 0))
        slider.performSemanticsAction(SemanticsActions.SetProgress) { it(25f) }
        compose.runOnIdle { assertEquals(listOf("panel" to 25), sent) }
    }

    @Test
    fun eachOfSeveralScreensHasItsNameAndSetsOnlyItself() {
        val sent = mutableListOf<Pair<String, Int>>()
        compose.setContent {
            MaterialTheme {
                PcBrightnessSliders(listOf(panel, dell, unnamed), onSet = { id, level -> sent += id to level })
            }
        }
        val slider = { name: String -> compose.onNodeWithContentDescription(text(R.string.pc_backlight_brightness, name)) }
        slider(text(R.string.pc_backlight_built_in)).assertRangeInfoEquals(ProgressBarRangeInfo(60f, 0f..100f, 0))
        slider(text(R.string.pc_backlight_external)).assertRangeInfoEquals(ProgressBarRangeInfo(80f, 0f..100f, 0))
        slider("Dell U2720Q").performSemanticsAction(SemanticsActions.SetProgress) { it(90f) }
        compose.runOnIdle { assertEquals(listOf("dell" to 90), sent) }
    }
}
