// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

class HelperOutboxTest {
    private val sent = LinkedBlockingQueue<String>()
    private val full = AtomicInteger()
    private val outbox = HelperOutbox(maxEntries = 20) { full.incrementAndGet() }
    private val helper = Any()
    private val reads = CountDownLatch(1)

    /** The helper doesn't read until [reads]: everything posted after this waits. */
    @Before
    fun holdTheHelper() {
        val busy = CountDownLatch(1)
        outbox.execute {
            busy.countDown()
            reads.await()
        }
        assertTrue(busy.await(5, TimeUnit.SECONDS))
    }

    @After
    fun letGo() = reads.countDown()

    private fun post(vararg lines: String) = lines.forEach { line -> assertTrue(outbox.post(HelperLine(helper, line) { sent += it })) }

    /** Everything sent once the helper reads again. */
    private fun sent(): List<String> {
        val done = CountDownLatch(1)
        outbox.execute { done.countDown() }
        reads.countDown()
        assertTrue(done.await(5, TimeUnit.SECONDS))
        return sent.toList()
    }

    @Test
    fun ofWaitingMovesOnlyTheNewestOfEachFingerIsSent() {
        post("D 1.0 1.0", "MT 1 D 5.0 5.0")
        repeat(500) { post("M $it.0 0.0", "MT 1 M $it.0 1.0", "@3 M $it.0 2.0") }
        post("U 9.0 9.0", "MT 1 U 5.0 5.0")
        val all = sent()
        assertTrue(all.size <= 12)
        assertEquals(listOf("D 1.0 1.0", "MT 1 D 5.0 5.0"), all.take(2))
        val moves = all.drop(2).dropLast(2)
        assertEquals("M 499.0 0.0", moves.last { it.startsWith("M ") })
        assertEquals("MT 1 M 499.0 1.0", moves.last { it.startsWith("MT") })
        assertEquals("@3 M 499.0 2.0", moves.last { it.startsWith("@3") })
        assertEquals(listOf("U 9.0 9.0", "MT 1 U 5.0 5.0"), all.takeLast(2))
    }

    @Test
    fun scrollsAndTheMouseAddUp() {
        post("S 1.0 1.0 0.0 1.0", "S 1.0 1.0 0.0 1.0", "S 2.0 3.0 0.5 1.5", "FM 1 1 0 0", "FM 2 -1 0 0", "FM 3 -1 0 0")
        assertEquals(listOf("S 1.0 1.0 0.0 1.0", "S 2.0 3.0 0.5 2.5", "FM 1 1 0 0", "FM 5 -2 0 0"), sent())
    }

    @Test
    fun theWheelAsAFingerAddsUpPerDisplay() {
        post("SF 1.0 1.0 0.0 1.0 9.0 9.0 2.0", "SF 1.0 1.0 0.0 1.0 9.0 9.0 2.0", "SF 2.0 3.0 0.5 1.5 9.0 9.0 2.0", "@3 SF 1.0 1.0 0.0 1.0 9.0 9.0 2.0", "K 66", "SF 2.0 3.0 0.0 1.0 9.0 9.0 2.0")
        assertEquals(
            listOf("SF 1.0 1.0 0.0 1.0 9.0 9.0 2.0", "SF 2.0 3.0 0.5 2.5 9.0 9.0 2.0", "@3 SF 1.0 1.0 0.0 1.0 9.0 9.0 2.0", "K 66", "SF 2.0 3.0 0.0 1.0 9.0 9.0 2.0"),
            sent(),
        )
    }

    @Test
    fun theMirrorsMouseIsWhereItWasLastAndKeepsItsPresses() {
        post("MB 1.0 1.0 0 0.0 0.0 0", "MB 2.0 1.0 0 0.0 1.0 0", "MB 3.0 1.0 0 0.0 1.0 0")
        post("MB 3.0 1.0 1 0.0 0.0 0", "MB 3.0 1.0 0 0.0 0.0 0", "MB 3.0 1.0 0 0.0 0.0 1")
        assertEquals(
            listOf(
                "MB 1.0 1.0 0 0.0 0.0 0", "MB 3.0 1.0 0 0.0 2.0 0", "MB 3.0 1.0 1 0.0 0.0 0",
                "MB 3.0 1.0 0 0.0 0.0 0", "MB 3.0 1.0 0 0.0 0.0 1",
            ),
            sent(),
        )
    }

    @Test
    fun pressesLiftsAndKeysAreNeverPutTogether() {
        val lines = arrayOf("FM 1 0 0 0", "FM 0 0 1 0", "FM 4 0 1 0", "FM 0 0 0 0", "G 1 0 0 0 0 0 0", "G 0 0 0 0 0 0 0", "K 66", "K 66", "FM 0 0 0 1", "FM 0 0 0 1")
        post(*lines)
        assertEquals(lines.toList(), sent())
    }

    @Test
    fun aMoveDoesntPassAKey() {
        post("M 0.0 0.0", "M 1.0 0.0", "K 66", "M 2.0 0.0")
        assertEquals(listOf("M 0.0 0.0", "M 1.0 0.0", "K 66", "M 2.0 0.0"), sent())
    }

    @Test
    fun aHelperThatNeverReadsLeavesALimitedQueue() {
        repeat(20) { post("K $it") }
        assertFalse(outbox.post(HelperLine(helper, "K 99") { sent += it }))
        assertEquals(1, full.get())
        assertEquals(20, outbox.size)
        reads.countDown()
        assertEquals(List(20) { "K $it" }, List(20) { sent.poll(5, TimeUnit.SECONDS) })
    }

    @Test
    fun pagesNeverBecomeOneOrPartOfAScroll() {
        val done = LinkedBlockingQueue<MirrorInputEvent>()
        val page = MirrorInputEvent.Scroll(0.5f, 0.5f, 0f, 10f, page = true)
        val wheel = MirrorInputEvent.Scroll(0.5f, 0.5f, 0f, 1f)
        val events = listOf(page, page, wheel, page)
        events.forEach { assertTrue(outbox.post(HelperInput("screen", it) { event -> done += event })) }
        val line = PageSwipe.line(1f, 2f, 3f, 4f, 1f, down = true)
        repeat(2) { post(line) }
        assertEquals(listOf(line, line), sent())
        assertEquals(events, done.toList())
    }

    @Test
    fun theScreensInputWaitsTheSameWay() {
        val done = LinkedBlockingQueue<MirrorInputEvent>()
        val events = listOf(
            MirrorInputEvent.Touch(TouchPhase.DOWN, 0f, 0f, 0u),
            MirrorInputEvent.Touch(TouchPhase.MOVE, 0.1f, 0f, 0u),
            MirrorInputEvent.Touch(TouchPhase.MOVE, 0.2f, 0f, 0u),
            MirrorInputEvent.Touch(TouchPhase.MOVE, 0.3f, 0f, 0u),
            MirrorInputEvent.Touch(TouchPhase.UP, 0.3f, 0f, 0u),
            MirrorInputEvent.Scroll(0f, 0f, 0f, 1f),
            MirrorInputEvent.Scroll(0f, 0f, 0f, 1f),
            MirrorInputEvent.Scroll(0.5f, 0f, 1f, 1f),
        )
        events.forEach { assertTrue(outbox.post(HelperInput("screen", it) { event -> done += event })) }
        sent()
        assertEquals(listOf(events[0], events[1], events[3], events[4], events[5], MirrorInputEvent.Scroll(0.5f, 0f, 1f, 2f)), done.toList())
    }
}
