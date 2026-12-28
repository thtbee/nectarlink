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
    private val onLeft = Offset(200f, 200f)
    private val onRight = Offset(650f, 230f)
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
        touches.down(2, onLeft + Offset(-60f, 60f), 10)
        touches.move(2, onLeft + Offset(-90f, 60f))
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
        touches.move(1, onLeft + Offset(11f, 6f))
        touches.up(1, onLeft + Offset(11f, 6f), 90)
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
    fun `the second of two taps starts no new pair`() {
        for (i in 0L until 3L) {
            touches.down(i, onLeft, i * 200)
            assertEquals("touch $i", if (i == 1L) PadSnapshot.LTHUMB else 0, touches.snapshot().buttons)
            touches.up(i, onLeft, i * 200 + 80)
        }
    }

    @Test
    fun `sliding from X to A holds both on the way, and a lift lets go of all`() {
        val x = layout.faces.first { it.first == PadSnapshot.X }.second
        val a = layout.faces.first { it.first == PadSnapshot.A }.second
        touches.down(1, x, 0)
        assertEquals(PadSnapshot.X, touches.snapshot().buttons)
        touches.move(1, x + (a - x) * 0.5f)
        assertEquals(PadSnapshot.X or PadSnapshot.A, touches.snapshot().buttons)
        touches.move(1, a)
        assertEquals(PadSnapshot.A, touches.snapshot().buttons)
        touches.move(1, x + (a - x) * 0.5f)
        touches.up(1, x + (a - x) * 0.5f, 300)
        assertEquals(0, touches.snapshot().buttons)
        // Landing between them is one key, and a thumb that only trembles stays with it.
        touches.down(2, x + (a - x) * 0.45f, 400)
        touches.move(2, x + (a - x) * 0.48f)
        assertEquals(PadSnapshot.X, touches.snapshot().buttons)
    }

    @Test
    fun `the d-pad keeps the thumb that slid off it`() {
        touches.down(1, layout.dpad + Offset(40f, 0f), 0)
        touches.move(1, layout.dpad + Offset(0f, -200f))
        assertEquals(PadSnapshot.UP, touches.snapshot().buttons)
    }

    @Test
    fun `a trigger is pressed fully at once, or as far as the finger slides`() {
        touches.down(1, layout.lt.center, 0)
        assertEquals(255, touches.snapshot().lt)
        val partway = PadTouches(layout, partway = true)
        partway.down(1, layout.rt.center, 0)
        assertEquals(64, partway.snapshot().rt)
        partway.move(1, layout.rt.center + Offset(0f, 24f))
        assertEquals(160, partway.snapshot().rt)
        partway.move(1, layout.rt.center + Offset(0f, 48f))
        assertEquals(255, partway.snapshot().rt)
        partway.move(1, layout.rt.center - Offset(0f, 48f))
        assertEquals("held is never let go", 40, partway.snapshot().rt)
        partway.up(1, layout.rt.center, 100)
        assertEquals(0, partway.snapshot().rt)
    }
}
