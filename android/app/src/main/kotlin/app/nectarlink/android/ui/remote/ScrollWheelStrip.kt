// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core

/**
 * A narrow strip beside the touchpad and air mouse pads that works as a scroll
 * wheel: drag up or down to scroll on the PC. The wheel glyph rides the track
 * while dragging and snaps back to the middle on release.
 */
@Composable
fun ScrollWheelStrip(
    pcId: String,
    core: Core,
    modifier: Modifier = Modifier,
    /** Scrolls the other way round. */
    flipped: Boolean = false,
) {
    val way = if (flipped) -1f else 1f
    var dragging by remember { mutableStateOf(false) }
    var wheelOffset by remember { mutableFloatStateOf(0f) }
    val primaryColor = MaterialTheme.colorScheme.primary
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    val surfaceColor = MaterialTheme.colorScheme.surfaceContainerHigh
    val stripDesc = stringResource(R.string.remote_scroll_strip)
    val scrollUpLabel = stringResource(R.string.remote_scroll_up)
    val scrollDownLabel = stringResource(R.string.remote_scroll_down)
    Surface(
        shape = MaterialTheme.shapes.large,
        color = surfaceColor,
        border = BorderStroke(
            width = if (dragging) 2.dp else 1.dp,
            color = if (dragging) primaryColor else outlineColor,
        ),
        modifier = modifier
            .semantics {
                contentDescription = stripDesc
                // TalkBack can't drag the strip: one notch per action instead.
                customActions = listOf(
                    CustomAccessibilityAction(scrollUpLabel) {
                        core.remoteScroll(pcId, 0f, -1f, fast = true)
                        true
                    },
                    CustomAccessibilityAction(scrollDownLabel) {
                        core.remoteScroll(pcId, 0f, 1f, fast = true)
                        true
                    },
                )
            }
            .pointerInput(pcId, way) {
                // Same reference density as the touchpad, so the strip scrolls
                // the same amount on every phone's screen.
                val toReference = TOUCHPAD_REFERENCE_DENSITY / density
                val wheelH = 20.dp.toPx()
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    down.consume()
                    // Per drag, so the glyph's travel follows the strip after a rotation or resize.
                    val maxTravel = ((size.height - 24.dp.toPx() - wheelH) / 2f).coerceAtLeast(0f)
                    dragging = true
                    var accum = 0f
                    while (true) {
                        val event = awaitPointerEvent()
                        // Follow the finger that started the drag; a second finger doesn't take over.
                        val change = event.changes.firstOrNull { it.id == down.id && it.pressed } ?: break
                        val d = change.positionChange()
                        change.consume()
                        accum += d.y * toReference
                        wheelOffset = (wheelOffset + d.y).coerceIn(-maxTravel, maxTravel)
                        val notches = scrollWheelNotches(accum)
                        if (notches != 0f) {
                            core.remoteScroll(pcId, 0f, notches * way, fast = true)
                            accum = 0f
                        }
                    }
                    dragging = false
                    wheelOffset = 0f
                }
            },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val cx = size.width / 2f
            val h = size.height
            val wheelH = 20.dp.toPx()
            // Track
            drawLine(
                color = outlineColor.copy(alpha = 0.55f),
                start = Offset(cx, 10.dp.toPx()),
                end = Offset(cx, h - 10.dp.toPx()),
                strokeWidth = 2.dp.toPx(),
            )
            // The wheel: a rounded body with a notch cut near its top.
            val wheelW = 12.dp.toPx()
            val top = h / 2f + wheelOffset - wheelH / 2f
            drawRoundRect(
                color = if (dragging) primaryColor.copy(alpha = 0.9f) else outlineColor.copy(alpha = 0.8f),
                cornerRadius = CornerRadius(6.dp.toPx()),
                topLeft = Offset(cx - wheelW / 2f, top),
                size = Size(wheelW, wheelH),
            )
            drawLine(
                color = surfaceColor,
                start = Offset(cx - 4.dp.toPx(), top + 6.dp.toPx()),
                end = Offset(cx + 4.dp.toPx(), top + 6.dp.toPx()),
                strokeWidth = 2.dp.toPx(),
            )
        }
    }
}
