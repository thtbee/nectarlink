// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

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
import androidx.compose.ui.draw.clip
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import androidx.compose.runtime.LaunchedEffect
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
 *
 * What it shows comes in [ui] (selected from the core's state, changing at a human pace)
 * and [live] (transfer and send progress and the recording clock, read only by the cards
 * that show them); what it does goes through [actions] (HomeContract.kt).
 */
@Composable
fun HomeScreen(
    ui: HomeUiState,
    live: HomeLiveState,
    actions: HomeActions,
    modifier: Modifier = Modifier,
    sessions: HomeSessions = HomeSessions(),
    notices: HomeNotices = HomeNotices(),
    slots: HomeSlots = HomeSlots(),
    highlightTarget: GuideHighlightTarget? = null,
    /** How much of the bottom the floating dock covers: the clip notice sits above it. */
    bottomInset: androidx.compose.ui.unit.Dp = 0.dp,
    /** A snackbar is up where the clip notice floats: the notice waits for it to go. */
    snackbarShowing: Boolean = false,
    /** Persisted device ID chosen on Home, if any (#1469). */
    selectedDeviceId: String? = null,
) {
    val host = actions.host
    val mirrorSession = sessions.mirror
    val devices = ui.devices.devices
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
    val communityInviteVisible = notices.showCommunityInvite && !notices.showWhatsNewGuideBanner && !notices.showHiveInvite
    // Keep a screen of cards composed on each side, so scrolling back does not rebuild them.
    @OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
    val listState = androidx.compose.foundation.lazy.rememberLazyListState(
        cacheWindow = androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow(aheadFraction = 1f, behindFraction = 1f),
    )
    val reducedMotion = LocalReducedMotion.current
    val isGlass = LocalGlassTheme.current
    // "Allow once?" while this phone can't tell if it's near the PC asking (#862).
    val proximityAsks by app.nectarlink.android.proximity.ProximityPrompts.asks.collectAsStateWithLifecycle()

    val deviceCards = remember(devices, ui.devices.connectedOrder) {
        homeDeviceCards(devices, ui.devices.connectedOrder)
    }
    val activeDevice = remember(deviceCards, selectedDeviceId) {
        resolveHomeDevice(deviceCards, selectedDeviceId)
    }
    LaunchedEffect(deviceCards, selectedDeviceId) {
        val reconciled = reconcileSelectedHomeDeviceId(selectedDeviceId, deviceCards)
        if (reconciled != null && reconciled != selectedDeviceId) {
            host.onSelectDevice(reconciled)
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
        host.onEditingChange(editState.editing)
    }
    DisposableEffect(Unit) {
        onDispose { host.onEditingChange(false) }
    }

    val core = remember(context) { (context.applicationContext as? NectarlinkApplication)?.core }
    val emptyPcPlayers = remember { kotlinx.coroutines.flow.MutableStateFlow<List<app.nectarlink.android.media.PcMedia.Player>>(emptyList()) }
    val emptyPhonePlayers = remember {
        kotlinx.coroutines.flow.MutableStateFlow(app.nectarlink.android.media.PhoneMedia.Players(emptyList(), 0L))
    }
    val pcPlayers by (core?.pcMedia?.all ?: emptyPcPlayers).collectAsStateWithLifecycle()
    val phonePlayers by (core?.phoneMedia?.players ?: emptyPhonePlayers).collectAsStateWithLifecycle()
    val mediaEntries = remember(pcPlayers, phonePlayers, devices) {
        mediaEntries(pcPlayers, phonePlayers, devices.associate { it.id to it.deckState })
    }
    val soundOnPcId = if (mirrorSession.active && mirrorSession.soundOnly) mirrorSession.pcId else null
    val soundOnPcName = soundOnPcId?.let { ui.devices.nameOf(it) }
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
        host.onShowUndoSnackbar(setupHiddenSnackbar, undoLabel) {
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
            host.onShowUndoSnackbar(savedSnackbar, undoLabel) {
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
        host.onHighlightConsumed()
        if (target == GuideHighlightTarget.HOME_CLIPBOARD_HISTORY && ui.clipboard.history.isEmpty() && ui.clipboard.enabled) {
            showClipboardHistory = true
        } else if (target == GuideHighlightTarget.HOME_TIMELINE && ui.timeline.entries.isEmpty()) {
            showTimeline = true
        }
        delay(60)
        val targetKey = when (target) {
            GuideHighlightTarget.HOME_PAIR_PC -> if (devices.isEmpty()) "no_paired_pc_card" else "home_header"
            GuideHighlightTarget.HOME_PC_CARD -> if (activeDevice != null) "home_card_${HomeCardIds.PC}" else "no_paired_pc_card"
            GuideHighlightTarget.HOME_PC_AUDIO -> if (activeDevice != null) "home_card_${HomeCardIds.SOUND}" else "no_paired_pc_card"
            GuideHighlightTarget.HOME_SEND_QUEUE -> when {
                ui.queue.cardCount == 0 -> "home_header"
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
            host.onShowUndoSnackbar(resetSnackbar, undoLabel) {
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
            host.onShowUndoSnackbar(msg, undoLabel) {
                HomeLayoutStore.restore(context, snap, knownPairs)
            }
        }
    }

    // Clips waiting for a PC float above the dock rather than sit in the list, so nothing on
    // Home moves when one comes or goes (#1197). The list gets that much more room at its end.
    val pendingClips = ui.queue.pendingClips
    val clipsPending = pendingClips.isNotEmpty() && !editState.editing
    val autoHidden = remember(activeLayout, mediaEntries.isNotEmpty(), ui.localSend.enabled,
        ui.clipboard.enabled, ui.queue.cardCount, ui.transferCount) {
        activeLayout?.let { computeAutoHiddenIds(it, ui, hasMedia = mediaEntries.isNotEmpty()) }.orEmpty()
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
                        onOpenFeaturesGuide = actions.open.onOpenFeaturesGuide,
                        onEdit = ::enterEditMode,
                        onRefresh = host.onRefresh,
                        onPairNew = actions.open.onPairNew,
                    )
                }
            }

            if (!editState.editing && deviceCards.size > 1) {
                item(key = "home_device_chips", contentType = "device_chips") {
                    DeviceChips(
                        devices = deviceCards,
                        selectedId = activeDevice?.id,
                        onSelect = host.onSelectDevice,
                    )
                }
            }

            if (!editState.editing) {
                homeStatusStack(
                    ui = ui,
                    live = live,
                    proximityAsks = proximityAsks,
                    mirrorSession = mirrorSession,
                    webcamSession = sessions.webcam,
                    recorderActive = sessions.recorderActive,
                    micStreamingTo = sessions.micStreamingTo,
                    pulsingTarget = pulsingTarget,
                    onOpenFeaturesGuide = actions.open.onOpenFeaturesGuide,
                    onOpenWalkthrough = actions.open.onOpenWalkthrough,
                    onPairNew = actions.open.onPairNew,
                    onStopRinging = actions.devices.onStopRinging,
                    onStopMirror = actions.sessions.onStopMirror,
                    onOpenWebcam = actions.sessions.onOpenWebcam,
                    onStopWebcam = actions.sessions.onStopWebcam,
                    onOpenRecorder = actions.sessions.onOpenRecorder,
                    onStopRecorder = actions.sessions.onStopRecorder,
                    onStopMic = actions.sessions.onStopMic,
                    onStopKeyboardFromPc = actions.devices.onStopKeyboardFromPc,
                    onAcceptWebcamRequest = actions.sessions.onAcceptWebcamRequest,
                    onDismissWebcamRequest = actions.sessions.onDismissWebcamRequest,
                    onDeclineMicRequest = actions.sessions.onDeclineMicRequest,
                    onAllowStorage = actions.sessions.onAllowStorage,
                    onDismissStorageRequest = actions.sessions.onDismissStorageRequest,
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
                        ui = ui,
                        live = live,
                        liveCardsOnHome = liveCardsOnHome,
                        appsShared = appsShared,
                        setupHidden = setupHidden,
                        crashCard = slots.crashCard,
                        updateCard = slots.updateCard,
                        showWhatsNewGuideBanner = notices.showWhatsNewGuideBanner,
                        showHiveInvite = notices.showHiveInvite,
                        communityInviteVisible = communityInviteVisible,
                        backgroundServiceEnabled = notices.backgroundServiceEnabled,
                        pulsingTarget = pulsingTarget,
                        onDismissWhatsNewGuide = actions.notices.onDismissWhatsNewGuide,
                        onOpenFeaturesGuide = actions.open.onOpenFeaturesGuide,
                        onTryHive = actions.notices.onTryHive,
                        onDismissHiveInvite = actions.notices.onDismissHiveInvite,
                        onJoinDiscord = actions.notices.onJoinDiscord,
                        onDismissCommunityInvite = actions.notices.onDismissCommunityInvite,
                        onTurnOnBackgroundService = actions.notices.onTurnOnBackgroundService,
                        onAccessChanged = host.onAccessChanged,
                        onHideSetup = ::hideSetupCard,
                        onCancelQueueItem = actions.transfers.onCancelQueueItem,
                        onCancelAllQueueItems = actions.transfers.onCancelAllQueueItems,
                        onRetryQueueItem = actions.transfers.onRetryQueueItem,
                        onClearFinishedQueueItems = actions.transfers.onClearFinishedQueueItems,
                        onAcceptTransfer = actions.transfers.onAcceptTransfer,
                        onCancelTransfer = actions.transfers.onCancelTransfer,
                        onPauseTransfer = actions.transfers.onPauseTransfer,
                        onResumeTransfer = actions.transfers.onResumeTransfer,
                        onClearFinishedTransfers = actions.transfers.onClearFinishedTransfers,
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
                    ui = ui,
                    live = live,
                    editing = editState.editing,
                    reducedMotion = reducedMotion,
                    mediaEntries = mediaEntries,
                    soundPcs = soundPcs,
                    soundOnPcId = soundOnPcId,
                    soundOnPcName = soundOnPcName,
                    mirrorSession = mirrorSession,
                    micStreamingTo = sessions.micStreamingTo,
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
                            host.onShowUndoSnackbar(hiddenMsg, undoLabel) {
                                HomeLayoutStore.save(context, devId, kind, previous)
                            }
                        }
                    },
                    onEnterEdit = ::enterEditMode,
                    onOpenAddCards = { editState.galleryOpen = true },
                    onResetLayout = handleReset,
                    onWake = actions.devices.onWake,
                    onSetReconnect = actions.devices.onSetReconnect,
                    onRemote = actions.open.onRemote,
                    onDeck = actions.open.onDeck,
                    onDesk = actions.open.onDesk,
                    onWebcam = actions.open.onWebcam,
                    onSendFiles = actions.files.onSendFiles,
                    onSendFolder = actions.files.onSendFolder,
                    onBrowsePcFiles = { browseFilesPcId = it },
                    onChat = actions.open.onChat,
                    onSetPcAudio = actions.devices.onSetPcAudio,
                    onPhoneSoundOnPc = actions.devices.onPhoneSoundOnPc,
                    onStopSound = actions.sessions.onStopMirror,
                    onToggleMic = { on -> if (on) actions.sessions.onStartMic(activeDevice.id) else actions.sessions.onStopMic() },
                    onSetPcRadio = actions.devices.onSetPcRadio,
                    onRecord = actions.open.onRecord,
                    onRing = actions.devices.onRing,
                    onUnlock = actions.devices.onUnlock,
                    onPower = actions.devices.onPower,
                    onHibernate = actions.devices.onHibernate,
                    onShutdown = actions.devices.onShutdown,
                    onRestart = actions.devices.onRestart,
                    onScreenOff = actions.devices.onScreenOff,
                    onRefreshLocalSend = actions.files.onRefreshLocalSend,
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
                    onCancelQueueItem = actions.transfers.onCancelQueueItem,
                    onCancelAllQueueItems = actions.transfers.onCancelAllQueueItems,
                    onRetryQueueItem = actions.transfers.onRetryQueueItem,
                    onClearFinishedQueueItems = actions.transfers.onClearFinishedQueueItems,
                    onAcceptTransfer = actions.transfers.onAcceptTransfer,
                    onCancelTransfer = actions.transfers.onCancelTransfer,
                    onPauseTransfer = actions.transfers.onPauseTransfer,
                    onResumeTransfer = actions.transfers.onResumeTransfer,
                    onClearFinishedTransfers = actions.transfers.onClearFinishedTransfers,
                    afterLeadCards = setupStack,
                )
            } else {
                setupStack?.invoke(this)
                if (ui.localSend.enabled) {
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
                                    IconButton(onClick = actions.files.onRefreshLocalSend, modifier = Modifier.size(32.dp)) {
                                        Icon(
                                            painterResource(NectarIcons.Refresh),
                                            contentDescription = stringResource(R.string.action_refresh),
                                            modifier = Modifier.size(NectarIconSize.Md),
                                        )
                                    }
                                }
                                LocalSendCardBody(peers = ui.localSend.peers, onSendFiles = actions.files.onSendFiles)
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
            showPeerName = devices.size > 1,
            reducedMotion = reducedMotion,
            onResend = actions.transfers.onRetryQueueItem,
            onDismiss = actions.transfers.onCancelQueueItem,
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
            localSendEnabled = ui.localSend.enabled,
            clipboardHistoryEnabled = ui.clipboard.enabled,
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

    val browseDevice = browseFilesPcId?.let { ui.devices.device(it) }
    if (browseDevice != null) {
        PcFilesSheet(
            device = browseDevice,
            onListFiles = { path, onResult -> actions.files.onListPcFiles(browseDevice.id, path, onResult) },
            onDownloadFile = { remotePath, fileName, onSaved ->
                actions.files.onDownloadPcFile(browseDevice.id, remotePath, fileName, onSaved)
            },
            onDismiss = { browseFilesPcId = null },
        )
    }

    if (showClipboardHistory && ui.clipboard.enabled) {
        ClipboardHistoryDialog(
            entries = ui.clipboard.history,
            onCopy = actions.clipboard.onCopy,
            onSaveImage = actions.clipboard.onSaveImage,
            onPin = actions.clipboard.onPin,
            onDelete = actions.clipboard.onDelete,
            onClearAll = actions.clipboard.onClear,
            loadImage = actions.clipboard.loadImage,
            onDismiss = { showClipboardHistory = false },
        )
    }

    if (showTimeline) {
        TimelineDialog(
            timeline = ui.timeline,
            devices = devices,
            queryPage = actions.timeline.queryPage,
            onCopyClip = actions.clipboard.onCopy,
            onSaveClipImage = actions.clipboard.onSaveImage,
            onResend = actions.timeline.onResend,
            onDelete = actions.timeline.onDelete,
            onClearAll = actions.timeline.onClear,
            loadClipImage = actions.clipboard.loadImage,
            onOpenChat = { id ->
                showTimeline = false
                actions.open.onChat(id)
            },
            onDismiss = { showTimeline = false },
        )
    }
}

