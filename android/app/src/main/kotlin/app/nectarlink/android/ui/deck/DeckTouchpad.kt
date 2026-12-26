// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.deck

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.home.ButtonLabel
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.ToolTitle
import app.nectarlink.android.ui.remote.ControlBlocked
import app.nectarlink.android.ui.remote.OfflineWakeBanner
import app.nectarlink.android.ui.remote.TouchpadSurface
import app.nectarlink.android.ui.remote.WRAP_FROM_SCALE
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor
import app.nectarlink.core.DeckTile

private const val KIND_TOUCHPAD = "touchpad"

/** A tile that opens the touchpad here (#1704). The PC has nothing to run for it, so it's never pressed there. */
internal fun opensTouchpad(tile: DeckTile): Boolean = tile.kind == KIND_TOUCHPAD

/** What the touchpad over Deck shows: itself, or why the PC wouldn't follow it. */
internal enum class DeckTouchpadState { Ready, Offline, Denied, Unsupported }

internal fun deckTouchpadState(online: Boolean, access: Core.RemoteAccess): DeckTouchpadState = when {
    !online -> DeckTouchpadState.Offline
    access == Core.RemoteAccess.Denied -> DeckTouchpadState.Denied
    access == Core.RemoteAccess.Unsupported -> DeckTouchpadState.Unsupported
    // Offline here is one command that didn't get through: the PC is connected.
    else -> DeckTouchpadState.Ready
}

/** Whether the PC turned control down, for whichever reason: worth asking which. */
internal fun isBlocked(access: Core.RemoteAccess): Boolean =
    access == Core.RemoteAccess.Denied || access == Core.RemoteAccess.Unsupported

/**
 * What to go by once the PC was asked ([found]) after [was]. A PC that takes no pointer at all can
 * still say yes for its tiles: then the press that was turned down is right, until the touchpad is
 * [opened] or closed again.
 */
internal fun accessAfter(was: Core.RemoteAccess, found: Core.RemoteAccess, opened: Boolean): Core.RemoteAccess =
    if (!opened && was == Core.RemoteAccess.Unsupported && found == Core.RemoteAccess.Allowed) was else found

/**
 * The panel's size in the room Deck has. Upright it leaves the top of Deck in sight, with more of
 * its height when text is large; sideways it takes the height there is, short of the full width.
 */
internal fun deckTouchpadSize(room: DpSize, fontScale: Float): DpSize {
    if (room.width > room.height) {
        val width = min(room.width * 0.72f, 640.dp).coerceAtLeast(min(room.width, 360.dp))
        return DpSize(width, min(room.height, 440.dp))
    }
    val large = fontScale >= WRAP_FROM_SCALE
    val height = min(room.height * (if (large) 0.8f else 0.66f), if (large) 620.dp else 520.dp)
        .coerceAtLeast(min(room.height, 360.dp))
    return DpSize(min(room.width, 560.dp), height)
}

/** Under this height the pad keeps the room: a tap and a two-finger tap click as well. */
private val ROOM_FOR_BUTTONS = 240.dp

/**
 * A small touchpad for the PC over Deck (#1704): Control PC's own pad and mouse buttons, with the
 * permission Control PC asks for. The X and Back lead to the same Deck page. A tap beside it does
 * nothing: a thumb that misses the pad mustn't close it, or press a tile behind it.
 *
 * It's drawn in Deck's window, not a dialog's, so full screen stays full screen and touches here
 * keep the display on as they do on Deck.
 */
@Composable
internal fun DeckTouchpad(
    visible: Boolean,
    device: Device,
    core: Core,
    sensitivity: Float,
    access: Core.RemoteAccess,
    onStatus: (Core.RemoteAccess) -> Unit,
    onClose: () -> Unit,
    /** The system bar the panel stays clear of. */
    bottomInset: Dp = 0.dp,
) {
    DeckTouchpadPanel(
        visible = visible,
        pcName = device.name,
        online = device.online,
        state = deckTouchpadState(device.online, access),
        onButton = { button -> core.remoteButton(device.id, button, "click", onStatus) },
        onClose = onClose,
        bottomInset = bottomInset,
        offline = { OfflineWakeBanner(device = device, onWake = { core.wake(device.id) }) },
        pad = { modifier ->
            TouchpadSurface(
                pcId = device.id,
                core = core,
                sensitivity = sensitivity,
                onStatus = onStatus,
                modifier = modifier,
            )
        },
    )
}

/** [DeckTouchpad] apart from the core, for its tests. */
@Composable
internal fun DeckTouchpadPanel(
    visible: Boolean,
    pcName: String,
    online: Boolean,
    state: DeckTouchpadState,
    onButton: (String) -> Unit,
    onClose: () -> Unit,
    bottomInset: Dp = 0.dp,
    offline: @Composable () -> Unit,
    pad: @Composable (Modifier) -> Unit,
) {
    val reducedMotion = LocalReducedMotion.current
    if (visible) BackHandler(onBack = onClose)
    AnimatedVisibility(
        visible = visible,
        enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(160)) + scaleIn(tween(200), initialScale = 0.97f),
        exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(120)),
    ) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .background(glassModalScrimColor())
                .pointerInput(Unit) { detectTapGestures { } }
                .padding(start = 12.dp, top = 12.dp, end = 12.dp, bottom = 12.dp + bottomInset),
        ) {
            val size = deckTouchpadSize(DpSize(maxWidth, maxHeight), LocalDensity.current.fontScale)
            Panel(
                pcName = pcName,
                online = online,
                state = state,
                roomForButtons = size.height >= ROOM_FOR_BUTTONS,
                onButton = onButton,
                onClose = onClose,
                offline = offline,
                pad = pad,
                modifier = Modifier
                    .align(if (maxWidth > maxHeight) Alignment.Center else Alignment.BottomCenter)
                    .size(size),
            )
        }
    }
}

@Composable
private fun Panel(
    pcName: String,
    online: Boolean,
    state: DeckTouchpadState,
    roomForButtons: Boolean,
    onButton: (String) -> Unit,
    onClose: () -> Unit,
    offline: @Composable () -> Unit,
    pad: @Composable (Modifier) -> Unit,
    modifier: Modifier = Modifier,
) {
    val title = stringResource(R.string.remote_mode_touchpad)
    // A keyboard or a D-pad starts at the X and stays in the panel.
    val closeFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        withFrameNanos { }
        runCatching { closeFocus.requestFocus() }
    }
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = if (LocalGlassTheme.current) glassModalContainerColor() else MaterialTheme.colorScheme.surface,
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = modifier
            .semantics {
                paneTitle = title
                isTraversalGroup = true
            }
            .focusProperties { onExit = { cancelFocusChange() } }
            .focusGroup(),
    ) {
        Column(
            modifier = Modifier.fillMaxSize().padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(start = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ToolTitle(tool = title, deviceName = pcName, online = online, modifier = Modifier.weight(1f))
                IconButton(onClick = onClose, modifier = Modifier.focusRequester(closeFocus)) {
                    Icon(
                        painter = painterResource(NectarIcons.Close),
                        contentDescription = stringResource(R.string.deck_touchpad_close),
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
            when (state) {
                DeckTouchpadState.Ready -> {
                    // A swipe that starts near the screen's edge moves the pointer, it doesn't go back.
                    pad(Modifier.weight(1f).fillMaxWidth().systemGestureExclusion())
                    if (roomForButtons) MouseButtons(onButton)
                }
                DeckTouchpadState.Offline -> Box(
                    modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
                    contentAlignment = Alignment.Center,
                ) { offline() }
                DeckTouchpadState.Denied -> ControlBlocked(
                    title = stringResource(R.string.remote_denied_title, pcName),
                    text = stringResource(R.string.remote_denied_text, pcName),
                    modifier = Modifier.weight(1f),
                )
                DeckTouchpadState.Unsupported -> ControlBlocked(
                    title = null,
                    text = stringResource(R.string.remote_unsupported_text, pcName),
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

/** Left, middle and right, from left to right in every language, like the mouse's own. */
@Composable
private fun MouseButtons(onButton: (String) -> Unit) {
    val padding = PaddingValues(horizontal = 6.dp, vertical = 6.dp)
    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Absolute.spacedBy(6.dp)) {
        val button = Modifier.weight(1f).heightIn(min = 48.dp)
        FilledTonalButton(onClick = { onButton("left") }, contentPadding = padding, modifier = button) {
            ButtonLabel(stringResource(R.string.remote_left_click))
        }
        OutlinedButton(onClick = { onButton("middle") }, contentPadding = padding, modifier = button) {
            ButtonLabel(stringResource(R.string.remote_middle_click))
        }
        FilledTonalButton(onClick = { onButton("right") }, contentPadding = padding, modifier = button) {
            ButtonLabel(stringResource(R.string.remote_right_click))
        }
    }
}
