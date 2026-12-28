// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** What fingers on the on-screen pad hold, on a phone of 873x393 dp at 1 px a dp. */
class PadTouchesTest {
    private val layout = PadLayout(IntSize(873, 393), 1f)
    private val touches = PadTouches(layout)

    /** Free screen on each stick's side, away from every button. */
    private val onLeft = Offset(200f, 180f)
    private val onRight = Offset(600f, 180f)
    private val push = Offset(0f, -layout.stickRadius)

    @Test
    fun `a stick and a button work at once and let go on their own`() {
        touches.down(1, onLeft, 0)
        touches.move(1, onLeft + push)
        touches.down(2, layout.faces.first { it.first == PadSnapshot.A }.second, 10)
        assertEquals(PadSnapshot(buttons = PadSnapshot.A, ly = 32767), touches.snapshot())
        touches.up(1, onLeft + push, 20)
        assertEquals(PadSnapshot(buttons = PadSnapshot.A), touches.snapshot())
        touches.up(2, onLeft, 30)
        assertEquals(PadSnapshot(), touches.snapshot())
    }

    @Test
    fun `a second finger on a stick's side doesn't take the stick from the thumb`() {
        touches.down(1, onLeft, 0)
        touches.move(1, onLeft + push)
        touches.down(2, onLeft + Offset(60f, -60f), 10)
        touches.move(2, onLeft + Offset(90f, -60f))
        assertEquals(PadSnapshot(ly = 32767), touches.snapshot())
        assertEquals(onLeft, touches.stickOrigin(left = true))
        touches.up(2, onLeft, 20)
        assertEquals(PadSnapshot(ly = 32767), touches.snapshot())
        // The other side has a stick of its own.
        touches.down(3, onRight, 30)
        touches.move(3, onRight + push)
        assertEquals(PadSnapshot(ly = 32767, ry = 32767), touches.snapshot())
        touches.up(1, onLeft, 40)
        assertNull(touches.stickOrigin(left = true))
    }

    @Test
    fun `two quick taps click a stick for as long as the second one stays`() {
        touches.down(1, onLeft, 0)
        touches.move(1, onLeft + Offset(5f, 3f))
        touches.up(1, onLeft + Offset(5f, 3f), 90)
        touches.down(2, onLeft + Offset(10f, 0f), 250)
        assertEquals(PadSnapshot.LTHUMB, touches.snapshot().buttons)
        // Pushing it keeps it clicked, as when running.
        touches.move(2, onLeft + Offset(10f, 0f) + push)
        assertEquals(PadSnapshot(buttons = PadSnapshot.LTHUMB, ly = 32767), touches.snapshot())
        touches.up(2, onLeft, 900)
        assertEquals(PadSnapshot(), touches.snapshot())
    }

    @Test
    fun `quick swipes one after the other don't click the stick`() {
        touches.down(1, onRight, 0)
        touches.move(1, onRight + Offset(50f, 0f))
        // Back where it started, or lifted without a move of its own: still a swipe.
        touches.up(1, onRight, 120)
        touches.down(2, onRight, 200)
        assertEquals(0, touches.snapshot().buttons)
        touches.up(2, onRight + Offset(50f, 0f), 300)
        touches.down(3, onRight, 380)
        assertEquals(0, touches.snapshot().buttons)
    }

    @Test
    fun `a thumb that rested on the stick or came late doesn't click it`() {
        touches.down(1, onRight, 0)
        touches.up(1, onRight, 200)
        touches.down(2, onRight, 250)
        assertEquals(0, touches.snapshot().buttons)
        touches.up(2, onRight, 300)
        touches.down(3, onRight, 601)
        assertEquals(0, touches.snapshot().buttons)
    }

    @Test
    fun `a near miss on a shoulder button presses it and moves no stick`() {
        for ((at, pressed) in listOf(
            // In the corner, above it, just under it, and between the two.
            Offset(1f, 1f) to PadSnapshot(lt = 255),
            Offset(layout.lt.center.x, 2f) to PadSnapshot(lt = 255),
            Offset(layout.lt.center.x, layout.lt.bottom + 10f) to PadSnapshot(lt = 255),
            Offset(layout.lb.left - 3f, layout.lb.center.y) to PadSnapshot(buttons = PadSnapshot.LB),
            Offset(layout.lb.center.x, layout.lb.bottom + 10f) to PadSnapshot(buttons = PadSnapshot.LB),
            Offset(872f, 1f) to PadSnapshot(rt = 255),
            Offset(layout.rb.right + 3f, layout.rb.center.y) to PadSnapshot(buttons = PadSnapshot.RB),
        )) {
            touches.down(1, at, 0)
            assertEquals("at $at", pressed, touches.snapshot())
            assertNull("at $at", touches.stickOrigin(left = true))
            assertNull("at $at", touches.stickOrigin(left = false))
            touches.up(1, at, 100)
        }
    }
}
