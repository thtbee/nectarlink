// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.diag.Reports
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.mirror.MirrorService
import app.nectarlink.android.recorder.RecorderService
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.deck.DeckScreen
import app.nectarlink.android.ui.guide.FeaturesGuideScreen
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.home.HomeScreen
import app.nectarlink.android.ui.home.LocalOnOwnHotspot
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.pairing.PairingScreen
import app.nectarlink.android.ui.recorder.RecorderScreen
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.RemoteScreen
import app.nectarlink.android.ui.settings.SettingsLink
import app.nectarlink.android.ui.settings.SettingsScreen
import app.nectarlink.android.ui.settings.awayLinkFor
import app.nectarlink.android.ui.settings.settingsLinkFor
import app.nectarlink.android.ui.settings.updateLink
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.glassBackdropSource
import app.nectarlink.android.ui.walkthrough.WalkthroughScreen
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import app.nectarlink.android.ui.walkthrough.resolveStartupWalkthrough
import app.nectarlink.android.ui.webcam.WebcamScreen
import app.nectarlink.android.webcam.WebcamService
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun App(
    core: Core,
    holdPermissionPrompts: Boolean,
    state: CoreState,
    appearance: Appearance,
    preferences: Preferences,
    onQuitApp: () -> Unit,
    starAskedNow: Boolean,
    requestedRemotePc: String?,
    requestedRemoteMode: RemoteMode,
    onRemoteConsumed: () -> Unit,
    requestedDeckPc: String?,
    onDeckConsumed: () -> Unit,
    requestedRecordPc: String?,
    onRecordConsumed: () -> Unit,
    requestedWebcamPc: String?,
    requestedWebcamAutoStart: Boolean,
    requestedWebcamHeight: Int?,
    requestedWebcamCamera: String?,
    onWebcamConsumed: () -> Unit,
    onActiveRemoteChanged: (String?) -> Unit,
    onDeskCoversBackdrop: (Boolean) -> Unit,
    slideKeyTick: Int,
    requestedOpenUpdate: Boolean,
    onOpenUpdateConsumed: () -> Unit,
) = CompositionLocalProvider(
    LocalHoldPermissionPrompts provides holdPermissionPrompts,
    LocalOnOwnHotspot provides state.onOwnHotspot,
) {
    var tab by rememberSaveable { mutableStateOf(Tab.Home) }
    var pairing by rememberSaveable { mutableStateOf(false) }
    var manualWalkthroughOpen by rememberSaveable { mutableStateOf(false) }
    var activeFirstRunWalkthrough by rememberSaveable { mutableStateOf(false) }
    var featuresGuideOpen by rememberSaveable { mutableStateOf(false) }
    var reportOpen by rememberSaveable { mutableStateOf(false) }
    // Your reports, at a report ("" for the list); null while closed.
    var yourReports by rememberSaveable { mutableStateOf<String?>(null) }
    val reportsAsked by app.nectarlink.android.diag.ReportNotices.open.collectAsStateWithLifecycle()
    LaunchedEffect(reportsAsked) {
        reportsAsked?.let {
            yourReports = it
            app.nectarlink.android.diag.ReportNotices.opened()
        }
    }
    var crashCard by remember { mutableStateOf<app.nectarlink.core.CrashCard?>(null) }
    var crashSend by remember { mutableStateOf(app.nectarlink.android.ui.settings.CrashSend.Idle) }
    var crashFixedIn by remember { mutableStateOf<String?>(null) }
    val crashScope = rememberCoroutineScope()
    val crashReady = state.status is CoreStatus.Ready
    LaunchedEffect(crashReady) {
        if (crashReady) {
            crashCard = withContext(Dispatchers.IO) {
                runCatching { app.nectarlink.core.crashCard(app.nectarlink.android.BuildConfig.VERSION_NAME) }.getOrNull()
            }
            // Already fixed in a newer version? Then the card offers the update.
            if (crashCard != null) {
                crashFixedIn = withContext(Dispatchers.IO) {
                    runCatching { app.nectarlink.android.diag.Reports.knownFix() }.getOrNull()
                }
            }
        }
    }
    // Home's guide targets; Settings' go through settingsLink, which lands on a row.
    var pendingHighlightTarget by rememberSaveable { mutableStateOf<GuideHighlightTarget?>(null) }
    var settingsLink by remember { mutableStateOf<SettingsLink?>(null) }
    // Taps on the Settings tab while it shows: search from its home, home from deeper.
    var settingsReselect by remember { mutableIntStateOf(0) }
    // A Settings page covers its home list: the dock steps aside.
    var settingsDeep by remember { mutableStateOf(false) }
    /** Opens a guide's or an ask's place: Home's highlight, or Settings' page and row. */
    fun showTarget(target: GuideHighlightTarget, row: String? = null, pcId: String? = null) {
        tab = tabFor(target)
        if (tab == Tab.Settings) {
            settingsLink = settingsLinkFor(target, row, pcId)
        } else {
            pendingHighlightTarget = target
        }
    }
    var remotePcId by rememberSaveable { mutableStateOf<String?>(null) }
    var remoteInitialMode by rememberSaveable { mutableStateOf(RemoteMode.Touchpad) }
    var remoteInitialGamepad by rememberSaveable { mutableStateOf(false) }
    var deckPcId by rememberSaveable { mutableStateOf<String?>(null) }
    var deskPcId by rememberSaveable { mutableStateOf<String?>(null) }
    var deskRemotePagePcId by remember { mutableStateOf<String?>(null) }
    // What the Desk clock keeps while the Deck or the remote is over it; fresh each time it opens.
    val deskSession = rememberSaveable(deskPcId, saver = app.nectarlink.android.ui.desk.DeskSession.Saver) {
        app.nectarlink.android.ui.desk.DeskSession()
    }
    var recordPcId by rememberSaveable { mutableStateOf<String?>(null) }
    var webcamPcId by rememberSaveable { mutableStateOf<String?>(null) }
    var chatDeviceId by rememberSaveable { mutableStateOf<String?>(null) }
    fun clearSubScreens() {
        if (pairing) {
            core.resetPairing()
            pairing = false
        }
        featuresGuideOpen = false
        reportOpen = false
        yourReports = null
        remotePcId = null
        deckPcId = null
        deskPcId = null
        recordPcId = null
        webcamPcId = null
        chatDeviceId = null
    }
    // A PC asked to allow something here (perm.ask): go where it's allowed.
    val permissionAsked by app.nectarlink.android.notifications.PermissionAsks.open.collectAsStateWithLifecycle()
    LaunchedEffect(permissionAsked) {
        permissionAsked?.let { ask ->
            clearSubScreens()
            showTarget(ask.target, ask.row, ask.pcId)
            app.nectarlink.android.notifications.PermissionAsks.opened()
        }
    }
    val chatAsked by app.nectarlink.android.chat.ChatNotifications.open.collectAsStateWithLifecycle()
    LaunchedEffect(chatAsked) {
        chatAsked?.let {
            clearSubScreens()
            chatDeviceId = it
            app.nectarlink.android.chat.ChatNotifications.opened()
        }
    }
    val proximityAsked by app.nectarlink.android.proximity.ProximitySettingsAsks.open.collectAsStateWithLifecycle()
    val appContext = LocalContext.current.applicationContext
    LaunchedEffect(proximityAsked) {
        proximityAsked?.let {
            clearSubScreens()
            tab = Tab.Settings
            settingsLink = awayLinkFor(it)
            app.nectarlink.android.proximity.ProximitySettingsAsks.opened()
            app.nectarlink.android.proximity.ProximitySettingsAsks.dismiss(appContext, it)
        }
    }
    LaunchedEffect(requestedOpenUpdate) {
        if (requestedOpenUpdate) {
            clearSubScreens()
            tab = Tab.Settings
            settingsLink = updateLink()
            onOpenUpdateConsumed()
        }
    }
    var webcamAutoStart by rememberSaveable { mutableStateOf(false) }
    var webcamInitialHeight by rememberSaveable { mutableStateOf<Int?>(null) }
    var webcamInitialCamera by rememberSaveable { mutableStateOf<String?>(null) }
    val walkthroughPersistence by preferences.walkthrough.collectAsStateWithLifecycle()
    val startupWalkthrough = remember(walkthroughPersistence, state.devices.isNotEmpty(), activeFirstRunWalkthrough) {
        resolveStartupWalkthrough(
            persistence = walkthroughPersistence,
            hasPairedDevices = state.devices.isNotEmpty(),
            walkthroughAlreadyActive = activeFirstRunWalkthrough,
        )
    }
    LaunchedEffect(state.status, startupWalkthrough.showWalkthrough, walkthroughPersistence.completed) {
        if (walkthroughPersistence.completed) {
            activeFirstRunWalkthrough = false
        } else if (state.status is CoreStatus.Ready && startupWalkthrough.showWalkthrough) {
            activeFirstRunWalkthrough = true
        }
    }
    LaunchedEffect(state.status, startupWalkthrough.markCompletedAutomatically) {
        if (state.status is CoreStatus.Ready && startupWalkthrough.markCompletedAutomatically) {
            preferences.updateWalkthrough { it.copy(completed = true) }
        }
    }
    val snackbar = remember { SnackbarHostState() }
    val undoLabel = stringResource(R.string.send_queue_undo)
    LaunchedEffect(Unit) { core.messages.collect { snackbar.showSnackbar(it) } }
    LaunchedEffect(undoLabel) {
        core.queuedNotices.collectLatest { notice ->
            val result = snackbar.showSnackbar(
                message = notice.message,
                actionLabel = undoLabel,
                duration = androidx.compose.material3.SnackbarDuration.Short,
            )
            if (result == androidx.compose.material3.SnackbarResult.ActionPerformed) {
                if (notice.queueId != null) {
                    core.cancelQueueItem(notice.queueId)
                } else if (notice.peerId != null) {
                    core.cancelAllQueueItems(notice.peerId)
                }
            }
        }
    }
    LaunchedEffect(Unit) {
        core.clipSuggestions.collectLatest { notice ->
            val result = snackbar.showSnackbar(
                message = notice.message,
                actionLabel = notice.actionLabel,
                duration = androidx.compose.material3.SnackbarDuration.Short,
            )
            if (result == androidx.compose.material3.SnackbarResult.ActionPerformed) {
                core.runClipSuggestion(notice.suggestion)
            }
        }
    }

    LaunchedEffect(requestedRemotePc, state.devices) {
        val req = requestedRemotePc ?: return@LaunchedEffect
        val target = if (req == "first") state.devices.firstOrNull()?.id else state.device(req)?.id
        if (target != null) {
            clearSubScreens()
            remoteInitialMode = requestedRemoteMode
            remoteInitialGamepad = false
            remotePcId = target
            onRemoteConsumed()
        }
    }

    LaunchedEffect(requestedDeckPc, state.devices) {
        val req = requestedDeckPc ?: return@LaunchedEffect
        val target = if (req == "first") state.devices.firstOrNull()?.id else state.device(req)?.id
        if (target != null) {
            clearSubScreens()
            deckPcId = target
            onDeckConsumed()
        }
    }

    LaunchedEffect(requestedRecordPc, state.devices) {
        val req = requestedRecordPc ?: return@LaunchedEffect
        val target = if (req == "first") state.devices.firstOrNull()?.id else state.device(req)?.id
        if (target != null) {
            clearSubScreens()
            recordPcId = target
            onRecordConsumed()
        }
    }

    LaunchedEffect(requestedWebcamPc, state.devices) {
        val req = requestedWebcamPc ?: return@LaunchedEffect
        val target = if (req == "first") state.devices.firstOrNull()?.id else state.device(req)?.id
        if (target != null) {
            clearSubScreens()
            webcamAutoStart = requestedWebcamAutoStart
            webcamInitialHeight = requestedWebcamHeight
            webcamInitialCamera = requestedWebcamCamera
            webcamPcId = target
            onWebcamConsumed()
        }
    }

    val remoteDevice = remotePcId?.let { state.device(it) }
    val deckDevice = deckPcId?.let { state.device(it) }
    val deskDevice = deskPcId?.let { state.device(it) }
    val recordDevice = recordPcId?.let { state.device(it) }
    val webcamDevice = webcamPcId?.let { state.device(it) }
    val chatDevice = chatDeviceId?.let { state.device(it) }
    LaunchedEffect(remoteDevice?.id, deskRemotePagePcId) {
        onActiveRemoteChanged(remoteDevice?.id ?: deskRemotePagePcId)
    }

    val actions = remember(core) {
        object : PairingActions {
            override fun visible(open: Boolean) = core.setPairingScreenOpen(open)
            override fun join(link: String) = core.joinWithLink(link)
            override fun pairNearby(id: String) = core.pairNearby(id)
            override fun confirm(matches: Boolean) = core.confirmCode(matches)
            override fun reset() = core.resetPairing()
            override suspend fun showCode(): String? = core.pairingLink()
        }
    }

    val showWalkthrough = manualWalkthroughOpen ||
        (state.status is CoreStatus.Ready && startupWalkthrough.showWalkthrough)

    val currentRoute: ScreenRoute = when {
        state.status is CoreStatus.Starting -> ScreenRoute.Starting
        state.status is CoreStatus.Failed -> ScreenRoute.Failed(state.status.message)
        showWalkthrough -> ScreenRoute.Walkthrough
        featuresGuideOpen -> ScreenRoute.FeaturesGuide
        yourReports != null -> ScreenRoute.YourReports(yourReports.orEmpty())
        reportOpen -> ScreenRoute.Report
        pairing || state.pairing != PairingState.Idle -> ScreenRoute.Pairing
        else -> pcFeatureRoute(
            chat = chatDevice?.id,
            webcam = webcamDevice?.id,
            record = recordDevice?.id,
            deck = deckDevice?.id,
            remote = remoteDevice?.id,
            desk = deskDevice?.id,
        ) ?: ScreenRoute.Main
    }

    val reducedMotion = LocalReducedMotion.current
    AnimatedContent(
        targetState = currentRoute,
        transitionSpec = {
            if (reducedMotion || initialState is ScreenRoute.Starting) {
                EnterTransition.None togetherWith ExitTransition.None
            } else {
                val enteringSubScreen = targetState !is ScreenRoute.Main && initialState is ScreenRoute.Main
                val returningToMain = targetState is ScreenRoute.Main && initialState !is ScreenRoute.Main
                val spatialSpring = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(
                    dampingRatio = androidx.compose.animation.core.Spring.DampingRatioNoBouncy,
                    stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow,
                )
                val scaleSpring = androidx.compose.animation.core.spring<Float>(
                    dampingRatio = androidx.compose.animation.core.Spring.DampingRatioNoBouncy,
                    stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow,
                )
                when {
                    enteringSubScreen -> (
                        fadeIn(tween(210, easing = FastOutSlowInEasing)) +
                            slideInHorizontally(animationSpec = spatialSpring) { (it * 0.08f).toInt() } +
                            scaleIn(initialScale = 0.95f, animationSpec = scaleSpring)
                        ) togetherWith (
                        fadeOut(tween(150)) +
                            slideOutHorizontally(animationSpec = spatialSpring) { -(it * 0.04f).toInt() } +
                            scaleOut(targetScale = 0.97f, animationSpec = scaleSpring)
                        )
                    returningToMain -> (
                        fadeIn(tween(200, easing = FastOutSlowInEasing)) +
                            slideInHorizontally(animationSpec = spatialSpring) { -(it * 0.04f).toInt() } +
                            scaleIn(initialScale = 0.97f, animationSpec = scaleSpring)
                        ) togetherWith (
                        fadeOut(tween(150)) +
                            slideOutHorizontally(animationSpec = spatialSpring) { (it * 0.08f).toInt() } +
                            scaleOut(targetScale = 0.95f, animationSpec = scaleSpring)
                        )
                    else -> fadeIn(tween(200)) togetherWith fadeOut(tween(150))
                }
            }
        },
        label = "screen_route",
    ) { route ->
        when (route) {
            ScreenRoute.Starting -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (reducedMotion) {
                    CircularProgressIndicator(progress = { 0.75f })
                } else {
                    CircularProgressIndicator()
                }
            }
            is ScreenRoute.Failed -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(stringResource(R.string.core_failed, route.message))
            }
            ScreenRoute.Walkthrough -> {
                BackHandler(
                    enabled = manualWalkthroughOpen && walkthroughPersistence.currentStep.previous == null,
                ) {
                    manualWalkthroughOpen = false
                }
                Scaffold(
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    WalkthroughScreen(
                        state = state,
                        step = walkthroughPersistence.currentStep,
                        pairingActions = actions,
                        onStepChange = { nextStep ->
                            preferences.updateWalkthrough { it.goToStep(nextStep) }
                        },
                        onSkip = {
                            core.resetPairing()
                            pairing = false
                            manualWalkthroughOpen = false
                            activeFirstRunWalkthrough = false
                            preferences.updateWalkthrough { it.copy(completed = true) }
                        },
                        onFinishToHome = {
                            core.resetPairing()
                            pairing = false
                            manualWalkthroughOpen = false
                            activeFirstRunWalkthrough = false
                            tab = Tab.Home
                            preferences.updateWalkthrough {
                                it.copy(completed = true, currentStepIndex = WalkthroughStep.Done.index)
                            }
                        },
                        onOpenFeaturesGuide = {
                            core.resetPairing()
                            pairing = false
                            manualWalkthroughOpen = false
                            activeFirstRunWalkthrough = false
                            featuresGuideOpen = true
                            preferences.updateWalkthrough {
                                it.copy(completed = true, currentStepIndex = WalkthroughStep.Done.index)
                            }
                        },
                        onAccessChanged = core::refreshNotificationAccess,
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            ScreenRoute.FeaturesGuide -> {
                BackHandler { featuresGuideOpen = false }
                Scaffold(
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    FeaturesGuideScreen(
                        state = state,
                        onBack = { featuresGuideOpen = false },
                        onShowMe = { target ->
                            core.resetPairing()
                            pairing = false
                            featuresGuideOpen = false
                            showTarget(target)
                        },
                        onOpenWalkthrough = {
                            core.resetPairing()
                            pairing = false
                            featuresGuideOpen = false
                            preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
                            manualWalkthroughOpen = true
                        },
                        onPairNew = {
                            featuresGuideOpen = false
                            pairing = true
                        },
                        onAccessChanged = core::refreshNotificationAccess,
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            ScreenRoute.Report -> {
                Scaffold(snackbarHost = { SnackbarHost(snackbar) }) { padding ->
                    app.nectarlink.android.ui.settings.ReportScreen(
                        state = state,
                        onAsk = core::reportAsk,
                        reportLogs = core.reportLogs,
                        onBack = { reportOpen = false },
                        onYourReports = { yourReports = "" },
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            is ScreenRoute.YourReports -> {
                Scaffold(snackbarHost = { SnackbarHost(snackbar) }) { padding ->
                    app.nectarlink.android.ui.settings.YourReportsScreen(
                        focusRid = route.focus.ifEmpty { null },
                        onBack = { yourReports = null },
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            ScreenRoute.Pairing -> {
                BackHandler(enabled = pairing || state.devices.isNotEmpty()) { core.resetPairing(); pairing = false }
                if (!askingForNetwork(core::refreshNotificationAccess)) {
                    PairingScreen(state, actions, cancellable = pairing || state.devices.isNotEmpty()) { pairing = false }
                }
            }
            is ScreenRoute.Chat -> {
                val dev = state.device(route.deviceId) ?: return@AnimatedContent
                BackHandler { chatDeviceId = null }
                Scaffold(
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    // Dropped from another app: goes to this device, like a share to it (#1237).
                    DropToSend(
                        pcId = dev.id,
                        targetName = dev.name,
                        enabled = true,
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(padding)
                            .consumeWindowInsets(padding)
                            .imePadding(),
                    ) {
                        app.nectarlink.android.ui.chat.ChatScreen(
                            device = dev,
                            core = core,
                            onBack = { chatDeviceId = null },
                            modifier = Modifier.fillMaxSize(),
                        )
                    }
                }
            }
            is ScreenRoute.Webcam -> {
                val dev = state.device(route.pcId) ?: return@AnimatedContent
                BackHandler { webcamPcId = null }
                // As Remote: the screen keeps clear of the bars itself, so the PC's webcam
                // in full screen can go under them.
                Scaffold(
                    contentWindowInsets = androidx.compose.foundation.layout.WindowInsets(0, 0, 0, 0),
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    WebcamScreen(
                        device = dev,
                        core = core,
                        autoStart = webcamAutoStart,
                        initialHeight = webcamInitialHeight,
                        initialCamera = webcamInitialCamera,
                        onAutoStartConsumed = {
                            webcamAutoStart = false
                            webcamInitialHeight = null
                            webcamInitialCamera = null
                        },
                        onAccessChanged = core::refreshNotificationAccess,
                        onBack = { webcamPcId = null },
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            is ScreenRoute.Recorder -> {
                val dev = state.device(route.pcId) ?: return@AnimatedContent
                BackHandler { recordPcId = null }
                Scaffold(
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    RecorderScreen(
                        device = dev,
                        state = state,
                        core = core,
                        onBack = { recordPcId = null },
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            is ScreenRoute.Deck -> {
                val dev = state.device(route.pcId) ?: return@AnimatedContent
                BackHandler { deckPcId = null }
                Scaffold(
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    DeckScreen(
                        device = dev,
                        core = core,
                        onBack = { deckPcId = null },
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            is ScreenRoute.Desk -> {
                val dev = state.device(route.pcId) ?: return@AnimatedContent
                BackHandler { deskPcId = null }
                val sensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
                val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
                val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
                // The screen it opened can show the bars as it slides away; the clock hides them again once it's in.
                @OptIn(androidx.compose.animation.ExperimentalAnimationApi::class)
                val settled = transition.currentState == androidx.compose.animation.EnterExitState.Visible &&
                    transition.targetState == androidx.compose.animation.EnterExitState.Visible
                if (settled) {
                    DisposableEffect(Unit) {
                        onDeskCoversBackdrop(true)
                        onDispose { onDeskCoversBackdrop(false) }
                    }
                }
                app.nectarlink.android.ui.desk.DeskScreen(
                    device = dev,
                    core = core,
                    appearance = appearance,
                    session = deskSession,
                    settled = settled,
                    touchpadSensitivity = sensitivity,
                    defaultScreenResolution = screenResolution,
                    defaultScreenFrameRate = screenFrameRate,
                    slideKeyTick = slideKeyTick,
                    onBack = { deskPcId = null },
                    // Full-screen Screen mirror and Gamepad open over Desk clock, so Back returns to it (#1356).
                    onOpenRemote = { mode ->
                        remoteInitialGamepad = false
                        remoteInitialMode = mode
                        remotePcId = dev.id
                    },
                    onOpenGamepad = {
                        remoteInitialGamepad = true
                        remoteInitialMode = RemoteMode.Touchpad
                        remotePcId = dev.id
                    },
                    onActiveRemotePageChanged = { active ->
                        deskRemotePagePcId = if (active) dev.id else null
                    },
                    modifier = Modifier.fillMaxSize(),
                )
            }
            is ScreenRoute.Remote -> {
                val dev = state.device(route.pcId) ?: return@AnimatedContent
                val closeRemote = {
                    remoteInitialGamepad = false
                    remotePcId = null
                }
                BackHandler(onBack = closeRemote)
                val sensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
                val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
                val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
                Scaffold(
                    contentWindowInsets = androidx.compose.foundation.layout.WindowInsets(0, 0, 0, 0),
                    snackbarHost = { SnackbarHost(snackbar) },
                ) { padding ->
                    RemoteScreen(
                        device = dev,
                        core = core,
                        sensitivity = sensitivity,
                        initialMode = remoteInitialMode,
                        initialGamepad = remoteInitialGamepad,
                        defaultResolution = screenResolution,
                        defaultFrameRate = screenFrameRate,
                        onBack = closeRemote,
                        modifier = Modifier.fillMaxSize().padding(padding),
                    )
                }
            }
            ScreenRoute.Main -> Box(Modifier.fillMaxSize()) {
                val isGlass = appearance.theme == "glass"
                val glassBackdrop = app.nectarlink.android.ui.theme.rememberGlassBackdrop()
                val onlineCount by remember(state.devices) {
                    androidx.compose.runtime.derivedStateOf { state.devices.count { it.online } }
                }
                val pairedCount = state.devices.size
                var homeEditing by remember { mutableStateOf(false) }
                val undoSnackbarScope = rememberCoroutineScope()
                val showUndoSnackbar: (String, String, () -> Unit) -> Unit = remember(snackbar, undoSnackbarScope) {
                    { message, actionLabel, onUndo ->
                        undoSnackbarScope.launch {
                            snackbar.currentSnackbarData?.dismiss()
                            val res = snackbar.showSnackbar(
                                message = message,
                                actionLabel = actionLabel,
                                duration = androidx.compose.material3.SnackbarDuration.Short,
                            )
                            if (res == androidx.compose.material3.SnackbarResult.ActionPerformed) {
                                onUndo()
                            }
                        }
                    }
                }
                Scaffold(
                    containerColor = androidx.compose.ui.graphics.Color.Transparent,
                    snackbarHost = { SnackbarHost(snackbar) },
                    bottomBar = {
                        androidx.compose.animation.AnimatedVisibility(
                            visible = !(tab == Tab.Home && homeEditing) && !(tab == Tab.Settings && settingsDeep),
                            enter = if (reducedMotion) {
                                EnterTransition.None
                            } else {
                                fadeIn(tween(180)) + androidx.compose.animation.slideInVertically { it }
                            },
                            exit = if (reducedMotion) {
                                ExitTransition.None
                            } else {
                                fadeOut(tween(140)) + androidx.compose.animation.slideOutVertically { it }
                            },
                        ) {
                            FloatingBottomPillDock(
                                selectedTab = tab,
                                onSelectTab = { picked ->
                                    if (picked == Tab.Settings && tab == Tab.Settings) settingsReselect++ else tab = picked
                                },
                                onlineCount = onlineCount,
                                pairedCount = pairedCount,
                                isGlass = isGlass,
                                reducedMotion = reducedMotion,
                                backdrop = glassBackdrop,
                            )
                        }
                    },
                ) { padding ->
                    val context = LocalContext.current
                    val mirrorSession by MirrorService.session.collectAsStateWithLifecycle()
                    val webcamSession by WebcamService.session.collectAsStateWithLifecycle()
                    val micStreamingTo by app.nectarlink.android.mic.MicService.streaming.collectAsStateWithLifecycle()
                    val touchpadSensitivity by preferences.touchpadSensitivity.collectAsStateWithLifecycle()
                    val screenResolution by preferences.screenResolution.collectAsStateWithLifecycle()
                    val screenFrameRate by preferences.screenFrameRate.collectAsStateWithLifecycle()
                    val suggestClipboardActions by preferences.suggestClipboardActions.collectAsStateWithLifecycle()
                    val showNowPlaying by preferences.showNowPlaying.collectAsStateWithLifecycle()
                    val pcMediaNotification by preferences.pcMediaNotification.collectAsStateWithLifecycle()
                    val volumeKeysControlPc by preferences.volumeKeysControlPc.collectAsStateWithLifecycle()
                    val pauseMediaOnPcSoundStop by preferences.pauseMediaOnPcSoundStop.collectAsStateWithLifecycle()
                    val pcSoundBufferMs by preferences.pcSoundBufferMs.collectAsStateWithLifecycle()
                    val quietWhileUsingPc by preferences.quietWhileUsingPc.collectAsStateWithLifecycle()
                    val hideFromRecents by preferences.hideFromRecents.collectAsStateWithLifecycle()
                    val backgroundServiceEnabled by preferences.backgroundServiceEnabled.collectAsStateWithLifecycle()
                    val startWithoutAsking by app.nectarlink.android.service.PcAutoStart.pcs(context).collectAsStateWithLifecycle()
                    val hiveInviteShown by preferences.hiveInviteShown.collectAsStateWithLifecycle()
                    val communityInviteShown by preferences.communityInviteShown.collectAsStateWithLifecycle()
                    val selectedHomeDeviceId by preferences.selectedHomeDeviceId.collectAsStateWithLifecycle()
                    val saveableStateHolder = androidx.compose.runtime.saveable.rememberSaveableStateHolder()

                    // Only apply top scaffold padding here so LazyColumns in HomeScreen/SettingsScreen
                    // (which have bottom = 104.dp contentPadding) glide smoothly behind the floating glass dock.
                    // Tabs slide toward the side of the tab you picked, on a soft spring.
                    AnimatedContent(
                        targetState = tab,
                        transitionSpec = {
                            if (reducedMotion) {
                                EnterTransition.None togetherWith ExitTransition.None
                            } else {
                                val forward = targetState.ordinal > initialState.ordinal
                                val slide = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(
                                    dampingRatio = 0.82f,
                                    stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow,
                                )
                                (
                                    slideInHorizontally(slide) { w -> if (forward) w / 6 else -w / 6 } +
                                        fadeIn(tween(220, easing = FastOutSlowInEasing))
                                    ) togetherWith (
                                    slideOutHorizontally(slide) { w -> if (forward) -w / 10 else w / 10 } +
                                        fadeOut(tween(120))
                                    )
                            }
                        },
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(top = padding.calculateTopPadding())
                            .glassBackdropSource(glassBackdrop, enabled = isGlass),
                        label = "main_tab",
                    ) { shownTab ->
                        when (shownTab) {
                            Tab.Home -> saveableStateHolder.SaveableStateProvider("tab_home") {
                                // Dropped from another app: goes where a share would (#1237).
                                val dropTarget = app.nectarlink.android.clipboard.ShareDrops
                                    .knownTarget(null, state.devices) { it.online }
                                DropToSend(
                                    pcId = null,
                                    targetName = dropTarget?.name,
                                    enabled = !homeEditing && state.devices.isNotEmpty(),
                                    modifier = Modifier.fillMaxSize(),
                                ) {
                                    val recorderFlow = remember {
                                        RecorderService.session.distinctUntilChanged { a, b ->
                                            a.active == b.active &&
                                                a.paused == b.paused &&
                                                a.pcId == b.pcId &&
                                                (a.elapsedMs / 1000L) == (b.elapsedMs / 1000L)
                                        }
                                    }
                                    val recorderInitial = remember { RecorderService.currentSession() }
                                    val recorderSession by recorderFlow.collectAsStateWithLifecycle(recorderInitial)
                                    HomeScreen(
                                        state = state,
                                        crashCard = crashCard?.let { card ->
                                            {
                                                val context = LocalContext.current
                                                app.nectarlink.android.ui.settings.CrashCardView(
                                                    send = crashSend,
                                                    fixedIn = crashFixedIn,
                                                    onUpdate = {
                                                        (context.applicationContext as app.nectarlink.android.NectarlinkApplication).updater.checkNow()
                                                        app.nectarlink.core.crashCardDone()
                                                        crashCard = null
                                                    },
                                                    onSend = {
                                                        crashSend = app.nectarlink.android.ui.settings.CrashSend.Sending
                                                        crashScope.launch {
                                                            val sent = withContext(Dispatchers.IO) {
                                                                runCatching {
                                                                    app.nectarlink.android.diag.Reports.sendCrash(context, card, state.devices)
                                                                }.getOrDefault(false)
                                                            }
                                                            crashSend = if (sent) {
                                                                app.nectarlink.android.ui.settings.CrashSend.Sent
                                                            } else {
                                                                app.nectarlink.android.ui.settings.CrashSend.Failed
                                                            }
                                                            if (sent) {
                                                                app.nectarlink.core.crashCardDone()
                                                                kotlinx.coroutines.delay(2500)
                                                                crashCard = null
                                                            }
                                                        }
                                                    },
                                                    onLookFirst = {
                                                        app.nectarlink.core.crashCardDone()
                                                        crashCard = null
                                                        reportOpen = true
                                                    },
                                                    onNotNow = {
                                                        app.nectarlink.core.crashCardDone()
                                                        crashCard = null
                                                    },
                                                    onOff = {
                                                        app.nectarlink.core.crashCardOff()
                                                        crashCard = null
                                                    },
                                                )
                                            }
                                        },
                                        onRing = core::ring,
                                        onStopRinging = core::stopRinging,
                                        onPairNew = { pairing = true },
                                        onRefresh = core::refresh,
                                        onPower = core::pcPower,
                                        onUnlock = core::unlockPc,
                                        onHibernate = core::pcHibernate,
                                        onShutdown = core::pcShutdown,
                                        onRestart = core::pcRestart,
                                        onScreenOff = core::pcScreenOff,
                                        onPhoneSoundOnPc = core::askPcForPhoneSound,
                                        onWake = core::wake,
                                        onSetReconnect = core::setReconnect,
                                        onRemote = { id ->
                                            remoteInitialGamepad = false
                                            remoteInitialMode = RemoteMode.Touchpad
                                            remotePcId = id
                                        },
                                        onDeck = { id ->
                                            deckPcId = id
                                        },
                                        onDesk = { id ->
                                            deskPcId = id
                                        },
                                        onRecord = { id ->
                                            recordPcId = id
                                        },
                                        onChat = { id ->
                                            chatDeviceId = id
                                        },
                                        onWebcam = { id ->
                                            webcamAutoStart = false
                                            webcamPcId = id
                                        },
                                        updater = (context.applicationContext as NectarlinkApplication).updater,
                                        onSendFiles = core::sendFiles,
                                        onSendFolder = core::sendFolder,
                                        onAccessChanged = core::refreshNotificationAccess,
                                        onCancelTransfer = core::cancelTransfer,
                                        onPauseTransfer = core::pauseTransfer,
                                        onResumeTransfer = core::resumeTransfer,
                                        onAcceptTransfer = core::acceptTransfer,
                                        onClearFinishedTransfers = core::clearFinishedTransfers,
                                        onCancelQueueItem = core::cancelQueueItem,
                                        onCancelAllQueueItems = { core.cancelAllQueueItems(null) },
                                        onRetryQueueItem = core::retryQueueItem,
                                        onClearFinishedQueueItems = { core.clearFinishedQueueItems(null) },
                                        onRefreshLocalSend = core::refreshLocalSend,
                                        onAllowStorage = { pcId -> core.setStorageEnabled(pcId, true) },
                                        onDismissStorageRequest = core::dismissStorageRequest,
                                        onAcceptWebcamRequest = { req ->
                                            core.clearWebcamRequest(req.pcId)
                                            webcamInitialHeight = req.height
                                            webcamInitialCamera = req.camera
                                            webcamAutoStart = true
                                            webcamPcId = req.pcId
                                        },
                                        onDismissWebcamRequest = { core.clearWebcamRequest() },
                                        onCopyClipboardHistory = core::copyClipboardHistory,
                                        onSaveClipboardHistoryImage = { id, mime, timestampSecs ->
                                            core.saveClipboardHistoryImage(id, mime, timestampSecs) != null
                                        },
                                        onPinClipboardHistory = core::pinClipboardHistory,
                                        onDeleteClipboardHistory = core::deleteClipboardHistory,
                                        onClearClipboardHistory = core::clearClipboardHistory,
                                        loadClipboardHistoryImage = core::clipboardHistoryImage,
                                        queryTimelinePage = { kind, dev, search, offset ->
                                            core.queryTimelinePage(kind, dev, search, offset)
                                        },
                                        onDeleteTimelineEntry = core::deleteTimelineEntry,
                                        onClearTimeline = core::clearTimeline,
                                        onResendTimelineEntry = core::resendTimelineEntry,
                                        onSetPcAudio = core::setPcAudio,
                                        onSetPcRadio = core::setPcRadio,
                                        onStopKeyboardFromPc = core::stopKeyboardFromPc,
                                        onListPcFiles = core::listPcFiles,
                                        onDownloadPcFile = core::downloadPcFile,
                                        mirrorSession = mirrorSession,
                                        webcamSession = webcamSession,
                                        recorderSession = recorderSession,
                                        micStreamingTo = micStreamingTo,
                                        onDeclineMicRequest = core::declineMicRequest,
                                        onStartMic = { pcId ->
                                            // Asks for the microphone permission if needed, then starts.
                                            context.startActivity(
                                                app.nectarlink.android.mic.MicStartActivity.intent(context, pcId),
                                            )
                                        },
                                        onStopMic = { app.nectarlink.android.mic.MicService.stopFromUser(context) },
                                        onStopMirror = { MirrorService.stopCurrent() },
                                        onOpenWebcam = { pcId ->
                                            webcamAutoStart = false
                                            webcamPcId = pcId
                                        },
                                        onStopWebcam = { WebcamService.stop(context) },
                                        onOpenRecorder = { pcId -> recordPcId = pcId },
                                        onStopRecorder = { RecorderService.stop(context) },
                                        showWhatsNewGuideBanner = startupWalkthrough.showWhatsNewGuideBanner,
                                        showHiveInvite = hiveInviteShown && appearance.theme != "hive",
                                        onTryHive = {
                                            preferences.answerHiveInvite()
                                            preferences.update { it.copy(theme = "hive") }
                                        },
                                        onDismissHiveInvite = preferences::answerHiveInvite,
                                        showCommunityInvite = communityInviteShown && !starAskedNow,
                                        onJoinDiscord = {
                                            preferences.answerCommunityInvite(joined = true)
                                            Link.open(context, Link.DISCORD)
                                        },
                                        onDismissCommunityInvite = { preferences.answerCommunityInvite(joined = false) },
                                        backgroundServiceEnabled = backgroundServiceEnabled,
                                        onTurnOnBackgroundService = {
                                            preferences.updateBackgroundServiceEnabled(true)
                                            core.start()
                                            ConnectionService.start(context, fromForeground = true)
                                        },
                                        onDismissWhatsNewGuide = {
                                            preferences.updateWalkthrough { it.dismissWhatsNewGuide() }
                                        },
                                        onOpenFeaturesGuide = {
                                            preferences.updateWalkthrough { it.dismissWhatsNewGuide() }
                                            featuresGuideOpen = true
                                        },
                                        onOpenWalkthrough = {
                                            preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
                                            manualWalkthroughOpen = true
                                        },
                                        highlightTarget = pendingHighlightTarget,
                                        onHighlightConsumed = { pendingHighlightTarget = null },
                                        onEditingChange = { homeEditing = it },
                                        onShowUndoSnackbar = showUndoSnackbar,
                                        // The clip notice floats just above the dock, and not under a snackbar (#1197).
                                        bottomInset = padding.calculateBottomPadding(),
                                        snackbarShowing = snackbar.currentSnackbarData != null,
                                        selectedDeviceId = selectedHomeDeviceId,
                                        onSelectDevice = preferences::updateSelectedHomeDeviceId,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                }
                            }
                            Tab.Settings -> saveableStateHolder.SaveableStateProvider("tab_settings") {
                                val resetAllMessage = stringResource(R.string.settings_reset_home_all_snackbar)
                                val homeUndoLabel = stringResource(R.string.home_undo)
                                val knownDeviceKinds = remember(state.devices) {
                                    state.devices.map { dev ->
                                        dev.id to if (dev.isAndroid) {
                                            app.nectarlink.android.ui.home.HomeDeviceKind.PEER
                                        } else {
                                            app.nectarlink.android.ui.home.HomeDeviceKind.PC
                                        }
                                    }
                                }
                                SettingsScreen(
                                    state = state,
                                    appearance = appearance,
                                    onAppearance = preferences::update,
                                    touchpadSensitivity = touchpadSensitivity,
                                    onTouchpadSensitivity = preferences::updateTouchpadSensitivity,
                                    screenResolution = screenResolution,
                                    onScreenResolution = preferences::updateScreenResolution,
                                    screenFrameRate = screenFrameRate,
                                    onScreenFrameRate = preferences::updateScreenFrameRate,
                                    onUnpair = { id ->
                                        app.nectarlink.android.ui.home.HomeLayoutStore.removeDevice(context, id)
                                        core.unpair(id)
                                    },
                                    onPairNew = { pairing = true },
                                    onAccessChanged = core::refreshNotificationAccess,
                                    updater = (context.applicationContext as NectarlinkApplication).updater,
                                    onSetStorageEnabled = core::setStorageEnabled,
                                    onSetMicEnabled = core::setMicEnabled,
                                    onSetUnlockEnabled = core::setUnlockEnabled,
                                    onSetClipboardAccepted = core::setClipboardAccepted,
                                    startWithoutAsking = startWithoutAsking,
                                    onSetStartWithoutAsking = { pc, on -> app.nectarlink.android.service.PcAutoStart.set(context, pc, on) },
                                    onAddSafFolder = core::addSafFolder,
                                    onRemoveSafFolder = core::removeSafFolder,
                                    onSetClipboardHistoryEnabled = core::setClipboardHistoryEnabled,
                                    onClearClipboardHistory = core::clearClipboardHistory,
                                    suggestClipboardActions = suggestClipboardActions,
                                    onSetSuggestClipboardActions = preferences::updateSuggestClipboardActions,
                                    showNowPlaying = showNowPlaying,
                                    onShowNowPlaying = { enabled ->
                                        preferences.updateShowNowPlaying(enabled)
                                        app.nectarlink.android.ui.home.HomeLayoutStore.setNowPlayingHidden(
                                            context = context,
                                            hidden = !enabled,
                                            knownDevices = knownDeviceKinds,
                                        )
                                    },
                                    onResetHomeAll = {
                                        val snap = app.nectarlink.android.ui.home.HomeLayoutStore.resetAll(
                                            context = context,
                                            knownDevices = knownDeviceKinds,
                                        )
                                        preferences.updateShowNowPlaying(true)
                                        showUndoSnackbar(resetAllMessage, homeUndoLabel) {
                                            app.nectarlink.android.ui.home.HomeLayoutStore.restore(
                                                context = context,
                                                snapshot = snap,
                                                knownDevices = knownDeviceKinds,
                                            )
                                            preferences.updateShowNowPlaying(
                                                app.nectarlink.android.ui.home.HomeLayoutStore.isNowPlayingShown(context),
                                            )
                                        }
                                    },
                                    pcMediaNotification = pcMediaNotification,
                                    onSetPcMediaNotification = preferences::updatePcMediaNotification,
                                    volumeKeysControlPc = volumeKeysControlPc,
                                    onSetVolumeKeysControlPc = preferences::updateVolumeKeysControlPc,
                                    pauseMediaOnPcSoundStop = pauseMediaOnPcSoundStop,
                                    onSetPauseMediaOnPcSoundStop = preferences::updatePauseMediaOnPcSoundStop,
                                    pcSoundBufferMs = pcSoundBufferMs,
                                    onSetPcSoundBufferMs = preferences::updatePcSoundBufferMs,
                                    quietWhileUsingPc = quietWhileUsingPc,
                                    onSetQuietWhileUsingPc = preferences::updateQuietWhileUsingPc,
                                    hideFromRecents = hideFromRecents,
                                    onSetHideFromRecents = preferences::updateHideFromRecents,
                                    backgroundServiceEnabled = backgroundServiceEnabled,
                                    onToggleBackgroundService = { enabled ->
                                        preferences.updateBackgroundServiceEnabled(enabled)
                                        if (enabled) {
                                            core.start()
                                            ConnectionService.start(context, fromForeground = true)
                                        } else {
                                            ConnectionService.stop(context)
                                        }
                                    },
                                    onSetTimelineRetentionDays = core::setTimelineRetentionDays,
                                    onClearTimeline = core::clearTimeline,
                                    onClearMessageCache = core::clearMessageCache,
                                    onClearPhotoCache = core::clearPhotoThumbnailsCache,
                                    onClearReceivedFileHistory = core::clearReceivedFileHistory,
                                    onClearEverything = core::clearEverything,
                                    onToggleLocalSend = core::setLocalSendEnabled,
                                    onToggleAwayMode = core::setAwayMode,
                                    onToggleUsbOnly = core::setUsbOnly,
                                    onToggleBluetoothLink = core::setBluetoothLink,
                                    onOpenWalkthrough = {
                                        preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
                                        manualWalkthroughOpen = true
                                    },
                                    onOpenFeaturesGuide = {
                                        featuresGuideOpen = true
                                    },
                                    onReportProblem = { reportOpen = true },
                                    onYourReports = { yourReports = "" },
                                    onQuitApp = onQuitApp,
                                    link = settingsLink,
                                    onLinkConsumed = { settingsLink = null },
                                    reselect = settingsReselect,
                                    onDepthChange = { settingsDeep = it },
                                    modifier = Modifier.fillMaxSize(),
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    state.queueFullNotice?.let { notice ->
        androidx.compose.material3.AlertDialog(
            onDismissRequest = core::dismissQueueFullNotice,
            title = { Text(notice.title) },
            text = { Text(notice.message) },
            confirmButton = {
                androidx.compose.material3.TextButton(onClick = core::dismissQueueFullNotice) {
                    Text(stringResource(android.R.string.ok))
                }
            },
        )
    }
}
