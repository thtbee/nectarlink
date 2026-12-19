// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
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
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.home.HomeScreen
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import app.nectarlink.android.webcam.WebcamService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The Home tab: what it shows, and where its buttons go. */
@Composable
internal fun HomeRoute(
    core: Core,
    state: CoreState,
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
    val mirrorSession by MirrorService.session.collectAsStateWithLifecycle()
    val webcamSession by WebcamService.session.collectAsStateWithLifecycle()
    val micStreamingTo by app.nectarlink.android.mic.MicService.streaming.collectAsStateWithLifecycle()
    val backgroundServiceEnabled by preferences.backgroundServiceEnabled.collectAsStateWithLifecycle()
    val hiveInviteShown by preferences.hiveInviteShown.collectAsStateWithLifecycle()
    val communityInviteShown by preferences.communityInviteShown.collectAsStateWithLifecycle()
    val selectedHomeDeviceId by preferences.selectedHomeDeviceId.collectAsStateWithLifecycle()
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
            crashCard = crash.card?.let { card ->
                {
                    val context = LocalContext.current
                    app.nectarlink.android.ui.settings.CrashCardView(
                        send = crash.send,
                        fixedIn = crash.fixedIn,
                        onUpdate = {
                            (context.applicationContext as app.nectarlink.android.NectarlinkApplication).updater.checkNow()
                            app.nectarlink.core.crashCardDone()
                            crash.card = null
                        },
                        onSend = {
                            crash.send = app.nectarlink.android.ui.settings.CrashSend.Sending
                            crash.scope.launch {
                                val sent = withContext(Dispatchers.IO) {
                                    runCatching {
                                        app.nectarlink.android.diag.Reports.sendCrash(context, card, state.devices)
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
            },
            onRing = core::ring,
            onStopRinging = core::stopRinging,
            onPairNew = { nav.pairing = true },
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
                nav.remoteInitialGamepad = false
                nav.remoteInitialMode = RemoteMode.Touchpad
                nav.remotePcId = id
            },
            onDeck = { id ->
                nav.deckPcId = id
            },
            onDesk = { id ->
                nav.deskPcId = id
            },
            onRecord = { id ->
                nav.recordPcId = id
            },
            onChat = { id ->
                nav.chatDeviceId = id
            },
            onWebcam = { id ->
                nav.webcamAutoStart = false
                nav.webcamPcId = id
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
                nav.webcamInitialHeight = req.height
                nav.webcamInitialCamera = req.camera
                nav.webcamAutoStart = true
                nav.webcamPcId = req.pcId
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
                nav.webcamAutoStart = false
                nav.webcamPcId = pcId
            },
            onStopWebcam = { WebcamService.stop(context) },
            onOpenRecorder = { pcId -> nav.recordPcId = pcId },
            onStopRecorder = { RecorderService.stop(context) },
            showWhatsNewGuideBanner = showWhatsNewGuideBanner,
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
                nav.featuresGuideOpen = true
            },
            onOpenWalkthrough = {
                preferences.updateWalkthrough { it.goToStep(WalkthroughStep.Welcome) }
                nav.manualWalkthroughOpen = true
            },
            highlightTarget = nav.pendingHighlightTarget,
            onHighlightConsumed = { nav.pendingHighlightTarget = null },
            onEditingChange = onEditingChange,
            onShowUndoSnackbar = onShowUndoSnackbar,
            // The clip notice floats just above the dock, and not under a snackbar (#1197).
            bottomInset = bottomInset,
            snackbarShowing = snackbar.currentSnackbarData != null,
            selectedDeviceId = selectedHomeDeviceId,
            onSelectDevice = preferences::updateSelectedHomeDeviceId,
            modifier = Modifier.fillMaxSize(),
        )
    }
}
