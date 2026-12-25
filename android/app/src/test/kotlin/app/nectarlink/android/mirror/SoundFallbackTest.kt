// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.SoundFallback.PROMPT_QUIET_MS
import app.nectarlink.android.mirror.SoundFallback.Start
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundFallbackTest {
    @Test
    fun `the helper is tried while it hasn't failed`() {
        for (noPrompt in listOf(false, true)) {
            for (prompted in listOf(false, true)) {
                assertEquals(Start.Helper, SoundFallback.decide(noPrompt, failed = false, prompted = prompted))
            }
        }
    }

    @Test
    fun `app windows never get the prompt`() {
        assertFalse(SoundFallback.promptAfterFailure(noPrompt = true, prompted = false))
        assertEquals(Start.Refuse, SoundFallback.decide(noPrompt = true, failed = true, prompted = false))
        assertEquals(Start.Refuse, SoundFallback.decide(noPrompt = true, failed = true, prompted = true))
    }

    @Test
    fun `an older pc gets no second prompt while one is recent`() {
        // The first failure asks, as before.
        assertTrue(SoundFallback.promptAfterFailure(noPrompt = false, prompted = false))
        // Right after, every new app window would ask again: it doesn't (#1061).
        assertFalse(SoundFallback.promptAfterFailure(noPrompt = false, prompted = true))
    }

    @Test
    fun `phone sound right after a prompt tries the helper again instead of refusing`() {
        // Refusing answered the PC "the phone couldn't ask", which it took for
        // notifications being off, every time until Elevated restarted (#1327).
        assertEquals(Start.Helper, SoundFallback.decide(noPrompt = false, failed = true, prompted = true))
    }

    @Test
    fun `phone sound asked for after app windows failed goes straight to the prompt`() {
        assertEquals(Start.Prompt, SoundFallback.decide(noPrompt = false, failed = true, prompted = false))
    }

    @Test
    fun `phone sound is never refused in a helper run whose capture failed`() {
        // Runs far from any a real phone reaches, so other tests' state doesn't matter.
        val run = 2_000_001L
        var now = 1_000_000L
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run, nowMs = now))
        assertTrue("the first failure asks", SoundFallback.failed(noPrompt = false, run = run, nowMs = now))
        repeat(5) {
            now += 10_000L
            assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run, nowMs = now))
            assertFalse("no second prompt yet", SoundFallback.failed(noPrompt = false, run = run, nowMs = now))
        }
        // Once the last prompt has gone, the phone may ask again.
        now += PROMPT_QUIET_MS
        assertEquals(Start.Prompt, SoundFallback.start(noPrompt = false, run = run, nowMs = now))
        SoundFallback.prompted(run, now)
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run, nowMs = now + 1))
    }

    @Test
    fun `a helper capture with sound clears the failure`() {
        val run = 3_000_001L
        assertFalse("app windows' failure doesn't ask", SoundFallback.failed(noPrompt = true, run = run, nowMs = 5L))
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = true, run = run, nowMs = 6L))
        SoundFallback.recorded(run)
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = true, run = run, nowMs = 7L))
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run, nowMs = 7L))
    }

    @Test
    fun `a capture with sound that the user stopped still clears the failure`() {
        // Stopping clears MirrorService.sound before the capture thread ends, so
        // the end of a capture that worked used to leave the failure set: app
        // windows went without sound until Elevated restarted.
        val run = 4_000_001L
        assertFalse(SoundFallback.failed(noPrompt = true, run = run, nowMs = 10L))
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = true, run = run, nowMs = 11L))
        assertFalse(
            SoundFallback.ended(sentSound = true, stopped = true, soundOnly = false, noPrompt = false, run = run, nowMs = 12L),
        )
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = true, run = run, nowMs = 13L))
    }

    @Test
    fun `how a helper capture ended decides the failure`() {
        val run = 5_000_001L
        // Stopped before any sound, or sound with a shared screen: nothing counts.
        assertFalse(SoundFallback.ended(sentSound = false, stopped = true, soundOnly = true, noPrompt = false, run = run, nowMs = 0L))
        assertFalse(SoundFallback.ended(sentSound = false, stopped = false, soundOnly = false, noPrompt = false, run = run, nowMs = 0L))
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = true, run = run, nowMs = 1L))
        // The sound alone ended by itself before any sound: failed, and an older PC is asked.
        assertTrue(SoundFallback.ended(sentSound = false, stopped = false, soundOnly = true, noPrompt = false, run = run, nowMs = 2L))
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = true, run = run, nowMs = 3L))
        // Sound that ended by itself clears it too.
        assertFalse(SoundFallback.ended(sentSound = true, stopped = false, soundOnly = true, noPrompt = true, run = run, nowMs = 4L))
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = true, run = run, nowMs = 5L))
    }

    @Test
    fun `a new helper run tries again`() {
        val run = 1_000_001L
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = true, run = run, nowMs = 0L))
        assertFalse("app windows' failure doesn't ask", SoundFallback.failed(noPrompt = true, run = run, nowMs = 0L))
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = true, run = run, nowMs = 1L))
        assertEquals(Start.Prompt, SoundFallback.start(noPrompt = false, run = run, nowMs = 1L))
        SoundFallback.prompted(run, 1L)
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run, nowMs = 2L))
        // The helper restarted.
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run + 1, nowMs = 3L))
        assertTrue("an older pc's first failure asks", SoundFallback.failed(noPrompt = false, run = run + 1, nowMs = 3L))
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run + 1, nowMs = 4L))
    }

    @Test
    fun `an empty helper capture is tried once more, and only then counts`() {
        // The last session's capture can still hold the sound (#1327).
        assertTrue(SoundCapture.retryHelper(attempt = 0, sentSound = false, helperEnded = true))
        assertFalse(SoundCapture.retryHelper(attempt = 1, sentSound = false, helperEnded = true))
        // Sound came, or the PC or this phone ended it: nothing to retry.
        assertFalse(SoundCapture.retryHelper(attempt = 0, sentSound = true, helperEnded = true))
        assertFalse(SoundCapture.retryHelper(attempt = 0, sentSound = false, helperEnded = false))
    }

    @Test
    fun `an encoder failure stops the sound without counting against the helper`() {
        var failure: Exception? = null
        val sent = SoundCapture.encodeOrStop({ failure = it }) { throw IllegalStateException("the Opus encoder stopped taking sound") }
        // False, as when this side stops: the Elevated path then doesn't take
        // it for the helper ending, and doesn't ask the helper again.
        assertFalse(sent)
        assertEquals("the Opus encoder stopped taking sound", failure?.message)
        assertFalse(SoundCapture.retryHelper(attempt = 0, sentSound = false, helperEnded = sent))
        // A working encoder's answer passes through, and nothing is reported.
        failure = null
        assertTrue(SoundCapture.encodeOrStop({ failure = it }) { true })
        assertFalse(SoundCapture.encodeOrStop({ failure = it }) { false })
        assertEquals(null, failure)
    }
}
