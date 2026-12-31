// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalDarkColors
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import kotlin.math.roundToInt

/**
 * The pad while somebody arranges it: a part is dragged to its place, and a tap on one brings its size
 * and Hide to the bar at the top. Nothing is pressed on the PC meanwhile. [draft] is as it is now and
 * [saved] as it was; [onDone] saves, [onClose] leaves it as it was.
 *
 * With [overPicture] it lies over the PC's picture, as solid as that says.
 */
@Composable
internal fun PadArranger(
    draft: PadArrangement,
    onDraft: (PadArrangement) -> Unit,
    saved: PadArrangement,
    scale: Float,
    overPicture: Float?,
    onDone: () -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var size by remember { mutableStateOf(IntSize.Zero) }
    var picked by remember { mutableStateOf<PadPart?>(null) }
    // What Reset took away, until the next change.
    var before by remember { mutableStateOf<PadArrangement?>(null) }
    var asking by remember { mutableStateOf(false) }
    val usual = rememberPadLayout(size, scale, overPicture != null)
    val layout = rememberPadLayout(size, scale, overPicture != null, draft)
    val latestLayout by rememberUpdatedState(layout)
    val title = stringResource(R.string.desk_customize)

    fun change(next: PadArrangement?) {
        if (next == null || next == draft) return
        before = null
        onDraft(next)
    }
    // The drag below outlives many of these.
    val latestChange by rememberUpdatedState<(PadArrangement?) -> Unit>(::change)
    BackHandler { if (draft == saved) onClose() else asking = true }

    Box(modifier.fillMaxSize().onSizeChanged { size = it }.semantics { paneTitle = title }) {
        if (size == IntSize.Zero) return@Box
        Box(if (asking) Modifier.fillMaxSize().clearAndSetSemantics {} else Modifier.fillMaxSize()) {
            ArrangedPad(
                usual, layout, overPicture, picked,
                Modifier.systemGestureExclusion().pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        val part = latestLayout.partAt(down.position)
                        picked = part
                        if (part == null) return@awaitEachGesture
                        // From the part's middle, so it doesn't jump under the finger.
                        val hold = down.position - latestLayout.bounds(part).center
                        val moving = awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } ?: return@awaitEachGesture
                        latestChange(latestLayout.moved(part, moving.position - hold))
                        drag(moving.id) {
                            latestChange(latestLayout.moved(part, it.position - hold))
                            it.consume()
                        }
                    }
                },
            )
            for (part in PadPart.entries) PartForTalkBack(part, layout, ::change)
            val onPicture = overPicture != null
            MaterialTheme(colorScheme = if (onPicture) LocalDarkColors.current else MaterialTheme.colorScheme) {
                val hint = picked?.let { "${it.spoken()} · ${draft[it].size}%" } ?: stringResource(R.string.gamepad_customize_hint)
                GamepadMessage(
                    null, hint, waiting = false,
                    Modifier
                        .align(Alignment.TopCenter)
                        // Between Home and what's lower: on a small phone Back and Start are right under the bar.
                        .offset { IntOffset(0, (size.height * 0.48f).roundToInt()) }
                        .background(
                            MaterialTheme.colorScheme.surface.copy(alpha = 0.86f),
                            RoundedCornerShape(if (LocalGraphiteTheme.current) 3.dp else 14.dp),
                        )
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                )
                BarFrame(
                    strength = overPicture ?: 1f,
                    line = if (onPicture) Color.White.copy(alpha = 0.3f) else MaterialTheme.colorScheme.outlineVariant,
                    modifier = Modifier.align(Alignment.TopCenter).offset { IntOffset(0, layout.barTop.roundToInt()) },
                ) {
                    val part = picked
                    if (part == null) {
                        val undo = before
                        BarWord(
                            stringResource(if (undo != null) R.string.home_undo else R.string.home_reset),
                            enabled = undo != null || !draft.isUsual,
                        ) {
                            before = if (undo != null) null else draft
                            onDraft(undo ?: PadArrangement.USUAL)
                        }
                        BarWord(stringResource(R.string.action_done), onClick = onDone)
                    } else {
                        val smaller = layout.resized(part, larger = false)
                        val larger = layout.resized(part, larger = true)
                        val hidden = layout.isHidden(part)
                        BarButton(stringResource(R.string.home_make_smaller), NectarIcons.ZoomOut, enabled = smaller != null) { change(smaller) }
                        BarButton(stringResource(R.string.home_make_larger), NectarIcons.ZoomIn, enabled = larger != null) { change(larger) }
                        BarButton(
                            stringResource(if (hidden) R.string.desk_show else R.string.home_hide),
                            if (hidden) NectarIcons.Visibility else NectarIcons.VisibilityOff,
                        ) { change(layout.hidden(part, !hidden)) }
                        BarButton(stringResource(R.string.action_done), NectarIcons.Check, onClick = onDone)
                    }
                }
            }
        }
        if (asking) {
            BackHandler { asking = false }
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.32f))
                    .pointerInput(Unit) { detectTapGestures { asking = false } }
                    .padding(12.dp),
            ) {
                PadCard(Modifier.pointerInput(Unit) { detectTapGestures {} }) {
                    CardTitle(stringResource(R.string.gamepad_save_changes))
                    FlowRow(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onClose) { Text(stringResource(R.string.gamepad_discard)) }
                        Button(onClick = onDone) { Text(stringResource(R.string.chat_save)) }
                    }
                }
            }
        }
    }
}

@Composable
private fun PadPart.spoken(): String = if (title != 0) stringResource(title) else print

/** The pad at rest, filled as it plays, with a line round the [picked] part and outlines for hidden ones. */
@Composable
private fun ArrangedPad(usual: PadLayout, layout: PadLayout, overPicture: Float?, picked: PadPart?, modifier: Modifier) {
    val graphite = LocalGraphiteTheme.current
    val fonts = LocalAppFonts.current
    val dark = LocalDarkColors.current
    val colors = MaterialTheme.colorScheme
    val density = LocalDensity.current.density
    val measurer = rememberTextMeasurer(PAD_LABELS)
    val look = remember(colors, dark, overPicture, graphite) {
        if (overPicture != null) PadColors.overPicture(dark, overPicture) else PadColors.of(colors, graphite)
    }
    // Made for the usual pad, so a part being dragged only draws it anew.
    val painter = remember(usual, look, graphite, fonts, measurer) {
        PadPainter(usual, look, graphite, fonts, density, measurer, PadMotion().apply { reduced = true })
    }
    Canvas(modifier.fillMaxSize()) {
        with(painter) { draw(PadSnapshot(), touches = null, live = true, time = 0L, arranged = layout, arranging = true) }
        if (picked != null) {
            val around = layout.bounds(picked).inflate(3f * density)
            // A disc has all its corners round.
            val round = if (picked <= PadPart.RT) 16f * layout.u else around.width / 2f
            drawRoundRect(
                look.pressed, around.topLeft, around.size,
                CornerRadius(if (graphite && picked <= PadPart.RT) 4f * density else round),
                Stroke(2f * density),
            )
        }
    }
}

/** What TalkBack finds of [part]: its name, size and all that can be done with it, in its place. */
@Composable
private fun BoxScope.PartForTalkBack(part: PadPart, layout: PadLayout, onChange: (PadArrangement?) -> Unit) {
    val res = LocalResources.current
    val density = LocalDensity.current
    val name = part.spoken()
    val hidden = layout.isHidden(part)
    val bounds = layout.bounds(part)
    val percent = "${layout.arrangement[part].size}%"
    val state = if (hidden) "${res.getString(R.string.pages_hidden)}, $percent" else percent
    fun action(label: Int, next: () -> PadArrangement?) = CustomAccessibilityAction(res.getString(label)) {
        val arranged = next()
        onChange(arranged)
        arranged != null && arranged != layout.arrangement
    }
    Box(
        Modifier
            .align(AbsoluteAlignment.TopLeft)
            .absoluteOffset { IntOffset(bounds.left.roundToInt(), bounds.top.roundToInt()) }
            .size(with(density) { bounds.width.toDp() }, with(density) { bounds.height.toDp() })
            .semantics {
                contentDescription = name
                stateDescription = state
                customActions = listOf(
                    action(R.string.gamepad_move_left) { layout.nudged(part, -1, 0) },
                    action(R.string.gamepad_move_right) { layout.nudged(part, 1, 0) },
                    action(R.string.home_move_up) { layout.nudged(part, 0, -1) },
                    action(R.string.home_move_down) { layout.nudged(part, 0, 1) },
                    action(R.string.home_make_smaller) { layout.resized(part, larger = false) },
                    action(R.string.home_make_larger) { layout.resized(part, larger = true) },
                    action(if (hidden) R.string.desk_show else R.string.home_hide) { layout.hidden(part, !hidden) },
                )
            },
    )
}

/** A word in the bar, as wide as two of its icons: two of these are as wide as the four of a part. */
@Composable
private fun BarWord(text: String, enabled: Boolean = true, onClick: () -> Unit) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(width = (PadLayout.BAR_HEIGHT * 2f).dp, height = PadLayout.BAR_HEIGHT.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .alpha(if (enabled) 1f else 0.38f)
            .padding(horizontal = 6.dp),
    ) {
        CompositionLocalProvider(
            LocalContentColor provides MaterialTheme.colorScheme.onSurface,
            LocalTextStyle provides MaterialTheme.typography.labelLarge,
        ) { FitLabel(text) }
    }
}
