// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Tracks a [android.hardware.display.VirtualDisplay]'s pause/resume lifecycle and frame
 * stalls (#1435).
 *
 * Detaching and reattaching the encoder surface on resize also makes Android fire
 * `onPaused` / `onResumed`; bracketing our own swap with [beginSurfaceSwap] and
 * [endSurfaceSwap] keeps those from triggering a rebuild loop. An external `onPaused`
 * followed by `onResumed` (such as the phone's own screen recorder starting and
 * stopping) asks the encoder loop to rebuild the display/surface so frames flow again.
 */
internal class VirtualDisplayState(
    private val swapGraceMs: Long = SWAP_GRACE_MS,
    private val stallLogMs: Long = STALL_LOG_MS,
) {
    private var generation = 0
    private var swapping = false
    private var hasSwapEnded = false
    private var swapEndedAtMs = 0L
    private var paused = false
    private var lastFrameAtMs = 0L
    private var frameClockStarted = false
    private var stallLogged = false

    /** Starts a new VirtualDisplay generation; callbacks from older displays are ignored. */
    @Synchronized
    fun nextGeneration(): Int {
        paused = false
        hasSwapEnded = false
        stallLogged = false
        return ++generation
    }

    @Synchronized
    fun isCurrent(gen: Int): Boolean = gen == generation

    /** Marks the start of our own surface detach/reattach (resize, restart, or shutdown). */
    @Synchronized
    fun beginSurfaceSwap() {
        swapping = true
        stallLogged = false
    }

    /** Marks the end of our own surface reattach at [nowMs] (monotonic clock). */
    @Synchronized
    fun endSurfaceSwap(nowMs: Long) {
        swapping = false
        hasSwapEnded = true
        swapEndedAtMs = nowMs
        lastFrameAtMs = nowMs
        frameClockStarted = true
        stallLogged = false
    }

    /** Starts or resets the stall watchdog clock at [nowMs] without arming swap suppression. */
    @Synchronized
    fun resetFrameClock(nowMs: Long) {
        swapping = false
        lastFrameAtMs = nowMs
        frameClockStarted = true
        stallLogged = false
    }

    /**
     * Records `VirtualDisplay.Callback.onPaused` for display [gen].
     * Returns true if this was an external pause (not our own surface swap).
     */
    @Synchronized
    fun onPaused(gen: Int, nowMs: Long): Boolean {
        if (gen != generation) return false
        if (swapping || (hasSwapEnded && nowMs - swapEndedAtMs < swapGraceMs)) return false
        paused = true
        stallLogged = false
        return true
    }

    /**
     * Records `VirtualDisplay.Callback.onResumed` for display [gen].
     * Returns true if the display was externally paused and capture should be restarted.
     */
    @Synchronized
    fun onResumed(gen: Int, nowMs: Long): Boolean {
        if (gen != generation || !paused) return false
        paused = false
        lastFrameAtMs = nowMs
        frameClockStarted = true
        stallLogged = false
        return true
    }

    /** Records an encoded frame arriving at [nowMs], resetting the stall watchdog. */
    @Synchronized
    fun onFrame(nowMs: Long) {
        lastFrameAtMs = nowMs
        frameClockStarted = true
        stallLogged = false
    }

    /**
     * Returns true once per stall when the encoder has gone at least [stallLogMs] without
     * producing a frame while the display is active (not paused or mid-swap).
     */
    @Synchronized
    fun checkStall(nowMs: Long): Boolean {
        if (paused || swapping) return false
        if (!frameClockStarted) {
            lastFrameAtMs = nowMs
            frameClockStarted = true
            return false
        }
        if (stallLogged || nowMs - lastFrameAtMs < stallLogMs) return false
        stallLogged = true
        return true
    }

    companion object {
        const val SWAP_GRACE_MS = 250L
        const val STALL_LOG_MS = 5_000L
    }
}
