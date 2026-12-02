// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.usb

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AdbProbeTest {
    private val pc = "ybndrfg8ejkmcpqxot1uwisza345h769ybndrfg8ejkmcpqxot1u"
    private val nonce = "00112233445566778899aabbccddeeff"
    private val phone = "phone-id"

    private fun ask(uid: Int, segments: List<String> = listOf("usb", pc, nonce)): Pair<String?, List<Pair<String, String>>> {
        val asked = mutableListOf<Pair<String, String>>()
        val answer = AdbProbe.answer(uid, segments) { p, n ->
            asked += p to n
            phone
        }
        return answer to asked
    }

    @Test
    fun theShellAndRootGetThePhonesId() {
        for (uid in listOf(2000, 0)) {
            val (answer, asked) = ask(uid)
            assertEquals("uid $uid", phone, answer)
            assertEquals(listOf(pc to nonce), asked)
        }
    }

    @Test
    fun anAppGetsNothingWhateverItHolds() {
        // An app's UID, the same app in a work profile, a system app, and the shell's
        // app ID shifted by one: none is the shell, and the core is never asked.
        for (uid in listOf(10123, 1010123, 1000, 1001, 1999, 2001, 99_999, -1, -2000)) {
            val (answer, asked) = ask(uid)
            assertNull("uid $uid", answer)
            assertTrue("uid $uid", asked.isEmpty())
        }
    }

    @Test
    fun theShellOrRootInAnotherUserCounts() {
        assertTrue(AdbProbe.isShellOrRoot(1002000))
        assertTrue(AdbProbe.isShellOrRoot(1000000))
        assertFalse(AdbProbe.isShellOrRoot(1002001))
    }

    @Test
    fun onlyAProbePathIsOne() {
        val bad = listOf(
            emptyList(),
            listOf("usb", pc),
            listOf("usb", pc, nonce, "more"),
            listOf("v1", pc, nonce),
            listOf("usb", pc.uppercase(), nonce),
            listOf("usb", pc.dropLast(1), nonce),
            listOf("usb", pc.dropLast(1) + "l", nonce),
            listOf("usb", pc, nonce.uppercase()),
            listOf("usb", pc, nonce.dropLast(1)),
            listOf("usb", pc, nonce.dropLast(1) + "g"),
            listOf("usb", pc, "$nonce;id"),
        )
        for (segments in bad) {
            val (answer, asked) = ask(2000, segments)
            assertNull("$segments", answer)
            assertTrue("$segments", asked.isEmpty())
        }
    }

    @Test
    fun noAnswerWhenTheCoreHasNone() {
        assertNull(AdbProbe.answer(2000, listOf("usb", pc, nonce)) { _, _ -> null })
    }
}
