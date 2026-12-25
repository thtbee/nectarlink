// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

/** Which edge of the screen faces the PC, as the core names it. */
internal enum class FacingEdge(val wire: String) {
    LEFT("left"),
    RIGHT("right"),
    TOP("top"),
    /** The phone sits above the PC (#1450). */
    BOTTOM("bottom");

    /** Whether it runs from left to right. */
    val level: Boolean get() = this == TOP || this == BOTTOM

    /** Whether it's where the pixels are counted from. */
    val first: Boolean get() = this == LEFT || this == TOP

    /** How far the screen goes across this edge, and along it. */
    fun across(width: Int, height: Int): Int = if (level) height else width
    fun along(width: Int, height: Int): Int = if (level) width else height

    /** A pointer's place ([x], [y]) as this edge has it, across and along, and the other way round for a move. */
    fun turn(x: Float, y: Float): Pair<Float, Float> = if (level) y to x else x to y
    fun turn(across: Int, along: Int): Pair<Int, Int> = if (level) along to across else across to along

    companion object {
        fun parse(wire: String): FacingEdge? = entries.firstOrNull { it.wire == wire }
    }
}

/**
 * Where the PC's mouse comes in on the phone (#107), as counts for the
 * virtual mouse: Android only takes relative moves from it, so the pointer
 * is first pushed into the corner of the edge facing the PC (where it can't
 * go any further, so where it ends up is known), then moved along that edge
 * to the height the PC's mouse left at, and checked there.
 *
 * All as for an edge at the left or right: for the top or bottom one,
 * [FacingEdge] turns the screen, with its columns for rows.
 */
internal object PointerEntry {
    /**
     * The least a count can move the pointer: `pointer_speed` -7 with
     * acceleration off, 2^(-7/4). Used before the phone's own is known.
     */
    const val LEAST_SCALE = 0.29f

    /** Room kept on a push into a corner, so a slightly smaller count than reckoned still gets there. */
    private const val SPARE = 1.25f

    /** Counts to cross [pixels] for certain, at [scale] pixels a count (or the least, when unknown). */
    fun countsAcross(pixels: Int, scale: Float?): Int {
        val perCount = scale?.takeIf { it > 0f } ?: LEAST_SCALE
        return ceil(pixels.coerceAtLeast(1) / perCount * SPARE).toInt() + 4
    }

    /** The height (pixels down from the top) the PC's mouse came in at, [y] of the way down. */
    fun targetY(y: Float, height: Int): Float = y.coerceIn(0f, 1f) * (height - 1).coerceAtLeast(0)

    /** The column of the edge facing the PC. */
    fun edgeX(left: Boolean, width: Int): Float = if (left) 0f else (width - 1).coerceAtLeast(0).toFloat()

    /** Whether the corner to start from is the top one: whichever is nearer [targetY]. */
    fun fromTop(targetY: Float, height: Int): Boolean = targetY <= (height - 1) / 2f

    /** A move that leaves the pointer in the corner of the edge facing the PC, top or bottom. */
    fun toCorner(left: Boolean, top: Boolean, width: Int, height: Int, scale: Float?): Pair<Int, Int> {
        val dx = countsAcross(width, scale)
        val dy = countsAcross(height, scale)
        return (if (left) -dx else dx) to (if (top) -dy else dy)
    }

    /** The corner's height: the top row or the bottom one. */
    fun cornerY(top: Boolean, height: Int): Float = if (top) 0f else (height - 1).coerceAtLeast(0).toFloat()

    /**
     * Counts for the scale probe from that corner: away from it along the
     * edge, few enough that even the fastest pointer stays on the screen.
     */
    fun probeCounts(top: Boolean, height: Int): Int {
        val counts = ((height - 1) / (4f * MOST_SCALE)).toInt().coerceIn(10, 100)
        return if (top) counts else -counts
    }

    /** The most a count at rest moves the pointer: `pointer_speed` 7, 2^(7/4). */
    private const val MOST_SCALE = 3.37f

    /**
     * Pixels a count moved the pointer, from where it was [before] and
     * [after] a probe of [counts] along the edge; null when it didn't move
     * that way (the phone isn't taking the virtual mouse's moves).
     */
    fun scaleFrom(before: Float, after: Float, counts: Int): Float? {
        if (counts == 0) return null
        val scale = (after - before) / counts
        return scale.takeIf { it.isFinite() && it > 0.05f }
    }

    /** Counts that move the pointer from [from] to [to], at [scale] pixels a count. */
    fun countsTo(from: Float, to: Float, scale: Float): Int =
        if (scale > 0f) ((to - from) / scale).roundToInt() else 0

    /**
     * What's still needed to put a pointer seen at ([x], [y]) on the edge at
     * [targetY]: a push back onto the edge if it's off it, and the counts
     * that close the gap along it. (0, 0) when it's there, within a count.
     */
    fun correction(x: Float, y: Float, left: Boolean, width: Int, targetY: Float, scale: Float): Pair<Int, Int> {
        val offEdge = abs(x - edgeX(left, width)) > 1f
        val dx = if (offEdge) (if (left) -1 else 1) * countsAcross(width, scale) else 0
        val dy = if (abs(targetY - y) >= scale) countsTo(y, targetY, scale) else 0
        return dx to dy
    }
}

/**
 * Keeps the virtual mouse's reports from coming faster than Android reads
 * them. A burst of reports written at once fills the kernel's queue for the
 * device (64 events, three or four a report), and when it overflows the
 * queue drops everything still unread and Android drops the rest of that
 * report: the pointer then goes a fraction of the way the PC counted, and
 * the PC loses track of it (#107). Up to [burst] reports go at once, then
 * the next waits until [pauseNs] after the first.
 */
internal class ReportPacer(private val burst: Int = 8, private val pauseNs: Long = 2_000_000L) {
    private var start = 0L
    private var count = 0

    /** Nanoseconds to wait at [now] before writing the next report. */
    fun delayFor(now: Long): Long =
        if (count >= burst && now - start < pauseNs) start + pauseNs - now else 0L

    /** A report was written at [now]. */
    fun wrote(now: Long) {
        if (count == 0 || now - start >= pauseNs) {
            start = now
            count = 0
        }
        count++
    }
}
