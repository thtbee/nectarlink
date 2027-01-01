// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.PhoneScreenEnd
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.coroutines.CoroutineContext

/**
 * The questions for another phone's screen, one after the other. A leave finds nothing to take
 * back before its question went out, so a question looks again whether it's still wanted, and
 * takes itself back. All of it runs in [scope]: a screen that closes doesn't stop it halfway.
 */
internal class ScreenAsks(private val scope: CoroutineScope, private val on: CoroutineContext = Dispatchers.IO) {
    private val turn = Mutex()

    /** The last leave on its way: a new question waits for it, or it would be taken for that one's. */
    @Volatile private var leaving: Job? = null

    /**
     * Sends a question with [ask] (null once someone is asked), while it's [wanted]. One that
     * nobody waits for any more by then is taken back with [leave] before the next one's turn.
     */
    suspend fun ask(wanted: () -> Boolean, ask: suspend () -> PhoneScreenEnd?, leave: suspend () -> Unit): PhoneScreenEnd? =
        scope.async(on) {
            turn.withLock {
                leaving?.join()
                if (!wanted()) return@withLock PhoneScreenEnd.LEFT
                val refused = ask()
                if (refused != null || wanted()) return@withLock refused
                leave()
                PhoneScreenEnd.LEFT
            }
        }.await()

    /** Leaves at once, also while a question is on its way. */
    fun leave(leave: suspend () -> Unit) {
        leaving = scope.launch(on) { leave() }
    }
}
