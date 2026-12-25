// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.Application
import android.net.Uri
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The name a pairing link shows before the user says yes. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PairingLinksTest {

    private fun link(name: String) = "nectarlink://pair?v=0&n=" + Uri.encode(name)

    @Test
    fun anOrdinaryNameIsShownAsItIs() {
        assertEquals("Bee's PC", pairingLinkName(link(" Bee's PC ")))
        assertEquals("工作电脑 🐝", pairingLinkName(link("工作电脑 🐝")))
    }

    @Test
    fun aLinkIsUsedOnceUntilItIsOpenedAgain() {
        val links = PairingLinks(org.robolectric.RuntimeEnvironment.getApplication())
        assertTrue(links.consume("a"))
        assertTrue(links.consume("b"))
        assertFalse(links.consume("a"))
        links.forget("a")
        assertFalse(links.isUsed("a"))
        assertTrue("others stay used", links.isUsed("b"))
        assertTrue(links.consume("a"))
    }

    @Test
    fun aLongNameIsCutToOneLine() {
        val name = pairingLinkName(link("🐝".repeat(900)))!!
        assertEquals(40, name.codePointCount(0, name.length))
        assertEquals("a b", pairingLinkName(link("a\n\n\n\u2028b")))
    }

    @Test
    fun charactersThatDontShowOrReorderTextAreLeftOut() {
        assertEquals("cod exe", pairingLinkName(link("cod\u202Eexe\u200B")))
        assertNull(pairingLinkName(link("\u200E\u0007 ")))
        assertNull(pairingLinkName("nectarlink://pair?v=0"))
    }
}
