// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The PC's fingers as the helper injects them (#739). */
class MultiTouchTest {
    private val screen = -1

    private fun line(id: Int, action: Char, x: Float = 10f, y: Float = 20f) = MultiTouch.Line(id, action, x, y)

    private fun ids(step: MultiTouch.Step) = step.fingers.map { it.id }

    @Test
    fun theHelperReadsItsFingerLines() {
        assertEquals(MultiTouch.Line(3, 'D', 540.5f, 1200f), MultiTouch.parse("3 D 540.5 1200.0"))
        assertEquals(MultiTouch.Line(9, 'U', 1f, 2f), MultiTouch.parse("9 U 1 2"))
        assertEquals(MultiTouch.Line(0, 'M', 0f, 1.0E-4f), MultiTouch.parseFirst("M", "0.0 1.0E-4"))

        // Ten fingers, three actions, two finite numbers: anything else is dropped.
        assertNull(MultiTouch.parse("10 D 1 2"))
        assertNull(MultiTouch.parse("-1 D 1 2"))
        assertNull(MultiTouch.parse("1 X 1 2"))
        assertNull(MultiTouch.parse("1 DD 1 2"))
        assertNull(MultiTouch.parse("1 D 1"))
        assertNull(MultiTouch.parse("1 D 1 2 3"))
        assertNull(MultiTouch.parse("1 D NaN 2"))
        assertNull(MultiTouch.parse("1 D 1 Infinity"))
        assertNull(MultiTouch.parse("one D 1 2"))
        assertNull(MultiTouch.parse(""))
        assertNull(MultiTouch.parseFirst("D", "1"))
        assertNull(MultiTouch.parseFirst("P", "1 2"))
    }

    @Test
    fun oneFingerIsTheTouchItAlwaysWas() {
        val touch = MultiTouch()
        val down = touch.handle(screen, line(0, 'D'), now = 100).single()
        assertEquals(MotionEvent.ACTION_DOWN, down.action)
        assertEquals(100L, down.downTime)
        assertEquals(listOf(MultiTouch.Finger(0, 10f, 20f)), down.fingers)

        val move = touch.handle(screen, line(0, 'M', 30f, 40f), now = 116).single()
        assertEquals(MotionEvent.ACTION_MOVE, move.action)
        assertEquals(100L, move.downTime)
        assertEquals(listOf(MultiTouch.Finger(0, 30f, 40f)), move.fingers)

        val up = touch.handle(screen, line(0, 'U', 31f, 41f), now = 140).single()
        assertEquals(MotionEvent.ACTION_UP, up.action)
        assertEquals(listOf(MultiTouch.Finger(0, 31f, 41f)), up.fingers)

        // A new tap is a new gesture.
        assertEquals(200L, touch.handle(screen, line(0, 'D'), now = 200).single().downTime)
    }

    @Test
    fun moreFingersJoinAndLeaveTheSameGesture() {
        val touch = MultiTouch()
        touch.handle(screen, line(2, 'D'), now = 10)

        // A finger with a lower id goes first in the event: index 0.
        val second = touch.handle(screen, line(1, 'D', 50f, 60f), now = 20).single()
        assertEquals(MotionEvent.ACTION_POINTER_DOWN, second.actionMasked)
        assertEquals(0, second.actionIndex)
        assertEquals(listOf(1, 2), ids(second))
        assertEquals(10L, second.downTime)

        val third = touch.handle(screen, line(5, 'D'), now = 30).single()
        assertEquals(MotionEvent.ACTION_POINTER_DOWN, third.actionMasked)
        assertEquals(2, third.actionIndex)
        assertEquals(
            MotionEvent.ACTION_POINTER_DOWN or (2 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),
            third.action,
        )

        // A move carries every finger, where each one is now.
        val move = touch.handle(screen, line(2, 'M', 70f, 80f), now = 40).single()
        assertEquals(MotionEvent.ACTION_MOVE, move.action)
        assertEquals(
            listOf(MultiTouch.Finger(1, 50f, 60f), MultiTouch.Finger(2, 70f, 80f), MultiTouch.Finger(5, 10f, 20f)),
            move.fingers,
        )

        // The middle finger lifts: pointer up at its index, still in the event.
        val middle = touch.handle(screen, line(2, 'U', 71f, 81f), now = 50).single()
        assertEquals(MotionEvent.ACTION_POINTER_UP, middle.actionMasked)
        assertEquals(1, middle.actionIndex)
        assertEquals(listOf(1, 2, 5), ids(middle))
        assertEquals(MultiTouch.Finger(2, 71f, 81f), middle.fingers[1])

        assertEquals(MotionEvent.ACTION_POINTER_UP, touch.handle(screen, line(1, 'U'), now = 60).single().actionMasked)
        val last = touch.handle(screen, line(5, 'U'), now = 70).single()
        assertEquals(MotionEvent.ACTION_UP, last.action)
        assertEquals(listOf(5), ids(last))
        assertEquals(10L, last.downTime)
    }

    @Test
    fun linesForFingersThatArentDownChangeNothing() {
        val touch = MultiTouch()
        assertTrue(touch.handle(screen, line(3, 'M'), now = 1).isEmpty())
        assertTrue(touch.handle(screen, line(3, 'U'), now = 2).isEmpty())
        touch.handle(screen, line(0, 'D'), now = 3)
        assertTrue(touch.handle(screen, line(4, 'U'), now = 4).isEmpty())
        assertEquals(listOf(0), ids(touch.handle(screen, line(0, 'M'), now = 5).single()))
    }

    @Test
    fun aFingerPressedAgainIsLiftedFirst() {
        val touch = MultiTouch()
        touch.handle(screen, line(0, 'D'), now = 1)
        touch.handle(screen, line(4, 'D'), now = 2)
        val steps = touch.handle(screen, line(4, 'D', 99f, 98f), now = 3)
        assertEquals(2, steps.size)
        assertEquals(MotionEvent.ACTION_POINTER_UP, steps[0].actionMasked)
        assertEquals(MotionEvent.ACTION_POINTER_DOWN, steps[1].actionMasked)
        assertEquals(listOf(0, 4), ids(steps[1]))
        assertEquals(1L, steps[1].downTime)
    }

    @Test
    fun eachDisplayHasItsOwnGesture() {
        val touch = MultiTouch()
        touch.handle(screen, line(0, 'D'), now = 1)
        // An app window's first finger is its own ACTION_DOWN.
        val window = touch.handle(12, line(3, 'D'), now = 2).single()
        assertEquals(MotionEvent.ACTION_DOWN, window.action)
        assertEquals(2L, window.downTime)
        assertEquals(listOf(0), ids(touch.handle(screen, line(0, 'M'), now = 3).single()))
    }

    @Test
    fun heldFingersLiftWhenTheMirroringEnds() {
        // No timer: a key held for a minute keeps its finger down (#739's review).
        val touch = MultiTouch()
        touch.handle(screen, line(0, 'D'), now = 0)
        touch.handle(screen, line(1, 'D'), now = 0)
        touch.handle(screen, line(7, 'D'), now = 0)
        touch.handle(12, line(2, 'D'), now = 0)
        assertEquals(listOf(0, 1, 7), ids(touch.handle(screen, line(1, 'M'), now = 60_000).single()))

        // Only that display's fingers, last first, ending in ACTION_UP.
        val lifted = touch.liftAll(screen)
        assertEquals(listOf(screen, screen, screen), lifted.map { it.first })
        assertEquals(
            listOf(MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP),
            lifted.map { it.second.actionMasked },
        )
        assertEquals(listOf(listOf(0, 1, 7), listOf(0, 1), listOf(0)), lifted.map { ids(it.second) })
        assertTrue(touch.liftAll(screen).isEmpty())

        // The app's connection closing lifts them everywhere.
        val rest = touch.liftAll(null)
        assertEquals(listOf(12), rest.map { it.first })
        assertEquals(MotionEvent.ACTION_UP, rest.single().second.action)
        assertTrue(touch.liftAll(null).isEmpty())
    }
}
