// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Activity
import android.content.res.Configuration
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.Box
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
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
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
import app.nectarlink.android.ui.deck.accessAfter
import app.nectarlink.android.ui.deck.isBlocked
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.ToolTitle
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.remote.pages.Board
import app.nectarlink.android.ui.remote.pages.BoardEdits
import app.nectarlink.android.ui.remote.pages.ControlPage
import app.nectarlink.android.ui.remote.pages.ControlPages
import app.nectarlink.android.ui.remote.pages.EditBar
import app.nectarlink.android.ui.remote.pages.EditHeader
import app.nectarlink.android.ui.remote.pages.EditNoticeBar
import app.nectarlink.android.ui.remote.pages.EditPad
import app.nectarlink.android.ui.remote.pages.EditSheets
import app.nectarlink.android.ui.remote.pages.PadOnly
import app.nectarlink.android.ui.remote.pages.PageButton
import app.nectarlink.android.ui.remote.pages.PageEditView
import app.nectarlink.android.ui.remote.pages.PageKind
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PageStage
import app.nectarlink.android.ui.remote.pages.PageView
import app.nectarlink.android.ui.remote.pages.PagesState
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.ui.remote.pages.Runs
import app.nectarlink.android.ui.remote.pages.Surface
import app.nectarlink.android.ui.remote.pages.TurnOnQuestion
import app.nectarlink.android.ui.remote.pages.VolumeButtons
import app.nectarlink.android.ui.remote.pages.rememberActNames
import app.nectarlink.android.ui.remote.pages.rememberScreenEditing
import app.nectarlink.android.ui.theme.CoversBackdrop
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.delay

enum class RemoteMode { Touchpad, AirMouse, Presentation, Screen }

/** The page a mode asked for from elsewhere opens; null for whichever Control PC opens with. */
private fun pageFor(mode: RemoteMode): PageKind? = when (mode) {
    RemoteMode.Touchpad -> null
    RemoteMode.AirMouse -> PageKind.AIR_MOUSE
    RemoteMode.Presentation -> PageKind.SLIDES
    RemoteMode.Screen -> PageKind.SCREEN
}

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
    /** What the volume buttons do while the page that shows takes them, or null. */
    onVolumeButtons: (VolumeButtons?) -> Unit = {},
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

    var screenFullScreen by rememberSaveable { mutableStateOf(false) }
    // Another phone or tablet (#651) has the touchpad and keyboard only, as they came.
    val state = remember(context, device.id, device.isAndroid) {
        if (device.isAndroid) null
        else PagesState(PagesStore(context), device.id, core.state.value.devices.filter { !it.isAndroid }.map { it.id }.toSet())
    }
    val pages = state?.pages ?: TOUCHPAD_ONLY
    var pageId by rememberSaveable(device.id, initialMode) {
        val opens = state?.opening(pageFor(initialMode)) ?: pages.pages.first().id
        // In the Desk clock the PC's screen opens over it, never by itself.
        val here = opens.takeIf { onOpenScreenOverlay == null || pages.page(it)?.surface != Surface.SCREEN }
        mutableStateOf(here ?: (pages.shown.firstOrNull { it.surface != Surface.SCREEN } ?: pages.pages.first()).id)
    }
    val page = pages.page(pageId) ?: pages.shown.first()
    val onScreenPage = page.surface == Surface.SCREEN
    val screenPage = (pages.shown + pages.pages).firstOrNull { it.surface == Surface.SCREEN }
    // Picked from the header, until the Screen page has opened it.
    var padWanted by remember(device.id) { mutableStateOf(false) }
    val editing = state?.editing == true
    fun goTo(id: String) {
        // As they are by now: it may be a page that was just added.
        val next = (state?.pages ?: TOUCHPAD_ONLY).page(id) ?: return
        if (next.surface == Surface.SCREEN && onOpenScreenOverlay != null) {
            onOpenScreenOverlay()
        } else {
            pageId = next.id
            state?.selected = null
        }
    }
    LaunchedEffect(page.id, editing) { if (!editing) state?.showed(page.id) }
    // A page that's hidden goes once it isn't edited any more. A button can still open it.
    var wasEditing by remember { mutableStateOf(false) }
    LaunchedEffect(editing) {
        if (wasEditing && !editing && page.hidden) pageId = pages.shown.first().id
        wasEditing = editing
    }
    // A button from a settings file that waits for a yes.
    var turningOn by remember(device.id) { mutableStateOf<PageButton?>(null) }
    BackHandler(enabled = editing && !screenFullScreen) { state?.back() }
    var sharedDisplay by rememberSaveable(device.id) { mutableStateOf<Int?>(null) }
    var sharedWindowId by rememberSaveable(device.id) { mutableStateOf<String?>(null) }
    var sharedWindowTitle by rememberSaveable(device.id) { mutableStateOf("") }
    var showWindowPicker by rememberSaveable(device.id) { mutableStateOf(false) }
    var sourceSelectionTick by rememberSaveable(device.id) { mutableIntStateOf(0) }
    // This device is a new monitor of the PC, rather than showing one it has (#1908).
    var sharedAsMonitor by rememberSaveable(device.id) { mutableStateOf(false) }
    val canBeMonitor = !device.isAndroid && device.has(PcMonitor.CAPABILITY)
    val canShareWindows = device.has("mirror.windows")
    // Only a PC that can list its screens or windows gets the picker: elsewhere it would offer a
    // single "Entire screen" card, and picking it restarts the share for nothing.
    val canChooseSource = !device.isAndroid && (device.has("mirror.displays") || canShareWindows || canBeMonitor)
    var showStreamQuality by rememberSaveable(device.id) { mutableStateOf(false) }
    var streamResolution by rememberSaveable(device.id, defaultResolution) { mutableIntStateOf(defaultResolution) }
    var requestedFrameRate by rememberSaveable(device.id, defaultFrameRate) { mutableIntStateOf(defaultFrameRate) }
    val streamFrameRate = rememberScreenFrameRates().effective(requestedFrameRate)
    var access by remember(device.id) { mutableStateOf(Core.RemoteAccess.Allowed) }
    // In landscape the touchpad takes the screen, with its buttons under it.
    var touchpadOnlyChosen by rememberSaveable { mutableStateOf(true) }
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val touchpadOnly = landscape && touchpadOnlyChosen && page.kind == PageKind.TOUCHPAD && !editing &&
        device.online && access == Core.RemoteAccess.Allowed
    val isFullScreen = (onScreenPage && screenFullScreen) || touchpadOnly
    CoversBackdrop(onScreenPage && screenFullScreen)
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
    val dialogBusy = showWindowPicker || showStreamQuality || editing || gamepadOpen
    val remoteBusy = modeBusy || dialogBusy
    val remoteSwipeLock = modeSwipeLock || touchpadOnly || screenFullScreen || dialogBusy
    LaunchedEffect(remoteBusy) { onBusyChange(remoteBusy) }
    LaunchedEffect(remoteSwipeLock) { onSwipeLockChange(remoteSwipeLock) }
    LaunchedEffect(page.id) {
        modeBusy = false
        modeSwipeLock = false
    }
    val utteranceJoiner = remember(device.id) { UtteranceJoiner() }

    LaunchedEffect(page.id) {
        if (!onScreenPage && screenFullScreen) {
            screenFullScreen = false
        }
    }

    // Check access on entry and poll while denied (only while visible) so the
    // prompt banner clears as soon as the user clicks Allow on the PC.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    // Again once a press is refused, also as something the PC doesn't take: with control turned
    // off for its last device a PC stops offering it, and the check says that it's only off.
    LaunchedEffect(device.id, device.online, lifecycle, isBlocked(access)) {
        if (!device.online) {
            access = Core.RemoteAccess.Offline
            return@LaunchedEffect
        }
        // Back in the app, the PC's answer counts whatever the last press got.
        var cameBack = false
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val opened = cameBack
            cameBack = true
            access = accessAfter(access, core.remoteCheck(device.id), opened)
            while (access == Core.RemoteAccess.Denied && device.online) {
                delay(1_500)
                access = core.remoteCheck(device.id)
            }
        }
    }

    val onStatus: (Core.RemoteAccess) -> Unit = { next -> access = next }
    fun stage(of: ControlPage) = PageStage(
        device = device,
        core = core,
        pages = pages,
        sensitivity = sensitivity,
        utteranceJoiner = utteranceJoiner,
        // The page that's sliding away is let go of at once.
        active = pageActive && of.id == page.id && !editing,
        access = access,
        onStatus = onStatus,
        onGoTo = ::goTo,
        onBusyChange = { modeBusy = it },
        onSwipeLockChange = { modeSwipeLock = it },
        onVolumeButtons = onVolumeButtons,
        onTurnOn = { turningOn = it },
    )
    val names = rememberActNames(stage(page))

    val barsAndCutout = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    val controlBlocked = !onScreenPage && !editing && device.online &&
        (access == Core.RemoteAccess.Denied || access == Core.RemoteAccess.Unsupported)
    Column(
        modifier = modifier
            .fillMaxSize()
            .then(
                if (isFullScreen && (embeddedInDesk || onScreenPage)) {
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
            if (editing) {
                EditHeader(state)
            } else {
                RemoteHeader(
                    device = device,
                    onBack = onBack,
                    onEdit = state?.let { it::edit },
                    onGamepad = { if (onOpenGamepadOverlay != null) onOpenGamepadOverlay() else gamepadOpen = true },
                    onGamepadOverScreen = if (onOpenGamepadOverlay == null && screenPage != null) ({
                        // The pad is for the whole screen, not for one app's window.
                        if (sharedWindowId != null) {
                            sourceSelectionTick++
                            sharedWindowId = null
                            sharedWindowTitle = ""
                        }
                        goTo(screenPage.id)
                        padWanted = true
                    }) else null,
                )
            }

            if (!device.isAndroid) {
                PageTabs(pages.pages.filter { !it.hidden || it.id == page.id }, selected = page.id, nameOf = names::page, onSelect = { goTo(it.id) })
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
            targetState = page.id,
            transitionSpec = {
                if (reducedMotion) {
                    EnterTransition.None togetherWith ExitTransition.None
                } else {
                    val order = pages.pages.map { it.id }
                    val forward = order.indexOf(targetState) >= order.indexOf(initialState)
                    (slideInHorizontally(tween(240, easing = FastOutSlowInEasing)) { if (forward) it / 8 else -it / 8 } +
                        fadeIn(tween(200))) togetherWith
                        (slideOutHorizontally(tween(180, easing = FastOutSlowInEasing)) { if (forward) -it / 10 else it / 10 } +
                            fadeOut(tween(150)))
                }
            },
            modifier = Modifier.weight(1f).fillMaxWidth(),
            label = "RemoteModeTransition",
        ) { shownId ->
            val shown = pages.page(shownId) ?: page
            if (editing && shown.id == page.id && shown.surface != Surface.SCREEN) {
                PageEditView(shown, stage(shown), state, Modifier.fillMaxSize())
            } else if (shown.surface != Surface.SCREEN) {
                PageView(
                    page = shown,
                    stage = stage(shown),
                    padOnly = PadOnly(touchpadOnly.takeIf { landscape && shown.kind == PageKind.TOUCHPAD }) { touchpadOnlyChosen = it },
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Column(
                    // Above the keyboard while it's open: apps are drawn edge to edge
                    // (Android 15 and later), so it would cover the typing field.
                    modifier = Modifier.fillMaxSize().imePadding(),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (!screenFullScreen && canChooseSource && !editing) {
                        OutlinedButton(onClick = { showWindowPicker = true }) {
                            Text(
                                sharedWindowTitle.ifEmpty { stringResource(R.string.pc_mirror_choose_source) },
                                maxLines = 1,
                                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                            )
                        }
                    }
                    val monitorTitle = stringResource(R.string.pc_monitor_title)
                    if (showWindowPicker && canChooseSource) {
                        PcWindowPicker(
                            device.id,
                            core,
                            canShareWindows = canShareWindows,
                            qualityLabel = pcMirrorQualityLabel(streamResolution, streamFrameRate),
                            onStreamQuality = { showStreamQuality = true },
                            onDismiss = { showWindowPicker = false },
                            onMonitor = if (canBeMonitor) ({
                                sourceSelectionTick++
                                sharedAsMonitor = true
                                sharedDisplay = null
                                sharedWindowId = null
                                sharedWindowTitle = monitorTitle
                                showWindowPicker = false
                            }) else null,
                            pcName = device.name,
                        ) { window, display, label ->
                            sourceSelectionTick++
                            sharedAsMonitor = false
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
                    val showTouchpad = shown.screen?.touchpad == true &&
                        !screenFullScreen && sharedWindowId == null && failedPc != device.id &&
                        !WindowInsets.isImeVisible
                    PcMirrorView(
                        pcId = device.id,
                        window = sharedWindowId,
                        asMonitor = sharedAsMonitor,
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
                        page = shown,
                        stage = stage(shown),
                        editing = if (editing) rememberScreenEditing(state, shown, stage(shown), screenFullScreen) else null,
                        onEdit = state?.let { it::edit },
                        openPadNow = padWanted,
                        onPadOpened = { padWanted = false },
                        // With the touchpad on, the screen keeps its minimum free below it and
                        // the touchpad then takes whatever the screen's picture didn't need.
                        modifier = Modifier
                            .then(
                                if (editing && !screenFullScreen) {
                                    Modifier.leaveRoomBelow(EDITING_ROOM)
                                } else if (showTouchpad) {
                                    Modifier.leaveRoomBelow(TOUCHPAD_MIN_HEIGHT + 10.dp)
                                } else {
                                    Modifier.weight(1f, fill = false)
                                },
                            )
                            .align(Alignment.CenterHorizontally),
                    )
                    if (editing) {
                        if (!screenFullScreen) {
                            EditPad(Surface.SCREEN, state, Modifier.fillMaxWidth().weight(1f).heightIn(min = 72.dp))
                            if (state.sheet == null) EditNoticeBar(state)
                            EditBar(state, shown, Board.BAR, names, Runs.RIGHT)
                        }
                    } else if (showTouchpad) {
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
    turningOn?.let { button ->
        TurnOnQuestion(
            button,
            names,
            onTurnOn = {
                turningOn = null
                state?.changePage(page.id) { BoardEdits.turnOn(it, button) }
            },
            onDismiss = { turningOn = null },
        )
    }
    if (editing) {
        EditSheets(state, page, board = if (!onScreenPage) Board.ROWS else if (screenFullScreen) Board.SIDES else Board.BAR, stage(page), onPage = ::goTo)
    }
}

/** Back, what this is and which PC it's for, the pencil and the Gamepad. */
@Composable
internal fun RemoteHeader(
    device: Device,
    onBack: () -> Unit,
    onEdit: (() -> Unit)?,
    onGamepad: () -> Unit,
    /** The Gamepad over the PC's picture, where there can be one: the button asks which. */
    onGamepadOverScreen: (() -> Unit)?,
) {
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
        ToolTitle(
            tool = stringResource(if (device.isAndroid) R.string.peer_control else R.string.action_remote_pc),
            deviceName = device.name,
            online = device.online,
            modifier = Modifier.weight(1f),
        )
        if (onEdit != null) {
            IconButton(onClick = onEdit, modifier = Modifier.size(40.dp)) {
                Icon(
                    painter = painterResource(NectarIcons.Edit),
                    contentDescription = stringResource(R.string.pages_edit),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
        }
        if (device.has("input.gamepad")) {
            var choosing by remember { mutableStateOf(false) }
            Box {
                IconButton(onClick = { if (onGamepadOverScreen != null) choosing = true else onGamepad() }) {
                    Icon(
                        painter = painterResource(NectarIcons.Gamepad),
                        contentDescription = stringResource(R.string.gamepad_open),
                    )
                }
                DropdownMenu(expanded = choosing, onDismissRequest = { choosing = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
                    for ((name, open) in listOf(R.string.gamepad_open to onGamepad, R.string.gamepad_over_screen to onGamepadOverScreen)) {
                        DropdownMenuItem(
                            text = { Text(stringResource(name)) },
                            onClick = {
                                choosing = false
                                open?.invoke()
                            },
                        )
                    }
                }
            }
        }
    }
}

private val TOUCHPAD_ONLY = ControlPages(listOf(PageKinds.fresh(PageKind.TOUCHPAD)))

/** What's under the picture while its bar is edited: where the touchpad is, a word, and the bar under the thumb. */
private val EDITING_ROOM = 150.dp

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

