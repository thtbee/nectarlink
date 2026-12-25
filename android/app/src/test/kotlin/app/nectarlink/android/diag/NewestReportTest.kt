// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class NewestReportTest {
    @Test
    fun aNewerReportIsMadeLastAndIsTheOnlyOneShown() = runTest {
        val newest = NewestReport(this, Mutex())
        val made = mutableListOf<String>()
        val shown = mutableListOf<String>()
        val logRead = CompletableDeferred<Unit>()

        // Making one can't be cut short: it reads the logs first.
        newest.make(
            make = {
                withContext(NonCancellable) { logRead.await() }
                made += "with the log"
                "with the log"
            },
            show = { shown += it },
        )
        runCurrent()
        newest.make(make = { made += "without the log"; "without the log" }, show = { shown += it })
        runCurrent()
        assertEquals(emptyList<String>(), made)

        logRead.complete(Unit)
        runCurrent()
        assertEquals("without the log", made.last())
        assertEquals(listOf("without the log"), shown)
    }

    @Test
    fun aReportWaitsForTheDevicesThatWereAsked() = runTest {
        val newest = NewestReport(this, Mutex())
        val answered = CompletableDeferred<Unit>()
        val asking = launch { answered.await() }
        val shown = mutableListOf<Int>()

        newest.make(after = asking, make = { 1 }, show = { shown += it })
        runCurrent()
        // A part left out meanwhile: still after the answer, and only once.
        newest.make(after = asking, make = { 2 }, show = { shown += it })
        runCurrent()
        assertEquals(emptyList<Int>(), shown)

        answered.complete(Unit)
        runCurrent()
        assertEquals(listOf(2), shown)
    }
}
