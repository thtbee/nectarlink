// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Activity
import android.content.pm.ActivityInfo
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.KeepScreenOn
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.delay
import java.util.concurrent.atomic.AtomicReference

/** How often the controller is sent again while nothing changes, so the PC knows it's still held. */
private const val PAD_REPEAT_MS = 100L

/**
 * Landscape, turned the way the phone's rotation lock allows: lying down doesn't flip the pad in
 * the middle of a game. With a controller attached the sensor decides, because a clip-on one holds
 * the phone one way round, which the lock would show upside down. (From Android 16, a large screen
 * may stay in portrait: [PadLayout] fits that too.)
 */
internal fun gamepadOrientation(hasController: Boolean): Int =
    if (hasController) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE

/**
 * The phone as a game controller for [device] (#442, #1308): landscape, full screen, with two
 * sticks, a d-pad, A B X Y, bumpers, triggers, Back, Home and Start. The PC sees an Xbox
 * controller. Each finger works on its own, so thumbs on a stick and a button at once work,
 * and an attached physical USB-C or Bluetooth controller drives the same virtual gamepad.
 */
@Composable
internal fun GamepadScreen(device: Device, core: Core, onClose: () -> Unit) {
    val context = LocalContext.current
    val view = LocalView.current
    val reducedMotion = LocalReducedMotion.current
    BackHandler(onBack = onClose)

    // Landscape and the whole screen while it's open.
    DisposableEffect(view) {
        val activity = context as? Activity
        val previous = activity?.requestedOrientation
        val bars = activity?.window?.let { WindowCompat.getInsetsController(it, view) }
        bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.hide(WindowInsetsCompat.Type.systemBars())
        onDispose {
            bars?.show(WindowInsetsCompat.Type.systemBars())
            if (previous != null) activity.requestedOrientation = previous
        }
    }

    var touchPad by remember { mutableStateOf(PadSnapshot()) }
    var physicalPad by remember { mutableStateOf(PadSnapshot()) }
    val touchRef = remember { AtomicReference(PadSnapshot()) }
    val physicalRef = remember { AtomicReference(PadSnapshot()) }
    val effectivePad = touchPad.merge(physicalPad)
    var access by remember(device.id) { mutableStateOf<Core.PadAccess?>(null) }
    var attempt by remember { mutableIntStateOf(0) }

    var controlsHidden by remember { mutableStateOf(false) }
    var autoHidden by remember { mutableStateOf(false) }
    var revealedManuallyAtMs by remember { mutableLongStateOf(0L) }
    val autoHide by remember(context) { GamepadPrefs.autoHideControls(context) }.collectAsStateWithLifecycle()
    val currentAutoHide by rememberUpdatedState(autoHide)
    val currentControlsHidden by rememberUpdatedState(controlsHidden)

    // Plug the controller in, and keep asking while visible and the PC hasn't allowed it yet.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val blocked = padBlockedBy(device.link)
    LaunchedEffect(device.id, blocked, attempt, lifecycle) {
        if (blocked != null) {
            access = blocked
            return@LaunchedEffect
        }
        access = null
        // Back on screen, the last answer stays up while it plugs in again (no flash).
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            keepPadPluggedIn(
                plugIn = { core.remotePadPlugIn(device.id, touchRef.get().merge(physicalRef.get())) },
                check = { core.remoteCheck(device.id) },
                onAccess = { access = it },
            )
        }
    }
    // Only while the controller is on screen: after Home or with the screen off, the
    // PC's controller is unplugged and nothing more is sent; coming back plugs it in again.
    val lifecycleState by lifecycle.currentStateFlow.collectAsState()
    val onScreen = lifecycleState.isAtLeast(Lifecycle.State.STARTED)
    val allowed = access == Core.PadAccess.Allowed && onScreen
    val sending by rememberUpdatedState(allowed)
    LaunchedEffect(device.id, onScreen) {
        if (!onScreen) {
            touchRef.set(PadSnapshot())
            physicalRef.set(PadSnapshot())
            touchPad = PadSnapshot()
            physicalPad = PadSnapshot()
            core.remotePadOff(device.id)
        }
    }

    // Physical USB-C / Bluetooth controller attached to the phone (#1308).
    val physicalBridge = rememberPhysicalGamepadBridge(
        enabled = true,
        trackSnapshotState = false,
        onActiveInput = { now ->
            if (PhysicalGamepadMapper.shouldAutoHide(
                    autoHideEnabled = currentAutoHide,
                    currentlyHidden = currentControlsHidden,
                    activePhysicalInput = true,
                    nowMs = now,
                    revealedManuallyAtMs = revealedManuallyAtMs,
                )
            ) {
                controlsHidden = true
                autoHidden = true
            }
        },
        onSnapshotChanged = { nextPhysical, buttonsOrTriggersChanged, _ ->
            val prevMerged = touchRef.get().merge(physicalRef.get())
            physicalRef.set(nextPhysical)
            if (!currentControlsHidden) {
                physicalPad = nextPhysical
            }
            val nextMerged = touchRef.get().merge(nextPhysical)
            if (sending && nextMerged != prevMerged) {
                val urgent = buttonsOrTriggersChanged ||
                    nextMerged.buttons != prevMerged.buttons ||
                    nextMerged.lt != prevMerged.lt ||
                    nextMerged.rt != prevMerged.rt
                core.remotePad(device.id, nextMerged, coalesce = !urgent)
            }
        },
    )
    DisposableEffect(view, physicalBridge.hasController) {
        (context as? Activity)?.requestedOrientation = gamepadOrientation(physicalBridge.hasController)
        onDispose {}
    }
    GamepadBackHandler(physicalBridge, playing = allowed, alwaysTwice = true)
    // Keep the phone awake while playing with a physical controller (even without touching the screen).
    val physicalRecent = rememberPhysicalGamepadRecentlyActive(physicalBridge.lastActivityMs)
    KeepScreenOn(device.online && physicalRecent)

    // If the physical controller unplugs while controls were auto-hidden, bring them back.
    LaunchedEffect(physicalBridge.hasController, autoHidden) {
        if (!physicalBridge.hasController && autoHidden) {
            controlsHidden = false
            autoHidden = false
        }
    }

    // Each change goes from the touch or physical handler as it happens. This repeats the
    // newest every 100 ms, so a lost one is made up for and the PC lets go if the phone
    // goes quiet.
    LaunchedEffect(device.id, allowed) {
        if (!allowed) return@LaunchedEffect
        while (true) {
            core.remotePad(device.id, touchRef.get().merge(physicalRef.get()), coalesce = true)
            delay(PAD_REPEAT_MS)
        }
    }
    DisposableEffect(device.id) {
        onDispose { core.remotePadOff(device.id) }
    }

    // Hiding controls clears any held on-screen touch so nothing stays stuck; showing syncs physical pad visuals.
    LaunchedEffect(controlsHidden) {
        if (!controlsHidden) {
            physicalPad = physicalRef.get()
        } else if (!touchRef.get().isNeutral) {
            val before = touchRef.get().merge(physicalRef.get())
            touchRef.set(PadSnapshot())
            touchPad = PadSnapshot()
            val after = physicalRef.get()
            if (sending && after != before) {
                core.remotePad(device.id, after, coalesce = false)
            }
        }
    }

    fun onTouch(next: PadSnapshot) {
        val before = touchRef.getAndSet(next).merge(physicalRef.get())
        touchPad = next
        val after = next.merge(physicalRef.get())
        if (sending && after != before) {
            val buttonsChanged = after.buttons != before.buttons || after.lt != before.lt || after.rt != before.rt
            core.remotePad(device.id, after, coalesce = !buttonsChanged)
        }
    }

    val padDesc = stringResource(R.string.gamepad_title, device.name)
    val colors = MaterialTheme.colorScheme
    Box(Modifier.fillMaxSize()) {
        Surface(
            color = if (controlsHidden) Color.Black else colors.surface,
            modifier = Modifier.fillMaxSize(),
        ) {}

        AnimatedVisibility(
            visible = !controlsHidden,
            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
            modifier = Modifier.fillMaxSize(),
        ) {
            GamepadSurface(
                description = padDesc,
                hidden = { controlsHidden },
                pad = { effectivePad },
                onTouch = ::onTouch,
                modifier = Modifier.fillMaxSize(),
            )
        }

        AnimatedVisibility(
            visible = !controlsHidden,
            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
            modifier = Modifier
                .align(Alignment.TopCenter)
                .displayCutoutPadding()
                .padding(top = 12.dp),
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FilledTonalIconButton(
                        onClick = {
                            controlsHidden = true
                            autoHidden = false
                        },
                        modifier = Modifier.size(40.dp),
                    ) {
                        Icon(
                            painterResource(NectarIcons.VisibilityOff),
                            contentDescription = stringResource(R.string.gamepad_hide_controls),
                        )
                    }
                    FilledTonalIconButton(
                        onClick = onClose,
                        modifier = Modifier.size(40.dp),
                    ) {
                        Icon(
                            painterResource(NectarIcons.Close),
                            contentDescription = stringResource(R.string.gamepad_close),
                        )
                    }
                }
                if (physicalBridge.hasController) {
                    PhysicalControllerBar(
                        controllerName = physicalBridge.primaryName,
                        autoHide = autoHide,
                        onToggleAutoHide = { GamepadPrefs.setAutoHideControls(context, !autoHide) },
                    )
                }
            }
        }

        if (controlsHidden) {
            GamepadRevealHandle(
                description = stringResource(R.string.gamepad_show_controls),
                onClick = {
                    controlsHidden = false
                    autoHidden = false
                    revealedManuallyAtMs = SystemClock.uptimeMillis()
                },
                modifier = Modifier.align(Alignment.TopCenter).displayCutoutPadding(),
            )
        }

        val status = access
        if (status != Core.PadAccess.Allowed) {
            PadStatus(device, status, onRetry = { attempt++ }, onClose = onClose)
        }
    }
}

@Composable
private fun PhysicalControllerBar(
    controllerName: String?,
    autoHide: Boolean,
    onToggleAutoHide: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val autoHideLabel = stringResource(R.string.gamepad_auto_hide)
    Row(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = colors.surfaceContainerHigh,
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Gamepad),
                    contentDescription = null,
                    tint = colors.primary,
                    modifier = Modifier.size(NectarIconSize.Xs),
                )
                Text(
                    text = controllerName ?: stringResource(R.string.gamepad_controller_connected),
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 160.dp),
                )
            }
        }
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = if (autoHide) colors.primaryContainer else colors.surfaceContainerHigh,
            modifier = Modifier
                .clip(RoundedCornerShape(16.dp))
                .clickable(role = Role.Switch, onClick = onToggleAutoHide)
                .semantics {
                    contentDescription = autoHideLabel
                    selected = autoHide
                },
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (autoHide) {
                    Icon(
                        painter = painterResource(NectarIcons.Check),
                        contentDescription = null,
                        tint = colors.onPrimaryContainer,
                        modifier = Modifier.size(NectarIconSize.Xs),
                    )
                    Spacer(Modifier.width(4.dp))
                }
                Text(
                    text = autoHideLabel,
                    style = MaterialTheme.typography.labelSmall,
                    color = if (autoHide) colors.onPrimaryContainer else colors.onSurfaceVariant,
                    maxLines = 1,
                )
            }
        }
    }
}

/** Small faint top-edge handle to restore hidden on-screen controls in immersion mode. */
@Composable
private fun GamepadRevealHandle(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        contentAlignment = Alignment.TopCenter,
        modifier = modifier
            .size(width = 72.dp, height = 48.dp)
            .clip(RoundedCornerShape(bottomStart = 12.dp, bottomEnd = 12.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(top = 8.dp),
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .background(Color.White.copy(alpha = 0.14f), RoundedCornerShape(percent = 50))
                .padding(horizontal = 6.dp, vertical = 4.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(width = 36.dp, height = 5.dp)
                    .background(Color.White.copy(alpha = 0.45f), RoundedCornerShape(percent = 50)),
            )
        }
    }
}

@Composable
private fun PadStatus(device: Device, status: Core.PadAccess?, onRetry: () -> Unit, onClose: () -> Unit) {
    Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
        Surface(
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            modifier = Modifier.widthIn(max = 460.dp),
        ) {
            Column(
                Modifier.padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                val (title, text) = when (status) {
                    null -> stringResource(R.string.gamepad_connecting, device.name) to null
                    Core.PadAccess.Denied ->
                        stringResource(R.string.remote_denied_title, device.name) to
                            stringResource(R.string.remote_denied_text, device.name)
                    Core.PadAccess.DriverMissing ->
                        stringResource(R.string.gamepad_driver_title, device.name) to
                            stringResource(R.string.gamepad_driver_text, device.name)
                    Core.PadAccess.OnlyBluetooth -> stringResource(R.string.gamepad_only_bluetooth, device.name) to null
                    Core.PadAccess.Failed -> stringResource(R.string.gamepad_failed, device.name) to null
                    else -> stringResource(R.string.gamepad_offline, device.name) to null
                }
                Text(title, style = MaterialTheme.typography.titleMedium)
                if (text != null) {
                    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (status != null && status != Core.PadAccess.Denied) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onClose) { Text(stringResource(R.string.gamepad_close)) }
                        Button(onClick = onRetry) { Text(stringResource(R.string.gamepad_retry)) }
                    }
                }
            }
        }
    }
}
