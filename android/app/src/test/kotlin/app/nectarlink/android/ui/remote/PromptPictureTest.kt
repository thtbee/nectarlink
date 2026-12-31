// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** What's under the fingers stays there, however the picture is zoomed and moved. */
class PromptPictureTest {
    private val tall = Size(400f, 800f)
    private val wide = Size(900f, 300f)
    private val pc = 16f / 9f

    /** The spot of the picture under [touch], each from 0 to 1, or null beside it. */
    private fun spot(at: PromptZoom, box: Size, aspect: Float, touch: Offset): Offset? {
        val place = PromptPicture.place(at, box, aspect)
        if (!place.contains(touch)) return null
        return Offset((touch.x - place.left) / place.width, (touch.y - place.top) / place.height)
    }

    private fun assertSpot(x: Float, y: Float, spot: Offset?) {
        assertNotNull(spot)
        assertEquals(x, spot!!.x, 0.001f)
        assertEquals(y, spot.y, 0.001f)
    }

    @Test
    fun theWholePictureFitsAndItsCornersAreItsCorners() {
        // 400 wide is 225 high, in the middle of 800.
        val whole = PromptZoom()
        assertSpot(0.5f, 0.5f, spot(whole, tall, pc, Offset(200f, 400f)))
        assertSpot(0f, 0f, spot(whole, tall, pc, Offset(0f, 287.5f)))
        assertNull(spot(whole, tall, pc, Offset(200f, 200f)))
        // 300 high is 533 wide, in the middle of 900.
        assertSpot(0f, 0.5f, spot(whole, wide, pc, Offset(450f - 300f * pc / 2, 150f)))
        assertNull(spot(whole, wide, pc, Offset(20f, 150f)))
    }

    @Test
    fun aTallPhoneStartsOnTheMiddleWhereWindowsAsks() {
        val start = PromptPicture.start(tall, pc)
        assertEquals(3f, start.zoom, 0.001f)
        assertSpot(0.5f, 0.5f, spot(start, tall, pc, Offset(200f, 400f)))
        // Three times as close: the box shows the middle third across.
        assertSpot(1f / 3, 0.5f, spot(start, tall, pc, Offset(0f, 400f)))
        assertEquals(1f, PromptPicture.start(wide, pc).zoom, 0.001f)
        assertEquals(PromptZoom(), PromptPicture.start(Size.Zero, pc))
    }

    @Test
    fun whatsUnderTheFingersStaysUnderThemWhileZooming() {
        val from = PromptPicture.start(tall, pc)
        val fingers = Offset(120f, 380f)
        val before = spot(from, tall, pc, fingers)!!
        val after = spot(PromptPicture.moved(from, tall, pc, fingers, Offset.Zero, 1.5f), tall, pc, fingers)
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
