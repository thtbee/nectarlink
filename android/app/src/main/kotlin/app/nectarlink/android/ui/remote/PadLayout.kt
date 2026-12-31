// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntSize
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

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
 *
 * [arrangement] is what somebody moved, resized or hid. Those parts have a [spot]; all the places
 * below are the usual ones, and a part without a spot is there, drawn and touched as ever.
 */
internal class PadLayout(
    private val size: IntSize,
    density: Float,
    scale: Float = 1f,
    private val cutouts: List<Rect> = emptyList(),
    private val topInset: Float = 0f,
    overPicture: Boolean = false,
    val arrangement: PadArrangement = PadArrangement.USUAL,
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

    /** What a moved part's height is counted from: the bottom edge, or on a tablet as far under the hands as on a phone. */
    private val ground: Float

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

        ground = (cy + 168f * unit) * dp
        triggerTravel = 48f * u
    }

    /** The width free for what lies along the top edge, in pixels: between the shoulder buttons where they're up there. */
    val freeAtTop: Float =
        max(0f, size.width - if (shoulderTouch.top <= topInset + 56f * dp) 2f * shoulderTouch.right + 8f * dp else 32f * dp)

    /**
     * How far in, in dp, the controls of a pad with this [unit] move for [cutout], on a screen [w]
     * dp wide whose shoulder buttons start at [top] and whose sticks lie at [cy]. A shallow one
     * misses everything; a deeper one would cover LT or RT in the corner, B on the right, or else
     * the stick. Both sides move, so the hands stay alike. Turning the phone round changes nothing
     * with a shallow one; a deep one beside B takes up to 20 dp more than beside the stick.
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

    // ---- Parts somebody moved, resized or hid ----

    /** Where a changed part is on this screen, how big against its usual size, and whether it's hidden. */
    class Spot(val center: Offset, val scale: Float, val hidden: Boolean)

    /** A disc ([round], [halfWidth] is its radius) or a box around [center]. */
    private class Shape(val center: Offset, val halfWidth: Float, val halfHeight: Float, val round: Boolean) {
        /** How far [p] is outside, below 0 inside. */
        fun distance(p: Offset): Float {
            if (round) return (p - center).getDistance() - halfWidth
            val dx = abs(p.x - center.x) - halfWidth
            val dy = abs(p.y - center.y) - halfHeight
            return if (dx <= 0f && dy <= 0f) max(dx, dy) else hypot(max(dx, 0f), max(dy, 0f))
        }

        /** The free pixels to [other], below 0 when they overlap. */
        fun gap(other: Shape): Float = when {
            other.round -> distance(other.center) - other.halfWidth
            round -> other.gap(this)
            else -> max(
                abs(center.x - other.center.x) - halfWidth - other.halfWidth,
                abs(center.y - other.center.y) - halfHeight - other.halfHeight,
            )
        }

        fun rect() = Rect(center.x - halfWidth, center.y - halfHeight, center.x + halfWidth, center.y + halfHeight)
    }

    private fun shape(rect: Rect) = Shape(rect.center, rect.width / 2f, rect.height / 2f, round = false)
    private fun disc(center: Offset, radius: Float) = Shape(center, radius, radius, round = true)

    /** The middle of [part] where it usually is. */
    fun home(part: PadPart): Offset = when (part) {
        PadPart.LT -> lt.center
        PadPart.LB -> lb.center
        PadPart.RB -> rb.center
        PadPart.RT -> rt.center
        PadPart.BACK -> back
        PadPart.GUIDE -> guide
        PadPart.START -> start
        PadPart.DPAD -> dpad
        PadPart.FACES -> face
        PadPart.LEFT_STICK -> leftStick
        PadPart.RIGHT_STICK -> rightStick
    }

    private fun isShoulder(part: PadPart) = part <= PadPart.RT
    private fun isSmall(part: PadPart) = part in PadPart.BACK..PadPart.START
    private fun isStick(part: PadPart) = part >= PadPart.LEFT_STICK

    /** What's drawn of [part] at [center]. */
    private fun drawn(part: PadPart, center: Offset, scale: Float): Shape = when {
        isShoulder(part) -> Shape(center, (lt.width / 2f + 5f * u) * scale, (lt.height / 2f + 5f * u) * scale, round = false)
        isSmall(part) -> disc(center, smallRadius * scale)
        part == PadPart.DPAD -> disc(center, dpadWell * scale)
        part == PadPart.FACES -> disc(center, (faceSpread + faceWell) * scale)
        else -> disc(center, stickRadius * scale)
    }

    /**
     * What of [part] is its alone, and no other part's may lie on: a button's 48 dp or more, the whole
     * of the d-pad's and A B X Y's keys, and the inner half of a stick, whose thumb lands on it from
     * anywhere around.
     */
    private fun core(part: PadPart, center: Offset, scale: Float): Shape = when {
        isShoulder(part) -> Shape(center, max(lt.width / 2f * scale, 24f * dp), max(lt.height / 2f * scale, 24f * dp), round = false)
        isSmall(part) -> disc(center, max(smallRadius * scale, 24f * dp))
        part == PadPart.DPAD -> disc(center, max(dpadRadius * scale, 24f * dp))
        part == PadPart.FACES -> disc(center, (faceSpread + faceRadius) * scale)
        else -> disc(center, max(stickRadius * 0.5f * scale, 24f * dp))
    }

    /** Where a landing still counts for [part] when nothing nearer claims it. */
    private fun reach(part: PadPart, center: Offset, scale: Float): Shape = when {
        isShoulder(part) -> {
            val core = core(part, center, scale).rect()
            // Up to an edge of the screen that's near, as the usual ones have it.
            fun near(gap: Float) = if (gap <= 24f * dp) gap else 8f * dp
            shape(Rect(core.left - near(core.left), core.top - near(core.top), core.right + near(size.width - core.right), core.bottom + 8f * dp))
        }
        isSmall(part) -> disc(center, max(smallReach * scale, 24f * dp))
        part == PadPart.DPAD -> disc(center, max(dpadReach * scale, 24f * dp))
        part == PadPart.FACES -> disc(center, faceReach * scale)
        else -> disc(center, max(stickRadius * scale, 24f * dp))
    }

    /** What the bar at the top takes, or the PC's name: no part can be put there. */
    private val taken: Rect = run {
        val half = max(2f * BAR_HEIGHT * dp, if (overPicture) 0f else min(freeAtTop, 220f * dp) / 2f)
        Rect(size.width / 2f - half, 0f, size.width / 2f + half, barTop + BAR_HEIGHT * dp)
    }

    /** [size] percent as a scale here: A B X Y never get keys under 48 dp, or under their usual size where that's less. */
    private fun scaleOf(part: PadPart, size: Int): Float {
        val least = if (part == PadPart.FACES && faceRadius > 0f) min(1f, 24f * dp / faceRadius) else 0f
        return max(size / 100f, least)
    }

    /** [center] moved in so that all of [part] is on the screen. */
    private fun onScreen(part: PadPart, center: Offset, scale: Float): Offset {
        val shape = drawn(part, center, scale)
        fun within(at: Float, half: Float, from: Float, to: Float) =
            if (to - from <= 2f * half) (from + to) / 2f else at.coerceIn(from + half, to - half)
        val margin = 2f * dp
        return Offset(
            within(center.x, shape.halfWidth, margin, size.width - margin),
            within(center.y, shape.halfHeight, topInset + margin, size.height - margin),
        )
    }

    /**
     * The place nearest to [wanted] where [part] can be: on the screen, not under the camera or the bar,
     * and with its core clear of all [others]. [slack] pixels of overlap are let pass, for places that
     * were rounded when they were saved. Null when there's no room.
     */
    private fun settle(part: PadPart, wanted: Offset, scale: Float, others: List<Shape>, slack: Float): Offset? {
        fun fits(at: Offset): Boolean {
            val all = drawn(part, at, scale)
            val core = core(part, at, scale)
            return cutouts.none { !it.isEmpty && all.gap(shape(it)) < -slack } &&
                all.gap(shape(taken)) >= -slack &&
                others.none { core.gap(it) < -slack }
        }
        val first = onScreen(part, wanted, scale)
        if (fits(first)) return first
        val step = 4f * dp
        val furthest = hypot(size.width.toFloat(), size.height.toFloat())
        var away = step
        while (away <= furthest) {
            var best: Offset? = null
            var least = Float.MAX_VALUE
            for (turn in 0 until 24) {
                val angle = turn * PI.toFloat() / 12f
                val at = onScreen(part, wanted + Offset(cos(angle), sin(angle)) * away, scale)
                val distance = (at - wanted).getDistance()
                if (distance < least && fits(at)) {
                    best = at
                    least = distance
                }
            }
            if (best != null) return best
            away += step
        }
        return null
    }

    private fun at(place: PadPlace): Offset {
        val x = when (place.from) {
            PadEdge.LEFT -> aside * dp + place.x * u
            PadEdge.MIDDLE -> size.width / 2f + place.x * u
            PadEdge.RIGHT -> size.width - aside * dp - place.x * u
        }
        return Offset(x, ground - place.y * u)
    }

    private fun placeOf(center: Offset): PadPlace {
        val fromMiddle = center.x - size.width / 2f
        val y = (ground - center.y) / u
        return when {
            abs(fromMiddle) <= 70f * u -> PadPlace(PadEdge.MIDDLE, fromMiddle / u, y)
            fromMiddle < 0f -> PadPlace(PadEdge.LEFT, (center.x - aside * dp) / u, y)
            else -> PadPlace(PadEdge.RIGHT, (size.width - aside * dp - center.x) / u, y)
        }
    }

    private val spots: Array<Spot?> = arrayOfNulls<Spot>(PadPart.entries.size).also { spots ->
        if (arrangement.isUsual || u <= 0f) return@also
        val changed = PadPart.entries.filter { !arrangement[it].isNone }
        // What nobody changed stays where it is, and the others keep clear of it.
        val cores = PadPart.entries.filter { it !in changed }.mapTo(ArrayList()) { core(it, home(it), 1f) }
        for (part in changed) {
            val tweak = arrangement[part]
            val wanted = tweak.place?.let(::at) ?: home(part)
            var scale = scaleOf(part, tweak.size)
            // Without any room for it: still on the screen, and beside the bar and the camera.
            var center = settle(part, wanted, scale, emptyList(), slack = dp) ?: onScreen(part, wanted, scale)
            if (!tweak.hidden) {
                // On a smaller screen than it was arranged for, a part that finds no room gets smaller.
                for (percent in tweak.size downTo PadArrangement.SIZES.first step PadArrangement.SIZE_STEP) {
                    val room = settle(part, wanted, scaleOf(part, percent), cores, slack = dp) ?: continue
                    scale = scaleOf(part, percent)
                    center = room
                    break
                }
                cores += core(part, center, scale)
            }
            spots[part.ordinal] = Spot(center, scale, tweak.hidden)
        }
    }

    /** Where [part] is if somebody changed it, or null where it's as usual. */
    fun spot(part: PadPart): Spot? = spots[part.ordinal]

    fun isHidden(part: PadPart): Boolean = spot(part)?.hidden == true

    private fun center(part: PadPart): Offset = spot(part)?.center ?: home(part)
    private fun scale(part: PadPart): Float = spot(part)?.scale ?: 1f

    /** All that's drawn of [part] lies in this. */
    fun bounds(part: PadPart): Rect = drawn(part, center(part), scale(part)).rect()

    /** [p] on the screen, as if [part] were where it usually is and of its usual size. */
    fun toUsual(part: PadPart, p: Offset): Offset {
        val spot = spot(part) ?: return p
        return home(part) + (p - spot.center) / spot.scale
    }

    /** The part a finger at [p] means: the one whose core it's on, or else the nearest within reach. */
    private fun nearest(p: Offset, among: List<PadPart>): PadPart? = among
        .filter { reach(it, center(it), scale(it)).distance(p) <= 0f }
        .minByOrNull { core(it, center(it), scale(it)).distance(p) }

    /** The part at [p] while the pad is arranged; one that's hidden only where no other is. */
    fun partAt(p: Offset): PadPart? {
        val (hidden, there) = PadPart.entries.partition(::isHidden)
        return nearest(p, there) ?: nearest(p, hidden)
    }

    private fun coresBut(part: PadPart): List<Shape> =
        PadPart.entries.filter { it != part && !isHidden(it) }.map { core(it, center(it), scale(it)) }

    /** The arrangement with [part] as near to [to] as it can be, or as it is where there's no room at all. */
    fun moved(part: PadPart, to: Offset): PadArrangement {
        if (u <= 0f) return arrangement
        val center = settle(part, to, scale(part), coresBut(part), slack = 0f) ?: return arrangement
        return arrangement.with(part, arrangement[part].copy(place = placeOf(center)))
    }

    /** The arrangement with [part] moved by [steps] of 16 dp to the right and down. */
    fun nudged(part: PadPart, right: Int, down: Int): PadArrangement =
        moved(part, center(part) + Offset(right * 16f * dp, down * 16f * dp))

    /** The arrangement with [part] a size larger or smaller, or null when it can't be. It moves aside for others. */
    fun resized(part: PadPart, larger: Boolean): PadArrangement? {
        val tweak = arrangement[part]
        val percent = tweak.size + if (larger) PadArrangement.SIZE_STEP else -PadArrangement.SIZE_STEP
        val scale = scaleOf(part, percent)
        if (percent !in PadArrangement.SIZES || scale == scaleOf(part, tweak.size)) return null
        return refitted(part, tweak.copy(size = percent), scale)
    }

    /** The arrangement with [part] hidden, or back; null when there's no room for it any more. */
    fun hidden(part: PadPart, hidden: Boolean): PadArrangement? {
        val tweak = arrangement[part].copy(hidden = hidden)
        return if (hidden) arrangement.with(part, tweak) else refitted(part, tweak, scaleOf(part, tweak.size))
    }

    private fun refitted(part: PadPart, tweak: PadTweak, scale: Float): PadArrangement? {
        if (u <= 0f) return null
        val now = center(part)
        val center = settle(part, now, scale, coresBut(part), slack = 0f) ?: return null
        val place = if ((center - now).getDistance() < 0.5f) tweak.place else placeOf(center)
        return arrangement.with(part, tweak.copy(place = place))
    }

    private fun control(part: PadPart): PadControl = when (part) {
        PadPart.LT -> PadControl.LeftTrigger
        PadPart.LB -> PadControl.Button(PadSnapshot.LB)
        PadPart.RB -> PadControl.Button(PadSnapshot.RB)
        PadPart.RT -> PadControl.RightTrigger
        PadPart.BACK -> PadControl.Button(PadSnapshot.BACK)
        PadPart.GUIDE -> PadControl.Button(PadSnapshot.GUIDE)
        PadPart.START -> PadControl.Button(PadSnapshot.START)
        PadPart.DPAD -> PadControl.Dpad
        PadPart.FACES -> PadControl.Faces
        PadPart.LEFT_STICK -> PadControl.LeftStick
        PadPart.RIGHT_STICK -> PadControl.RightStick
    }

    /**
     * [controlAt] for a pad somebody arranged. A finger on a part's core has that part, always: cores
     * don't overlap. Where only the rims do, it has the one whose core is nearer. Right beside a button
     * is nothing, and anywhere else a stick starts under the thumb, the nearest on that half.
     */
    private fun arrangedAt(p: Offset): PadControl? {
        val there = PadPart.entries.filterNot(::isHidden)
        nearest(p, there)?.let { return control(it) }
        val besideButton = there.any { !isStick(it) && reach(it, center(it), scale(it)).distance(p) < 12f * dp }
        if (besideButton || shape(taken).distance(p) < 8f * dp) return null
        val onLeft = p.x < size.width / 2f
        return there.filter { isStick(it) && (center(it).x < size.width / 2f) == onLeft }
            .minByOrNull { (center(it) - p).getDistance() }
            ?.let(::control)
    }

    /** What a finger landing at [p] takes: a near miss is that button or nothing, never a stick. */
    fun controlAt(p: Offset): PadControl? {
        if (!arrangement.isUsual) return arrangedAt(p)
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
     * The keys a finger on A B X Y holds at [at], or 0 once it slid off them. A landing is one key, the
     * nearest. One that [slid] holds each key it is close to, so from X to A there's a stretch with
     * both (run and jump). The keys lie so that this is never three, nor two opposite ones.
     */
    fun facesAt(at: Offset, slid: Boolean): Int {
        val p = toUsual(PadPart.FACES, at)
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

    /** The d-pad's buttons for a finger that landed on it and is now at [at], however far that is. */
    fun dpadAt(at: Offset): Int {
        val p = toUsual(PadPart.DPAD, at)
        return GamepadMath.dpad(p.x - dpad.x, p.y - dpad.y, dpadRadius * 0.25f)
    }

    /**
     * A stick whose finger landed at [from] and is now at [at]. All the way takes [stickRadius], or
     * less towards an edge that is nearer, so it can always be pushed all the way. A larger stick takes
     * a longer way, and [left] says which one it is.
     */
    fun stickAt(from: Offset, at: Offset, left: Boolean = true): Pair<Int, Int> {
        val radius = stickRadius * scale(if (left) PadPart.LEFT_STICK else PadPart.RIGHT_STICK)
        fun room(toEdge: Float) = (toEdge - 6f * dp).coerceIn(min(12f * dp, radius), radius)
        if (radius <= 0f) return 0 to 0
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
