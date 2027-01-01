// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.R
import app.nectarlink.android.mirror.MirrorRequests.Step
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a PC's mirror request reaches Android's prompt: by itself with asking off, asking with it on (#1420, #1435). */
class MirrorConsentTest {
    private fun byHelper(
        available: Boolean = true,
        inForeground: Boolean = false,
        askOn: Boolean = false,
        noPrompt: Boolean = false,
        promptWaived: Boolean = true,
    ) = MirrorRequests.openByHelper(available, inForeground, askOn, noPrompt, promptWaived)

    @Test
    fun theHelperOpensARequestWithAskingOffAndThePromptWaived() {
        assertTrue(byHelper())
    }

    @Test
    fun theGooglePlayBuildAlwaysWaitsForATap() {
        assertFalse(byHelper(available = false))
    }

    @Test
    fun aPcTheUserWantsAskedWaitsForATap() {
        assertFalse(byHelper(askOn = true))
    }

    @Test
    fun androidsPromptNeverPopsUpUninvited() {
        // PROJECT_MEDIA not allowed (Elevated never granted it, or it was given back).
        assertFalse(byHelper(promptWaived = false))
    }

    @Test
    fun theOpenAppAndQuietRequestsGoTheirOwnWay() {
        // In front, the consent screen opens by itself.
        assertFalse(byHelper(inForeground = true))
        // A request that goes without rather than ask never asks at all.
        assertFalse(byHelper(noPrompt = true))
    }

    @Test
    fun openedByTheHelperItSharesAtOnceSoundAndAll() {
        assertEquals(Step.Share, MirrorRequests.firstStep(audio = false, openedUnasked = false, byHelper = true, askOn = false))
        assertEquals(Step.Share, MirrorRequests.firstStep(audio = true, openedUnasked = false, byHelper = true, askOn = false))
    }

    @Test
    fun openedByItselfItAsksOnlyAPcTheUserWantsAsked() {
        assertEquals(Step.Ask, MirrorRequests.firstStep(audio = false, openedUnasked = true, byHelper = false, askOn = true))
        // Asking off: no Allow or Cancel of NectarLink's own (#1435).
        assertEquals(Step.Share, MirrorRequests.firstStep(audio = false, openedUnasked = true, byHelper = false, askOn = false))
        // Asking turned on after the helper opened it still asks.
        assertEquals(Step.Ask, MirrorRequests.firstStep(audio = false, openedUnasked = false, byHelper = true, askOn = true))
    }

    @Test
    fun theSoundIsExplainedOtherwise() {
        assertEquals(
            Step.ExplainSound,
            MirrorRequests.firstStep(audio = true, openedUnasked = false, byHelper = false, askOn = false, canCaptureSound = false),
        )
        assertEquals(Step.ExplainSound, MirrorRequests.firstStep(audio = true, openedUnasked = true, byHelper = false, askOn = true))
        assertEquals(Step.ExplainSound, MirrorRequests.firstStep(audio = true, openedUnasked = false, byHelper = true, askOn = true))
    }

    /** "Always allow this PC" promises no more questions: only Android's own is left, as after an Allow in the notification. */
    @Test
    fun alwaysAllowNeverAsksMoreThanAllow() {
        for (audio in listOf(false, true)) for (canCapture in listOf(false, true)) for (play in listOf(false, true)) {
            fun step(answered: Boolean) = MirrorRequests.firstStep(
                audio, openedUnasked = false, byHelper = false, askOn = false,
                canCaptureSound = canCapture, play = play, answered = answered,
            )
            assertEquals("audio $audio, may record $canCapture, play $play", step(answered = true), step(answered = false))
        }
    }

    @Test
    fun withAskingOffTheRequestSaysAndroidWantsTheTap() {
        assertEquals(R.string.mirror_request_text_android, MirrorRequests.requestText(soundOnly = false, askOn = false))
        assertEquals(R.string.mirror_request_text, MirrorRequests.requestText(soundOnly = false, askOn = true))
        // The sound's line says already that Android asks.
        assertEquals(R.string.mirror_request_text_sound, MirrorRequests.requestText(soundOnly = true, askOn = false))
        assertEquals(R.string.mirror_ask_sound_text, MirrorRequests.requestText(soundOnly = true, askOn = true))
    }

    @Test
    fun aTappedRequestGoesStraightToAndroidsPrompt() {
        assertEquals(Step.Share, MirrorRequests.firstStep(audio = false, openedUnasked = false, byHelper = false, askOn = true))
        assertEquals(Step.Share, MirrorRequests.firstStep(audio = false, openedUnasked = false, byHelper = false, askOn = false))
    }

    @Test
    fun aTapOnTheRequestAsksWhereAndroidDoesnt() {
        assertEquals(
            Step.Ask,
            MirrorRequests.firstStep(audio = false, openedUnasked = false, byHelper = false, askOn = true, promptWaived = true),
        )
        // Nor in the Play build while Elevated runs: the screen goes through that.
        assertEquals(
            Step.Ask,
            MirrorRequests.firstStep(audio = false, openedUnasked = false, byHelper = false, askOn = true, play = true, elevated = true),
        )
    }

    @Test
    fun anAnswerInTheNotificationIsntAskedForAgain() {
        fun answered(audio: Boolean, canCaptureSound: Boolean = true, play: Boolean = false) = MirrorRequests.firstStep(
            audio, openedUnasked = false, byHelper = false, askOn = false, canCaptureSound = canCaptureSound, play = play, answered = true,
        )
        assertEquals(Step.Share, answered(audio = false))
        assertEquals(Step.Share, answered(audio = true))
        // Android asks for the sound's permission next, so it's explained first.
        assertEquals(Step.ExplainSound, answered(audio = true, canCaptureSound = false))
        assertEquals(Step.ExplainSound, answered(audio = true, play = true))
    }

    @Test
    fun waivedPromptWithAskingOffSkipsSoundExplanationEvenWhenAppIsOpen() {
        // App in foreground opens MirrorConsentActivity directly (byHelper = false, openedUnasked = true, #1478 / #1453).
        assertEquals(
            Step.Share,
            MirrorRequests.firstStep(audio = true, openedUnasked = true, byHelper = false, askOn = false, promptWaived = true),
        )
        assertEquals(
            Step.Share,
            MirrorRequests.firstStep(audio = true, openedUnasked = false, byHelper = false, askOn = false, promptWaived = true),
        )
        // Turning asking on still explains sound (or asks without sound), even when waived.
        assertEquals(
            Step.ExplainSound,
            MirrorRequests.firstStep(audio = true, openedUnasked = true, byHelper = false, askOn = true, promptWaived = true),
        )
        assertEquals(
            Step.Ask,
            MirrorRequests.firstStep(audio = false, openedUnasked = true, byHelper = false, askOn = true, promptWaived = true),
        )
        // Without a waived prompt, the sound is explained until its permission is there.
        assertEquals(
            Step.ExplainSound,
            MirrorRequests.firstStep(
                audio = true, openedUnasked = true, byHelper = false, askOn = false, promptWaived = false, canCaptureSound = false,
            ),
        )
    }

    @Test
    fun playBuildAndMissingSoundAccessOnTappedNotificationKeepSoundExplanation() {
        // Play build never skips the sound explanation even if promptWaived is passed.
        assertEquals(
            Step.ExplainSound,
            MirrorRequests.firstStep(
                audio = true,
                openedUnasked = true,
                byHelper = false,
                askOn = false,
                promptWaived = true,
                canCaptureSound = true,
                play = true,
            ),
        )
        assertEquals(
            Step.ExplainSound,
            MirrorRequests.firstStep(
                audio = true,
                openedUnasked = false,
                byHelper = false,
                askOn = false,
                promptWaived = true,
                canCaptureSound = true,
                play = true,
            ),
        )
        // Tapped notification with missing sound access keeps ExplainSound before asking RECORD_AUDIO.
        assertEquals(
            Step.ExplainSound,
            MirrorRequests.firstStep(
                audio = true,
                openedUnasked = false,
                byHelper = false,
                askOn = false,
                promptWaived = true,
                canCaptureSound = false,
                play = false,
            ),
        )
        // Unasked foreground open with waived prompt skips ExplainSound even without sound access (quiet share).
        assertEquals(
            Step.Share,
            MirrorRequests.firstStep(
                audio = true,
                openedUnasked = true,
                byHelper = false,
                askOn = false,
                promptWaived = true,
                canCaptureSound = false,
                play = false,
            ),
        )
        // Tapped notification when sound access is already available skips ExplainSound under waived no-ask.
        assertEquals(
            Step.Share,
            MirrorRequests.firstStep(
                audio = true,
                openedUnasked = false,
                byHelper = false,
                askOn = false,
                promptWaived = true,
                canCaptureSound = true,
                play = false,
            ),
        )
    }
}
