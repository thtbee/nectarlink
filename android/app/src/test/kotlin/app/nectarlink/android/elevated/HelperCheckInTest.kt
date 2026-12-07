// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class HelperCheckInTest {
    private val token = "0123456789abcdef".repeat(3)
    private val otherToken = "fedcba9876543210".repeat(3)
    private val port = 41234

    private fun segments(port: Int = this.port, proof: String = HelperCheckIn.proof(token, port)) =
        listOf(HelperCheckIn.PATH, port.toString(), proof)

    @Test
    fun theShellAndRootAreTakenInAnyUser() {
        for (uid in listOf(2000, 0, 1_002_000, 1_000_000)) {
            assertEquals("uid $uid", port, HelperCheckIn.portFor(uid, segments(), token))
        }
    }

    @Test
    fun anAppIsNeverTakenEvenWithTheRightProof() {
        // An app, the same app in a work profile, the system, and IDs next to the shell's.
        for (uid in listOf(10123, 1_010_123, 1000, 1999, 2001, 99_999, -1, -2000)) {
            assertNull("uid $uid", HelperCheckIn.portFor(uid, segments(), token))
        }
    }

    @Test
    fun theProofMustBeForThisTokenAndThisPort() {
        assertNull(HelperCheckIn.portFor(2000, segments(proof = HelperCheckIn.proof(otherToken, port)), token))
        assertNull(HelperCheckIn.portFor(2000, segments(proof = HelperCheckIn.proof(token, port + 1)), token))
        assertNull(HelperCheckIn.portFor(2000, segments(), otherToken))
        assertNull(HelperCheckIn.portFor(2000, segments(), null))
    }

    @Test
    fun malformedCheckInsAreRefused() {
        val proof = HelperCheckIn.proof(token, port)
        val bad = listOf(
            listOf(HelperCheckIn.PATH, port.toString()),
            listOf(HelperCheckIn.PATH, port.toString(), proof, "more"),
            listOf("usb", port.toString(), proof),
            listOf(HelperCheckIn.PATH, "0$port", proof),
            listOf(HelperCheckIn.PATH, "+$port", proof),
            listOf(HelperCheckIn.PATH, "0", HelperCheckIn.proof(token, 0)),
            listOf(HelperCheckIn.PATH, "70000", HelperCheckIn.proof(token, 70000)),
            listOf(HelperCheckIn.PATH, port.toString(), proof.uppercase()),
            listOf(HelperCheckIn.PATH, port.toString(), proof.dropLast(2)),
            listOf(HelperCheckIn.PATH, port.toString(), token),
        )
        for (segments in bad) assertNull(segments.toString(), HelperCheckIn.portFor(2000, segments, token))
    }

    @Test
    fun theCommandAsksTheAppsOwnProviderInTheGivenUser() {
        val proof = HelperCheckIn.proof(token, port)
        assertEquals(
            listOf("content", "query", "--user", "10", "--uri", "content://app.example.adbprobe/helper/$port/$proof"),
            HelperCheckIn.command("app.example", port, proof, 10),
        )
    }

    @Test
    fun onlyARowSayingOkMeansTheAppTookIt() {
        assertTrue(HelperCheckIn.accepted("Row: 0 helper=ok\n"))
        assertFalse(HelperCheckIn.accepted("No result found.\n"))
        assertFalse(HelperCheckIn.accepted("Error while accessing provider:app.example.adbprobe\n"))
        assertFalse(HelperCheckIn.accepted(""))
    }

    @Test
    fun usersAreReadFromPmListUsers() {
        val output = "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Work profile:1030} running\n\tUserInfo{11:Clone:1010}\n"
        assertEquals(listOf(0, 10, 11), HelperCheckIn.users(output))
        assertEquals(emptyList<Int>(), HelperCheckIn.users("Error: couldn't list users"))
    }

    @Test
    fun aCheckInBeforeTheWaitCounts() {
        HelperCheckIn.expect(token)
        assertTrue(HelperCheckIn.report(2000, segments()))
        assertTrue(HelperCheckIn.await(token, port, 0))
        // Only for the port it checked in for.
        assertFalse(HelperCheckIn.await(token, port + 1, 0))
    }

    @Test
    fun aCheckInDuringTheWaitEndsIt() {
        HelperCheckIn.expect(token)
        val waiting = CountDownLatch(1)
        val result = arrayOfNulls<Boolean>(1)
        val waiter = thread {
            waiting.countDown()
            result[0] = HelperCheckIn.await(token, port, 10_000)
        }
        assertTrue(waiting.await(5, TimeUnit.SECONDS))
        Thread.sleep(50)
        assertTrue(HelperCheckIn.report(2000, segments()))
        waiter.join(5_000)
        assertEquals(true, result[0])
    }

    @Test
    fun noCheckInMeansNoHelper() {
        HelperCheckIn.expect(token)
        val started = System.nanoTime()
        assertFalse(HelperCheckIn.await(token, port, 100))
        assertTrue(TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - started) >= 90)
    }

    @Test
    fun anAppsCheckInIsNotTaken() {
        HelperCheckIn.expect(token)
        assertFalse(HelperCheckIn.report(10123, segments()))
        assertFalse(HelperCheckIn.await(token, port, 0))
    }

    @Test
    fun anEarlierStartsCheckInDoesntCountForTheNextOne() {
        HelperCheckIn.expect(otherToken)
        assertTrue(HelperCheckIn.report(2000, segments(proof = HelperCheckIn.proof(otherToken, port))))
        HelperCheckIn.expect(token)
        assertFalse(HelperCheckIn.await(token, port, 0))
        // A late check-in from the earlier start isn't taken either.
        assertFalse(HelperCheckIn.report(2000, segments(proof = HelperCheckIn.proof(otherToken, port))))
        assertFalse(HelperCheckIn.await(otherToken, port, 0))
    }
}
