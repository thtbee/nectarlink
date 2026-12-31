// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.SystemClock
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.elevated.Elevated

/**
 * A helper that a PC started over the cable ends when the cable comes out, while the session
 * goes on over the network (#1877). What it showed the PC then waits a few seconds for Elevated
 * to start another way, and goes on in the stream the PC already has, so in the same window.
 *
 * Nothing starts here that isn't still on: the mirroring or app window stays as it was
 * meanwhile, with its notification and Stop, and what stops it ends the wait. The PC must
 * also still be allowed ([allowed]).
 */
internal object CableReturn {
    /** How long the helper's own connection may take to end after its picture did, and Android to notice the cable. */
    const val SETTLE_MS = 1_500L

    /** How long a PC's window shows its last picture at most. */
    const val MAX_MS = 15_000L

    private const val LOOK_MS = 200L

    enum class Step { Wait, Open, GiveUp }

    /** How Elevated stands. */
    data class Look(
        /** The helper that made the picture still runs. */
        val sameHelper: Boolean,
        /** Something can make it now. */
        val runs: Boolean,
        /** Elevated may start by itself. */
        val mayStart: Boolean,
    )

    /** What to do [goneMs] after the picture ended. */
    fun step(goneMs: Long, wanted: Boolean, look: Look): Step = when {
        !wanted -> Step.GiveUp
        // The helper is fine: only this picture ended, as when its app was closed.
        look.sameHelper -> if (goneMs < SETTLE_MS) Step.Wait else Step.GiveUp
        look.runs -> Step.Open
        goneMs >= MAX_MS -> Step.GiveUp
        look.mayStart || goneMs < SETTLE_MS -> Step.Wait
        else -> Step.GiveUp
    }

    /** The running helper, when a PC started it over a cable. Tests put their own here, and in [look]. */
    internal var cableHelper: () -> Long? = { Elevated.cableHelper }

    /** How Elevated stands for something [helper] made, which needs [capability]. */
    internal var look: (helper: Long, capability: Long) -> Look = { helper, capability ->
        Look(
            sameHelper = Elevated.helperRunning && Elevated.helperGeneration == helper,
            runs = Elevated.hasCapability(capability),
            mayStart = Elevated.startsByItself(),
        )
    }

    /**
     * Waits until what [helper] made can be made again; false when it can't, or isn't [wanted]
     * any more. Off the main thread.
     */
    fun comesBack(helper: Long, capability: Long, wanted: () -> Boolean): Boolean {
        val since = SystemClock.elapsedRealtime()
        while (true) {
            when (step(SystemClock.elapsedRealtime() - since, wanted(), look(helper, capability))) {
                Step.Open -> return true
                Step.GiveUp -> return false
                Step.Wait -> Thread.sleep(LOOK_MS)
            }
        }
    }

    /** Whether [pcId] may go on seeing [sight] without a question: a yes still holds, and nobody stopped it since [stops]. */
    fun allowed(context: Context, pcId: String, sight: ScreenYes.Sight, stops: Int): Boolean =
        ShareStops.count(pcId, sight) == stops && !MirrorAsk.mustAsk(context, pcId) && !BankingPause.isPaused(context)
}
