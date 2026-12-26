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
}
