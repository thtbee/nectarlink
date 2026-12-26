// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

import app.nectarlink.android.recorder.MicWatch.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MicWatchTest {
    @Test
    fun `a microphone that never opens is given up after a second`() {
        val mic = MicWatch(startMs = 0)
        val verdicts = (20L..1_000L step 20).map { mic.missed(it) }
        assertEquals(Verdict.GiveUp, verdicts.last())
        assertEquals(1, verdicts.count { it == Verdict.GiveUp })
        assertTrue(verdicts.count { it == Verdict.Reopen } in 2..4)
        assertFalse(mic.heardAny)
    }

    @Test
    fun `one that goes away is opened again at once, and given up later`() {
        val mic = MicWatch(startMs = 0)
        mic.heard(60_000)
        assertEquals(Verdict.Reopen, mic.missed(60_020))
        assertEquals(Verdict.Wait, mic.missed(60_040))
        mic.heard(60_200)
        assertEquals(Verdict.GiveUp, mic.missed(60_200 + MicWatch.LOST_AFTER_MS))
        assertTrue(mic.heardAny)
    }

    @Test
    fun `a pause doesn't count as silence`() {
        val mic = MicWatch(startMs = 0)
        mic.heard(1_000)
        mic.resting(500_000)
        assertEquals(Verdict.Reopen, mic.missed(500_020))
    }
}
