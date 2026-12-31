// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import kotlin.random.Random

/** The pad as somebody arranged it: where its parts are on any screen, and that a finger finds each of them. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PadArrangementTest {
    private fun layout(
        w: Int, h: Int, arrangement: PadArrangement = PadArrangement.USUAL,
        scale: Float = 1f, cutouts: List<Rect> = emptyList(), over: Boolean = false, density: Float = 1f,
    ) = PadLayout(IntSize(w, h), density, scale, cutouts, overPicture = over, arrangement = arrangement)

    private fun control(part: PadPart): PadControl = when (part) {
        PadPart.LT -> PadControl.LeftTrigger
        PadPart.RT -> PadControl.RightTrigger
        PadPart.LB -> PadControl.Button(PadSnapshot.LB)
        PadPart.RB -> PadControl.Button(PadSnapshot.RB)
        PadPart.BACK -> PadControl.Button(PadSnapshot.BACK)
        PadPart.GUIDE -> PadControl.Button(PadSnapshot.GUIDE)
        PadPart.START -> PadControl.Button(PadSnapshot.START)
        PadPart.DPAD -> PadControl.Dpad
        PadPart.FACES -> PadControl.Faces
        PadPart.LEFT_STICK -> PadControl.LeftStick
        PadPart.RIGHT_STICK -> PadControl.RightStick
    }

    private fun assertNear(what: String, expected: Offset, actual: Offset, by: Float = 0.06f) =
        assertTrue("$what: $actual isn't $expected", (expected - actual).getDistance() <= by)

    /** The numbers are 0.1.8's own, worked out by hand: whoever never opens Customize has that pad. */
    @Test
    fun `without a change every part is where it always was`() {
        fun check(l: PadLayout, places: Map<PadPart, Offset>) {
            assertTrue(l.arrangement.isUsual)
            for (part in PadPart.entries) {
                assertNull("$part", l.spot(part))
                assertFalse(l.isHidden(part))
                val p = Offset(12.5f, 77f)
                assertEquals("$part", p, l.toUsual(part, p))
                places[part]?.let { assertNear("$part", it, l.home(part)) }
            }
        }
        val usual = layout(873, 393)
        check(
            usual,
            mapOf(
                PadPart.LT to Offset(71f, 40f), PadPart.LB to Offset(174f, 40f), PadPart.RB to Offset(699f, 40f), PadPart.RT to Offset(802f, 40f),
                PadPart.BACK to Offset(300f, 150f), PadPart.GUIDE to Offset(436.5f, 150f), PadPart.START to Offset(573f, 150f),
                PadPart.DPAD to Offset(236f, 309f), PadPart.FACES to Offset(761f, 225f),
                PadPart.LEFT_STICK to Offset(112f, 225f), PadPart.RIGHT_STICK to Offset(637f, 309f),
            ),
        )
        assertEquals(Rect(21f, 17f, 121f, 63f), usual.lt)
        assertEquals(Rect(127f, 17f, 221f, 63f), usual.lb)
        check(
            layout(640, 360),
            mapOf(PadPart.LT to Offset(65.5f, 42.3f), PadPart.BACK to Offset(266f, 141.3f), PadPart.DPAD to Offset(212.4f, 284.4f), PadPart.FACES to Offset(539.2f, 208.8f)),
        )
        // What a finger takes, too: these are on and beside each control, and between them.
        val taken = mapOf(
            Offset(1f, 1f) to PadPart.LT, Offset(174f, 74f) to PadPart.LB, Offset(174f, 80f) to null, Offset(300f, 122f) to PadPart.BACK,
            Offset(368f, 150f) to null, Offset(236f, 234f) to PadPart.DPAD, Offset(761f, 138f) to PadPart.FACES,
            Offset(20f, 380f) to PadPart.LEFT_STICK, Offset(430f, 380f) to PadPart.LEFT_STICK, Offset(440f, 380f) to PadPart.RIGHT_STICK,
        )
        for ((at, part) in taken) assertEquals("$at", part?.let(::control), usual.controlAt(at))
    }

    private val screens = listOf(640 to 360, 780 to 360, 873 to 393, 915 to 412, 1280 to 800, 800 to 1280, 873 to 300)

    private fun cutouts(w: Float, h: Float) = listOf(
        emptyList(),
        listOf(Rect(0f, h / 2 - 20f, 38f, h / 2 + 20f)),
        listOf(Rect(w - 60f, h / 2 - 20f, w, h / 2 + 20f)),
        listOf(Rect(0f, 0f, 40f, 40f)),
        listOf(Rect(w / 2 - 20f, 0f, w / 2 + 20f, 35f)),
    )

    /** Somebody drags, resizes and hides parts at random, on a phone or tablet. */
    private fun arranged(random: Random, over: Boolean): PadArrangement {
        val (w, h) = listOf(873 to 393, 1280 to 800, 640 to 360).random(random)
        var arrangement = PadArrangement.USUAL
        repeat(random.nextInt(1, 9)) {
            val l = layout(w, h, arrangement, over = over)
            val part = PadPart.entries.random(random)
            arrangement = when (random.nextInt(10)) {
                in 0..5 -> l.moved(part, Offset(random.nextFloat() * w, random.nextFloat() * h))
                6, 7, 8 -> l.resized(part, larger = random.nextBoolean()) ?: arrangement
                else -> l.hidden(part, !l.isHidden(part)) ?: arrangement
            }
        }
        return arrangement
    }

    @Test
    fun `on every screen each part is whole, clear of the camera and the bar, and a finger on it has it`() {
        val random = Random(1630)
        repeat(60) { round ->
            val over = round % 2 == 0
            val arrangement = arranged(random, over)
            for ((w, h) in screens) for (cutouts in cutouts(w.toFloat(), h.toFloat())) {
                val l = layout(w, h, arrangement, PadLayout.SIZES.random(random), cutouts, over)
                val where = "${w}x$h over $over $cutouts ${arrangement.write()}"
                val bar = Rect(w / 2f - 96f, l.barTop, w / 2f + 96f, l.barTop + 48f)
                for (part in PadPart.entries) {
                    val bounds = l.bounds(part)
                    assertTrue("$part at $bounds on $where", bounds.left >= 0f && bounds.top >= 0f && bounds.right <= w && bounds.bottom <= h)
                    if (l.isHidden(part)) continue
                    if (l.spot(part) != null) {
                        val inside = bounds.deflate(1.1f)
                        // A disc's corners are free: only boxes are held against the bar here.
                        if (part <= PadPart.RT) {
                            assertFalse("$part at $bounds under the bar on $where", inside.overlaps(bar))
                            assertTrue("$part at $bounds under the camera on $where", cutouts.none(inside::overlaps))
                        }
                        assertFalse("$part under the bar on $where", bar.deflate(1.1f).contains(bounds.center))
                    }
                    // Its middle, and 24 dp around it for the ones moved: that's 48 to hit.
                    val around = if (l.spot(part) != null) listOf(Offset.Zero, Offset(22f, 0f), Offset(-22f, 0f), Offset(0f, 22f), Offset(0f, -22f)) else listOf(Offset.Zero)
                    for (by in around) assertEquals("$part ${bounds.center + by} on $where", control(part), l.controlAt(bounds.center + by))
                }
            }
        }
    }

    @Test
    fun `it stays the same with the camera on the other side, another display size and after saving`() {
        for (over in listOf(false, true)) {
            var arrangement = layout(873, 393, over = over).moved(PadPart.BACK, Offset(380f, 270f))
            arrangement = layout(873, 393, arrangement, over = over).moved(PadPart.DPAD, Offset(90.3f, 120.7f))
            arrangement = layout(873, 393, arrangement, over = over).resized(PadPart.DPAD, larger = false)!!
            arrangement = layout(873, 393, arrangement, over = over).hidden(PadPart.START, true)!!
            assertEquals(arrangement.write(), PadArrangement.read(arrangement.write())?.write())
            val left = layout(873, 393, arrangement, cutouts = listOf(Rect(0f, 176f, 38f, 216f)), over = over)
            val saved = layout(873, 393, PadArrangement.read(arrangement.write())!!, cutouts = listOf(Rect(0f, 176f, 38f, 216f)), over = over)
            val dense = layout(873 * 3, 393 * 3, arrangement, cutouts = listOf(Rect(0f, 176f * 3, 38f * 3, 216f * 3)), over = over, density = 3f)
            for (part in PadPart.entries) {
                assertNear("$part saved", left.bounds(part).center, saved.bounds(part).center, by = 0.5f)
                assertNear("$part at 3 pixels a dp", left.bounds(part).center, dense.bounds(part).center / 3f, by = 0.5f)
            }
        }
        // One part, counted from its own edge on a phone turned round and on a wider one.
        val moved = layout(873, 393).moved(PadPart.DPAD, Offset(90f, 120f))
        val place = moved[PadPart.DPAD].place!!
        assertEquals(PadPlace(PadEdge.LEFT, 90f, 273f), place)
        assertNear("wider", Offset(90f, 120f), layout(1000, 393, moved).bounds(PadPart.DPAD).center)
        // Turned round with a usual camera, nothing moves. A deep one takes more on the right, where B is
        // nearer the edge than a stick: there the usual pad goes 20 dp further in, and a moved part with it.
        for ((deep, stickAt) in listOf(30f to listOf(112f, 112f), 60f to listOf(122f, 142f))) {
            val turned = listOf(Rect(0f, 176f, deep, 216f), Rect(873f - deep, 176f, 873f, 216f))
            for ((camera, x) in turned.zip(stickAt)) {
                val l = layout(873, 393, moved, cutouts = listOf(camera))
                assertNear("the usual stick, camera $camera", Offset(x, 225f), l.bounds(PadPart.LEFT_STICK).center)
                assertNear("the moved d-pad, camera $camera", Offset(x - 22f, 120f), l.bounds(PadPart.DPAD).center)
            }
        }
    }

    @Test
    fun `where rims overlap a finger has the part whose middle is nearer`() {
        // Home on the rim of the left stick: 40 dp from its middle, whose inner 30 are the stick's.
        val l = layout(873, 393, layout(873, 393).moved(PadPart.GUIDE, Offset(112f + 40f, 225f)))
        val home = l.bounds(PadPart.GUIDE).center
        val stick = l.bounds(PadPart.LEFT_STICK).center
        assertTrue("$home", (home - stick).getDistance() in 54f..64f)
        assertEquals(control(PadPart.GUIDE), l.controlAt(home))
        assertEquals(PadControl.LeftStick, l.controlAt(stick + Offset(20f, 0f)))
        assertEquals(PadControl.LeftStick, l.controlAt(stick - Offset(55f, 0f)))
    }

    @Test
    fun `free space starts the stick on that side, and none where there is none`() {
        val hidden = layout(873, 393).hidden(PadPart.LEFT_STICK, true)!!
        val l = layout(873, 393, hidden)
        val free = Offset(40f, 370f)
        assertEquals(PadControl.LeftStick, layout(873, 393).controlAt(free))
        assertNull(l.controlAt(free))
        assertNull(l.controlAt(l.bounds(PadPart.LEFT_STICK).center))
        assertEquals(PadControl.RightStick, l.controlAt(Offset(840f, 370f)))
        // Hidden, it's still found while the pad is arranged.
        assertEquals(PadPart.LEFT_STICK, l.partAt(l.bounds(PadPart.LEFT_STICK).center))
    }

    @Test
    fun `sizes go by steps between the smallest and the largest, and the keys keep 48 dp`() {
        var arrangement = PadArrangement.USUAL
        while (true) arrangement = layout(873, 393, arrangement).resized(PadPart.DPAD, larger = false) ?: break
        assertEquals(70, arrangement[PadPart.DPAD].size)
        while (true) arrangement = layout(1280, 800, arrangement).resized(PadPart.DPAD, larger = true) ?: break
        assertEquals(150, arrangement[PadPart.DPAD].size)
        while (true) arrangement = layout(873, 393, arrangement).resized(PadPart.FACES, larger = false) ?: break
        val l = layout(873, 393, arrangement)
        assertTrue(l.faceRadius * 2f * l.spot(PadPart.FACES)!!.scale >= 47.9f)
        // Each key is still under the finger where it's drawn.
        val faces = l.bounds(PadPart.FACES).center
        val spread = l.faceSpread * l.spot(PadPart.FACES)!!.scale
        assertEquals(PadSnapshot.A, l.facesAt(faces + Offset(0f, spread), slid = false))
        assertEquals(PadSnapshot.B, l.facesAt(faces + Offset(spread, 0f), slid = false))
    }

    @Test
    fun `a moved d-pad and a larger stick are read from where they are`() {
        val larger = PadArrangement.USUAL.with(PadPart.RIGHT_STICK, PadTweak(size = 150))
        val l = layout(1280, 800, larger.with(PadPart.DPAD, PadTweak(PadPlace(PadEdge.MIDDLE, 0f, 200f))))
        val dpad = l.bounds(PadPart.DPAD).center
        assertEquals(PadSnapshot.UP, l.dpadAt(dpad - Offset(0f, 30f)))
        val from = Offset(900f, 600f)
        assertEquals(32767 to 0, l.stickAt(from, from + Offset(l.stickRadius * 1.5f, 0f), left = false))
        assertTrue(l.stickAt(from, from + Offset(l.stickRadius, 0f), left = false).first < 24_000)
        assertEquals(32767 to 0, l.stickAt(from, from + Offset(l.stickRadius, 0f), left = true))
    }

    @Test
    fun `what a newer app or a hand wrote into it is left out`() {
        assertEquals(PadArrangement.USUAL, PadArrangement.read(""))
        assertEquals("", PadArrangement.USUAL.write())
        assertNull(PadArrangement.read("no"))
        assertNull(PadArrangement.read("""{"parts": 3}"""))
        val read = PadArrangement.read(
            """{"parts": {"paddle": {"size": 90}, "lt": {"from": "above", "x": 1, "y": 2, "size": 900}, "rb": {"hidden": true, "colour": 1}, "home": {}}}""",
        )
        assertEquals(PadArrangement(mapOf(PadPart.LT to PadTweak(size = 150), PadPart.RB to PadTweak(hidden = true))), read)
        // Far off any screen it's brought back onto this one.
        val far = PadArrangement.read("""{"parts": {"lt": {"from": "left", "x": 1e9, "y": -1e9}}}""")
        assertNotNull(far)
        val bounds = layout(640, 360, far!!).bounds(PadPart.LT)
        assertTrue("$bounds", bounds.right <= 640f && bounds.bottom <= 360f)
    }
}
