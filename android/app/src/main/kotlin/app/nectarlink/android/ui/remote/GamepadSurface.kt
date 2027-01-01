// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.captionBar
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntSize
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalDarkColors
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.flow.collectLatest

/** Room for every label and more: with too little, each new layout measures them all again. */
internal const val PAD_LABELS = 32

/** The longest the pad goes on drawing after a change: its slowest motion, and some. */
private const val MOTION_AT_MOST_MS = 400L

/** Where a camera or a window's own bar takes a part of a screen of [size] pixels, for [PadLayout]. */
@Composable
internal fun rememberPadLayout(
    size: IntSize,
    scale: Float,
    overPicture: Boolean = false,
    arrangement: PadArrangement = PadArrangement.USUAL,
): PadLayout {
    val density = LocalDensity.current
    val topInset = WindowInsets.captionBar.getTop(density).toFloat()
    val cutouts = LocalView.current.cutouts()
    return remember(size, density.density, scale, cutouts, topInset, overPicture, arrangement) {
        PadLayout(size, density.density, scale, cutouts, topInset, overPicture, arrangement)
    }
}

private fun View.cutouts(): List<Rect> {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return emptyList()
    val rects = rootWindowInsets?.displayCutout?.boundingRects ?: return emptyList()
    return rects.map { Rect(it.left.toFloat(), it.top.toFloat(), it.right.toFloat(), it.bottom.toFloat()) }
}

/**
 * The on-screen pad: draws [pad] and calls [onTouch] with what the fingers hold each time that
 * changes, right from the touch. [pad] is read only while drawing, so a moving stick redraws and
 * composes nothing. It's filled while [live], and outlines while nothing pressed on it can play.
 * While it doesn't take touches ([takesTouches]) it holds nothing: it still fades out after its
 * controls were hidden, and a finger that lands meanwhile would never be seen lifting.
 * While a game makes the phone vibrate ([rumbling]) a press has no click of its own: Android would
 * end the game's vibration for it.
 *
 * Over the PC's picture it's drawn see-through, as solid as [overPicture] says (0 to 1), and while
 * it [letsThrough], touches go to the picture under it.
 */
@Composable
internal fun GamepadSurface(
    description: String,
    layout: PadLayout,
    live: Boolean,
    takesTouches: () -> Boolean,
    pad: () -> PadSnapshot,
    onTouch: (PadSnapshot) -> Unit,
    modifier: Modifier = Modifier,
    partway: Boolean = false,
    vibration: Boolean = true,
    onFirstTouch: () -> Unit = {},
    rumbling: () -> Boolean = { false },
    overPicture: Float? = null,
    letsThrough: Boolean = false,
) {
    val view = LocalView.current
    val density = LocalDensity.current.density
    val graphite = LocalGraphiteTheme.current
    val reduced = LocalReducedMotion.current
    val fonts = LocalAppFonts.current
    val colors = MaterialTheme.colorScheme
    val dark = LocalDarkColors.current
    val textMeasurer = rememberTextMeasurer(PAD_LABELS)
    val latestOnTouch by rememberUpdatedState(onTouch)
    val latestOnFirstTouch by rememberUpdatedState(onFirstTouch)
    val latestVibration by rememberUpdatedState(vibration)
    val latestRumbling by rememberUpdatedState(rumbling)
    val latestLive by rememberUpdatedState(live)
    val latestTakesTouches by rememberUpdatedState(takesTouches)

    // A new layout (the screen turned): fingers from before don't hold anything.
    val touches = remember(layout, partway) { PadTouches(layout, partway) }
    val motion = remember { PadMotion() }.also { it.reduced = reduced }
    val painter = remember(layout, colors, dark, overPicture, graphite, fonts, textMeasurer) {
        val look = if (overPicture != null) PadColors.overPicture(dark, overPicture) else PadColors.of(colors, graphite)
        PadPainter(layout, look, graphite, fonts, density, textMeasurer, motion)
    }
    // Bumped when a finger lands or lifts, so a stick's well follows the thumb at once.
    var landings by remember { mutableIntStateOf(0) }
    var frame by remember { mutableLongStateOf(0L) }
    val open = takesTouches()
    LaunchedEffect(open, touches) {
        if (!open) {
            touches.clear()
            landings++
            latestOnTouch(PadSnapshot())
        }
    }
    // Frames only while something moves: from each change until all of it has arrived.
    LaunchedEffect(motion) {
        snapshotFlow { Triple(pad(), landings, latestLive) }.collectLatest {
            val from = withFrameMillis { now -> now.also { frame = it } }
            var still = 0
            while (still < 2 && frame - from < MOTION_AT_MOST_MS) {
                withFrameMillis { frame = it }
                still = if (motion.moving) 0 else still + 1
            }
        }
    }

    Canvas(
        modifier
            // A thumb that comes in from the side plays, it doesn't go back or show the bars.
            .systemGestureExclusion()
            .semantics { contentDescription = description }
            .then(if (letsThrough) Modifier else Modifier.pointerInput(touches) {
                latestOnTouch(PadSnapshot())
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent()
                        if (!latestTakesTouches()) {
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
                                    latestOnFirstTouch()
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
                            if (latestVibration && latestLive && !latestRumbling()) {
                                padClick(before, after)?.let { view.performHapticFeedback(it) }
                            }
                        }
                    }
                }
            }),
    ) {
        // Read so a landing thumb redraws, whatever it holds.
        @Suppress("UNUSED_VARIABLE") val count = landings
        with(painter) { draw(pad(), touches, live, frame) }
    }
}

/**
 * What a finger feels when the pad goes from [before] to [after]: the strongest of what's newly
 * pressed, or null with nothing new. A stick clicked in is the strongest, a new direction on the
 * d-pad the lightest.
 */
internal fun padClick(before: PadSnapshot, after: PadSnapshot): Int? {
    val pressed = after.buttons and before.buttons.inv()
    val keys = pressed and (PadSnapshot.DPAD or PadSnapshot.LTHUMB or PadSnapshot.RTHUMB).inv()
    return when {
        pressed and (PadSnapshot.LTHUMB or PadSnapshot.RTHUMB) != 0 -> HapticFeedbackConstants.LONG_PRESS
        keys != 0 || (after.lt > 0 && before.lt == 0) || (after.rt > 0 && before.rt == 0) -> HapticFeedbackConstants.VIRTUAL_KEY
        pressed != 0 -> HapticFeedbackConstants.CLOCK_TICK
        else -> null
    }
}
