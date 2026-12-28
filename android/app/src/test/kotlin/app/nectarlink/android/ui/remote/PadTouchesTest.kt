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
}
