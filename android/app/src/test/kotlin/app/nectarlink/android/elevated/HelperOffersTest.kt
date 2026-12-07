// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HelperOffersTest {
    @Test
    fun a_helper_counts_as_connected_only_with_its_port_and_its_line() {
        assertTrue(HelperOffers.connected(hasPort = true, hasLine = true))
        // Its line closed: the helper went away, whatever was remembered of it.
        assertFalse(HelperOffers.connected(hasPort = true, hasLine = false))
        assertFalse(HelperOffers.connected(hasPort = false, hasLine = true))
        assertFalse(HelperOffers.connected(hasPort = false, hasLine = false))
    }

    /** #528: a phone whose Elevated stopped offered looking after its apps, and a PC's tap opened their menu. */
    @Test
    fun a_helper_that_went_away_offers_no_app_management() {
        val gone = HelperOffers.connected(hasPort = true, hasLine = false)
        assertFalse(HelperOffers.appManage(play = false, connected = gone, mainUser = true))
        assertFalse(HelperOffers.appProfiles(gone))
    }

    @Test
    fun app_management_is_for_the_main_user_outside_the_play_build() {
        assertTrue(HelperOffers.appManage(play = false, connected = true, mainUser = true))
        assertFalse(HelperOffers.appManage(play = true, connected = true, mainUser = true))
        assertFalse(HelperOffers.appManage(play = false, connected = true, mainUser = false))
        assertTrue(HelperOffers.appProfiles(true))
    }

    @Test
    fun only_a_line_break_stops_a_line() {
        assertTrue(HelperOffers.sendable("K 66"))
        assertTrue(HelperOffers.sendable("@12 B dGV4dA== - 0"))
        assertFalse(HelperOffers.sendable("C pm list\npackages"))
        assertFalse(HelperOffers.sendable("T \r"))
    }

    private val source by lazy { File("src/main/kotlin/app/nectarlink/android/elevated/Elevated.kt").readText() }

    /**
     * Each way the helper's connection ends (its root process, its Wireless
     * debugging shell, or its socket) forgets where it listens along with its
     * line, as stopping it does, so nothing goes on offering what it did.
     */
    @Test
    fun every_end_of_the_helper_forgets_where_it_listens() {
        for (guard in listOf("if (rootProcess === proc) {", "if (shell === stream) {", "if (socket === local) {")) {
            assertTrue("$guard is still there", source.contains(guard))
            val body = source.substringAfter(guard).lineSequence().drop(1).take(3).map { it.trim() }.toList()
            assertEquals("$guard clears the line first", "input = null", body[0])
            assertEquals("$guard forgets the helper with it", "helper = null", body[1])
        }
    }

    @Test
    fun what_the_helper_offers_goes_by_its_connection() {
        assertTrue(source.contains("val supportsAppProfiles: Boolean get() = HelperOffers.appProfiles(helperConnected)"))
        assertTrue(source.contains("connected = helperConnected,"))
        assertTrue(source.contains("HelperOffers.connected(hasPort = helper != null, hasLine = input != null)"))
    }

    /** A refused line used to throw inside the write and drop the helper's line while Elevated still showed it running. */
    @Test
    fun a_refused_line_keeps_the_helper_connected() {
        val sendNow = source.substringAfter("private fun sendNow(writer: Writer, line: String): Boolean {")
        val refused = sendNow.substringBefore("return try {")
        assertTrue(refused.contains("if (!HelperOffers.sendable(line)) {"))
        assertTrue(refused.contains("return false"))
        assertFalse(refused.contains("input = null"))
        assertFalse(sendNow.substringBefore("private val PACKAGE").contains("require("))
    }
}
