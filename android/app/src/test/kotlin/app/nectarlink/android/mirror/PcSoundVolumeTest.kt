// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PcSoundVolumeTest {
    private fun started(before: Set<String>, now: Set<String>) = startedPlaying(before, now)

    @Test
    fun a_player_starting_takes_the_keys_back() {
        assertTrue(started(emptySet(), setOf("com.music")))
    }

    @Test
    fun a_second_player_starting_beside_one_already_playing_takes_them_back() {
        assertTrue(started(setOf("com.music"), setOf("com.music", "com.video")))
    }

    @Test
    fun a_player_that_keeps_playing_leaves_them_alone() {
        assertFalse(started(setOf("com.music"), setOf("com.music")))
    }

    @Test
    fun players_stopping_leave_them_alone() {
        assertFalse(started(setOf("com.music", "com.video"), setOf("com.video")))
        assertFalse(started(setOf("com.music"), emptySet()))
        assertFalse(started(emptySet(), emptySet()))
    }

    @Test
    fun one_player_handing_over_to_another_takes_them_back() {
        assertTrue(started(setOf("com.music"), setOf("com.video")))
    }
}
