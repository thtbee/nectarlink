// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.fail
import org.junit.Test
import java.io.IOException
import java.net.ServerSocket
import kotlin.concurrent.thread

/** What each side's answer covers. The exchange itself, over sockets, is in [HelperDoorTest]. */
class HelperProofTest {
    private val token = "0123456789abcdef".repeat(3)
    private val ends = HelperProof.ends(Loopback.V6, 40_000, Loopback.V6, 50_000)
    private val app = "a".repeat(64)
    private val helper = "b".repeat(64)

    private fun answer(
        token: String = this.token,
        who: String = HelperProof.APP,
        ends: String = this.ends,
        app: String = this.app,
        helper: String = this.helper,
        request: String = "H",
    ) = HelperProof.answer(token, who, ends, app, helper, request)

    @Test
    fun anAnswerIsForOneSideOneConnectionAndOneRequest() {
        val answer = answer()
        assertEquals(answer, answer())
        assertNotEquals(answer, answer(token = "f".repeat(48)))
        assertNotEquals(answer, answer(who = HelperProof.HELPER))
        assertNotEquals(answer, answer(ends = HelperProof.ends(Loopback.V4, 40_000, Loopback.V4, 50_000)))
        assertNotEquals(answer, answer(ends = HelperProof.ends(Loopback.V6, 40_000, Loopback.V6, 50_001)))
        assertNotEquals(answer, answer(app = helper))
        assertNotEquals(answer, answer(helper = app))
        assertNotEquals(answer, answer(request = "A"))
    }

    @Test
    fun aHelperOnlyOn127001IsReachedFromAPhoneWhoseLoopbackIsIpv6() {
        ServerSocket(0, 4, Loopback.V4).use { server ->
            thread(isDaemon = true) { HelperDoor(server, token, log = {}) { _, _, _ -> }.run() }
            HelperProof.open(server.localPort, token, "H", 2_000, Loopback.candidates(Loopback.V6)).use { socket ->
                assertEquals(Loopback.V4, socket.inetAddress)
            }
        }
    }

    @Test
    fun aListenerThatNeverAnswersTimesOut() {
        ServerSocket(0, 4, Loopback.V4).use { server ->
            thread(isDaemon = true) { runCatching { server.accept().getInputStream().run { while (read() >= 0) Unit } } }
            try {
                HelperProof.open(server.localPort, token, "H", 300, listOf(Loopback.V4)).close()
                fail("a silent listener should not be trusted")
            } catch (_: IOException) {
            }
        }
    }
}
