// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.File
import org.junit.Assert.assertEquals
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

    /** A PC (0.1.7 too) refuses the whole start over a `pm grant --user`, so it's never asked for one. */
    @Test
    fun a_start_over_usb_leaves_out_the_grant_for_a_second_user() {
        val source = File("src/main/kotlin/app/nectarlink/android/elevated/Elevated.kt").readText()
        val usb = source.substringAfter("private suspend fun startOverUsbLocked(): Boolean {").substringBefore("runCatching")
        assertTrue(usb.contains("""grants().filterNot { "--user" in it }"""))
    }

    /**
     * A Play install over a GitHub one keeps its Wireless debugging pairing, root
     * or Shizuku setup but not the disclosure. Setting up again through root or
     * Shizuku, or pairing, must not start Elevated before it, and starting up
     * must not wait to start one (which shows Try again, past the disclosure).
     */
    @Test
    fun every_other_way_in_checks_the_disclosure_first() {
        val source = File("src/main/kotlin/app/nectarlink/android/elevated/Elevated.kt").readText()
        fun firstLineOf(signature: String): String {
            assertTrue("$signature is still there", source.contains(signature))
            return source.substringAfter(signature).trimStart().lineSequence().first().trim()
        }
        for (signature in listOf(
            "suspend fun setUpWithRoot(): Boolean = withContext(Dispatchers.IO) {",
            "suspend fun setUpWithShizuku(): Boolean = withContext(Dispatchers.IO) {",
            "suspend fun pair(code: String): Boolean = withContext(Dispatchers.IO) {",
            "suspend fun setUpOverUsb(): Boolean = withContext(Dispatchers.IO) {",
        )) {
            assertEquals("$signature checks consent first", "if (!consented()) return@withContext false", firstLineOf(signature))
        }
        val init = source.substringAfter("fun init(context: Context) {").substringBefore("private fun initSystemService()")
        assertTrue("init waits to start only after the disclosure", init.contains("if (consented() && hasAnyBackendSetUp()) {"))
        assertFalse("init has no other wait to start", init.replace("if (consented() && hasAnyBackendSetUp()) {", "").contains("hasAnyBackendSetUp()"))
    }

    /** Try again, shown while Elevated waits to start, goes through the disclosure too. */
    @Test
    fun try_again_asks_for_the_disclosure() {
        val source = File("src/main/kotlin/app/nectarlink/android/ui/settings/PowerPage.kt").readText()
        assertTrue("Elevated's Try again is still there", source.contains("Elevated.State.Waiting -> FilledTonalButton(onClick = {"))
        val waiting = source.substringAfter("Elevated.State.Waiting -> FilledTonalButton(onClick = {").substringBefore("Elevated.State.Running ->")
        assertEquals(
            "Disclosures.before(context, Disclosures.Kind.Elevated) {",
            waiting.trimStart().lineSequence().first().trim(),
        )
    }
}
