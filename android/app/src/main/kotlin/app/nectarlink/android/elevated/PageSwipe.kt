// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.pow

/**
 * Page Up or Page Down from a PC as one finger's swipe (#1633).
 *
 * The mouse wheel only moves what's under it: Reels stayed halfway between two
 * and took no more of the wheel. A finger that lifts while it moves turns an
 * app's own page (Reels, Shorts, TikTok) by one, and it settles there. In a
 * list the finger's way and the glide after it add up to about a page.
 *
 * It starts at the pointer as far as there's room, so it moves what's under
 * it, and the less room it has the faster it ends. The phone times it, not the
 * PC: a network that holds messages up for a moment would change the speed.
 *
 * All in pixels, times in milliseconds.
 */
internal class PageSwipe private constructor(val x: Float, val fromY: Float, val toY: Float, val endSpeed: Float) {
    private val way = abs(toY - fromY)

    /** At [endSpeed] over the last part, which is what Android measures the lift's speed from. */
    private val steadyMs = minOf(STEADY_MS, way / endSpeed)
    private val steady = endSpeed * steadyMs

    /** The way there, slowing down to [endSpeed]; never slower than it on the way. */
    private val quickMs = minOf(QUICK_MS, (way - steady) / endSpeed)

    /** How long the finger is down. */
    val durationMs: Float = quickMs + steadyMs

    /** Where the finger is [ms] after it went down. */
    fun yAt(ms: Float): Float {
        if (ms >= durationMs) return toY
        val t = ms.coerceAtLeast(0f)
        val gone = if (t < quickMs) {
            val first = 2 * (way - steady) / quickMs - endSpeed
            first * t + (endSpeed - first) * t * t / (2 * quickMs)
        } else {
            way - endSpeed * (durationMs - t)
        }
        return if (toY < fromY) fromY - gone else fromY + gone
    }

    /**
     * Swipes, on the calling thread: [touch] gets each step (`D`, `M` or `U`,
     * x and y). The finger lifts whatever happens on the way.
     */
    fun play(now: () -> Long, sleep: (Long) -> Unit, touch: (action: Char, x: Float, y: Float) -> Unit) {
        touch(MultiTouch.DOWN, x, fromY)
        var y = fromY
        try {
            val start = now()
            var last = 0L
            while (true) {
                sleep(STEP_MS)
                val at = now() - start
                val done = at >= durationMs
                y = yAt(at.toFloat())
                // Held up right before the end, the finger would seem to have stopped there.
                if (!done || at - last > LATE_MS) touch(MultiTouch.MOVE, x, y)
                if (done) break
                last = at
            }
        } finally {
            touch(MultiTouch.UP, x, y)
        }
    }

    companion object {
        private const val STEP_MS = 8L
        private const val LATE_MS = 24L
        private const val QUICK_MS = 180f
        private const val STEADY_MS = 110f

        /** How much of the screen's height a page is: apps have bars of their own. */
        private const val PAGE_SHARE = 0.75f

        // Where a finger may go down, clear of an app's bars and of the edges, where Android
        // swipes back and lists have their scroll bar; and as far as it goes.
        private const val SIDE = 0.1f
        private const val START_FROM = 0.45f
        private const val START_TO = 0.8f
        private const val END = 0.08f

        /** Speeds at the end, in dp a second: pages turn from 400, and past the most a list flies. */
        private const val SLOWEST = 600f
        private const val FASTEST = 2000f

        // Android's glide after a swipe (OverScroller): its friction, in dp, and its curve.
        private const val INFLEXION = 0.35f
        private const val FRICTION = 0.015f * 9.80665f * 39.37f * 160f * 0.84f
        private val DECELERATION = ln(0.78f) / ln(0.9f)
        private val GLIDE = DECELERATION / (DECELERATION - 1)

        /** How far a list glides after a finger lifts at [speed] (dp a second), in dp. */
        internal fun glide(speed: Float): Float = FRICTION * (INFLEXION * speed / FRICTION).pow(GLIDE)

        /** The speed (dp a second) a list glides [dp] from. */
        internal fun speedFor(dp: Float): Float = FRICTION / INFLEXION * (dp / FRICTION).pow(1 / GLIDE)

        /**
         * A page at ([x], [y]) on a screen of [width] by [height] pixels and
         * [density]: [down] shows what's below, so the finger goes up. Null
         * for numbers that can't be a screen.
         */
        fun of(x: Float, y: Float, width: Float, height: Float, density: Float, down: Boolean): PageSwipe? {
            val sizes = listOf(width, height, density)
            if (!x.isFinite() || !y.isFinite() || sizes.any { !it.isFinite() || it <= 0f }) return null
            val page = PAGE_SHARE * height
            // From the edge the finger starts nearest to, as for Page Down; Page Up is its mirror image.
            val start = (if (down) y else height - y).coerceIn(START_FROM * height, START_TO * height)
            val room = start - END * height
            val way = (page - glide(SLOWEST) * density).coerceIn(room / 2, room)
            val speed = speedFor((page - way) / density).coerceIn(SLOWEST, FASTEST)
            val from = if (down) start else height - start
            return PageSwipe(
                x = x.coerceIn(SIDE * width, (1 - SIDE) * width),
                fromY = from,
                toY = if (down) from - way else from + way,
                endSpeed = speed * density / 1000,
            )
        }

        /** The helper's line for [of]'s page: `PG <x> <y> <width> <height> <density> <1 down, -1 up>`. */
        fun line(x: Float, y: Float, width: Float, height: Float, density: Float, down: Boolean): String =
            "PG $x $y $width $height $density ${if (down) 1 else -1}"

        /** `PG`'s arguments, or null for a line this can't take. */
        fun parse(rest: String): PageSwipe? {
            val parts = rest.split(' ')
            if (parts.size != 6) return null
            val n = parts.take(5).map { it.toFloatOrNull() ?: return null }
            val down = when (parts[5]) {
                "1" -> true
                "-1" -> false
                else -> return null
            }
            return of(n[0], n[1], n[2], n[3], n[4], down)
        }
    }
}
