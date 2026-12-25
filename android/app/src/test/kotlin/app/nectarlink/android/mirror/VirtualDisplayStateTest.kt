// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VirtualDisplayStateTest {
    @Test
    fun externalPauseThenResumeAsksForCaptureRestart() {
        val state = VirtualDisplayState()
        val gen = state.nextGeneration()
        state.resetFrameClock(1_000L)

        // A stray resume without a prior pause does not restart capture.
        assertFalse(state.onResumed(gen, 1_100L))

        // External pause (e.g. system screen recorder starts) then resume restarts capture once.
        assertTrue(state.onPaused(gen, 2_000L))
        assertTrue(state.onResumed(gen, 5_000L))
        assertFalse(state.onResumed(gen, 5_100L))
    }

    @Test
    fun ownSurfaceSwapDoesNotTriggerARebuildLoop() {
        val state = VirtualDisplayState(swapGraceMs = 250L)
        val gen = state.nextGeneration()
        state.resetFrameClock(1_000L)

        // During our own resize surface detach/reattach, Android's onPaused/onResumed are ignored.
        state.beginSurfaceSwap()
        assertFalse(state.onPaused(gen, 1_010L))
        state.endSurfaceSwap(1_020L)
        // Even an onPaused queued slightly after endSurfaceSwap within the grace window is ignored.
        assertFalse(state.onPaused(gen, 1_100L))
        assertFalse(state.onResumed(gen, 1_120L))

        // An onPaused whose timestamp was sampled just before endSurfaceSwap (negative delta) is also ignored.
        assertFalse(state.onPaused(gen, 1_015L))
        assertFalse(state.onResumed(gen, 1_025L))

        // Past the grace window, a real external pause is detected normally.
        assertTrue(state.onPaused(gen, 1_300L))
        assertTrue(state.onResumed(gen, 2_000L))
    }

    @Test
    fun staleDisplayGenerationCallbacksAreIgnored() {
        val state = VirtualDisplayState()
        val oldGen = state.nextGeneration()
        val newGen = state.nextGeneration()

        assertFalse(state.isCurrent(oldGen))
        assertTrue(state.isCurrent(newGen))
        assertFalse(state.onPaused(oldGen, 1_000L))
        assertFalse(state.onResumed(oldGen, 2_000L))
    }

    @Test
    fun stallWatchdogLogsOnceWhenActiveAndNeverWhilePaused() {
        val state = VirtualDisplayState(stallLogMs = 5_000L)
        val gen = state.nextGeneration()
        state.resetFrameClock(1_000L)

        assertFalse(state.checkStall(5_999L))
        assertTrue(state.checkStall(6_000L))
        // Logged once per stall until frames resume.
        assertFalse(state.checkStall(12_000L))

        // A new frame resets the watchdog.
        state.onFrame(13_000L)
        assertFalse(state.checkStall(17_999L))
        assertTrue(state.checkStall(18_000L))

        // While paused, no stall warning fires.
        assertTrue(state.onPaused(gen, 19_000L))
        assertFalse(state.checkStall(30_000L))
        assertTrue(state.onResumed(gen, 31_000L))
        assertFalse(state.checkStall(35_999L))
        assertTrue(state.checkStall(36_000L))
    }
}
