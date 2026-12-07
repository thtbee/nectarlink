// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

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
    fun `an older pc gets the prompt once per helper run`() {
        // The first failure asks, as before.
        assertTrue(SoundFallback.promptAfterFailure(noPrompt = false, prompted = false))
        // After that, every new app window would ask again: it doesn't (#1061).
        assertFalse(SoundFallback.promptAfterFailure(noPrompt = false, prompted = true))
        assertEquals(Start.Refuse, SoundFallback.decide(noPrompt = false, failed = true, prompted = true))
    }

    @Test
    fun `phone sound asked for after app windows failed goes straight to the prompt`() {
        assertEquals(Start.Prompt, SoundFallback.decide(noPrompt = false, failed = true, prompted = false))
    }

    @Test
    fun `a new helper run tries again`() {
        // Runs far from any a real phone reaches, so other tests' state doesn't matter.
        val run = 1_000_001L
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = true, run = run))
        assertFalse("app windows' failure doesn't ask", SoundFallback.failed(noPrompt = true, run = run))
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = true, run = run))
        assertEquals(Start.Prompt, SoundFallback.start(noPrompt = false, run = run))
        SoundFallback.prompted(run)
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = false, run = run))
        // The helper restarted.
        assertEquals(Start.Helper, SoundFallback.start(noPrompt = false, run = run + 1))
        assertTrue("an older pc's first failure asks", SoundFallback.failed(noPrompt = false, run = run + 1))
        assertEquals(Start.Refuse, SoundFallback.start(noPrompt = false, run = run + 1))
    }
}
