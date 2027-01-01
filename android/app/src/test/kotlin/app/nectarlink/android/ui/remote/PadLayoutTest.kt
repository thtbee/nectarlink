// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.pm.ActivityInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.sin

/** The pad on small, usual and large screens: nothing overlaps or leaves the screen, and each control takes its own touches. */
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

    private fun drawn(l: PadLayout): Map<String, Shape> = mapOf(
        "left tray" to Shape.Box(l.leftTray),
        "right tray" to Shape.Box(l.rightTray),
        "left stick" to Shape.Disc(l.leftStick, l.stickRadius),
        "right stick" to Shape.Disc(l.rightStick, l.stickRadius),
        "d-pad" to Shape.Disc(l.dpad, l.dpadWell),
        "back" to Shape.Disc(l.back, l.smallRadius),
        "home" to Shape.Disc(l.guide, l.smallRadius),
        "start" to Shape.Disc(l.start, l.smallRadius),
    ) + l.faces.associate { (bit, center) -> "key $bit" to Shape.Disc(center, l.faceWell) }

    /** Width and height in dp: phones, tablets, ones that don't turn, and parts of a split screen. */
    private val screens =
        listOf(640 to 360, 780 to 360, 873 to 393, 915 to 412, 1280 to 800, 800 to 1280, 600 to 960, 640 to 800, 400 to 700, 873 to 300)

    /** Cut-outs in dp for a screen this wide and high: none, on either side in the middle or the corner, at the top. */
    private fun cutouts(w: Float, h: Float) = listOf(
        emptyList(),
        listOf(Rect(0f, h / 2 - 20f, 38f, h / 2 + 20f)),
        listOf(Rect(w - 60f, h / 2 - 20f, w, h / 2 + 20f)),
        listOf(Rect(0f, 0f, 40f, 40f)),
        listOf(Rect(w / 2 - 20f, 0f, w / 2 + 20f, 35f)),
    )

    private fun everywhere(check: (where: String, layout: PadLayout, size: IntSize, cutouts: List<Rect>, density: Float) -> Unit) {
        for ((w, h) in screens) for (dp in cutouts(w.toFloat(), h.toFloat())) for (scale in PadLayout.SIZES) for (density in listOf(1f, 2.75f)) {
            val size = IntSize((w * density).toInt(), (h * density).toInt())
            val px = dp.map { Rect(it.left * density, it.top * density, it.right * density, it.bottom * density) }
            for (over in listOf(false, true)) {
                val layout = PadLayout(size, density, scale, px, overPicture = over)
                check("${w}x$h, $dp, size $scale, density $density, over the picture $over", layout, size, px, density)
            }
        }
    }

    @Test
    fun `nothing drawn overlaps, leaves the screen or lies under the camera`() = everywhere { where, layout, size, cutouts, density ->
        val pill = layout.freeAtTop.coerceAtMost(220f * density) / 2f
        val top = if ("picture true" in where) {
            val bar = 2f * PadLayout.BAR_HEIGHT * density
            "bar" to Shape.Box(Rect(size.width / 2f - bar, layout.barTop, size.width / 2f + bar, layout.barTop + bar / 2f))
        } else {
            "pill" to Shape.Box(Rect(size.width / 2f - pill, 8f * density, size.width / 2f + pill, 48f * density))
        }
        val all = drawn(layout) + top
        val shapes = all.entries.toList()
        for (i in shapes.indices) {
            val (name, shape) = shapes[i]
            val b = bounds(shape)
            assertTrue("$where: $name at $b", b.left >= 0f && b.top >= 0f && b.right <= size.width && b.bottom <= size.height)
            for (j in i + 1 until shapes.size) {
                // The keys' own wells run into each other.
                if (name.startsWith("key") && shapes[j].key.startsWith("key")) continue
                val free = gap(shape, shapes[j].value) / density
                assertTrue("$where: $name and ${shapes[j].key} are $free dp apart", free >= -0.05f)
            }
            if (name != "pill") for (cutout in cutouts) {
                assertTrue("$where: $name is under the camera", gap(shape, Shape.Box(cutout)) >= -0.05f * density)
            }
        }
    }

    @Test
    fun `every touch on a control's drawing is that control's`() = everywhere { where, l, _, _, _ ->
        fun disc(center: Offset, radius: Float, expected: PadControl) {
            for (share in listOf(0f, 0.5f, 0.98f)) for (turn in 0 until 12) {
                val angle = turn * Math.PI / 6
                val at = center + Offset(cos(angle).toFloat(), sin(angle).toFloat()) * (radius * share)
                assertEquals("$where at $at", expected, l.controlAt(at))
            }
        }
        fun box(rect: Rect, expected: PadControl) {
            for (x in listOf(0.01f, 0.5f, 0.99f)) for (y in listOf(0.01f, 0.5f, 0.99f)) {
                val at = Offset(rect.left + rect.width * x, rect.top + rect.height * y)
                assertEquals("$where at $at", expected, l.controlAt(at))
            }
        }
        box(l.lt, PadControl.LeftTrigger)
        box(l.lb, PadControl.Button(PadSnapshot.LB))
        box(l.rb, PadControl.Button(PadSnapshot.RB))
        box(l.rt, PadControl.RightTrigger)
        disc(l.back, l.smallRadius, PadControl.Button(PadSnapshot.BACK))
        disc(l.guide, l.smallRadius, PadControl.Button(PadSnapshot.GUIDE))
        disc(l.start, l.smallRadius, PadControl.Button(PadSnapshot.START))
        disc(l.dpad, l.dpadRadius, PadControl.Dpad)
        disc(l.leftStick, l.stickRadius * 0.8f, PadControl.LeftStick)
        disc(l.rightStick, l.stickRadius * 0.8f, PadControl.RightStick)
        for ((_, center) in l.faces) disc(center, l.faceRadius, PadControl.Faces)
    }

    @Test
    fun `the places of the design, on a usual phone`() {
        val l = PadLayout(IntSize(873, 393), 1f)
        assertNear(Offset(112f, 225f), l.leftStick)
        assertNear(Offset(761f, 225f), l.face)
        assertNear(Offset(236f, 309f), l.dpad)
        assertNear(Offset(637f, 309f), l.rightStick)
        assertNear(Offset(300f, 150f), l.back)
        assertNear(Offset(436.5f, 150f), l.guide)
        assertNear(Offset(16f, 12f), l.leftTray.topLeft)
        assertEquals(60f, l.stickRadius, 0.01f)
    }

    @Test
    fun `over the picture the thumbs find everything where the Gamepad has it, and the middle is free`() {
        val (usual, over) = listOf(false, true).map { PadLayout(IntSize(873, 393), 1f, overPicture = it) }
        assertNear(usual.leftStick, over.leftStick)
        assertNear(usual.face, over.face)
        assertNear(usual.dpad, over.dpad)
        assertNear(usual.rightStick, over.rightStick)
        assertEquals(usual.lt, over.lt)
        assertEquals(usual.rb, over.rb)
        assertNear(Offset(312.5f, 32f), over.back)
        assertNear(Offset(560.5f, 32f), over.start)
        assertNear(Offset(436.5f, 359f), over.guide)
        // A small phone has no room beside the bar: they go under it.
        val small = PadLayout(IntSize(640, 360), 1f, overPicture = true)
        assertNear(Offset(288f, 86f), small.back)
        assertNear(Offset(352f, 86f), small.start)
        assertNear(Offset(320f, 326f), small.guide)
    }

    @Test
    fun `a tablet's controls stop growing and stay where thumbs reach`() {
        for ((w, h) in listOf(1280 to 800, 800 to 1280)) {
            val l = PadLayout(IntSize(w, h), 1f, PadLayout.SIZES.last())
            assertTrue("stick radius ${l.stickRadius}", l.stickRadius <= 73f)
            assertTrue("d-pad ${l.dpad}", l.dpad.x <= 300f)
            assertEquals("the hands hold it ${h * 0.38f} dp up", h * 0.62f, l.leftStick.y, 0.01f)
            assertTrue("LT ${l.lt}", l.leftStick.y - l.lt.top <= 260f)
        }
    }

    @Test
    fun `a near miss is that button or nothing, never a stick`() {
        val l = PadLayout(IntSize(873, 393), 1f)
        val lb = PadControl.Button(PadSnapshot.LB)
        // The corner, above it, and both sides of the gap.
        assertEquals(PadControl.LeftTrigger, l.controlAt(Offset(1f, 1f)))
        assertEquals(PadControl.RightTrigger, l.controlAt(Offset(872f, 1f)))
        assertEquals(PadControl.LeftTrigger, l.controlAt(Offset(l.lt.right + 1f, 40f)))
        assertEquals(lb, l.controlAt(Offset(l.lb.left - 1f, 40f)))
        // 8 dp under and 12 beside the tray it still counts, then comes a strip that does nothing.
        assertEquals(lb, l.controlAt(Offset(l.leftTray.right + 11f, l.leftTray.bottom + 7f)))
        assertNull(l.controlAt(Offset(l.lb.center.x, l.leftTray.bottom + 12f)))
        assertEquals(PadControl.LeftStick, l.controlAt(Offset(l.lt.center.x, l.leftTray.bottom + 21f)))
        // Between Back and Start, too.
        assertNull(l.controlAt(Offset((l.back.x + l.guide.x) / 2f, l.back.y)))
        // Lower down on a tablet, they don't take the whole screen above them.
        val tablet = PadLayout(IntSize(1280, 800), 1f)
        assertEquals(PadControl.LeftTrigger, tablet.controlAt(Offset(tablet.lt.center.x, tablet.leftTray.top - 20f)))
        assertNull(tablet.controlAt(Offset(tablet.lt.center.x, tablet.leftTray.top - 30f)))
    }

    @Test
    fun `a stick reaches all the way from anywhere, also beside the edge`() {
        val l = PadLayout(IntSize(873, 393), 1f)
        val open = Offset(200f, 200f)
        assertEquals(32767 to 0, l.stickAt(open, open + Offset(60f, 0f)))
        assertTrue(l.stickAt(open, open + Offset(30f, 0f)).first in 14_000..18_000)
        // 30 dp from the edge there are 24 left to push over.
        val near = Offset(30f, 200f)
        assertEquals(-32767 to 0, l.stickAt(near, near - Offset(24f, 0f)))
        assertEquals(32767 to 0, l.stickAt(near, near + Offset(60f, 0f)))
        // Right at the edge: not so little that a trembling thumb moves it.
        val at = Offset(2f, 200f)
        assertTrue(l.stickAt(at, at - Offset(2f, 0f)).first > -6_000)
    }

    @Test
    fun `sliding between two keys holds both, and never three or two opposite ones`() {
        val opposite = listOf(PadSnapshot.A or PadSnapshot.Y, PadSnapshot.X or PadSnapshot.B)
        for (scale in PadLayout.SIZES) {
            val l = PadLayout(IntSize(873, 393), 1f, scale)
            val seen = HashSet<Int>()
            for (x in -120..120 step 2) for (y in -120..120 step 2) {
                val at = l.face + Offset(x.toFloat(), y.toFloat())
                val keys = l.facesAt(at, slid = true)
                seen += keys
                assertTrue("$keys at $x, $y", Integer.bitCount(keys) <= 2)
                assertTrue("$keys at $x, $y", opposite.none { keys and it == it })
                assertTrue("a landing at $x, $y", Integer.bitCount(l.facesAt(at, slid = false)) <= 1)
            }
            assertTrue("X and A", PadSnapshot.X or PadSnapshot.A in seen)
            assertTrue("off all of them", 0 in seen)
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
