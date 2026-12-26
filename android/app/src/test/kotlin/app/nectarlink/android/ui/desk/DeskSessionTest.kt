// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** #1356: the clock comes back from the Deck or the remote in the day or night it was in. */
class DeskSessionTest {
    @Test
    fun night_by_hand_survives_coming_back_with_the_same_reading() {
        val session = DeskSession()
        session.sensor(roomDark = false, autoNight = true)
        session.nightByHand = true
        // The clock shows again after the Deck: same reading, same switch.
        session.sensor(roomDark = false, autoNight = true)
        assertEquals(true, session.nightByHand)
    }

    @Test
    fun a_change_in_the_room_hands_night_back_to_the_sensor() {
        val session = DeskSession()
        session.sensor(roomDark = false, autoNight = true)
        session.nightByHand = true
        session.sensor(roomDark = true, autoNight = true)
        assertNull(session.nightByHand)
        assertTrue(session.roomDark)
    }

    @Test
    fun turning_the_sensor_off_hands_night_back() {
        val session = DeskSession()
        session.sensor(roomDark = false, autoNight = true)
        session.nightByHand = false
        session.sensor(roomDark = false, autoNight = false)
        assertNull(session.nightByHand)
    }

    @Test
    fun the_first_reading_keeps_what_was_picked() {
        val session = DeskSession(nightByHand = true)
        session.sensor(roomDark = true, autoNight = true)
        assertEquals(true, session.nightByHand)
    }

    @Test
    fun it_survives_being_saved() {
        val session = DeskSession()
        session.sensor(roomDark = true, autoNight = true)
        session.nightByHand = false
        val saved = with(DeskSession.Saver) { SaverScope { true }.save(session) }!!
        val back = DeskSession.Saver.restore(saved)!!
        assertEquals(false, back.nightByHand)
        assertTrue(back.roomDark)
        // The restored session still knows the sensor was on, so the same reading keeps the pick.
        back.sensor(roomDark = true, autoNight = true)
        assertEquals(false, back.nightByHand)
        assertEquals(DeskPage.Clock, back.page)
    }

    @Test
    fun saved_session_keeps_active_page_and_restores_legacy_state() {
        val session = DeskSession(nightByHand = true, page = DeskPage.Remote)
        val saved = with(DeskSession.Saver) { SaverScope { true }.save(session) }!!
        val back = DeskSession.Saver.restore(saved)!!
        assertEquals(true, back.nightByHand)
        assertEquals(DeskPage.Remote, back.page)

        // Legacy 3-item saved state (before pager) restores safely to Clock.
        val legacy = DeskSession.Saver.restore(listOf(1, 1, 1))!!
        assertEquals(true, legacy.nightByHand)
        assertTrue(legacy.roomDark)
        assertEquals(DeskPage.Clock, legacy.page)
    }
}
