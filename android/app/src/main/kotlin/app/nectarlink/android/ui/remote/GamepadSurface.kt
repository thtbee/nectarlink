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
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.nectarlink.android.ui.theme.LocalGraphiteTheme

/**
 * The on-screen pad: draws [pad] and calls [onTouch] with what the fingers hold each time that
 * changes, right from the touch. While [hidden] it holds nothing and takes no touches: it still
 * fades out then, and a finger that lands meanwhile would never be seen lifting.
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
    val textMeasurer = rememberTextMeasurer()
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
        drawPad(layout, pad(), touches, colors, line, textMeasurer)
    }
}

private fun DrawScope.drawPad(
    layout: PadLayout,
    pad: PadSnapshot,
    touches: PadTouches,
    colors: ColorScheme,
    line: Color,
    textMeasurer: TextMeasurer,
) {
    val idle = colors.surfaceContainerHigh
    val down = colors.primaryContainer
    val label = colors.onSurface
    val labelDown = colors.onPrimaryContainer
    val stroke = Stroke(width = 1.dp.toPx())

    fun text(s: String, center: Offset, pressed: Boolean, sizeSp: Float = 16f) {
        val measured = textMeasurer.measure(
            s,
            TextStyle(
                color = if (pressed) labelDown else label,
                fontSize = sizeSp.sp,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            ),
        )
        drawText(measured, topLeft = center - Offset(measured.size.width / 2f, measured.size.height / 2f))
    }

    fun shoulder(rect: Rect, name: String, pressed: Boolean) {
        val r = CornerRadius(rect.height / 2f)
        drawRoundRect(if (pressed) down else idle, rect.topLeft, rect.size, r)
        drawRoundRect(line, rect.topLeft, rect.size, r, style = stroke)
        text(name, rect.center, pressed, 14f)
    }

    fun round(center: Offset, radius: Float, pressed: Boolean, color: Color = idle) {
        drawCircle(if (pressed) down else color, radius, center)
        drawCircle(line, radius, center, style = stroke)
    }

    shoulder(layout.lt, "LT", pad.lt > 0)
    shoulder(layout.lb, "LB", pad.buttons and PadSnapshot.LB != 0)
    shoulder(layout.rb, "RB", pad.buttons and PadSnapshot.RB != 0)
    shoulder(layout.rt, "RT", pad.rt > 0)

    // Back (two windows), Home, Start (three lines).
    val s = layout.smallRadius
    round(layout.back, s, pad.buttons and PadSnapshot.BACK != 0)
    val backInk = if (pad.buttons and PadSnapshot.BACK != 0) labelDown else label
    drawRoundRect(backInk, layout.back + Offset(-s * 0.45f, -s * 0.35f), Size(s * 0.5f, s * 0.45f), CornerRadius(2f), style = stroke)
    drawRoundRect(backInk, layout.back + Offset(-s * 0.15f, -s * 0.1f), Size(s * 0.5f, s * 0.45f), CornerRadius(2f), style = stroke)
    round(layout.guide, s * 1.15f, pad.buttons and PadSnapshot.GUIDE != 0)
    drawCircle(
        if (pad.buttons and PadSnapshot.GUIDE != 0) labelDown else colors.primary,
        s * 0.35f,
        layout.guide,
    )
    round(layout.start, s, pad.buttons and PadSnapshot.START != 0)
    val startInk = if (pad.buttons and PadSnapshot.START != 0) labelDown else label
    for (i in -1..1) {
        val y = layout.start.y + i * s * 0.3f
        drawLine(startInk, Offset(layout.start.x - s * 0.4f, y), Offset(layout.start.x + s * 0.4f, y), 1.5.dp.toPx())
    }

    // D-pad: a cross whose arms light up.
    val d = layout.dpad
    val arm = layout.dpadRadius
    val thick = arm * 0.62f
    val dpadArms = listOf(
        PadSnapshot.UP to Rect(d.x - thick / 2, d.y - arm, d.x + thick / 2, d.y - thick / 2),
        PadSnapshot.DOWN to Rect(d.x - thick / 2, d.y + thick / 2, d.x + thick / 2, d.y + arm),
        PadSnapshot.LEFT to Rect(d.x - arm, d.y - thick / 2, d.x - thick / 2, d.y + thick / 2),
        PadSnapshot.RIGHT to Rect(d.x + thick / 2, d.y - thick / 2, d.x + arm, d.y + thick / 2),
    )
    drawRect(idle, Offset(d.x - thick / 2, d.y - thick / 2), Size(thick, thick))
    for ((bit, rect) in dpadArms) {
        val pressed = pad.buttons and bit != 0
        drawRoundRect(if (pressed) down else idle, rect.topLeft, rect.size, CornerRadius(thick * 0.2f))
    }
    drawRoundRect(line, Offset(d.x - thick / 2, d.y - arm), Size(thick, arm * 2), CornerRadius(thick * 0.2f), style = stroke)
    drawRoundRect(line, Offset(d.x - arm, d.y - thick / 2), Size(arm * 2, thick), CornerRadius(thick * 0.2f), style = stroke)

    // A B X Y.
    val names = mapOf(PadSnapshot.A to "A", PadSnapshot.B to "B", PadSnapshot.X to "X", PadSnapshot.Y to "Y")
    for ((bit, center) in layout.faces) {
        val pressed = pad.buttons and bit != 0
        round(center, layout.faceRadius, pressed)
        text(names.getValue(bit), center, pressed, 18f)
    }

    // Sticks: a ring where they rest, or under the thumb that holds them, and the knob.
    fun stick(left: Boolean, home: Offset) {
        val held = touches.stickOrigin(left)
        val base = held ?: home
        val r = layout.stickRadius
        drawCircle(idle, r, base)
        drawCircle(line, r, base, style = stroke)
        val x = if (left) pad.lx else pad.rx
        val y = if (left) pad.ly else pad.ry
        val clickBit = if (left) PadSnapshot.LTHUMB else PadSnapshot.RTHUMB
        val knob = base + Offset(x / 32767f * r * 0.6f, -y / 32767f * r * 0.6f)
        round(knob, r * 0.45f, held != null || pad.buttons and clickBit != 0, colors.surfaceContainerHighest)
    }
    stick(true, layout.leftStick)
    stick(false, layout.rightStick)
}
