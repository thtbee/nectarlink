// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.StateFlow

/**
 * What [Core]'s collaborators (the timeline, transfers, clipboard, pairing and
 * PC mirror parts of it) reach Core through.
 *
 * A collaborator keeps no node of its own. It asks for the running node each
 * time it needs one, so work left over from a run that stopped finds no node
 * (or the next run's), exactly as Core's own code does, and does nothing. Every
 * change to the state goes through [updateState], Core's one state flow.
 */
internal interface CoreHost {
    /** The application context. */
    val context: Context

    /** The app's scope, as long-lived as Core. */
    val scope: CoroutineScope

    /** The scope of the node's current run, cancelled when it stops; null between runs. */
    val runScope: CoroutineScope?

    /** What the UI shows. Changed only through [updateState]. */
    val state: StateFlow<CoreState>

    /** Changes the state, on the same path as every other change Core makes. */
    fun updateState(transform: (CoreState) -> CoreState)

    /** The node of the current run, or null while none runs. */
    val node: NectarlinkNode?

    /** Waits for a start in progress (if any) to finish. */
    suspend fun awaitStart()

    /** A short message for the user (a command failed). */
    fun message(text: String)

    /** What to tell the user about [e]. */
    fun describe(e: NectarlinkException): String

    /** Runs [block] on the node once it's up, turning its errors into a message. */
    fun command(block: suspend (NectarlinkNode) -> Unit)
}

/**
 * [block] on a node that may be closed at any moment, as the core stops on
 * another thread: null then, as when none runs. A closed node throws
 * [IllegalStateException], not a [NectarlinkException].
 */
internal inline fun <T> whileOpen(block: () -> T): T? = try {
    block()
} catch (e: kotlinx.coroutines.CancellationException) {
    throw e
} catch (e: IllegalStateException) {
    android.util.Log.i("Nectarlink", "the core stopped meanwhile: ${e.message}")
    null
}
