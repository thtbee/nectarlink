// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Build
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlin.math.abs
import kotlin.math.hypot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext

enum class RemoteMode { Touchpad, AirMouse, Presentation, Screen }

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

    Column(
        modifier = modifier
            .fillMaxSize()
            .then(
                if (isFullScreen) {
                    Modifier
                } else if (embeddedInDesk) {
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp)
                } else {
                    Modifier
                        .systemBarsPadding()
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
                Surface(
                    shape = CircleShape,
                    color = if (device.online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline,
                    modifier = Modifier.size(10.dp),
                ) {}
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

            // Status banner when offline, denied, or unsupported
            when {
                !device.online || access == Core.RemoteAccess.Offline -> OfflineWakeBanner(
                    device = device,
                    onWake = { core.wake(device.id) },
                )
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
        AnimatedContent(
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

@Composable
private fun PcWindowPicker(
    pcId: String,
    core: Core,
    canShareWindows: Boolean,
    qualityLabel: String,
    onStreamQuality: () -> Unit,
    onDismiss: () -> Unit,
    onChoose: (app.nectarlink.core.PcWindow?, Int?, String) -> Unit,
) {
    var screens by rememberSaveable(pcId, canShareWindows) { mutableStateOf(true) }
    val windowHeight = LocalWindowInfo.current.containerSize.height
    val compactCards = with(LocalDensity.current) { windowHeight.toDp() < 480.dp }
    var displays by remember(pcId) { mutableStateOf<List<app.nectarlink.core.PcDisplay>?>(null) }
    var displaysFailed by remember(pcId) { mutableStateOf(false) }
    var displayRetry by remember(pcId) { mutableIntStateOf(0) }
    LaunchedEffect(pcId, screens, displayRetry) {
        if (screens && displays == null && !displaysFailed) {
            displays = core.pcDisplays(pcId, wantPreviews = true)
            displaysFailed = displays == null
        }
    }
    var windows by remember(pcId) { mutableStateOf<List<app.nectarlink.core.PcWindow>?>(null) }
    var failed by remember(pcId) { mutableStateOf(false) }
    var windowRetry by remember(pcId) { mutableIntStateOf(0) }
    LaunchedEffect(pcId, screens, canShareWindows, windowRetry) {
        if (screens || !canShareWindows || windows != null || failed) return@LaunchedEffect
        windows = core.pcWindows(pcId)
        failed = windows == null
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.pc_mirror_choose_source)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (canShareWindows) SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    listOf(R.string.pc_mirror_entire_screen, R.string.pc_mirror_applications).forEachIndexed { i, label ->
                        SegmentedButton(
                            selected = screens == (i == 0),
                            onClick = { screens = i == 0 },
                            shape = SegmentedButtonDefaults.itemShape(i, 2),
                        ) { Text(stringResource(label)) }
                    }
                }
                if (screens) {
                    val available = displays
                    if (displaysFailed) {
                        Text(stringResource(R.string.pc_mirror_displays_error))
                        TextButton(onClick = {
                            displaysFailed = false
                            displayRetry++
                        }) { Text(stringResource(R.string.action_try_again)) }
                    } else if (available == null) {
                        LinearProgressIndicator(Modifier.fillMaxWidth())
                    } else {
                        PcSourceGrid(maxOf(1, available.size)) { index ->
                            val display = available.getOrNull(index)
                            val label = if (display != null) {
                                stringResource(R.string.pc_mirror_screen, index + 1)
                            } else {
                                stringResource(
                                    if (canShareWindows) R.string.pc_mirror_primary_screen else R.string.pc_mirror_entire_screen,
                                )
                            }
                            val detail = display?.let { "${it.width} × ${it.height}" }
                            PcSourceCard(label, detail, compactCards, onClick = { onChoose(null, display?.id?.toInt(), label) }) {
                                PcSourcePreview(display?.preview)
                            }
                        }
                    }
                } else {
                    val available = windows
                    when {
                        failed -> {
                            Text(stringResource(R.string.pc_mirror_windows_error))
                            TextButton(onClick = {
                                failed = false
                                windowRetry++
                            }) { Text(stringResource(R.string.action_try_again)) }
                        }
                        available == null -> LinearProgressIndicator(Modifier.fillMaxWidth())
                        available.isEmpty() -> Text(stringResource(R.string.pc_mirror_no_windows))
                        else -> PcSourceGrid(available.size, key = { available[it].id }) { index ->
                            val window = available[index]
                            PcSourceCard(window.title, detail = null, compact = compactCards, onClick = { onChoose(window, null, window.title) }) {
                                PcSourcePreview(window.preview)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
        dismissButton = {
            TextButton(onClick = onStreamQuality) { Text(qualityLabel) }
        },
    )
}

@Composable
private fun PcSourceGrid(count: Int, key: ((Int) -> Any)? = null, item: @Composable (Int) -> Unit) {
    LazyVerticalGrid(
        columns = GridCells.Adaptive(112.dp),
        modifier = Modifier.heightIn(max = 320.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(count, key = key) { item(it) }
    }
}

@Composable
private fun PcSourceCard(
    title: String,
    detail: String?,
    compact: Boolean,
    onClick: () -> Unit,
    preview: @Composable () -> Unit,
) {
    val previewSize = if (compact) Modifier.height(44.dp) else Modifier.aspectRatio(1.6f)
    Surface(onClick = onClick, shape = MaterialTheme.shapes.medium, color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = if (compact) 4.dp else 8.dp),
            verticalArrangement = Arrangement.spacedBy(if (compact) 4.dp else 6.dp),
        ) {
            Surface(shape = MaterialTheme.shapes.small, color = MaterialTheme.colorScheme.surfaceContainer) {
                Box(Modifier.fillMaxWidth().then(previewSize)) { preview() }
            }
            Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            if (detail != null) Text(detail, style = MaterialTheme.typography.labelSmall)
        }
    }
}

// The PC's preview limits: `mirror::MAX_PREVIEW_BYTES`, and thumbnails fit 192 x 120 (`win/browser.rs`).
private const val PC_SOURCE_PREVIEW_MAX_BYTES = 48 * 1024
private const val PC_SOURCE_PREVIEW_MAX_WIDTH = 192
private const val PC_SOURCE_PREVIEW_MAX_HEIGHT = 120

@Composable
private fun PcSourcePreview(bytes: ByteArray?) {
    val image = key(bytes) {
        produceState<ImageBitmap?>(null) {
            if (bytes == null || bytes.size !in 1..PC_SOURCE_PREVIEW_MAX_BYTES) return@produceState
            value = withContext(Dispatchers.Default) {
                val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
                android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                if (bounds.outWidth in 1..PC_SOURCE_PREVIEW_MAX_WIDTH && bounds.outHeight in 1..PC_SOURCE_PREVIEW_MAX_HEIGHT) {
                    android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
                } else null
            }
        }.value
    }
    if (image != null) {
        Image(image, null, Modifier.fillMaxSize())
    } else {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Icon(
                painter = painterResource(R.drawable.ic_widget_pc),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun OfflineWakeBanner(device: Device, onWake: () -> Unit) {
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
    ) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
            when {
                !device.canWake -> {
                    Text(
                        stringResource(R.string.remote_offline_text, device.name),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                device.wakeState == WakeState.Waking -> {
                    Text(
                        stringResource(R.string.wake_waking, device.name),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Spacer(Modifier.height(8.dp))
                    if (LocalReducedMotion.current) {
                        LinearProgressIndicator(progress = { 0.5f }, modifier = Modifier.fillMaxWidth())
                    } else {
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                }
                device.wakeState == WakeState.TimedOut -> {
                    Text(
                        stringResource(R.string.wake_timeout_title, device.name),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(R.string.wake_timeout_text, device.name),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Spacer(Modifier.height(10.dp))
                    Button(onClick = onWake) {
                        Text(stringResource(R.string.action_wake_pc))
                    }
                }
                else -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            stringResource(R.string.remote_offline_text, device.name),
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(12.dp))
                        Button(onClick = onWake) {
                            Text(stringResource(R.string.action_wake_pc))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StatusBanner(title: String?, text: String) {
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
    ) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
            if (title != null) {
                Text(title, style = MaterialTheme.typography.titleSmall)
                Spacer(Modifier.height(2.dp))
            }
            Text(text, style = MaterialTheme.typography.bodySmall)
        }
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

/** The touchpad surface: moves, clicks, drags and scrolls the PC pointer. */
@Composable
private fun TouchpadSurface(
    pcId: String,
    core: Core,
    sensitivity: Float,
    onStatus: (Core.RemoteAccess) -> Unit,
    modifier: Modifier = Modifier,
    onDraggingChange: (Boolean) -> Unit = {},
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
    val primaryColor = MaterialTheme.colorScheme.primary
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    val touchpadDesc = stringResource(R.string.remote_mode_touchpad)
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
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
                    .semantics { contentDescription = touchpadDesc }
                    .pointerInput(pcId, sensitivity, gestures) {
                        touchpadGestures(
                            pcId = pcId,
                            core = core,
                            sensitivity = sensitivity,
                            onStatus = onStatus,
                            onTouch = { touchPoint = it },
                            onDragging = { dragging = it },
                            gestures = gestures,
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
                        stringResource(R.string.remote_touchpad_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(horizontal = 20.dp, vertical = 14.dp),
                    )
                }
            }
            MagnifierControls(
                pcId = pcId,
                core = core,
                onStatus = onStatus,
                modifier = Modifier.align(Alignment.TopEnd).padding(8.dp),
            )
        }
        ScrollWheelStrip(
            pcId = pcId,
            core = core,
            modifier = Modifier.fillMaxHeight().width(34.dp),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TouchpadView(
    pcId: String,
    pcName: String,
    core: Core,
    sensitivity: Float,
    utteranceJoiner: UtteranceJoiner,
    onStatus: (Core.RemoteAccess) -> Unit,
    canBeTouchpadOnly: Boolean,
    touchpadOnly: Boolean,
    onTouchpadOnly: (Boolean) -> Unit,
    pageActive: Boolean = true,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    var showKeyboard by rememberSaveable { mutableStateOf(false) }
    var dragging by remember { mutableStateOf(false) }
    var dictating by remember { mutableStateOf(false) }
    // What's been typed since the last Enter: a real field, so the keyboard
    // keeps its page, autocorrects, and has something to delete.
    var typed by remember { mutableStateOf(TextFieldValue("")) }
    val activeMods = remember { mutableStateListOf<String>() }

    val focusRequester = remember { FocusRequester() }
    val keyboardController = LocalSoftwareKeyboardController.current
    val imeVisible = WindowInsets.isImeVisible

    LaunchedEffect(pageActive) {
        if (!pageActive) {
            showKeyboard = false
            keyboardController?.hide()
        }
    }
    LaunchedEffect(dragging, showKeyboard, imeVisible, dictating) {
        onBusyChange(dragging || showKeyboard || imeVisible || dictating)
    }
    LaunchedEffect(dragging) { onSwipeLockChange(dragging) }
    DisposableEffect(Unit) {
        onDispose {
            onBusyChange(false)
            onSwipeLockChange(false)
        }
    }

    LaunchedEffect(showKeyboard) {
        if (showKeyboard) {
            focusRequester.requestFocus()
            keyboardController?.show()
        } else {
            keyboardController?.hide()
        }
    }

    // Above the keyboard while it's open: apps are drawn edge to edge
    // (Android 15 and later), so the keyboard would cover the typing field.
    BoxWithConstraints(modifier = modifier.fillMaxWidth().imePadding()) {
        // While typing, a strip of touchpad stays when there's room for it and the
        // field, so the pointer can move without closing the keyboard (#52).
        val padWhileTyping = maxHeight >= ROOM_FOR_PAD_WHILE_TYPING
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .then(if (touchpadOnly) Modifier.padding(8.dp) else Modifier),
            verticalArrangement = Arrangement.spacedBy(if (touchpadOnly) 6.dp else 10.dp),
        ) {
            if (!imeVisible) {
                TouchpadSurface(
                    pcId = pcId,
                    core = core,
                    sensitivity = sensitivity,
                    onStatus = onStatus,
                    onDraggingChange = { dragging = it },
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                )
            }

            // Mouse buttons + Keyboard toggle row. Left to right in every language,
            // like the mouse's own buttons.
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.Absolute.spacedBy(6.dp),
            ) {
                FilledTonalButton(
                    onClick = { core.remoteButton(pcId, "left", "click", onStatus) },
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
                    modifier = Modifier.weight(0.88f).height(46.dp),
                ) {
                    Text(
                        stringResource(R.string.remote_left_click),
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                OutlinedButton(
                    onClick = { core.remoteButton(pcId, "middle", "click", onStatus) },
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
                    modifier = Modifier.weight(1.04f).height(46.dp),
                ) {
                    Text(
                        stringResource(R.string.remote_middle_click),
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                FilledTonalButton(
                    onClick = { core.remoteButton(pcId, "right", "click", onStatus) },
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
                    modifier = Modifier.weight(0.94f).height(46.dp),
                ) {
                    Text(
                        stringResource(R.string.remote_right_click),
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Button(
                    onClick = {
                        // Typing needs the keys and the field, so show them all.
                        if (touchpadOnly) onTouchpadOnly(false)
                        showKeyboard = !showKeyboard
                    },
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                    modifier = Modifier.weight(1.26f).height(46.dp),
                ) {
                    Text(
                        stringResource(R.string.remote_keyboard),
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (canBeTouchpadOnly) {
                    OutlinedButton(
                        onClick = {
                            if (!touchpadOnly) showKeyboard = false
                            onTouchpadOnly(!touchpadOnly)
                        },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                        modifier = Modifier.weight(1.1f).height(46.dp),
                    ) {
                        Text(
                            stringResource(if (touchpadOnly) R.string.remote_more_controls else R.string.remote_touchpad_only),
                            style = MaterialTheme.typography.labelLarge,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            if (touchpadOnly) return@Column

            // Scroll rather than squeeze the typing field when the keyboard is up.
            Column(
                modifier = if (imeVisible) Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()) else Modifier,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                // Voice typing bar (Dictate button: hold to talk, or tap to start/stop)
                VoiceTypingBar(
                    pcId = pcId,
                    pcName = pcName,
                    core = core,
                    utteranceJoiner = utteranceJoiner,
                    onStatus = onStatus,
                    onActiveChange = { dictating = it },
                )

                // Special keys & modifiers bar (always accessible in Touchpad mode)
                SpecialKeysBar(
                    activeMods = activeMods,
                    showExtraKeys = showKeyboard,
                    onToggleMod = { mod ->
                        if (mod in activeMods) activeMods.remove(mod) else activeMods.add(mod)
                    },
                    onKey = { key, forceMods ->
                        val mods = forceMods ?: activeMods.toList()
                        core.remoteKey(pcId, key, mods, onStatus)
                        if (forceMods == null) activeMods.clear()
                    },
                )
            }

            // Soft keyboard input row when toggled open
            if (showKeyboard) {
                val typePlaceholder = stringResource(R.string.remote_type_placeholder, pcName)
                OutlinedTextField(
                    value = typed,
                    onValueChange = { next ->
                        val diff = typingDiff(typed.text, next.text)
                        if (activeMods.isNotEmpty() && diff.backspaces == 0 && diff.added.length == 1 &&
                            diff.added[0].isLetterOrDigit()
                        ) {
                            // A shortcut (Ctrl+C...), not text: it stays out of the field.
                            core.remoteKey(pcId, diff.added.lowercase(), activeMods.toList(), onStatus)
                            activeMods.clear()
                            return@OutlinedTextField
                        }
                        repeat(diff.backspaces) { i ->
                            core.remoteKey(pcId, "backspace", if (i == 0) activeMods.toList() else emptyList(), onStatus)
                        }
                        if (diff.added.isNotEmpty()) core.remoteText(pcId, diff.added, onStatus)
                        if (diff.backspaces > 0 || diff.added.isNotEmpty()) activeMods.clear()
                        // The cursor and selection here are free to move: an edit anywhere
                        // goes over as Backspaces from the end, then what follows it again.
                        typed = next
                    },
                    placeholder = { Text(typePlaceholder) },
                    maxLines = 4,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(
                        onSend = {
                            core.remoteKey(pcId, "enter", activeMods.toList(), onStatus)
                            activeMods.clear()
                            typed = TextFieldValue("")
                        },
                    ),
                    modifier = Modifier
                        .fillMaxWidth()
                        .focusRequester(focusRequester)
                        // Backspace with nothing typed here still deletes on the PC.
                        .onPreviewKeyEvent { event ->
                            if (event.type == KeyEventType.KeyDown && event.key == Key.Backspace && typed.text.isEmpty()) {
                                core.remoteKey(pcId, "backspace", activeMods.toList(), onStatus)
                                activeMods.clear()
                                true
                            } else {
                                false
                            }
                        }
                        .semantics { contentDescription = typePlaceholder },
                )
            }

            // While typing, the strip sits right above the keyboard, under the
            // field, where both thumbs reach it (#52).
            if (imeVisible && padWhileTyping) {
                TouchpadSurface(
                    pcId = pcId,
                    core = core,
                    sensitivity = sensitivity,
                    onStatus = onStatus,
                    onDraggingChange = { dragging = it },
                    modifier = Modifier.height(PAD_WHILE_TYPING).fillMaxWidth(),
                )
            }
        }
    }
}

/** The touchpad strip while the keyboard is open. */
private val PAD_WHILE_TYPING = 96.dp

/**
 * Height above the keyboard that fits the strip, the buttons, the field and a row
 * of the keys below them, which scroll to make room.
 */
private val ROOM_FOR_PAD_WHILE_TYPING = 280.dp

@Composable
private fun AirMouseView(
    pcId: String,
    pcName: String,
    core: Core,
    sensitivity: Float,
    utteranceJoiner: UtteranceJoiner,
    onStatus: (Core.RemoteAccess) -> Unit,
    pageActive: Boolean = true,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val sensorManager = remember(context) {
        context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    }
    val gyroSensor = remember(sensorManager) {
        sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    }
    val hasGyro = gyroSensor != null

    var padHeld by remember { mutableStateOf(false) }
    var airLocked by remember(pcId) { mutableStateOf(false) }
    var pausedForGesture by remember { mutableStateOf(false) }
    var dictating by remember { mutableStateOf(false) }
    LaunchedEffect(pageActive) {
        if (!pageActive) {
            airLocked = false
            padHeld = false
            pausedForGesture = false
        }
    }
    LaunchedEffect(padHeld, airLocked, dictating) { onBusyChange(padHeld || airLocked || dictating) }
    LaunchedEffect(padHeld) { onSwipeLockChange(padHeld) }
    DisposableEffect(Unit) {
        onDispose {
            onBusyChange(false)
            onSwipeLockChange(false)
        }
    }
    var aimOffset by remember { mutableStateOf(Offset.Zero) }
    val filter = remember { AirMouseFilter() }
    val currentSensitivity by rememberUpdatedState(sensitivity)
    val currentAirLocked by rememberUpdatedState(airLocked)
    val aiming = airMouseAiming(
        hasGyro = hasGyro,
        padHeld = padHeld,
        airLocked = airLocked,
        pausedForGesture = pausedForGesture,
    )
    val currentAiming by rememberUpdatedState(aiming)

    // Turn Keep aiming off if the user leaves the app or locks the phone so a
    // phone in a pocket or on a desk never drifts the PC pointer.
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                airLocked = false
                padHeld = false
                pausedForGesture = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    DisposableEffect(aiming, pcId, hasGyro) {
        if (!aiming || gyroSensor == null || sensorManager == null) {
            filter.reset()
            aimOffset = Offset.Zero
            return@DisposableEffect onDispose {}
        }

        filter.reset()
        val listener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                if (!currentAiming || event.sensor.type != Sensor.TYPE_GYROSCOPE || event.values.size < 3) return
                val (dx, dy) = filter.onSample(
                    wx = event.values[0],
                    wy = event.values[1],
                    wz = event.values[2],
                    timestampNs = event.timestamp,
                    sensitivity = currentSensitivity,
                )
                if (abs(dx) >= 0.05f || abs(dy) >= 0.05f) {
                    core.remoteMove(pcId, dx, dy)
                    val nextX = (aimOffset.x + dx * 0.35f).coerceIn(-120f, 120f)
                    val nextY = (aimOffset.y + dy * 0.35f).coerceIn(-120f, 120f)
                    aimOffset = Offset(nextX, nextY)
                }
            }

            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
        }

        sensorManager.registerListener(listener, gyroSensor, SensorManager.SENSOR_DELAY_GAME)
        onDispose {
            sensorManager.unregisterListener(listener)
            filter.reset()
            aimOffset = Offset.Zero
        }
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (!hasGyro) {
            StatusBanner(
                title = stringResource(R.string.remote_air_no_gyro_title),
                text = stringResource(R.string.remote_air_no_gyro_text),
            )
        }

        val primaryColor = MaterialTheme.colorScheme.primary
        val outlineColor = MaterialTheme.colorScheme.outlineVariant
        val airDesc = stringResource(R.string.remote_mode_air)
        Row(
            modifier = Modifier.weight(1f).fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = if (aiming) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = if (aiming) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
                border = BorderStroke(
                    width = if (aiming) 2.dp else 1.dp,
                    color = if (aiming) primaryColor else outlineColor,
                ),
                modifier = Modifier
                    .weight(1f)
                    .semantics { contentDescription = airDesc }
                    .pointerInput(pcId, hasGyro) {
                        val tapSlop = viewConfiguration.touchSlop
                        val tapTimeoutMs = 240L
                        val toReference = TOUCHPAD_REFERENCE_DENSITY / density

                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false)
                            val downTime = System.currentTimeMillis()
                            var maxPointers = 1
                            var totalMoved = 0f
                            // Two fingers dragging scroll, up and down or sideways (#442),
                            // like on the touchpad; the pointer holds still meanwhile.
                            var scrolled = false
                            var twoFingerMoved = 0f
                            var scrollAccumX = 0f
                            var scrollAccumY = 0f

                            if (!currentAirLocked) {
                                filter.reset()
                                aimOffset = Offset.Zero
                            }
                            pausedForGesture = false
                            padHeld = hasGyro

                            while (true) {
                                val event = awaitPointerEvent()
                                val changes = event.changes
                                var pressedCount = 0
                                var sumDx = 0f
                                var sumDy = 0f
                                for (i in 0 until changes.size) {
                                    val c = changes[i]
                                    if (c.pressed) {
                                        pressedCount++
                                        val d = c.positionChange()
                                        totalMoved += hypot(d.x, d.y)
                                        sumDx += d.x
                                        sumDy += d.y
                                    }
                                }
                                if (pressedCount == 0) break
                                if (pressedCount > maxPointers) maxPointers = pressedCount
                                // Aim with one finger only: a second one stills the pointer,
                                // even when Keep aiming is on.
                                pausedForGesture = pressedCount >= 2 || scrolled
                                padHeld = hasGyro && pressedCount == 1 && !scrolled
                                // Aiming owns horizontal motion too, even inside the Desk pager.
                                if (padHeld && sumDx != 0f) {
                                    for (i in changes.indices) if (changes[i].pressed) changes[i].consume()
                                }

                                if (pressedCount >= 2) {
                                    val avgDx = sumDx / pressedCount
                                    val avgDy = sumDy / pressedCount
                                    twoFingerMoved += hypot(avgDx, avgDy)
                                    if (!scrolled && twoFingerMoved > tapSlop) scrolled = true
                                    if (scrolled) {
                                        scrollAccumX += avgDx * toReference
                                        scrollAccumY += avgDy * toReference
                                        if (abs(scrollAccumX) >= 18f || abs(scrollAccumY) >= 18f) {
                                            core.remoteScroll(pcId, -(scrollAccumX / 48f), -(scrollAccumY / 36f), fast = true)
                                            scrollAccumX = 0f
                                            scrollAccumY = 0f
                                        }
                                    }
                                    for (i in 0 until changes.size) changes[i].consume()
                                }
                            }

                            padHeld = false
                            pausedForGesture = false
                            if (!currentAirLocked) {
                                filter.reset()
                                aimOffset = Offset.Zero
                            }

                            val elapsed = System.currentTimeMillis() - downTime
                            if (!scrolled && elapsed <= tapTimeoutMs && totalMoved <= tapSlop * 1.5f) {
                                if (maxPointers == 1) {
                                    core.remoteButton(pcId, "left", "click", onStatus)
                                } else if (maxPointers == 2) {
                                    core.remoteButton(pcId, "right", "click", onStatus)
                                }
                            }
                        }
                    },
            ) {
                Box(Modifier.fillMaxSize()) {
                    Canvas(Modifier.fillMaxSize()) {
                        val center = Offset(size.width / 2f, size.height / 2f)
                        val ringColor = if (aiming) primaryColor.copy(alpha = 0.35f) else outlineColor.copy(alpha = 0.5f)
                        drawCircle(
                            color = ringColor,
                            radius = 44.dp.toPx(),
                            center = center,
                        )
                        // Kept 24 dp from the edges, or at the centre while the pad is
                        // narrower than that (a first layout pass, split screen): an
                        // empty range would throw while drawing (#1244).
                        val edge = 24.dp.toPx()
                        val dotCenter = Offset(
                            x = clampToInset(center.x + aimOffset.x.dp.toPx() * 0.4f, edge, size.width),
                            y = clampToInset(center.y + aimOffset.y.dp.toPx() * 0.4f, edge, size.height),
                        )
                        drawCircle(
                            color = if (aiming) primaryColor else primaryColor.copy(alpha = 0.45f),
                            radius = if (aiming) 10.dp.toPx() else 6.dp.toPx(),
                            center = dotCenter,
                        )
                    }

                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier
                            .align(Alignment.TopCenter)
                            .padding(horizontal = 20.dp, vertical = 18.dp),
                    ) {
                        Text(
                            text = if (!hasGyro) {
                                stringResource(R.string.remote_air_no_gyro_title)
                            } else if (aiming) {
                                stringResource(R.string.remote_air_active, pcName)
                            } else {
                                stringResource(R.string.remote_air_hold, pcName)
                            },
                            style = MaterialTheme.typography.titleMedium,
                            textAlign = TextAlign.Center,
                        )
                    }

                    Text(
                        stringResource(R.string.remote_air_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (aiming) {
                            MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(horizontal = 20.dp, vertical = 14.dp),
                    )
                }
            }

            ScrollWheelStrip(
                pcId = pcId,
                core = core,
                modifier = Modifier.fillMaxHeight().width(34.dp),
            )
        }

        // Hands-free toggle right above Left / Right so one hand can aim and click.
        Surface(
            shape = MaterialTheme.shapes.large,
            color = if (airLocked) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = if (airLocked) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
            border = BorderStroke(
                width = 1.dp,
                color = if (airLocked) primaryColor else outlineColor,
            ),
            modifier = Modifier
                .fillMaxWidth()
                .toggleable(
                    value = airLocked,
                    enabled = hasGyro,
                    role = Role.Switch,
                    onValueChange = { airLocked = it },
                ),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 10.dp),
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.remote_air_keep_aiming),
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = stringResource(R.string.remote_air_keep_aiming_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (airLocked) {
                            MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Switch(
                    checked = airLocked,
                    onCheckedChange = null,
                    enabled = hasGyro,
                )
            }
        }
        // Left / Right click buttons under the air mouse pad, left to right in every language
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Absolute.spacedBy(8.dp),
        ) {
            FilledTonalButton(
                onClick = { core.remoteButton(pcId, "left", "click", onStatus) },
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                modifier = Modifier.weight(1f).height(48.dp),
            ) {
                Text(stringResource(R.string.remote_left_click), maxLines = 1)
            }
            FilledTonalButton(
                onClick = { core.remoteButton(pcId, "right", "click", onStatus) },
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                modifier = Modifier.weight(1f).height(48.dp),
            ) {
                Text(stringResource(R.string.remote_right_click), maxLines = 1)
            }
        }

        // Voice typing bar (Dictate button: hold to talk, or tap to start/stop)
        VoiceTypingBar(
            pcId = pcId,
            pcName = pcName,
            core = core,
            utteranceJoiner = utteranceJoiner,
            onStatus = onStatus,
            onActiveChange = { dictating = it },
        )
    }
}

private enum class DictateError {
    NoRecognizer,
    PermissionNeeded,
    NoSpeech,
    Failed,
}

private sealed interface DictateState {
    data class Idle(val lastTyped: String? = null) : DictateState
    data class Listening(val partial: String = "") : DictateState
    data class Typing(val text: String) : DictateState
    data class Error(val kind: DictateError) : DictateState
}

@Composable
private fun VoiceTypingBar(
    pcId: String,
    pcName: String,
    core: Core,
    utteranceJoiner: UtteranceJoiner,
    onStatus: (Core.RemoteAccess) -> Unit,
    onActiveChange: (Boolean) -> Unit = {},
) {
    val context = LocalContext.current
    var state by remember(pcId) { mutableStateOf<DictateState>(DictateState.Idle()) }
    var recognizer by remember { mutableStateOf<SpeechRecognizer?>(null) }
    var preferOnDevice by remember { mutableStateOf(true) }
    val active = state is DictateState.Listening || state is DictateState.Typing
    LaunchedEffect(active) { onActiveChange(active) }
    DisposableEffect(Unit) { onDispose { onActiveChange(false) } }

    fun destroyRecognizer() {
        runCatching {
            recognizer?.cancel()
            recognizer?.destroy()
        }
        recognizer = null
    }

    DisposableEffect(pcId) {
        onDispose {
            destroyRecognizer()
        }
    }

    fun startRecognition(allowOnDevice: Boolean = preferOnDevice) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            state = DictateState.Error(DictateError.PermissionNeeded)
            return
        }

        destroyRecognizer()

        val useOnDevice = allowOnDevice &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            runCatching { SpeechRecognizer.isOnDeviceRecognitionAvailable(context) }.getOrDefault(false)

        val defaultAvailable = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)
        if (!useOnDevice && !defaultAvailable) {
            state = DictateState.Error(DictateError.NoRecognizer)
            return
        }

        val sr = runCatching {
            if (useOnDevice && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
            } else {
                SpeechRecognizer.createSpeechRecognizer(context)
            }
        }.getOrNull()

        if (sr == null) {
            state = DictateState.Error(DictateError.NoRecognizer)
            return
        }

        var readyForSpeech = false
        var latestPartial = ""

        sr.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) {
                readyForSpeech = true
                state = DictateState.Listening(partial = latestPartial)
            }

            override fun onBeginningOfSpeech() {}
            override fun onRmsChanged(rmsdB: Float) {}
            override fun onBufferReceived(buffer: ByteArray?) {}
            override fun onEndOfSpeech() {}

            override fun onPartialResults(partialResults: Bundle?) {
                val partial = partialResults
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull()
                    ?.let { UtteranceJoiner.sanitizeUtterance(it) }
                    .orEmpty()
                if (partial.isNotEmpty()) {
                    latestPartial = partial
                    state = DictateState.Listening(partial = partial)
                }
            }

            override fun onResults(results: Bundle?) {
                val raw = results
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull()
                    ?.takeIf { it.isNotBlank() }
                    ?: latestPartial
                val joined = utteranceJoiner.next(raw)
                if (joined.isEmpty()) {
                    state = DictateState.Error(DictateError.NoSpeech)
                    return
                }
                val preview = joined.trimStart()
                state = DictateState.Typing(preview)
                core.remoteText(pcId, joined) { access ->
                    onStatus(access)
                    state = DictateState.Idle(lastTyped = preview)
                }
            }

            override fun onError(error: Int) {
                // If the on-device recognizer fails before speech begins (e.g. its
                // offline model isn't downloaded), fall back to the default service.
                if (useOnDevice && !readyForSpeech) {
                    preferOnDevice = false
                    if (defaultAvailable) {
                        startRecognition(allowOnDevice = false)
                        return
                    }
                }
                if (latestPartial.isNotBlank() &&
                    (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT)
                ) {
                    val joined = utteranceJoiner.next(latestPartial)
                    if (joined.isNotEmpty()) {
                        val preview = joined.trimStart()
                        state = DictateState.Typing(preview)
                        core.remoteText(pcId, joined) { access ->
                            onStatus(access)
                            state = DictateState.Idle(lastTyped = preview)
                        }
                        return
                    }
                }
                state = when (error) {
                    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS ->
                        DictateState.Error(DictateError.PermissionNeeded)
                    SpeechRecognizer.ERROR_NO_MATCH,
                    SpeechRecognizer.ERROR_SPEECH_TIMEOUT ->
                        DictateState.Error(DictateError.NoSpeech)
                    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED,
                    SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE,
                    SpeechRecognizer.ERROR_CANNOT_CHECK_SUPPORT ->
                        DictateState.Error(DictateError.NoRecognizer)
                    else ->
                        if (!readyForSpeech && error != SpeechRecognizer.ERROR_RECOGNIZER_BUSY) {
                            DictateState.Error(DictateError.NoRecognizer)
                        } else {
                            DictateState.Error(DictateError.Failed)
                        }
                }
            }

            override fun onEvent(eventType: Int, params: Bundle?) {}
        })

        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        }

        recognizer = sr
        state = DictateState.Listening(partial = "")
        runCatching {
            sr.startListening(intent)
        }.onFailure {
            destroyRecognizer()
            state = DictateState.Error(DictateError.NoRecognizer)
        }
    }

    fun stopRecognition() {
        val sr = recognizer
        if (sr != null) {
            runCatching { sr.stopListening() }
        } else if (state is DictateState.Listening) {
            state = DictateState.Idle()
        }
    }

    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) {
            startRecognition()
        } else {
            state = DictateState.Error(DictateError.PermissionNeeded)
        }
    }

    val isListening = state is DictateState.Listening
    val isError = state is DictateState.Error

    val containerColor = when {
        isListening -> MaterialTheme.colorScheme.primaryContainer
        isError -> MaterialTheme.colorScheme.errorContainer
        else -> MaterialTheme.colorScheme.surfaceContainer
    }
    val contentColor = when {
        isListening -> MaterialTheme.colorScheme.onPrimaryContainer
        isError -> MaterialTheme.colorScheme.onErrorContainer
        else -> MaterialTheme.colorScheme.onSurface
    }

    Surface(
        shape = MaterialTheme.shapes.large,
        color = containerColor,
        contentColor = contentColor,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Column(modifier = Modifier.weight(1f)) {
                val statusText = when (val s = state) {
                    is DictateState.Idle -> if (s.lastTyped != null) {
                        stringResource(R.string.remote_dictate_typed, pcName, s.lastTyped)
                    } else {
                        stringResource(R.string.remote_dictate_hint, pcName)
                    }
                    is DictateState.Listening -> stringResource(R.string.remote_dictate_listening, pcName)
                    is DictateState.Typing -> stringResource(R.string.remote_dictate_typing, pcName)
                    is DictateState.Error -> when (s.kind) {
                        DictateError.NoRecognizer -> stringResource(R.string.remote_dictate_no_recognizer)
                        DictateError.PermissionNeeded -> stringResource(R.string.remote_dictate_permission_needed, pcName)
                        DictateError.NoSpeech -> stringResource(R.string.remote_dictate_no_speech)
                        DictateError.Failed -> stringResource(R.string.remote_dictate_error)
                    }
                }
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )

                val partialOrTyping = when (val s = state) {
                    is DictateState.Listening -> s.partial
                    is DictateState.Typing -> s.text
                    else -> ""
                }
                if (partialOrTyping.isNotEmpty()) {
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = partialOrTyping,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Dictate button: supports both tap to start/stop and hold to talk.
            val currentIsListening by rememberUpdatedState(isListening)
            val buttonBg = if (isListening) {
                MaterialTheme.colorScheme.primary
            } else {
                MaterialTheme.colorScheme.secondaryContainer
            }
            val buttonFg = if (isListening) {
                MaterialTheme.colorScheme.onPrimary
            } else {
                MaterialTheme.colorScheme.onSecondaryContainer
            }
            val dictateLabel = stringResource(
                if (isListening) R.string.remote_dictate_stop else R.string.remote_dictate,
            )

            Surface(
                shape = CircleShape,
                color = buttonBg,
                contentColor = buttonFg,
                modifier = Modifier
                    .height(40.dp)
                    .semantics(mergeDescendants = true) {
                        role = Role.Button
                        contentDescription = dictateLabel
                        onClick(label = dictateLabel) {
                            if (currentIsListening) {
                                stopRecognition()
                            } else if (
                                ContextCompat.checkSelfPermission(
                                    context,
                                    Manifest.permission.RECORD_AUDIO,
                                ) == PackageManager.PERMISSION_GRANTED
                            ) {
                                startRecognition()
                            } else {
                                permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                            }
                            true
                        }
                    }
                    .pointerInput(pcId) {
                        val holdThresholdMs = 350L
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false)
                            val downTime = System.currentTimeMillis()
                            val wasListening = currentIsListening

                            if (wasListening) {
                                while (true) {
                                    val ev = awaitPointerEvent()
                                    if (ev.changes.none { it.pressed }) break
                                }
                                stopRecognition()
                            } else {
                                val hasPerm = ContextCompat.checkSelfPermission(
                                    context,
                                    Manifest.permission.RECORD_AUDIO,
                                ) == PackageManager.PERMISSION_GRANTED

                                if (!hasPerm) {
                                    while (true) {
                                        val ev = awaitPointerEvent()
                                        if (ev.changes.none { it.pressed }) break
                                    }
                                    permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                                } else {
                                    startRecognition()
                                    while (true) {
                                        val ev = awaitPointerEvent()
                                        if (ev.changes.none { it.pressed }) break
                                    }
                                    val heldMs = System.currentTimeMillis() - downTime
                                    if (heldMs >= holdThresholdMs) {
                                        stopRecognition()
                                    }
                                }
                            }
                        }
                    },
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier.padding(horizontal = 16.dp),
                ) {
                    Text(
                        text = dictateLabel,
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

@Composable
private fun SpecialKeysBar(
    activeMods: List<String>,
    showExtraKeys: Boolean,
    onToggleMod: (String) -> Unit,
    onKey: (key: String, forceMods: List<String>?) -> Unit,
) {
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        // Modifier keys row: 4 equal columns that fit at every font scale without overflowing
        val mods = listOf(
            "ctrl" to stringResource(R.string.remote_key_ctrl),
            "alt" to stringResource(R.string.remote_key_alt),
            "shift" to stringResource(R.string.remote_key_shift),
            "win" to stringResource(R.string.remote_key_win),
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for ((id, label) in mods) {
                val selected = id in activeMods
                Surface(
                    shape = MaterialTheme.shapes.small,
                    color = if (selected) {
                        MaterialTheme.colorScheme.secondaryContainer
                    } else {
                        MaterialTheme.colorScheme.surfaceContainer
                    },
                    contentColor = if (selected) {
                        MaterialTheme.colorScheme.onSecondaryContainer
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    },
                    border = BorderStroke(
                        width = 1.dp,
                        color = if (selected) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.outlineVariant
                        },
                    ),
                    modifier = Modifier
                        .weight(1f)
                        .height(36.dp)
                        .semantics(mergeDescendants = true) {
                            role = Role.Switch
                            this.selected = selected
                            contentDescription = label
                        }
                        .clickable { onToggleMod(id) },
                ) {
                    Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 4.dp)) {
                        Text(
                            text = label,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }

        // Navigation & special keys row: 6 equal columns across the full width, in the
        // keyboard's own order (left arrow on the left) in every language
        val keys = listOf(
            RemoteNavKey("escape", stringResource(R.string.remote_key_esc), null, stringResource(R.string.remote_key_esc_desc)),
            RemoteNavKey("tab", stringResource(R.string.remote_key_tab), null, stringResource(R.string.remote_key_tab)),
            RemoteNavKey("left", null, NectarIcons.ArrowLeft, stringResource(R.string.remote_key_left_desc)),
            RemoteNavKey("up", null, NectarIcons.ArrowUp, stringResource(R.string.remote_key_up_desc)),
            RemoteNavKey("down", null, NectarIcons.ArrowDown, stringResource(R.string.remote_key_down_desc)),
            RemoteNavKey("right", null, NectarIcons.ArrowRight, stringResource(R.string.remote_key_right_desc)),
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Absolute.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (navKey in keys) {
                Surface(
                    shape = MaterialTheme.shapes.small,
                    color = MaterialTheme.colorScheme.surface,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    modifier = Modifier
                        .weight(1f)
                        .height(36.dp)
                        .semantics(mergeDescendants = true) {
                            role = Role.Button
                            contentDescription = navKey.a11yLabel
                        }
                        .clickable(role = Role.Button) { onKey(navKey.key, null) },
                ) {
                    Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 2.dp)) {
                        if (navKey.iconRes != null) {
                            Icon(
                                painter = painterResource(navKey.iconRes),
                                contentDescription = null,
                                modifier = Modifier.size(NectarIconSize.Sm),
                            )
                        } else {
                            Text(
                                text = navKey.label.orEmpty(),
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
        }

        if (showExtraKeys) {
            val extra = listOf(
                Triple("home", stringResource(R.string.remote_key_home), stringResource(R.string.remote_key_home)),
                Triple("end", stringResource(R.string.remote_key_end), stringResource(R.string.remote_key_end)),
                Triple("delete", stringResource(R.string.remote_key_del), stringResource(R.string.remote_key_del_desc)),
                Triple("copy", stringResource(R.string.remote_key_copy), stringResource(R.string.remote_key_copy)),
                Triple("paste", stringResource(R.string.remote_key_paste), stringResource(R.string.remote_key_paste)),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for ((key, label, a11yLabel) in extra) {
                    val isShortcut = key == "copy" || key == "paste"
                    Surface(
                        shape = MaterialTheme.shapes.small,
                        color = MaterialTheme.colorScheme.surface,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                        modifier = Modifier
                            .weight(1f)
                            .height(36.dp)
                            .semantics(mergeDescendants = true) {
                                role = Role.Button
                                contentDescription = a11yLabel
                            }
                            .clickable(role = Role.Button) { onKey(key, if (isShortcut) emptyList() else null) },
                    ) {
                        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 2.dp)) {
                            Text(
                                text = label,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PresentationView(
    pcId: String,
    pcName: String,
    core: Core,
    onStatus: (Core.RemoteAccess) -> Unit,
    pageActive: Boolean = true,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    var laserHeld by remember { mutableStateOf(false) }
    val laserXState = remember { mutableFloatStateOf(0.5f) }
    val laserYState = remember { mutableFloatStateOf(0.5f) }
    LaunchedEffect(pageActive) {
        if (!pageActive && laserHeld) {
            laserHeld = false
            core.remoteLaser(pcId, false)
        }
    }
    LaunchedEffect(laserHeld) {
        onBusyChange(laserHeld)
        onSwipeLockChange(laserHeld)
    }
    DisposableEffect(Unit) {
        onDispose {
            onBusyChange(false)
            onSwipeLockChange(false)
        }
    }

    // While held, say it again every second even if it hasn't moved: the PC
    // hides a dot that stops hearing from its phone.
    LaunchedEffect(laserHeld, pcId) {
        while (laserHeld) {
            delay(1000)
            core.remoteLaser(pcId, true, laserXState.floatValue, laserYState.floatValue)
        }
    }

    // Follow the phone's gyroscope / rotation vector while the laser button is held.
    DisposableEffect(laserHeld, pcId) {
        if (!laserHeld) return@DisposableEffect onDispose {}

        val sensorManager = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
        val rotationSensor = sensorManager?.getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR)
            ?: sensorManager?.getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR)

        var baseYaw: Float? = null
        var basePitch: Float? = null
        val rotationMatrix = FloatArray(9)
        val orientation = FloatArray(3)

        val listener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                SensorManager.getRotationMatrixFromVector(rotationMatrix, event.values)
                SensorManager.getOrientation(rotationMatrix, orientation)
                val yaw = orientation[0]
                val pitch = orientation[1]
                val bYaw = baseYaw ?: yaw.also { baseYaw = it }
                val bPitch = basePitch ?: pitch.also { basePitch = it }

                // ~35 degrees (~0.6 rad) full sweep across the screen
                var dYaw = yaw - bYaw
                if (dYaw > Math.PI.toFloat()) dYaw -= (2.0 * Math.PI).toFloat()
                if (dYaw < -Math.PI.toFloat()) dYaw += (2.0 * Math.PI).toFloat()
                val dPitch = pitch - bPitch

                val nx = (0.5f + dYaw / 0.65f).coerceIn(0f, 1f)
                val ny = (0.5f + dPitch / 0.50f).coerceIn(0f, 1f)
                laserXState.floatValue = nx
                laserYState.floatValue = ny
                core.remoteLaser(pcId, true, nx, ny)
            }

            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
        }

        if (rotationSensor != null) {
            sensorManager?.registerListener(listener, rotationSensor, SensorManager.SENSOR_DELAY_GAME)
        }
        onDispose {
            sensorManager?.unregisterListener(listener)
        }
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // Huge Next Slide button (easy to hit without looking)
        Button(
            onClick = { core.remoteSlide(pcId, "next", onStatus) },
            shape = MaterialTheme.shapes.extraLarge,
            modifier = Modifier
                .fillMaxWidth()
                .height(96.dp),
        ) {
            Text(
                stringResource(R.string.remote_slide_next),
                style = MaterialTheme.typography.headlineSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        // Previous Slide button
        FilledTonalButton(
            onClick = { core.remoteSlide(pcId, "previous", onStatus) },
            shape = MaterialTheme.shapes.extraLarge,
            modifier = Modifier
                .fillMaxWidth()
                .height(64.dp),
        ) {
            Text(
                stringResource(R.string.remote_slide_prev),
                style = MaterialTheme.typography.titleLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        // Start / End / Black screen row
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = { core.remoteSlide(pcId, "start", onStatus) },
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp),
                modifier = Modifier.weight(0.98f).height(48.dp),
            ) {
                Text(
                    stringResource(R.string.remote_slide_start),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            OutlinedButton(
                onClick = { core.remoteSlide(pcId, "stop", onStatus) },
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp),
                modifier = Modifier.weight(0.88f).height(48.dp),
            ) {
                Text(
                    stringResource(R.string.remote_slide_stop),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            OutlinedButton(
                onClick = { core.remoteSlide(pcId, "black", onStatus) },
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp),
                modifier = Modifier.weight(1.22f).height(48.dp),
            ) {
                Text(
                    stringResource(R.string.remote_slide_black),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        // Hold for laser pointer pad (supports both gyroscope tilt and finger drag)
        val primaryColor = MaterialTheme.colorScheme.primary
        val laserDesc = stringResource(
            if (laserHeld) R.string.remote_laser_active else R.string.remote_laser_hold,
            pcName,
        )
        Surface(
            shape = MaterialTheme.shapes.extraLarge,
            color = if (laserHeld) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = if (laserHeld) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
            border = BorderStroke(
                width = if (laserHeld) 2.dp else 1.dp,
                color = if (laserHeld) primaryColor else MaterialTheme.colorScheme.outlineVariant,
            ),
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .semantics { contentDescription = laserDesc }
                .pointerInput(pcId) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val w = size.width.coerceAtLeast(1).toFloat()
                        val h = size.height.coerceAtLeast(1).toFloat()
                        val initX = (down.position.x / w).coerceIn(0f, 1f)
                        val initY = (down.position.y / h).coerceIn(0f, 1f)
                        laserXState.floatValue = initX
                        laserYState.floatValue = initY
                        laserHeld = true
                        core.remoteLaser(pcId, true, initX, initY)

                        while (true) {
                            val event = awaitPointerEvent()
                            val active = event.changes.firstOrNull { it.pressed } ?: break
                            val d = active.positionChange()
                            if (hypot(d.x, d.y) > 0.5f) {
                                val nx = (active.position.x / w).coerceIn(0f, 1f)
                                val ny = (active.position.y / h).coerceIn(0f, 1f)
                                laserXState.floatValue = nx
                                laserYState.floatValue = ny
                                core.remoteLaser(pcId, true, nx, ny)
                                active.consume()
                            }
                        }

                        laserHeld = false
                        core.remoteLaser(pcId, false)
                    }
                },
        ) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (laserHeld) {
                    Canvas(Modifier.fillMaxSize()) {
                        val pt = Offset(laserXState.floatValue * size.width, laserYState.floatValue * size.height)
                        drawCircle(
                            color = primaryColor.copy(alpha = 0.28f),
                            radius = 26.dp.toPx(),
                            center = pt,
                        )
                        drawCircle(
                            color = primaryColor,
                            radius = 8.dp.toPx(),
                            center = pt,
                        )
                    }
                }
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.padding(20.dp),
                ) {
                    Text(
                        stringResource(
                            if (laserHeld) R.string.remote_laser_active else R.string.remote_laser_hold,
                            pcName,
                        ),
                        style = MaterialTheme.typography.titleMedium,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        stringResource(R.string.remote_volume_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (laserHeld) {
                            MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }
    }
}

private data class RemoteNavKey(
    val key: String,
    val label: String?,
    val iconRes: Int?,
    val a11yLabel: String,
)

/** The screen density (xxhdpi) the touchpad speeds and scroll steps were tuned at. */

/**
 * [value] kept at least [inset] inside 0..[extent]; the middle of [extent]
 * when it's too small for that inset on both sides.
 */
internal fun clampToInset(value: Float, inset: Float, extent: Float): Float =
    if (extent <= 2 * inset) extent / 2f else value.coerceIn(inset, extent - inset)
