// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.captionBar
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.nectarlink.android.ui.theme.LocalGraphiteTheme

/**
 * The on-screen pad: draws [pad] and calls [onTouch] with what the fingers hold each time that
 * changes, right from the touch. [pad] is read only while drawing, so a moving stick redraws and
 * composes nothing. While [hidden] it holds nothing and takes no touches: it still fades out then,
 * and a finger that lands meanwhile would never be seen lifting.
 */
@Composable
internal fun GamepadSurface(
    description: String,
    hidden: () -> Boolean,
    pad: () -> PadSnapshot,
    onTouch: (PadSnapshot) -> Unit,
    modifier: Modifier = Modifier,
) {
    val view = LocalView.current
    val density = LocalDensity.current
    val colors = MaterialTheme.colorScheme
    // Graphite's fills are close to its page: there the line shows where a control is.
    val line = if (LocalGraphiteTheme.current) colors.outline else colors.outlineVariant
    val textMeasurer = rememberTextMeasurer(LABEL_CACHE)
    val latestOnTouch by rememberUpdatedState(onTouch)

    var size by remember { mutableStateOf(IntSize.Zero) }
    val taken = WindowInsets.displayCutout.union(WindowInsets.captionBar)
    val direction = LocalLayoutDirection.current
    val insets = PadInsets(
        left = taken.getLeft(density, direction).toFloat(),
        top = taken.getTop(density).toFloat(),
        right = taken.getRight(density, direction).toFloat(),
        bottom = taken.getBottom(density).toFloat(),
    )
    val layout = remember(size, density.density, insets) { PadLayout(size, density.density, insets) }
    // A new layout (the screen turned): fingers from before don't hold anything.
    val touches = remember(layout) { PadTouches(layout) }
    val painter = remember(layout, colors, line, density, textMeasurer) {
        PadPainter(layout, colors, line, density, textMeasurer)
    }
    // Bumped when a finger lands or lifts, so a stick's ring follows the thumb at once.
    var landings by remember { mutableIntStateOf(0) }
    val isHidden = hidden()
    val latestHidden by rememberUpdatedState(hidden)
    LaunchedEffect(isHidden) {
        if (isHidden) {
            touches.clear()
            landings++
        }
    }

    Canvas(
        modifier
            // A thumb that comes in from the side plays, it doesn't go back or show the bars.
            .systemGestureExclusion()
            .onSizeChanged { size = it }
            .semantics { contentDescription = description }
            .pointerInput(touches) {
                latestOnTouch(PadSnapshot())
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent()
                        if (latestHidden()) {
                            touches.clear()
                            event.changes.forEach { it.consume() }
                            continue
                        }
                        val before = touches.snapshot()
                        for (change in event.changes) {
                            val id = change.id.value
                            when {
                                change.pressed && !change.previousPressed -> {
                                    touches.down(id, change.position, change.uptimeMillis)
                                    landings++
                                }
                                change.pressed -> touches.move(id, change.position)
                                else -> {
                                    touches.up(id, change.position, change.uptimeMillis)
                                    landings++
                                }
                            }
                            change.consume()
                        }
                        val after = touches.snapshot()
                        if (after != before) {
                            // Before the click under the thumb: that call can take a moment.
                            latestOnTouch(after)
                            // A click for each newly pressed button.
                            if (after.buttons and before.buttons.inv() != 0 ||
                                (after.lt > 0 && before.lt == 0) || (after.rt > 0 && before.rt == 0)
                            ) {
                                view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                            }
                        }
                    }
                }
            },
    ) {
        if (size == IntSize.Zero) return@Canvas
        // Read so a thumb landing redraws (where a stick's ring sits).
        @Suppress("UNUSED_VARIABLE") val count = landings
        with(painter) { draw(pad(), touches) }
    }
}

/** Room for every label in both sizes and more: with too little, each frame measures them again. */
private const val LABEL_CACHE = 32

/**
 * Draws the pad of one [layout] in one theme. All that doesn't change from frame to frame is made
 * once, here: a held stick redraws the pad up to 120 times a second.
 */
private class PadPainter(
    private val layout: PadLayout,
    private val colors: ColorScheme,
    private val line: Color,
    density: Density,
    measurer: TextMeasurer,
) {
    private class Label(val text: TextLayoutResult) {
        val half = Offset(text.size.width / 2f, text.size.height / 2f)
    }

    private class Face(val bit: Int, val center: Offset, val label: Label)

    private class Arm(val bit: Int, val rect: Rect)

    private val idle = colors.surfaceContainerHigh
    private val down = colors.primaryContainer
    private val ink = colors.onSurface
    private val inkDown = colors.onPrimaryContainer
    private val stroke = Stroke(width = with(density) { 1.dp.toPx() })
    private val startStroke = with(density) { 1.5.dp.toPx() }

    private val label: (String, TextUnit) -> Label = { text, size ->
        Label(measurer.measure(text, TextStyle(fontSize = size, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)))
    }
    private val lt = label("LT", 14.sp)
    private val lb = label("LB", 14.sp)
    private val rb = label("RB", 14.sp)
    private val rt = label("RT", 14.sp)
    private val faces = Array(layout.faces.size) { i ->
        val (bit, center) = layout.faces[i]
        val name = when (bit) {
            PadSnapshot.A -> "A"
            PadSnapshot.B -> "B"
            PadSnapshot.X -> "X"
            else -> "Y"
        }
        Face(bit, center, label(name, 18.sp))
    }

    private val thick = layout.dpadRadius * 0.62f
    private val arms = layout.dpad.let { d ->
        val arm = layout.dpadRadius
        arrayOf(
            Arm(PadSnapshot.UP, Rect(d.x - thick / 2, d.y - arm, d.x + thick / 2, d.y - thick / 2)),
            Arm(PadSnapshot.DOWN, Rect(d.x - thick / 2, d.y + thick / 2, d.x + thick / 2, d.y + arm)),
            Arm(PadSnapshot.LEFT, Rect(d.x - arm, d.y - thick / 2, d.x - thick / 2, d.y + thick / 2)),
            Arm(PadSnapshot.RIGHT, Rect(d.x + thick / 2, d.y - thick / 2, d.x + arm, d.y + thick / 2)),
        )
    }

    fun DrawScope.draw(pad: PadSnapshot, touches: PadTouches) {
        shoulder(layout.lt, lt, pad.lt > 0)
        shoulder(layout.lb, lb, pad.buttons and PadSnapshot.LB != 0)
        shoulder(layout.rb, rb, pad.buttons and PadSnapshot.RB != 0)
        shoulder(layout.rt, rt, pad.rt > 0)

        // Back (two windows), Home, Start (three lines).
        val s = layout.smallRadius
        val backDown = pad.buttons and PadSnapshot.BACK != 0
        round(layout.back, s, backDown)
        val backInk = if (backDown) inkDown else ink
        val window = Size(s * 0.5f, s * 0.45f)
        drawRoundRect(backInk, layout.back + Offset(-s * 0.45f, -s * 0.35f), window, CornerRadius(2f), style = stroke)
        drawRoundRect(backInk, layout.back + Offset(-s * 0.15f, -s * 0.1f), window, CornerRadius(2f), style = stroke)
        val guideDown = pad.buttons and PadSnapshot.GUIDE != 0
        round(layout.guide, s * 1.15f, guideDown)
        drawCircle(if (guideDown) inkDown else colors.primary, s * 0.35f, layout.guide)
        val startDown = pad.buttons and PadSnapshot.START != 0
        round(layout.start, s, startDown)
        for (i in -1..1) {
            val y = layout.start.y + i * s * 0.3f
            val from = Offset(layout.start.x - s * 0.4f, y)
            drawLine(if (startDown) inkDown else ink, from, Offset(layout.start.x + s * 0.4f, y), startStroke)
        }

        // D-pad: a cross whose arms light up.
        val d = layout.dpad
        val arm = layout.dpadRadius
        val corner = CornerRadius(thick * 0.2f)
        drawRect(idle, Offset(d.x - thick / 2, d.y - thick / 2), Size(thick, thick))
        for (a in arms) {
            drawRoundRect(if (pad.buttons and a.bit != 0) down else idle, a.rect.topLeft, a.rect.size, corner)
        }
        drawRoundRect(line, Offset(d.x - thick / 2, d.y - arm), Size(thick, arm * 2), corner, style = stroke)
        drawRoundRect(line, Offset(d.x - arm, d.y - thick / 2), Size(arm * 2, thick), corner, style = stroke)

        // A B X Y.
        for (face in faces) {
            val pressed = pad.buttons and face.bit != 0
            round(face.center, layout.faceRadius, pressed)
            text(face.label, face.center, pressed)
        }

        // Sticks: a ring where they rest, or under the thumb that holds them, and the knob.
        stick(layout.leftStick, touches.stickOrigin(left = true), pad.lx, pad.ly, pad.buttons and PadSnapshot.LTHUMB != 0)
        stick(layout.rightStick, touches.stickOrigin(left = false), pad.rx, pad.ry, pad.buttons and PadSnapshot.RTHUMB != 0)
    }

    private fun DrawScope.text(label: Label, center: Offset, pressed: Boolean) =
        drawText(label.text, color = if (pressed) inkDown else ink, topLeft = center - label.half)

    private fun DrawScope.shoulder(rect: Rect, name: Label, pressed: Boolean) {
        val r = CornerRadius(rect.height / 2f)
        drawRoundRect(if (pressed) down else idle, rect.topLeft, rect.size, r)
        drawRoundRect(line, rect.topLeft, rect.size, r, style = stroke)
        text(name, rect.center, pressed)
    }

    private fun DrawScope.round(center: Offset, radius: Float, pressed: Boolean, color: Color = idle) {
        drawCircle(if (pressed) down else color, radius, center)
        drawCircle(line, radius, center, style = stroke)
    }

    private fun DrawScope.stick(home: Offset, held: Offset?, x: Int, y: Int, clicked: Boolean) {
        val base = held ?: home
        val r = layout.stickRadius
        drawCircle(idle, r, base)
        drawCircle(line, r, base, style = stroke)
        val knob = base + Offset(x / 32767f * r * 0.6f, -y / 32767f * r * 0.6f)
        round(knob, r * 0.45f, held != null || clicked, colors.surfaceContainerHighest)
    }
}
