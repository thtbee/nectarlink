// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.Manifest
import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.AdminCodeAsk
import app.nectarlink.android.ui.pairing.ANSWER_DELAY_MS
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The administrator prompt on the phone: when it can be answered, and when a code can be typed. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w411dp-h891dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class AdminPromptDialogsTest {
    @get:Rule val compose = createComposeRule()

    private fun text(id: Int, vararg args: Any) = RuntimeEnvironment.getApplication().getString(id, *args)
    private val yes = text(R.string.pc_secure_desktop_yes)
    private val no = text(R.string.pc_secure_desktop_no)

    private var picture by mutableStateOf<ImageBitmap?>(null)
    private var live by mutableStateOf(true)
    private var answered by mutableStateOf(false)
    private var asking by mutableStateOf(false)
    private var finger by mutableStateOf<String?>(null)
    private val pressed = mutableListOf<String>()

    /** A phone grants it with the app. */
    @Before
    fun mayHideOtherAppsWindows() =
        shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(Manifest.permission.HIDE_OVERLAY_WINDOWS)

    /**
     * A dialog's window gets the size it asks for, as on a phone. Robolectric otherwise makes it as
     * wide as the screen, so each layout measures the dialog at two widths, and a text field in it
     * never lets Compose get idle.
     */
    @Before
    fun windowsGetTheSizeTheyAskFor() {
        System.setProperty(USE_REQUESTED_SIZE, "true")
    }

    @After
    fun windowsBackToRobolectricsSize() {
        System.clearProperty(USE_REQUESTED_SIZE)
    }

    private fun showPrompt() = compose.setContent {
        MaterialTheme {
            AdminPromptView("Prompt", picture, live, answered, asking, null, { pressed += "yes" }, { pressed += "no" }, {}, finger)
        }
    }

    private fun assertOpen(open: Boolean) {
        // With the clock stopped, nobody else tells Compose what changed here.
        Snapshot.sendApplyNotifications()
        compose.mainClock.advanceTimeBy(100)
        for (button in listOf(yes, no)) compose.onNodeWithText(button).run { if (open) assertIsEnabled() else assertIsNotEnabled() }
    }

    @Test
    fun anAnswerWaitsForALivePictureAndIsGivenOnce() {
        compose.mainClock.autoAdvance = false
        showPrompt()
        compose.mainClock.advanceTimeBy(ANSWER_DELAY_MS + 100)
        assertOpen(false)
        picture = ImageBitmap(160, 90)
        assertOpen(true)
        live = false
        assertOpen(false)
        live = true
        answered = true
        assertOpen(false)
    }

    @Test
    fun aPromptThatJustCameUpCantBeAnsweredYet() {
        compose.mainClock.autoAdvance = false
        picture = ImageBitmap(160, 90)
        showPrompt()
        compose.mainClock.advanceTimeBy(ANSWER_DELAY_MS / 2)
        assertOpen(false)
        compose.mainClock.advanceTimeBy(ANSWER_DELAY_MS)
        assertOpen(true)
        compose.onNodeWithText(yes).performClick()
        compose.onNodeWithText(no).performClick()
        assertEquals(listOf("yes", "no"), pressed)
    }

    @Test
    fun noStaysThereWhileAFingerIsAskedFor() {
        picture = ImageBitmap(160, 90)
        asking = true
        showPrompt()
        compose.mainClock.advanceTimeBy(ANSWER_DELAY_MS + 100)
        compose.waitForIdle()
        compose.onNodeWithText(yes).assertIsNotEnabled()
        compose.onNodeWithText(no).assertIsEnabled().performClick()
        assertEquals(listOf("no"), pressed)
    }

    @Test
    fun theFingerIsAskedForRightAboveTheButtons() {
        picture = ImageBitmap(160, 90)
        showPrompt()
        compose.mainClock.advanceTimeBy(ANSWER_DELAY_MS + 100)
        compose.onNodeWithText("Touch the sensor").assertDoesNotExist()
        asking = true
        finger = "Touch the sensor"
        compose.waitForIdle()
        val ask = compose.onNodeWithText("Touch the sensor").assertIsDisplayed().getUnclippedBoundsInRoot()
        val button = compose.onNodeWithText(yes).getUnclippedBoundsInRoot()
        assertTrue("$ask above $button", ask.bottom <= button.top && button.top - ask.bottom < 48.dp)
    }

    @Test
    fun theCodeBoxOpensOnlyOnceItsOwnerSaysSo() {
        var opened = 0
        compose.setContent { MaterialTheme { AdminCodeOffer("Desk", { opened++ }, {}) } }
        compose.onNodeWithText(text(R.string.pc_secure_desktop_enroll_field)).assertDoesNotExist()
        compose.mainClock.advanceTimeBy(ANSWER_DELAY_MS + 100)
        compose.waitForIdle()
        compose.onNodeWithText(text(R.string.pc_secure_desktop_enroll_open)).performClick()
        assertEquals(1, opened)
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

private const val USE_REQUESTED_SIZE = "robolectric.windowManager.useRequestedSize"
