// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.random.Random

class WheelFingerTest {
    private val wheel = WheelFinger()
    private var clock = 10_000L

    /** An app window of 400 by 800 dp at density 2, unless [display] says the phone's own screen. */
    private fun turn(dy: Float, dx: Float = 0f, x: Float = 400f, y: Float = 800f, display: Int = 3) =
        wheel.turn(display, WheelFinger.Turn(x, y, dx, dy, 800f, 1600f, 2f), clock)

    /** Lets the time come for whatever [wheel] still has to do, until it has nothing left. */
    private fun rest(): List<WheelFinger.Out> = buildList {
        while (true) {
            clock = maxOf(clock, wheel.nextAt ?: break)
            addAll(wheel.due(clock))
        }
    }

    private fun List<WheelFinger.Out>.actions() = map { it.step.action }
    private val WheelFinger.Out.at get() = step.fingers.single().let { it.x to it.y }

    /** How far an app scrolls for [steps]: a finger's way, less what tells it from a tap. */
    private fun scrolled(steps: List<WheelFinger.Out>): Float {
        var sum = 0f
        var from = 0f
        for (out in steps) {
            val y = out.at.second
            when (out.step.action) {
                DOWN -> from = y
                CANCEL -> {
                    val way = from - y
                    if (abs(way) > SLOP) sum += way - SLOP * (if (way > 0) 1 else -1)
                }
            }
        }
        return sum
    }

    /** The first move only gets past the slop: a list with rows to press leaves that move out. */
    @Test
    fun aNotchGoesDownAtThePointerAndFollowsAFrameLater() {
        val out = turn(0.5f)
        assertEquals(listOf(DOWN, MOVE), out.actions())
        assertEquals(400f to 800f, out[0].at)
        assertEquals(400f to 800f - SLOP - WheelFinger.FIRST, out[1].at)
        assertTrue(out.all { it.display == 3 && it.step.downTime == clock })
        assertEquals(clock + 24, wheel.nextAt)
        clock += 10
        assertTrue("within the frame", turn(0.25f).isEmpty())
        clock += 14
        val rest = wheel.due(clock)
        assertEquals(listOf(MOVE), rest.actions())
        assertEquals(400f to 800f - SLOP - 48 * 2, rest.single().at)
        // From then on it follows at once.
        clock += 10
        assertEquals(listOf(MOVE), turn(0.125f).actions())
    }

    @Test
    fun itGoesAMomentAfterTheLastTurn() {
        assertNull(wheel.nextAt)
        turn(0.1f)
        clock += 60
        turn(0.1f)
        assertEquals(clock + 100, wheel.nextAt)
        assertTrue(wheel.due(clock + WheelFinger.QUIET_MS - 1).isEmpty())
        assertEquals(listOf(CANCEL), wheel.due(clock + WheelFinger.QUIET_MS).actions())
        assertNull(wheel.nextAt)
        assertTrue(wheel.due(clock + 5_000).isEmpty())
    }

    @Test
    fun anythingElseTakesItAwayAtOnce() {
        val last = turn(1f).last()
        val gone = wheel.end()
        assertEquals(listOf(CANCEL), gone.actions())
        assertEquals(last.at, gone.single().at)
        assertTrue(wheel.end().isEmpty())
    }

    /** SwipeRefreshLayout refreshes a list pulled more than 64 dp. */
    @Test
    fun noFingerGoesFarAndNoneOfTheWayIsLost() {
        for (dy in listOf(1f, -1f, 3f, -7.5f)) {
            val out = turn(dy) + rest()
            assertEquals(dy * 128f, scrolled(out), 0.1f)
            var from = 0f
            for (step in out) {
                if (step.step.action == DOWN) from = step.at.second
                assertTrue(abs(step.at.second - from) <= 64 * 2)
            }
        }
    }

    /** Android takes a finger that rests for 400 ms as a long press. */
    @Test
    fun noFingerIsDownLongEnoughForALongPress() {
        val out = mutableListOf<Pair<Long, Int>>()
        clock += 1_000
        repeat(400) {
            out += turn(0.02f).map { clock to it.step.action }
            clock += 9
            out += wheel.due(clock).map { clock to it.step.action }
        }
        while (true) {
            clock = maxOf(clock, wheel.nextAt ?: break)
            out += wheel.due(clock).map { clock to it.step.action }
        }
        val downs = out.filter { it.second == DOWN }
        val gone = out.filter { it.second == CANCEL }
        assertEquals(downs.size, gone.size)
        assertTrue(downs.size > 10)
        assertTrue(downs.zip(gone).all { (down, up) -> up.first - down.first < 400 })
    }

    /** A wheel spun fast behind a slow network: it ends, and the finger with it. */
    @Test
    fun aHugeTurnEndsSoon() {
        val from = clock
        val out = turn(100f) + rest()
        assertEquals(WheelFinger.MOST * 128f, scrolled(out), 1f)
        assertTrue(clock - from < 900)
        assertEquals(CANCEL, out.last().step.action)
    }

    @Test
    fun aPointerSomewhereElseGetsANewFinger() {
        turn(0.2f)
        clock += 10
        assertTrue(turn(0.2f, x = 410f).isEmpty())
        clock += 30
        assertEquals(listOf(MOVE), turn(0.2f, x = 410f).actions())
        clock += 10
        val out = turn(0.2f, x = 500f)
        assertEquals(listOf(CANCEL, DOWN, MOVE), out.actions())
        assertEquals(500f to 800f, out[1].at)
        clock += 10
        val other = turn(0.2f, x = 500f, display = 5)
        assertEquals(listOf(3, 5, 5), other.map { it.display })
        assertEquals(CANCEL, other.first().step.action)
    }

    @Test
    fun aSlantedTouchpadGoesStraight() {
        val down = turn(0.5f, dx = 0.1f) + rest()
        assertTrue(down.all { it.at.first == 400f })
        val across = turn(0.1f, dx = 0.5f) + rest()
        assertTrue(across.all { it.at.second == 800f })
        // To the right shows what's there: the finger goes left.
        assertEquals(400f - SLOP - 64f, across.last().at.first, 0.01f)
        val both = (turn(0.4f, dx = 0.5f) + rest()).last().at
        assertTrue(both.first < 400f && both.second < 800f)
    }

    @Test
    fun turningSidewaysAfterScrollingDownIsFollowed() {
        turn(1f)
        clock += 20
        assertTrue(turn(0f, dx = 0.2f).none { it.step.action == DOWN })
        val out = mutableListOf<WheelFinger.Out>()
        repeat(40) {
            clock += 10
            out += turn(0f, dx = 0.2f)
        }
        val moved = out.last { it.step.action == MOVE }.at
        assertTrue(moved.first < 400f)
        assertEquals(800f, moved.second)
    }

    /** Less than two pixels wait for the next turn, and are gone once the wheel rested. */
    @Test
    fun aHairOfATurnPutsNoFingerDown() {
        assertTrue(turn(0.01f).isEmpty())
        assertNull(wheel.nextAt)
        clock += 10
        assertEquals(400f to 800f - SLOP - WheelFinger.FIRST, turn(0.01f).last().at)
        assertEquals(800f - SLOP - 2.56f, rest().last().at.second, 0.01f)
        assertTrue(turn(0.01f).isEmpty())
        clock += 500
        assertTrue(turn(0.01f).isEmpty())
        assertTrue(turn(0f).isEmpty())
    }

    /** On the phone's own screen, coming in from an edge is Back, Home or the notifications. */
    @Test
    fun theEdgesOfThePhonesScreenStayAndroids() {
        val edge = WheelFinger.EDGE * 2
        fun start(dy: Float, dx: Float, x: Float, y: Float, display: Int) =
            turn(dy, dx, x, y, display).first { it.step.action == DOWN }.at.also { wheel.end() }
        assertEquals(400f to 1600f - edge, start(1f, 0f, 400f, 1599f, -1))
        assertEquals(400f to edge, start(-1f, 0f, 400f, 0f, -1))
        assertEquals(400f to 0f, start(1f, 0f, 400f, 0f, -1))
        assertEquals(edge to 800f, start(0f, -1f, 0f, 800f, -1))
        assertEquals(800f - edge to 800f, start(0f, 1f, 799f, 800f, -1))
        // An app window has none of these: right at the pointer, but on the window.
        assertEquals(400f to 1599f, start(1f, 0f, 400f, 1600f, 3))
        assertEquals(0f to 800f, start(0f, -1f, 0f, 800f, 3))
    }

    /** Whatever comes in whatever order: a finger is down exactly while it's due to go, and it goes. */
    @Test
    fun noFingerStaysDown() {
        val random = Random(7)
        val down = mutableMapOf<Int, Long>()
        fun play(steps: List<WheelFinger.Out>) = steps.forEach {
            when (it.step.action) {
                DOWN -> assertNull(down.put(it.display, it.step.downTime))
                CANCEL -> assertEquals(it.step.downTime, down.remove(it.display))
                else -> assertEquals(it.step.downTime, down[it.display])
            }
        }
        repeat(20_000) {
            clock += random.nextLong(0, 160)
            when (random.nextInt(10)) {
                0 -> play(wheel.end())
                1, 2, 3 -> play(wheel.due(clock))
                else -> play(
                    turn(
                        random.nextInt(-300, 300) / 100f, random.nextInt(-300, 300) / 100f,
                        random.nextInt(0, 800).toFloat(), random.nextInt(0, 1600).toFloat(), random.nextInt(-1, 2),
                    ),
                )
            }
            assertTrue(down.size <= 1)
            assertEquals(down.isEmpty(), wheel.nextAt == null)
        }
        play(rest())
        assertTrue(down.isEmpty())
    }

    @Test
    fun theHelperReadsWhatTheAppWrites() {
        val turn = WheelFinger.Turn(1f, 2.5f, -0.25f, 3f, 800f, 1600f, 2.5f)
        val line = WheelFinger.line(turn)
        assertEquals("SF 1.0 2.5 -0.25 3.0 800.0 1600.0 2.5", line)
        assertEquals(turn, WheelFinger.parse(line.removePrefix("SF ")))
        for (bad in listOf("", "1 2 3 4", "1 2 3 4 0 5 1", "1 2 3 4 5 5 0", "NaN 2 3 4 5 5 1", "1 2 3 4 5 5 1 6", "a 2 3 4 5 5 1")) {
            assertNull(bad, WheelFinger.parse(bad))
        }
    }

    private companion object {
        const val DOWN = MotionEvent.ACTION_DOWN
        const val MOVE = MotionEvent.ACTION_MOVE
        const val CANCEL = MotionEvent.ACTION_CANCEL
        const val SLOP = 8f * 2
    }
}
