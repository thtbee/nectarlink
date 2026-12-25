// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * The phone's sound alone, through Elevated, and Android's screen-capture
 * prompt as the way round when the helper can't record it (Android 17 throws
 * when it starts, #518). The PC asks for the sound with every app window it
 * opens (#1061), so the prompt mustn't come with each of them:
 *
 * - A PC that says the sound is only nice to have (`no_prompt`, its app
 *   windows) never gets the prompt; the window goes on without sound.
 * - Once the helper's capture has failed, the phone goes to the prompt
 *   instead, at most once every [PROMPT_QUIET_MS]: an older PC's app windows
 *   look like Phone sound on this PC, so it can't tell them apart. In between,
 *   the helper is tried again, so Phone sound on this PC is never refused
 *   without asking anyone (#1327); the PC took that for notifications being off.
 * - A helper capture that sends sound clears the failure.
 *
 * Kept per helper run ([app.nectarlink.android.elevated.Elevated.helperGeneration]):
 * a new run may record again.
 */
object SoundFallback {
    enum class Start {
        /** Through the helper, as usual. */
        Helper,

        /** The helper can't: show the prompt straight away. */
        Prompt,

        /** Neither: the PC goes without the sound. */
        Refuse,
    }

    /**
     * How long after a prompt no other is shown: the prompt's own notification
     * stays up that long ([MirrorRequests]).
     */
    internal const val PROMPT_QUIET_MS = 2 * 60 * 1000L

    /** The helper run whose capture failed, or -1. */
    @Volatile private var failedRun = -1L

    /** The helper run in which the user was asked after a failure, or -1. */
    @Volatile private var promptedRun = -1L

    /** When, in [android.os.SystemClock.elapsedRealtime], they were asked. */
    @Volatile private var promptedAtMs = 0L

    /** How to share the sound alone with helper run [run]. */
    fun start(noPrompt: Boolean, run: Long, nowMs: Long = now()): Start =
        decide(noPrompt = noPrompt, failed = failedRun == run, prompted = promptedRecently(run, nowMs))

    /** The prompt was shown for helper run [run]. */
    fun prompted(run: Long, nowMs: Long = now()) {
        promptedRun = run
        promptedAtMs = nowMs
    }

    /**
     * The helper's capture ended before any sound in helper run [run]. True when
     * the phone should show the prompt instead (then counted as shown).
     */
    fun failed(noPrompt: Boolean, run: Long, nowMs: Long = now()): Boolean {
        failedRun = run
        val ask = promptAfterFailure(noPrompt = noPrompt, prompted = promptedRecently(run, nowMs))
        if (ask) prompted(run, nowMs)
        return ask
    }

    /** The helper's capture sent sound in helper run [run]: it works again. */
    fun recorded(run: Long) {
        if (failedRun == run) failedRun = -1L
    }

    /**
     * A helper capture in helper run [run] ended. One that [sentSound] clears
     * the failure however it ended, the user stopping it too. One that sent
     * none counts as failed only when it was the sound alone ([soundOnly]) and
     * wasn't [stopped] on purpose. True when the phone should show the prompt.
     */
    fun ended(
        sentSound: Boolean,
        stopped: Boolean,
        soundOnly: Boolean,
        noPrompt: Boolean,
        run: Long,
        nowMs: Long = now(),
    ): Boolean = when {
        sentSound -> {
            recorded(run)
            false
        }
        stopped || !soundOnly -> false
        else -> failed(noPrompt, run, nowMs)
    }

    private fun promptedRecently(run: Long, nowMs: Long): Boolean =
        promptedRun == run && nowMs - promptedAtMs in 0 until PROMPT_QUIET_MS

    private fun now(): Long = android.os.SystemClock.elapsedRealtime()

    /**
     * The helper while it hasn't failed; then the prompt for a PC that didn't
     * say it can go without, or the helper again while a prompt is recent.
     */
    internal fun decide(noPrompt: Boolean, failed: Boolean, prompted: Boolean): Start = when {
        !failed -> Start.Helper
        noPrompt -> Start.Refuse
        prompted -> Start.Helper
        else -> Start.Prompt
    }

    /** Whether a failed helper capture falls back to the prompt. */
    internal fun promptAfterFailure(noPrompt: Boolean, prompted: Boolean): Boolean = !noPrompt && !prompted
}
