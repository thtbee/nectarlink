// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AwakeHoldsTest {
    @Test
    fun `the locks stay until the last holder lets go`() {
        val holds = AwakeHolds()
        holds.hold("stream", now = 0, forMs = 1_000)
        holds.hold("transfer:a", now = 0, forMs = 1_000)
        holds.hold("transfer:b", now = 0, forMs = 1_000)
        holds.release("transfer:a")
        assertTrue(holds.prune(10))
        holds.release("stream")
        assertTrue(holds.prune(10))
        holds.release("transfer:b")
        assertFalse(holds.prune(10))
    }

    @Test
    fun `a holder counts once however often it renews`() {
        val holds = AwakeHolds()
        repeat(5) { holds.hold("transfer:a", now = it.toLong(), forMs = 1_000) }
        assertEquals(1, holds.size)
        holds.release("transfer:a")
        assertFalse(holds.prune(10))
    }

    @Test
    fun `letting go of what never held changes nothing`() {
        val holds = AwakeHolds()
        holds.hold("stream", now = 0, forMs = 1_000)
        holds.release("transfer:gone")
        assertTrue(holds.prune(10))
        assertEquals(1, holds.size)
    }

    @Test
    fun `a holder that never lets go runs out`() {
        val holds = AwakeHolds()
        holds.hold("transfer:a", now = 0, forMs = 600_000)
        assertTrue(holds.prune(599_999))
        assertFalse(holds.prune(600_000))
        assertNull(holds.nextExpiry())
    }

    @Test
    fun `renewing pushes the end back`() {
        val holds = AwakeHolds()
        holds.hold("transfer:a", now = 0, forMs = 1_000)
        holds.hold("transfer:a", now = 900, forMs = 1_000)
        assertTrue(holds.holds("transfer:a", now = 1_500))
        assertTrue(holds.prune(1_500))
        assertFalse(holds.prune(1_900))
    }

    @Test
    fun `one holder running out leaves the others`() {
        val holds = AwakeHolds()
        holds.hold("transfer:a", now = 0, forMs = 1_000)
        holds.hold("stream", now = 0, forMs = 5_000)
        assertEquals(1_000L, holds.nextExpiry())
        assertEquals(5_000L, holds.lastExpiry())
        assertTrue(holds.prune(1_000))
        assertFalse(holds.holds("transfer:a", now = 1_000))
        assertEquals(5_000L, holds.nextExpiry())
    }

    @Test
    fun `a hold whose time ran out no longer holds before it's pruned`() {
        val holds = AwakeHolds()
        holds.hold("transfer:a", now = 0, forMs = 1_000)
        assertTrue(holds.holds("transfer:a", now = 999))
        assertFalse(holds.holds("transfer:a", now = 1_000))
        assertFalse(holds.holds("transfer:b", now = 0))
    }

    @Test
    fun `releasing a group leaves the rest`() {
        val holds = AwakeHolds()
        holds.hold("transfer:a", now = 0, forMs = 1_000)
        holds.hold("transfer:b", now = 0, forMs = 1_000)
        holds.hold("stream", now = 0, forMs = 1_000)
        holds.releaseAll { it.startsWith("transfer:") }
        assertEquals(1, holds.size)
        assertTrue(holds.holds("stream", now = 0))
    }

    @Test
    fun `a negative time holds no longer than now`() {
        val holds = AwakeHolds()
        holds.hold("transfer:a", now = 100, forMs = -5)
        assertFalse(holds.prune(100))
    }

    @Test
    fun `a stream in use is renewed now and then, not for every packet`() {
        val renewal = AwakeRenewal(everyMs = 1_000)
        assertTrue("never taken yet", renewal.due(5))
        assertFalse(renewal.due(6))
        assertFalse(renewal.due(1_004))
        assertTrue(renewal.due(1_005))
        assertFalse(renewal.due(1_006))
        renewal.taken(1_900)
        assertFalse(renewal.due(2_100))
        assertTrue(renewal.due(2_900))
    }
}
