// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * The PC's mouse on an Android 15 phone, a count at a time (#1225).
 *
 * Beside this PC, the PC follows the phone's pointer by counting: a count
 * moves it a fixed distance, measured when the mouse comes over. Android 16
 * lets the helper turn mouse acceleration off (`mouse_pointer_acceleration_enabled`);
 * Android 15 has no such switch, and speeds a mouse up with how fast it
 * moves, as its velocity tracker measures it over the reports the virtual
 * mouse sends. This follows that tracker report by report, the way Android
 * 15's input reader does (`VelocityControl`, `VelocityTracker`'s LSQ2), and
 * sends fewer counts as the pointer speeds up, so it goes as far as the PC
 * counted.
 */
internal class MouseBallistics(private val curve: Curve) {

    /** How much Android speeds a mouse up, against the same move at rest. */
    sealed interface Curve {
        /** The gain at [countsPerSecond], over the gain at rest. */
        fun gain(countsPerSecond: Float): Float
    }

    /**
     * `enable_new_mouse_pointer_ballistics` (on by default from Android 15):
     * AOSP's `AccelerationCurve`. Pointer speed scales every segment alike,
     * so over the gain at rest it drops out.
     */
    object NewCurve : Curve {
        // Up to this speed (mm a second), gain = base + reciprocal / speed.
        private val maxSpeed = floatArrayOf(32.002f, 52.83f, 119.124f, Float.POSITIVE_INFINITY)
        private val base = floatArrayOf(3.19f, 4.79f, 7.28f, 15.04f)
        private val reciprocal = floatArrayOf(0f, -51.254f, -182.737f, -1107.556f)

        override fun gain(countsPerSecond: Float): Float {
            // Android takes a mouse to count 800 to the inch.
            val mm = countsPerSecond / 800f * 25.4f
            if (!(mm > 0f)) return 1f
            val i = maxSpeed.indexOfFirst { mm <= it }
            return (base[i] + reciprocal[i] / mm) / base[0]
        }

        /** Pixels a count at rest at `pointer_speed` [speed] (-7 to 7). */
        fun atRest(speed: Int): Float = 0.064f * SENSITIVITY[speed.coerceIn(-7, 7) + 7] * base[0]

        private val SENSITIVITY = floatArrayOf(1f, 2f, 4f, 6f, 7f, 8f, 9f, 10f, 11f, 12f, 13f, 14f, 16f, 18f, 20f)
    }

    /**
     * The ballistics Android 14 and older use, still on Android 15 phones
     * that turned the new ones off: no speeding up below 500 pixels a
     * second, three times from 3000, on a straight line between.
     */
    class OldCurve(private val pixelsPerCount: Float) : Curve {
        override fun gain(countsPerSecond: Float): Float {
            val speed = countsPerSecond * pixelsPerCount
            return when {
                speed >= 3000f -> 3f
                speed > 500f -> 1f + (speed - 500f) / 2500f * 2f
                else -> 1f
            }
        }

        companion object {
            /** Pixels a count at rest at `pointer_speed` [speed] (-7 to 7). */
            fun atRest(speed: Int): Float = 2.0.pow(speed.coerceIn(-7, 7) / 4.0).toFloat()
        }
    }

    /** One report: the counts to send, and how far they move the pointer in counts at rest. */
    data class Report(val dx: Int, val dy: Int, val movedX: Float, val movedY: Float)

    private class Sample(val time: Long, val x: Float, val y: Float)

    /** The tracker's movements, oldest first, as Android keeps them. */
    private val samples = ArrayDeque<Sample>()
    private var rawX = 0f
    private var rawY = 0f

    /**
     * The next report towards ([wantX], [wantY]) counts at rest, sent at
     * [time] (ns, `System.nanoTime`): null when it would round to no
     * movement. The caller sends it and calls again with what's left.
     */
    fun next(time: Long, wantX: Float, wantY: Float): Report? {
        if (hypot(wantX, wantY) < 0.5f) return null
        // The share of the move to send, so the gain Android gives it makes up the rest.
        var k = 1f
        if (gainAfter(time, wantX, wantY) > 1f) {
            var lo = 0f
            var hi = 1f
            repeat(24) {
                val mid = (lo + hi) / 2f
                if (mid * gainAfter(time, mid * wantX, mid * wantY) < 1f) lo = mid else hi = mid
            }
            k = hi
        }
        var dx = (k * wantX).roundToInt()
        var dy = (k * wantY).roundToInt()
        val most = max(abs(dx), abs(dy))
        if (most > MAX_COUNTS) {
            dx = (dx.toFloat() * MAX_COUNTS / most).roundToInt()
            dy = (dy.toFloat() * MAX_COUNTS / most).roundToInt()
        }
        if (dx == 0 && dy == 0) return null
        val gain = gainAfter(time, dx.toFloat(), dy.toFloat())
        record(time, dx.toFloat(), dy.toFloat())
        return Report(dx, dy, dx * gain, dy * gain)
    }

    /** A report sent around this (positioning the pointer), still part of what Android tracks. */
    fun sent(time: Long, dx: Int, dy: Int) {
        if (dx != 0 || dy != 0) record(time, dx.toFloat(), dy.toFloat())
    }

    /** The gain Android gives a report of ([dx], [dy]) counts at [time], with it tracked. */
    private fun gainAfter(time: Long, dx: Float, dy: Float): Float {
        val after = tracked(time, rawX + dx, rawY + dy)
        val vx = velocity(after) { it.x } ?: return 1f
        val vy = velocity(after) { it.y } ?: return 1f
        return curve.gain(hypot(vx, vy))
    }

    private fun record(time: Long, dx: Float, dy: Float) {
        rawX += dx
        rawY += dy
        val after = tracked(time, rawX, rawY)
        samples.clear()
        samples.addAll(after)
    }

    /** The tracker's movements once one at [time] to ([x], [y]) is added. */
    private fun tracked(time: Long, x: Float, y: Float): List<Sample> {
        val last = samples.lastOrNull()
        // Still for too long: Android takes the pointer to have stopped.
        val kept = if (last == null || time - last.time > STOPPED_NS) mutableListOf() else samples.toMutableList()
        // A movement at the same time replaces the one before.
        if (kept.lastOrNull()?.time == time) kept.removeAt(kept.size - 1)
        kept.add(Sample(time, x, y))
        while (kept.size > HISTORY || time - kept.first().time > HORIZON_NS) kept.removeAt(0)
        return kept
    }

    companion object {
        /** A report moves at most this far each way. */
        const val MAX_COUNTS = 127

        // VelocityTracker: LSQ2 over 20 movements in the last 100 ms, cleared
        // after 40 ms still.
        private const val HISTORY = 20
        private const val HORIZON_NS = 100_000_000L
        private const val STOPPED_NS = 40_000_000L

        /**
         * Which ballistics an Android 15 phone uses, from how far a count at
         * rest moved its pointer ([measured] pixels) at `pointer_speed`
         * [speed]: null when it's neither (a maker's own), which leaves the
         * pointer to Android.
         */
        fun detect(measured: Float, speed: Int): Curve? {
            if (measured <= 0f) return null
            val off = { atRest: Float -> abs(ln(measured / atRest)) }
            val new = off(NewCurve.atRest(speed))
            val old = off(OldCurve.atRest(speed))
            return when {
                new <= old && new < CLOSE -> NewCurve
                old < new && old < CLOSE -> OldCurve(measured)
                else -> null
            }
        }

        /** Within 10% of what a curve gives at rest. */
        private val CLOSE = ln(1.1f)

        /**
         * The velocity LSQ2 gives at the newest movement, counts a second:
         * a line through two movements, a parabola through more. Null with
         * one (Android's gain at rest).
         */
        private inline fun velocity(samples: List<Sample>, position: (Sample) -> Float): Float? {
            if (samples.size < 2) return null
            val newest = samples.last().time
            if (samples.size == 2) {
                val (a, b) = samples
                return (position(b) - position(a)) / ((b.time - a.time) * SECONDS_PER_NANO)
            }
            var sxi = 0f
            var sxiyi = 0f
            var syi = 0f
            var sxi2 = 0f
            var sxi3 = 0f
            var sxi2yi = 0f
            var sxi4 = 0f
            for (s in samples) {
                val xi = -(newest - s.time) * SECONDS_PER_NANO
                val yi = position(s)
                val xi2 = xi * xi
                val xi3 = xi2 * xi
                sxi += xi
                sxi2 += xi2
                sxiyi += xi * yi
                sxi2yi += xi2 * yi
                syi += yi
                sxi3 += xi3
                sxi4 += xi3 * xi
            }
            val count = samples.size
            val sxx = sxi2 - sxi * sxi / count
            val sxy = sxiyi - sxi * syi / count
            val sxx2 = sxi3 - sxi * sxi2 / count
            val sx2y = sxi2yi - sxi2 * syi / count
            val sx2x2 = sxi4 - sxi2 * sxi2 / count
            val denominator = sxx * sx2x2 - sxx2 * sxx2
            if (denominator == 0f) return null
            return (sxy * sx2x2 - sx2y * sxx2) / denominator
        }

        private const val SECONDS_PER_NANO = 1e-9f
    }
}
