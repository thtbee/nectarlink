// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Keyframe requests to a screen encoder, at most one per [intervalMs]. While
 * the link drops frames, every frame sent comes back asking for a keyframe;
 * asking the encoder each time can make it send keyframe after keyframe,
 * which fills the slow link even more. The PC asks on the same 500 ms beat.
 */
class KeyframeAsks(private val intervalMs: Long = INTERVAL_MS) {
    private var asked = false
    private var lastMs = 0L

    /** Whether to ask the encoder now ([nowMs] on a monotonic clock); counts it if so. */
    @Synchronized
    fun take(nowMs: Long): Boolean {
        if (asked && nowMs - lastMs < intervalMs) return false
        asked = true
        lastMs = nowMs
        return true
    }

    companion object {
        const val INTERVAL_MS = 500L
    }
}
