// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Event
import app.nectarlink.core.EventListener
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins Core's lifecycle before Core.kt changes (W0-AND-PIN).
 *
 * Core itself can't be built in a unit test: its constructor reaches a dozen
 * Android services and start() loads the native node. So these tests drive the
 * seams Core is made of, the way Core uses them: [StartGuard] in startCore() and
 * stop(), the serialized fold in onEvent() ([affectsCoreState] then
 * [CoreState.reduce]), and [runEventAction] for the async work an event starts.
 */
class CoreLifecyclePinTest {

    // ---- A fake listener: what Core.onEvent does with each event ----

    /** Folds events as Core.onEvent does: only the ones that change what the UI shows. */
    private class FakeListener : EventListener {
        var state = CoreState()
        val seen = mutableListOf<Event>()
        var folds = 0

        override fun onEvent(event: Event) {
            seen += event
            if (event.affectsCoreState()) {
                folds++
                state = state.reduce(event)
            }
        }
    }

    private fun paired(id: String, name: String, kind: DeviceKind, pairedAt: Long) = PairedDevice(
        id = id,
        info = DeviceInfo(name, kind, if (kind == DeviceKind.PHONE) "android" else "windows", "1", "Model", 0xFF336699u),
        pairedAt = pairedAt,
        link = Link.Offline(null),
        canWake = false,
        reconnect = true,
    )

    private fun online() = Link.Online(relayed = false, usb = false, rttMs = 5u)

    /** What a starting node sends: its devices, who is online, and what each one offers. */
    private val startLog: List<Event> = listOf(
        Event.DeviceAdded(paired(PC, "Desk", DeviceKind.DESKTOP, 10)),
        Event.DeviceAdded(paired(LAPTOP, "Laptop", DeviceKind.LAPTOP, 20)),
        Event.LinkChanged(PC, online()),
        Event.Capabilities(PC, listOf(Feature("files.send", FeatureStatus.Available))),
        Event.LinkChanged(LAPTOP, online()),
        // Events the UI doesn't show: delivered, never folded.
        Event.ClipboardHistoryChanged,
        Event.ContactsChanged(PC),
    )

    private fun replay(listener: FakeListener, log: List<Event>) = log.forEach(listener::onEvent)

    @Test
    fun replayingTheSameEventsGivesTheSameState() {
        val first = FakeListener().also { replay(it, startLog) }
        val second = FakeListener().also { replay(it, startLog) }

        assertEquals(first.state, second.state)
        assertEquals(startLog, first.seen)
        // Only the five that change what the UI shows are folded.
        assertEquals(5, first.folds)
        assertEquals(listOf(PC, LAPTOP), first.state.connectedOrder)
        assertEquals(listOf(PC, LAPTOP), first.state.devices.map { it.id })
        assertTrue(first.state.devices.all { it.online })
        assertTrue(first.state.device(PC)!!.has("files.send"))
    }

    @Test
    fun aDuplicateStartDeliveringTheSameDevicesTwiceKeepsOneOfEach() {
        // Two starts at once used to start two nodes with one identity; if a node
        // ever replays its devices, each must still show once.
        val listener = FakeListener()
        replay(listener, startLog)
        val once = listener.state
        replay(listener, startLog)

        assertEquals(listOf(PC, LAPTOP), listener.state.devices.map { it.id })
        assertEquals(once.connectedOrder, listener.state.connectedOrder)
        assertEquals(once.devices, listener.state.devices)
    }

    @Test
    fun stopThenRestartReplayComesBackToTheSameDevices() {
        val listener = FakeListener()
        replay(listener, startLog)
        val before = listener.state

        // What stop() does to the state: every device offline, nothing ringing.
        listener.state = listener.state.withDevicesOffline().copy(status = CoreStatus.Starting)
        assertTrue(listener.state.devices.none { it.online })
        assertEquals(emptyList<String>(), listener.state.connectedOrder)

        replay(listener, startLog)
        assertEquals(before.devices, listener.state.devices)
        assertEquals(before.connectedOrder, listener.state.connectedOrder)
    }

    @Test
    fun aRestartedNodesDeviceAddedDropsWhatThePeerOfferedUntilItSaysAgain() {
        val listener = FakeListener()
        replay(listener, startLog)
        assertTrue(listener.state.device(PC)!!.has("files.send"))

        // The device comes again (a new node run): its features come only with Capabilities.
        listener.onEvent(Event.DeviceAdded(paired(PC, "Desk", DeviceKind.DESKTOP, 10)))
        assertEquals(emptyList<Feature>(), listener.state.device(PC)!!.features)
        assertFalse(listener.state.device(PC)!!.has("files.send"))
        assertFalse(listener.state.device(PC)!!.usable("files.send"))
    }

    @Test
    fun eventsForADeviceThatIsGoneChangeNothing() {
        val listener = FakeListener()
        replay(listener, startLog)
        listener.onEvent(Event.DeviceRemoved(LAPTOP))
        val after = listener.state

        // A late event from the removed device's old session.
        listener.onEvent(Event.LinkChanged(LAPTOP, online()))
        listener.onEvent(Event.Capabilities(LAPTOP, listOf(Feature("files.send", FeatureStatus.Available))))

        assertSame(after, listener.state)
        assertNull(listener.state.device(LAPTOP))
    }

    // ---- Duplicate start and stop: StartGuard as startCore() and stop() use it ----

    /**
     * The start and stop decisions of Core.startCore() and Core.stop(), on the real
     * [StartGuard]: the token is taken on the caller's thread, the rest runs under
     * the lifecycle lock. [nodeStarting] runs while the node is coming up (where
     * NectarlinkNode.start runs), so a test can stop the core in the middle.
     */
    private class Lifecycle {
        val guard = StartGuard()
        var activeStartSeq = 0
        var node: Int? = null
        val nodesStarted = mutableListOf<Int>()
        val nodesShutDown = mutableListOf<Int>()

        fun beginStart(): StartGuard.Token = guard.beginStart()

        fun runStart(token: StartGuard.Token, nodeStarting: () -> Unit = {}) {
            if (guard.isCancelled(token) || node != null) return
            activeStartSeq = token.startSeq
            val started = nodesStarted.size + 1
            nodesStarted += started
            nodeStarting()
            if (guard.isCancelled(token)) {
                nodesShutDown += started
                return
            }
            node = started
        }

        fun beginStop(): Int = guard.recordStop()

        fun runStop(stopSeq: Int) {
            if (activeStartSeq > stopSeq) return
            node?.let { nodesShutDown += it }
            node = null
        }
    }

    @Test
    fun twoStartsAtOnceStartOneNode() {
        val core = Lifecycle()
        val first = core.beginStart()
        val second = core.beginStart()

        core.runStart(first)
        core.runStart(second)

        assertEquals(listOf(1), core.nodesStarted)
        assertEquals(1, core.node)
        assertFalse(core.guard.isCancelled(first))
        assertFalse(core.guard.isCancelled(second))
    }

    @Test
    fun aStopWhileTheNodeStartsShutsThatNodeDown() {
        val core = Lifecycle()
        val token = core.beginStart()
        var stopSeq = 0

        core.runStart(token) { stopSeq = core.beginStop() }
        core.runStop(stopSeq)

        assertEquals(listOf(1), core.nodesStarted)
        assertEquals(listOf(1), core.nodesShutDown)
        assertNull(core.node)
    }

    @Test
    fun aStopBeforeTheStartRunsCancelsIt() {
        val core = Lifecycle()
        val token = core.beginStart()
        val stopSeq = core.beginStop()

        core.runStop(stopSeq)
        core.runStart(token)

        assertTrue(core.guard.isCancelled(token))
        assertEquals(emptyList<Int>(), core.nodesStarted)
        assertNull(core.node)
    }

    @Test
    fun aStopThatReachesTheLockAfterANewerStartLeavesItRunning() {
        val core = Lifecycle()
        val early = core.beginStart()
        // stop(), then start() again; the second start's work gets the lock first.
        val stopSeq = core.beginStop()
        val restart = core.beginStart()
        core.runStart(restart)
        core.runStop(stopSeq)
        core.runStart(early)

        assertTrue(restart.startSeq > stopSeq)
        assertTrue(core.guard.isCancelled(early))
        assertEquals(listOf(1), core.nodesStarted)
        assertEquals(emptyList<Int>(), core.nodesShutDown)
        assertEquals(1, core.node)
    }

    @Test
    fun aStartThatFindsTheOldNodeStillUpDoesNothingAndTheStopThenEndsIt() {
        // Today's order dependence, recorded as it is: stop() then start() while a node
        // runs, with the start's work first under the lock, ends with no node.
        val core = Lifecycle()
        core.runStart(core.beginStart())
        val stopSeq = core.beginStop()
        val restart = core.beginStart()
        core.runStart(restart)
        core.runStop(stopSeq)

        assertFalse(core.guard.isCancelled(restart))
        assertEquals(listOf(1), core.nodesStarted)
        assertEquals(listOf(1), core.nodesShutDown)
        assertNull(core.node)
    }

    @Test
    fun startAfterStopStartsAgain() {
        val core = Lifecycle()
        core.runStart(core.beginStart())
        core.runStop(core.beginStop())
        core.runStart(core.beginStart())

        assertEquals(listOf(1, 2), core.nodesStarted)
        assertEquals(listOf(1), core.nodesShutDown)
        assertEquals(2, core.node)
    }

    // ---- Stop during a callback: runEventAction under a cancelled run ----

    @Test
    fun stoppingWhileAnEventsWorkRunsCancelsItWithoutRecordingACrash() = runBlocking {
        val caught = mutableListOf<String>()
        val entered = CompletableDeferred<Unit>()
        var finished = false
        val run = Job()
        val runScope = CoroutineScope(Dispatchers.Default + run)

        val work = runScope.launch {
            runEventAction(where = "Core.handle.Transfer", onCaught = { where, _ -> caught += where }) {
                entered.complete(Unit)
                awaitCancellation()
            }
            finished = true
        }
        withTimeout(5_000) { entered.await() }

        // stop(): the run is cancelled and joined.
        run.cancelAndJoin()

        assertTrue(work.isCancelled)
        assertFalse(finished)
        assertEquals(emptyList<String>(), caught)
    }

    @Test
    fun aFailingEventsWorkIsRecordedAndTheNextOneStillRuns() = runBlocking {
        val caught = mutableListOf<String>()
        val ran = mutableListOf<String>()

        runEventAction(where = "Core.handle.A", onCaught = { where, _ -> caught += where }) {
            ran += "A"
            throw IllegalStateException("platform said no")
        }
        runEventAction(where = "Core.handle.B", onCaught = { where, _ -> caught += where }) {
            ran += "B"
        }

        assertEquals(listOf("A", "B"), ran)
        assertEquals(listOf("Core.handle.A"), caught)
    }

    private companion object {
        const val PC = "pc"
        const val LAPTOP = "laptop"
    }
}
