// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ElevatedConsentTest {
    @Test
    fun the_play_build_starts_elevated_only_after_its_disclosure() {
        assertFalse(ElevatedConsent.mayStart(play = true, accepted = false))
        assertTrue(ElevatedConsent.mayStart(play = true, accepted = true))
        // The GitHub and F-Droid builds have no disclosure.
        assertTrue(ElevatedConsent.mayStart(play = false, accepted = false))
    }

    /**
     * A PC on USB starts the helper through startOverUsbLocked(), which start() also
     * calls directly: the check must be inside it, before it asks the PC, and at the
     * top of start(), or a fresh Play install plugged into a PC starts Elevated.
     */
    @Test
    fun every_start_over_usb_checks_the_disclosure_first() {
        val source = File("src/main/kotlin/app/nectarlink/android/elevated/Elevated.kt").readText()
        val usb = source.substringAfter("private suspend fun startOverUsbLocked(): Boolean {")
        assertTrue("startOverUsbLocked checks consent before asking the PC", usb.substringBefore("elevatedUsbStart").contains("if (!consented()) return false"))
        val start = source.substringAfter("suspend fun start(): Boolean = withContext(Dispatchers.IO) {")
        assertTrue("start() checks consent before anything starts", start.substringBefore("hasSystemService()").contains("if (!consented()) return@withContext false"))
        assertTrue("consent is the Play rule", source.contains("ElevatedConsent.mayStart("))
    }
}
