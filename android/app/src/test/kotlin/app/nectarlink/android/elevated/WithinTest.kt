// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withTimeout

class WithinTest {
    @Test
    fun givesTheResultOrTheFailureItself() {
        assertEquals(7, within(5_000) { 7 })
        try {
            within<Int>(5_000) { throw IllegalStateException("no") }
            fail("the failure was lost")
        } catch (e: IllegalStateException) {
            assertEquals("no", e.message)
        }
    }

    @Test
    fun somethingThatNeverAnswersIsGivenUpOn() {
        val never = CountDownLatch(1)
        val gaveUp = CountDownLatch(1)
        try {
            within(100, giveUp = { gaveUp.countDown() }) { never.await() }
            fail("it can't have finished")
        } catch (_: IOException) {
        }
        assertTrue(gaveUp.await(5, TimeUnit.SECONDS))
        never.countDown()
    }

    /** What Quit asks for while a start holds the lock: it goes on at once, and the helper stops afterwards. */
    @Test
    fun aStopComesOnceTheLockIsFree() = runBlocking {
        val lock = Mutex(locked = true)
        var stops = 0
        val stopping = CoroutineScope(Dispatchers.IO).stopOnceFree(lock, wanted = { true }) { stops++ }
        assertEquals(0, stops)
        lock.unlock()
        withTimeout(5_000) { stopping.join() }
        assertEquals(1, stops)
        assertTrue("it lets go of the lock", lock.tryLock())
    }

    @Test
    fun aStopThatsNoLongerWantedLeavesTheNewerStart() = runBlocking {
        val lock = Mutex(locked = true)
        var held = true
        var stops = 0
        val stopping = CoroutineScope(Dispatchers.IO).stopOnceFree(lock, wanted = { held }) { stops++ }
        // Opened again before the lock was free.
        held = false
        lock.unlock()
        withTimeout(5_000) { stopping.join() }
        assertEquals(0, stops)
    }
}
