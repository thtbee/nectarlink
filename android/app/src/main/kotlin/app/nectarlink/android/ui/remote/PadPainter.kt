// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.DrawStyle
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.sp
import app.nectarlink.android.ui.theme.AppFonts
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.min

/** How much of the primary colour is in a well in Bloom's light look. Raise it if the pad is hard to see outdoors. */
private const val WELL_TINT = 0.20f

/** How long shapes take when pressed, all of it when let go, and between filled and outlines. */
private const val PRESS_MS = 80f
private const val RELEASE_MS = 180f
private const val FILL_MS = 220f
private const val EMPTY_MS = 120f

/** The capital letters' height in all three fonts, as a share of their size. */
private const val CAPITALS = 0.7f

/** The pad's colours in one look. */
internal class PadColors(
    /** What keys and knobs lie in. */
    val well: Color,
    val key: Color,
    val letter: Color,
    val pressed: Color,
    val onPressed: Color,
    /** Back, Home and Start. */
    val icon: Color,
    /** Graphite's lines, and a pressed control's while nothing plays. */
    val line: Color,
    /** The pad's lines while nothing plays, and the dish of Graphite's sticks. */
    val faint: Color,
    val faintLetter: Color,
    /** Over the PC's picture: see-through, with a line round everything and no trays. */
    val overPicture: Boolean = false,
    /** Over the picture, what outlines lie on while nothing plays: alone they'd vanish on a bright one. */
    val dim: Color = Color.Transparent,
) {
    companion object {
        /** Over the PC's picture, from the theme's [dark] colours in every mode. [strength] is how solid the keys are, 0 to 1. */
        fun overPicture(dark: ColorScheme, strength: Float): PadColors {
            val line = Color.White.copy(alpha = 0.4f)
            return PadColors(
                well = dark.surface.copy(alpha = strength * 0.5f),
                key = dark.surface.copy(alpha = strength),
                letter = dark.onSurface,
                pressed = dark.primary,
                onPressed = dark.onPrimary,
                icon = dark.onSurface,
                line = line,
                faint = line,
                faintLetter = Color.White.copy(alpha = 0.6f),
                overPicture = true,
                dim = dark.surface.copy(alpha = 0.4f),
            )
        }

        fun of(c: ColorScheme, graphite: Boolean): PadColors {
            val dark = c.surface.luminance() < 0.5f
            return PadColors(
                well = when {
                    graphite -> c.surface
                    dark -> c.surfaceContainerHigh
                    else -> c.primary.copy(alpha = WELL_TINT).compositeOver(c.secondaryContainer)
                },
                key = if (dark && !graphite) c.secondaryContainer else c.surface,
                letter = if (dark && !graphite) c.onSecondaryContainer else c.onSurface,
                pressed = c.primary,
                onPressed = c.onPrimary,
                icon = c.onSurface,
                line = c.outline,
                faint = c.outlineVariant,
                faintLetter = c.onSurfaceVariant.copy(alpha = 0.75f),
            )
        }
    }
}

/**
 * Where the pad's motions are. It outlives a [PadPainter], which is made anew for each layout and
 * look. Times are those of the frames, so nothing moves without one.
 */
internal class PadMotion {
    /** One value on its way from one place to another. */
    class Value(var now: Float = 0f) {
        internal var from = now
        internal var to = now

        /** The frame it set off in, or -1 until there is one. */
        internal var since = -1L
        internal var asked = 0L
    }

    /** Whether anything was still on its way when the pad was last drawn. */
    var moving = false
    var reduced = false

    val live = Value()
    val keys = Array(16) { Value() }
    val lt = Value()
    val rt = Value()
    val leftStick = Value()
    val rightStick = Value()

    /** Where each stick was held last: it slides home from there. */
    var leftFrom = Offset.Unspecified
    var rightFrom = Offset.Unspecified

    /** How far each trigger was pressed last, for its release. */
    var ltPull = 255
    var rtPull = 255

    /** [value] on its way to [to], as it is in the frame at [time]. It slows down towards the end. */
    fun ease(value: Value, to: Float, time: Long, upMs: Float, downMs: Float): Float {
        if (reduced) {
            value.now = to
            value.from = to
            value.to = to
            return to
        }
        if (value.to != to) {
            value.from = value.now
            value.to = to
            value.since = -1L
            value.asked = time
        }
        if (value.now == value.to) return value.now
        moving = true
        // The change is drawn with the time of the frame before it, so it sets off with the next one.
        if (value.since < 0L) {
            if (time == value.asked) return value.now
            value.since = time
        }
        val share = ((time - value.since) / if (value.to > value.from) upMs else downMs).coerceIn(0f, 1f)
        val left = 1f - share
        value.now = if (share >= 1f) value.to else value.from + (value.to - value.from) * (1f - left * left * left)
        return value.now
    }
}

/**
 * Draws the pad of one [layout] in one look. All that doesn't change from frame to frame is made
 * once, here: a held stick redraws the pad up to 120 times a second.
 *
 * A press shows in full colour in its first frame; only the shape takes its time. Letting go fades
 * both.
 */
internal class PadPainter(
    private val layout: PadLayout,
    private val colors: PadColors,
    private val graphite: Boolean,
    private val fonts: AppFonts,
    density: Float,
    private val measurer: TextMeasurer,
    private val motion: PadMotion,
) {
    private class Label(val text: TextLayoutResult, size: Float) {
        /** From the middle of the capitals to where the text is drawn from. */
        val offset = Offset(-text.size.width / 2f, size * CAPITALS / 2f - text.firstBaseline)
    }

    private class Face(val bit: Int, val key: Int, val center: Offset, val label: Label)

    private class Arm(val bit: Int, val key: Int, val x: Float, val y: Float, val arrow: Path)

    /** How a control is drawn: its place between resting and pressed, for shape and for colour. */
    private class Press {
        var down = false
        var shape = 0f
        var color = 0f
    }

    private val u = layout.u
    private val dp = density
    private val hairline = Stroke(dp)
    private val heldLine = Stroke(2f * dp)
    private val iconStroke = Stroke(1.6f * u, cap = StrokeCap.Round, join = StrokeJoin.Round)
    private val arrowStroke = Stroke(1.8f * u, cap = StrokeCap.Round, join = StrokeJoin.Round)
    private val arcStroke = Stroke((if (graphite) 3f else 4f) * u, cap = StrokeCap.Round)
    private val clickStroke = Stroke(3f * u)
    private val dishStroke = Stroke(1.5f * u)

    // The letters are part of the control, so they grow with it and not with the phone's text size.
    private val plain = Density(density, 1f)

    private fun label(text: String, size: Float, serif: Boolean): Label {
        val (family, weight, share) = when {
            !graphite -> Triple(fonts.sans, FontWeight.SemiBold, 1f)
            serif -> Triple(fonts.serif, FontWeight.Normal, 1.45f)
            else -> Triple(fonts.mono, FontWeight.Normal, 0.92f)
        }
        val points = size * share * u / dp
        val style = TextStyle(fontFamily = family, fontWeight = weight, fontSize = points.sp)
        return Label(measurer.measure(text, style, density = plain), points * dp)
    }

    private val ltLabel = label("LT", 15f, serif = false)
    private val lbLabel = label("LB", 15f, serif = false)
    private val rbLabel = label("RB", 15f, serif = false)
    private val rtLabel = label("RT", 15f, serif = false)
    private val faces = Array(layout.faces.size) { i ->
        val (bit, center) = layout.faces[i]
        val name = when (bit) {
            PadSnapshot.A -> "A"
            PadSnapshot.B -> "B"
            PadSnapshot.X -> "X"
            else -> "Y"
        }
        Face(bit, keyOf(bit), center, label(name, 20f, serif = true))
    }

    private val dpadHalf = layout.dpadRadius * 0.37f
    private val arms = arrayOf(
        arm(PadSnapshot.UP, 0f, -1f),
        arm(PadSnapshot.DOWN, 0f, 1f),
        arm(PadSnapshot.LEFT, -1f, 0f),
        arm(PadSnapshot.RIGHT, 1f, 0f),
    )

    /** The cross around (0, 0). */
    private val cross = cross(
        layout.dpadRadius,
        dpadHalf,
        outer = if (graphite) 3f * dp else dpadHalf * 0.85f,
        inner = if (graphite) 2f * dp else dpadHalf * 0.4f,
    )

    // For a shoulder button that isn't beside the other one any more.
    private val ownTrays = arrayOf(
        PadPart.LT to tray(layout.lt.inflate(5f * u), left = true),
        PadPart.LB to tray(layout.lb.inflate(5f * u), left = true),
        PadPart.RB to tray(layout.rb.inflate(5f * u), left = false),
        PadPart.RT to tray(layout.rt.inflate(5f * u), left = false),
    )
    private val leftTray = tray(layout.leftTray, left = true)
    private val rightTray = tray(layout.rightTray, left = false)
    private val petals = Path().apply {
        for ((_, center) in layout.faces) {
            val petal = Path().apply { addOval(Rect(center, layout.faceWell)) }
            op(this, petal, PathOperation.Union)
        }
        op(this, Path().apply { addOval(Rect(layout.face, 24f * u)) }, PathOperation.Union)
    }

    /** Graphite's marks on a stick's rim, around (0, 0). */
    private val ticks = Path().apply {
        for ((x, y) in listOf(0f to -1f, 0f to 1f, -1f to 0f, 1f to 0f)) {
            moveTo(x * (layout.stickRadius - 6f * u), y * (layout.stickRadius - 6f * u))
            lineTo(x * (layout.stickRadius + 5f * u), y * (layout.stickRadius + 5f * u))
        }
    }
    private val backIcon = Path().apply {
        addRoundRect(RoundRect(-8f * u, -6f * u, 2f * u, 2f * u, CornerRadius(1.5f * u)))
        moveTo(5f * u, -2f * u)
        lineTo(8f * u, -2f * u)
        lineTo(8f * u, 6f * u)
        lineTo(-2f * u, 6f * u)
        lineTo(-2f * u, 5f * u)
    }
    private val homeIcon = Path().apply {
        moveTo(-8f * u, 0f)
        lineTo(0f, -8f * u)
        lineTo(8f * u, 0f)
        moveTo(-5.5f * u, -u)
        lineTo(-5.5f * u, 7f * u)
        lineTo(5.5f * u, 7f * u)
        lineTo(5.5f * u, -u)
    }
    private val startIcon = Path().apply {
        for (y in listOf(-5f, 0f, 5f)) {
            moveTo(-7f * u, y * u)
            lineTo(7f * u, y * u)
        }
    }

    /** For the shapes whose corners move, so they aren't made anew each frame. */
    private val scratch = Path()
    private val press = Press()

    /**
     * Draws [pad]. The places are those of [arranged], which differs from this painter's layout only in
     * what somebody changed. While they do ([arranging]), hidden parts are there as outlines.
     */
    fun DrawScope.draw(
        pad: PadSnapshot,
        touches: PadTouches?,
        live: Boolean,
        time: Long,
        arranged: PadLayout = layout,
        arranging: Boolean = false,
    ) {
        motion.moving = false
        val on = motion.ease(motion.live, if (live) 1f else 0f, time, FILL_MS, EMPTY_MS)
        if (!graphite && !colors.overPicture && on > 0f) {
            val leftAsUsual = arranged.spot(PadPart.LT) == null && arranged.spot(PadPart.LB) == null
            val rightAsUsual = arranged.spot(PadPart.RB) == null && arranged.spot(PadPart.RT) == null
            if (leftAsUsual) drawPath(leftTray, colors.well, on)
            if (rightAsUsual) drawPath(rightTray, colors.well, on)
            if (!leftAsUsual || !rightAsUsual) for ((part, tray) in ownTrays) {
                val asUsual = if (part == PadPart.LT || part == PadPart.LB) leftAsUsual else rightAsUsual
                if (!asUsual && !arranged.isHidden(part)) placed(part, arranged, arranging, on) { drawPath(tray, colors.well, on) }
            }
            if (!arranged.isHidden(PadPart.DPAD)) {
                placed(PadPart.DPAD, arranged, arranging, on) { drawCircle(colors.well, layout.dpadWell, layout.dpad, on) }
            }
            if (!arranged.isHidden(PadPart.FACES)) placed(PadPart.FACES, arranged, arranging, on) { drawPath(petals, colors.well, on) }
        }

        if (pad.lt > 0) motion.ltPull = pad.lt
        if (pad.rt > 0) motion.rtPull = pad.rt
        pressing(motion.lt, pad.lt > 0, time)
        placed(PadPart.LT, arranged, arranging, on) { shoulder(layout.lt, ltLabel, it, motion.ltPull / 255f, outerLeft = true) }
        pressing(motion.keys[keyOf(PadSnapshot.LB)], pad.buttons and PadSnapshot.LB != 0, time)
        placed(PadPart.LB, arranged, arranging, on) { shoulder(layout.lb, lbLabel, it) }
        pressing(motion.keys[keyOf(PadSnapshot.RB)], pad.buttons and PadSnapshot.RB != 0, time)
        placed(PadPart.RB, arranged, arranging, on) { shoulder(layout.rb, rbLabel, it) }
        pressing(motion.rt, pad.rt > 0, time)
        placed(PadPart.RT, arranged, arranging, on) { shoulder(layout.rt, rtLabel, it, motion.rtPull / 255f, outerRight = true) }

        placed(PadPart.BACK, arranged, arranging, on) { small(PadSnapshot.BACK, layout.back, backIcon, pad, it, time, arranging) }
        placed(PadPart.GUIDE, arranged, arranging, on) { small(PadSnapshot.GUIDE, layout.guide, homeIcon, pad, it, time, arranging) }
        placed(PadPart.START, arranged, arranging, on) { small(PadSnapshot.START, layout.start, startIcon, pad, it, time, arranging) }

        placed(PadPart.DPAD, arranged, arranging, on) { dpad(pad, it, time) }
        placed(PadPart.FACES, arranged, arranging, on) { for (face in faces) face(face, pad, it, time) }

        val left = touches?.stickOrigin(left = true)?.let { arranged.toUsual(PadPart.LEFT_STICK, it) }
        if (left != null) motion.leftFrom = left
        pressing(motion.keys[keyOf(PadSnapshot.LTHUMB)], pad.buttons and PadSnapshot.LTHUMB != 0, time)
        placed(PadPart.LEFT_STICK, arranged, arranging, on) {
            stick(layout.leftStick, left, motion.leftFrom, motion.leftStick, pad.lx, pad.ly, it, time)
        }
        val right = touches?.stickOrigin(left = false)?.let { arranged.toUsual(PadPart.RIGHT_STICK, it) }
        if (right != null) motion.rightFrom = right
        pressing(motion.keys[keyOf(PadSnapshot.RTHUMB)], pad.buttons and PadSnapshot.RTHUMB != 0, time)
        placed(PadPart.RIGHT_STICK, arranged, arranging, on) {
            stick(layout.rightStick, right, motion.rightFrom, motion.rightStick, pad.rx, pad.ry, it, time)
        }
    }

    /**
     * Draws [part] with [block], which draws it where it usually is, at its place in [arranged].
     * [block] gets how far it's filled: [on], or not at all for a hidden one.
     */
    private inline fun DrawScope.placed(
        part: PadPart,
        arranged: PadLayout,
        arranging: Boolean,
        on: Float,
        block: DrawScope.(on: Float) -> Unit,
    ) {
        val spot = arranged.spot(part)
        when {
            spot == null -> block(on)
            !spot.hidden || arranging -> {
                val home = layout.home(part)
                val canvas = drawContext.canvas
                canvas.save()
                canvas.translate(spot.center.x, spot.center.y)
                canvas.scale(spot.scale, spot.scale)
                canvas.translate(-home.x, -home.y)
                block(if (spot.hidden) 0f else on)
                canvas.restore()
            }
        }
    }

    /** Works out [press] for the control [value] belongs to. */
    private fun pressing(value: PadMotion.Value, down: Boolean, time: Long) {
        val share = motion.ease(value, if (down) 1f else 0f, time, PRESS_MS, RELEASE_MS)
        press.down = down
        press.shape = if (motion.reduced) 0f else share
        press.color = if (down) 1f else share
    }

    /** A control's fill and line, for the shape [paint] draws: filled while it plays ([on]), outlines when not. */
    private inline fun surface(on: Float, pressed: Float, paint: (Color, Float, DrawStyle) -> Unit) {
        // See-through, the pressed colour takes its place rather than lie on it.
        val rest = if (colors.overPicture) on * (1f - pressed) else on
        when {
            colors.overPicture -> {
                if (on < 1f) paint(colors.dim, 1f - on, Fill)
                if (rest > 0f) paint(colors.key, rest, Fill)
            }
            graphite -> paint(colors.key, 1f, Fill)
            on > 0f -> paint(colors.key, on, Fill)
        }
        if (pressed * on > 0f) paint(colors.pressed, pressed * on, Fill)
        if (on < 1f) paint(colors.faint, 1f - on, hairline)
        if ((graphite || colors.overPicture) && rest > 0f) paint(colors.line, rest, hairline)
        if (press.down && on < 1f) paint(colors.line, 1f - on, heldLine)
    }

    private fun DrawScope.letter(label: Label, center: Offset, rest: Color, on: Float, pressed: Float) {
        val at = center + label.offset
        if (on < 1f) drawText(label.text, colors.faintLetter, at, 1f - on)
        if (on * (1f - pressed) > 0f) drawText(label.text, rest, at, on * (1f - pressed))
        if (on * pressed > 0f) drawText(label.text, colors.onPressed, at, on * pressed)
    }

    /** LT, LB, RB or RT, which goes fully round when pressed. A trigger [pull]ed partway fills from the top. */
    private fun DrawScope.shoulder(
        rect: Rect,
        label: Label,
        on: Float,
        pull: Float = 1f,
        outerLeft: Boolean = false,
        outerRight: Boolean = false,
    ) {
        val round = rect.height / 2f
        fun corner(rest: Float) = CornerRadius(if (graphite) 4f * dp else rest * u + (round - rest * u) * press.shape)
        val inner = corner(11f)
        val outer = corner(23f)
        scratch.reset()
        scratch.addRoundRect(
            RoundRect(
                rect,
                topLeft = if (outerLeft) outer else inner,
                topRight = if (outerRight) outer else inner,
                bottomRight = inner,
                bottomLeft = inner,
            ),
        )
        val part = pull < 1f
        surface(on, if (part) 0f else press.color) { color, alpha, style -> drawPath(scratch, color, alpha, style) }
        letter(label, rect.center, colors.letter, on, if (part) 0f else press.color)
        if (part && press.color * on > 0f) {
            // The fill covers the letters down to where it ends, so it brings its own.
            clipRect(rect.left, rect.top, rect.right, rect.top + rect.height * pull) {
                drawPath(scratch, colors.pressed, press.color * on)
                drawText(label.text, colors.onPressed, rect.center + label.offset, press.color * on)
            }
        }
    }

    /** Back, Home or Start. There only while it plays, and as an [outline] while the pad is arranged. */
    private fun DrawScope.small(bit: Int, center: Offset, icon: Path, pad: PadSnapshot, on: Float, time: Long, outline: Boolean) {
        pressing(motion.keys[keyOf(bit)], pad.buttons and bit != 0, time)
        if (on <= 0f) {
            if (outline) {
                drawCircle(colors.dim, layout.smallRadius, center)
                drawCircle(colors.faint, layout.smallRadius, center, style = hairline)
                moved(center) { drawPath(icon, colors.faintLetter, style = iconStroke) }
            }
            return
        }
        val r = layout.smallRadius
        val corner = CornerRadius(if (graphite) r else r * (1f - 0.4f * press.shape))
        val at = Offset(center.x - r, center.y - r)
        val size = Size(r * 2f, r * 2f)
        if (colors.overPicture) {
            drawRoundRect(colors.key, at, size, corner, alpha = on * (1f - press.color))
            drawRoundRect(colors.line, at, size, corner, hairline, on * (1f - press.color))
        } else if (graphite) {
            drawRoundRect(colors.line, at, size, corner, hairline, on)
        } else {
            drawRoundRect(colors.well, at, size, corner, alpha = on)
        }
        if (press.color > 0f) drawRoundRect(colors.pressed, at, size, corner, alpha = press.color * on)
        moved(center) {
            if (press.color < 1f) drawPath(icon, colors.icon, (1f - press.color) * on, iconStroke)
            if (press.color > 0f) drawPath(icon, colors.onPressed, press.color * on, iconStroke)
        }
    }

    /** One soft cross that leans 2 dp towards the thumb. */
    private fun DrawScope.dpad(pad: PadSnapshot, on: Float, time: Long) {
        var leanX = 0f
        var leanY = 0f
        for (arm in arms) {
            pressing(motion.keys[arm.key], pad.buttons and arm.bit != 0, time)
            leanX += arm.x * press.shape
            leanY += arm.y * press.shape
        }
        press.down = pad.buttons and PadSnapshot.DPAD != 0
        val reach = layout.dpadRadius
        val gap = if (graphite) 0f else 4f * u
        val half = dpadHalf - gap
        val from = reach * 0.3f
        val to = reach - gap
        moved(layout.dpad + Offset(leanX, leanY) * (2f * dp)) {
            surface(on, 0f) { color, alpha, style -> drawPath(cross, color, alpha, style) }
            val corner = CornerRadius(if (graphite) 3f * dp else half * 0.85f)
            for (arm in arms) {
                val share = motion.keys[arm.key].now
                val color = if (pad.buttons and arm.bit != 0) 1f else share
                if (color * on > 0f) {
                    val at = Offset(
                        if (arm.x == 0f) -half else min(arm.x * from, arm.x * to),
                        if (arm.y == 0f) -half else min(arm.y * from, arm.y * to),
                    )
                    val size = Size(if (arm.x == 0f) half * 2f else to - from, if (arm.y == 0f) half * 2f else to - from)
                    drawRoundRect(colors.pressed, at, size, corner, alpha = color * on)
                }
                if (on < 1f) drawPath(arm.arrow, colors.faintLetter, 1f - on, arrowStroke)
                if (on * (1f - color) > 0f) drawPath(arm.arrow, colors.letter, on * (1f - color), arrowStroke)
                if (on * color > 0f) drawPath(arm.arrow, colors.onPressed, on * color, arrowStroke)
            }
        }
    }

    /** A, B, X or Y: grows and squares off when pressed. In Graphite only A moves. */
    private fun DrawScope.face(face: Face, pad: PadSnapshot, on: Float, time: Long) {
        pressing(motion.keys[face.key], pad.buttons and face.bit != 0, time)
        val r = layout.faceRadius * if (graphite) 1f else 1f + 0.07f * press.shape
        val sink = if (graphite && face.bit == PadSnapshot.A && !colors.overPicture) 3f * dp * press.shape else 0f
        val center = face.center + Offset(sink, sink)
        val corner = CornerRadius(if (graphite) r else r * (1f - 0.42f * press.shape))
        surface(on, press.color) { color, alpha, style ->
            drawRoundRect(color, center - Offset(r, r), Size(r * 2f, r * 2f), corner, style, alpha)
        }
        letter(face.label, center, colors.letter, on, press.color)
    }

    /** A stick at [home], or where the thumb holds it, sliding back when let go. [press] is its click. */
    private fun DrawScope.stick(
        home: Offset,
        held: Offset?,
        from: Offset,
        hold: PadMotion.Value,
        x: Int,
        y: Int,
        on: Float,
        time: Long,
    ) {
        val px = x / 32767f
        val py = -y / 32767f
        val push = min(1f, hypot(px, py))
        val using = held != null || push > 0f
        val holding = motion.ease(hold, if (using) 1f else 0f, time, 1f, RELEASE_MS)
        val color = if (using) 1f else holding
        val r = layout.stickRadius
        val base = when {
            held != null -> held
            // An attached controller moves the stick where it lies.
            using || from == Offset.Unspecified -> home
            else -> home + (from - home) * holding
        }
        if (using && held == null) {
            if (home == layout.leftStick) motion.leftFrom = home else motion.rightFrom = home
        }

        val over = colors.overPicture
        if (over && on < 1f) drawCircle(colors.dim, r, base, (1f - on) * 0.6f)
        if ((!graphite || over) && on > 0f) drawCircle(colors.well, r, base, on)
        if (on < 1f) drawCircle(colors.faint, r, base, 1f - on, hairline)
        if ((graphite || over) && on > 0f) drawCircle(colors.line, r, base, on, hairline)
        if (graphite && !over && on > 0f) moved(base) { drawPath(ticks, colors.line, on, hairline) }
        if (press.color * on > 0f) drawCircle(colors.pressed, r + 3f * u, base, press.color * on, clickStroke)
        if (push > 0.02f && on > 0f) {
            val arc = if (graphite) r else r - 5f * u
            val degrees = atan2(py, px) * 180f / PI.toFloat()
            drawArc(
                colors.pressed,
                startAngle = degrees - 24f,
                sweepAngle = 48f,
                useCenter = false,
                topLeft = base - Offset(arc, arc),
                size = Size(arc * 2f, arc * 2f),
                alpha = push * on,
                style = arcStroke,
            )
        }

        // The knob: a plain disc with one line for its dish.
        val knob = base + Offset(px, py) * (r * 0.42f)
        val kr = 29f * u * (1f - 0.08f * press.shape)
        val rest = if (over) on * (1f - color) else on
        if (graphite && !over) drawCircle(colors.key, kr, knob) else if (rest > 0f) drawCircle(colors.key, kr, knob, rest)
        if (color * on > 0f) drawCircle(colors.pressed, kr, knob, color * on)
        if (on < 1f) drawCircle(colors.faint, kr, knob, 1f - on, hairline)
        if ((graphite || over) && rest > 0f) drawCircle(colors.line, kr, knob, rest, hairline)
        if (on > 0f) {
            drawCircle(if (graphite || over) colors.faint else colors.well, kr * 0.66f, knob, on * (1f - color), dishStroke)
            drawCircle(colors.onPressed, kr * 0.66f, knob, on * color * 0.45f, dishStroke)
        }
    }

    private inline fun DrawScope.moved(to: Offset, block: DrawScope.() -> Unit) {
        drawContext.canvas.save()
        drawContext.canvas.translate(to.x, to.y)
        block()
        drawContext.canvas.restore()
    }

    private fun arm(bit: Int, x: Float, y: Float): Arm {
        val z = 4.5f * u
        val tip = layout.dpadRadius * 0.67f
        val arrow = Path().apply {
            moveTo(x * tip - x * z / 2 - y * z, y * tip - y * z / 2 - x * z)
            lineTo(x * tip + x * z / 2, y * tip + y * z / 2)
            lineTo(x * tip - x * z / 2 + y * z, y * tip - y * z / 2 + x * z)
        }
        return Arm(bit, keyOf(bit), x, y, arrow)
    }

    private fun tray(rect: Rect, left: Boolean): Path {
        val outer = CornerRadius(28f * u)
        val inner = CornerRadius(16f * u)
        return Path().apply {
            addRoundRect(
                RoundRect(
                    rect,
                    topLeft = if (left) outer else inner,
                    topRight = if (left) inner else outer,
                    bottomRight = inner,
                    bottomLeft = inner,
                ),
            )
        }
    }

    private companion object {
        /** Which of [PadMotion.keys] belongs to a button. */
        fun keyOf(bit: Int): Int = Integer.numberOfTrailingZeros(bit)

        /** A cross around (0, 0), [reach] long and [half] wide each way, with round corners. */
        fun cross(reach: Float, half: Float, outer: Float, inner: Float): Path = Path().apply {
            // Clockwise from the top arm's right corner; true for the four corners inside.
            val corners = listOf(
                Triple(half, -reach, false), Triple(half, -half, true), Triple(reach, -half, false),
                Triple(reach, half, false), Triple(half, half, true), Triple(half, reach, false),
                Triple(-half, reach, false), Triple(-half, half, true), Triple(-reach, half, false),
                Triple(-reach, -half, false), Triple(-half, -half, true), Triple(-half, -reach, false),
            )
            moveTo(0f, -reach)
            for (i in corners.indices) {
                val (x, y, inside) = corners[i]
                val (fromX, fromY) = corners[(i + corners.size - 1) % corners.size]
                val (toX, toY) = corners[(i + 1) % corners.size]
                val r = if (inside) inner else outer
                // Along each side only one of the two is different, so its sign is the way.
                lineTo(x + r * way(fromX - x), y + r * way(fromY - y))
                quadraticTo(x, y, x + r * way(toX - x), y + r * way(toY - y))
            }
            close()
        }

        private fun way(d: Float): Float = if (d > 0f) 1f else if (d < 0f) -1f else 0f
    }
}
