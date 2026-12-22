// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.app.Activity
import android.content.res.Configuration
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
import app.nectarlink.android.ui.OnlineDot
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.delay

enum class RemoteMode { Touchpad, AirMouse, Presentation, Screen }

/** Whether the phone's volume buttons turn slides: only on the Presentation page, which says so. */
internal fun volumeKeysTurnSlides(
    mode: RemoteMode,
    pageActive: Boolean,
    online: Boolean,
    access: Core.RemoteAccess,
): Boolean = mode == RemoteMode.Presentation && pageActive && online && access == Core.RemoteAccess.Allowed

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun RemoteScreen(
    device: Device,
    core: Core,
    sensitivity: Float,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    initialMode: RemoteMode = RemoteMode.Touchpad,
    defaultResolution: Int,
    defaultFrameRate: Int,
    embeddedInDesk: Boolean = false,
    pageActive: Boolean = true,
    initialGamepad: Boolean = false,
    onOpenScreenOverlay: (() -> Unit)? = null,
    onOpenGamepadOverlay: (() -> Unit)? = null,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
    onVolumeKeysChange: (turnSlides: Boolean) -> Unit = {},
) {
    val view = LocalView.current
    val context = LocalContext.current

    // Keep the phone's screen on while controlling the PC (for a while after each
    // touch), and release any held laser/button when leaving.
    // Called every time, not behind `&&` (see DeckScreen).
    // When embedded inside Desk clock (#1356), DeskScreen owns KeepScreenOn and system bars.
    if (!embeddedInDesk) {
        val touched = app.nectarlink.android.ui.rememberTouchedRecently()
        app.nectarlink.android.ui.KeepScreenOn(device.online && touched)
    }
    DisposableEffect(view, device.id) {
        onDispose {
            core.remoteLaser(device.id, false)
            onBusyChange(false)
            onSwipeLockChange(false)
        }
    }
    LaunchedEffect(pageActive, device.id) {
        if (!pageActive) core.remoteLaser(device.id, false)
    }

    // The Gamepad takes the whole screen while it's open (#442).
    var gamepadOpen by rememberSaveable(device.id, initialGamepad) { mutableStateOf(initialGamepad) }
    if (gamepadOpen && device.has("input.gamepad")) {
        GamepadScreen(
            device = device,
            core = core,
            onClose = {
                if (initialGamepad) onBack() else gamepadOpen = false
            },
        )
        return
    }

    var mode by rememberSaveable(initialMode) { mutableStateOf(initialMode) }
    var screenFullScreen by rememberSaveable { mutableStateOf(false) }
    var showScreenControls by rememberSaveable(device.id) { mutableStateOf(false) }
    var screenControls by remember(device.id, context) {
        mutableStateOf(ScreenControlsPrefs.get(context, device.id))
    }
    var sharedDisplay by rememberSaveable(device.id) { mutableStateOf<Int?>(null) }
    var sharedWindowId by rememberSaveable(device.id) { mutableStateOf<String?>(null) }
    var sharedWindowTitle by rememberSaveable(device.id) { mutableStateOf("") }
    var showWindowPicker by rememberSaveable(device.id) { mutableStateOf(false) }
    var sourceSelectionTick by rememberSaveable(device.id) { mutableIntStateOf(0) }
    val canShareWindows = device.has("mirror.windows")
    // Only a PC that can list its screens or windows gets the picker: elsewhere it would offer a
    // single "Entire screen" card, and picking it restarts the share for nothing.
    val canChooseSource = !device.isAndroid && (device.has("mirror.displays") || canShareWindows)
    var showStreamQuality by rememberSaveable(device.id) { mutableStateOf(false) }
    var streamResolution by rememberSaveable(device.id, defaultResolution) { mutableIntStateOf(defaultResolution) }
    var requestedFrameRate by rememberSaveable(device.id, defaultFrameRate) { mutableIntStateOf(defaultFrameRate) }
    val streamFrameRate = rememberScreenFrameRates().effective(requestedFrameRate)
    var access by remember(device.id) { mutableStateOf(Core.RemoteAccess.Allowed) }
    // In landscape the touchpad takes the screen, with its buttons under it.
    var touchpadOnlyChosen by rememberSaveable { mutableStateOf(true) }
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val touchpadOnly = landscape && touchpadOnlyChosen && mode == RemoteMode.Touchpad &&
        device.online && access == Core.RemoteAccess.Allowed
    val isFullScreen = (mode == RemoteMode.Screen && screenFullScreen) || touchpadOnly
    if (!embeddedInDesk) {
        DisposableEffect(view, touchpadOnly) {
            val window = (context as? Activity)?.window
            val bars = window?.let { WindowCompat.getInsetsController(it, view) }
            if (touchpadOnly) {
                bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                bars?.hide(WindowInsetsCompat.Type.systemBars())
            }
            onDispose {
                if (touchpadOnly) bars?.show(WindowInsetsCompat.Type.systemBars())
            }
        }
    }
    var modeBusy by remember { mutableStateOf(false) }
    var modeSwipeLock by remember { mutableStateOf(false) }
    val dialogBusy = showWindowPicker || showStreamQuality || showScreenControls || gamepadOpen
    val remoteBusy = modeBusy || dialogBusy
    val remoteSwipeLock = modeSwipeLock || touchpadOnly || screenFullScreen || dialogBusy
    LaunchedEffect(remoteBusy) { onBusyChange(remoteBusy) }
    LaunchedEffect(remoteSwipeLock) { onSwipeLockChange(remoteSwipeLock) }
    LaunchedEffect(mode) {
        modeBusy = false
        modeSwipeLock = false
    }
    val utteranceJoiner = remember(device.id) { UtteranceJoiner() }

    LaunchedEffect(mode) {
        if (mode != RemoteMode.Screen && screenFullScreen) {
            screenFullScreen = false
        }
    }

    // Check access on entry and poll while denied (only while visible) so the
    // prompt banner clears as soon as the user clicks Allow on the PC.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(device.id, device.online, lifecycle) {
        if (!device.online) {
            access = Core.RemoteAccess.Offline
            return@LaunchedEffect
        }
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            access = core.remoteCheck(device.id)
            while (access == Core.RemoteAccess.Denied && device.online) {
                delay(1_500)
                access = core.remoteCheck(device.id)
            }
        }
    }

    val onStatus: (Core.RemoteAccess) -> Unit = { next -> access = next }

    val barsAndCutout = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    val turnSlides = volumeKeysTurnSlides(mode, pageActive, device.online, access)
    val controlBlocked = mode != RemoteMode.Screen && device.online &&
        (access == Core.RemoteAccess.Denied || access == Core.RemoteAccess.Unsupported)
    val reportVolumeKeys by rememberUpdatedState(onVolumeKeysChange)
    DisposableEffect(turnSlides) {
        reportVolumeKeys(turnSlides)
        onDispose { reportVolumeKeys(false) }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .then(
                if (isFullScreen && (embeddedInDesk || mode == RemoteMode.Screen)) {
                    Modifier
                } else if (isFullScreen) {
                    // The touchpad alone: clear of the cutout, or Left can lie under it.
                    Modifier.windowInsetsPadding(barsAndCutout)
                } else if (embeddedInDesk) {
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp)
                } else {
                    Modifier
                        .windowInsetsPadding(barsAndCutout)
                        .padding(horizontal = 16.dp, vertical = 12.dp)
                },
            ),
        verticalArrangement = Arrangement.spacedBy(if (isFullScreen) 0.dp else 12.dp),
    ) {
        if (!isFullScreen) {
            // Header: Back, PC name, online dot
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onBack) {
                    Icon(
                        painter = painterResource(NectarIcons.Back),
                        contentDescription = stringResource(R.string.action_back),
                    )
                }
                Spacer(Modifier.width(4.dp))
                Text(
                    device.name,
                    style = MaterialTheme.typography.titleLarge,
                    modifier = Modifier.weight(1f),
                )
                if (mode == RemoteMode.Screen && !device.isAndroid) {
                    IconButton(onClick = { showScreenControls = true }, modifier = Modifier.size(40.dp)) {
                        Icon(
                            painter = painterResource(NectarIcons.Edit),
                            contentDescription = stringResource(R.string.screen_controls_edit),
                            modifier = Modifier.size(NectarIconSize.Md),
                        )
                    }
                }
                if (device.has("input.gamepad")) {
                    IconButton(onClick = {
                        if (onOpenGamepadOverlay != null) onOpenGamepadOverlay() else gamepadOpen = true
                    }) {
                        Icon(
                            painter = painterResource(NectarIcons.Gamepad),
                            contentDescription = stringResource(R.string.gamepad_open),
                        )
                    }
                    Spacer(Modifier.width(4.dp))
                }
                OnlineDot(device.online)
            }

            // Mode switcher: Touchpad | Air mouse | Presentation | Screen. A label shrinks
            // to fit (large fonts, longer languages) before it's cut short.
            val modeLabelSize = TextAutoSize.StepBased(
                minFontSize = 9.sp,
                maxFontSize = MaterialTheme.typography.labelLarge.fontSize,
                stepSize = 0.5.sp,
            )
            // Another phone or tablet (#651) has the touchpad and keyboard only.
            if (!device.isAndroid) SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                SegmentedButton(
                    selected = mode == RemoteMode.Touchpad,
                    onClick = { mode = RemoteMode.Touchpad },
                    shape = SegmentedButtonDefaults.itemShape(0, 4),
                    icon = {},
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        stringResource(R.string.remote_mode_touchpad),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        autoSize = modeLabelSize,
                    )
                }
                SegmentedButton(
                    selected = mode == RemoteMode.AirMouse,
                    onClick = { mode = RemoteMode.AirMouse },
                    shape = SegmentedButtonDefaults.itemShape(1, 4),
                    icon = {},
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        stringResource(R.string.remote_mode_air),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        autoSize = modeLabelSize,
                    )
                }
                SegmentedButton(
                    selected = mode == RemoteMode.Presentation,
                    onClick = { mode = RemoteMode.Presentation },
                    shape = SegmentedButtonDefaults.itemShape(2, 4),
                    icon = {},
                    modifier = Modifier.weight(1.1f),
                ) {
                    Text(
                        stringResource(R.string.remote_mode_presentation),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        autoSize = modeLabelSize,
                    )
                }
                SegmentedButton(
                    selected = mode == RemoteMode.Screen,
                    onClick = {
                        if (onOpenScreenOverlay != null) onOpenScreenOverlay() else mode = RemoteMode.Screen
                    },
                    shape = SegmentedButtonDefaults.itemShape(3, 4),
                    icon = {},
                    modifier = Modifier.weight(0.95f),
                ) {
                    Text(
                        stringResource(R.string.remote_mode_screen),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        autoSize = modeLabelSize,
                    )
                }
            }

            // Status banner when offline; denied or unsupported, the controls themselves make
            // way for it, except on Screen, which can be watched without controlling the PC.
            when {
                !device.online || access == Core.RemoteAccess.Offline -> OfflineWakeBanner(
                    device = device,
                    onWake = { core.wake(device.id) },
                )
                controlBlocked -> {}
                access == Core.RemoteAccess.Denied -> StatusBanner(
                    title = stringResource(R.string.remote_denied_title, device.name),
                    text = stringResource(R.string.remote_denied_text, device.name),
                )
                access == Core.RemoteAccess.Unsupported -> StatusBanner(
                    title = null,
                    text = stringResource(
                        if (device.isAndroid) R.string.remote_unsupported_device_text else R.string.remote_unsupported_text,
                        device.name,
                    ),
                )
            }
        }

        val reducedMotion = LocalReducedMotion.current
        if (controlBlocked) {
            ControlBlocked(
                title = stringResource(R.string.remote_denied_title, device.name)
                    .takeIf { access == Core.RemoteAccess.Denied },
                text = stringResource(
                    when {
                        access == Core.RemoteAccess.Denied -> R.string.remote_denied_text
                        device.isAndroid -> R.string.remote_unsupported_device_text
                        else -> R.string.remote_unsupported_text
                    },
                    device.name,
                ),
                modifier = Modifier.weight(1f),
            )
        } else AnimatedContent(
            targetState = mode,
            transitionSpec = {
                if (reducedMotion) {
                    EnterTransition.None togetherWith ExitTransition.None
                } else {
                    val forward = targetState.ordinal >= initialState.ordinal
                    (slideInHorizontally(tween(240, easing = FastOutSlowInEasing)) { if (forward) it / 8 else -it / 8 } +
                        fadeIn(tween(200))) togetherWith
                        (slideOutHorizontally(tween(180, easing = FastOutSlowInEasing)) { if (forward) -it / 10 else it / 10 } +
                            fadeOut(tween(150)))
                }
            },
            modifier = Modifier.weight(1f).fillMaxWidth(),
            label = "RemoteModeTransition",
        ) { currentMode ->
            when (currentMode) {
                RemoteMode.Touchpad -> TouchpadView(
                    pcId = device.id,
                    pcName = device.name,
                    core = core,
                    sensitivity = sensitivity,
                    utteranceJoiner = utteranceJoiner,
                    onStatus = onStatus,
                    canBeTouchpadOnly = landscape,
                    touchpadOnly = touchpadOnly,
                    onTouchpadOnly = { touchpadOnlyChosen = it },
                    pageActive = pageActive,
                    onBusyChange = { modeBusy = it },
                    onSwipeLockChange = { modeSwipeLock = it },
                    modifier = Modifier.fillMaxSize(),
                )
                RemoteMode.AirMouse -> AirMouseView(
                    pcId = device.id,
                    pcName = device.name,
                    core = core,
                    sensitivity = sensitivity,
                    utteranceJoiner = utteranceJoiner,
                    onStatus = onStatus,
                    pageActive = pageActive,
                    onBusyChange = { modeBusy = it },
                    onSwipeLockChange = { modeSwipeLock = it },
                    modifier = Modifier.fillMaxSize(),
                )
                RemoteMode.Presentation -> PresentationView(
                    pcId = device.id,
                    pcName = device.name,
                    core = core,
                    onStatus = onStatus,
                    pageActive = pageActive,
                    onBusyChange = { modeBusy = it },
                    onSwipeLockChange = { modeSwipeLock = it },
                    modifier = Modifier.fillMaxSize(),
                )
                RemoteMode.Screen -> Column(
                    // Above the keyboard while it's open: apps are drawn edge to edge
                    // (Android 15 and later), so it would cover the typing field.
                    modifier = Modifier.fillMaxSize().imePadding(),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (!screenFullScreen && canChooseSource) {
                        OutlinedButton(onClick = { showWindowPicker = true }) {
                            Text(
                                sharedWindowTitle.ifEmpty { stringResource(R.string.pc_mirror_choose_source) },
                                maxLines = 1,
                                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                            )
                        }
                    }
                    if (showWindowPicker && canChooseSource) {
                        PcWindowPicker(
                            device.id,
                            core,
                            canShareWindows = canShareWindows,
                            qualityLabel = pcMirrorQualityLabel(streamResolution, streamFrameRate),
                            onStreamQuality = { showStreamQuality = true },
                            onDismiss = { showWindowPicker = false },
                        ) { window, display, label ->
                            sourceSelectionTick++
                            sharedDisplay = display
                            sharedWindowId = window?.id
                            sharedWindowTitle = label
                            showWindowPicker = false
                        }
                    }
                    if (showStreamQuality) {
                        PcMirrorQualityPicker(
                            streamResolution,
                            streamFrameRate,
                            onDismiss = { showStreamQuality = false },
                        ) { resolution, frameRate ->
                            streamResolution = resolution
                            requestedFrameRate = frameRate
                            showStreamQuality = false
                        }
                    }
                    // The touchpad under the screen: watch the PC and move its pointer together.
                    // While typing, the room goes to the screen and the field.
                    val failedPc by core.pcMirrorCaptureFailed.collectAsStateWithLifecycle()
                    val showTouchpad = screenControls.normal.touchpadVisible &&
                        !screenFullScreen && sharedWindowId == null && failedPc != device.id &&
                        !WindowInsets.isImeVisible
                    PcMirrorView(
                        pcId = device.id,
                        window = sharedWindowId,
                        selectedDisplay = sharedDisplay,
                        onDisplayChange = { sharedDisplay = it; sharedWindowTitle = "" },
                        onChooseSource = if (canChooseSource) ({ showWindowPicker = true }) else null,
                        sourceSelectionTick = sourceSelectionTick,
                        pcName = device.name,
                        core = core,
                        isFullScreen = screenFullScreen,
                        onFullScreenChange = { screenFullScreen = it },
                        touchpadSensitivity = sensitivity,
                        onStatus = onStatus,
                        resolution = streamResolution,
                        frameRate = streamFrameRate,
                        onStreamQuality = { showStreamQuality = true },
                        screenControls = screenControls,
                        // With the touchpad on, the screen keeps its minimum free below it and
                        // the touchpad then takes whatever the screen's picture didn't need.
                        modifier = Modifier
                            .then(
                                if (showTouchpad) {
                                    Modifier.leaveRoomBelow(TOUCHPAD_MIN_HEIGHT + 10.dp)
                                } else {
                                    Modifier.weight(1f, fill = false)
                                },
                            )
                            .align(Alignment.CenterHorizontally),
                    )
                    if (showTouchpad) {
                        TouchpadSurface(
                            pcId = device.id,
                            core = core,
                            sensitivity = sensitivity,
                            onStatus = onStatus,
                            modifier = Modifier.fillMaxWidth().weight(1f).heightIn(min = TOUCHPAD_MIN_HEIGHT),
                        )
                    }
                }
            }
        }
    }
    if (mode == RemoteMode.Screen && showScreenControls) {
        ScreenControlsSheet(
            device = device,
            controls = screenControls,
            onChange = {
                if (core.state.value.device(device.id) != null) {
                    screenControls = it
                    ScreenControlsPrefs.set(context, device.id, it)
                }
            },
            onDismiss = { showScreenControls = false },
        )
    }
}

/** The least height the touchpad under the PC's screen gets; it grows into any room left. */
private val TOUCHPAD_MIN_HEIGHT = 180.dp

/**
 * Measures within the room the column offers less [room], so whatever comes after it
 * (here the touchpad) is always left at least that much.
 */
private fun Modifier.leaveRoomBelow(room: Dp): Modifier = layout { measurable, constraints ->
    val max = if (constraints.hasBoundedHeight) {
        (constraints.maxHeight - room.roundToPx()).coerceAtLeast(0)
    } else {
        constraints.maxHeight
    }
    val placeable = measurable.measure(
        constraints.copy(minHeight = constraints.minHeight.coerceAtMost(max), maxHeight = max),
    )
    layout(placeable.width, placeable.height) { placeable.place(0, 0) }
}

