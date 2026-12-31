// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.NoHandle
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The starts and stops [Core] makes, on the real [CoreRuns] and [CoreRun], with nodes that do nothing. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CoreRunTest {
    private class Node : NectarlinkNode(NoHandle) {
        @Volatile var isClosed = false
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val opened = CopyOnWriteArrayList<Node>()
    private val closed = CopyOnWriteArrayList<NectarlinkNode>()
    private val nothingRan = AtomicInteger()

    /** What a call could still reach while a node is being closed. */
    private val reachable = CopyOnWriteArrayList<NectarlinkNode?>()

    @Volatile private var quit = false

    private val runs: CoreRuns = CoreRuns(scope, InputBacklog(), quit = { quit }, closeNode = { close(it) })

    private suspend fun close(node: NectarlinkNode) {
        // As shutting down a real one does: it ends here when it's cancelled.
        yield()
        reachable += runs.node
        (node as Node).isClosed = true
        closed += node
    }

    @After
    fun over() = scope.cancel()

    /** A start as Core makes one, with the node [node] gives. */
    private fun begin(node: suspend () -> Node? = { Node() }): Job? = runs.start { run ->
        val started = run.open { node()?.also { opened += it } }
        if (started != null) run.workQueues(started)
    }

    private fun stop(asked: Int = runs.askStop(), beforeClose: suspend () -> Unit = {}): Job = runs.stop(
        asked,
        nothingRan = { nothingRan.incrementAndGet() },
        dropped = {},
        beforeClose = beforeClose,
        afterClose = {},
    )

    private fun <T> within(block: suspend () -> T): T = runBlocking { withTimeout(10_000) { block() } }

    /** Waits until [starts] were looked at, and the start that came of them is over. */
    private fun settle(vararg starts: Job?) = within {
        starts.forEach { it?.join() }
        runs.current?.start?.join()
    }

    @Test
    fun twoStartsAtOnceStartOneNode() {
        settle(begin(), begin())
        assertEquals(1, opened.size)
        assertSame(opened.single(), runs.node)

        settle(begin())
        assertEquals("one that's up stays", 1, opened.size)
    }

    @Test
    fun aPcThatIsSlowToSwitchARadioHoldsUpNoTap() {
        settle(begin())
        val run = runs.current!!
        val switched = CompletableDeferred<Unit>()
        val done = CopyOnWriteArrayList<String>()
        val both = CompletableDeferred<Unit>()
        run.queuePc(PcSetting.RADIOS) { switched.await(); done += "off" }
        run.queuePc(PcSetting.RADIOS) { done += "on"; both.complete(Unit) }
        val tapped = CompletableDeferred<Unit>()
        run.queueRemote { tapped.complete(Unit) }
        within { tapped.await() }
        assertEquals(emptyList<String>(), done)

        switched.complete(Unit)
        within { both.await() }
        assertEquals("one after another", listOf("off", "on"), done)
    }

    @Test
    fun aStartWhileTheFirstIsUnderWayStartsNoSecondNode() {
        val opening = CompletableDeferred<Unit>()
        val goOn = CompletableDeferred<Unit>()
        begin {
            opening.complete(Unit)
            goOn.await()
            Node()
        }
        within { opening.await() }
        val second = begin()
        within { second?.join() }
        goOn.complete(Unit)
        settle()
        assertEquals(1, opened.size)
    }

    @Test
    fun aStopWhileTheNodeStartsEndsTheStart() {
        val opening = CompletableDeferred<Unit>()
        begin {
            opening.complete(Unit)
            awaitCancellation()
        }
        within { opening.await() }
        within { stop().join() }

        assertNull(runs.current)
        assertEquals(0, opened.size)
        settle(begin())
        assertSame("and the next start isn't held up", opened.single(), runs.node)
    }

    @Test
    fun aNodeThatComesUpAfterTheStopIsClosed() {
        val opening = CompletableDeferred<Unit>()
        val goOn = CompletableDeferred<Unit>()
        begin {
            opening.complete(Unit)
            withContext(NonCancellable) { goOn.await() }
            Node()
        }
        within { opening.await() }
        val stopped = stop()
        goOn.complete(Unit)
        within { stopped.join() }

        assertEquals(1, opened.size)
        assertEquals(opened.toList(), closed.toList())
        assertNull(runs.node)
    }

    @Test
    fun aStopBeforeTheStartsTurnCancelsIt() {
        settle(begin())
        val closing = CompletableDeferred<Unit>()
        val goOn = CompletableDeferred<Unit>()
        val first = stop(
            beforeClose = {
                closing.complete(Unit)
                goOn.await()
            },
        )
        within { closing.await() }
        // Both wait for the first stop, in whatever order they then come.
        val start = begin()
        val second = stop()
        goOn.complete(Unit)
        within {
            first.join()
            second.join()
        }
        settle(start)

        assertEquals(1, opened.size)
        assertNull(runs.node)
    }

    @Test
    fun aStopThatComesToItsTurnAfterANewerStartLeavesItRunning() {
        val asked = runs.askStop()
        settle(begin())
        within { stop(asked).join() }

        assertSame(opened.single(), runs.node)
        assertEquals(0, closed.size)
    }

    @Test
    fun aStartThatFindsTheOldNodeStillUpDoesNothingAndTheStopThenEndsIt() {
        // An order dependence, recorded as it is: a stop and then a start while a node
        // runs, with the start's turn first, ends with no node.
        settle(begin())
        val asked = runs.askStop()
        settle(begin())
        within { stop(asked).join() }

        assertEquals(1, opened.size)
        assertEquals(opened.toList(), closed.toList())
        assertNull(runs.current)
    }

    @Test
    fun aStartAfterAStopStartsAgain() {
        settle(begin())
        within { stop().join() }
        settle(begin())

        assertEquals(2, opened.size)
        assertEquals(listOf<NectarlinkNode>(opened[0]), closed.toList())
        assertSame(opened[1], runs.node)
        assertEquals(0, nothingRan.get())
    }

    @Test
    fun aStartAfterOneThatFailedStartsAgain() {
        settle(begin { null })
        assertNull(runs.node)
        val left = runs.current!!.scope.launch { awaitCancellation() }
        assertNotNull("a failed start is there to be stopped", runs.current)
        assertFalse(runs.current!!.queueRemote {})

        settle(begin())
        assertSame(opened.single(), runs.node)
        assertTrue("what the failed one left running ended", left.isCancelled)
    }

    @Test
    fun aQuitDuringAStartEndsItAndNothingStartsAfterIt() {
        val opening = CompletableDeferred<Unit>()
        begin {
            opening.complete(Unit)
            awaitCancellation()
        }
        within { opening.await() }
        quit = true
        within { stop().join() }

        assertNull(begin())
        assertNull(runs.current)
        within { stop().join() }
        assertEquals("nothing was there to stop any more", 1, nothingRan.get())

        quit = false
        settle(begin())
        assertSame("opened again", opened.single(), runs.node)
    }

    @Test
    fun aStopDoesntWaitForWhatBlocksBesideTheRun() {
        settle(begin())
        val blocking = CompletableDeferred<Unit>()
        val answered = CountDownLatch(1)
        // As a request to a server that doesn't answer: a cancel can't end it.
        val hangs = runs.current!!.beside.launch(Dispatchers.IO) {
            blocking.complete(Unit)
            answered.await()
        }
        within { blocking.await() }
        try {
            within { stop().join() }
            assertEquals("the node is closed", opened.toList(), closed.toList())
            assertTrue("still hanging, and cancelled", hangs.isCancelled && !hangs.isCompleted)
            settle(begin())
            assertSame("and the next start isn't held up", opened[1], runs.node)
        } finally {
            answered.countDown()
        }
        within { hangs.join() }
    }

    @Test
    fun aStopWithFullQueuesLeavesNothingForTheNextRun() {
        settle(begin())
        val old = runs.current!!
        val ran = AtomicInteger()
        val busy = List(2) { CompletableDeferred<Unit>() }
        // Each queue stands still behind one that isn't answered.
        assertTrue(old.queueRemote { busy[0].complete(Unit); awaitCancellation() })
        assertTrue(old.queueNotification { busy[1].complete(Unit); awaitCancellation() })
        within { busy.forEach { it.await() } }
        repeat(100) {
            assertTrue(old.queueRemote { ran.incrementAndGet() })
            assertTrue(old.queueNotification { ran.incrementAndGet() })
        }
        assertTrue(old.pendingMove.add("pc", 1f, 1f))
        assertFalse(old.pendingMove.add("pc", 1f, 1f))
        assertNotNull(old.waitingScrolls.add("pc", 0f to 1f))
        assertNotNull(old.holds.add("pc", listOf("w"), emptyList()))
        assertNull("said already, and waiting", old.holds.add("pc", listOf("w"), emptyList()))
        within { stop().join() }

        assertFalse("nothing goes to a run that's over", old.queueRemote { ran.incrementAndGet() })
        assertFalse(old.queueNotification { ran.incrementAndGet() })

        settle(begin())
        val next = runs.current!!
        assertNotSame(old, next)
        // What still waited in the old run holds up nothing here (#1631).
        assertTrue(next.pendingMove.add("pc", 1f, 1f))
        assertNotNull(next.waitingScrolls.add("pc", 0f to 1f))
        assertNotNull("a key that's still held is said again", next.holds.add("pc", listOf("w"), emptyList()))
        val reached = List(2) { CompletableDeferred<NectarlinkNode>() }
        assertTrue(next.queueRemote { reached[0].complete(it) })
        assertTrue(next.queueNotification { reached[1].complete(it) })
        within { reached.forEach { assertSame(opened[1], it.await()) } }
        assertEquals(0, ran.get())
    }

    @Test
    fun nothingRunsOnAClosedNodeHoweverTheStopFalls() {
        val late = AtomicInteger()
        repeat(30) {
            settle(begin())
            val run = runs.current!!
            val senders = List(4) {
                scope.launch(Dispatchers.IO) {
                    while (run.queueRemote { node -> if ((node as Node).isClosed) late.incrementAndGet() }) yield()
                }
            }
            within {
                stop().join()
                senders.forEach { it.join() }
            }
        }
        assertEquals(0, late.get())
        assertEquals(30, closed.size)
        assertTrue("no call finds a node that's being closed", reachable.all { it == null })
    }
}
