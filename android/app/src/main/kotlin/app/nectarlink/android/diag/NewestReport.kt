// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Makes the report again each time what goes in it changes. Only the newest
 * one asked for is shown, and it's made last: the core sends the report it
 * made last, so what's on the screen is what's sent.
 */
internal class NewestReport(
    private val scope: CoroutineScope,
    private val turn: Mutex = ONE_AT_A_TIME,
) {
    private var job: Job? = null

    /** Runs [make] once [after] is done and any earlier one has ended, then [show]s it, unless a newer one is asked for. */
    fun <T> make(after: Job? = null, make: suspend () -> T, show: (T) -> Unit) {
        job?.cancel()
        job = scope.launch {
            after?.join()
            val made = turn.withLock { make() }
            ensureActive()
            show(made)
        }
    }

    private companion object {
        /** For every screen: one opened again may start while the old one's report is still being made. */
        val ONE_AT_A_TIME = Mutex()
    }
}
