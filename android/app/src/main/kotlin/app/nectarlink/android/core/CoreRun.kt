// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.util.Log
import app.nectarlink.android.ui.remote.PadSnapshot
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.Notification
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Something for the node, once its turn comes. */
internal typealias NodeOp = suspend (NectarlinkNode) -> Unit

/** What of a PC is set from here one after another ([CoreRun.queuePc]). */
internal enum class PcSetting { SOUND, SCREENS, RADIOS }

/**
 * One run of the core, from a start to its stop: the node, everything that works on it, and
 * what waits for it. All of it is this run's own, so a stop drops it as a whole and nothing of
 * it can hold up or reach the next run (#1631).
 */
internal class CoreRun(
    /** [CoreRuns.lock]: nothing is queued for a node that's being let go. */
    private val lock: Any,
    appScope: CoroutineScope,
    private val backlog: InputBacklog,
    /** Whether a stop was asked for since this run's start was. */
    private val stopAsked: () -> Boolean,
    private val closeNode: suspend (NectarlinkNode) -> Unit,
) {
    val job: Job = Job()

    /** Everything that lasts as long as the run: its collectors, monitors and loops. */
    val scope = CoroutineScope(appScope.coroutineContext + job)

    /**
     * For what starts with the run and may block for long, and does without this run's node: it's
     * cancelled with the run, but a stop doesn't wait for it.
     */
    val beside = CoroutineScope(appScope.coroutineContext + SupervisorJob())

    /** The start, which others wait for before they look for the node. */
    @Volatile var start: Job? = null

    /** Null until it's up, and again from the moment the run ends: never one that's closed. */
    @Volatile var node: NectarlinkNode? = null
        private set

    /**
     * Notification changes, in order: a removal must never overtake the post
     * it removes. Runs once the node is up.
     */
    private val notificationOps = Channel<NodeOp>(Channel.UNLIMITED)

    /**
     * Remote input for PCs, sent one after another: a button's release must
     * never overtake its press (or the PC's button would stay down), nor a
     * laser update its "off".
     */
    private val remoteOps = Channel<NodeOp>(Channel.UNLIMITED)

    /**
     * What a PC's system has to do, which may take it seconds: each kind in its own order, and
     * none of it before what's typed or tapped meanwhile.
     */
    private val pcOps = PcSetting.entries.associateWith { Channel<NodeOp>(Channel.UNLIMITED) }

    // What waits for its turn in the queues.

    /** Posted notifications that wait: a progress bar's next step replaces the one not sent yet. */
    val waitingPosts = WaitingUpdates<Notification>()

    val pendingMove = PendingMove()

    val pendingPad = AtomicReference<Pair<String, PadSnapshot>?>(null)

    /** Scroll steps that wait add up. */
    val waitingScrolls = WaitingUpdates<Pair<Float, Float>> { a, b -> a.first + b.first to a.second + b.second }

    /** Of the laser's positions that wait, only the last is sent. */
    val waitingLaser = WaitingUpdates<Pair<Float, Float>>()

    /** What's held down on the PCs, on its way to them. */
    val holds = HoldQueue()

    /** Of the volumes of an output that wait, only the last is sent. */
    val waitingOutputVolumes = WaitingUpdates<Int>()

    /** Of the levels of a screen that wait, only the last is sent. */
    val waitingBrightness = WaitingUpdates<Int>()

    /** The default output and the mutes shown here before the PC took them. */
    val triedOutputs = TriedValues<String>()
    val triedMutes = TriedValues<Boolean>()

    /**
     * Takes in the node [start] gives. Null when there's none: it couldn't start (and [start]
     * said so), or a stop came meanwhile, and the node is closed again.
     */
    suspend fun open(start: suspend () -> NectarlinkNode?): NectarlinkNode? {
        val started = start() ?: return null
        if (!job.isActive || stopAsked()) {
            // The stop cancelled this too, and a cancelled shutdown would only drop the node.
            withContext(NonCancellable) { closeNode(started) }
            return null
        }
        synchronized(lock) { node = started }
        return started
    }

    /** Queues [op] for the node; false when it isn't up, or not any more. */
    fun queueNotification(op: NodeOp): Boolean = synchronized(lock) { node != null && notificationOps.trySend(op).isSuccess }

    /** Queues [op] for the node; false when it isn't up, or not any more. */
    fun queueRemote(op: NodeOp): Boolean = synchronized(lock) { node != null && remoteOps.trySend(op).isSuccess }

    /** Queues [op], which changes [setting] of a PC, for the node; false when it isn't up, or not any more. */
    fun queuePc(setting: PcSetting, op: NodeOp): Boolean =
        synchronized(lock) { node != null && pcOps.getValue(setting).trySend(op).isSuccess }

    /** Works through the queues on [started], as long as the run lasts. */
    fun workQueues(started: NectarlinkNode) {
        scope.launch {
            for (op in notificationOps) {
                // What still waits when the run ends doesn't go any more.
                ensureActive()
                runCatching { op(started) }.onFailure { Log.w(TAG, "notification update failed", it) }
            }
        }
        scope.launch {
            for (op in remoteOps) {
                ensureActive()
                backlog.sending()
                runCatching { op(started) }.onFailure { Log.w(TAG, "remote input failed", it) }
                backlog.answered()
            }
        }
        for (ops in pcOps.values) {
            scope.launch {
                for (op in ops) {
                    ensureActive()
                    runCatching { op(started) }.onFailure { Log.w(TAG, "a PC's setting failed", it) }
                }
            }
        }
    }

    /** Ends what works on the node, and waits for it. The node stays up. */
    suspend fun cancel() {
        beside.cancel()
        job.cancelAndJoin()
        start?.cancelAndJoin()
    }

    /** Lets go of the node, which the caller closes. Under [lock]. */
    fun drop(): NectarlinkNode? {
        val dropped = node
        node = null
        pendingMove.take()?.let { InputDrops.note(it.pcId, InputDrops.CONTROL, "dropped_at_stop") }
        return dropped
    }

    private companion object {
        const val TAG = "Nectarlink"
    }
}

/**
 * The core's runs, one at a time. Starts and stops may come from any thread and overlap: each
 * waits for the one before, a stop also ends a start that's under way, and a start that a stop
 * came after does nothing.
 */
internal class CoreRuns(
    private val scope: CoroutineScope,
    private val backlog: InputBacklog,
    /** Whether the user quit NectarLink: nothing starts then. */
    private val quit: () -> Boolean,
    /** Shuts a node down and closes it. */
    private val closeNode: suspend (NectarlinkNode) -> Unit,
) {
    /** Held while something is queued for a run's node, and while the run lets go of it. */
    val lock = Any()

    private val lifecycle = Mutex()
    private val guard = StartGuard()

    /** The start the newest run came from. */
    @Volatile private var lastStart = 0

    /** The run that's up, starting, or couldn't start; null once it's stopped. */
    @Volatile var current: CoreRun? = null
        private set

    val node: NectarlinkNode? get() = current?.node

    /**
     * Begins a run with [begin], unless one is up or starting. Returns what looks at that, or
     * null once the user quit; [CoreRun.start] is the start itself.
     */
    fun start(begin: suspend (CoreRun) -> Unit): Job? {
        if (quit()) return null
        val token = guard.beginStart()
        return scope.launch(Dispatchers.IO) {
            lifecycle.withLock {
                if (quit()) return@withLock
                val last = current
                if (guard.isCancelled(token) || last?.node != null || last?.start?.isActive == true) return@withLock
                // One that couldn't start left the collectors from before the node, for ever.
                // Not waited for: a report on its way out may take its time.
                last?.job?.cancel()
                last?.beside?.cancel()
                lastStart = token.startSeq
                val run = CoreRun(lock, scope, backlog, stopAsked = { guard.isCancelled(token) }, closeNode)
                current = run
                run.start = run.scope.launch(Dispatchers.IO) { begin(run) }
            }
        }
    }

    /** Takes back the starts asked for until now; for [stop], which does the work. */
    fun askStop(): Int = guard.recordStop()

    /**
     * Ends the run, unless a start came after [asked]. Without one, only [nothingRan].
     * [dropped] is called under [lock], as the run lets go of its node; [beforeClose] and
     * [afterClose] around closing that.
     */
    fun stop(
        asked: Int,
        nothingRan: () -> Unit,
        dropped: () -> Unit,
        beforeClose: suspend () -> Unit,
        afterClose: suspend () -> Unit,
    ): Job = scope.launch(Dispatchers.IO) {
        lifecycle.withLock {
            if (lastStart > asked) return@withLock
            val run = current
            if (run == null) {
                nothingRan()
                return@withLock
            }
            run.cancel()
            val node = synchronized(lock) {
                current = null
                run.drop().also { dropped() }
            }
            beforeClose()
            node?.let { closeNode(it) }
            afterClose()
        }
    }
}
