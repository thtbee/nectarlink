// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.pm.ActivityInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.hypot
import kotlin.math.max

/** The pad on small, usual and large screens: nothing overlaps, hides or leaves the screen. */
class PadLayoutTest {
    private sealed interface Shape {
        data class Disc(val center: Offset, val radius: Float) : Shape
        data class Box(val rect: Rect) : Shape
    }

    /** Free pixels between two shapes, below 0 when they overlap. */
    private fun gap(a: Shape, b: Shape): Float = when (a) {
        is Shape.Disc -> when (b) {
            is Shape.Disc -> (a.center - b.center).getDistance() - a.radius - b.radius
            is Shape.Box -> hypot(
                max(max(b.rect.left - a.center.x, a.center.x - b.rect.right), 0f),
                max(max(b.rect.top - a.center.y, a.center.y - b.rect.bottom), 0f),
            ) - a.radius
        }
        is Shape.Box -> when (b) {
            is Shape.Disc -> gap(b, a)
            is Shape.Box -> max(
                max(b.rect.left - a.rect.right, a.rect.left - b.rect.right),
                max(b.rect.top - a.rect.bottom, a.rect.top - b.rect.bottom),
            )
        }
    }

    private fun bounds(s: Shape) = when (s) {
        is Shape.Disc -> Rect(s.center, s.radius)
        is Shape.Box -> s.rect
    }

    private fun drawn(l: PadLayout) = mapOf(
        "LT" to Shape.Box(l.lt),
        "LB" to Shape.Box(l.lb),
        "RB" to Shape.Box(l.rb),
        "RT" to Shape.Box(l.rt),
        "left stick" to Shape.Disc(l.leftStick, l.stickRadius),
        "right stick" to Shape.Disc(l.rightStick, l.stickRadius),
        "d-pad" to Shape.Disc(l.dpad, l.dpadRadius),
        "back" to Shape.Disc(l.back, l.smallRadius),
        "home" to Shape.Disc(l.guide, l.smallRadius * 1.15f),
        "start" to Shape.Disc(l.start, l.smallRadius),
        "faces" to Shape.Disc(l.face, l.faceSpread + l.faceRadius),
    )

    private fun touched(l: PadLayout) = mapOf(
        "LT" to Shape.Box(l.ltTouch),
        "LB" to Shape.Box(l.lbTouch),
        "RB" to Shape.Box(l.rbTouch),
        "RT" to Shape.Box(l.rtTouch),
        "left stick" to Shape.Disc(l.leftStick, l.stickRadius),
        "right stick" to Shape.Disc(l.rightStick, l.stickRadius),
        "d-pad" to Shape.Disc(l.dpad, l.dpadReach),
        "back" to Shape.Disc(l.back, l.smallReach),
        "home" to Shape.Disc(l.guide, l.smallReach),
        "start" to Shape.Disc(l.start, l.smallReach),
        "faces" to Shape.Disc(l.face, l.faceReach),
    )

    /** Width and height in dp: phones, tablets, a tablet that doesn't turn, half a large screen. */
    private val screens = listOf(640 to 360, 780 to 360, 873 to 393, 1280 to 800, 800 to 1280, 640 to 800, 400 to 700)
    private val cutouts = listOf(
        PadInsets(),
        PadInsets(left = 40f),
        PadInsets(right = 40f),
        PadInsets(left = 40f, right = 40f),
        PadInsets(top = 40f),
    )

    private fun everywhere(check: (where: String, layout: PadLayout, size: IntSize, insets: PadInsets, density: Float) -> Unit) {
        for ((w, h) in screens) for (dp in cutouts) for (scale in listOf(0.8f, 1f, 1.1f)) for (density in listOf(1f, 2.75f)) {
            val size = IntSize((w * density).toInt(), (h * density).toInt())
            val insets = PadInsets(dp.left * density, dp.top * density, dp.right * density, dp.bottom * density)
            check("${w}x$h, $dp, scale $scale, density $density", PadLayout(size, density, insets, scale), size, insets, density)
        }
    }

    @Test
    fun `nothing overlaps, and no control takes another one's touches`() = everywhere { where, layout, _, _, density ->
        for ((kind, shapes) in listOf("drawn" to drawn(layout), "touch" to touched(layout))) {
            val all = shapes.entries.toList()
            for (i in all.indices) for (j in i + 1 until all.size) {
                val free = gap(all[i].value, all[j].value) / density
                assertTrue("$where: ${all[i].key} and ${all[j].key} ($kind) are $free dp apart", free >= -0.01f)
            }
        }
    }

    @Test
    fun `everything is on the screen, beside the camera`() = everywhere { where, layout, size, insets, _ ->
        for ((name, shape) in drawn(layout)) {
            val b = bounds(shape)
            assertTrue(
                "$where: $name at $b",
                b.left >= insets.left && b.top >= insets.top &&
                    b.right <= size.width - insets.right && b.bottom <= size.height - insets.bottom,
            )
        }
    }

    @Test
    fun `a control takes every touch on its drawing`() = everywhere { where, layout, _, _, _ ->
        val drawn = drawn(layout)
        for ((name, touch) in touched(layout)) {
            val inner = bounds(drawn.getValue(name))
            val outer = bounds(touch)
            assertTrue(
                "$where: $name",
                outer.left <= inner.left && outer.top <= inner.top && outer.right >= inner.right && outer.bottom >= inner.bottom,
            )
        }
    }

    @Test
    fun `Close and Hide at the top stay clear of the shoulder buttons`() = everywhere { where, layout, _, insets, density ->
        val buttons = Shape.Box(
            Rect(layout.middle - 44f * density, insets.top + 12f * density, layout.middle + 44f * density, insets.top + 52f * density),
        )
        for ((name, shape) in touched(layout)) {
            assertTrue("$where: $name", gap(shape, buttons) >= 0f)
        }
    }

    @Test
    fun `a usual phone keeps the places it had`() {
        val l = PadLayout(IntSize(873, 393), 1f)
        assertNear(Offset(130.95f, 216.15f), l.leftStick)
        assertNear(Offset(576.18f, 306.54f), l.rightStick)
        assertNear(Offset(296.82f, 306.54f), l.dpad)
        assertNear(Offset(742.05f, 216.15f), l.face)
        assertNear(Offset(349.2f, 141.48f), l.back)
        assertNear(Offset(16f, 16f), l.lt.topLeft)
        assertEquals(58.95f, l.stickRadius, 0.01f)
    }

    @Test
    fun `a tablet's controls stop growing and stay where thumbs reach`() {
        for ((w, h) in listOf(1280 to 800, 800 to 1280)) {
            val l = PadLayout(IntSize(w, h), 1f)
            assertTrue("stick radius ${l.stickRadius}", l.stickRadius <= 64f)
            // From the edges the hands hold: at most 300 dp in, and 200 up for the thumbs.
            assertTrue("d-pad ${l.dpad}", l.dpad.x <= 300f && h - l.dpad.y <= 200f)
            assertTrue("right stick ${l.rightStick}", w - l.rightStick.x <= 300f && h - l.rightStick.y <= 200f)
            assertTrue("left stick ${l.leftStick}", l.leftStick.x <= 140f && h - l.leftStick.y <= 200f)
            assertTrue("faces ${l.face}", w - l.face.x <= 140f && h - l.face.y <= 200f)
            assertTrue("LT ${l.lt}", h - l.lt.top <= 410f)
        }
    }

    @Test
    fun `the rotation lock counts, but not against a clip-on controller`() {
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE, gamepadOrientation(hasController = false))
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, gamepadOrientation(hasController = true))
    }

    private fun assertNear(expected: Offset, actual: Offset) =
        assertTrue("$actual isn't $expected", (expected - actual).getDistance() < 0.05f)
}
