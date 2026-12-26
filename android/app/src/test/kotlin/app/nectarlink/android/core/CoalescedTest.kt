// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test

/** A burst of clips reloads the clipboard history once or twice, never once per clip at the same time (#1217). */
class CoalescedTest {

    @Test
    fun aBurstWhileARunIsGoingRunsOnceMoreAfterIt() = runBlocking {
        val runs = AtomicInteger(0)
        val atOnce = AtomicInteger(0)
        val mostAtOnce = AtomicInteger(0)
        val firstStarted = CompletableDeferred<Unit>()
        val letFirstFinish = CompletableDeferred<Unit>()
        val reload = Coalesced(this, Dispatchers.Default) {
            val now = atOnce.incrementAndGet()
            mostAtOnce.accumulateAndGet(now) { a, b -> maxOf(a, b) }
            if (runs.incrementAndGet() == 1) {
                firstStarted.complete(Unit)
                letFirstFinish.await()
            }
            atOnce.decrementAndGet()
        }

        reload.request()
        withTimeout(5_000) { firstStarted.await() }
        repeat(1_000) { reload.request() }
        letFirstFinish.complete(Unit)
        val workers = coroutineContext.job.children.toList()
        withTimeout(5_000) { workers.joinAll() }
        assertEquals(2, runs.get())
        assertEquals(1, mostAtOnce.get())
    }

    @Test
    fun askedWhenIdleItRunsAgain() = runBlocking {
        val runs = AtomicInteger(0)
        val reload = Coalesced(this, Dispatchers.Default) { runs.incrementAndGet() }

        reload.request()
        val first = coroutineContext.job.children.toList()
        withTimeout(5_000) { first.joinAll() }
        assertEquals(1, runs.get())
        reload.request()
        val second = coroutineContext.job.children.toList()
        withTimeout(5_000) { second.joinAll() }
        assertEquals(2, runs.get())
    }
}
