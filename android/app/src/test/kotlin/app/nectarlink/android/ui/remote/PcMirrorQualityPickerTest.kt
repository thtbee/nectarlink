// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.hardware.display.DisplayManager
import android.view.Display
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDisplayManager

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w792dp-h364dp-land")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcMirrorQualityPickerTest {
    @get:Rule val compose = createComposeRule()

    private fun addFastMode(sameSize: Boolean) {
        val manager = requireNotNull(RuntimeEnvironment.getApplication().getSystemService(DisplayManager::class.java))
        val current = manager.getDisplay(Display.DEFAULT_DISPLAY).mode
        val fast = ShadowDisplayManager.ModeBuilder.modeBuilder(current.modeId + 1)
            .setWidth(if (sameSize) current.physicalWidth else current.physicalWidth / 2)
            .setHeight(current.physicalHeight)
            .setRefreshRate(90f)
            .build()
        ShadowDisplayManager.setSupportedModes(Display.DEFAULT_DISPLAY, current, fast)
    }

    @Test
    fun highRateOnlyAppliesDuringPlaybackAndRestoresThePriorRequest() {
        addFastMode(sameSize = true)
        val playing = mutableStateOf(false)
        val fps = mutableIntStateOf(90)
        lateinit var window: Window
        compose.setContent {
            window = requireNotNull(LocalActivity.current).window
            PcScreenRefreshRate(fps.intValue, playing.value)
        }
        compose.runOnIdle {
            window.attributes = window.attributes.apply { preferredRefreshRate = 60f }
            playing.value = true
        }
        compose.runOnIdle {
            assertEquals(90f, window.attributes.preferredRefreshRate, 0f)
            fps.intValue = 30
        }
        compose.runOnIdle {
            assertEquals(60f, window.attributes.preferredRefreshRate, 0f)
            fps.intValue = 90
        }
        compose.runOnIdle {
            assertEquals(90f, window.attributes.preferredRefreshRate, 0f)
            playing.value = false
        }
        compose.runOnIdle { assertEquals(60f, window.attributes.preferredRefreshRate, 0f) }
    }

    @Test
    fun landscapePickerShowsBothNewOptionsAndAppliesThemTogether() {
        addFastMode(sameSize = true)
        var applied: Pair<Int, Int>? = null
        compose.setContent {
            MaterialTheme {
                PcMirrorQualityPicker(720, 30, {}) { resolution, fps -> applied = resolution to fps }
            }
        }
        compose.onNodeWithText("1440p").assertIsDisplayed().performClick()
        compose.onNodeWithText("90 fps").assertIsDisplayed().performClick()
        assertNull(applied)
        compose.onNodeWithText("Done").performClick()
        compose.runOnIdle { assertEquals(1440 to 90, applied) }
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-port")
    fun aFasterModeAtAnotherSizeIsExcludedAndCancelKeepsTheStream() {
        addFastMode(sameSize = false)
        var dismissed = false
        compose.setContent {
            MaterialTheme {
                PcMirrorQualityPicker(1080, 60, { dismissed = true }) { _, _ -> error("Unexpected apply") }
            }
        }
        compose.onNodeWithText("90 fps").assertDoesNotExist()
        compose.onNodeWithText("1440p").performScrollTo().performClick()
        compose.onNodeWithText("30 fps").performScrollTo().performClick()
        compose.onNodeWithText("Cancel").performClick()
        compose.runOnIdle { assertTrue(dismissed) }
    }
}
