// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Activity
import android.app.AlertDialog
import android.app.Application
import android.content.Intent
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowLooper
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** A no to a PC's request for the screen reaches the PC, which waits for it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class MirrorRefusedTest {
    private val refused = mutableListOf<String>()
    private val tellPc = MirrorConsentActivity.onRefused

    @Before
    fun listen() {
        // Long after any tap of a PC in another test: a tap here is the phone's owner's.
        ShadowSystemClock.advanceBy(Duration.ofDays(30))
        MirrorConsentActivity.onRefused = { _, pc -> refused += pc }
    }

    @After
    fun stopListening() {
        MirrorConsentActivity.onRefused = tellPc
    }

    private fun request(audio: Boolean, soundOnly: Boolean = false) =
        MirrorRequest(pcId = "pc", maxSize = 1920, fps = 60, bitrate = 8_000_000, audio = audio, soundOnly = soundOnly)

    private fun open(request: MirrorRequest) =
        Robolectric.buildActivity(MirrorConsentActivity::class.java, request.toIntent(Intent())).setup()

    private fun press(button: Int) {
        (ShadowDialog.getLatestDialog() as AlertDialog).getButton(button).performClick()
        ShadowLooper.idleMainLooper()
    }

    /** Android's own prompt ends with [result]. */
    private fun answer(screen: Activity, result: Int, data: Intent?) {
        val prompt = shadowOf(screen).nextStartedActivityForResult
        shadowOf(screen).receiveResult(prompt.intent, result, data)
    }

    @Test
    fun cancelInOurOwnQuestionTellsThePc() {
        val screen = open(request(audio = true)).get()
        press(AlertDialog.BUTTON_NEGATIVE)
        assertEquals(listOf("pc"), refused)
        assertTrue(screen.isFinishing)
    }

    @Test
    fun aNoInAndroidsPromptTellsThePc() {
        val screen = open(request(audio = false)).get()
        assertTrue("still asking", refused.isEmpty())
        answer(screen, Activity.RESULT_CANCELED, null)
        assertEquals(listOf("pc"), refused)
        assertTrue(screen.isFinishing)
    }

    @Test
    fun aYesTellsNothing() {
        val screen = open(request(audio = false)).get()
        answer(screen, Activity.RESULT_OK, Intent())
        assertTrue(refused.isEmpty())
        assertTrue(screen.isFinishing)
    }

    @Test
    fun turningThePhoneIsNoAnswer() {
        val screen = open(request(audio = true))
        screen.recreate()
        assertTrue(refused.isEmpty())
        assertFalse(screen.get().isFinishing)
    }

    @Test
    fun theSoundAloneIsLeftToThePcsOwnLimit() {
        // No window waits for it there, and the PC gives up after two minutes.
        open(request(audio = true, soundOnly = true))
        press(AlertDialog.BUTTON_NEGATIVE)
        assertTrue(refused.isEmpty())
    }
}
