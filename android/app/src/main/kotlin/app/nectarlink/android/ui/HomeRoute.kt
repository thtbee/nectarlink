// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.annotation.SuppressLint
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.mirror.MirrorService
import app.nectarlink.android.recorder.RecorderService
import app.nectarlink.android.recorder.RecorderSession
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.home.HomeActions
import app.nectarlink.android.ui.home.HomeDeviceActions
import app.nectarlink.android.ui.home.HomeFileActions
import app.nectarlink.android.ui.home.HomeHostActions
import app.nectarlink.android.ui.home.HomeLiveState
import app.nectarlink.android.ui.home.HomeLook
import app.nectarlink.android.ui.home.HomeNoticeActions
import app.nectarlink.android.ui.home.HomeNowPlayingSlice
import app.nectarlink.android.ui.home.HomeNotices
import app.nectarlink.android.ui.home.HomeOpenActions
import app.nectarlink.android.ui.home.HomeScreen
import app.nectarlink.android.ui.home.HomeSendQueueSlice
import app.nectarlink.android.ui.home.HomeSessionActions
import app.nectarlink.android.ui.home.HomeSessions
import app.nectarlink.android.ui.home.HomeSlots
import app.nectarlink.android.ui.home.HomeTransferActions
import app.nectarlink.android.ui.home.HomeTransfersSlice
import app.nectarlink.android.ui.home.homeDeckStates
import app.nectarlink.android.ui.home.homeNowPlayingSlice
import app.nectarlink.android.ui.home.homeSendQueueSlice
import app.nectarlink.android.ui.home.homeTransfersSlice
import app.nectarlink.android.ui.home.homeUiState
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import app.nectarlink.android.update.UpdateCard
import app.nectarlink.android.update.hasUpdateCard
import app.nectarlink.android.webcam.WebcamService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The Home tab. Home doesn't take the core's whole state: each slice it shows is selected
 * from [Core.state] here and collected through distinctUntilChanged, so a change Home
 * doesn't show recomposes nothing on it, and a transfer's progress, or a player playing
 * on, recomposes only the rows or card that show it ([HomeLiveState]).
 */
@Composable
internal fun HomeRoute(
    core: Core,
    nav: AppNav,
    appearance: Appearance,
    preferences: Preferences,
    snackbar: SnackbarHostState,
    showWhatsNewGuideBanner: Boolean,
    crash: CrashCardState,
    starAskedNow: Boolean,
    homeEditing: Boolean,
    onEditingChange: (Boolean) -> Unit,
    onShowUndoSnackbar: (String, String, () -> Unit) -> Unit,
    /** How much of the bottom the floating dock covers. */
    bottomInset: Dp,
) {
    val context = LocalContext.current
    val ui by core.collectSlice(::homeUiState)
    val transfers: State<HomeTransfersSlice> = core.collectSlice(::homeTransfersSlice)
    val sendQueue: State<HomeSendQueueSlice> = core.collectSlice(::homeSendQueueSlice)
    // The recording's clock changes once a second: only its banner reads it.
    val recorderFlow = remember {
        RecorderService.session.distinctUntilChanged { a, b ->
            a.active == b.active &&
                a.paused == b.paused &&
                a.pcId == b.pcId &&
                (a.elapsedMs / 1000L) == (b.elapsedMs / 1000L)
        }
    }
    val recorderInitial = remember { RecorderService.currentSession() }
    val recorder: State<RecorderSession> = recorderFlow.collectAsStateWithLifecycle(recorderInitial)
    val recorderActive by remember { derivedStateOf { recorder.value.active } }
    // What plays moves on as it plays: only the Now playing card reads it.
    val nowPlaying: State<HomeNowPlayingSlice> = core.collectNowPlaying()
    val live = remember(transfers, sendQueue, recorder, nowPlaying) {
        HomeLiveState(transfers, sendQueue, recorder, nowPlaying)
    }

    val mirrorSession by MirrorService.session.collectAsStateWithLifecycle()
    val phoneScreen by app.nectarlink.android.mirror.PhoneScreenShare.state.collectAsStateWithLifecycle()
    val webcamSession by WebcamService.session.collectAsStateWithLifecycle()
    val micStreamingTo by app.nectarlink.android.mic.MicService.streaming.collectAsStateWithLifecycle()
    val backgroundServiceEnabled by preferences.backgroundServiceEnabled.collectAsStateWithLifecycle()
    val hiveInviteShown by preferences.hiveInviteShown.collectAsStateWithLifecycle()
    val communityInviteShown by preferences.communityInviteShown.collectAsStateWithLifecycle()
    val selectedHomeDeviceId by preferences.selectedHomeDeviceId.collectAsStateWithLifecycle()

    // Out here, so the sheet it shows has the app's look rather than Home's.
    val openWhatsNew = rememberWhatsNewOpener()
    val actions = rememberHomeActions(
        core = core,
        nav = nav,
        preferences = preferences,
        onEditingChange = onEditingChange,
        onShowUndoSnackbar = onShowUndoSnackbar,
        onOpenWhatsNew = openWhatsNew,
    )
    val updater = (context.applicationContext as NectarlinkApplication).updater
    val crashCard = crash.card
    val updateOffered = hasUpdateCard(updater)
    val slots = remember(crashCard, updater, updateOffered) {
        HomeSlots(
            crashCard = crashCard?.let { card -> { CrashCardSlot(core = core, nav = nav, crash = crash, card = card) } },
            updateCard = if (updateOffered) ({ UpdateCard(updater) }) else null,
        )
    }

    // Dropped from another app: goes where a share would (#1237).
    val dropTarget = app.nectarlink.android.clipboard.ShareDrops
        .knownTarget(null, ui.devices.devices) { it.online }
    DropToSend(
        pcId = null,
        targetName = dropTarget?.name,
        enabled = !homeEditing && ui.devices.devices.isNotEmpty(),
        modifier = Modifier.fillMaxSize(),
    ) {
        HomeLook {
            HomeScreen(
                ui = ui,
                live = live,
                actions = actions,
                sessions = HomeSessions(
                    mirror = mirrorSession,
                    shownTo = phoneScreen.shown,
                    webcam = webcamSession,
                    recorderActive = recorderActive,
                    micStreamingTo = micStreamingTo,
                ),
                notices = HomeNotices(
                    showWhatsNewGuideBanner = showWhatsNewGuideBanner,
                    showHiveInvite = hiveInviteShown && appearance.theme != "hive",
                    showCommunityInvite = communityInviteShown && !starAskedNow,
                    backgroundServiceEnabled = backgroundServiceEnabled,
                ),
                slots = slots,
                highlightTarget = nav.pendingHighlightTarget,
                // The clip notice floats just above the dock, and not under a snackbar (#1197).
                bottomInset = bottomInset,
                snackbarShowing = snackbar.currentSnackbarData != null,
                selectedDeviceId = selectedHomeDeviceId,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

/**
 * One slice of the core's state, as [select] picks it, changing only when the slice does.
 * Its first value is read from the state as it is now, as collectAsState does for a StateFlow.
 */
@SuppressLint("StateFlowValueCalledInComposition")
@Composable
private fun <T> Core.collectSlice(select: (CoreState) -> T): State<T> {
    val flow: Flow<T> = remember(this) { state.map(select).distinctUntilChanged() }
    val initial = remember(this) { select(state.value) }
    return flow.collectAsStateWithLifecycle(initial)
}

/**
 * What the PCs and this phone play, with the deck state each PC's page shows, changing only
 * when the Now playing card would. Its first value is read from the flows as they are now.
 */
@SuppressLint("StateFlowValueCalledInComposition")
@Composable
private fun Core.collectNowPlaying(): State<HomeNowPlayingSlice> {
    val flow: Flow<HomeNowPlayingSlice> = remember(this) {
        combine(
            pcMedia.all,
            phoneMedia.players,
            state.map(::homeDeckStates).distinctUntilChanged(),
        ) { pc, phone, deckStates -> homeNowPlayingSlice(pc, phone, deckStates) }
            .distinctUntilChanged()
    }
    val initial = remember(this) {
        homeNowPlayingSlice(pcMedia.all.value, phoneMedia.players.value, homeDeckStates(state.value))
    }
    return flow.collectAsStateWithLifecycle(initial)
}

/** Where Home's buttons go. Made once per core and screen, so Home's cards never see new lambdas. */
@Composable
private fun rememberHomeActions(
    core: Core,
    nav: AppNav,
    preferences: Preferences,
    onEditingChange: (Boolean) -> Unit,
    onShowUndoSnackbar: (String, String, () -> Unit) -> Unit,
    onOpenWhatsNew: () -> Unit,
): HomeActions {
    val context = LocalContext.current
    return remember(core, nav, preferences, context, onEditingChange, onShowUndoSnackbar, onOpenWhatsNew) {
        HomeActions(
            host = HomeHostActions(
                onRefresh = core::refresh,
                onAccessChanged = core::refreshNotificationAccess,
                onHighlightConsumed = { nav.pendingHighlightTarget = null },
                onEditingChange = onEditingChange,
                onShowUndoSnackbar = onShowUndoSnackbar,
                onSelectDevice = preferences::updateSelectedHomeDeviceId,
            ),
            devices = HomeDeviceActions(
                onRing = core::ring,
                onStopRinging = core::stopRinging,
                onPower = core::pcPower,
                onUnlock = core::unlockPc,
                onHibernate = core::pcHibernate,
                onShutdown = core::pcShutdown,
                onRestart = core::pcRestart,
                onScreenOff = core::pcScreenOff,
                onPhoneSoundOnPc = core::askPcForPhoneSound,
                onWake = core::wake,
                onSetReconnect = core::setReconnect,
                onSetPcAudio = core::setPcAudio,
                onSetPcRadio = core::setPcRadio,
                onSetPcBrightness = core::setPcBrightness,
                onStopKeyboardFromPc = core::stopKeyboardFromPc,
            ),
            open = HomeOpenActions(
                onPairNew = { nav.pairing = true },
                onRemote = { id ->
                    nav.remoteInitialGamepad = false
                    nav.remoteInitialMode = RemoteMode.Touchpad
                    nav.remotePcId = id
                },
                onDeck = { id -> nav.deckPcId = id },
                onDesk = { id -> nav.deskPcId = id },
                onRecord = { id -> nav.recordPcId = id },
                onWebcam = { id ->
                    nav.webcamAutoStart = false
                    nav.webcamPcId = id
                },
                onChat = { id -> nav.chatDeviceId = id },
                onOpenClipboardHistory = { nav.clipboardOpen = true },
                onOpenTimeline = { nav.timelineOpen = true },
                onOpenWhatsNew = onOpenWhatsNew,
                onOpenFeaturesGuide = {
                    preferences.updateWalkthrough { it.dismissWhatsNewGuide() }
                    nav.featuresGuideOpen = true
                },
                onOpenWalkthrough = {
                    preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
                    nav.manualWalkthroughOpen = true
                },
            ),
            files = HomeFileActions(
                onSendFiles = core::sendFiles,
                onSendFolder = core::sendFolder,
                onListPcFiles = core::listPcFiles,
                onDownloadPcFile = core::downloadPcFile,
                onRefreshLocalSend = core::refreshLocalSend,
                onAllowUnencryptedLocalSend = core::allowUnencryptedLocalSend,
            ),
            transfers = HomeTransferActions(
                onCancelTransfer = core::cancelTransfer,
                onPauseTransfer = core::pauseTransfer,
                onResumeTransfer = core::resumeTransfer,
                onAcceptTransfer = core::acceptTransfer,
                onClearFinishedTransfers = core::clearFinishedTransfers,
                onCancelQueueItem = core::cancelQueueItem,
                onCancelAllQueueItems = { core.cancelAllQueueItems(null) },
                onRetryQueueItem = core::retryQueueItem,
                onClearFinishedQueueItems = { core.clearFinishedQueueItems(null) },
            ),
            sessions = HomeSessionActions(
                onStopMirror = { MirrorService.stopCurrent() },
                onStopShowing = { app.nectarlink.android.mirror.PhoneScreenShare.stop(context) },
                onOpenWebcam = { pcId ->
                    nav.webcamAutoStart = false
                    nav.webcamPcId = pcId
                },
                onStopWebcam = { WebcamService.stop(context) },
                onOpenRecorder = { pcId -> nav.recordPcId = pcId },
                onStopRecorder = { RecorderService.stop(context) },
                onStartMic = { pcId ->
                    // Asks for the microphone permission if needed, then starts.
                    context.startActivity(
                        app.nectarlink.android.mic.MicStartActivity.intent(context, pcId),
                    )
                },
                onStopMic = { app.nectarlink.android.mic.MicService.stopFromUser(context) },
                onDeclineMicRequest = core::declineMicRequest,
                onAllowStorage = { pcId -> core.setStorageEnabled(pcId, true) },
                onDismissStorageRequest = core::dismissStorageRequest,
                onAcceptWebcamRequest = { req ->
                    core.clearWebcamRequest(req.pcId)
                    nav.webcamInitialHeight = req.height
                    nav.webcamInitialCamera = req.camera
                    nav.webcamAutoStart = true
                    nav.webcamPcId = req.pcId
                },
                onDismissWebcamRequest = { core.state.value.webcamRequest?.let { core.declineWebcamRequest(it.pcId) } },
            ),
            notices = HomeNoticeActions(
                onDismissWhatsNewGuide = {
                    preferences.updateWalkthrough { it.dismissWhatsNewGuide() }
                },
                onTryHive = {
                    preferences.answerHiveInvite()
                    preferences.update { it.copy(theme = "hive") }
                },
                onDismissHiveInvite = preferences::answerHiveInvite,
                onJoinDiscord = {
                    preferences.answerCommunityInvite(joined = true)
                    Link.open(context, Link.DISCORD)
                },
                onDismissCommunityInvite = { preferences.answerCommunityInvite(joined = false) },
                onTurnOnBackgroundService = {
                    preferences.updateBackgroundServiceEnabled(true)
                    core.start()
                    ConnectionService.start(context, fromForeground = true)
                },
            ),
        )
    }
}

/** The crash card on Home: report the crash, look first, or update to a version that fixes it. */
@Composable
private fun CrashCardSlot(
    core: Core,
    nav: AppNav,
    crash: CrashCardState,
    card: app.nectarlink.core.CrashCard,
) {
    val context = LocalContext.current
    app.nectarlink.android.ui.settings.CrashCardView(
        send = crash.send,
        fixedIn = crash.fixedIn,
        onUpdate = {
            (context.applicationContext as NectarlinkApplication).updater.checkNow()
            app.nectarlink.core.crashCardDone()
            crash.card = null
        },
        onSend = {
            crash.send = app.nectarlink.android.ui.settings.CrashSend.Sending
            crash.scope.launch {
                // The devices paired now, as the report's list of them.
                val devices = core.state.value.devices
                val sent = withContext(Dispatchers.IO) {
                    runCatching {
                        app.nectarlink.android.diag.Reports.sendCrash(context, card, devices)
                    }.getOrDefault(false)
                }
                crash.send = if (sent) {
                    app.nectarlink.android.ui.settings.CrashSend.Sent
                } else {
                    app.nectarlink.android.ui.settings.CrashSend.Failed
                }
                if (sent) {
                    app.nectarlink.core.crashCardDone()
                    kotlinx.coroutines.delay(2500)
                    crash.card = null
                }
            }
        },
        onLookFirst = {
            app.nectarlink.core.crashCardDone()
            crash.card = null
            nav.reportOpen = true
        },
        onNotNow = {
            app.nectarlink.core.crashCardDone()
            crash.card = null
        },
        onOff = {
            app.nectarlink.core.crashCardOff()
            crash.card = null
        },
    )
}
