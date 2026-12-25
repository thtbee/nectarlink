// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.toggles

import org.junit.Assert.assertEquals
import org.junit.Test

/** A phone volume's few steps as the 0 to 100 a PC's slider shows, and back (#1447). */
class VolumeLevelsTest {
    @Test
    fun theEndsAreTheLowestAndHighestStep() {
        assertEquals(0, PhoneToggles.levelOf(0, 0, 7))
        assertEquals(100, PhoneToggles.levelOf(7, 0, 7))
        assertEquals(0, PhoneToggles.indexFor(0, 0, 7))
        assertEquals(7, PhoneToggles.indexFor(100, 0, 7))
    }

    @Test
    fun anAlarmNeverGoesBelowItsLowestStep() {
        assertEquals(1, PhoneToggles.indexFor(0, 1, 7))
        assertEquals(0, PhoneToggles.levelOf(1, 1, 7))
        assertEquals(100, PhoneToggles.levelOf(7, 1, 7))
    }

    @Test
    fun everyStepComesBackAsItself() {
        for ((min, max) in listOf(0 to 7, 1 to 7, 0 to 15, 0 to 16, 0 to 30)) {
            for (index in min..max) {
                val level = PhoneToggles.levelOf(index, min, max)
                assertEquals("$index of $min..$max", index, PhoneToggles.indexFor(level, min, max))
            }
        }
    }

    @Test
    fun oddValuesStayInRange() {
        assertEquals(0, PhoneToggles.levelOf(-1, 0, 7))
        assertEquals(100, PhoneToggles.levelOf(9, 0, 7))
        assertEquals(0, PhoneToggles.levelOf(0, 0, 0))
        assertEquals(7, PhoneToggles.indexFor(250, 0, 7))
    }
}
