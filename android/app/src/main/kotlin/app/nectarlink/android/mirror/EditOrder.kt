// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Keeps the PC's input in order while Assist writes some of it (#1645). Assist
 * edits a field on the main thread; keys, letters and taps for the helper go
 * straight to it, and would overtake an edit that is still waiting there. So
 * while one waits, what comes after it waits behind it.
 *
 * [post] puts a step at the end of the main thread's queue, false when it can't.
 */
internal class EditOrder(private val post: (Runnable) -> Boolean) {
    private val lock = Any()
    private var waiting = 0

    /** The thread a step is running on now: what the step asks for is part of it, not of what follows. */
    @Volatile private var stepping: Thread? = null

    /** Runs [step] in its turn on the main thread. False when it can't (it hasn't run). */
    fun queue(step: () -> Unit): Boolean {
        if (stepping === Thread.currentThread()) {
            step()
            return true
        }
        synchronized(lock) { waiting++ }
        val posted = post(
            Runnable {
                stepping = Thread.currentThread()
                try {
                    step()
                } finally {
                    stepping = null
                    synchronized(lock) { waiting-- }
                }
            },
        )
        if (!posted) synchronized(lock) { waiting-- }
        return posted
    }

    /** Runs [step] in its turn on the main thread, with nothing waiting for it. */
    fun note(step: () -> Unit) {
        if (stepping === Thread.currentThread()) step() else post(Runnable { step() })
    }

    /** Runs [step] at once, or behind the edits that still wait. */
    fun behind(step: () -> Unit) {
        val free = stepping === Thread.currentThread() || synchronized(lock) { waiting == 0 }
        if (free || !queue(step)) step()
    }
}
