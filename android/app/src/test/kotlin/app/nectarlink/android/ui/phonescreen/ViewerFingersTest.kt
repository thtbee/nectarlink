// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import app.nectarlink.core.TouchPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The fingers on the picture as the shown phone gets them. */
class ViewerFingersTest {
    private val sent = mutableListOf<String>()

    private fun fingers(several: Boolean = true) = ViewerFingers(several) { phase, finger, x, y ->
        sent += "${phase.name.lowercase()} $finger $x $y"
    }

    private fun took(): List<String> = sent.toList().also { sent.clear() }

    @Test
    fun movesAreMergedAndTheLastPlaceIsntLost() {
        val fingers = fingers()
        fingers.down(1, 0.1f, 0.1f)
        fingers.move(1, 0.2f, 0.1f)
        fingers.tick(100)
        assertEquals(listOf("down 0 0.1 0.1", "move 0 0.2 0.1"), took())
        fingers.move(1, 0.3f, 0.1f)
        fingers.tick(104)
        fingers.move(1, 0.4f, 0.1f)
        fingers.tick(108)
        assertTrue("too soon", took().isEmpty())
        assertTrue(fingers.waiting)
        fingers.tick(116)
        assertEquals(listOf("move 0 0.4 0.1"), took())
        assertFalse(fingers.waiting)
        fingers.move(1, 0.5f, 0.1f)
        fingers.up(1, 0.6f, 0.1f)
        assertEquals("where it lifted comes first", listOf("move 0 0.6 0.1", "up 0 0.6 0.1"), took())
    }

    @Test
    fun tenFingersMovingStayUnderWhatThePhoneTakes() {
        val fingers = fingers()
        repeat(10) { fingers.down(it.toLong(), 0f, 0f) }
        sent.clear()
        // A 240 Hz touchscreen for a second.
        for (ms in 1..1000 step 4) {
            repeat(10) { fingers.move(it.toLong(), ms / 1000f, 0f) }
            fingers.tick(ms.toLong())
        }
        assertTrue("${sent.size} messages in a second", sent.size in 500..640)
    }

    @Test
    fun aFingerKeepsItsNumberAndAFreeOneIsUsedAgain() {
        val fingers = fingers()
        fingers.down(7, 0.1f, 0f)
        fingers.down(9, 0.2f, 0f)
        fingers.up(7, 0.1f, 0f)
        fingers.down(11, 0.3f, 0f)
        assertEquals(listOf("down 0 0.1 0.0", "down 1 0.2 0.0", "up 0 0.1 0.0", "down 0 0.3 0.0"), took())
        for (id in 20L..40L) fingers.down(id, 0f, 0f)
        assertEquals("ten at most", 8, took().size)
        fingers.liftAll()
        assertEquals(10, took().count { it.startsWith("up") })
    }

    @Test
    fun aPhoneThatHoldsOneFingerGetsOne() {
        val fingers = fingers(several = false)
        fingers.down(1, 0.1f, 0f)
        fingers.down(2, 0.5f, 0f)
        fingers.move(2, 0.6f, 0f)
        fingers.tick(100)
        fingers.up(2, 0.6f, 0f)
        assertEquals(listOf("down 0 0.1 0.0"), took())
        fingers.up(1, 0.1f, 0f)
        assertEquals(listOf("up 0 0.1 0.0"), took())
    }
}
