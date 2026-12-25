// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.core.RingSound.Attempt
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RingSoundTest {
    private val alarm = "content://settings/system/alarm_alert"
    private val bell = "content://media/internal/audio/media/42"

    @Test
    fun nothingPickedRingsWithTheDefaultAlarm() {
        assertEquals(listOf(Attempt(alarm, throughSystem = false)), RingSound.attempts(null, alarm, true))
        assertEquals(listOf(Attempt(alarm, throughSystem = false)), RingSound.attempts("  ", alarm, true))
    }

    @Test
    fun aPickedSoundComesFirstAndTheDefaultStillCatchesItsFailure() {
        assertEquals(
            listOf(
                Attempt(bell, throughSystem = false),
                Attempt(bell, throughSystem = true),
                Attempt(alarm, throughSystem = false),
            ),
            RingSound.attempts(bell, alarm, systemCanLoop = true),
        )
    }

    @Test
    fun androidsPlayerIsSkippedWhereItCantLoop() {
        assertEquals(
            listOf(Attempt(bell, throughSystem = false), Attempt(alarm, throughSystem = false)),
            RingSound.attempts(bell, alarm, systemCanLoop = false),
        )
    }

    @Test
    fun pickingTheDefaultItselfPlaysItOnce() {
        assertEquals(listOf(Attempt(alarm, throughSystem = false)), RingSound.attempts(alarm, alarm, true))
    }

    @Test
    fun withoutADefaultOnlyThePickedSoundIsTried() {
        assertEquals(
            listOf(Attempt(bell, throughSystem = false), Attempt(bell, throughSystem = true)),
            RingSound.attempts(bell, null, true),
        )
        assertEquals(emptyList<Attempt>(), RingSound.attempts(null, null, true))
    }

    @Test
    fun aSoundThatWontStartGivesWayToTheNext() {
        val fallback = RingSound.Fallback(RingSound.attempts(bell, alarm, systemCanLoop = true))
        val tried = mutableListOf<Attempt>()
        val started = fallback.startNext { tried += it; it.throughSystem }
        assertEquals(Attempt(bell, throughSystem = true), started)
        assertEquals(listOf(Attempt(bell, throughSystem = false), Attempt(bell, throughSystem = true)), tried)
    }

    @Test
    fun aPickedSoundThatFailsOnceStartedFallsBackToTheDefaultAlarm() {
        // Android's ringtone player took the picked sound, then never played it (it's gone).
        val fallback = RingSound.Fallback(RingSound.attempts(bell, alarm, systemCanLoop = true))
        assertEquals(Attempt(bell, throughSystem = true), fallback.startNext { it.throughSystem })
        assertEquals(Attempt(alarm, throughSystem = false), fallback.startNext { true })
        // Nothing is tried twice, and an end is an end.
        assertNull(fallback.startNext { true })
    }

    @Test
    fun nothingThatStartsLeavesNothing() {
        val fallback = RingSound.Fallback(RingSound.attempts(bell, alarm, systemCanLoop = false))
        assertNull(fallback.startNext { false })
        assertNull(fallback.startNext { true })
    }

    @Test
    fun thePickersDefaultAndNoAnswerKeepTheDefaultSound() {
        val defaults = setOf(alarm, "content://settings/system/ringtone")
        assertNull(RingSound.fromPicker(null, defaults))
        assertNull(RingSound.fromPicker(alarm, defaults))
        assertNull(RingSound.fromPicker("content://settings/system/ringtone", defaults))
        assertEquals(bell, RingSound.fromPicker(bell, defaults))
    }
}
