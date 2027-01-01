// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Activity
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.database.ContentObserver
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.OrientationEventListener
import android.view.Surface
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.audio.PcSoundMute
import app.nectarlink.android.audio.PcSoundMutedChip
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreMirror
import app.nectarlink.android.core.InputDrops
import app.nectarlink.android.ui.KeepScreenOn
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.ControlPage
import app.nectarlink.android.ui.remote.pages.EditedBar
import app.nectarlink.android.ui.remote.pages.EditedSide
import app.nectarlink.android.ui.remote.pages.EditedSides
import app.nectarlink.android.ui.remote.pages.FullScreenEditCard
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PageStage
import app.nectarlink.android.ui.remote.pages.Runs
import app.nectarlink.android.ui.remote.pages.ScreenEditing
import app.nectarlink.android.ui.remote.pages.rememberScreenButtons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.unlock.FingerCheck
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PcDisplay
import app.nectarlink.core.PenSample
import app.nectarlink.core.TouchPhase
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

private fun isSystemAutoRotateOn(context: Context): Boolean =
    runCatching {
        Settings.System.getInt(
            context.contentResolver,
            Settings.System.ACCELEROMETER_ROTATION,
            0,
        ) == 1
    }.getOrDefault(false)

/** The pad over the picture needs this much width; a tablet has it upright too. */
private const val PAD_MIN_WIDTH_DP = 600

/** What [PcMirrorView] keys its view-only state by while it shows the PC's webcam. */
private const val PC_CAMERA_SOURCE = "camera"

/**
 * Live PC-to-Phone Reverse Mirroring viewer ("View Your PC").
 * Decodes the PC's low-latency H.264/H.265/AV1 stream onto a single persistent [TextureView]
 * across portrait and immersive landscape full-screen modes, mapping touch, Mouse pointer,
 * drag, two-finger scroll, pinch zoom, right-click, and keyboard input back to the PC.
 *
 * With [watch] (Play on phone), it shows what that PC player plays instead, full screen,
 * and sends the PC nothing: a tap calls [onTap].
 *
 * [touchpadSensitivity] sets the pointer speed in full-screen Mouse mode (defaults to `1f`).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PcMirrorView(
    pcId: String,
    pcName: String,
    core: Core,
    modifier: Modifier = Modifier,
    isFullScreen: Boolean = false,
    onFullScreenChange: (Boolean) -> Unit = {},
    watch: String? = null,
    window: String? = null,
    camera: Boolean = false,
    /** This device is a new monitor of the PC, in its own shape, rather than showing one the PC has. */
    asMonitor: Boolean = false,
    selectedDisplay: Int? = null,
    onDisplayChange: (Int) -> Unit = {},
    onChooseSource: (() -> Unit)? = null,
    sourceSelectionTick: Int = 0,
    onTap: () -> Unit = {},
    touchpadSensitivity: Float? = null,
    onStatus: (Core.RemoteAccess) -> Unit = {},
    resolution: Int = if (watch != null) 1080 else 720,
    frameRate: Int = 30,
    onStreamQuality: () -> Unit = {},
    /** The page whose buttons these are, and what it works with; without, there are no buttons. */
    page: ControlPage? = null,
    stage: PageStage? = null,
    /** Somebody edits the page's buttons where they are; null while nobody does. */
    editing: ScreenEditing? = null,
    /** Starts editing from full screen; the card's pencil is in the header. */
    onEdit: (() -> Unit)? = null,
    /** Somebody picked the Gamepad over the picture outside of it: it opens in full screen, and [onPadOpened] hears it. */
    openPadNow: Boolean = false,
    onPadOpened: () -> Unit = {},
) {
    val context = LocalContext.current
    val screen = page?.screen ?: PageKinds.screen()
    val activeButtons = if (isFullScreen) screen.left.buttons + screen.right.buttons else screen.bar.buttons
    // The PC's webcam is view only, as an app window is: its place in what follows.
    val viewOnly = window ?: PC_CAMERA_SOURCE.takeIf { camera }
    val controlsEnabled = watch == null && viewOnly == null
    val showDeckControls = controlsEnabled && activeButtons.any { it.act is Act.Deck }
    // Only what this view uses of the PC, so other state changes don't recompose it.
    val pcInfo by remember(core, pcId, showDeckControls) {
        core.state.map { PcViewInfo.of(it.device(pcId), showDeckControls) }.distinctUntilChanged()
    }.collectAsStateWithLifecycle(remember(core, pcId, showDeckControls) {
        PcViewInfo.of(core.state.value.device(pcId), showDeckControls)
    })
    val view = LocalView.current
    val configuration = LocalConfiguration.current
    val reducedMotion = LocalReducedMotion.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val keyboardFocusRequester = remember { FocusRequester() }

    val mirrorConfig by core.pcMirrorConfig.collectAsStateWithLifecycle()
    val failedPc by core.pcMirrorCaptureFailed.collectAsStateWithLifecycle()
    val secureScreenState by core.pcMirrorSecureScreen.collectAsStateWithLifecycle()
    val held by core.pcMirrorHeld.collectAsStateWithLifecycle()
    val captureFailed = failedPc == pcId
    val heldFor = held?.takeIf { it.pcId == pcId }?.why
    // Another source helps when the picked one is gone; the whole screen is worth asking for again.
    val chooseAfterFailure = onChooseSource.takeIf { heldFor == null && (viewOnly != null || selectedDisplay != null) }
    val activeConfig = mirrorConfig?.takeIf { it.pcId == pcId }
    val effectiveCodec = activeConfig?.codec ?: "h264"

    // Sound on phone: the PC's sound with its screen, from a PC that sends it.
    val pcSendsSound = pcInfo.sendsSound
    val soundOffered = PcViewerSound.offered(watching = watch != null || viewOnly != null, pcSends = pcSendsSound)
    var soundOn by remember { mutableStateOf(PcViewerSound.isOn(context)) }
    val withSound = PcViewerSound.asks(soundOn, watching = watch != null || viewOnly != null, pcSends = pcSendsSound)
    // Opened with sound by the user, it's meant to be heard. Saved, so the view coming back
    // by itself (a new Activity, a lost connection) leaves sound muted by unplugging muted.
    var openedWithSound by rememberSaveable(pcId) { mutableStateOf(false) }
    LaunchedEffect(withSound) {
        if (withSound && !openedWithSound) {
            openedWithSound = true
            PcSoundMute.unmute(context)
        }
    }
    val secureScreen = secureScreenState?.takeIf { it.pcId == pcId && controlsEnabled }
    val inlineWindow = viewOnly != null && !isFullScreen
    var showKeyboardBar by rememberSaveable { mutableStateOf(false) }
    // Full screen only: Touch (direct taps) or Mouse (pointer ring dragged like a touchpad).
    // Pauses back to Touch when leaving full screen for portrait.
    var controlMode by remember(pcId) { mutableStateOf(PcControlModePrefs.get(context, pcId)) }
    // Full-screen immersion mode: hide sidebars/overlay controls, restore from the faint top handle (#1308).
    var controlsHidden by rememberSaveable(pcId) { mutableStateOf(false) }
    // The Gamepad over the picture, from its button until Leave. With the phone upright it's away, not
    // left: it comes back sideways, and the game keeps its controller meanwhile.
    var padOpen by rememberSaveable(pcId) { mutableStateOf(false) }
    var padMouse by rememberSaveable(pcId) { mutableStateOf(false) }
    var padChoosing by remember(pcId) { mutableStateOf(false) }
    // Its parts as somebody arranges them now, as they'd be saved; null while nobody does.
    var padDraft by rememberSaveable(pcId) { mutableStateOf<String?>(null) }
    val padFits = configuration.orientation == Configuration.ORIENTATION_LANDSCAPE || configuration.screenWidthDp >= PAD_MIN_WIDTH_DP
    val padShown = padOpen && padFits && isFullScreen && controlsEnabled && !captureFailed && editing == null
    val padShows = when {
        controlsHidden || showKeyboardBar -> PcPadShows.NOTHING
        padMouse -> PcPadShows.MOUSE
        else -> PcPadShows.PAD
    }
    val padUp = padShown && padShows == PcPadShows.PAD
    // Only while the pad is there to arrange: with the phone upright a controller plays on. Read by the handlers too.
    val padArranging by rememberUpdatedState(padDraft != null && padShown)
    // With the Gamepad the pointer is always the one a finger drags, whatever full screen is set to:
    // it reaches small buttons, and what lies under the bar.
    val mouseActive = isFullScreen && controlsEnabled &&
        if (padShown) padShows != PcPadShows.PAD else controlMode == PcControlMode.Mouse
    // Its own mouse mode. Hiding the controls or typing doesn't move the PC's pointer in the middle of a game.
    val pointerShown = mouseActive && (!padShown || padMouse)
    val mouseSensitivity = touchpadSensitivity ?: 1f
    val typedState: MutableState<TextFieldValue> =
        rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue("")) }
    LaunchedEffect(viewOnly, sourceSelectionTick) {
        showKeyboardBar = false
        typedState.value = TextFieldValue("")
    }
    // Pinch zoom belongs to the selected source.
    val zoomState: MutableState<PcZoom> = remember(pcId, viewOnly, sourceSelectionTick, inlineWindow) { mutableStateOf(PcZoom()) }
    var zoom by zoomState
    // The stylus as the PC's pen tablet, on a PC that takes it, unless this
    // phone's Settings make it a finger; fingers stay gestures.
    val stylusPrefs by remember(context) { PcPenPrefs.prefs(context) }.collectAsStateWithLifecycle()
    val currentStylusPrefs by rememberUpdatedState(stylusPrefs)
    // On Linux the desktop puts a pen tablet on a screen of its own choice, which a new monitor
    // isn't: there the stylus is a finger.
    val penTaken = pcInfo.takesPen && controlsEnabled && stylusPrefs.useAsPen && !(asMonitor && pcInfo.os == "linux")
    val currentPenTaken by rememberUpdatedState(penTaken)
    val pen = remember(pcId) { PenTracker() }
    val penNearState: MutableState<Boolean> = remember(pcId) { mutableStateOf(false) }
    var penNear by penNearState
    // The newest sample while the pen is near, kept once it goes, for the
    // hover ring: read only while drawing, so a moving pen redraws the ring
    // without recomposing the viewer.
    val penMarkState: MutableState<PenSample?> = remember(pcId) { mutableStateOf(null) }
    val penHoveringState: MutableState<Boolean> = remember(pcId) { mutableStateOf(false) }
    var penHovering by penHoveringState
    // The one-time hint, the first time the pen comes near a PC that takes it.
    var showPenHint by remember { mutableStateOf(false) }
    LaunchedEffect(penNear, penTaken) {
        if (penNear && penTaken && PcPenPrefs.takePenHint(context)) showPenHint = true
    }
    // Low latency from the moment the pen comes near until a while after it goes.
    val penInUseState: MutableState<Boolean> = remember(pcId) { mutableStateOf(false) }
    var penInUse by penInUseState
    LaunchedEffect(penNear) {
        if (!penNear) delay(PenMath.LOW_LATENCY_LINGER_MS)
        penInUse = penNear
    }
    val penLowLatency = penTaken && penInUse
    DisposableEffect(view, penLowLatency) {
        // Every pen sample as it comes, rather than batched (and resampled) once a frame.
        if (penLowLatency && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_POINTER)
        }
        val wifi = if (penLowLatency) holdLowLatencyWifi(context) else null
        onDispose {
            wifi?.let { if (it.isHeld) runCatching { it.release() } }
            if (penLowLatency && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_NONE)
            }
        }
    }
    DisposableEffect(pcId, penTaken) {
        onDispose {
            pen.away(SystemClock.uptimeMillis())?.let { core.sendPcMirrorPen(pcId, listOf(it)) }
            penNear = false
            penHovering = false
        }
    }
    var appZoomEnabled by remember(pcId, viewOnly, sourceSelectionTick, isFullScreen) { mutableStateOf(false) }

    var autoHiddenControls by remember(pcId) { mutableStateOf(false) }
    var revealedControlsAtMs by remember(pcId) { mutableLongStateOf(0L) }
    val autoHideGamepad by remember(context) { GamepadPrefs.autoHideControls(context) }.collectAsStateWithLifecycle()
    val currentAutoHideGamepad by rememberUpdatedState(autoHideGamepad)
    val currentControlsHidden by rememberUpdatedState(controlsHidden)
    LaunchedEffect(isFullScreen) {
        if (!isFullScreen) {
            controlsHidden = false
            autoHiddenControls = false
        }
    }

    // A USB-C / Bluetooth controller attached to the phone (#1308) and the pad over the picture play
    // the same controller on the PC, which is plugged in and out here for both.
    val padTouch = remember(pcId) { java.util.concurrent.atomic.AtomicReference(PadSnapshot()) }
    var padDrawn by remember(pcId) { mutableStateOf(PadSnapshot()) }
    val padOptions by remember(context) { GamepadPrefs.options(context) }.collectAsStateWithLifecycle()
    var padAttempt by remember(pcId) { mutableIntStateOf(0) }
    val padRef = remember(pcId) { java.util.concurrent.atomic.AtomicReference(PadSnapshot()) }
    var padAccess by remember(pcId) { mutableStateOf<Core.PadAccess?>(null) }
    // Read by the handlers as a touch or a button comes, between two compositions.
    val padSends = remember(pcId) { java.util.concurrent.atomic.AtomicBoolean(false) }
    var padPluggedIn by remember(pcId) { mutableStateOf(false) }
    var padDriverWarned by remember(pcId) { mutableStateOf(false) }
    val padLifecycle = LocalLifecycleOwner.current.lifecycle
    // Not collectAsStateWithLifecycle: that stops looking just as the state falls below STARTED.
    val padLifecycleState by padLifecycle.currentStateFlow.collectAsState()
    val padOnScreen = padLifecycleState.isAtLeast(Lifecycle.State.STARTED)
    val physicalPadEligible = controlsEnabled && pcInfo.takesGamepad && !showKeyboardBar
    val physicalGamepad = rememberPhysicalGamepadBridge(
        enabled = physicalPadEligible,
        trackSnapshotState = false,
        onActiveInput = { now ->
            if (isFullScreen && controlsEnabled && PhysicalGamepadMapper.shouldAutoHide(
                    autoHideEnabled = currentAutoHideGamepad,
                    currentlyHidden = currentControlsHidden,
                    choosing = padChoosing || padArranging,
                    activePhysicalInput = true,
                    nowMs = now,
                    revealedManuallyAtMs = revealedControlsAtMs,
                )
            ) {
                controlsHidden = true
                autoHiddenControls = true
            }
        },
        onSnapshotChanged = { snap, urgent, _ ->
            val before = padTouch.get().merge(padRef.getAndSet(snap))
            val after = padTouch.get().merge(snap)
            padDrawn = after
            if (padSends.get() && !padArranging && after != before) {
                core.remotePad(pcId, after, coalesce = !(urgent || after.isUrgentAfter(before)))
            }
        },
    )
    val padWanted = controlsEnabled && pcInfo.online && !pcInfo.onlyBluetooth && !captureFailed && secureScreen == null &&
        // Arranging the pad leaves a controller that's plugged in where it is, and plugs none in.
        padOnScreen && (!padArranging || padAccess == Core.PadAccess.Allowed) && (padOpen || (pcInfo.takesGamepad && physicalGamepad.hasController))
    val padAllowedState = padAccess == Core.PadAccess.Allowed && padWanted
    SideEffect { padSends.set(padAllowedState) }

    fun onPadTouch(next: PadSnapshot) {
        val before = padTouch.getAndSet(next).merge(padRef.get())
        val after = next.merge(padRef.get())
        padDrawn = after
        if (padSends.get() && !padArranging && after != before) core.remotePad(pcId, after, coalesce = !after.isUrgentAfter(before))
    }

    /** What the PC's controller has down now: nothing while the pad is arranged. */
    fun padHeld(): PadSnapshot = if (padArranging) PadSnapshot() else padTouch.get().merge(padRef.get())
    LaunchedEffect(padArranging) {
        if (padArranging && padSends.get()) core.remotePad(pcId, PadSnapshot(), coalesce = false)
    }
    // The mouse, the keyboard, the options or Windows' question came: every finger lets go. Here too,
    // because a pad that's gone at once can't say so itself.
    val padTakesTouches = padUp && !padChoosing && !padArranging && secureScreen == null
    LaunchedEffect(padTakesTouches) { if (!padTakesTouches) onPadTouch(PadSnapshot()) }
    val padRumbling = rememberPadRumble(
        core, pcId,
        on = padAllowedState && padOptions.rumble && !padArranging,
        controllerId = physicalGamepad.connectedDevices.firstOrNull()?.id,
    )
    val physicalPadRecent = rememberPhysicalGamepadRecentlyActive(physicalGamepad.lastActivityMs)
    KeepScreenOn(pcInfo.online && physicalPadRecent)

    val padDriverText = stringResource(R.string.gamepad_driver_text, pcName)
    val currentPadShown by rememberUpdatedState(padShown)
    LaunchedEffect(pcId, padWanted, padAttempt) {
        if (!padWanted) {
            if (padPluggedIn || padAccess != null) {
                padPluggedIn = false
                padAccess = null
                padRef.set(PadSnapshot())
                padTouch.set(PadSnapshot())
                padDrawn = PadSnapshot()
                core.remotePadOff(pcId)
            }
            return@LaunchedEffect
        }
        padPluggedIn = true
        keepPadPluggedIn({ core.remotePadPlugIn(pcId, padHeld()) }, { core.remoteCheck(pcId) }) { result ->
            padAccess = result
            // The Gamepad has a card for it.
            if (result == Core.PadAccess.DriverMissing && !padDriverWarned && !currentPadShown) {
                padDriverWarned = true
                Toast.makeText(context, padDriverText, Toast.LENGTH_LONG).show()
            }
        }
    }
    // Also with nothing held, while somebody types: a PC without news for a minute unplugs it.
    LaunchedEffect(pcId, padAllowedState) {
        if (!padAllowedState) return@LaunchedEffect
        while (true) {
            core.remotePad(pcId, padHeld(), coalesce = true)
            delay(PAD_REPEAT_MS)
        }
    }
    // What the pad says. After a lost link it goes on from "offline" to playing, without a word in between.
    var padWasAway by remember(pcId) { mutableStateOf(false) }
    LaunchedEffect(pcInfo.online, padAccess) {
        if (!pcInfo.online) padWasAway = true else if (padAccess != null) padWasAway = false
    }
    val padSays = when {
        pcInfo.onlyBluetooth -> Core.PadAccess.OnlyBluetooth
        !pcInfo.online || (padWasAway && padAccess == null) -> Core.PadAccess.Offline
        else -> padAccess
    }
    FeelLostLink(pcId, padSays, felt = padShown && padOptions.vibration && padOnScreen)
    LaunchedEffect(physicalGamepad.hasController, autoHiddenControls) {
        if (!physicalGamepad.hasController && autoHiddenControls) {
            controlsHidden = false
            autoHiddenControls = false
        }
    }
    DisposableEffect(pcId) {
        onDispose {
            if (padPluggedIn) {
                padPluggedIn = false
                core.remotePadOff(pcId)
            }
        }
    }

    var viewingSession by remember(core, pcId, watch) { mutableStateOf<Any?>(null) }
    var asked by remember(core, pcId, watch) { mutableStateOf(false) }
    fun stopViewing() {
        viewingSession = null
        if (asked) {
            asked = false
            android.util.Log.i("PcMirrorView", "stopPcMirror")
            core.stopPcMirror(pcId)
        }
    }
    if (watch == null) {
        // Stop on the lifecycle event, even when the view cannot recompose in the background.
        LifecycleStartEffect(core, pcId) {
            viewingSession = Any()
            onStopOrDispose { stopViewing() }
        }
    } else {
        // Play on phone keeps its sound when the activity goes into the background.
        DisposableEffect(core, pcId, watch) {
            viewingSession = Any()
            onDispose { stopViewing() }
        }
    }
    val session = viewingSession
    val canView = session != null && (watch != null || pcInfo.online)
    var requestTick by rememberSaveable(pcId) { mutableIntStateOf(0) }
    // What somebody here asked for last: this page, another source, Try again. Saved, so the
    // phone turning, or coming back to the app, isn't one of them.
    var askedFor by rememberSaveable(pcId, watch) { mutableStateOf<String?>(null) }
    val attempt = remember(core, pcId, watch, session, canView, requestTick, sourceSelectionTick) { Any() }
    val surfaceState: MutableState<DecoderTarget<Surface>?> = remember { mutableStateOf(null) }
    val surface by surfaceState
    var hasRenderedFrame by remember(attempt) { mutableStateOf(false) }
    var initialRequestFinished by remember(attempt) { mutableStateOf(false) }
    var reconnectTick by remember { mutableIntStateOf(0) }
    fun setSoundOn(on: Boolean) {
        soundOn = on
        if (on) PcSoundMute.unmute(context)
        PcViewerSound.setOn(context, on)
        reconnectTick++
    }
    // Portal IDs are scoped to the current grant, not to the Activity or the PC.
    var displays by remember(attempt) { mutableStateOf<List<PcDisplay>>(emptyList()) }
    var display by remember(attempt) { mutableStateOf(selectedDisplay) }
    LaunchedEffect(attempt, hasRenderedFrame, captureFailed) {
        // A new monitor is the only one that shows here: no swipe leads to another.
        if (canView && controlsEnabled && !asMonitor && hasRenderedFrame && !captureFailed && displays.isEmpty()) {
            val available = core.pcDisplays(pcId)
            ensureActive()
            if (viewingSession === session && available != null) displays = available
        }
    }
    // The screen that streams. With none asked for, that's the PC's main one.
    val screenIndex = ScreenSwipeMath.currentIndex(displays, display, { it.id.toInt() }, { it.primary })
    val currentScreenIndex by rememberUpdatedState(screenIndex)
    val showScreens = canView && controlsEnabled && !captureFailed && displays.size > 1
    // Each switch to another screen is one generation: the request and the decoder
    // restart together for it, in whichever order their effects run.
    var streamGen by remember(attempt) { mutableIntStateOf(0) }
    // The generation whose first frame is on the video.
    var renderedGen by remember(attempt) { mutableIntStateOf(-1) }
    // Packets from before a switch show the old screen: the decoder drops them.
    var streamGate by remember(attempt) { mutableStateOf(StreamGate()) }
    val startedGen = remember(attempt) { intArrayOf(0) }
    fun switchStep(index: Int) {
        val screen = displays.getOrNull(index) ?: return
        if (viewingSession !== session) return
        // Any format from here on: the PC stops the capture of an earlier switch
        // that may never have sent one.
        streamGate = StreamGate(gen = streamGen + 1, since = core.pcMirrorConfigSeq(), display = screen.id.toInt())
        display = screen.id.toInt()
        onDisplayChange(screen.id.toInt())
        streamGen++
        zoom = PcZoom()
    }
    val swipeScope = rememberCoroutineScope()
    val swipe = remember { ScreenSwipeState(swipeScope) }
    val pressRef = remember { PressRef() }
    // Mouse mode pointer (0..1 on the PC screen) and last Touch tap on this screen.
    // Reset to centre on a new viewing session or screen switch.
    val pointerPosState: MutableState<PointerPos> = remember(attempt) { mutableStateOf(PointerPos()) }
    var pointerPos by pointerPosState
    val lastTouchPosState: MutableState<PointerPos?> = remember(attempt) { mutableStateOf(null) }
    var lastTouchPos by lastTouchPosState
    val mouseHoldingState: MutableState<Boolean> = remember(attempt) { mutableStateOf(false) }
    val showMouseHintState: MutableState<Boolean> = remember { mutableStateOf(false) }
    var showMouseHint by showMouseHintState

    fun toggleControlMode() {
        val next = if (controlMode == PcControlMode.Mouse) PcControlMode.Touch else PcControlMode.Mouse
        if (next == PcControlMode.Mouse) {
            pointerPos = MouseModeMath.clampPointerToVisible(MouseModeMath.initialPointer(lastTouchPos), zoom)
        }
        controlMode = next
        PcControlModePrefs.set(context, pcId, next)
    }

    // The picture shows another screen's card until its first frame: a click
    // now would land on the screen it switched away from.
    fun leftClick() {
        if (!controlsEnabled || !hasRenderedFrame || captureFailed || swipe.awaitingFrame || secureScreen != null) return
        val p = pointerPos
        core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
        core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
    }

    fun rightClick(status: ((Core.RemoteAccess) -> Unit)? = null) {
        if (!controlsEnabled || !hasRenderedFrame || captureFailed || swipe.awaitingFrame || secureScreen != null) return
        if (mouseActive) {
            val p = pointerPos
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
        }
        core.remoteButton(pcId, "right", "click", status)
    }

    LaunchedEffect(secureScreen != null) {
        if (secureScreen != null) {
            pressRef.press?.release()
            mouseHoldingState.value = false
        }
    }

    LaunchedEffect(pointerShown) {
        if (pointerShown) {
            if (PcControlModePrefs.takeMouseHint(context)) {
                showMouseHint = true
            }
        } else {
            mouseHoldingState.value = false
            showMouseHint = false
        }
    }
    LaunchedEffect(showMouseHint) {
        if (showMouseHint) {
            delay(5_000L)
            showMouseHint = false
        }
    }
    LaunchedEffect(pointerShown, attempt, hasRenderedFrame, captureFailed) {
        if (pointerShown && hasRenderedFrame && !captureFailed && !swipe.awaitingFrame) {
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, pointerPos.x, pointerPos.y))
        }
    }
    SideEffect {
        swipe.count = if (showScreens) displays.size else 0
        swipe.reduced = reducedMotion
    }
    LaunchedEffect(attempt) { swipe.reset(currentScreenIndex) }
    LaunchedEffect(screenIndex, displays.size) { swipe.follow(screenIndex) }
    // Quick swipes in a row ask for where they end, once. A swipe under way may go on further.
    LaunchedEffect(swipe.anchor, swipe.awaitingFrame, swipe.dragging) {
        if (!swipe.awaitingFrame || swipe.dragging) return@LaunchedEffect
        delay(ScreenSwipeMath.SWITCH_DEBOUNCE_MS)
        ScreenSwipeMath.switchRequest(swipe.anchor, currentScreenIndex)?.let { switchStep(it) }
    }
    // The screen shown is the one streaming, and its first frame is here.
    LaunchedEffect(swipe.awaitingFrame, swipe.anchor, screenIndex, renderedGen, streamGen) {
        if (swipe.awaitingFrame && swipe.anchor == screenIndex && renderedGen == streamGen) {
            swipe.frameArrived()
        }
    }
    // The Screen button opens a list of the PC's screens to pick from.
    var showScreenPicker by remember { mutableStateOf(false) }
    val pickScreen: (Int) -> Unit = { index ->
        if (showScreens && viewingSession === session) {
            swipe.goTo(index)
            // The first pick teaches the three-finger swipe (works in both Touch and Mouse modes).
            if (ScreenSwipeTips.takeButtonHint(context)) swipe.showHint()
        }
    }

    // Full-screen overlay & auto-rotate state
    var overlayVisible by remember { mutableStateOf(true) }
    var overlayRevealTick by remember { mutableIntStateOf(0) }
    var enteredViaButton by rememberSaveable { mutableStateOf(false) }
    // The rotate button's choice in full screen: true sideways, false upright, null with the phone.
    var rotateLock by rememberSaveable { mutableStateOf<Boolean?>(null) }
    var suppressAutoEnterInLandscape by rememberSaveable { mutableStateOf(false) }
    var autoRotateEnabled by remember { mutableStateOf(isSystemAutoRotateOn(context)) }
    val touchExplorationEnabled = app.nectarlink.android.ui.rememberTouchExploration()

    val currentIsFullScreen by rememberUpdatedState(isFullScreen)
    val currentOnFullScreenChange by rememberUpdatedState(onFullScreenChange)

    // Not what the activity has now: coming back from the Gamepad that's still its landscape,
    // which would stay on every page after this one.
    val restOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED

    fun bumpOverlay() {
        overlayVisible = true
        overlayRevealTick++
    }

    // How the phone was turned before the Gamepad laid it sideways.
    var padTurnedFrom by remember { mutableStateOf<(() -> Unit)?>(null) }

    fun openPad() {
        // Where the pointer starts, for the first tap on Mouse.
        if (controlMode == PcControlMode.Touch) pointerPos = MouseModeMath.initialPointer(lastTouchPos)
        padMouse = false
        padChoosing = false
        showKeyboardBar = false
        padOpen = true
        if (!padFits) {
            val (lock, byButton) = rotateLock to enteredViaButton
            padTurnedFrom = {
                rotateLock = lock
                enteredViaButton = byButton
            }
            // Turned by hand now, so holding the phone upright doesn't close full screen.
            enteredViaButton = true
            rotateLock = true
        }
    }

    fun leavePad() {
        padOpen = false
        padMouse = false
        padChoosing = false
        padDraft = null
        controlsHidden = false
        autoHiddenControls = false
        padTurnedFrom?.invoke()
        padTurnedFrom = null
    }
    // The pad lies on the whole picture; two fingers on it are two controls.
    LaunchedEffect(padUp) { if (padUp) zoom = PcZoom() }

    fun enterFullScreen(fromButton: Boolean) {
        // Full screen opens without it; only turning the phone back brings it back.
        if (fromButton) {
            padOpen = false
            padDraft = null
        }
        enteredViaButton = fromButton
        overlayVisible = true
        overlayRevealTick++
        currentOnFullScreenChange(true)
    }

    fun exitFullScreen(fromManualCollapse: Boolean) {
        if (fromManualCollapse) {
            suppressAutoEnterInLandscape = true
            if (padOpen) leavePad()
        }
        enteredViaButton = false
        rotateLock = null
        currentOnFullScreenChange(false)
    }

    // Just chosen to be a monitor: all of this screen is one, with nothing over it. Once for each
    // time it's chosen, so leaving full screen counts also after the phone turned.
    var monitorOpenedFor by rememberSaveable(pcId) { mutableStateOf<Int?>(null) }
    LaunchedEffect(asMonitor, sourceSelectionTick) {
        if (asMonitor && monitorOpenedFor != sourceSelectionTick) {
            monitorOpenedFor = sourceSelectionTick
            enterFullScreen(fromButton = true)
            controlsHidden = true
            autoHiddenControls = false
        }
    }

    LaunchedEffect(openPadNow) {
        if (openPadNow) {
            enterFullScreen(fromButton = true)
            openPad()
            onPadOpened()
        }
    }

    // The rotate button, only in full screen: it turns the picture the other way round and
    // keeps it so until full screen closes.
    fun rotate() {
        if (!currentIsFullScreen) return
        // Chosen by hand now, so holding the phone upright doesn't close it.
        enteredViaButton = true
        rotateLock = configuration.orientation != Configuration.ORIENTATION_LANDSCAPE
    }

    BackHandler(enabled = isFullScreen) {
        if (showKeyboardBar) {
            showKeyboardBar = false
        } else if (editing != null) {
            editing.state.back()
        } else if (padShown) {
            leavePad()
        } else {
            exitFullScreen(fromManualCollapse = true)
        }
    }
    GamepadBackHandler(
        physicalGamepad,
        // A lost link comes back by itself, and so should the game.
        playing = if (padShown) !showKeyboardBar && padDraft == null && (padAllowedState || padSays == Core.PadAccess.Offline) else padAllowedState,
        alwaysTwice = padShown,
    )

    // Observe Settings.System.ACCELEROMETER_ROTATION changes in real time.
    DisposableEffect(context) {
        autoRotateEnabled = isSystemAutoRotateOn(context)
        val uri = Settings.System.getUriFor(Settings.System.ACCELEROMETER_ROTATION)
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                autoRotateEnabled = isSystemAutoRotateOn(context)
            }
        }
        if (uri != null) {
            runCatching {
                context.contentResolver.registerContentObserver(uri, false, observer)
            }
        }
        onDispose {
            runCatching { context.contentResolver.unregisterContentObserver(observer) }
        }
    }

    // Listen to physical orientation via OrientationEventListener so auto-rotate into and out of
    // full-screen works whatever requestedOrientation is.
    DisposableEffect(context, controlsEnabled) {
        val listener = object : OrientationEventListener(context) {
            override fun onOrientationChanged(orientation: Int) {
                if (orientation == ORIENTATION_UNKNOWN) return
                val sysAuto = isSystemAutoRotateOn(context)
                autoRotateEnabled = sysAuto
                if (PcMirrorMath.isPhysicalLandscape(orientation)) {
                    if (
                        PcMirrorMath.shouldAutoEnterFullScreen(
                            sensorDegrees = orientation,
                            autoRotateEnabled = sysAuto,
                            isFullScreen = currentIsFullScreen,
                            suppressWhileInLandscape = suppressAutoEnterInLandscape,
                        )
                    ) {
                        enterFullScreen(fromButton = false)
                    }
                } else if (PcMirrorMath.isPhysicalPortrait(orientation)) {
                    if (suppressAutoEnterInLandscape) {
                        suppressAutoEnterInLandscape = false
                        val activity = context as? Activity
                        if (!currentIsFullScreen && sysAuto) {
                            activity?.requestedOrientation = restOrientation
                        }
                    }
                    if (
                        PcMirrorMath.shouldAutoExitFullScreen(
                            sensorDegrees = orientation,
                            autoRotateEnabled = sysAuto,
                            isFullScreen = currentIsFullScreen,
                            enteredViaButton = enteredViaButton,
                        )
                    ) {
                        exitFullScreen(fromManualCollapse = false)
                    }
                }
            }
        }
        // Watching stays full screen, however the phone is held.
        if (controlsEnabled && listener.canDetectOrientation()) {
            listener.enable()
        }
        onDispose {
            listener.disable()
        }
    }

    // Also follow configuration orientation changes when system auto-rotate is enabled
    // (for example, emulator window rotation).
    LaunchedEffect(configuration.orientation, autoRotateEnabled, controlsEnabled) {
        if (!autoRotateEnabled || !controlsEnabled) return@LaunchedEffect
        if (
            configuration.orientation == Configuration.ORIENTATION_LANDSCAPE &&
            !isFullScreen &&
            !suppressAutoEnterInLandscape
        ) {
            enterFullScreen(fromButton = false)
        } else if (
            configuration.orientation == Configuration.ORIENTATION_PORTRAIT &&
            isFullScreen &&
            !enteredViaButton
        ) {
            exitFullScreen(fromManualCollapse = false)
        }
    }

    var appliedFullScreen by remember { mutableStateOf(false) }

    // Apply orientation and immersive system bars for full-screen vs portrait.
    LaunchedEffect(isFullScreen, viewOnly, autoRotateEnabled, suppressAutoEnterInLandscape, view, rotateLock) {
        val activity = context as? Activity ?: return@LaunchedEffect
        val activityWindow = activity.window ?: return@LaunchedEffect
        val controller = WindowCompat.getInsetsController(activityWindow, view)

        if (isFullScreen) {
            appliedFullScreen = true
            activity.requestedOrientation = PcMirrorMath.fullScreenOrientation(rotateLock, watching = watch != null)
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsetsCompat.Type.systemBars())
        } else if (appliedFullScreen) {
            controller.show(WindowInsetsCompat.Type.systemBars())
            activity.requestedOrientation = if (viewOnly == null && (!autoRotateEnabled || suppressAutoEnterInLandscape)) {
                ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            } else {
                restOrientation
            }
        }
    }

    // On while the PC's screen is showing here. It used to set the window's flag and
    // never clear it, so the phone stopped sleeping anywhere in the app afterwards.
    app.nectarlink.android.ui.KeepScreenOn(hasRenderedFrame || swipe.awaitingFrame)

    PcScreenRefreshRate(frameRate, watch == null && hasRenderedFrame && !captureFailed)

    // Restore previous requestedOrientation and system bars when leaving PcMirrorView.
    DisposableEffect(view) {
        val activity = context as? Activity
        val window = activity?.window
        onDispose {
            if (window != null) {
                WindowCompat.getInsetsController(window, view)
                    .show(WindowInsetsCompat.Type.systemBars())
            }
            activity?.requestedOrientation = restOrientation
        }
    }

    // Auto-fade the full-screen slim overlay 3 seconds after the last action on the bar.
    // Under TalkBack, keep the row shown so every button stays reachable.
    LaunchedEffect(isFullScreen, overlayVisible, overlayRevealTick, touchExplorationEnabled) {
        if (isFullScreen && touchExplorationEnabled) {
            overlayVisible = true
        } else if (isFullScreen && overlayVisible) {
            delay(3_000L)
            overlayVisible = false
        }
    }

    // Focus the text field and open the IME when the keyboard bar is toggled on.
    LaunchedEffect(showKeyboardBar, controlsEnabled, captureFailed) {
        if (controlsEnabled && !captureFailed && showKeyboardBar) {
            runCatching { keyboardFocusRequester.requestFocus() }
            keyboardController?.show()
        } else {
            keyboardController?.hide()
        }
    }

    // In full screen, closing the phone's keyboard (via Back or its hide key) closes the
    // keys row too so the picture gets its room back immediately.
    val imeVisible = WindowInsets.isImeVisible
    var sawImeOpenForBar by remember { mutableStateOf(false) }
    LaunchedEffect(showKeyboardBar, isFullScreen, imeVisible) {
        if (!showKeyboardBar || !isFullScreen) {
            sawImeOpenForBar = false
        } else if (imeVisible) {
            sawImeOpenForBar = true
        } else if (sawImeOpenForBar) {
            sawImeOpenForBar = false
            showKeyboardBar = false
        }
    }

    val streamParams = PcMirrorStreamParams.of(resolution, frameRate)
    // Turned, or beside another app, it's a monitor of another shape, and asked for as that.
    val windowSize = LocalWindowInfo.current.containerSize
    val monitor = if (asMonitor && controlsEnabled) PcMonitor.of(windowSize, resolution) else null
    val maxSize = monitor?.let { maxOf(it.width, it.height) } ?: streamParams.maxSize
    val bitrate = streamParams.bitrate

    LaunchedEffect(attempt, maxSize, frameRate, bitrate, streamGen, withSound, monitor) {
        if (!canView || viewingSession !== session) return@LaunchedEffect
        val initialRequest = !initialRequestFinished
        if (!initialRequest && captureFailed) return@LaunchedEffect
        // Another screen: the old one's cached frame and format don't belong to it.
        val switching = streamGen != startedGen[0]
        startedGen[0] = streamGen
        if (!switching) {
            streamGate = StreamGate(gen = streamGen, since = core.pcMirrorConfigSeq(), display = display)
        }
        hasRenderedFrame = false
        android.util.Log.i(
            "PcMirrorView",
            "startPcMirror maxSize=$maxSize fps=$frameRate bitrate=$bitrate sound=$withSound",
        )
        val wanted = "$sourceSelectionTick/$requestTick"
        val byPerson = askedFor != wanted
        askedFor = wanted
        val request = core.startPcMirror(
            pcId,
            maxSize = maxSize,
            fps = frameRate,
            bitrate = bitrate,
            watch = watch,
            display = display,
            clearCachedVideo = true,
            sound = withSound,
            window = window,
            camera = camera,
            byPerson = byPerson,
            monitor = monitor,
        )
        if (request == null) {
            // Not sent, as the PC still asks its user: a yes brings the picture here all the same.
            if (core.pcMirrorHeld.value == CoreMirror.Held(pcId, CoreMirror.Why.ASKING)) {
                asked = true
                initialRequestFinished = true
            }
            return@LaunchedEffect
        }
        asked = true
        if (initialRequest) {
            // Let the queued request clear the old video cache before starting the decoder.
            request.join()
            initialRequestFinished = true
        }
    }

    val decoderMutex = remember { Mutex() }
    var useSoftwareDecoder by remember(pcId, effectiveCodec) { mutableStateOf(false) }

    // Hardware MediaCodec decode loop bound to the current Surface and normalized codec.
    // Resolution and orientation changes keep the same Surface and MediaCodec instance.
    LaunchedEffect(
        attempt,
        surface,
        effectiveCodec,
        useSoftwareDecoder,
        reconnectTick,
        streamGen,
        streamGate,
        captureFailed,
        initialRequestFinished,
    ) {
        if (!canView || !initialRequestFinished || captureFailed) return@LaunchedEffect
        val target = surface ?: return@LaunchedEffect
        val targetSurface = target.output.takeIf { it.isValid } ?: return@LaunchedEffect
        hasRenderedFrame = false
        val gen = streamGen
        // After a switch, only the new screen's packets, starting at a keyframe.
        val gate = streamGate.takeIf { it.gen == gen }
        val since = gate?.since ?: -1L
        val wantedDisplay = gate?.display
        val width = (activeConfig?.width ?: 1280).coerceAtLeast(PcDecoderFeed.MIN_SIDE)
        val height = (activeConfig?.height ?: 720).coerceAtLeast(PcDecoderFeed.MIN_SIDE)
        fun outgrown(): Boolean {
            val now = core.pcMirrorConfig.value?.takeIf { it.pcId == pcId } ?: return false
            return PcDecoderFeed.outgrew(width, height, now.width, now.height)
        }
        val mime = PcMirrorStreamParams.decoderMime(effectiveCodec)

        withContext(Dispatchers.Default) {
            decoderMutex.withLock {
                ensureActive()
                var session: DecoderSession? = null
                if (!target.begin()) return@withLock
                try {
                    val codec = DecoderSession.openCodec(
                        mime,
                        width,
                        height,
                        targetSurface,
                        preferSoftware = useSoftwareDecoder,
                    )
                    val opened = DecoderSession(
                        codec = codec,
                        pcId = pcId,
                        h264 = effectiveCodec == "h264",
                        since = since,
                        wantedDisplay = wantedDisplay,
                        surfaceValid = { targetSurface.isValid },
                        outgrown = { outgrown() },
                        requestKeyframe = { core.requestPcMirrorKeyframe(pcId) },
                        clock = { SystemClock.uptimeMillis() },
                    )
                    session = opened
                    opened.run(core.pcMirrorPackets, { core.latestPcMirrorKeyframe(pcId) }) {
                        withContext(Dispatchers.Main) {
                            hasRenderedFrame = true
                            renderedGen = gen
                        }
                    }
                } catch (e: Throwable) {
                    if (e is CancellationException) throw e
                    ensureActive()
                    if (!targetSurface.isValid || surface !== target) return@withLock
                    if (outgrown()) {
                        // A shared window grew (#968): set the decoder up again at the new size,
                        // rather than moving to the software decoder for good.
                        android.util.Log.i("PcMirrorView", "the PC's picture grew; restarting the decoder", e)
                        withContext(Dispatchers.Main) { if (surface === target) reconnectTick++ }
                        return@withLock
                    }
                    android.util.Log.w("PcMirrorView", "decoder failed (software=$useSoftwareDecoder); retrying", e)
                    if (!useSoftwareDecoder) {
                        withContext(Dispatchers.Main) {
                            if (surface === target && targetSurface.isValid) useSoftwareDecoder = true
                        }
                        core.requestPcMirrorKeyframe(pcId)
                    } else {
                        delay(800L)
                        withContext(Dispatchers.Main) { reconnectTick++ }
                    }
                } finally {
                    session?.close()
                    target.end()
                }
            }
        }
    }

    fun screenAspect(index: Int): Float? = displays.getOrNull(index)?.let {
        if (it.width > 0u && it.height > 0u) it.width.toFloat() / it.height.toFloat() else null
    }
    // The stream's shape; before its format comes, the screen's own.
    val streamAspect = activeConfig?.takeIf { it.width > 0 && it.height > 0 }
        ?.let { it.width.toFloat() / it.height.toFloat() }
        ?: screenAspect(screenIndex)
        ?: monitor?.let { it.width.toFloat() / it.height.toFloat() }
        ?: (16f / 9f)
    // A new screen's picture grows from its card's shape to its real one.
    val shownAspect = remember { Animatable(streamAspect) }
    LaunchedEffect(streamAspect, swipe.awaitingFrame, swipe.anchor) {
        if (swipe.awaitingFrame) {
            shownAspect.snapTo(screenAspect(swipe.anchor) ?: streamAspect)
        } else if (swipe.takeBoundsAnimation() && !reducedMotion && abs(shownAspect.value - streamAspect) > 0.001f) {
            shownAspect.animateTo(streamAspect, tween(ScreenSwipeMath.BOUNDS_MS, easing = FastOutSlowInEasing))
        } else {
            shownAspect.snapTo(streamAspect)
        }
    }
    // The picture's shape: the card's while a new screen is on its way.
    val aspect = if (swipe.awaitingFrame) screenAspect(swipe.anchor) ?: streamAspect else shownAspect.value
    val currentAspect by rememberUpdatedState(aspect)

    // Full viewer size (before IME padding) sets stable rail widths; viewportSize is the video box.
    var fullAreaSize by remember { mutableStateOf(IntSize.Zero) }
    var viewportSize by remember { mutableStateOf(IntSize.Zero) }
    // A drag doesn't survive turning the phone; a move jumps to its end.
    LaunchedEffect(viewportSize) { swipe.sizeChanged() }
    // In full screen a zoom may cover the black beside the picture (upright, that's most
    // of the screen); in the card it stays in the picture's own frame.
    val zoomSpills = isFullScreen
    val currentZoomSpills by rememberUpdatedState(zoomSpills)
    // Turning the phone or leaving full screen changes the view's shape: keep the zoom in it.
    LaunchedEffect(viewportSize, zoomSpills, aspect) {
        if (!zoom.zoomed || viewportSize.width <= 0 || viewportSize.height <= 0) return@LaunchedEffect
        val cw = viewportSize.width.toFloat()
        val ch = viewportSize.height.toFloat()
        val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect)
        zoom = PcMirrorMath.clampZoom(zoom, viewport, PcMirrorMath.zoomBounds(cw, ch, viewport, zoomSpills))
    }
    val localDensity = LocalDensity.current
    val textureRef = remember { TextureRef() }
    fun pageAspect(index: Int): Float {
        val snap = swipe.snapshot
        return when {
            snap != null && snap.index == index -> snap.aspect
            index == swipe.anchor -> aspect
            else -> screenAspect(index) ?: streamAspect
        }
    }
    fun pageWidth(index: Int): Float = PcMirrorMath.computeVideoViewport(
        viewportSize.width.toFloat(),
        viewportSize.height.toFloat(),
        pageAspect(index),
    ).width
    SideEffect {
        swipe.density = localDensity.density
        swipe.gapPx = with(localDensity) { ScreenSwipeMath.GAP_DP.dp.toPx() }
        swipe.widthPx = pageWidth(swipe.anchor).coerceAtLeast(viewportSize.width / 3f).coerceAtLeast(1f)
        swipe.pageWidth = ::pageWidth
        swipe.onCommit = {
            // A press held on the old screen lets go; the new screen opens whole and centred.
            pressRef.press?.cut()
            zoom = PcZoom()
            lastTouchPos = null
            pointerPos = PointerPos()
        }
        swipe.onCrossed = {
            view.performHapticFeedback(
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE
                } else {
                    HapticFeedbackConstants.CLOCK_TICK
                },
            )
        }
        swipe.snapshotLive = snapshot@{
            val texture = textureRef.view ?: return@snapshot null
            if (!hasRenderedFrame || !texture.isAvailable || texture.width < 2 || texture.height < 2) {
                return@snapshot null
            }
            val bitmap = runCatching { texture.getBitmap(texture.width / 2, texture.height / 2) }.getOrNull()
                ?: return@snapshot null
            PageSnapshot(swipe.anchor, bitmap.asImageBitmap(), aspect, zoom)
        }
    }
    // The first time a PC with several screens shows here, the pill says how to swipe.
    LaunchedEffect(showScreens, hasRenderedFrame) {
        if (showScreens && hasRenderedFrame && !swipe.busy &&
            ScreenSwipeTips.takeSwipeHint(context)
        ) {
            swipe.showHint()
        }
    }
    val railWidth = with(LocalDensity.current) {
        if (fullAreaSize.width <= 0 || fullAreaSize.height <= 0) {
            0.dp
        } else {
            PcMirrorMath.computeVideoViewport(
                fullAreaSize.width.toFloat(),
                fullAreaSize.height.toFloat(),
                aspect,
            ).left.toDp()
        }
    }
    val controlsLayout = if (isFullScreen && controlsEnabled && !captureFailed) {
        PcMirrorMath.fullScreenControlsLayout(railWidth.value)
    } else {
        FullScreenControlsLayout.Overlay
    }
    val useRails = isFullScreen && controlsEnabled && !captureFailed && !controlsHidden && !padShown && controlsLayout != FullScreenControlsLayout.Overlay
    val compactRail = controlsLayout == FullScreenControlsLayout.IconRails
    val viewportDescription = stringResource(
        if (mouseActive) R.string.pc_mirror_viewport_desc_mouse else R.string.pc_mirror_viewport_desc,
        pcName,
    )
    val appFullScreen = viewOnly != null && watch == null && isFullScreen
    val safeDrawing = WindowInsets.safeDrawing
    val layoutDirection = LocalLayoutDirection.current
    val rightInset = with(LocalDensity.current) { safeDrawing.getRight(this, layoutDirection).toDp() }
    val appRailWidth = PcMirrorMath.appRailWidth(railWidth, rightInset)
    val appHasSideControls = appFullScreen && appRailWidth > 0.dp
    val appVideoPadding = appRailWidth + rightInset
    fun toggleAppZoom() {
        appZoomEnabled = !appZoomEnabled
        if (!appZoomEnabled) zoom = PcZoom()
        bumpOverlay()
    }
    val fullScreenLabel = stringResource(R.string.pc_mirror_fullscreen)
    val exitFullScreenLabel = stringResource(R.string.pc_mirror_exit_fullscreen)
    val hideControlsLabel = stringResource(R.string.pc_mirror_hide_controls)
    val modeLabel = stringResource(
        if (mouseActive) R.string.pc_mirror_mode_mouse else R.string.pc_mirror_mode_touch,
    )
    val modeDescription = stringResource(
        if (mouseActive) R.string.pc_mirror_mode_mouse_desc else R.string.pc_mirror_mode_touch_desc,
    )
    val leftClickLabel = stringResource(R.string.pc_mirror_left_click)
    val rightClickLabel = stringResource(R.string.pc_mirror_right_click)
    val taskViewLabel = stringResource(R.string.pc_mirror_task_view)
    val keyboardLabel = stringResource(
        if (showKeyboardBar) R.string.pc_mirror_hide_keyboard else R.string.pc_mirror_keyboard,
    )
    val qualityShortLabel = pcMirrorResolutionLabel(resolution)
    val qualityLabel = pcMirrorQualityLabel(resolution, frameRate)
    val qualityA11yLabel = stringResource(R.string.pc_mirror_quality_desc, qualityLabel)
    // The screen on show, or on its way after a swipe.
    val shownScreen = if (showScreens) swipe.anchor.coerceIn(0, displays.size - 1) else screenIndex
    val screenLabel = stringResource(R.string.pc_mirror_screen, displays.shownNumber(shownScreen))
    val switchMonitorLabel = stringResource(R.string.screen_controls_monitor)
    val sendClipboardLabel = stringResource(R.string.action_send_clipboard)
    val canUseVideo = canView && hasRenderedFrame && !captureFailed
    val currentCanZoom by rememberUpdatedState(canUseVideo)
    // A touch on the picture while the buttons are edited isn't meant for the PC.
    val canSendInput = controlsEnabled && canUseVideo && !swipe.awaitingFrame && secureScreen == null && editing == null
    val currentCanSendInput by rememberUpdatedState(canSendInput)
    // Why a touch on the picture goes nowhere, for the activity log (#1631).
    val blockedReason = InputDrops.screenBlockedReason(
        controlsEnabled = controlsEnabled,
        viewing = session != null,
        pcOnline = watch != null || pcInfo.online,
        captureFailed = captureFailed,
        hasRenderedFrame = hasRenderedFrame,
        awaitingFrame = swipe.awaitingFrame,
        secureScreen = secureScreen != null,
    )
    val currentBlockedReason by rememberUpdatedState(blockedReason)
    val canSendInputNow = {
        currentCanSendInput.also { can ->
            if (!can) InputDrops.note(pcId, InputDrops.SCREEN, currentBlockedReason ?: "blocked")
        }
    }
    // Input stopped (a secure screen on the PC, the picture lost, the app in
    // the background): a pen near goes away now, not at its next event,
    // which may never come, so fingers work again and the repeats stop.
    LaunchedEffect(canSendInput) {
        if (!canSendInput) {
            pen.away(SystemClock.uptimeMillis())?.let { core.sendPcMirrorPen(pcId, listOf(it)) }
            penNear = false
            penHovering = false
        }
    }
    // A phone with a stylus says so once the PC shows its screen, so the PC
    // readies its pen tablet before the first stroke.
    LaunchedEffect(attempt, penTaken, canSendInput) {
        if (penTaken && canSendInput && !pen.near && hasStylus()) {
            PcPenPrefs.markStylusSeen(context)
            core.sendPcMirrorPen(pcId, listOf(PenMath.hello(SystemClock.uptimeMillis())))
        }
    }

    val qualityButton = ViewerButton(qualityShortLabel, qualityA11yLabel, onClick = onStreamQuality)
    // What some actions are here: the picture has a pointer, a keyboard and screens of its own.
    val here = buildMap {
        put(
            "touch_or_mouse",
            ViewerButton(
                modeLabel, modeDescription, NectarIcons.forMirrorMode(mouseActive), selected = mouseActive,
                onClick = ::toggleControlMode,
            ),
        )
        // Only with a pointer: a touch clicks where it lands.
        if (mouseActive) put("left_click", ViewerButton(leftClickLabel, icon = NectarIcons.LeftClick, onClick = ::leftClick))
        put("right_click", ViewerButton(rightClickLabel, icon = NectarIcons.RightClick) { rightClick(if (isFullScreen) onStatus else null) })
        put(
            "task_view",
            ViewerButton(taskViewLabel, icon = NectarIcons.TaskView) { core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("recents")) },
        )
        put(
            "keyboard",
            ViewerButton(keyboardLabel, icon = NectarIcons.forKeyboard(showKeyboardBar), selected = showKeyboardBar) {
                showKeyboardBar = !showKeyboardBar
            },
        )
        put("quality", qualityButton)
        if (showScreens) {
            put(
                "monitor",
                ViewerButton(screenLabel, "$screenLabel. $switchMonitorLabel", NectarIcons.Desktop) { showScreenPicker = true },
            )
        }
        put("send_clipboard", ViewerButton(sendClipboardLabel, icon = NectarIcons.Send) { SendActivity.sendClipboardNow(context, pcId) })
    }
    val buttons = rememberScreenButtons(
        page = page?.takeIf { controlsEnabled },
        stage = stage,
        here = here,
        deckState = pcInfo.deckState,
        canPress = { currentCanSendInput && session != null && viewingSession === session },
        session = attempt,
    )
    // The bar and the sides have buttons of their own: what's down on the ones that went is let go.
    val showing = if (padShown) emptySet<String>() else activeButtons.mapTo(HashSet()) { it.id }
    LaunchedEffect(buttons.presses, showing) { buttons.presses?.keepOnly(showing) }

    val standardScreen = PageKinds.screen()
    val customFullscreen = screen.left != standardScreen.left || screen.right != standardScreen.right
    // The way to the Gamepad: under Keyboard on the left side as it comes. Where somebody changed the
    // sides it waits in the ⋮, so their layout doesn't move.
    val padButton = if (isFullScreen && controlsEnabled && pcInfo.takesGamepad) {
        ViewerButton(stringResource(R.string.gamepad_open), icon = NectarIcons.Gamepad, id = "gamepad", onClick = ::openPad)
    } else {
        null
    }
    val leftButtons = screen.left.buttons.flatMap { button ->
        listOfNotNull(buttons.of(button), padButton?.takeIf { !customFullscreen && button.act == Act.Named("keyboard") })
    }
    val rightButtons = screen.right.buttons.mapNotNull(buttons::of)
    // Once they're changed the left side is on the left in every language.
    val mirroredSides = customFullscreen && layoutDirection == LayoutDirection.Rtl
    val (startButtons, endButtons) = if (mirroredSides) {
        rightButtons to leftButtons
    } else {
        leftButtons to rightButtons
    }
    // Upright (the card, or full screen without room for side rails) the full-screen rails'
    // buttons sit in a bar of icons under the picture, with the screen switch, the phone's
    // clipboard, rotate (in full screen) and full screen: nothing sits over the picture's top
    // edge, where a camera cutout may be. Sideways with room for them, the rails stay.
    val editLabel = stringResource(R.string.pages_edit)
    val useIconBar = controlsEnabled && !captureFailed && !padShown && (!isFullScreen || (!useRails && !controlsHidden))
    // What has no button of its own goes in the ⋮ menu: the standard buttons that were taken
    // out and, from the card, playing the PC's sound here.
    val menuActions = if (controlsEnabled && !captureFailed) {
        val waiting = if (isFullScreen) PageKinds.STANDARD_SIDES.filter { name -> activeButtons.none { it.act == Act.Named(name) } } else screen.inMenu
        val hidden = waiting.mapNotNull(buttons::named)
        if (!isFullScreen && soundOffered) {
            hidden + ViewerButton(stringResource(R.string.pc_mirror_sound_on_phone), selected = soundOn) { setSoundOn(!soundOn) }
        } else {
            hidden + listOfNotNull(padButton?.takeIf { customFullscreen })
        }
    } else {
        emptyList()
    }
    val rotateLabel = stringResource(R.string.pc_mirror_rotate)
    val iconBarButtons = if (useIconBar) {
        // In the card the bar's own; in full screen what the sides have, with the screen switch.
        val own = if (isFullScreen) {
            val missing = listOf("monitor", "send_clipboard").filter { name -> activeButtons.none { it.act == Act.Named(name) } }
            startButtons + endButtons + missing.mapNotNull(buttons::named)
        } else {
            screen.bar.buttons.mapNotNull(buttons::of)
        }
        own + listOfNotNull(
            // Rotate only in full screen; the card turns to full screen by turning the phone.
            if (isFullScreen) ViewerButton(rotateLabel, icon = NectarIcons.ScreenRotation, onClick = ::rotate) else null,
            // Full screen hides its controls from here too, as from the rails (#1308).
            if (isFullScreen) {
                ViewerButton(hideControlsLabel, icon = NectarIcons.VisibilityOff) {
                    controlsHidden = true
                    autoHiddenControls = false
                }
            } else {
                null
            },
            ViewerButton(
                if (isFullScreen) exitFullScreenLabel else fullScreenLabel,
                icon = NectarIcons.forFullScreen(isFullScreen),
            ) {
                if (isFullScreen) exitFullScreen(fromManualCollapse = true) else enterFullScreen(fromButton = true)
            },
        )
    } else {
        emptyList()
    }

    if (showScreenPicker && showScreens) {
        AlertDialog(
            onDismissRequest = { showScreenPicker = false },
            title = { Text(switchMonitorLabel) },
            text = {
                // Scrolls when there are more screens than fit, as in landscape or with large text.
                Column(Modifier.selectableGroup().verticalScroll(rememberScrollState())) {
                    displays.forEachIndexed { index, screen ->
                        val current = index == shownScreen
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .selectable(selected = current, role = Role.RadioButton) {
                                    showScreenPicker = false
                                    pickScreen(index)
                                }
                                .padding(horizontal = 8.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(selected = current, onClick = null)
                            Spacer(Modifier.width(12.dp))
                            Column {
                                Text(stringResource(R.string.pc_mirror_screen, displays.shownNumber(index)), style = MaterialTheme.typography.bodyLarge)
                                Text(
                                    screen.detail(),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showScreenPicker = false }) { Text(stringResource(android.R.string.cancel)) }
            },
        )
    }

    // What the gestures and the overlay share with the view: a new holder with any new state.
    val viewState: PcMirrorViewState = remember(
        swipe,
        pressRef,
        pen,
        zoomState,
        pointerPosState,
        lastTouchPosState,
        mouseHoldingState,
        showMouseHintState,
        penNearState,
        penMarkState,
        penHoveringState,
        penInUseState,
    ) {
        PcMirrorViewState(
            swipe = swipe,
            pressRef = pressRef,
            pen = pen,
            zoomState = zoomState,
            pointerPosState = pointerPosState,
            lastTouchPosState = lastTouchPosState,
            mouseHoldingState = mouseHoldingState,
            showMouseHintState = showMouseHintState,
            penNearState = penNearState,
            penMarkState = penMarkState,
            penHoveringState = penHoveringState,
            penInUseState = penInUseState,
        )
    }

    // The last picture stays under the pad, dimmed, while the PC is away.
    var everRendered by remember(pcId) { mutableStateOf(false) }
    LaunchedEffect(hasRenderedFrame) { if (hasRenderedFrame) everRendered = true }
    val padKeepsPicture = padUp && everRendered && !hasRenderedFrame && !swipe.awaitingFrame
    var padPointing by remember { mutableStateOf(false) }

    // Unified Box -> Row -> Column so AndroidView(TextureView) stays in the exact same
    // composition slot across portrait, overlay full-screen, and rail full-screen transitions,
    // while keeping full-screen side rails at full height beside the video and keys row.
    val pencilShares = railWidth >= RAIL_PAIR_WIDTH
    val railTiles = maxOf(startButtons.size, endButtons.size + if (customFullscreen) 0 else if (pencilShares) 3 else 4)
    // Outside full screen the card takes the picture's own shape, so no black bars show
    // above and below it, and the viewer is only as tall as its content: what's left over
    // goes to whatever sits under it (the touchpad). A failed capture keeps the room its
    // message and buttons need.
    val hugPicture = !isFullScreen && !captureFailed
    Box(
        modifier = modifier
            .then(if (inlineWindow || hugPicture) Modifier.fillMaxWidth() else Modifier.fillMaxSize())
            .then(if (isFullScreen) Modifier.background(Color.Black) else Modifier)
            .onSizeChanged { fullAreaSize = it }
            .then(if (isFullScreen) Modifier.imePadding() else Modifier),
    ) {
        Row(modifier = if (inlineWindow || hugPicture) Modifier.fillMaxWidth() else Modifier.fillMaxSize()) {
            if (useRails && (startButtons.isNotEmpty() || editing != null)) {
                FullScreenRail(width = railWidth, tiles = railTiles, modifier = Modifier.palmGuard(pen) { currentPenTaken }) { h ->
                    if (editing != null) {
                        EditedSide(editing, if (mirroredSides) screen.right else screen.left, h, iconOnly = compactRail)
                        return@FullScreenRail
                    }
                    for (button in startButtons) key(button.id) {
                        RailButton(button, h, iconOnly = compactRail)
                    }
                }
            }

            Column(
                modifier = Modifier
                    .weight(1f)
                    .then(if (inlineWindow || hugPicture) Modifier else Modifier.fillMaxHeight())
                    .then(if (appHasSideControls) Modifier.padding(horizontal = appVideoPadding) else Modifier),
                verticalArrangement = Arrangement.spacedBy(if (isFullScreen) 0.dp else 10.dp),
            ) {
                // Video viewport container: rounded card in portrait, edge-to-edge black canvas in full screen.
                val outerShape = if (isFullScreen) RoundedCornerShape(0.dp) else RoundedCornerShape(18.dp)

                Box(
                    modifier = Modifier
                        .then(
                            if (hugPicture) {
                                // As wide as the column when the picture's height fits, else as
                                // tall as the room and narrower (a portrait monitor), centred.
                                Modifier
                                    .weight(1f, fill = false)
                                    .fitPicture(aspect)
                                    .align(Alignment.CenterHorizontally)
                            } else {
                                Modifier.fillMaxWidth().weight(1f)
                            },
                        )
                        .clip(outerShape)
                        .background(Color.Black)
                        .onSizeChanged { viewportSize = it },
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .semantics { contentDescription = viewportDescription }
                            .then(if (padShown && padMouse) Modifier.watchFinger { padPointing = it } else Modifier)
                            .pcMirrorPointerGestures(
                                state = viewState,
                                pcId = pcId,
                                core = core,
                                attempt = attempt,
                                viewOnly = viewOnly,
                                watch = watch,
                                mouseActive = mouseActive,
                                mouseSensitivity = mouseSensitivity,
                                appZoomEnabled = appZoomEnabled,
                                appFullScreen = appFullScreen,
                                appHasSideControls = appHasSideControls,
                                penTaken = penTaken,
                                aspect = { currentAspect },
                                zoomSpills = { currentZoomSpills },
                                canZoom = { currentCanZoom },
                                canSendInput = canSendInputNow,
                                penTakenNow = { currentPenTaken },
                                adjustPen = { PenMath.withPrefs(it, currentStylusPrefs) },
                                onBumpOverlay = { bumpOverlay() },
                                onTap = onTap,
                                onStatus = onStatus,
                                onHoldHaptic = {
                                    view.performHapticFeedback(
                                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                                            HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE
                                        } else {
                                            HapticFeedbackConstants.CLOCK_TICK
                                        },
                                    )
                                },
                            ),
                    ) {
                val pageCorner = if (isFullScreen) 0.dp else 12.dp
                val snap = swipe.snapshot
                val anchorScreen = displays.getOrNull(swipe.anchor)
                // A screen on its way shows its card, which stays under its picture as it fades in.
                if (anchorScreen != null && (swipe.awaitingFrame || swipe.fade.value < 1f)) {
                    ScreenCard(
                        number = displays.shownNumber(swipe.anchor),
                        width = anchorScreen.width.toInt(),
                        height = anchorScreen.height.toInt(),
                        ring = swipe.ring,
                        modifier = Modifier.swipePage(swipe, neighbourPage = false, aspect = { aspect }, baseCorner = pageCorner),
                    )
                }
                VideoSurface(
                    surface = surfaceState,
                    textureRef = textureRef,
                    swipe = swipe,
                    aspect = { aspect },
                    baseCorner = pageCorner,
                    shown = { (hasRenderedFrame || padKeepsPicture) && !captureFailed },
                    zoom = { zoom },
                    zoomSpills = { currentZoomSpills },
                )
                if (padKeepsPicture) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f)))
                if (snap != null && snap.index == swipe.anchor) {
                    SnapshotPage(
                        snap,
                        Modifier.swipePage(
                            swipe,
                            neighbourPage = false,
                            aspect = { snap.aspect },
                            baseCorner = pageCorner,
                            clip = { !(zoomSpills && snap.zoom.zoomed) },
                        ),
                    )
                }
                // The screen beside it. With animations off, nothing slides in.
                val neighbour = swipe.neighbour
                if (neighbour != null && !reducedMotion) {
                    val neighbourModifier = Modifier.swipePage(
                        swipe,
                        neighbourPage = true,
                        aspect = { pageAspect(neighbour) },
                        baseCorner = pageCorner,
                    )
                    val neighbourScreen = displays.getOrNull(neighbour)
                    if (snap != null && snap.index == neighbour) {
                        SnapshotPage(snap, neighbourModifier)
                    } else if (neighbourScreen != null) {
                        ScreenCard(
                            number = displays.shownNumber(neighbour),
                            width = neighbourScreen.width.toInt(),
                            height = neighbourScreen.height.toInt(),
                            ring = false,
                            modifier = neighbourModifier,
                        )
                    }
                }

                // A switch keeps its own card up instead, and a pad says itself that the PC is away.
                if (((!hasRenderedFrame && !swipe.awaitingFrame) || captureFailed || secureScreen != null) && !(padUp && !pcInfo.online)) {
                    PcMirrorStatusCard(
                        pcName = pcName,
                        captureFailed = captureFailed,
                        held = heldFor,
                        pcOnline = watch != null || pcInfo.online,
                        onWake = if (pcInfo.canWake) ({ core.wake(pcId) }) else null,
                        secureScreen = secureScreen,
                        mayAnswerPrompts = remember(pcId, secureScreen != null) {
                            secureScreen != null && FingerCheck.supported(context) && !core.promptKeys.has(pcId)
                        },
                        chooseAfterFailure = chooseAfterFailure,
                        isFullScreen = isFullScreen,
                        onExitFullScreen = { exitFullScreen(fromManualCollapse = true) },
                        onTryAgain = { requestTick++ },
                        whileConnecting = if (monitor != null && pcInfo.os == "linux") stringResource(R.string.pc_monitor_wait, pcName) else null,
                        noMonitor = if (heldFor == CoreMirror.Why.NO_MONITOR) {
                            NoMonitor(
                                onOpenDriver = if (pcInfo.os == "windows") ({
                                    swipeScope.launch { Toast.makeText(context, core.openLinkOnPc(pcId, PcMonitor.DRIVER_PAGE), Toast.LENGTH_SHORT).show() }
                                }) else null,
                                onChoose = onChooseSource,
                            )
                        } else {
                            null
                        },
                    )
                }

                        // Mouse mode pointer ring: marks where the next click lands, independent of stream lag.
                        if (pointerShown && hasRenderedFrame && !swipe.awaitingFrame && !swipe.dragging) {
                            MouseRing(viewState, aspect)
                        }

                        // The pen's hover ring: where the tip lands, before the PC's
                        // cursor comes back in the video. Gone while it touches.
                        if (penTaken) {
                            PenRing(
                                state = viewState,
                                shown = penHovering && hasRenderedFrame && !swipe.awaitingFrame && !swipe.dragging,
                                reducedMotion = reducedMotion,
                                aspect = aspect,
                            )
                        }

                        // Which screen shows, at the top of the picture.
                        ScreenPill(
                            visible = swipe.pill && showScreens,
                            screens = displays.mapIndexed { i, screen ->
                                PillScreen(
                                    widthDp = ScreenSwipeMath.shapeWidthDp(screen.width.toInt(), screen.height.toInt()),
                                    current = i == swipe.anchor,
                                    target = swipe.crossed && i == swipe.neighbour,
                                )
                            },
                            current = shownScreen,
                            hint = swipe.hint,
                            crossings = swipe.crossings,
                            reduced = reducedMotion,
                            modifier = Modifier.layout { measurable, constraints ->
                                val placeable = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
                                val vp = PcMirrorMath.computeVideoViewport(
                                    constraints.maxWidth.toFloat(),
                                    constraints.maxHeight.toFloat(),
                                    aspect,
                                )
                                layout(constraints.maxWidth, constraints.maxHeight) {
                                    placeable.place(
                                        (constraints.maxWidth - placeable.width) / 2,
                                        (vp.top + 10.dp.toPx()).roundToInt(),
                                    )
                                }
                            },
                        )
                    }

                    PcMirrorControlsOverlay(
                        state = viewState,
                        mouseActive = pointerShown,
                        reducedMotion = reducedMotion,
                        isFullScreen = isFullScreen,
                        controlsEnabled = controlsEnabled,
                        captureFailed = captureFailed,
                        customFullscreen = customFullscreen && !padShown,
                        controlsHidden = controlsHidden,
                        iconBar = useIconBar,
                        hiddenActions = menuActions,
                        safeDrawing = safeDrawing,
                        fullScreenLabel = fullScreenLabel,
                        exitFullScreenLabel = exitFullScreenLabel,
                        hideControlsLabel = hideControlsLabel,
                        penTaken = { currentPenTaken },
                        onHideControls = {
                            controlsHidden = true
                            autoHiddenControls = false
                        },
                        onRevealControls = {
                            controlsHidden = false
                            autoHiddenControls = false
                            revealedControlsAtMs = SystemClock.uptimeMillis()
                            bumpOverlay()
                        },
                        onEnterFullScreen = { enterFullScreen(fromButton = true) },
                        onExitFullScreen = { exitFullScreen(fromManualCollapse = true) },
                        onEdit = onEdit.takeIf { editing == null },
                    )
                    if (editing != null && isFullScreen) {
                        FullScreenEditCard(
                            editing,
                            runs = if (useRails) Runs.DOWN else Runs.RIGHT,
                            modifier = Modifier.align(Alignment.BottomCenter).padding(12.dp),
                        )
                    }
                    if (watch != null || withSound) {
                        PcSoundMutedChip(Modifier.align(Alignment.BottomCenter).padding(bottom = 12.dp))
                    }
                }

                // Keyboard input bar: sits below the weight(1f) video container inside the center
                // column so side rails stay full height and opening the IME never covers the picture.
                if (controlsEnabled && !captureFailed && showKeyboardBar && editing == null) {
                    PcMirrorKeysRow(
                        typedState = typedState,
                        pcId = pcId,
                        pcName = pcName,
                        core = core,
                        canSendInput = canSendInput,
                        isFullScreen = isFullScreen,
                        keyboardFocusRequester = keyboardFocusRequester,
                        presses = buttons.presses,
                        onStatus = onStatus,
                    )
                }

                // The webcam's own screen has its Full screen button, and its stream no quality choice.
                if (inlineWindow && watch == null && !camera) {
                    Row(
                        modifier = Modifier.align(Alignment.CenterHorizontally),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        OutlinedButton(
                            onClick = onStreamQuality,
                            modifier = Modifier.semantics { contentDescription = qualityA11yLabel },
                        ) { FitLabel(qualityLabel) }
                        if (!captureFailed) {
                            IconButton(
                                onClick = { enterFullScreen(fromButton = true) },
                                modifier = Modifier.semantics { contentDescription = fullScreenLabel },
                            ) { ExpandCollapseIcon(isFullScreen = false) }
                        }
                    }
                }

                // The bar of icons under the picture (see useIconBar).
                if (editing != null && useIconBar) {
                    if (isFullScreen) {
                        EditedSides(editing, Modifier.windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal)).padding(8.dp))
                    } else {
                        // Full screen is where the sides are edited.
                        EditedBar(editing, screen.bar, dark = false) { IconBarButton(iconBarButtons.last(), dark = false) }
                    }
                } else if (useIconBar) {
                    IconBar(
                        buttons = iconBarButtons,
                        menu = menuActions,
                        dark = isFullScreen,
                        modifier = Modifier
                            .fillMaxWidth()
                            .then(
                                if (isFullScreen) {
                                    Modifier
                                        .windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                                        .padding(8.dp)
                                } else {
                                    Modifier
                                },
                            )
                            .palmGuard(pen) { currentPenTaken },
                    )
                }
            }

            if (useRails && (endButtons.isNotEmpty() || !customFullscreen || editing != null)) {
                FullScreenRail(width = railWidth, tiles = railTiles, modifier = Modifier.palmGuard(pen) { currentPenTaken }) { h ->
                    if (editing != null) {
                        EditedSide(editing, if (mirroredSides) screen.left else screen.right, h, iconOnly = compactRail)
                        return@FullScreenRail
                    }
                    for (button in endButtons) key(button.id) {
                        RailButton(button, h, iconOnly = compactRail)
                    }
                    if (!customFullscreen) {
                        RailTile(
                            height = h,
                            selected = false,
                            description = rotateLabel,
                            onClick = ::rotate,
                        ) {
                            Icon(
                                painter = painterResource(NectarIcons.ScreenRotation),
                                contentDescription = null,
                                tint = Color.White,
                                modifier = Modifier.size(NectarIconSize.Md),
                            )
                        }
                        RailTile(
                            height = h,
                            selected = false,
                            description = hideControlsLabel,
                            onClick = {
                                controlsHidden = true
                                autoHiddenControls = false
                            },
                        ) {
                            Icon(
                                painter = painterResource(NectarIcons.VisibilityOff),
                                contentDescription = null,
                                tint = Color.White,
                                modifier = Modifier.size(NectarIconSize.Md),
                            )
                        }
                        val pencil: @Composable (Modifier) -> Unit = { size ->
                            if (onEdit != null) {
                                RailTile(height = h, selected = false, description = editLabel, onClick = onEdit, modifier = size) {
                                    Icon(painterResource(NectarIcons.Edit), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                                }
                            }
                        }
                        // The pencil shares the last place where both are wide enough to hit, so the others keep theirs.
                        if (!pencilShares) pencil(Modifier)
                        Row(Modifier.widthIn(max = RAIL_TILE_MAX_WIDTH), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            if (pencilShares) pencil(Modifier.weight(1f))
                            RailTile(
                                height = h,
                                selected = false,
                                description = exitFullScreenLabel,
                                onClick = { exitFullScreen(fromManualCollapse = true) },
                                modifier = Modifier.weight(1f),
                            ) {
                                ExpandCollapseIcon(isFullScreen = true)
                            }
                        }
                    }
                }
            }
        }

        if (appFullScreen) {
            AppFullScreenControls(
                appHasSideControls = appHasSideControls,
                overlayVisible = overlayVisible,
                captureFailed = captureFailed,
                camera = camera,
                reducedMotion = reducedMotion,
                appRailWidth = appRailWidth,
                appZoomEnabled = appZoomEnabled,
                qualityButton = qualityButton,
                exitFullScreenLabel = exitFullScreenLabel,
                safeDrawing = safeDrawing,
                pen = pen,
                penTaken = { currentPenTaken },
                onToggleAppZoom = { toggleAppZoom() },
                onBumpOverlay = { bumpOverlay() },
                onStreamQuality = onStreamQuality,
                onExitFullScreen = { exitFullScreen(fromManualCollapse = true) },
            )
        }

        if (padShown) {
            PcPadOverlay(
                pcName = pcName,
                shows = padShows,
                access = padSays,
                held = secureScreen != null,
                controllerName = if (physicalGamepad.hasController) physicalGamepad.primaryName.orEmpty() else null,
                choosing = padChoosing,
                onChoosing = { padChoosing = it },
                pad = { padDrawn },
                onTouch = ::onPadTouch,
                onPad = { padMouse = false },
                onMouse = { padMouse = true },
                onKeyboard = { showKeyboardBar = true },
                onRightClick = { rightClick(onStatus) },
                onEscape = { if (canSendInput) core.remoteKey(pcId, "escape", onStatus = onStatus) },
                pointing = padPointing,
                options = padOptions,
                onOptions = { GamepadPrefs.setOptions(context, it) },
                autoHide = autoHideGamepad,
                onAutoHide = { GamepadPrefs.setAutoHideControls(context, it) },
                onHideControls = {
                    controlsHidden = true
                    autoHiddenControls = false
                },
                onRetry = {
                    padAccess = null
                    padAttempt++
                },
                onOpenDownload = {
                    swipeScope.launch { Toast.makeText(context, core.openLinkOnPc(pcId, DRIVER_DOWNLOAD), Toast.LENGTH_SHORT).show() }
                },
                onLeave = ::leavePad,
                rumbling = padRumbling,
                draft = padDraft?.let(PadArrangement::read),
                onDraft = { padDraft = it?.write() },
            )
        }

        // At the bottom of the screen like a snackbar, never over the small picture.
        if (penTaken) {
            val hintLines = remember(pcInfo.os) { PenMath.hintLines(pcInfo.os, hasAirCommand(context)) }
            PenHint(
                visible = showPenHint,
                lines = hintLines,
                reducedMotion = reducedMotion,
                onDismiss = { showPenHint = false },
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                    .padding(horizontal = 16.dp, vertical = 14.dp),
            )
        }
    }
}
