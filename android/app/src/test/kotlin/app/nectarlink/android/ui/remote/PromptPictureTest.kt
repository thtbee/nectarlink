// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** A tap has to land on what's under the finger, however the picture is zoomed and moved. */
class PromptPictureTest {
    private val tall = Size(400f, 800f)
    private val wide = Size(900f, 300f)
    private val pc = 16f / 9f

    private fun assertSpot(x: Float, y: Float, spot: Offset?) {
        assertNotNull(spot)
        assertEquals(x, spot!!.x, 0.001f)
        assertEquals(y, spot.y, 0.001f)
    }

    @Test
    fun theWholePictureFitsAndItsCornersAreItsCorners() {
        // 400 wide is 225 high, in the middle of 800.
        val whole = PromptZoom()
        assertSpot(0.5f, 0.5f, PromptPicture.spot(whole, tall, pc, Offset(200f, 400f)))
        assertSpot(0f, 0f, PromptPicture.spot(whole, tall, pc, Offset(0f, 287.5f)))
        assertNull(PromptPicture.spot(whole, tall, pc, Offset(200f, 200f)))
        // 300 high is 533 wide, in the middle of 900.
        assertSpot(0f, 0.5f, PromptPicture.spot(whole, wide, pc, Offset(450f - 300f * pc / 2, 150f)))
        assertNull(PromptPicture.spot(whole, wide, pc, Offset(20f, 150f)))
    }

    @Test
    fun aTallPhoneStartsOnTheMiddleWhereWindowsAsks() {
        val start = PromptPicture.start(tall, pc)
        assertEquals(3f, start.zoom, 0.001f)
        assertSpot(0.5f, 0.5f, PromptPicture.spot(start, tall, pc, Offset(200f, 400f)))
        // Three times as close: the box shows the middle third across.
        assertSpot(1f / 3, 0.5f, PromptPicture.spot(start, tall, pc, Offset(0f, 400f)))
        assertEquals(1f, PromptPicture.start(wide, pc).zoom, 0.001f)
        assertEquals(PromptZoom(), PromptPicture.start(Size.Zero, pc))
    }

    @Test
    fun whatsUnderTheFingersStaysUnderThemWhileZooming() {
        val from = PromptPicture.start(tall, pc)
        val fingers = Offset(120f, 380f)
        val before = PromptPicture.spot(from, tall, pc, fingers)!!
        val after = PromptPicture.spot(PromptPicture.moved(from, tall, pc, fingers, Offset.Zero, 1.5f), tall, pc, fingers)
        assertSpot(before.x, before.y, after)
    }

    @Test
    fun itCantBeMovedOutOfItsBox() {
        val far = PromptPicture.moved(PromptPicture.start(tall, pc), tall, pc, Offset(200f, 400f), Offset(9_999f, 9_999f), 1f)
        // Its left edge is at the box's left edge, no further.
        assertEquals(0f, PromptPicture.place(far, tall, pc).left, 0.01f)
        val back = PromptPicture.moved(far, tall, pc, Offset(200f, 400f), Offset.Zero, 0.01f)
        assertEquals(PromptZoom(), back)
    }
}
