// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

/**
 * A [CoreHost] for Core's collaborators in unit tests: the host as Core is once
 * a run has stopped, with no node (a real one needs the native library). Work
 * a collaborator left from the stopped run must find nothing to do here, as it
 * finds nothing in Core.
 */
internal class FakeCoreHost(override val context: Context) : CoreHost {
    private val job = SupervisorJob()
    override val scope: CoroutineScope = CoroutineScope(job + Dispatchers.Default)
    override var runScope: CoroutineScope? = null
    private val _state = MutableStateFlow(CoreState())
    override val state: StateFlow<CoreState> get() = _state
    /** None, as in Core after a stop. A test that wants to know what a PC is told puts its own here. */
    override var node: NectarlinkNode? = null

    /** How many times a collaborator changed the state. */
    var stateUpdates = 0
        private set
    val messages = mutableListOf<String>()
    var commands = 0
        private set
    var starts = 0
        private set

    override fun updateState(transform: (CoreState) -> CoreState) {
        synchronized(this) { stateUpdates++ }
        _state.update(transform)
    }

    /** While set, [awaitStart] waits on it, as Core's waits on a start in progress. */
    @Volatile var startInProgress: CompletableDeferred<Unit>? = null

    override suspend fun awaitStart() {
        synchronized(this) { starts++ }
        startInProgress?.await()
    }

    override fun message(text: String) {
        synchronized(messages) { messages += text }
    }

    override fun describe(e: NectarlinkException): String = e.javaClass.simpleName

    /** Core drops a command while no node runs; so does this. */
    override fun command(block: suspend (NectarlinkNode) -> Unit) {
        synchronized(this) { commands++ }
    }

    /** Waits for everything the collaborators launched on [scope] or [runScope], and what that launched. */
    fun settle() = runBlocking {
        withTimeout(10_000) {
            while (true) {
                val running = (job.children + (runScope?.coroutineContext?.get(Job)?.children ?: emptySequence()))
                    .filter { it.isActive }
                    .toList()
                if (running.isEmpty()) break
                running.joinAll()
            }
        }
    }

    /** A [CoreRun]'s scope, without a node; its job is cancelled as a stop cancels it. */
    fun startRun(): Job {
        val run = CoreRun(Any(), scope, InputBacklog(), stopAsked = { false }, closeNode = {})
        runScope = run.scope
        return run.job
    }
}
