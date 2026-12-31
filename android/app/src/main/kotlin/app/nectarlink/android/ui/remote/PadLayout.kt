// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntSize
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Where each control lies, and the touches it takes, for a screen of [size] in pixels. The numbers
 * are dp on a usual phone, 873x393.
 *
 * Every place is measured from the hand's own side and the bottom edge, and the right half mirrors
 * the left, so thumbs find the controls on any screen. Above 600 dp the pad moves up to where a
 * tablet is held, in portrait too: from Android 16 a large screen may not turn.
 *
 * [scale] is the size the user picked. [cutouts] are the camera's places in pixels: the controls
 * move away from one that would cover them, touches still count up to the edge. [topInset] is what
 * a window's own bar takes at the top.
 *
 * [overPicture] is for the pad over the PC's picture. Back and Start then lie beside the bar at the
 * top, or under it where the shoulder buttons leave too little room, and Home at the bottom: their
 * usual places are the middle of the picture, where games put what one looks at.
 */
internal class PadLayout(
    private val size: IntSize,
    density: Float,
    scale: Float = 1f,
    cutouts: List<Rect> = emptyList(),
    topInset: Float = 0f,
    overPicture: Boolean = false,
) {
    /** One dp, in pixels. */
    val dp = density

    /** One dp of the usual phone, on this screen and at this size, in pixels. */
    val u: Float

    val stickRadius: Float
    val leftStick: Offset
    val rightStick: Offset

    /** How far a tap on a stick may stray. */
    val tapSlop = 14f * dp

    val dpad: Offset
    val dpadRadius: Float
    val dpadWell: Float
    private val dpadReach: Float

    val face: Offset
    val faceSpread: Float
    val faceRadius: Float
    val faceWell: Float
    private val faceReach: Float

    /** A finger that landed on A B X Y keeps to them this far out. */
    private val faceHold: Float

    /** What LT and LB lie in, and RT and RB. */
    val leftTray: Rect
    val rightTray: Rect
    val lt: Rect
    val lb: Rect
    val rt: Rect
    val rb: Rect
    private val shoulderTouch: Rect
    private val split: Float
    private val stillAbove: Float

    val back: Offset
    val guide: Offset
    val start: Offset
    val smallRadius: Float
    private val smallReach: Float

    /** Over the picture: where the bar starts, [BAR_HEIGHT] dp high, and what's said in words under it. */
    val barTop: Float
    val wordsTop: Float

    /** How far in from each side the controls are moved, for a cut-out. */
    private val aside: Float

    /** How far the trigger's finger slides down for a full press, when it can be pressed partway. */
    val triggerTravel: Float

    init {
        val w = size.width / dp
        val h = size.height / dp
        val bar = topInset / dp
        val usual = min(h / 393f, w / 760f).coerceIn(0.9f, 1.1f) * scale.coerceIn(SIZES.first(), SIZES.last())
        // The sticks' height, which everything else follows, and the shoulder buttons' top.
        fun height(unit: Float) = h - max(168f * unit, if (h > 600f) h * 0.38f else 0f)
        fun shoulders(unit: Float) = max(bar + 12f, height(unit) - 213f * unit)
        fun beside(unit: Float) = cutouts.maxOfOrNull {
            roomFor(it, unit, w, shoulders(unit), height(unit))
        } ?: 0f
        // A camera in the middle of the top edge: the bar over the picture goes under it.
        val camera = cutouts.filter { !it.isEmpty && it.top <= 0f && abs(it.center.x - size.width / 2f) < 160f * dp }
            .maxOfOrNull { it.bottom / dp } ?: 0f
        val barMiddle = max(bar, camera) + 8f + BAR_HEIGHT / 2f
        val barHalf = 2f * BAR_HEIGHT
        // Whether the shoulder buttons, and the touches just above them, are clear of the bar's row.
        fun low(unit: Float) = shoulders(unit) > barMiddle + 50f
        // Where that leaves less room than the pad needs (split screen, a deep cut-out on a small
        // phone) all of it shrinks rather than overlaps.
        var unit = usual
        // A smaller pad's sticks lie nearer the side, so it's asked again: each time changes less.
        repeat(6) {
            val aside = beside(unit)
            // Over the picture it only ever shrinks: a camera in the corner misses a smaller pad's
            // shoulder buttons, which would let it grow back into them.
            unit = min(if (overPicture) unit else usual, min((w - 2f * aside) / 608f, (h - bar - 20f) / 300f))
            if (overPicture) {
                // Home lies between the d-pad and the right stick there, and the bar between LB and RB.
                unit = min(unit, (w / 2f - aside - 24f) / 298f)
                if (!low(unit)) unit = min(unit, (w / 2f - aside - barHalf - 28f) / 210f)
            }
            unit = unit.coerceAtLeast(0f)
        }
        u = unit * dp
        aside = beside(unit)
        val cy = height(unit)
        val top = shoulders(unit)
        val trayHeight = 56f * unit

        fun fromLeft(x: Float, y: Float) = Offset((aside + x) * dp, y * dp)
        fun mirrored(p: Offset) = Offset(size.width - p.x, p.y)
        fun mirrored(r: Rect) = Rect(size.width - r.right, r.top, size.width - r.left, r.bottom)

        stickRadius = 60f * u
        leftStick = fromLeft(112f * unit, cy)
        face = mirrored(leftStick)
        dpad = fromLeft(236f * unit, cy + 84f * unit)
        rightStick = mirrored(dpad)
        dpadRadius = 50f * u
        dpadWell = 62f * u
        dpadReach = 76f * u
        faceSpread = 46f * u
        faceRadius = 28f * u
        faceWell = 33.5f * u
        faceReach = 88f * u
        faceHold = 110f * u

        val margin = 5f * u
        leftTray = Rect(fromLeft(16f, top), fromLeft(16f + 210f * unit, top + trayHeight))
        lt = Rect(leftTray.left + margin, leftTray.top + margin, leftTray.left + margin + 100f * u, leftTray.bottom - margin)
        lb = Rect(lt.right + 6f * u, lt.top, lt.right + 100f * u, lt.bottom)
        rightTray = mirrored(leftTray)
        rt = mirrored(lt)
        rb = mirrored(lb)
        split = lt.right + 3f * u
        // At the top of the screen up to its edge, lower down only a little above them.
        val touchTop = if (top <= bar + 60f) 0f else leftTray.top - 24f * dp
        shoulderTouch = Rect(0f, touchTop, leftTray.right + 12f * dp, leftTray.bottom + 8f * dp)
        stillAbove = leftTray.bottom + 20f * dp

        barTop = (barMiddle - BAR_HEIGHT / 2f) * dp
        if (overPicture) {
            val room = if (low(unit)) w - 32f else w - 2f * shoulderTouch.right / dp
            // The bar's four buttons, and one of these on each side.
            val besideBar = room >= 2f * (barHalf + 58f)
            back = Offset(size.width / 2f - (if (besideBar) 124f else 32f) * dp, (if (besideBar) barMiddle else barMiddle + 54f) * dp)
            guide = Offset(size.width / 2f, size.height - 34f * dp)
            smallRadius = 20f * dp
            smallReach = 25f * dp
            wordsTop = (barMiddle + if (besideBar) 60f else 82f) * dp
        } else {
            back = Offset(min(size.width / 2f - 60f * u, (aside + 300f * unit) * dp), (cy - 75f * unit) * dp)
            guide = Offset(size.width / 2f, back.y)
            smallRadius = 22f * u
            // Never under 48 dp across, but no further than halfway to the next one.
            smallReach = min(max(24f * dp, 28f * u), 30f * u)
            wordsTop = guide.y
        }
        start = mirrored(back)

        triggerTravel = 48f * u
    }

    /** The width free for what lies along the top edge, in pixels: between the shoulder buttons where they're up there. */
    val freeAtTop: Float =
        max(0f, size.width - if (shoulderTouch.top <= topInset + 56f * dp) 2f * shoulderTouch.right + 8f * dp else 32f * dp)

    /**
     * How far in, in dp, the controls of a pad with this [unit] move for [cutout], on a screen [w]
     * dp wide whose shoulder buttons start at [top] and whose sticks lie at [cy]. A shallow one
     * misses everything; a deeper one would cover LT or RT in the corner, B on the right, or else
     * the stick. Both sides move, so the hands stay alike and turning the phone changes nothing.
     */
    private fun roomFor(cutout: Rect, unit: Float, w: Float, top: Float, cy: Float): Float {
        if (cutout.isEmpty) return 0f
        val fromRight = size.width - cutout.left < cutout.right
        val deep = (if (fromRight) size.width - cutout.left else cutout.right) / dp
        // At the top or the bottom edge, away from the sides: no control lies there.
        if (deep > w / 4f) return 0f
        fun meets(from: Float, to: Float) = cutout.top / dp < to && cutout.bottom / dp > from
        val free = when {
            meets(top, top + 56f * unit) -> 12f
            fromRight && meets(cy - 34f * unit, cy + 34f * unit) -> 32f * unit - 2f
            else -> 52f * unit - 2f
        }
        return max(0f, deep - free)
    }

    /** A B X Y, in the Xbox places: Y up, A down, X left, B right. */
    val faces = listOf(
        PadSnapshot.Y to Offset(face.x, face.y - faceSpread),
        PadSnapshot.A to Offset(face.x, face.y + faceSpread),
        PadSnapshot.X to Offset(face.x - faceSpread, face.y),
        PadSnapshot.B to Offset(face.x + faceSpread, face.y),
    )

    /** What a finger landing at [p] takes: a near miss is that button or nothing, never a stick. */
    fun controlAt(p: Offset): PadControl? {
        val onLeft = p.x < size.width / 2f
        // As far in from its own side, so both halves are asked the same.
        val x = if (onLeft) p.x else size.width - p.x
        return when {
            p.y in shoulderTouch.top..shoulderTouch.bottom && x <= shoulderTouch.right -> when {
                x < split -> if (onLeft) PadControl.LeftTrigger else PadControl.RightTrigger
                else -> PadControl.Button(if (onLeft) PadSnapshot.LB else PadSnapshot.RB)
            }
            (p - back).getDistance() <= smallReach -> PadControl.Button(PadSnapshot.BACK)
            (p - guide).getDistance() <= smallReach -> PadControl.Button(PadSnapshot.GUIDE)
            (p - start).getDistance() <= smallReach -> PadControl.Button(PadSnapshot.START)
            (p - dpad).getDistance() <= dpadReach -> PadControl.Dpad
            (p - face).getDistance() <= faceReach -> PadControl.Faces
            p.y < stillAbove -> null
            p.x > back.x && p.x < start.x && p.y < back.y + 28f * u -> null
            onLeft -> PadControl.LeftStick
            else -> PadControl.RightStick
        }
    }

    /** How far a finger on A B X Y goes before it slides rather than presses. */
    val faceSlop = 8f * u

    /**
     * The keys a finger on A B X Y holds at [p], or 0 once it slid off them. A landing is one key, the
     * nearest. One that [slid] holds each key it is close to, so from X to A there's a stretch with
     * both (run and jump). The keys lie so that this is never three, nor two opposite ones.
     */
    fun facesAt(p: Offset, slid: Boolean): Int {
        if ((p - face).getDistance() > faceHold) return 0
        var held = 0
        var nearest = 0
        var least = Float.MAX_VALUE
        for ((bit, center) in faces) {
            val away = (center - p).getDistance()
            if (away <= 44f * u) held = held or bit
            if (away < least) {
                least = away
                nearest = bit
            }
        }
        return if (slid && held != 0) held else nearest
    }

    /** The d-pad's buttons for a finger that landed on it and is now at [p], however far that is. */
    fun dpadAt(p: Offset): Int = GamepadMath.dpad(p.x - dpad.x, p.y - dpad.y, dpadRadius * 0.25f)

    /**
     * A stick whose finger landed at [from] and is now at [at]. All the way takes [stickRadius], or
     * less towards an edge that is nearer, so it can always be pushed all the way.
     */
    fun stickAt(from: Offset, at: Offset): Pair<Int, Int> {
        fun room(toEdge: Float) = (toEdge - 6f * dp).coerceIn(min(12f * dp, stickRadius), stickRadius)
        if (stickRadius <= 0f) return 0 to 0
        val dx = at.x - from.x
        val dy = at.y - from.y
        return GamepadMath.stick(
            dx / room(if (dx < 0f) from.x else size.width - from.x),
            dy / room(if (dy < 0f) from.y else size.height - from.y),
            1f,
        )
    }

    companion object {
        /** The sizes the user can pick: small, medium and large. */
        val SIZES = listOf(0.9f, 1f, 1.1f)

        /** The bar over the picture: 48 dp high, and so is each of its buttons, both ways. */
        const val BAR_HEIGHT = 48f
    }
}

/** What a finger can take hold of. */
internal sealed interface PadControl {
    data class Button(val bit: Int) : PadControl
    data object LeftTrigger : PadControl
    data object RightTrigger : PadControl
    data object Dpad : PadControl
    data object Faces : PadControl
    data object LeftStick : PadControl
    data object RightStick : PadControl
}
