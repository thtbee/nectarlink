// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.Actions
import app.nectarlink.android.ui.remote.pages.PadGesture
import app.nectarlink.android.ui.remote.pages.PadOptions
import app.nectarlink.android.ui.remote.pages.Strip
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** From this text size a row of buttons with words on them doesn't fit on one line. */
internal const val WRAP_FROM_SCALE = 1.3f

/** How far one of TalkBack's actions moves the PC's pointer, in the PC's own pixels. */
internal const val POINTER_STEP = 60f

/**
 * The pad for TalkBack and switch access, which keep swipes and taps to themselves: activating
 * it does what a tap does, a long press what two fingers do, and its actions move the pointer a step at a time.
 * Scrolling is on the strip beside it.
 */
@Composable
internal fun touchpadActions(
    onButton: (String) -> Unit,
    onMove: (dx: Float, dy: Float) -> Unit,
    leftClick: String = stringResource(R.string.pc_mirror_left_click),
    rightClick: String = stringResource(R.string.pc_mirror_right_click),
): Modifier {
    val pad = stringResource(R.string.remote_mode_touchpad)
    val moves = listOf(
        stringResource(R.string.remote_pointer_left) to Offset(-POINTER_STEP, 0f),
        stringResource(R.string.remote_pointer_right) to Offset(POINTER_STEP, 0f),
        stringResource(R.string.remote_pointer_up) to Offset(0f, -POINTER_STEP),
        stringResource(R.string.remote_pointer_down) to Offset(0f, POINTER_STEP),
    )
    return Modifier.semantics {
        contentDescription = pad
        onClick(leftClick) {
            onButton("left")
            true
        }
        onLongClick(rightClick) {
            onButton("right")
            true
        }
        customActions = moves.map { (label, step) ->
            CustomAccessibilityAction(label) {
                onMove(step.x, step.y)
                true
            }
        }
    }
}

/** How a page uses its pad: its options, the gestures it changes and what does them. */
internal class PadUse(
    val options: PadOptions,
    val changed: Map<PadGesture, Act>,
    /** What a gesture does; where it's missing, what the PC's own touchpad would. */
    val onGesture: (PadGesture) -> Unit,
    val onArrow: (String) -> Unit,
    /** What the pad says at its bottom. */
    val hint: String,
    /** What a tap and a tap with two fingers are called, for TalkBack. */
    val tapName: String,
    val secondTapName: String,
)

/** Two or more fingers for these, so a pad without `input.gestures` has to tell them from a scroll. */
private val MANY_FINGERS = PadGesture.entries - setOf(PadGesture.TAP, PadGesture.HOLD, PadGesture.TAP_2)

/** Does [gesture] as it comes: a click, or the PC's own touchpad gesture. */
private fun Core.standardGesture(pcId: String, gesture: PadGesture, onStatus: (Core.RemoteAccess) -> Unit) = when (gesture) {
    PadGesture.TAP -> remoteButton(pcId, "left", "click", onStatus)
    PadGesture.TAP_2 -> remoteButton(pcId, "right", "click", onStatus)
    else -> Actions.of(gesture.standard)?.gesture?.let { remoteGesture(pcId, it, onStatus) } ?: Unit
}

/** The touchpad surface: moves, clicks, drags and scrolls the PC pointer, or what a page makes of it. */
@Composable
internal fun TouchpadSurface(
    pcId: String,
    core: Core,
    sensitivity: Float,
    onStatus: (Core.RemoteAccess) -> Unit,
    modifier: Modifier = Modifier,
    onDraggingChange: (Boolean) -> Unit = {},
    use: PadUse? = null,
) {
    var dragging by remember { mutableStateOf(false) }
    LaunchedEffect(dragging) { onDraggingChange(dragging) }
    DisposableEffect(Unit) { onDispose { onDraggingChange(false) } }
    var touchPoint by remember { mutableStateOf<Offset?>(null) }
    val initialGestures = remember(core, pcId) {
        core.state.value.device(pcId)?.has("input.gestures") == true
    }
    val gestures by remember(core, pcId) {
        core.state
            .map { it.device(pcId)?.has("input.gestures") == true }
            .distinctUntilChanged()
    }.collectAsStateWithLifecycle(initialGestures)
    val currentUse by rememberUpdatedState(use)
    val options = use?.options ?: PadOptions()
    val changed = use?.changed.orEmpty()
    val fingers = remember(core, pcId, gestures, options.moves, changed, use != null) {
        PadFingers(
            moves = options.moves,
            changed = changed,
            many = gestures || changed.keys.any { it in MANY_FINGERS },
            switcher = gestures && PadGesture.LEFT_3 !in changed && PadGesture.RIGHT_3 !in changed,
            onGesture = { gesture -> currentUse?.onGesture?.invoke(gesture) ?: core.standardGesture(pcId, gesture, onStatus) },
            onArrow = { arrow -> currentUse?.onArrow?.invoke(arrow) },
        )
    }
    val primaryColor = MaterialTheme.colorScheme.primary
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    val strip = @Composable {
        if (options.strip != Strip.HIDDEN) {
            ScrollWheelStrip(
                pcId = pcId,
                core = core,
                flipped = options.stripFlipped,
                modifier = Modifier.fillMaxHeight().width(34.dp),
            )
        }
    }
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (options.strip == Strip.LEFT) strip()
        // The magnifier's pill sits over the pad's corner as a sibling, so its
        // taps never reach the PC as clicks.
        Box(Modifier.weight(1f).fillMaxHeight()) {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                border = BorderStroke(
                    width = if (dragging) 2.dp else 1.dp,
                    color = if (dragging) primaryColor else outlineColor,
                ),
                modifier = Modifier
                    .fillMaxSize()
                    .then(
                        touchpadActions(
                            onButton = { fingers.onGesture(if (it == "left") PadGesture.TAP else PadGesture.TAP_2) },
                            onMove = { dx, dy -> core.remoteMove(pcId, dx, dy) },
                            leftClick = use?.tapName ?: stringResource(R.string.pc_mirror_left_click),
                            rightClick = use?.secondTapName ?: stringResource(R.string.pc_mirror_right_click),
                        ),
                    )
                    .pointerInput(pcId, sensitivity, fingers) {
                        touchpadGestures(
                            pcId = pcId,
                            core = core,
                            sensitivity = sensitivity,
                            onStatus = onStatus,
                            onTouch = { touchPoint = it },
                            onDragging = { dragging = it },
                            fingers = fingers,
                        )
                    },
            ) {
                Box(Modifier.fillMaxSize()) {
                    Canvas(Modifier.fillMaxSize()) {
                        touchPoint?.let { pt ->
                            drawCircle(
                                color = primaryColor.copy(alpha = 0.22f),
                                radius = 28.dp.toPx(),
                                center = pt,
                            )
                            drawCircle(
                                color = primaryColor.copy(alpha = 0.65f),
                                radius = 6.dp.toPx(),
                                center = pt,
                            )
                        }
                    }
                    Text(
                        use?.hint ?: stringResource(R.string.remote_touchpad_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(horizontal = 20.dp, vertical = 14.dp),
                    )
                }
            }
            if (options.zoomButtons) MagnifierControls(
                pcId = pcId,
                core = core,
                onStatus = onStatus,
                modifier = Modifier.align(Alignment.TopEnd).padding(8.dp),
            )
        }
        if (options.strip != Strip.LEFT) strip()
    }
}
