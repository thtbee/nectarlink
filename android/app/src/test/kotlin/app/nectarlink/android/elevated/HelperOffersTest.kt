// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    /** Going on with what an app has open needs the helper, and an Android that lets it move and read tasks. */
    @Test
    fun continuing_an_app_needs_the_helper_and_android_12() {
        assertTrue(HelperOffers.appContinue(connected = true, sdk = 31))
        assertFalse(HelperOffers.appContinue(connected = true, sdk = 30))
        assertFalse(HelperOffers.appContinue(connected = false, sdk = 36))
    }

    /** An older helper only ever gets the line it knows, unless there's something new to say. */
    @Test
    fun an_app_windows_line_says_how_only_where_it_must() {
        val line = "V 1080 1920 420 8000000 60 com.example h264"
        assertEquals(line, HelperOffers.windowLine(line, 0, continues = false, unlessInFront = false))
        assertEquals("$line 10", HelperOffers.windowLine(line, 10, continues = false, unlessInFront = false))
        assertEquals("$line 0 continue", HelperOffers.windowLine(line, 0, continues = true, unlessInFront = false))
        assertEquals("$line 10 continue unless-in-front", HelperOffers.windowLine(line, 10, continues = true, unlessInFront = true))
    }

    /** #1424: touching the phone lights its screen, dark for a PC, where the helper can tell. */
    @Test
    fun screen_pickup_is_offered_by_a_connected_helper_that_reads_the_touchscreen_outside_the_play_build() {
        assertTrue(HelperOffers.screenPickup(play = false, connected = true, helperSaid = true, serviceDarkens = false))
        // Play Protect takes reading the phone's input devices for a keylogger.
        assertFalse(HelperOffers.screenPickup(play = true, connected = true, helperSaid = true, serviceDarkens = false))
        // Gone, unable to read the touchscreen, or the system service darkens the screen instead.
        assertFalse(HelperOffers.screenPickup(play = false, connected = false, helperSaid = true, serviceDarkens = false))
        assertFalse(HelperOffers.screenPickup(play = false, connected = true, helperSaid = false, serviceDarkens = false))
        assertFalse(HelperOffers.screenPickup(play = false, connected = true, helperSaid = true, serviceDarkens = true))
    }

    /** The Play build's helper never lists the phone's input devices, let alone opens them. */
    @Test
    fun the_play_builds_helper_never_reads_the_phones_input_devices() {
        var listed = 0
        val devices = listOf(PhysicalInput.Device("/dev/input/event2", "touch", PhysicalInput.Kind.TOUCHSCREEN))
        assertEquals(emptyList<PhysicalInput.Device>(), InputServer.pickupDevicesFor(play = true) { listed++; devices })
        assertEquals(0, listed)
        assertEquals(devices, InputServer.pickupDevicesFor(play = false) { listed++; devices })
        assertEquals(1, listed)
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
     * Each way the helper ends (its root process or its socket) forgets where it
     * listens along with its line, as stopping it does, so nothing goes on
     * offering what it did.
     */
    @Test
    fun every_end_of_the_helper_forgets_where_it_listens() {
        for (guard in listOf("if (rootProcess === proc) {", "if (socket === local) {")) {
            assertTrue("$guard is still there", source.contains(guard))
            val body = source.substringAfter(guard).lineSequence().drop(1).take(3).map { it.trim() }.toList()
            assertEquals("$guard clears the line first", "input = null", body[0])
            assertEquals("$guard forgets the helper with it", "helper = null", body[1])
        }
    }

    /**
     * Wireless debugging going off ends the shell the helper was started from, not always the
     * helper (#1791): its line stays, and it's asked whether it still answers.
     */
    @Test
    fun the_shell_ending_leaves_the_helper_to_its_own_connection() {
        val body = source.substringAfter("(shell === stream).also {").substringBefore("}.start()")
        assertTrue("the helper is asked", body.contains("checkHelper()"))
        for (end in listOf("input = null", "helper = null", "socket?.close()", "helperEnded()")) {
            assertFalse("$end is for its own connection", body.contains(end))
        }
    }

    @Test
    fun what_the_helper_offers_goes_by_its_connection() {
        assertTrue(source.contains("val supportsAppProfiles: Boolean get() = HelperOffers.appProfiles(helperConnected)"))
        assertTrue(source.contains("connected = helperConnected,"))
        assertTrue(source.contains("HelperOffers.connected(hasPort = helper != null, hasLine = input != null)"))
    }
}
