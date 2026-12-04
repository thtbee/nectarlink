// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

/**
 * The phone's sound alone, through Elevated, and Android's screen-capture
 * prompt as the way round when the helper can't record it (Android 17 throws
 * when it starts, #518). The PC asks for the sound with every app window it
 * opens (#1061), so the prompt mustn't come with each of them:
 *
 * - A PC that says the sound is only nice to have (`no_prompt`, its app
 *   windows) never gets the prompt; the window goes on without sound.
 * - Once the helper's capture has failed, the phone doesn't try it again
 *   until the helper restarts, and asks its user at most once in that time:
 *   an older PC's app windows look like Phone sound on this PC, so it can't
 *   tell them apart.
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

    /** The helper run whose capture failed, or -1. */
    @Volatile private var failedRun = -1L

    /** The helper run in which the user was asked after a failure, or -1. */
    @Volatile private var promptedRun = -1L

    /** How to share the sound alone with helper run [run]. */
    fun start(noPrompt: Boolean, run: Long): Start =
        decide(noPrompt = noPrompt, failed = failedRun == run, prompted = promptedRun == run)

    /** The prompt was shown for helper run [run]. */
    fun prompted(run: Long) {
        promptedRun = run
    }

    /**
     * The helper's capture ended before any sound in helper run [run]. True when
     * the phone should show the prompt instead (then counted as shown).
     */
    fun failed(noPrompt: Boolean, run: Long): Boolean {
        failedRun = run
        val ask = promptAfterFailure(noPrompt = noPrompt, prompted = promptedRun == run)
        if (ask) promptedRun = run
        return ask
    }

    /**
     * The helper while it hasn't failed; then the prompt, once, for a PC that
     * didn't say it can go without.
     */
    internal fun decide(noPrompt: Boolean, failed: Boolean, prompted: Boolean): Start = when {
        !failed -> Start.Helper
        noPrompt || prompted -> Start.Refuse
        else -> Start.Prompt
    }

    /** Whether a failed helper capture falls back to the prompt. */
    internal fun promptAfterFailure(noPrompt: Boolean, prompted: Boolean): Boolean = !noPrompt && !prompted
}
