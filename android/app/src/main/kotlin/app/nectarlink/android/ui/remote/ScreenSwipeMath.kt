// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.sign

/** What a three-finger touch on the PC's picture turns out to be. */
enum class ThreeFingerKind { Undecided, Sideways, Other }

/**
 * The pure parts of swiping between the PC's screens in the viewer: when three
 * fingers count, which way they go, when a swipe switches, and how the pages
 * move. Offsets are in pixels; a negative offset (fingers moving left) brings
 * in the next screen, as swiping through pages does.
 */
object ScreenSwipeMath {
    /** The third finger has to land this soon after the first. */
    const val THIRD_FINGER_WINDOW_MS = 250L

    /** The fingers move this many touch slops before the direction is read. */
    const val LOCK_SLOPS = 2f

    /** Sideways only when the move is this many times wider than tall. */
    const val SIDEWAYS_RATIO = 2f

    /** Travel past this share of the picture's width switches. */
    const val COMMIT_FRACTION = 0.25f

    /** A flick this fast (dp/s), over at least [FLICK_MIN_TRAVEL_DP], switches too. */
    const val FLICK_DP_PER_S = 500f
    const val FLICK_MIN_TRAVEL_DP = 48f

    /** The picture shrinks to [MIN_SCALE] over this share of the width. */
    const val SCALE_RAMP_FRACTION = 0.3f
    const val MIN_SCALE = 0.94f

    /** Corner radius (dp) at full shrink, and the gap (dp) between two pages. */
    const val CORNER_DP = 16f
    const val GAP_DP = 16f

    /** Past the first and last screen: how much the picture gives, and at most how far. */
    const val RUBBER_RESISTANCE = 0.3f
    const val RUBBER_MAX_FRACTION = 0.15f

    /** Quick swipes in a row send one switch, for where they end. */
    const val SWITCH_DEBOUNCE_MS = 180L

    /** The settle spring. */
    const val SPRING_DAMPING = 0.9f
    const val SPRING_STIFFNESS = 700f

    /** Waiting for the new screen: the ring shows only after this. */
    const val RING_DELAY_MS = 600L

    /** The new screen's picture fades in over the card. */
    const val FADE_IN_MS = 200
    const val REDUCED_FADE_IN_MS = 150

    /** A picture whose real shape differs from the card's grows to it. */
    const val BOUNDS_MS = 300

    /** The pill: in, out, how long it stays after the picture arrives, and the tip. */
    const val PILL_IN_MS = 150
    const val PILL_OUT_MS = 220
    const val PILL_HOLD_MS = 1_500L
    const val HINT_MS = 4_000L

    /** The pill's shape for one screen: 8 dp high, at most this wide and at least that. */
    const val SHAPE_HEIGHT_DP = 8f
    const val SHAPE_MIN_DP = 6f
    const val SHAPE_MAX_DP = 16f

    /** Packets from before the switch are dropped for at most this long. */
    const val STALE_GATE_MS = 3_000L

    /**
     * Whether a third finger starts a three-finger touch: it landed soon after
     * the first, the two fingers hadn't started scrolling or zooming, and no
     * one-finger drag on the PC was under way.
     */
    fun thirdFingerCounts(elapsedMs: Long, twoFingerUndecided: Boolean, dragStarted: Boolean): Boolean =
        elapsedMs in 0..THIRD_FINGER_WINDOW_MS && twoFingerUndecided && !dragStarted

    /** Reads which way three fingers went, once they've moved [LOCK_SLOPS] touch slops. */
    fun lock(dx: Float, dy: Float, touchSlop: Float): ThreeFingerKind {
        val limit = LOCK_SLOPS * touchSlop
        if (dx * dx + dy * dy <= limit * limit) return ThreeFingerKind.Undecided
        return if (abs(dx) > SIDEWAYS_RATIO * abs(dy)) ThreeFingerKind.Sideways else ThreeFingerKind.Other
    }

    /** +1 for the next screen (offset to the left), -1 for the one before, 0 at rest. */
    fun direction(offset: Float): Int = -offset.sign.toInt()

    /** The screen [direction] leads to from [index], or null past the ends. */
    fun target(index: Int, direction: Int, count: Int): Int? {
        if (direction == 0) return null
        val next = index + direction
        return next.takeIf { it in 0 until count }
    }

    /** Past the first or last screen, the picture gives a little and stops. */
    fun rubberBand(raw: Float, width: Float): Float {
        val max = width.coerceAtLeast(1f) * RUBBER_MAX_FRACTION
        return raw.sign * max * (1f - exp(-abs(raw) * RUBBER_RESISTANCE / max))
    }

    /** Where the picture is for [raw] finger travel from [index] of [count] screens. */
    fun dragOffset(raw: Float, width: Float, index: Int, count: Int): Float =
        if (target(index, direction(raw), count) != null) raw else rubberBand(raw, width)

    /** Whether letting go here would switch, by distance alone. */
    fun crossed(offset: Float, width: Float, index: Int, count: Int): Boolean =
        target(index, direction(offset), count) != null && abs(offset) >= width * COMMIT_FRACTION

    /**
     * What letting go does: +1 or -1 switches that way, 0 springs back. A
     * quarter of the width switches, and so does a quick flick; a flick back
     * the other way cancels.
     */
    fun commit(
        offset: Float,
        velocityPxPerS: Float,
        width: Float,
        density: Float,
        index: Int,
        count: Int,
    ): Int {
        val dir = direction(offset)
        if (target(index, dir, count) == null) return 0
        val flickSpeed = FLICK_DP_PER_S * density
        val flickBack = abs(velocityPxPerS) > flickSpeed && velocityPxPerS.sign != offset.sign
        if (flickBack) return 0
        if (abs(offset) >= width * COMMIT_FRACTION) return dir
        val flick = abs(velocityPxPerS) > flickSpeed && abs(offset) >= FLICK_MIN_TRAVEL_DP * density
        return if (flick) dir else 0
    }

    /** How far a page is between at rest (0) and fully shrunk (1). */
    fun progress(distance: Float, width: Float): Float =
        (abs(distance) / (width.coerceAtLeast(1f) * SCALE_RAMP_FRACTION)).coerceIn(0f, 1f)

    fun scale(progress: Float): Float = 1f - (1f - MIN_SCALE) * progress.coerceIn(0f, 1f)

    /**
     * How far the pages are from resting, for their shrink: the nearer of the
     * two places they come to rest, so a switch doesn't make them jump.
     */
    fun restDistance(offset: Float, anchorWidth: Float, neighbourWidth: Float?, gap: Float): Float {
        val o = abs(offset)
        if (neighbourWidth == null) return o
        val apart = (anchorWidth + neighbourWidth) / 2f + gap
        return minOf(o, abs(apart - o))
    }

    /** From one page's centre to the next one's, both at [scale], [gap] apart. */
    fun spacing(anchorWidth: Float, neighbourWidth: Float, scale: Float, gap: Float): Float =
        (anchorWidth + neighbourWidth) * scale / 2f + gap

    /** The pill's shape for a screen of [width] by [height], in dp. */
    fun shapeWidthDp(width: Int, height: Int): Float {
        if (width <= 0 || height <= 0) return SHAPE_HEIGHT_DP * 16f / 9f
        return (SHAPE_HEIGHT_DP * width / height).coerceIn(SHAPE_MIN_DP, SHAPE_MAX_DP)
    }

    /**
     * The screen being shown: the one asked for, or the PC's main screen when
     * none was (it isn't always first), or else the first.
     */
    fun <T> currentIndex(screens: List<T>, display: Int?, id: (T) -> Int, primary: (T) -> Boolean): Int {
        val index = if (display == null) {
            screens.indexOfFirst(primary)
        } else {
            screens.indexOfFirst { id(it) == display }
        }
        return index.coerceAtLeast(0)
    }

    /**
     * The screen to ask the PC for once swipes have settled for
     * [SWITCH_DEBOUNCE_MS], or null when it already streams that one (1, 2
     * and back to 1 asks for nothing).
     */
    fun switchRequest(shown: Int, streaming: Int): Int? = shown.takeIf { it != streaming }

    /**
     * Whether a packet from the stream can go to the decoder while a switch
     * waits for its new screen: only from a format the PC sent after the
     * switch was asked for ([since] is how many it had sent then, -1 for no
     * switch), or after [STALE_GATE_MS] in case the PC didn't send one.
     *
     * Only the last switch counts. The PC stops a capture as soon as the next
     * one is asked for, often before it sent any format, so waiting past an
     * earlier switch's format could mean waiting for one that never comes.
     *
     * A PC that says which screen a format shows ([packetDisplay]) is taken
     * at its word: only the screen switched to ([wanted]) passes. Counting
     * formats alone let through a screen swiped past, when its format came
     * just after the next switch was asked for (#826).
     */
    fun freshPacket(
        configSeq: Long,
        since: Long,
        waitedMs: Long,
        packetDisplay: Int? = null,
        wanted: Int? = null,
    ): Boolean = when {
        since < 0 || waitedMs >= STALE_GATE_MS -> true
        packetDisplay != null && wanted != null -> packetDisplay == wanted
        else -> configSeq > since
    }
}

/**
 * One touch's press on the PC. The touch reaches the PC only while no switch
 * to another screen is under way ([switching]): a touch that starts during
 * one sends nothing, and one under way when a switch starts lets go of its
 * press ([cut]) and sends nothing more, even after the new screen shows.
 * [onDown] and [onUp] send the press and its release.
 */
internal class PcPress(
    private val switching: () -> Boolean,
    private val onDown: () -> Unit,
    private val onUp: () -> Unit,
) {
    private var live = !switching()
    private var released = false

    /** The press went to the PC. */
    var down = false
        private set

    /** The PC holds the press now. */
    val held: Boolean get() = down && !released

    /** Whether the touch may still send to the PC. */
    fun live(): Boolean {
        if (live && switching()) cut()
        return live
    }

    /** Sends the press, once, while the touch is live. */
    fun press() {
        if (down || !live()) return
        down = true
        onDown()
    }

    /** Lets go of the press, once, if the PC holds it. */
    fun release() {
        if (!held) return
        released = true
        onUp()
    }

    /** A switch took the picture away: let go, and send nothing more. */
    fun cut() {
        live = false
        release()
    }
}
