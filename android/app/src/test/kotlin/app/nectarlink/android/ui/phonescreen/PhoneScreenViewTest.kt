// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.phonescreen.PhoneScreenSession.State
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PhoneScreenEnd
import app.nectarlink.core.TouchPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What the device that looks shows and sends. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35], qualifiers = "w800dp-h1000dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneScreenViewTest {
    @get:Rule
    val compose = createComposeRule()

    private val sent = mutableListOf<MirrorInputEvent>()
    private var state by mutableStateOf<State>(State.Live)
    private var aspect by mutableStateOf(0.5f)
    private var asked = 0
    private var stoppedMine = 0
    private var closed = 0

    private fun show(width: Int, height: Int, touch: Boolean = true, several: Boolean = true) = compose.setContent {
        MaterialTheme {
            Box(Modifier.size(width.dp, height.dp)) {
                PhoneScreenView(
                    name = "Pixel 9",
                    seenBy = "Tab S9",
                    state = state,
                    touch = touch,
                    several = several,
                    picture = { modifier, onAspect ->
                        LaunchedEffect(aspect) { onAspect(aspect) }
                        Box(modifier)
                    },
                    onInput = { sent += it },
                    onAskAgain = { asked++ },
                    onStopMine = { stoppedMine++ },
                    onClose = { closed++ },
                )
            }
        }
    }

    private val buttons = listOf("Back", "Home", "Recents", "Keyboard", "Close")

    @Test
    fun theFiveButtonsAreNamedAndSendTheirKeys() {
        show(400, 800)
        buttons.forEach { compose.onNodeWithContentDescription(it).assertIsDisplayed().assertHasClickAction() }
        listOf("Back", "Home", "Recents").forEach { compose.onNodeWithContentDescription(it).performClick() }
        assertEquals(listOf("back", "home", "recents"), sent.map { (it as MirrorInputEvent.Key).key })
        compose.onNodeWithContentDescription("Close").performClick()
        assertEquals(1, closed)
    }

    @Test
    fun underThePictureUprightAndBesideItSideways() {
        show(400, 800)
        val picture = compose.onNodeWithTag(PICTURE_TAG).getUnclippedBoundsInRoot()
        assertTrue(buttons.all { compose.onNodeWithContentDescription(it).getUnclippedBoundsInRoot().top >= picture.bottom })
    }

    @Test
    fun besideThePictureOnATabletHeldSideways() {
        show(800, 500)
        val picture = compose.onNodeWithTag(PICTURE_TAG).getUnclippedBoundsInRoot()
        assertTrue(buttons.all { compose.onNodeWithContentDescription(it).getUnclippedBoundsInRoot().left >= picture.right })
        assertEquals("the whole height", 500.dp, picture.bottom - picture.top)
    }

    private fun tapsLandWhereTheFingerIs() {
        for ((x, y) in listOf(0.25f to 0.75f, 0.9f to 0.1f)) {
            sent.clear()
            compose.onNodeWithTag(PICTURE_TAG).performTouchInput {
                down(Offset(width * x, height * y))
                up()
            }
            val taps = sent.filterIsInstance<MirrorInputEvent.Touch>()
            assertEquals(listOf(TouchPhase.DOWN, TouchPhase.UP), taps.map { it.action })
            taps.forEach {
                assertEquals(x, it.x, 0.01f)
                assertEquals(y, it.y, 0.01f)
            }
        }
    }

    @Test
    fun aTouchLandsWhereTheFingerIsAlsoOnceThePhoneTurns() {
        show(400, 800)
        tapsLandWhereTheFingerIs()
        aspect = 2f
        compose.waitForIdle()
        val picture = compose.onNodeWithTag(PICTURE_TAG).getUnclippedBoundsInRoot()
        assertEquals("the whole picture fits", 400.dp, picture.right - picture.left)
        assertEquals(200f, (picture.bottom - picture.top).value, 1f)
        tapsLandWhereTheFingerIs()
    }

    @Test
    fun twoFingersGoOverAsTwo() {
        show(400, 800)
        compose.onNodeWithTag(PICTURE_TAG).performTouchInput {
            down(0, Offset(width * 0.4f, height * 0.5f))
            down(1, Offset(width * 0.6f, height * 0.5f))
            up(0)
            up(1)
        }
        val fingers = sent.filterIsInstance<MirrorInputEvent.Touch>()
        assertEquals(setOf(0, 1), fingers.map { it.pointer.toInt() }.toSet())
        assertEquals(2, fingers.count { it.action == TouchPhase.UP })
    }

    @Test
    fun aPhoneThatCantBeTouchedIsOnlySeen() {
        show(400, 800, touch = false)
        compose.onNodeWithText("View only. To use it, turn on Assist on Pixel 9, then ask again").assertIsDisplayed()
        buttons.dropLast(1).forEach { compose.onAllNodesWithContentDescription(it).assertCountEquals(0) }
        compose.onNodeWithTag(PICTURE_TAG).performTouchInput {
            down(center)
            up()
        }
        assertTrue(sent.isEmpty())
        compose.onNodeWithContentDescription("Close").assertIsDisplayed()
    }

    /** Before the yes there's nothing to touch, and no picture's controls. */
    @Test
    fun whileItAsksThereIsOnlyCancel() {
        state = State.Asking
        show(400, 800)
        compose.onNodeWithText("Tap Allow on Pixel 9").assertIsDisplayed()
        buttons.forEach { compose.onAllNodesWithContentDescription(it).assertCountEquals(0) }
        compose.onNodeWithTag(PICTURE_TAG).performTouchInput {
            down(Offset(5f, 5f))
            up()
        }
        assertTrue(sent.isEmpty())
        compose.onNodeWithText("Cancel").performClick()
        assertEquals(1, closed)
    }

    @Test
    fun everyNoSaysWhatToDo() {
        show(400, 800)
        val titles = mapOf(
            PhoneScreenEnd.REFUSED to "Pixel 9 said no",
            PhoneScreenEnd.NO_ANSWER to "Nobody answered on Pixel 9",
            PhoneScreenEnd.LOCKED to "Pixel 9 is locked",
            PhoneScreenEnd.STOPPED to "Pixel 9 stopped sharing",
            PhoneScreenEnd.TIME_UP to "Pixel 9 stopped by itself",
            PhoneScreenEnd.LEFT to "You left the screen of Pixel 9",
            PhoneScreenEnd.NOT_LOCAL to "Use the same Wi-Fi",
            PhoneScreenEnd.FAILED to "Pixel 9 couldn't show its screen",
            PhoneScreenEnd.LOST to "Lost Pixel 9",
            PhoneScreenEnd.PAUSED to "Wait before you ask again",
            PhoneScreenEnd.BUSY to "Pixel 9 is busy",
            PhoneScreenEnd.SEES_YOURS to "Tab S9 sees your screen",
            PhoneScreenEnd.CANT_ASK to "Pixel 9 can't ask now",
            PhoneScreenEnd.OFF to "Pixel 9 doesn't take this question",
            PhoneScreenEnd.TOO_OLD to "Update NectarLink on Pixel 9",
        )
        assertEquals(PhoneScreenEnd.entries.toSet(), titles.keys)
        val dead = setOf(PhoneScreenEnd.PAUSED, PhoneScreenEnd.OFF, PhoneScreenEnd.TOO_OLD)
        for ((why, title) in titles) {
            state = State.Over(why)
            compose.waitForIdle()
            compose.onNodeWithText(title).assertIsDisplayed()
            compose.onNodeWithText("Close").assertIsDisplayed()
            compose.onAllNodesWithContentDescription("Home").assertCountEquals(0)
            val before = asked
            when (why) {
                in dead -> Unit
                PhoneScreenEnd.SEES_YOURS -> compose.onNodeWithText("Stop sharing").performClick()
                else -> compose.onNodeWithText("Ask again").performClick()
            }
            assertEquals(title, if (why in dead || why == PhoneScreenEnd.SEES_YOURS) before else before + 1, asked)
        }
        assertEquals(1, stoppedMine)
    }

    /** No screenshot and no recording of the other phone, and nothing of it for whoever sees this device's screen. */
    @Test
    fun theWindowIsASecureOne() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val viewer = org.robolectric.Robolectric.buildActivity(PhoneScreenActivity::class.java, PhoneScreenActivity.intent(app, "pixel"))
        val flags = viewer.create().get().window.attributes.flags
        assertTrue(flags and android.view.WindowManager.LayoutParams.FLAG_SECURE != 0)
    }

    @Test
    fun typingGoesOverAsItChanges() {
        val typed = mutableListOf<MirrorInputEvent>()
        sendTyping("teh", "the ", typed::add)
        assertEquals(
            listOf(MirrorInputEvent.Key("backspace"), MirrorInputEvent.Key("backspace"), MirrorInputEvent.Text("he ")),
            typed,
        )
    }
}
