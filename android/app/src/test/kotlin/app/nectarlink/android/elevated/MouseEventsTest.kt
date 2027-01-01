// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The PC's mouse as the events a mouse plugged into the phone makes (#1856). */
class MouseEventsTest {
    private val mouse = MouseEvents()
    private var now = 1_000L

    private fun at(
        x: Float,
        buttons: Int = 0,
        dy: Float = 0f,
        away: Boolean = false,
        display: Int = -1,
    ): List<MouseEvents.Step> {
        now += 10
        return mouse.handle(display, MouseEvents.Line(x, 5f, buttons, 0f, dy, away), now)
    }

    private fun List<MouseEvents.Step>.actions(): List<Int> = map { it.action }

    @Test
    fun itHoversAndLeaves() {
        assertEquals(listOf(MotionEvent.ACTION_HOVER_MOVE), at(1f).actions())
        assertEquals(listOf(MotionEvent.ACTION_HOVER_MOVE), at(2f).actions())
        assertEquals("it stands still", emptyList<Int>(), at(2f).actions())
        assertEquals(listOf(MotionEvent.ACTION_HOVER_EXIT), at(2f, away = true).actions())
        assertEquals("it's gone already", emptyList<Int>(), at(2f, away = true).actions())
    }

    @Test
    fun aRightClickIsAPressWithItsOwnButton() {
        at(1f)
        val down = at(1f, buttons = 2)
        assertEquals(listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_BUTTON_PRESS), down.actions())
        assertEquals(listOf(MotionEvent.BUTTON_SECONDARY, MotionEvent.BUTTON_SECONDARY), down.map { it.buttonState })
        assertEquals(MotionEvent.BUTTON_SECONDARY, down.last().actionButton)
        assertTrue(mouse.anyDown(-1))
        val pressedAt = now

        val up = at(1f)
        assertEquals(
            listOf(MotionEvent.ACTION_BUTTON_RELEASE, MotionEvent.ACTION_UP, MotionEvent.ACTION_HOVER_MOVE),
            up.actions(),
        )
        assertEquals(MotionEvent.BUTTON_SECONDARY, up.first().actionButton)
        assertEquals(listOf(0, 0, 0), up.map { it.buttonState })
        assertEquals("one press from down to up", pressedAt, up[1].downTime)
        assertFalse(mouse.anyDown(-1))
    }

    @Test
    fun aDragKeepsItsPressAndASecondButtonJoinsIt() {
        val pressedAt = at(1f, buttons = 1).first().downTime
        val drag = at(9f, buttons = 1)
        assertEquals(listOf(MotionEvent.ACTION_MOVE), drag.actions())
        assertEquals(pressedAt, drag.single().downTime)
        assertEquals(listOf(MotionEvent.ACTION_BUTTON_PRESS), at(9f, buttons = 5).actions())
        assertEquals("the first press goes on", listOf(MotionEvent.ACTION_BUTTON_RELEASE), at(9f, buttons = 4).actions())
        assertTrue(mouse.anyDown(-1))
    }

    @Test
    fun theWheelTurnsWhereTheMouseIs() {
        val turned = at(3f, dy = 2f)
        assertEquals(listOf(MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_SCROLL), turned.actions())
        assertEquals(2f, turned.last().dy)
    }

    @Test
    fun aMouseThatGoesAwayLetsItsButtonsGo() {
        at(1f, buttons = 1)
        at(4f, buttons = 2, display = 3)
        val left = mouse.leave(-1, now)
        assertEquals(listOf(-1, -1), left.map { it.first })
        assertEquals(listOf(MotionEvent.ACTION_BUTTON_RELEASE, MotionEvent.ACTION_UP), left.map { it.second.action })
        assertTrue("the window's mouse is another", mouse.anyDown(3))
        assertEquals(listOf(3, 3), mouse.leave(null, now).map { it.first })
        assertEquals(emptyList<Any>(), mouse.leave(null, now))
    }

    @Test
    fun itsLineComesBackAsItWas() {
        val line = MouseEvents.Line(1.5f, 2f, 6, -1f, 0.5f, away = false)
        assertEquals("MB 1.5 2.0 6 -1.0 0.5 0", MouseEvents.line(line))
        assertEquals(line, MouseEvents.parse("1.5 2.0 6 -1.0 0.5 0"))
        for (bad in listOf("", "1 2 3", "1 2 8 0 0 0", "NaN 2 0 0 0 0", "1 2 x 0 0 0")) assertNull(bad, MouseEvents.parse(bad))
    }
}
