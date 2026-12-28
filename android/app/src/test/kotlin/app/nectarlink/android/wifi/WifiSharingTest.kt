// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOffer
import app.nectarlink.core.WifiOfferFailure
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.WifiSecurity
import app.nectarlink.core.WifiShareEnd
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class WifiSharingTest {
    private val network = WifiNetwork("Cafe".toByteArray(), "Cafe", WifiSecurity.PSK, false, "correct horse")
    private val offer = WifiOffer("a1", "Cafe", WifiSecurity.PSK, false)

    @After
    fun forget() {
        WifiSharing.clear("pc")
        listOf("a1", "a2").forEach { WifiSharing.takeOffer("pc", it) }
    }

    @Test
    fun anOfferGoesToItsOwnEnd() {
        WifiSharing.offering("pc", network, "a1")
        WifiSharing.ended("pc", "older", WifiShareEnd.NoAnswer)
        WifiSharing.refused("pc", "older", WifiOfferFailure.Busy())
        assertEquals("another offer's end", WifiSend.Offered("Cafe", "a1"), WifiSharing.sends.value["pc"])
        val saved = WifiShareEnd.Answered(WifiOutcome.SAVED, given = true)
        WifiSharing.ended("pc", "a1", saved)
        assertEquals(WifiSend.Ended("Cafe", saved), WifiSharing.sends.value["pc"])
        assertNull("nothing left to take back", WifiSharing.clear("pc"))
    }

    @Test
    fun oneThatIsStillBeingSentCanBeTakenBack() {
        WifiSharing.offering("pc", network, "a1")
        assertEquals("a1", WifiSharing.clear("pc"))
        WifiSharing.ended("pc", "a1", WifiShareEnd.Closed)
        assertNull(WifiSharing.sends.value["pc"])
    }

    @Test
    fun aTapAnswersOnlyTheOfferItWasMeantFor() {
        WifiSharing.offered("pc", offer)
        assertNull(WifiSharing.takeOffer("other", "a1"))
        WifiSharing.offered("pc", offer.copy(id = "a2", name = "Other"))
        assertNull("replaced by another one", WifiSharing.takeOffer("pc", "a1"))
        assertEquals("Other", WifiSharing.takeOffer("pc", "a2")?.name)
        assertNull("only once", WifiSharing.takeOffer("pc", "a2"))
    }

    @Test
    fun noStateHoldsThePassword() {
        WifiSharing.offering("pc", network, "a1")
        assertFalse("correct horse" in WifiSharing.sends.value.toString())
    }

    @Test
    fun aCopiedPasswordIsClearedOnceNectarLinkIsBack() {
        val copied = CopiedPassword()
        assertNull(copied.takeOnReturn(10_000))
        copied.put("first one", nowMs = 10_000)
        assertNull("still on the way to Wi-Fi settings", copied.takeOnReturn(10_500))
        assertEquals("first one", copied.takeOnReturn(20_000))
        assertNull("once", copied.takeOnReturn(30_000))
        copied.put("second one", nowMs = 40_000)
        assertNull("the minute of an earlier copy", copied.takeAfter(10_000))
        assertEquals("second one", copied.takeAfter(40_000))
    }
}
