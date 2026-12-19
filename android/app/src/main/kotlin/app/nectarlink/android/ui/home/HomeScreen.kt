// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.PcFolder
import app.nectarlink.android.mirror.MirrorSession
import app.nectarlink.android.recorder.RecorderSession
import androidx.compose.ui.draw.clip
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.update.AppUpdater
import app.nectarlink.android.webcam.WebcamSession
import androidx.compose.runtime.LaunchedEffect
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelinePage
import app.nectarlink.core.TimelineKind
import kotlinx.coroutines.delay

// Count the actual Home items, including banners and the setup rows between card groups.
// Only used while the guide is pointing at a row.
private class GuideItems(
    private val list: LazyListScope,
    private val indices: MutableMap<Any, Int>,
) : LazyListScope by list {
    private var next = 0

    override fun item(key: Any?, contentType: Any?, content: @Composable LazyItemScope.() -> Unit) {
        if (key != null) indices[key] = next
        next++
        list.item(key, contentType, content)
    }

    override fun items(
        count: Int,
        key: ((Int) -> Any)?,
        contentType: (Int) -> Any?,
        itemContent: @Composable LazyItemScope.(Int) -> Unit,
    ) {
        if (key != null) repeat(count) { indices[key(it)] = next + it }
        next += count
        list.items(count, key, contentType, itemContent)
    }
}

/**
 * Home: each paired PC with its connection and quick actions. When a PC
 * makes this phone ring, a banner to stop it comes first.
 */
@Composable
fun HomeScreen(
    state: CoreState,
    /** The crash card, when there's a crash to offer to report. */
    crashCard: (@Composable () -> Unit)? = null,
    onRing: (id: String, on: Boolean) -> Unit,
    onStopRinging: () -> Unit,
    onPairNew: () -> Unit,
    onRefresh: () -> Unit,
    onPower: (pcId: String, sleep: Boolean) -> Unit,
    onUnlock: (pcId: String) -> Unit,
    onHibernate: (pcId: String) -> Unit,
    onShutdown: (pcId: String) -> Unit = {},
    onRestart: (pcId: String) -> Unit,
    onScreenOff: (pcId: String) -> Unit = {},
    onPhoneSoundOnPc: (pcId: String) -> Unit = {},
    onWake: (pcId: String) -> Unit,
    onSetReconnect: (pcId: String, on: Boolean) -> Unit,
    onRemote: (pcId: String) -> Unit,
    onDeck: (pcId: String) -> Unit,
    onDesk: (pcId: String) -> Unit = {},
    onRecord: (pcId: String) -> Unit,
    onWebcam: (pcId: String) -> Unit = {},
    /** Opens the chat with a paired device (#698). */
    onChat: (deviceId: String) -> Unit = {},
    updater: AppUpdater,
    onSendFiles: (pcId: String, uris: List<Uri>) -> Unit,
    onSendFolder: (pcId: String, tree: Uri) -> Unit,
    onAccessChanged: () -> Unit,
    onCancelTransfer: (id: String) -> Unit,
    onPauseTransfer: (id: String) -> Unit = {},
    onResumeTransfer: (id: String) -> Unit = {},
    onAcceptTransfer: (id: String) -> Unit = {},
    /** Takes the finished transfers off Home's Transfers card. */
    onClearFinishedTransfers: () -> Unit = {},
    onCancelQueueItem: (id: String) -> Unit = {},
    onCancelAllQueueItems: () -> Unit = {},
    onRetryQueueItem: (id: String) -> Unit = {},
    onClearFinishedQueueItems: () -> Unit = {},
    onRefreshLocalSend: () -> Unit = {},
    onAllowStorage: (pcId: String) -> Unit = {},
    onDismissStorageRequest: () -> Unit = {},
    onAcceptWebcamRequest: (app.nectarlink.android.webcam.WebcamRequest) -> Unit = {},
    onDismissWebcamRequest: () -> Unit = {},
    onDeclineMicRequest: (pcId: String) -> Unit = {},
    onStartMic: (pcId: String) -> Unit = {},
    onStopMic: () -> Unit = {},
    onCopyClipboardHistory: (id: String) -> Unit = {},
    onSaveClipboardHistoryImage: suspend (id: String, mime: String?, timestampSecs: Long?) -> Boolean = { _, _, _ -> false },
    onPinClipboardHistory: (id: String, pinned: Boolean) -> Unit = { _, _ -> },
    onDeleteClipboardHistory: (id: String) -> Unit = {},
    onClearClipboardHistory: () -> Unit = {},
    loadClipboardHistoryImage: suspend (id: String) -> ByteArray? = { null },
    queryTimelinePage: suspend (kind: TimelineKind?, deviceId: String?, search: String?, offset: UInt) -> TimelinePage? = { _, _, _, _ -> null },
    onDeleteTimelineEntry: (id: Long) -> Unit = {},
    onClearTimeline: () -> Unit = {},
    onResendTimelineEntry: (entry: TimelineEntry) -> Unit = {},
    onSetPcAudio: (pcId: String, volume: Int?, muted: Boolean?) -> Unit = { _, _, _ -> },
    onSetPcRadio: (pcId: String, wifi: Boolean?, bluetooth: Boolean?) -> Unit = { _, _, _ -> },
    onStopKeyboardFromPc: (pcId: String) -> Unit = {},
    onListPcFiles: (pcId: String, path: String, onResult: (PcFolder) -> Unit) -> Unit = { _, _, onResult ->
        onResult(PcFolder(emptyList()))
    },
    onDownloadPcFile: (pcId: String, remotePath: String, fileName: String, onSaved: (Uri?) -> Unit) -> Unit = { _, _, _, onSaved ->
        onSaved(null)
    },
    mirrorSession: MirrorSession = MirrorSession(),
    webcamSession: WebcamSession = WebcamSession(),
    recorderSession: RecorderSession = RecorderSession(),
    /** The PC this phone's microphone streams to, if any. */
    micStreamingTo: String? = null,
    onStopMirror: () -> Unit = {},
    onOpenWebcam: (pcId: String) -> Unit = {},
    onStopWebcam: () -> Unit = {},
    onOpenRecorder: (pcId: String) -> Unit = {},
    onStopRecorder: () -> Unit = {},
    showWhatsNewGuideBanner: Boolean = false,
    onDismissWhatsNewGuide: () -> Unit = {},
    showHiveInvite: Boolean = false,
    onTryHive: () -> Unit = {},
    onDismissHiveInvite: () -> Unit = {},
    showCommunityInvite: Boolean = false,
    onJoinDiscord: () -> Unit = {},
    onDismissCommunityInvite: () -> Unit = {},
    backgroundServiceEnabled: Boolean = true,
    onTurnOnBackgroundService: () -> Unit = {},
    onOpenFeaturesGuide: () -> Unit = {},
    onOpenWalkthrough: () -> Unit = {},
    highlightTarget: GuideHighlightTarget? = null,
    onHighlightConsumed: () -> Unit = {},
    onEditingChange: (Boolean) -> Unit = {},
    onShowUndoSnackbar: (message: String, undoLabel: String, onUndo: () -> Unit) -> Unit = { _, _, _ -> },
    /** How much of the bottom the floating dock covers: the clip notice sits above it. */
    bottomInset: androidx.compose.ui.unit.Dp = 0.dp,
    /** A snackbar is up where the clip notice floats: the notice waits for it to go. */
    snackbarShowing: Boolean = false,
    /** Persisted device ID chosen on Home, if any (#1469). */
    selectedDeviceId: String? = null,
    onSelectDevice: (String) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    // Google Play build: the installed apps list goes to PCs only once allowed (Disclosures).
    val rememberedDisclosures by Disclosures.rememberedKinds(context).collectAsStateWithLifecycle()
    val appsShared = !BuildConfig.PLAY || rememberedDisclosures?.contains(Disclosures.Kind.Apps) == true
    val resources = LocalResources.current
    var showClipboardHistory by remember { mutableStateOf(false) }
    var showTimeline by remember { mutableStateOf(false) }
    var browseFilesPcId by remember { mutableStateOf<String?>(null) }
    var pulsingTarget by remember { mutableStateOf<GuideHighlightTarget?>(null) }
    // One card at a time: What's new, then trying Hive, then Discord.
    val communityInviteVisible = showCommunityInvite && !showWhatsNewGuideBanner && !showHiveInvite
    // Keep a screen of cards composed on each side, so scrolling back does not rebuild them.
    @OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
    val listState = androidx.compose.foundation.lazy.rememberLazyListState(
        cacheWindow = androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow(aheadFraction = 1f, behindFraction = 1f),
    )
    val reducedMotion = LocalReducedMotion.current
    val isGlass = LocalGlassTheme.current
    // "Allow once?" while this phone can't tell if it's near the PC asking (#862).
    val proximityAsks by app.nectarlink.android.proximity.ProximityPrompts.asks.collectAsStateWithLifecycle()

    val deviceCards = remember(state.devices, state.connectedOrder) {
        homeDeviceCards(state.devices, state.connectedOrder)
    }
    val activeDevice = remember(deviceCards, selectedDeviceId) {
        resolveHomeDevice(deviceCards, selectedDeviceId)
    }
    LaunchedEffect(deviceCards, selectedDeviceId) {
        val reconciled = reconcileSelectedHomeDeviceId(selectedDeviceId, deviceCards)
        if (reconciled != null && reconciled != selectedDeviceId) {
            onSelectDevice(reconciled)
        }
    }
    val activeKind = if (activeDevice?.isAndroid == true) HomeDeviceKind.PEER else HomeDeviceKind.PC
    val nullLayoutFlow = remember { kotlinx.coroutines.flow.MutableStateFlow<HomeLayout?>(null) }
    val layoutFlow: kotlinx.coroutines.flow.StateFlow<HomeLayout?> = remember(context, activeDevice?.id, activeKind) {
        activeDevice?.let { HomeLayoutStore.flow(context, it.id, activeKind) } ?: nullLayoutFlow
    }
    val activeLayout: HomeLayout? = layoutFlow.collectAsStateWithLifecycle().value
    val newCardIds by remember(context) { HomeLayoutStore.newCardIds(context) }.collectAsStateWithLifecycle()
    val editState = rememberHomeEditState(activeDevice?.id)

    LaunchedEffect(editState.editing) {
        onEditingChange(editState.editing)
    }
    DisposableEffect(Unit) {
        onDispose { onEditingChange(false) }
    }

    val core = remember(context) { (context.applicationContext as? NectarlinkApplication)?.core }
    val emptyPcPlayers = remember { kotlinx.coroutines.flow.MutableStateFlow<List<app.nectarlink.android.media.PcMedia.Player>>(emptyList()) }
    val emptyPhonePlayers = remember {
        kotlinx.coroutines.flow.MutableStateFlow(app.nectarlink.android.media.PhoneMedia.Players(emptyList(), 0L))
    }
    val pcPlayers by (core?.pcMedia?.all ?: emptyPcPlayers).collectAsStateWithLifecycle()
    val phonePlayers by (core?.phoneMedia?.players ?: emptyPhonePlayers).collectAsStateWithLifecycle()
    val mediaEntries = remember(pcPlayers, phonePlayers, state.devices) {
        mediaEntries(pcPlayers, phonePlayers, state.devices.associate { it.id to it.deckState })
    }
    val soundOnPcId = if (mirrorSession.active && mirrorSession.soundOnly) mirrorSession.pcId else null
    val soundOnPcName = soundOnPcId?.let { state.nameOf(it) }
    val soundPcs = remember(deviceCards, soundOnPcId) {
        deviceCards
            .filter { !it.isAndroid && it.online }
            .map { PcSound(it.id, it.name, it.has("mirroring.sound_from_phone") || it.id == soundOnPcId) }
    }

    val undoLabel = stringResource(R.string.home_undo)
    val savedSnackbar = stringResource(R.string.home_saved_snackbar)
    val resetSnackbar = stringResource(R.string.home_reset_snackbar)
    val useAllPcsSnackbar = stringResource(R.string.home_use_all_pcs_snackbar)
    val useAllPeersSnackbar = stringResource(R.string.home_use_all_peers_snackbar)
    val setupHiddenSnackbar = stringResource(R.string.permissions_setup_hidden_snackbar)
    var setupHidden by remember(context) { mutableStateOf(HomeSetupPrompt.loadHidden(context)) }

    fun hideSetupCard(missing: Set<String>) {
        val previous = setupHidden
        val next = HomeSetupPrompt.hide(missing, previous)
        setupHidden = next
        HomeSetupPrompt.saveHidden(context, next)
        onShowUndoSnackbar(setupHiddenSnackbar, undoLabel) {
            setupHidden = previous
            HomeSetupPrompt.saveHidden(context, previous)
        }
    }

    fun enterEditMode() {
        val current = activeLayout ?: return
        editState.enterEdit(current)
    }

    fun finishEditMode() {
        HomeLayoutStore.markEditOpened(context)
        val revertTo = editState.exitEdit()
        val dev = activeDevice
        if (revertTo != null && dev != null) {
            val devId = dev.id
            val kind = activeKind
            onShowUndoSnackbar(savedSnackbar, undoLabel) {
                HomeLayoutStore.save(context, devId, kind, revertTo)
            }
        }
    }

    BackHandler(enabled = editState.editing) {
        finishEditMode()
    }

    // Scroll to newly added card once the Add cards sheet closes and pulse its border.
    LaunchedEffect(editState.flashCardId, editState.flashTick, editState.galleryOpen) {
        val cardId = editState.flashCardId ?: return@LaunchedEffect
        if (editState.galleryOpen) return@LaunchedEffect
        delay(60)
        val key = "home_card_$cardId"
        val visibleMatch = listState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == key }
        if (visibleMatch != null) {
            runCatching { listState.animateScrollToItem(visibleMatch.index) }
        } else {
            val total = listState.layoutInfo.totalItemsCount
            if (total > 0) {
                runCatching { listState.animateScrollToItem(total - 1) }
            }
        }
        delay(700)
        editState.clearFlash()
    }

    val guideIndices = remember { mutableMapOf<Any, Int>() }
    LaunchedEffect(highlightTarget) {
        val target = highlightTarget ?: return@LaunchedEffect
        pulsingTarget = target
    }
    LaunchedEffect(pulsingTarget) {
        val target = pulsingTarget ?: return@LaunchedEffect
        onHighlightConsumed()
        if (target == GuideHighlightTarget.HOME_CLIPBOARD_HISTORY && state.clipboardHistory.isEmpty() && state.clipboardHistoryEnabled) {
            showClipboardHistory = true
        } else if (target == GuideHighlightTarget.HOME_TIMELINE && state.timeline.isEmpty()) {
            showTimeline = true
        }
        delay(60)
        val targetKey = when (target) {
            GuideHighlightTarget.HOME_PAIR_PC -> if (state.devices.isEmpty()) "no_paired_pc_card" else "home_header"
            GuideHighlightTarget.HOME_PC_CARD -> if (activeDevice != null) "home_card_${HomeCardIds.PC}" else "no_paired_pc_card"
            GuideHighlightTarget.HOME_PC_AUDIO -> if (activeDevice != null) "home_card_${HomeCardIds.SOUND}" else "no_paired_pc_card"
            GuideHighlightTarget.HOME_SEND_QUEUE -> when {
                sendQueueCardItems(state.sendQueue).isEmpty() -> "home_header"
                activeDevice != null && activeLayout != null -> "home_card_${HomeCardIds.SEND_QUEUE}"
                else -> "send_queue"
            }
            GuideHighlightTarget.HOME_SETUP_PERMISSIONS -> "permissions_setup_card"
            GuideHighlightTarget.HOME_LOCALSEND -> "home_card_${HomeCardIds.LOCAL_SEND}"
            GuideHighlightTarget.HOME_CLIPBOARD_HISTORY -> "home_card_${HomeCardIds.CLIPBOARD}"
            GuideHighlightTarget.HOME_TIMELINE -> "home_card_${HomeCardIds.TIMELINE}"
            else -> "home_header"
        }
        guideIndices[targetKey]?.let { index ->
            if (index < listState.layoutInfo.totalItemsCount) listState.animateScrollToItem(index)
        }
        delay(2200)
        if (pulsingTarget == target) {
            pulsingTarget = null
        }
    }

    val sameKindDevices = remember(deviceCards, activeKind) {
        deviceCards.filter { (if (it.isAndroid) HomeDeviceKind.PEER else HomeDeviceKind.PC) == activeKind }
    }

    val persistLayout: (HomeLayout) -> Unit = { updated ->
        activeDevice?.let { dev ->
            HomeLayoutStore.save(context, dev.id, activeKind, updated)
        }
    }

    val handleReset: () -> Unit = {
        val dev = activeDevice
        if (dev != null) {
            val previous = HomeLayoutStore.reset(context, dev.id, activeKind)
            val resetNext = HomeLayoutRules.resetKeepingColumns(previous, activeKind)
            if (editState.editing) editState.syncCurrent(resetNext)
            val devId = dev.id
            val kind = activeKind
            onShowUndoSnackbar(resetSnackbar, undoLabel) {
                HomeLayoutStore.save(context, devId, kind, previous)
                if (editState.editing) editState.syncCurrent(previous)
            }
        }
    }

    val handleUseForAll: () -> Unit = {
        val current = activeLayout
        if (current != null && sameKindDevices.size >= 2) {
            val knownPairs = deviceCards.map { it.id to (if (it.isAndroid) HomeDeviceKind.PEER else HomeDeviceKind.PC) }
            val snap = HomeLayoutStore.useForAll(context, current, activeKind, sameKindDevices.map { it.id })
            val msg = if (activeKind == HomeDeviceKind.PC) useAllPcsSnackbar else useAllPeersSnackbar
            onShowUndoSnackbar(msg, undoLabel) {
                HomeLayoutStore.restore(context, snap, knownPairs)
            }
        }
    }

    // Clips waiting for a PC float above the dock rather than sit in the list, so nothing on
    // Home moves when one comes or goes (#1197). The list gets that much more room at its end.
    val pendingClips = remember(state.sendQueue) { pendingClipsNewestFirst(state.sendQueue) }
    val clipsPending = pendingClips.isNotEmpty() && !editState.editing
    val autoHidden = remember(activeLayout, mediaEntries.isNotEmpty(), state.localsendEnabled,
        state.clipboardHistoryEnabled, state.sendQueue, state.transfers.size) {
        activeLayout?.let { computeAutoHiddenIds(it, state, hasMedia = mediaEntries.isNotEmpty()) }.orEmpty()
    }
    var clipNoticeHeight by remember { mutableStateOf(0.dp) }
    val density = androidx.compose.ui.platform.LocalDensity.current

    Box(modifier = modifier) {
        val homeItems: LazyListScope.() -> Unit = {
            item(key = "home_header", contentType = "header") {
                if (editState.editing && activeDevice != null) {
                    HomeEditBar(
                        deviceName = activeDevice.name,
                        deviceKind = activeKind,
                        sameKindCount = sameKindDevices.size,
                        canUndo = editState.canUndo,
                        canRedo = editState.canRedo,
                        onUndo = { editState.undo(persistLayout) },
                        onRedo = { editState.redo(persistLayout) },
                        onAddCards = { editState.galleryOpen = true },
                        onReset = handleReset,
                        onUseForAll = handleUseForAll,
                        onDone = ::finishEditMode,
                    )
                } else {
                    // What doesn't fit beside the title goes into More options (#1173).
                    HomeHeader(
                        canEdit = activeDevice != null,
                        reducedMotion = reducedMotion,
                        onOpenFeaturesGuide = onOpenFeaturesGuide,
                        onEdit = ::enterEditMode,
                        onRefresh = onRefresh,
                        onPairNew = onPairNew,
                    )
                }
            }

            if (!editState.editing && deviceCards.size > 1) {
                item(key = "home_device_chips", contentType = "device_chips") {
                    DeviceChips(
                        devices = deviceCards,
                        selectedId = activeDevice?.id,
                        onSelect = onSelectDevice,
                    )
                }
            }

            if (!editState.editing) {
                homeStatusStack(
                    state = state,
                    proximityAsks = proximityAsks,
                    mirrorSession = mirrorSession,
                    webcamSession = webcamSession,
                    recorderSession = recorderSession,
                    micStreamingTo = micStreamingTo,
                    pulsingTarget = pulsingTarget,
                    onOpenFeaturesGuide = onOpenFeaturesGuide,
                    onOpenWalkthrough = onOpenWalkthrough,
                    onPairNew = onPairNew,
                    onStopRinging = onStopRinging,
                    onStopMirror = onStopMirror,
                    onOpenWebcam = onOpenWebcam,
                    onStopWebcam = onStopWebcam,
                    onOpenRecorder = onOpenRecorder,
                    onStopRecorder = onStopRecorder,
                    onStopMic = onStopMic,
                    onStopKeyboardFromPc = onStopKeyboardFromPc,
                    onAcceptWebcamRequest = onAcceptWebcamRequest,
                    onDismissWebcamRequest = onDismissWebcamRequest,
                    onDeclineMicRequest = onDeclineMicRequest,
                    onAllowStorage = onAllowStorage,
                    onDismissStorageRequest = onDismissStorageRequest,
                )
            }

            // Setup prompts and notices: under the device card and the controls after it. The
            // send queue and transfers are cards of Home's own when it has them.
            val liveCardsOnHome = activeDevice != null && activeLayout != null
            val setupStack: (androidx.compose.foundation.lazy.LazyListScope.() -> Unit)? = if (editState.editing) {
                null
            } else {
                {
                    homeSetupStack(
                        state = state,
                        liveCardsOnHome = liveCardsOnHome,
                        appsShared = appsShared,
                        setupHidden = setupHidden,
                        crashCard = crashCard,
                        updater = updater,
                        showWhatsNewGuideBanner = showWhatsNewGuideBanner,
                        showHiveInvite = showHiveInvite,
                        communityInviteVisible = communityInviteVisible,
                        backgroundServiceEnabled = backgroundServiceEnabled,
                        pulsingTarget = pulsingTarget,
                        onDismissWhatsNewGuide = onDismissWhatsNewGuide,
                        onOpenFeaturesGuide = onOpenFeaturesGuide,
                        onTryHive = onTryHive,
                        onDismissHiveInvite = onDismissHiveInvite,
                        onJoinDiscord = onJoinDiscord,
                        onDismissCommunityInvite = onDismissCommunityInvite,
                        onTurnOnBackgroundService = onTurnOnBackgroundService,
                        onAccessChanged = onAccessChanged,
                        onHideSetup = ::hideSetupCard,
                        onCancelQueueItem = onCancelQueueItem,
                        onCancelAllQueueItems = onCancelAllQueueItems,
                        onRetryQueueItem = onRetryQueueItem,
                        onClearFinishedQueueItems = onClearFinishedQueueItems,
                        onAcceptTransfer = onAcceptTransfer,
                        onCancelTransfer = onCancelTransfer,
                        onPauseTransfer = onPauseTransfer,
                        onResumeTransfer = onResumeTransfer,
                        onClearFinishedTransfers = onClearFinishedTransfers,
                    )
                }
            }

            if (activeDevice != null && activeLayout != null) {
                val effectiveAutoHidden = if (editState.editing) emptySet() else autoHidden
                homeCardsList(
                    device = activeDevice,
                    kind = activeKind,
                    layout = activeLayout,
                    autoHiddenIds = autoHidden,
                    state = state,
                    editing = editState.editing,
                    reducedMotion = reducedMotion,
                    mediaEntries = mediaEntries,
                    soundPcs = soundPcs,
                    soundOnPcId = soundOnPcId,
                    soundOnPcName = soundOnPcName,
                    mirrorSession = mirrorSession,
                    micStreamingTo = micStreamingTo,
                    pulsingTarget = pulsingTarget,
                    flashCardId = editState.flashCardId,
                    flashTick = editState.flashTick,
                    onMoveCard = { cardId, delta ->
                        val next = HomeLayoutRules.moveStep(activeLayout, cardId, delta, visibleLanes = 1, autoHiddenIds = effectiveAutoHidden)
                        editState.commitEdit(next, persistLayout)
                    },
                    onResizeCard = { cardId, size ->
                        val next = HomeLayoutRules.applySize(activeLayout, cardId, size, activeKind)
                        editState.commitEdit(next, persistLayout)
                    },
                    onToggleFold = { cardId ->
                        val entry = activeLayout.cards.firstOrNull { it.id == cardId }
                        if (entry != null) {
                            val next = HomeLayoutRules.setFolded(activeLayout, cardId, !entry.folded)
                            persistLayout(next)
                        }
                    },
                    onToggleAutoHide = { cardId ->
                        val entry = activeLayout.cards.firstOrNull { it.id == cardId }
                        if (entry != null) {
                            val next = HomeLayoutRules.setAutoHide(activeLayout, cardId, !entry.autoHide, activeKind)
                            editState.commitEdit(next, persistLayout)
                        }
                    },
                    onChooseItems = { cardId ->
                        editState.chooseCardId = cardId
                    },
                    onHideCard = { cardId ->
                        val previous = activeLayout
                        val next = HomeLayoutRules.hideCard(activeLayout, cardId, activeKind)
                        if (editState.editing) {
                            editState.commitEdit(next, persistLayout)
                        } else {
                            persistLayout(next)
                            val cardTitle = resources.getString(homeCardTitleRes(cardId))
                            val hiddenMsg = resources.getString(R.string.home_card_hidden_snackbar, cardTitle)
                            val devId = activeDevice.id
                            val kind = activeKind
                            onShowUndoSnackbar(hiddenMsg, undoLabel) {
                                HomeLayoutStore.save(context, devId, kind, previous)
                            }
                        }
                    },
                    onEnterEdit = ::enterEditMode,
                    onOpenAddCards = { editState.galleryOpen = true },
                    onResetLayout = handleReset,
                    onWake = onWake,
                    onSetReconnect = onSetReconnect,
                    onRemote = onRemote,
                    onDeck = onDeck,
                    onDesk = onDesk,
                    onWebcam = onWebcam,
                    onSendFiles = onSendFiles,
                    onSendFolder = onSendFolder,
                    onBrowsePcFiles = { browseFilesPcId = it },
                    onChat = onChat,
                    onSetPcAudio = onSetPcAudio,
                    onPhoneSoundOnPc = onPhoneSoundOnPc,
                    onStopSound = onStopMirror,
                    onToggleMic = { on -> if (on) onStartMic(activeDevice.id) else onStopMic() },
                    onSetPcRadio = onSetPcRadio,
                    onRecord = onRecord,
                    onRing = onRing,
                    onUnlock = onUnlock,
                    onPower = onPower,
                    onHibernate = onHibernate,
                    onShutdown = onShutdown,
                    onRestart = onRestart,
                    onScreenOff = onScreenOff,
                    onRefreshLocalSend = onRefreshLocalSend,
                    onOpenClipboardHistory = { showClipboardHistory = true },
                    onOpenTimeline = { showTimeline = true },
                    onPcMediaCommand = { pc, player, action, position ->
                        if (core != null) {
                            if (action == app.nectarlink.core.MediaAction.SEEK && position != null) {
                                core.pcMedia.seek(pc, player, position.toLong())
                            } else {
                                core.pcMedia.command(pc, player, action)
                            }
                        }
                    },
                    onPhoneMediaCommand = { player, action, position ->
                        core?.phoneMedia?.control(player, action, position)
                    },
                    onPickPcOutput = { pc, output ->
                        core?.setPcAudioOutput(pc, output)
                    },
                    onCancelQueueItem = onCancelQueueItem,
                    onCancelAllQueueItems = onCancelAllQueueItems,
                    onRetryQueueItem = onRetryQueueItem,
                    onClearFinishedQueueItems = onClearFinishedQueueItems,
                    onAcceptTransfer = onAcceptTransfer,
                    onCancelTransfer = onCancelTransfer,
                    onPauseTransfer = onPauseTransfer,
                    onResumeTransfer = onResumeTransfer,
                    onClearFinishedTransfers = onClearFinishedTransfers,
                    afterLeadCards = setupStack,
                )
            } else {
                setupStack?.invoke(this)
                if (state.localsendEnabled) {
                    item(key = "home_card_${HomeCardIds.LOCAL_SEND}", contentType = "localsend") {
                        Surface(
                            shape = MaterialTheme.shapes.extraLarge,
                            color = MaterialTheme.colorScheme.surfaceContainer,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                    Text(
                                        stringResource(R.string.localsend_card_title),
                                        style = MaterialTheme.typography.titleMedium,
                                        modifier = Modifier.weight(1f),
                                    )
                                    IconButton(onClick = onRefreshLocalSend, modifier = Modifier.size(32.dp)) {
                                        Icon(
                                            painterResource(NectarIcons.Refresh),
                                            contentDescription = stringResource(R.string.action_refresh),
                                            modifier = Modifier.size(NectarIconSize.Md),
                                        )
                                    }
                                }
                                LocalSendCardBody(peers = state.localsendPeers, onSendFiles = onSendFiles)
                            }
                        }
                    }
                }
            }
        }
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(
                start = 16.dp,
                top = 16.dp,
                end = 16.dp,
                bottom = when {
                    editState.editing -> 32.dp
                    clipsPending -> 104.dp + clipNoticeHeight
                    else -> 104.dp
                },
            ),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (pulsingTarget == null) {
                homeItems()
            } else {
                guideIndices.clear()
                homeItems(GuideItems(this, guideIndices))
            }
        }
        PendingClipNoticeHost(
            clips = pendingClips,
            visible = clipsPending && !snackbarShowing,
            showPeerName = state.devices.size > 1,
            reducedMotion = reducedMotion,
            onResend = onRetryQueueItem,
            onDismiss = onCancelQueueItem,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(start = 16.dp, end = 16.dp, bottom = bottomInset + 8.dp)
                // Kept while it's hidden behind a snackbar, so the list's end doesn't jump.
                .onSizeChanged { if (it.height > 0) clipNoticeHeight = with(density) { it.height.toDp() } + 8.dp },
        )
    }

    if (editState.galleryOpen && activeDevice != null && activeLayout != null) {
        HomeGallerySheet(
            layout = activeLayout,
            kind = activeKind,
            state = state,
            newCardIds = newCardIds,
            onAddCard = { cardId ->
                val next = HomeLayoutRules.showCard(activeLayout, cardId, activeKind, visibleLanes = 1)
                editState.commitEdit(next, persistLayout)
                editState.triggerFlash(cardId)
            },
            onHideCard = { cardId ->
                val next = HomeLayoutRules.hideCard(activeLayout, cardId, activeKind)
                editState.commitEdit(next, persistLayout)
            },
            onMoveCard = { cardId, delta ->
                val next = HomeLayoutRules.moveStep(activeLayout, cardId, delta, visibleLanes = 1)
                editState.commitEdit(next, persistLayout)
            },
            onDismiss = { editState.galleryOpen = false },
        )
    }

    val chooseId = editState.chooseCardId
    if (chooseId != null && activeDevice != null && activeLayout != null) {
        val chooseSpec = HomeLayoutRules.specFor(activeKind, chooseId)
        val chooseEntry = activeLayout.cards.firstOrNull { it.id == chooseId }
        if (chooseSpec != null && chooseSpec.defaultItems.isNotEmpty() && chooseEntry != null) {
            HomeChooseSheet(
                cardId = chooseId,
                spec = chooseSpec,
                activeItems = chooseEntry.items.orEmpty(),
                onUpdateItems = { items ->
                    val next = HomeLayoutRules.setItems(activeLayout, chooseId, items, activeKind)
                    editState.commitEdit(next, persistLayout)
                },
                onDismiss = { editState.chooseCardId = null },
                blockOf = if (chooseId == HomeCardIds.SYSTEM_POWER) {
                    { itemId: String -> systemPowerItemBlock(activeDevice, itemId) }
                } else {
                    { _: String -> null }
                },
            )
        } else {
            editState.chooseCardId = null
        }
    }

    val browseDevice = browseFilesPcId?.let { state.device(it) }
    if (browseDevice != null) {
        PcFilesSheet(
            device = browseDevice,
            onListFiles = { path, onResult -> onListPcFiles(browseDevice.id, path, onResult) },
            onDownloadFile = { remotePath, fileName, onSaved ->
                onDownloadPcFile(browseDevice.id, remotePath, fileName, onSaved)
            },
            onDismiss = { browseFilesPcId = null },
        )
    }

    if (showClipboardHistory && state.clipboardHistoryEnabled) {
        ClipboardHistoryDialog(
            entries = state.clipboardHistory,
            onCopy = onCopyClipboardHistory,
            onSaveImage = onSaveClipboardHistoryImage,
            onPin = onPinClipboardHistory,
            onDelete = onDeleteClipboardHistory,
            onClearAll = onClearClipboardHistory,
            loadImage = loadClipboardHistoryImage,
            onDismiss = { showClipboardHistory = false },
        )
    }

    if (showTimeline) {
        TimelineDialog(
            state = state,
            queryPage = queryTimelinePage,
            onCopyClip = onCopyClipboardHistory,
            onSaveClipImage = onSaveClipboardHistoryImage,
            onResend = onResendTimelineEntry,
            onDelete = onDeleteTimelineEntry,
            onClearAll = onClearTimeline,
            loadClipImage = loadClipboardHistoryImage,
            onOpenChat = { id ->
                showTimeline = false
                onChat(id)
            },
            onDismiss = { showTimeline = false },
        )
    }
}

