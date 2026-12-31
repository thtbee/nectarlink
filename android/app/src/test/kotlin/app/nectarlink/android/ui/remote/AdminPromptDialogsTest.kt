// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import app.nectarlink.android.R
import app.nectarlink.android.core.AdminCodeAsk
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The administrator prompt on the phone: when it can be allowed and tapped, and when a code can be typed. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w411dp-h891dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class AdminPromptDialogsTest {
    @get:Rule val compose = createComposeRule()

    private fun text(id: Int, vararg args: Any) = RuntimeEnvironment.getApplication().getString(id, *args)
    private val allow = text(R.string.pc_secure_desktop_allow)

    private var picture by mutableStateOf<ImageBitmap?>(null)
    private var live by mutableStateOf(true)
    private var armed by mutableStateOf(false)
    private var allowed = 0
    private val taps = mutableListOf<Pair<Float, Float>>()

    private fun showPrompt() = compose.setContent {
        MaterialTheme {
            AdminPromptView("Prompt", picture, live, armed, asking = false, { allowed++ }, {}, { x, y -> taps += x to y })
        }
    }

    @Test
    fun allowWaitsForALivePictureAndAMoment() {
        compose.mainClock.autoAdvance = false
        showPrompt()
        compose.mainClock.advanceTimeBy(ALLOW_AFTER_MS + 100)
        compose.onNodeWithText(allow).assertIsNotEnabled()

        picture = ImageBitmap(160, 90)
        compose.mainClock.advanceTimeBy(100)
        compose.onNodeWithText(allow).assertIsEnabled()

        live = false
        compose.mainClock.advanceTimeBy(100)
        compose.onNodeWithText(allow).assertIsNotEnabled()
    }

    @Test
    fun aPromptThatJustCameUpCantBeAllowedYet() {
        compose.mainClock.autoAdvance = false
        picture = ImageBitmap(160, 90)
        showPrompt()
        compose.mainClock.advanceTimeBy(ALLOW_AFTER_MS / 2)
        compose.onNodeWithText(allow).assertIsNotEnabled()
        compose.mainClock.advanceTimeBy(ALLOW_AFTER_MS)
        compose.onNodeWithText(allow).assertIsEnabled().performClick()
        assertEquals(1, allowed)
    }

    @Test
    fun thePictureTakesTapsOnlyOnceAllowedAndWhileLive() {
        picture = ImageBitmap(160, 90)
        showPrompt()
        fun tap() {
            compose.onNodeWithTag("admin-prompt-picture").performTouchInput { click(center) }
            compose.mainClock.advanceTimeBy(500)
            compose.waitForIdle()
        }
        tap()
        assertTrue(taps.isEmpty())
        armed = true
        compose.waitForIdle()
        tap()
        assertEquals(1, taps.size)
        assertEquals(0.5f, taps.single().first, 0.01f)
        assertEquals(0.5f, taps.single().second, 0.01f)
        live = false
        compose.waitForIdle()
        tap()
        assertEquals(1, taps.size)
    }

    @Test
    fun noCodeCanBeTypedWhileDebuggingIsOn() {
        var debugging by mutableStateOf(true)
        val codes = mutableListOf<String>()
        compose.setContent {
            MaterialTheme { AdminCodeDialog(AdminCodeAsk("pc", false, false), "Desk", debugging, { codes += it }, {}, {}) }
        }
        val field = text(R.string.pc_secure_desktop_enroll_field)
        compose.onNodeWithText(field).assertIsNotEnabled()
        compose.onNodeWithText(text(R.string.elevated_open_developer)).assertExists()

        debugging = false
        compose.waitForIdle()
        compose.onNodeWithText(text(R.string.elevated_open_developer)).assertDoesNotExist()
        compose.onNodeWithText(field).performTextInput("12 34-56")
        assertEquals(listOf("123456"), codes)
    }
}
