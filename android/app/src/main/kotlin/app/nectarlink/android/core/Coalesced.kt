// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import java.util.concurrent.atomic.AtomicBoolean
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Runs [block] on [scope] one run at a time. Asked again while it runs, it
 * runs once more when it's done, however many times it was asked meanwhile.
 *
 * For reloads that read everything again (clipboard history, the timeline):
 * a burst of events used to start one reload each, all at once, each holding
 * its own copy of the whole list (#1217). Now a burst costs at most two.
 */
internal class Coalesced(
    private val scope: CoroutineScope,
    private val context: CoroutineContext,
    private val block: suspend () -> Unit,
) {
    private val running = AtomicBoolean(false)
    private val asked = AtomicBoolean(false)

    fun request() {
        asked.set(true)
        if (!running.compareAndSet(false, true)) return
        scope.launch(context) {
            try {
                while (asked.getAndSet(false)) block()
            } finally {
                running.set(false)
            }
            // Asked between the last check and letting go: run again.
            if (asked.get()) request()
        }
    }
}
