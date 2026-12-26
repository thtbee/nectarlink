// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

/**
 * Whether a recording's microphone is still worth waiting for. One that never opens, or
 * stays away, would otherwise leave a file of silence that looks like a recording.
 */
internal class MicWatch(startMs: Long) {
    enum class Verdict { Wait, Reopen, GiveUp }

    /** Whether any sound came at all. */
    var heardAny = false
        private set
    private var lastGoodMs = startMs
    private var openedMs = startMs

    /** Sound came. */
    fun heard(nowMs: Long) {
        heardAny = true
        lastGoodMs = nowMs
    }

    /** Paused: nothing is expected from it. */
    fun resting(nowMs: Long) {
        lastGoodMs = nowMs
    }

    /** Nothing came: the audio server may have restarted, or another app has the microphone. */
    fun missed(nowMs: Long): Verdict {
        if (nowMs - lastGoodMs >= if (heardAny) LOST_AFTER_MS else START_WITHIN_MS) return Verdict.GiveUp
        if (nowMs - openedMs < REOPEN_EVERY_MS) return Verdict.Wait
        openedMs = nowMs
        return Verdict.Reopen
    }

    companion object {
        const val START_WITHIN_MS = 1_000L
        const val LOST_AFTER_MS = 3_000L
        const val REOPEN_EVERY_MS = 250L
    }
}
