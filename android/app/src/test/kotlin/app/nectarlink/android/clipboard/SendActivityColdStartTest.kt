// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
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

    @Test
    fun `link shared to an unpaired PC never falls through to other paired PCs`() {
        fun pc(id: String, online: Boolean, takesLinks: Boolean) = Device(
            id = id,
            name = id,
            kind = DeviceKind.DESKTOP,
            model = null,
            pairedAt = 0L,
            link = if (online) Link.Online(relayed = false, usb = false, rttMs = 5u) else Link.Offline(null),
            features = if (takesLinks) listOf(Feature("device.links_to_pc", FeatureStatus.Available)) else emptyList(),
        )

        val other = pc("pc-other", online = true, takesLinks = true)
        val noLinks = pc("pc-old", online = true, takesLinks = false)
        val away = pc("pc-away", online = false, takesLinks = false)

        // Explicit target removed/unpaired: must refuse instead of routing to `other`.
        assertEquals(SendActivity.LinkTarget.NotPaired, SendActivity.linkTarget(listOf(other), "pc-gone"))
        assertEquals(SendActivity.LinkTarget.NotPaired, SendActivity.linkTarget(emptyList(), "pc-gone"))

        // Explicit paired target: opens on it when offline or capable, otherwise falls back to text.
        assertEquals(SendActivity.LinkTarget.OpenOn(listOf(other)), SendActivity.linkTarget(listOf(other, noLinks), "pc-other"))
        assertEquals(SendActivity.LinkTarget.OpenOn(listOf(away)), SendActivity.linkTarget(listOf(other, away), "pc-away"))
        assertEquals(SendActivity.LinkTarget.AsText, SendActivity.linkTarget(listOf(other, noLinks), "pc-old"))

        // No explicit target: prefers online link-capable PCs, or all PCs when none are online.
        assertEquals(SendActivity.LinkTarget.OpenOn(listOf(other)), SendActivity.linkTarget(listOf(other, noLinks), null))
        assertEquals(SendActivity.LinkTarget.OpenOn(listOf(away)), SendActivity.linkTarget(listOf(away), null))
        assertEquals(SendActivity.LinkTarget.AsText, SendActivity.linkTarget(listOf(noLinks), null))
    }
}
