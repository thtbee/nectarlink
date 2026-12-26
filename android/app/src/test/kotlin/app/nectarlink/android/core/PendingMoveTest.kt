// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PendingMoveTest {

    @Test
    fun `movements add up while one send waits`() {
        val move = PendingMove()
        assertTrue(move.add("pc", 1f, 2f))
        assertFalse(move.add("pc", 3f, 4f))
        assertEquals(PendingMove.Move("pc", 4f, 6f), move.take())
        assertNull(move.take())
    }

    @Test
    fun `another pc starts from nothing`() {
        val move = PendingMove()
        assertTrue(move.add("a", 1f, 1f))
        assertFalse(move.add("b", 2f, 3f))
        assertEquals(PendingMove.Move("b", 2f, 3f), move.take())
    }

    @Test
    fun `a movement let go doesn't hold back the next one`() {
        val move = PendingMove()
        assertTrue(move.add("pc", 1f, 1f))
        move.take()
        assertTrue(move.add("pc", 2f, 2f))
        assertEquals(PendingMove.Move("pc", 2f, 2f), move.take())
    }
}
