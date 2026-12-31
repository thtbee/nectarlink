// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.sign

/**
 * A PC's mouse wheel or touchpad as a finger on the phone's app.
 *
 * Android hands a mouse wheel's turn to every list under the pointer: a
 * RecyclerView scrolls and still says it didn't take it, so the feed behind an
 * open comment section moved too. And what a list has no room for went on into
 * whatever waits at its end ("Swipe up to turn on disappearing messages"). A
 * finger belongs to the one list it went down on.
 *
 * The finger goes down where the pointer is and first moves by what Android
 * takes to tell a scroll from a tap ([SLOP]). A list with rows to press takes
 * the finger over from its row there and leaves that whole move out, and moves
 * of one frame reach the app as one. So what the wheel turned follows a frame
 * later ([SETTLE_MS]), and a list moves as far as it does under the wheel.
 *
 * It's never lifted, only taken away (`ACTION_CANCEL`): a lifted finger clicks
 * the button it's on, throws a list, or lets go of something pulled. And it's
 * always a short one, replaced by a new one at the pointer:
 * - after [REACH] of its way. A wheel turned on at the end of a list pulls that
 *   far and no further: less than it takes to refresh one;
 * - after [OLD_MS], before Android would take it for a long press;
 * - once the pointer is somewhere else.
 * [QUIET_MS] after the last turn it's taken away, and so it is before anything
 * else the PC does ([end]).
 *
 * It may go past the edge of the screen: it started on it, and Android follows
 * it there.
 *
 * Plain data in and out, with the time (uptime milliseconds) handed in:
 * [InputServer] injects each [Out] and calls [due] at [nextAt]. Not thread-safe.
 */
internal class WheelFinger {
    /** One event to inject on [display] (-1: the phone's screen). */
    data class Out(val display: Int, val step: MultiTouch.Step)

    /** A turn of the wheel at ([x], [y]) in pixels: [dx] and [dy] in notches, positive to the right and down. */
    data class Turn(val x: Float, val y: Float, val dx: Float, val dy: Float, val width: Float, val height: Float, val density: Float)

    private class Down(val display: Int, val at: Long, val pointerX: Float, val pointerY: Float, var x: Float, var y: Float, val follows: Follows) {
        /** How far it moved what's under it, in pixels. */
        var moved = 0f
    }

    private enum class Follows { ACROSS, ALONG, BOTH }

    private var finger: Down? = null

    /** The last turn, for where the pointer is. */
    private var last: Turn? = null

    /** When the wheel was last turned or the finger last moved. */
    private var busyAt = 0L

    // How far the finger still has to go for what was turned, in pixels.
    private var toX = 0f
    private var toY = 0f

    // How much was turned each way lately, to tell a slanted scroll from one that's meant both ways.
    private var across = 0f
    private var along = 0f

    /** When to call [due]: the finger has further to go, or is taken away. Null without one. */
    val nextAt: Long? get() = finger?.let { if (toX != 0f || toY != 0f) it.at + SETTLE_MS else busyAt + QUIET_MS }

    /** What [turn] on [display] injects at [now]. */
    fun turn(display: Int, turn: Turn, now: Long): List<Out> {
        val out = mutableListOf<Out>()
        if (now - busyAt >= QUIET_MS || finger.let { it != null && it.display != display }) out += end()
        finger?.let {
            val away = hypot(turn.x - it.pointerX, turn.y - it.pointerY) > AWAY * turn.density
            if (away || now - it.at >= OLD_MS) take(out)
        }
        busyAt = now
        last = turn
        val notch = NOTCH * turn.density
        // The wheel down shows what's below: the finger goes up.
        val x = -turn.dx * notch
        val y = -turn.dy * notch
        toX = (toX + x).coerceIn(-MOST * notch, MOST * notch)
        toY = (toY + y).coerceIn(-MOST * notch, MOST * notch)
        across += abs(x)
        along += abs(y)
        follow(display, turn, now, out)
        return out
    }

    /** Goes on with what's left to go, or takes the finger away once the wheel has been still for a moment. */
    fun due(now: Long): List<Out> {
        val down = finger ?: return emptyList()
        val turn = last ?: return end()
        if (now < (nextAt ?: return emptyList())) return emptyList()
        if (toX == 0f && toY == 0f) return end()
        return mutableListOf<Out>().also { follow(down.display, turn, now, it) }
    }

    private fun follow(display: Int, turn: Turn, now: Long, out: MutableList<Out>) {
        while (true) {
            val down = finger
            val follows = down?.follows ?: lately()
            if (follows == Follows.ALONG) toX = 0f
            if (follows == Follows.ACROSS) toY = 0f
            val left = hypot(toX, toY)
            if (down == null) {
                if (left >= FIRST) goDown(display, turn, follows, now, out)
                return
            }
            if (left == 0f || now - down.at < SETTLE_MS) return
            val part = ((REACH * turn.density - down.moved) / left).coerceIn(0f, 1f)
            if (part > 0f) {
                down.x += toX * part
                down.y += toY * part
                down.moved += left * part
                busyAt = now
                out += event(MotionEvent.ACTION_MOVE, down)
            }
            if (part >= 1f) {
                toX = 0f
                toY = 0f
                return
            }
            toX -= toX * part
            toY -= toY * part
            take(out)
        }
    }

    /** Takes the finger away now: something else comes, or whoever turned the wheel is gone. */
    fun end(): List<Out> {
        val out = mutableListOf<Out>()
        take(out)
        forget()
        return out
    }

    /** Which way the wheel is turned lately. */
    private fun lately(): Follows = when {
        across < along * SLANT -> Follows.ALONG
        along < across * SLANT -> Follows.ACROSS
        else -> Follows.BOTH
    }

    private fun goDown(display: Int, turn: Turn, follows: Follows, now: Long, out: MutableList<Out>) {
        var x = turn.x.coerceIn(0f, turn.width - 1)
        var y = turn.y.coerceIn(0f, turn.height - 1)
        val sideways = abs(toX) > abs(toY)
        // On the phone's own screen a finger that comes in from an edge is Back, Home or the
        // notifications. An app window has none of these.
        val edge = EDGE * turn.density
        if (display < 0 && turn.width > 2 * edge && turn.height > 2 * edge) {
            y = y.coerceAtMost(turn.height - edge)
            if (sideways) {
                x = if (toX < 0) x.coerceAtMost(turn.width - edge) else x.coerceAtLeast(edge)
            } else if (toY > 0) {
                y = y.coerceAtLeast(edge)
            }
        }
        val down = Down(display, now, turn.x, turn.y, x, y, follows)
        across /= 2
        along /= 2
        finger = down
        out += event(MotionEvent.ACTION_DOWN, down)
        val first = SLOP * turn.density + FIRST
        if (sideways) {
            down.x += first * sign(toX)
            toX -= FIRST * sign(toX)
        } else {
            down.y += first * sign(toY)
            toY -= FIRST * sign(toY)
        }
        down.moved = FIRST
        busyAt = now
        out += event(MotionEvent.ACTION_MOVE, down)
    }

    private fun take(out: MutableList<Out>) {
        finger?.let { out += event(MotionEvent.ACTION_CANCEL, it) }
        finger = null
    }

    private fun forget() {
        toX = 0f
        toY = 0f
        across = 0f
        along = 0f
    }

    private fun event(action: Int, down: Down) =
        Out(down.display, MultiTouch.Step(action, listOf(MultiTouch.Finger(0, down.x, down.y)), down.at))

    companion object {
        /** How long after the last turn the finger is taken away. */
        const val QUIET_MS = 100L

        /** From the first move to the next: more than a frame at 60 a second. */
        const val SETTLE_MS = 24L

        /** With [QUIET_MS] after it, still short of Android's shortest long press (400 ms). */
        const val OLD_MS = 250L

        // In dp, as Android has them: a notch (`ViewConfiguration`'s scroll factor) and what tells a scroll from a tap.
        const val NOTCH = 64f
        const val SLOP = 8f

        /** How far past [SLOP] the first move goes, in pixels: Android wants more than it. Less isn't worth a finger. */
        const val FIRST = 2f

        /** How far one finger moves what's under it, in dp. With [SLOP] not past 64, from where SwipeRefreshLayout refreshes. */
        const val REACH = 56f

        /** The pointer this far from where it was is over something else, in dp. */
        private const val AWAY = 24f

        /** How far from the edges of the phone's own screen a finger starts, in dp. */
        const val EDGE = 48f

        /** Turned less than this share of the other way, a way doesn't count. */
        private const val SLANT = 0.5f

        /** The most notches that wait to be moved: what a slow network held up isn't made up for. */
        const val MOST = 24f

        /** The helper's line for a turn: `SF <x> <y> <dx> <dy> <width> <height> <density>`. */
        fun line(turn: Turn): String = with(turn) { "SF $x $y $dx $dy $width $height $density" }

        /** `SF`'s arguments, or null for a line this can't take. */
        fun parse(rest: String): Turn? {
            val parts = rest.split(' ')
            if (parts.size != 7) return null
            val n = parts.map { part -> part.toFloatOrNull()?.takeIf { it.isFinite() } ?: return null }
            if (n[4] < 1f || n[5] < 1f || n[6] <= 0f) return null
            return Turn(n[0], n[1], n[2], n[3], n[4], n[5], n[6])
        }
    }
}
