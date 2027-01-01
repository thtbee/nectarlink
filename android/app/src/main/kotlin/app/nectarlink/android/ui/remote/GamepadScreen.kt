// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Activity
import android.content.pm.ActivityInfo
import android.os.Build
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.captionBar
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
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
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt
import java.util.concurrent.atomic.AtomicReference

/** How often the controller is sent again while nothing changes, so the PC knows it's still held. */
internal const val PAD_REPEAT_MS = 100L

/** Where the PC's controller driver comes from: its last release, there's no other. */
internal const val DRIVER_DOWNLOAD = "https://github.com/nefarius/ViGEmBus/releases"

/** What the hands feel when the link is [lost], or back. */
private fun linkClick(lost: Boolean): Int = when {
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> if (lost) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.CONFIRM
    lost -> HapticFeedbackConstants.LONG_PRESS
    else -> HapticFeedbackConstants.CLOCK_TICK
}

/**
 * Someone in a game doesn't look at the phone: a lost link to the PC [pcId] and its return are felt,
 * by what the pad got for an answer ([access]).
 */
@Composable
internal fun FeelLostLink(pcId: String, access: Core.PadAccess?, felt: Boolean) {
    val view = LocalView.current
    var lost by remember(pcId) { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(access) {
        val away = access == Core.PadAccess.Offline || access == Core.PadAccess.OnlyBluetooth
        // Null until it played once: opening the Gamepad on a PC that's away is no loss.
        val before = lost
        if (access == Core.PadAccess.Allowed) lost = false else if (away && before != null) lost = true
        if (before != null && lost != before && felt) view.performHapticFeedback(linkClick(lost = !before))
    }
}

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
    val scope = rememberCoroutineScope()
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

    // What the pad shows. Only its drawing reads this: read here, each stick move would compose the screen.
    var shown by remember { mutableStateOf(PadSnapshot()) }
    val touchRef = remember { AtomicReference(PadSnapshot()) }
    val physicalRef = remember { AtomicReference(PadSnapshot()) }
    var access by remember(device.id) { mutableStateOf<Core.PadAccess?>(null) }
    var attempt by remember { mutableIntStateOf(0) }

    var controlsHidden by remember { mutableStateOf(false) }
    var autoHidden by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    // The parts as somebody arranges them now, as they'd be saved; null while nobody does.
    var draft by rememberSaveable { mutableStateOf<String?>(null) }
    val arranging = draft != null
    var revealedManuallyAtMs by remember { mutableLongStateOf(0L) }
    val autoHide by remember(context) { GamepadPrefs.autoHideControls(context) }.collectAsStateWithLifecycle()
    val options by remember(context) { GamepadPrefs.options(context) }.collectAsStateWithLifecycle()
    val currentAutoHide by rememberUpdatedState(autoHide)
    val currentControlsHidden by rememberUpdatedState(controlsHidden)

    // Plug the controller in, and keep asking while visible and the PC hasn't allowed it yet.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val blocked = padBlockedBy(device.link)
    // Arranging the pad leaves a controller that's plugged in where it is, so the game doesn't pause,
    // and plugs none in.
    val mayPlugIn = !arranging || access == Core.PadAccess.Allowed
    /** What the PC's controller has down now: nothing while the pad is arranged. */
    fun held(): PadSnapshot = if (draft != null) PadSnapshot() else touchRef.get().merge(physicalRef.get())
    LaunchedEffect(device.id, blocked, attempt, lifecycle, mayPlugIn) {
        if (blocked != null) {
            access = blocked
            return@LaunchedEffect
        }
        if (!mayPlugIn) {
            // One may be on its way still.
            core.remotePadOff(device.id)
            return@LaunchedEffect
        }
        // After a lost link it goes on from "offline" to playing, without a word in between.
        if (access != Core.PadAccess.Offline) access = null
        // Back on screen, the last answer stays up while it plugs in again (no flash).
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            keepPadPluggedIn(
                plugIn = { core.remotePadPlugIn(device.id, held()) },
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
            shown = PadSnapshot()
            core.remotePadOff(device.id)
        }
    }

    LaunchedEffect(arranging) {
        if (!arranging) return@LaunchedEffect
        touchRef.set(PadSnapshot())
        shown = PadSnapshot()
        if (sending) core.remotePad(device.id, PadSnapshot(), coalesce = false)
    }

    // Physical USB-C / Bluetooth controller attached to the phone (#1308).
    val physicalBridge = rememberPhysicalGamepadBridge(
        enabled = true,
        trackSnapshotState = false,
        onActiveInput = { now ->
            if (PhysicalGamepadMapper.shouldAutoHide(
                    autoHideEnabled = currentAutoHide,
                    currentlyHidden = currentControlsHidden,
                    choosing = choosing || arranging,
                    activePhysicalInput = true,
                    nowMs = now,
                    revealedManuallyAtMs = revealedManuallyAtMs,
                )
            ) {
                controlsHidden = true
                autoHidden = true
            }
        },
        onSnapshotChanged = { nextPhysical, urgent, _ ->
            val prevMerged = touchRef.get().merge(physicalRef.get())
            physicalRef.set(nextPhysical)
            val nextMerged = touchRef.get().merge(nextPhysical)
            if (!currentControlsHidden) shown = nextMerged
            if (sending && draft == null && nextMerged != prevMerged) {
                core.remotePad(device.id, nextMerged, coalesce = !(urgent || nextMerged.isUrgentAfter(prevMerged)))
            }
        },
    )
    DisposableEffect(view, physicalBridge.hasController) {
        (context as? Activity)?.requestedOrientation = gamepadOrientation(physicalBridge.hasController)
        onDispose {}
    }
    // With the link lost too: it comes back by itself, and so should the game.
    GamepadBackHandler(physicalBridge, playing = !arranging && (allowed || access == Core.PadAccess.Offline), alwaysTwice = true)
    val rumbling = rememberPadRumble(
        core, device.id,
        on = allowed && options.rumble && !arranging,
        controllerId = physicalBridge.connectedDevices.firstOrNull()?.id,
    )
    FeelLostLink(device.id, access, felt = options.vibration && onScreen)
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
            core.remotePad(device.id, held(), coalesce = true)
            delay(PAD_REPEAT_MS)
        }
    }
    DisposableEffect(device.id) {
        onDispose { core.remotePadOff(device.id) }
    }

    // Hiding controls clears any held on-screen touch so nothing stays stuck; showing syncs physical pad visuals.
    LaunchedEffect(controlsHidden) {
        if (!controlsHidden) {
            shown = touchRef.get().merge(physicalRef.get())
        } else if (!touchRef.get().isNeutral) {
            val before = touchRef.get().merge(physicalRef.get())
            touchRef.set(PadSnapshot())
            val after = physicalRef.get()
            shown = after
            if (sending && after != before) {
                core.remotePad(device.id, after, coalesce = false)
            }
        }
    }

    fun onTouch(next: PadSnapshot) {
        val before = touchRef.getAndSet(next).merge(physicalRef.get())
        val after = next.merge(physicalRef.get())
        shown = after
        if (sending && after != before) {
            core.remotePad(device.id, after, coalesce = !after.isUrgentAfter(before))
        }
    }

    GamepadContent(
        pcName = device.name,
        access = access,
        controllerName = physicalBridge.takeIf { it.hasController }?.let { it.primaryName.orEmpty() },
        controlsHidden = controlsHidden,
        choosing = choosing,
        onChoosing = { choosing = it },
        pad = { shown },
        onTouch = ::onTouch,
        options = options,
        onOptions = { GamepadPrefs.setOptions(context, it) },
        autoHide = autoHide,
        onAutoHide = { GamepadPrefs.setAutoHideControls(context, it) },
        onHideControls = {
            controlsHidden = true
            autoHidden = false
        },
        onShowControls = {
            controlsHidden = false
            autoHidden = false
            revealedManuallyAtMs = SystemClock.uptimeMillis()
        },
        onRetry = {
            access = null
            attempt++
        },
        onOpenDownload = {
            scope.launch {
                Toast.makeText(context, core.openLinkOnPc(device.id, DRIVER_DOWNLOAD), Toast.LENGTH_SHORT).show()
            }
        },
        onClose = onClose,
        rumbling = rumbling,
        draft = draft?.let(PadArrangement::read),
        onDraft = { draft = it?.write() },
    )
}

/**
 * All that the Gamepad shows, for what the PC said ([access], null while it plugs a controller in).
 * The pad itself says whether it works: filled when it plays, outlines when it can't.
 * [controllerName] is that of a controller attached to the phone, empty for one without a name.
 * [choosing] is whether the options are open.
 */
@Composable
internal fun GamepadContent(
    pcName: String,
    access: Core.PadAccess?,
    controllerName: String?,
    controlsHidden: Boolean,
    choosing: Boolean,
    onChoosing: (Boolean) -> Unit,
    pad: () -> PadSnapshot,
    onTouch: (PadSnapshot) -> Unit,
    options: GamepadOptions,
    onOptions: (GamepadOptions) -> Unit,
    autoHide: Boolean,
    onAutoHide: (Boolean) -> Unit,
    onHideControls: () -> Unit,
    onShowControls: () -> Unit,
    onRetry: () -> Unit,
    onOpenDownload: () -> Unit,
    onClose: () -> Unit,
    rumbling: () -> Boolean = { false },
    draft: PadArrangement? = null,
    onDraft: (PadArrangement?) -> Unit = {},
) {
    val reducedMotion = LocalReducedMotion.current
    val colors = MaterialTheme.colorScheme
    val density = LocalDensity.current
    val live = access == Core.PadAccess.Allowed
    val latestChoosing by rememberUpdatedState(choosing)
    val latestHidden by rememberUpdatedState(controlsHidden)
    var size by remember { mutableStateOf(IntSize.Zero) }
    val layout = rememberPadLayout(size, options.size / 100f, arrangement = options.arrangement)
    val padDesc = stringResource(R.string.gamepad_title, pcName)
    BackHandler(enabled = choosing) { onChoosing(false) }

    Box(Modifier.fillMaxSize().onSizeChanged { size = it }) {
        Surface(
            color = if (controlsHidden) Color.Black else colors.surface,
            modifier = Modifier.fillMaxSize(),
        ) {}
        if (size == IntSize.Zero) return@Box
        if (draft != null) {
            PadArranger(
                draft = draft,
                onDraft = onDraft,
                saved = options.arrangement,
                scale = options.size / 100f,
                overPicture = null,
                onDone = {
                    onOptions(options.copy(arrangement = draft))
                    onDraft(null)
                },
                onClose = { onDraft(null) },
            )
            return@Box
        }

        AnimatedVisibility(
            visible = !controlsHidden,
            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
            modifier = Modifier.fillMaxSize(),
        ) {
            // Behind the options there's nothing to read or press.
            Box(if (choosing) Modifier.fillMaxSize().clearAndSetSemantics {} else Modifier.fillMaxSize()) {
                GamepadSurface(
                    description = padDesc,
                    layout = layout,
                    live = live,
                    takesTouches = { !latestHidden && !latestChoosing },
                    pad = pad,
                    onTouch = onTouch,
                    partway = options.partway,
                    vibration = options.vibration,
                    onFirstTouch = { if (live && !options.introSeen) onOptions(options.copy(introSeen = true)) },
                    rumbling = rumbling,
                    modifier = Modifier.fillMaxSize(),
                )
                // Where Home is while it plays, and under it for the line that goes with playing.
                val wordsAt = if (live) layout.guide.y + 32f * layout.u else layout.guide.y - 20f * layout.dp
                PadMessage(
                    access, pcName,
                    intro = controllerName == null && !options.introSeen,
                    Modifier.align(Alignment.TopCenter).offset { IntOffset(0, wordsAt.roundToInt()) },
                )
                GamepadPill(
                    name = when {
                        controllerName == null -> pcName
                        controllerName.isEmpty() -> stringResource(R.string.gamepad_controller_connected)
                        else -> controllerName
                    },
                    maxWidth = with(density) { min(layout.freeAtTop.toDp(), 220.dp) },
                    onClick = { onChoosing(true) },
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .windowInsetsPadding(WindowInsets.displayCutout.union(WindowInsets.captionBar).only(WindowInsetsSides.Top))
                        .padding(top = 4.dp),
                )
                if (access == Core.PadAccess.Denied || access == Core.PadAccess.DriverMissing || access == Core.PadAccess.Failed) {
                    GamepadCard(access, pcName, onRetry, onOpenDownload, onClose, Modifier.align(Alignment.Center).padding(12.dp))
                }
            }
        }

        if (controlsHidden) {
            GamepadRevealHandle(
                description = stringResource(R.string.gamepad_show_controls),
                onClick = onShowControls,
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Top)),
            )
        }

        AnimatedVisibility(
            visible = choosing && !controlsHidden,
            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(120)),
        ) {
            GamepadOptionsPanel(
                title = padDesc,
                options = options,
                onOptions = onOptions,
                autoHide = autoHide.takeIf { controllerName != null },
                onAutoHide = onAutoHide,
                onHideControls = {
                    onChoosing(false)
                    onHideControls()
                },
                onLeave = onClose,
                onDone = { onChoosing(false) },
                onCustomize = {
                    onChoosing(false)
                    onDraft(options.arrangement)
                },
            )
        }
    }
}

/** What the pad says between the thumbs: that it plugs in, that the PC is gone, or once, how to hold it. */
@Composable
internal fun PadMessage(access: Core.PadAccess?, pcName: String, intro: Boolean, place: Modifier) {
    when (access) {
        null -> GamepadMessage(stringResource(R.string.gamepad_connecting, pcName), null, waiting = true, place)
        Core.PadAccess.Offline ->
            GamepadMessage(stringResource(R.string.gamepad_offline, pcName), stringResource(R.string.gamepad_reconnects), waiting = false, place)
        Core.PadAccess.OnlyBluetooth -> GamepadMessage(null, stringResource(R.string.gamepad_only_bluetooth, pcName), waiting = false, place)
        Core.PadAccess.Allowed -> if (intro) GamepadMessage(null, stringResource(R.string.gamepad_intro), waiting = false, place)
        else -> {}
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
                    .background(Color.White.copy(alpha = 0.55f), RoundedCornerShape(percent = 50)),
            )
        }
    }
}
