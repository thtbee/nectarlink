// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import app.nectarlink.android.core.CoreStatus
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SendActivityColdStartTest {
    @Test
    fun webLinkKeepsShortTitlesButSkipsLongDocuments() {
        val link = "HTTPS://example.com"
        assertEquals(link, SendActivity.webLink("  " + "word\t".repeat(11) + link + "\n"))
        assertNull(SendActivity.webLink("word ".repeat(12) + link))
        assertNull(SendActivity.webLink("word ".repeat(100_000) + link))
        assertNull(SendActivity.webLink(link + "x".repeat(4096)))
    }

    @Test
    fun returnsReadyImmediatelyWhenCoreIsAlreadyReady() = runBlocking {
        val statuses = MutableStateFlow<CoreStatus>(CoreStatus.Ready("phone-1"))
        var started = false
        val (outcome, failure) = SendActivity.awaitCoreReadyOutcome(
            statuses = statuses,
            start = { started = true },
            timeoutMs = 1_000L,
        )
        assertTrue(started)
        assertEquals(SendActivity.CoreReadyOutcome.Ready, outcome)
        assertNull(failure)
    }

    @Test
    fun waitsUntilStartingTransitionsToReady() = runBlocking {
        val statuses = MutableStateFlow<CoreStatus>(CoreStatus.Starting)
        val starter = launch {
            delay(40L)
            statuses.value = CoreStatus.Ready("phone-1")
        }
        val (outcome, failure) = SendActivity.awaitCoreReadyOutcome(statuses, timeoutMs = 1_000L)
        starter.join()
        assertEquals(SendActivity.CoreReadyOutcome.Ready, outcome)
        assertNull(failure)
    }

    @Test
    fun reportsFailureInsteadOfDispatchingWhenCoreStartupFails() = runBlocking {
        val statuses = MutableStateFlow<CoreStatus>(CoreStatus.Starting)
        val starter = launch {
            delay(40L)
            statuses.value = CoreStatus.Failed("boom")
        }
        val (outcome, failure) = SendActivity.awaitCoreReadyOutcome(statuses, timeoutMs = 1_000L)
        starter.join()
        assertEquals(SendActivity.CoreReadyOutcome.Failed, outcome)
        assertEquals("boom", failure)
    }

    @Test
    fun reportsTimedOutInsteadOfHangingWhenCoreStaysStarting() = runBlocking {
        val statuses = MutableStateFlow<CoreStatus>(CoreStatus.Starting)
        val (outcome, failure) = SendActivity.awaitCoreReadyOutcome(statuses, timeoutMs = 60L)
        assertEquals(SendActivity.CoreReadyOutcome.TimedOut, outcome)
        assertNull(failure)
    }
}
