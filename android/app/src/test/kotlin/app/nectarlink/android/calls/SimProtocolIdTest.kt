// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SimProtocolIdTest {
    @Test
    fun short_ids_stay_readable_and_unchanged() {
        assertEquals("SIM1", simProtocolId("SIM1"))
        assertEquals("a".repeat(64), simProtocolId("a".repeat(64)))
    }

    @Test
    fun long_ids_fit_the_protocol_without_truncation_collisions() {
        val first = "account-" + "a".repeat(100)
        val second = "account-" + "a".repeat(99) + "b"
        val firstId = simProtocolId(first)
        val secondId = simProtocolId(second)
        assertEquals(64, firstId.length)
        assertTrue(firstId.startsWith("h"))
        assertNotEquals(first, firstId)
        assertNotEquals(firstId, secondId)
    }

    @Test
    fun utf8_bytes_are_the_limit_not_characters() {
        val sixtyThreeAsciiPlusTwoByteRune = "a".repeat(63) + "é"
        assertEquals(65, sixtyThreeAsciiPlusTwoByteRune.toByteArray(Charsets.UTF_8).size)
        assertEquals(64, simProtocolId(sixtyThreeAsciiPlusTwoByteRune).length)
    }

    @Test
    fun ids_with_control_characters_are_hashed() {
        val id = simProtocolId("sim\t1")
        assertEquals(64, id.length)
        assertTrue(id.startsWith("h"))
        assertTrue(id.none(Char::isISOControl))
        assertNotEquals(id, simProtocolId("sim\t2"))
    }
}
