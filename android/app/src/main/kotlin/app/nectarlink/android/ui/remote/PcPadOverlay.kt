// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.rememberTouchExploration
import app.nectarlink.android.ui.theme.LocalDarkColors
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlin.math.roundToInt

/** What fills the screen over the PC's picture while its Gamepad is open. */
internal enum class PcPadShows {
    /** The pad. */
    PAD,

    /** The picture takes the mouse; only the bar is there. */
    MOUSE,

    /** Nothing: somebody types, or hid the controls. */
    NOTHING,
}

/**
 * The Gamepad over the PC's picture in full screen: the pad, see-through, and a bar at the top that
 * swaps it for the mouse or the phone's keyboard. The viewer under it keeps the controller plugged in
 * and moves the pointer. [access] is what the PC said, as for [GamepadContent].
 *
 * What lies on the picture has the theme's dark colours in every mode; cards and options follow the theme.
 */
@Composable
internal fun PcPadOverlay(
    pcName: String,
    shows: PcPadShows,
    access: Core.PadAccess?,
    /** Windows asks something, or the PC is locked: the viewer says so itself, and nothing is sent. */
    held: Boolean,
    controllerName: String?,
    choosing: Boolean,
    onChoosing: (Boolean) -> Unit,
    pad: () -> PadSnapshot,
    onTouch: (PadSnapshot) -> Unit,
    onPad: () -> Unit,
    onMouse: () -> Unit,
    onKeyboard: () -> Unit,
    onRightClick: () -> Unit,
    onEscape: () -> Unit,
    /** A finger moves the pointer now: the bar steps back, so what's under it can be seen. */
    pointing: Boolean,
    options: GamepadOptions,
    onOptions: (GamepadOptions) -> Unit,
    autoHide: Boolean,
    onAutoHide: (Boolean) -> Unit,
    onHideControls: () -> Unit,
    onRetry: () -> Unit,
    onOpenDownload: () -> Unit,
    onLeave: () -> Unit,
    rumbling: () -> Boolean = { false },
    /** The parts as somebody arranges them now, or null while nobody does. */
    draft: PadArrangement? = null,
    onDraft: (PadArrangement?) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    if (draft != null) {
        PadArranger(
            draft = draft,
            onDraft = onDraft,
            saved = options.arrangementOverPicture,
            scale = options.size / 100f,
            overPicture = options.visibility / 100f,
            onDone = {
                onOptions(options.copy(arrangementOverPicture = draft))
                onDraft(null)
            },
            onClose = { onDraft(null) },
            modifier = modifier,
        )
        return
    }
    val reducedMotion = LocalReducedMotion.current
    val enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180))
    val exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(180))
    val padUp = shows == PcPadShows.PAD
    val live = access == Core.PadAccess.Allowed && !held
    val takesTouches by rememberUpdatedState(padUp && !choosing && !held)
    var size by remember { mutableStateOf(IntSize.Zero) }
    val layout = rememberPadLayout(size, options.size / 100f, overPicture = true, options.arrangementOverPicture)
    val title = stringResource(R.string.gamepad_title, pcName)
    BackHandler(enabled = choosing) { onChoosing(false) }

    Box(modifier.fillMaxSize().onSizeChanged { size = it }) {
        if (size == IntSize.Zero) return@Box
        // Behind the options there's nothing to read or press.
        Box(if (choosing) Modifier.fillMaxSize().clearAndSetSemantics {} else Modifier.fillMaxSize()) {
            AnimatedVisibility(visible = padUp, enter = enter, exit = exit, modifier = Modifier.fillMaxSize()) {
                GamepadSurface(
                    description = title,
                    layout = layout,
                    live = live,
                    takesTouches = { takesTouches },
                    pad = pad,
                    onTouch = onTouch,
                    partway = options.partway,
                    vibration = options.vibration,
                    onFirstTouch = { if (live && !options.introSeen) onOptions(options.copy(introSeen = true)) },
                    rumbling = rumbling,
                    overPicture = options.visibility / 100f,
                    letsThrough = !padUp,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            MaterialTheme(colorScheme = LocalDarkColors.current) {
                if (padUp && !held) {
                    PadMessage(
                        access, pcName,
                        intro = controllerName == null && !options.introSeen,
                        Modifier
                            .align(Alignment.TopCenter)
                            .offset { IntOffset(0, layout.wordsTop.roundToInt()) }
                            .background(Color.Black.copy(alpha = 0.86f), RoundedCornerShape(if (LocalGraphiteTheme.current) 3.dp else 14.dp))
                            .padding(horizontal = 14.dp, vertical = 8.dp),
                    )
                }
                AnimatedVisibility(
                    visible = shows != PcPadShows.NOTHING,
                    enter = enter,
                    exit = exit,
                    modifier = Modifier.align(Alignment.TopCenter).offset { IntOffset(0, layout.barTop.roundToInt()) },
                ) {
                    PadBar(
                        mouse = shows == PcPadShows.MOUSE,
                        optionsLabel = stringResource(R.string.gamepad_options, pcName),
                        strength = options.visibility / 100f,
                        faint = pointing,
                        onPad = onPad,
                        onMouse = onMouse,
                        onKeyboard = onKeyboard,
                        onRightClick = onRightClick,
                        onEscape = onEscape,
                        onOptions = { onChoosing(true) },
                    )
                }
            }
            if (padUp && (access == Core.PadAccess.Denied || access == Core.PadAccess.DriverMissing || access == Core.PadAccess.Failed)) {
                GamepadCard(access, pcName, onRetry, onOpenDownload, onLeave, Modifier.align(Alignment.Center).padding(12.dp))
            }
        }
        AnimatedVisibility(visible = choosing, enter = enter, exit = exit) {
            GamepadOptionsPanel(
                title = title,
                options = options,
                onOptions = onOptions,
                autoHide = autoHide.takeIf { controllerName != null },
                onAutoHide = onAutoHide,
                onHideControls = {
                    onChoosing(false)
                    onHideControls()
                },
                onLeave = onLeave,
                onDone = { onChoosing(false) },
                onCustomize = {
                    onChoosing(false)
                    onDraft(options.arrangementOverPicture)
                },
                overPicture = true,
            )
        }
    }
}

/** Gamepad, Mouse, Keyboard and ⋮, each 48 dp to touch, and with the mouse its right click and Esc. */
@Composable
private fun PadBar(
    mouse: Boolean,
    optionsLabel: String,
    strength: Float,
    faint: Boolean,
    onPad: () -> Unit,
    onMouse: () -> Unit,
    onKeyboard: () -> Unit,
    onRightClick: () -> Unit,
    onEscape: () -> Unit,
    onOptions: () -> Unit,
) {
    // Under TalkBack it stays as it is: a finger there looks for it.
    val explored = rememberTouchExploration()
    val away = faint && !explored
    val alpha by animateFloatAsState(if (away) 0.3f else 1f, tween(if (LocalReducedMotion.current) 0 else 150), label = "padBar")
    BarFrame(strength, line = Color.White.copy(alpha = 0.3f), Modifier.alpha(alpha)) {
        BarButton(stringResource(R.string.gamepad_open), NectarIcons.Gamepad, picked = !mouse, onClick = onPad)
        BarButton(stringResource(R.string.pc_mirror_mode_mouse), NectarIcons.MouseCursorFilled, picked = mouse, onClick = onMouse)
        BarButton(stringResource(R.string.pc_mirror_keyboard), NectarIcons.forKeyboard(false), onClick = onKeyboard)
        if (mouse) {
            BarButton(stringResource(R.string.pc_mirror_right_click), NectarIcons.RightClick, onClick = onRightClick)
            BarButton(stringResource(R.string.remote_key_esc_desc), icon = null, onClick = onEscape)
        }
        BarButton(optionsLabel, NectarIcons.MoreVertical, onClick = onOptions)
    }
}

/** What the bar's buttons lie on, 48 dp high: the theme's surface, as solid as [strength], with a [line] around it. */
@Composable
internal fun BarFrame(strength: Float, line: Color, modifier: Modifier = Modifier, buttons: @Composable () -> Unit) {
    val shape = RoundedCornerShape(if (LocalGraphiteTheme.current) 3.dp else 20.dp)
    Box(modifier.height(PadLayout.BAR_HEIGHT.dp)) {
        Box(
            Modifier
                .matchParentSize()
                .padding(vertical = 4.dp)
                .background(MaterialTheme.colorScheme.surface.copy(alpha = strength), shape)
                .border(1.dp, line, shape),
        )
        Row { buttons() }
    }
}

/** One of the bar's buttons; without an [icon] it's Esc, in letters. [picked] is null for one that isn't a choice. */
@Composable
internal fun BarButton(
    description: String,
    @DrawableRes icon: Int?,
    picked: Boolean? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val ink = if (picked == true) colors.onPrimary else colors.onSurface
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(PadLayout.BAR_HEIGHT.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .alpha(if (enabled) 1f else 0.38f)
            .semantics(mergeDescendants = true) {
                contentDescription = description
                if (picked != null) selected = picked
            },
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .size(width = 42.dp, height = 34.dp)
                .background(
                    if (picked == true) colors.primary else Color.Transparent,
                    RoundedCornerShape(if (LocalGraphiteTheme.current) 2.dp else 17.dp),
                ),
        ) {
            if (icon != null) {
                Icon(painterResource(icon), contentDescription = null, tint = ink, modifier = Modifier.size(NectarIconSize.Md))
            } else {
                Text(
                    stringResource(R.string.remote_key_esc),
                    color = ink,
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    softWrap = false,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }
        }
    }
}

/** Says when a finger is on what this is on, and when none is any more, without taking it from anything. */
internal fun Modifier.watchFinger(onFinger: (Boolean) -> Unit): Modifier = pointerInput(Unit) {
    try {
        awaitPointerEventScope {
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                onFinger(event.changes.any { it.pressed })
            }
        }
    } finally {
        onFinger(false)
    }
}
