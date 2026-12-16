// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.graphics.BitmapFactory
import android.net.Uri
import android.text.format.DateUtils
import android.text.format.Formatter
import android.util.LruCache
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.LocalLinks
import app.nectarlink.android.core.PcFolder
import app.nectarlink.android.core.PcFtpResult
import app.nectarlink.android.core.LocalNetwork
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.core.isClipboard
import app.nectarlink.android.core.isFinished
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.files.transferTitle
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.mirror.MirrorSession
import app.nectarlink.android.mirror.PcSoundVolume
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.recorder.RecorderSession
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.rememberNotificationRequest
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.launchDisclosed
import app.nectarlink.android.ui.theme.HIVE_AMOLED_HERO
import app.nectarlink.android.ui.theme.LocalHiveAmoled
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.bentoWell
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import app.nectarlink.android.update.AppUpdater
import app.nectarlink.android.update.UpdateCard
import app.nectarlink.android.webcam.WebcamSession
import android.app.DownloadManager
import android.content.Intent
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.runtime.LaunchedEffect
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.android.core.formatQueueItemTitle
import app.nectarlink.core.AudioOutputDevice
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.DeckState
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.Link
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.RemoteStorageEntry
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelinePage
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import java.io.File
import java.text.DateFormat
import java.util.Calendar
import java.util.Date
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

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
    onGetPcFtpInfo: (pcId: String, onResult: (PcFtpResult) -> Unit) -> Unit = { _, onResult ->
        onResult(PcFtpResult(problem = R.string.pc_ftp_not_enabled))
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
            onGetFtpInfo = { onResult -> onGetPcFtpInfo(browseDevice.id, onResult) },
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

@Composable
internal fun Modifier.guideHighlightRing(highlighted: Boolean): Modifier {
    if (!highlighted) return this
    val ringColor = MaterialTheme.colorScheme.primary
    return this.drawBehind {
        val strokePx = 2.5.dp.toPx()
        val cornerPx = 28.dp.toPx()
        drawRoundRect(
            color = ringColor,
            cornerRadius = androidx.compose.ui.geometry.CornerRadius(cornerPx, cornerPx),
            style = androidx.compose.ui.graphics.drawscope.Stroke(width = strokePx),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun WhatsNewFeaturesGuideCard(
    onOpenGuide: () -> Unit,
    onDismiss: () -> Unit,
) {
    val isGlass = LocalGlassTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 24.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.secondaryContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
            )
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = stringResource(R.string.home_whats_new_guide),
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        Text(
            text = stringResource(R.string.home_guide_card_body),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = onOpenGuide) {
                Text(stringResource(R.string.walkthrough_action_open_guide))
            }
            OutlinedButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_dismiss))
            }
        }
    }
}

/** "Try Hive, the new theme", with a small window onto the comb in Hive's own colors. */
/** Asks, now and then after an update, to come chat on the Discord server. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CommunityInviteCard(onJoin: () -> Unit, onDismiss: () -> Unit) {
    val isGlass = LocalGlassTheme.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 24.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
            )
            .padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        androidx.compose.foundation.layout.Box(
            modifier = Modifier
                .size(48.dp)
                .clip(androidx.compose.foundation.shape.CircleShape)
                .background(MaterialTheme.colorScheme.primaryContainer),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painterResource(NectarIcons.Chat),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onPrimaryContainer,
                modifier = Modifier.size(NectarIconSize.Lg),
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = stringResource(R.string.community_invite_title),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                // The Play build's Discord ask doesn't promise early builds (they're GitHub's).
                text = stringResource(if (BuildConfig.PLAY) R.string.community_invite_text_play else R.string.community_invite_text),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = onJoin) { Text(stringResource(R.string.community_invite_join)) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.community_invite_later)) }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun HiveInviteCard(onTry: () -> Unit, onDismiss: () -> Unit) {
    val isGlass = LocalGlassTheme.current
    val dark = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    val reduced = app.nectarlink.android.ui.theme.LocalReducedMotion.current
    val saving = app.nectarlink.android.ui.theme.rememberPowerSaver()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 24.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
            )
            .padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        androidx.compose.foundation.layout.Box(
            modifier = Modifier
                .size(56.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(if (dark) Color(0xFF121214) else Color(0xFFFFF8F3)),
            contentAlignment = Alignment.Center,
        ) {
            app.nectarlink.android.ui.theme.HiveComb(
                dark = dark,
                animate = !reduced && !saving,
                cellDp = 9f,
                origin = { androidx.compose.ui.geometry.Offset(it.width / 2f, it.height / 2f) },
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = stringResource(R.string.hive_invite_title),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = stringResource(R.string.hive_invite_text),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = onTry) { Text(stringResource(R.string.hive_invite_try)) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.hive_invite_dismiss)) }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NoPairedPcCard(
    onPairNew: () -> Unit,
    onOpenWalkthrough: () -> Unit,
    onOpenFeaturesGuide: () -> Unit,
    highlighted: Boolean = false,
) {
    val isGlass = LocalGlassTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .guideHighlightRing(highlighted)
            .liquidGlassCard(
                cornerRadius = 28.dp,
                isGlass = isGlass,
                baseColor = if (LocalHiveAmoled.current) HIVE_AMOLED_HERO else MaterialTheme.colorScheme.primaryContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(0.24f),
            )
            .padding(22.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(
            text = stringResource(R.string.home_no_pc_paired),
            style = MaterialTheme.typography.headlineSmall,
            color = MaterialTheme.colorScheme.onPrimaryContainer,
        )
        Text(
            text = stringResource(R.string.home_no_pc_body),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onPrimaryContainer,
        )
        Spacer(Modifier.height(4.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = onPairNew) {
                Text(stringResource(R.string.action_pair_new))
            }
            FilledTonalButton(onClick = onOpenWalkthrough) {
                Text(stringResource(R.string.guide_open_walkthrough))
            }
            OutlinedButton(onClick = onOpenFeaturesGuide) {
                Text(stringResource(R.string.guide_title))
            }
        }
    }
}

internal fun openAppDetailsSettings(context: android.content.Context) {
    runCatching {
        context.startActivity(
            Intent(
                android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

internal fun openDeveloperOptions(context: android.content.Context) {
    val devIntent = Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(devIntent) }.isFailure) {
        runCatching {
            context.startActivity(
                Intent(android.provider.Settings.ACTION_SETTINGS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LiveStreamingBanner(
    title: String,
    subtitle: String,
    primaryActionLabel: String,
    onPrimaryAction: () -> Unit,
    secondaryActionLabel: String? = null,
    onSecondaryAction: (() -> Unit)? = null,
    soundLevel: PcSoundVolume.Level? = null,
) {
    var volumeExpanded by rememberSaveable(soundLevel?.pcId) { mutableStateOf(true) }
    val foldedLevel = soundLevel?.takeUnless { volumeExpanded }
    val stopButton: @Composable () -> Unit = {
        Button(
            onClick = onPrimaryAction,
            colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.tertiary,
                contentColor = MaterialTheme.colorScheme.onTertiary,
            ),
        ) {
            Text(primaryActionLabel)
        }
    }
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.tertiaryContainer,
        contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(
                horizontal = if (foldedLevel == null) 20.dp else 14.dp,
                vertical = if (foldedLevel == null) 20.dp else 6.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val dotColor = MaterialTheme.colorScheme.tertiary
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Spacer(
                    modifier = Modifier
                        .size(10.dp)
                        .drawBehind { drawCircle(dotColor) },
                )
                if (foldedLevel != null) {
                    val level = stringResource(R.string.deck_volume_percent, foldedLevel.percent)
                    val volumeLabel = stringResource(R.string.pc_audio_volume)
                    Row(
                        modifier = Modifier.weight(1f).semantics(mergeDescendants = true) {
                            contentDescription = "$title, $volumeLabel $level"
                        },
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            stringResource(R.string.pc_audio_volume),
                            Modifier.weight(1f, fill = false),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Text(level, style = MaterialTheme.typography.labelLarge)
                    }
                    stopButton()
                } else {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.titleMedium,
                            color = MaterialTheme.colorScheme.onTertiaryContainer,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onTertiaryContainer.copy(alpha = 0.85f),
                        )
                    }
                }
                if (soundLevel != null) {
                    IconButton(
                        onClick = { volumeExpanded = !volumeExpanded },
                        // TalkBack says expanded or collapsed in its own words.
                        modifier = Modifier.semantics {
                            if (volumeExpanded) {
                                collapse { volumeExpanded = false; true }
                            } else {
                                expand { volumeExpanded = true; true }
                            }
                        },
                    ) {
                        Icon(
                            painter = painterResource(NectarIcons.ExpandMore),
                            contentDescription = stringResource(R.string.pc_audio_volume),
                            modifier = Modifier.size(NectarIconSize.Xs).graphicsLayer {
                                rotationZ = if (volumeExpanded) 180f else 0f
                            },
                        )
                    }
                }
            }
            if (foldedLevel == null) {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (soundLevel != null) {
                        Column(Modifier.weight(1f)) {
                            var draggingLevel by remember { mutableStateOf<Float?>(null) }
                            val shownLevel = draggingLevel ?: soundLevel.percent.toFloat()
                            val volumeLabel = stringResource(R.string.pc_audio_volume)
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(volumeLabel, Modifier.weight(1f), style = MaterialTheme.typography.labelMedium)
                                Text(
                                    stringResource(R.string.deck_volume_percent, shownLevel.roundToInt()),
                                    style = MaterialTheme.typography.labelMedium,
                                )
                            }
                            Slider(
                                value = shownLevel,
                                onValueChange = { draggingLevel = it },
                                onValueChangeFinished = {
                                    draggingLevel?.let { PcSoundVolume.setLevel(soundLevel.pcId, it.roundToInt()) }
                                    draggingLevel = null
                                },
                                valueRange = 0f..100f,
                                colors = SliderDefaults.colors(
                                    thumbColor = MaterialTheme.colorScheme.tertiary,
                                    activeTrackColor = MaterialTheme.colorScheme.tertiary,
                                    inactiveTrackColor = MaterialTheme.colorScheme.onTertiaryContainer.copy(alpha = 0.38f),
                                ),
                                modifier = Modifier.fillMaxWidth().semantics { contentDescription = volumeLabel },
                            )
                        }
                    }
                    stopButton()
                    if (secondaryActionLabel != null && onSecondaryAction != null) {
                        OutlinedButton(
                            onClick = onSecondaryAction,
                            colors = ButtonDefaults.outlinedButtonColors(
                                contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
                            ),
                            border = BorderStroke(
                                1.dp,
                                MaterialTheme.colorScheme.onTertiaryContainer.copy(alpha = 0.4f),
                            ),
                        ) {
                            Text(secondaryActionLabel)
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun PermissionsSetupCard(
    state: CoreState,
    missingCount: Int,
    onAccessChanged: () -> Unit,
    appsShared: Boolean = true,
    /** Hides the card until something new needs setting up ([HomeSetupPrompt]). */
    onHide: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val requestNotifications = rememberNotificationRequest {
        scope.launch {
            Disclosures.startingElevated(context)
            app.nectarlink.android.elevated.PairingNotification.show(context)
            if (!app.nectarlink.android.elevated.Elevated.start()) openDeveloperOptions(context)
        }
    }
    val isGlass = LocalGlassTheme.current
    var expanded by remember { mutableStateOf(false) }
    val hideLabel = stringResource(R.string.permissions_setup_hide)
    val reducedMotion = LocalReducedMotion.current
    val chevronRotation by animateFloatAsState(
        targetValue = if (expanded) 180f else 0f,
        animationSpec = tween(durationMillis = if (reducedMotion) 0 else 200),
        label = "PermissionsChevron",
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 28.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(),
            )
            // Same insets as Home's cards, so titles and right edges line up.
            .padding(horizontal = 18.dp, vertical = 14.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics {
                        customActions = listOf(
                            CustomAccessibilityAction(hideLabel) {
                                onHide()
                                true
                            },
                        )
                    },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                    Text(
                        text = stringResource(R.string.permissions_setup_title, missingCount),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = stringResource(R.string.permissions_setup_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Icon(
                    painter = painterResource(NectarIcons.ExpandMore),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier
                        .size(NectarIconSize.Xs)
                        .graphicsLayer { rotationZ = chevronRotation },
                )
            }
            // The cross sits where the other cards' chevrons do: on the card's inset edge.
            IconButton(
                onClick = onHide,
                modifier = Modifier
                    .padding(start = 4.dp)
                    .offset(x = 8.dp)
                    .size(32.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Close),
                    contentDescription = hideLabel,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(NectarIconSize.Xs),
                )
            }
        }
        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically(tween(if (reducedMotion) 0 else 220)) + fadeIn(tween(if (reducedMotion) 0 else 180)),
            exit = shrinkVertically(tween(if (reducedMotion) 0 else 180)) + fadeOut(tween(if (reducedMotion) 0 else 140)),
        ) {
            val smsLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            val callsLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            val contactsLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            val photosLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            Column(
                modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (!state.backgroundUnrestricted) {
                    val oemGuide = BackgroundAccess.oemGuideResId()?.let { stringResource(it) }
                    SetupCard(
                        title = stringResource(R.string.background_title),
                        text = stringResource(R.string.background_text),
                        guide = oemGuide,
                        secondaryLabel = stringResource(R.string.battery_open_oem_settings),
                        onSecondary = { BackgroundAccess.openOemSettings(context) },
                    ) {
                        runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
                    }
                }
                if (!state.notificationAccess) {
                    SetupCard(
                        stringResource(R.string.notifications_title),
                        stringResource(R.string.notifications_off),
                    ) {
                        Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } }
                    }
                }
                if (!state.hasElevatedCapability(app.nectarlink.services.client.NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)) {
                    SetupCard(
                        title = stringResource(R.string.home_background_clipboard_title),
                        text = stringResource(R.string.home_background_clipboard_body),
                        secondaryLabel = stringResource(R.string.elevated_open_developer),
                        onSecondary = {
                            Disclosures.before(context, Disclosures.Kind.Elevated) { openDeveloperOptions(context) }
                        },
                    ) {
                        Disclosures.before(context, Disclosures.Kind.Elevated) {
                            requestNotifications()
                        }
                    }
                }
                if (!state.inputAccess && !state.assistBlocked &&
                    !state.hasElevatedCapability(app.nectarlink.services.client.NectarlinkServiceContract.CAP_INPUT_INJECTION)
                ) {
                    SetupCard(
                        stringResource(R.string.control_title),
                        stringResource(R.string.control_off),
                    ) {
                        Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }
                    }
                }
                if (!state.smsAccess) {
                    SetupCard(
                        stringResource(R.string.sms_title),
                        stringResource(R.string.sms_off),
                    ) { smsLauncher.launchDisclosed(context, PhoneSms.permissions) }
                }
                if (!state.callAccess) {
                    SetupCard(
                        stringResource(R.string.calls_title),
                        stringResource(R.string.calls_off),
                    ) { callsLauncher.launchDisclosed(context, PhoneCalls.permissions) }
                }
                if (!state.contactsAccess) {
                    SetupCard(
                        stringResource(R.string.contacts_title),
                        stringResource(R.string.contacts_off),
                    ) { contactsLauncher.launchDisclosed(context, PhoneContacts.permissions) }
                }
                if (!state.photoAccess) {
                    SetupCard(
                        stringResource(R.string.photos_title),
                        stringResource(R.string.photos_off),
                    ) { photosLauncher.launchDisclosed(context, RecentPhotos.permissions) }
                }
                // Google Play build: the installed apps list goes to PCs once allowed.
                if (!appsShared) {
                    SetupCard(
                        stringResource(R.string.disclosure_apps_title),
                        stringResource(R.string.apps_share_off),
                    ) { Disclosures.shareApps(context) { onAccessChanged() } }
                }
            }
        }
    }
}

/** Something the phone needs before mirroring works, with the button that fixes it. */
@Composable
internal fun SetupCard(
    title: String,
    text: String,
    guide: String? = null,
    buttonLabel: String = stringResource(R.string.action_allow),
    secondaryLabel: String? = null,
    onSecondary: (() -> Unit)? = null,
    onAllow: () -> Unit,
) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.secondaryContainer) {
        Column(Modifier.fillMaxWidth().padding(20.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSecondaryContainer)
            Spacer(Modifier.height(4.dp))
            Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSecondaryContainer)
            if (!guide.isNullOrBlank()) {
                Spacer(Modifier.height(8.dp))
                Text(
                    guide,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
            }
            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = onAllow) { Text(buttonLabel) }
                if (secondaryLabel != null && onSecondary != null) {
                    OutlinedButton(onClick = onSecondary) { Text(secondaryLabel) }
                }
            }
        }
    }
}

@Composable
internal fun RingingBanner(from: String, onStop: () -> Unit) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.primary) {
        Row(Modifier.fillMaxWidth().padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (from.isEmpty()) stringResource(R.string.ringing_title_unknown) else stringResource(R.string.ringing_title, from),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onPrimary,
                modifier = Modifier.weight(1f),
            )
            FilledTonalButton(onClick = onStop) { Text(stringResource(R.string.action_stop_ringing)) }
        }
    }
}

@Composable
internal fun KeyboardBanner(from: String, onStop: () -> Unit) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.secondaryContainer) {
        Row(Modifier.fillMaxWidth().padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.keyboard_from_pc_banner, from),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(12.dp))
            Button(onClick = onStop) { Text(stringResource(R.string.keyboard_stop)) }
        }
    }
}

@Composable
internal fun PcAudioCardSection(
    pcId: String,
    pcName: String,
    deckState: DeckState?,
    ink: Color,
    onSetPcAudio: (volume: Int?, muted: Boolean?) -> Unit,
    micAvailable: Boolean = false,
    micOn: Boolean = false,
    onToggleMic: (Boolean) -> Unit = {},
) {
    if (deckState == null) return
    val context = LocalContext.current
    val cardColors = LocalHomeCardColors.current
    val fillInk = cardColors?.fillInk ?: ink
    val secondaryInk = if (cardColors?.exact == true) ink else ink.copy(alpha = 0.78f)
    val volumeInk = if (cardColors?.exact == true) ink else ink.copy(alpha = 0.85f)

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .bentoWell(
                cornerRadius = 20.dp,
                fillColor = fillInk.copy(alpha = 0.06f),
            )
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        var draggingVolume by remember { mutableStateOf<Float?>(null) }
        var lastSentVolume by remember { mutableStateOf(deckState.volume.toInt()) }
        if (draggingVolume == null) {
            lastSentVolume = deckState.volume.toInt()
        }
        var showOutputs by remember { mutableStateOf(false) }
        val shownVolume = draggingVolume?.roundToInt() ?: deckState.volume.toInt()
        val (streamingToPhone, hardwareOutputs, defaultOutput) = remember(deckState.outputDevices) {
            val streaming = deckState.outputDevices.any { it.id == "nectarlink:phone_speaker" }
            val hw = deckState.outputDevices.filterNot { it.id == "nectarlink:phone_speaker" }
            val def = hw.firstOrNull { it.isDefault } ?: hw.firstOrNull()
            Triple(streaming, hw, def)
        }
        val volumeLabel = stringResource(R.string.pc_audio_volume)

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .bentoWell(
                    cornerRadius = 16.dp,
                    fillColor = fillInk.copy(alpha = if (streamingToPhone) 0.14f else 0.06f),
                )
                .clickable(role = Role.Switch) {
                    onSetPcAudio(if (!streamingToPhone) 201 else 200, null)
                }
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.forSpeakerActive(streamingToPhone)),
                contentDescription = null,
                tint = ink.copy(alpha = 0.9f),
                modifier = Modifier.size(NectarIconSize.Md),
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = stringResource(R.string.pc_audio_use_phone_speaker),
                    style = MaterialTheme.typography.labelLarge,
                    color = ink,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(
                        if (streamingToPhone) {
                            R.string.pc_audio_use_phone_speaker_on
                        } else {
                            R.string.pc_audio_use_phone_speaker_sub
                        }
                    ),
                    style = MaterialTheme.typography.labelSmall,
                    color = secondaryInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Switch(
                checked = streamingToPhone,
                onCheckedChange = null,
            )
        }
        if (micAvailable) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .bentoWell(
                        cornerRadius = 16.dp,
                        fillColor = fillInk.copy(alpha = if (micOn) 0.14f else 0.06f),
                    )
                    .clickable(role = Role.Switch) { onToggleMic(!micOn) }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.forMic(active = micOn)),
                    contentDescription = null,
                    tint = ink.copy(alpha = 0.9f),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.pc_audio_use_phone_mic),
                        style = MaterialTheme.typography.labelLarge,
                        color = ink,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = stringResource(
                            if (micOn) R.string.pc_audio_use_phone_mic_on else R.string.pc_audio_use_phone_mic_sub,
                        ),
                        style = MaterialTheme.typography.labelSmall,
                        color = secondaryInk,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Switch(
                    checked = micOn,
                    onCheckedChange = null,
                )
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            IconButton(
                onClick = { onSetPcAudio(null, !deckState.muted) },
                modifier = Modifier.size(32.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.forMute(deckState.muted)),
                    contentDescription = stringResource(
                        if (deckState.muted) R.string.pc_audio_unmute else R.string.pc_audio_mute,
                    ),
                    tint = ink.copy(alpha = if (deckState.muted) 0.85f else 0.9f),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
            Slider(
                value = (draggingVolume ?: deckState.volume.toFloat()).coerceIn(0f, 100f),
                onValueChange = { v ->
                    draggingVolume = v
                    val rounded = v.roundToInt()
                    if (rounded != lastSentVolume) {
                        lastSentVolume = rounded
                        onSetPcAudio(rounded, null)
                    }
                },
                onValueChangeFinished = { draggingVolume = null },
                valueRange = 0f..100f,
                colors = SliderDefaults.colors(
                    thumbColor = ink,
                    activeTrackColor = ink,
                    inactiveTrackColor = ink.copy(alpha = 0.22f),
                ),
                modifier = Modifier
                    .weight(1f)
                    .height(32.dp)
                    .semantics { contentDescription = volumeLabel },
            )
            Text(
                text = if (deckState.muted) {
                    stringResource(R.string.pc_audio_muted)
                } else {
                    stringResource(R.string.deck_volume_percent, shownVolume)
                },
                style = MaterialTheme.typography.labelMedium,
                color = ink,
            )
        }
        if (defaultOutput != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { showOutputs = true }
                    .padding(start = 38.dp, end = 4.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = defaultOutput.name,
                    style = MaterialTheme.typography.labelSmall,
                    color = volumeInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (hardwareOutputs.size > 1) {
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = "${hardwareOutputs.size}",
                        style = MaterialTheme.typography.labelSmall,
                        color = volumeInk,
                    )
                }
            }
        }
        if (showOutputs && hardwareOutputs.isNotEmpty()) {
            PcAudioOutputsDialog(
                pcName = pcName,
                devices = hardwareOutputs,
                onPick = { output ->
                    (context.applicationContext as? NectarlinkApplication)?.core?.setPcAudioOutput(pcId, output)
                    showOutputs = false
                },
                onDismiss = { showOutputs = false },
            )
        }
    }
}

@Composable
internal fun PcAudioOutputsDialog(
    pcName: String,
    devices: List<AudioOutputDevice>,
    onPick: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = { Text(stringResource(R.string.pc_audio_outputs_title, pcName)) },
        text = {
            Column(
                verticalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier.verticalScroll(rememberScrollState()),
            ) {
                Text(
                    stringResource(R.string.pc_audio_outputs_hint, pcName),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                devices.forEach { out ->
                    Surface(
                        onClick = { if (!out.isDefault) onPick(out.id) },
                        shape = MaterialTheme.shapes.medium,
                        color = if (out.isDefault) {
                            MaterialTheme.colorScheme.secondaryContainer
                        } else {
                            MaterialTheme.colorScheme.surfaceContainerHigh
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = out.name,
                                style = MaterialTheme.typography.bodyMedium,
                                color = if (out.isDefault) {
                                    MaterialTheme.colorScheme.onSecondaryContainer
                                } else {
                                    MaterialTheme.colorScheme.onSurface
                                },
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            if (out.isDefault) {
                                Spacer(Modifier.width(8.dp))
                                Text(
                                    text = stringResource(R.string.pc_audio_default_badge),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.clipboard_history_done))
            }
        },
    )
}

@Composable
private fun ClipboardHistoryDialog(
    entries: List<ClipboardHistoryEntry>,
    onCopy: (String) -> Unit,
    onPin: (String, Boolean) -> Unit,
    onDelete: (String) -> Unit,
    onClearAll: () -> Unit,
    loadImage: suspend (String) -> ByteArray?,
    onDismiss: () -> Unit,
) {
    var query by remember { mutableStateOf("") }
    val trimmed = query.trim().lowercase()
    val filtered = remember(entries, trimmed) {
        if (trimmed.isEmpty()) {
            entries
        } else {
            entries.filter { entry ->
                entry.text.lowercase().contains(trimmed) ||
                    entry.deviceName.lowercase().contains(trimmed) ||
                    (entry.kind == ClipboardItemKind.IMAGE && "image".contains(trimmed))
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = {
            Column {
                Text(stringResource(R.string.clipboard_history_title))
                Spacer(Modifier.height(4.dp))
                Text(
                    stringResource(R.string.clipboard_history_subtitle),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (entries.isNotEmpty()) {
                    val searchLabel = stringResource(R.string.clipboard_history_search)
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it },
                        placeholder = { Text(searchLabel) },
                        singleLine = true,
                        modifier = Modifier
                            .fillMaxWidth()
                            .semantics { contentDescription = searchLabel },
                    )
                }
                when {
                    entries.isEmpty() -> Text(
                        stringResource(R.string.clipboard_history_empty),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    filtered.isEmpty() -> Text(
                        stringResource(R.string.clipboard_history_no_match, query.trim()),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    else -> LazyColumn(
                        modifier = Modifier.fillMaxWidth().heightIn(max = 360.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        items(filtered, key = { it.id }) { entry ->
                            ClipboardHistoryRow(
                                entry = entry,
                                onCopy = { onCopy(entry.id) },
                                onTogglePin = { onPin(entry.id, !entry.pinned) },
                                onDelete = { onDelete(entry.id) },
                                loadImage = loadImage,
                            )
                        }
                    }
                }
            }
        },
        dismissButton = {
            if (entries.isNotEmpty()) {
                TextButton(onClick = onClearAll) {
                    Text(stringResource(R.string.clipboard_history_clear))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.clipboard_history_done))
            }
        },
    )
}

@Composable
private fun ClipboardHistoryRow(
    entry: ClipboardHistoryEntry,
    onCopy: () -> Unit,
    onTogglePin: () -> Unit,
    onDelete: () -> Unit,
    loadImage: suspend (String) -> ByteArray?,
) {
    val direction = if (entry.incoming) {
        stringResource(R.string.clipboard_history_from, entry.deviceName)
    } else {
        stringResource(R.string.clipboard_history_sent_to, entry.deviceName)
    }
    val now = System.currentTimeMillis()
    val whenText = if (now - entry.timestamp * 1000L < DateUtils.MINUTE_IN_MILLIS) {
        stringResource(R.string.clipboard_history_just_now)
    } else {
        DateUtils.getRelativeTimeSpanString(entry.timestamp * 1000L, now, DateUtils.MINUTE_IN_MILLIS).toString()
    }
    val header = if (entry.pinned) {
        stringResource(R.string.clipboard_history_meta_pinned, direction, whenText)
    } else {
        stringResource(R.string.clipboard_history_meta, direction, whenText)
    }
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                header,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            when (entry.kind) {
                ClipboardItemKind.TEXT -> Text(
                    entry.text,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 4,
                    overflow = TextOverflow.Ellipsis,
                )
                ClipboardItemKind.IMAGE -> {
                    val bitmap by produceState<ImageBitmap?>(initialValue = previewBitmapCache.get(entry.id), entry.id) {
                        if (value != null) return@produceState
                        val bytes = loadImage(entry.id) ?: return@produceState
                        val decoded = withContext(Dispatchers.Default) { previewBitmap(bytes)?.asImageBitmap() }
                        if (decoded != null) previewBitmapCache.put(entry.id, decoded)
                        value = decoded
                    }
                    val image = bitmap
                    if (image != null) {
                        Image(
                            bitmap = image,
                            contentDescription = stringResource(R.string.clipboard_history_image),
                            modifier = Modifier.fillMaxWidth().heightIn(max = 120.dp),
                            contentScale = ContentScale.Fit,
                        )
                    } else {
                        Text(
                            stringResource(R.string.clipboard_history_image),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FilledTonalButton(onClick = onCopy) {
                    Text(stringResource(R.string.clipboard_history_copy))
                }
                TextButton(onClick = onTogglePin) {
                    Text(
                        stringResource(
                            if (entry.pinned) R.string.clipboard_history_unpin else R.string.clipboard_history_pin,
                        ),
                    )
                }
                Spacer(Modifier.weight(1f))
                TextButton(onClick = onDelete) {
                    Text(stringResource(R.string.clipboard_history_delete))
                }
            }
        }
    }
}

private val previewBitmapCache = LruCache<String, ImageBitmap>(24)

/** A history image decoded small enough for its row (a clip can be a large photo). */
private fun previewBitmap(bytes: ByteArray): android.graphics.Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= PREVIEW_PX) sample *= 2
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
}

private const val PREVIEW_PX = 720

@Composable
internal fun LocalSendPeerRow(
    peer: LocalSendPeer,
    onSendFiles: (pcId: String, uris: List<Uri>) -> Unit,
) {
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) onSendFiles(peer.id, uris)
    }
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                Text(
                    peer.alias,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val subtitle = peer.deviceModel?.takeIf { it.isNotBlank() } ?: peer.ip
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            FilledTonalButton(onClick = { pickFiles.launch(arrayOf("*/*")) }) {
                Text(stringResource(R.string.action_send_files))
            }
        }
    }
}

/** What the send queue's card lists: everything but clips, which have their own notice (#1197). */
internal fun sendQueueCardItems(queue: List<QueueItemUi>): List<QueueItemUi> =
    queue.filterNot { it.kind.isClipboard() }

@Composable
internal fun SendQueueCard(
    state: CoreState,
    onCancel: (String) -> Unit,
    onCancelAll: () -> Unit,
    onRetry: (String) -> Unit,
    onClearFinished: () -> Unit,
) {
    val items = remember(state.sendQueue) { sendQueueCardItems(state.sendQueue) }
    if (items.isEmpty()) return
    val isGlass = LocalGlassTheme.current

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 28.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(),
            )
            .padding(20.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.send_queue_title_count, items.size),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f),
            )
            SendQueueActions(
                state = state,
                onCancel = onCancel,
                onCancelAll = onCancelAll,
                onClearFinished = onClearFinished,
            )
        }
        Spacer(Modifier.height(6.dp))
        SendQueueRows(state = state, limit = null, onCancel = onCancel, onRetry = onRetry)
    }
}

/** The send queue's Cancel all and Clear. They touch only what's on its card: a clip in its notice stays. */
@Composable
internal fun SendQueueActions(
    state: CoreState,
    onCancel: (String) -> Unit,
    onCancelAll: () -> Unit,
    onClearFinished: () -> Unit,
) {
    val items = remember(state.sendQueue) { sendQueueCardItems(state.sendQueue) }
    val hasActive = items.any { it.status is FfiQueueStatus.Waiting || it.status is FfiQueueStatus.Sending }
    val hasFinished = items.any { it.status is FfiQueueStatus.Failed || it.status is FfiQueueStatus.Expired }
    val clipsElsewhere = items.size != state.sendQueue.size
    val cancelAll: () -> Unit = if (!clipsElsewhere) onCancelAll else {
        {
            items.filter { it.status is FfiQueueStatus.Waiting || it.status is FfiQueueStatus.Sending }
                .forEach { onCancel(it.id) }
        }
    }
    val clearFinished: () -> Unit = if (!clipsElsewhere) onClearFinished else {
        {
            items.filter { it.status is FfiQueueStatus.Failed || it.status is FfiQueueStatus.Expired }
                .forEach { onCancel(it.id) }
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (hasActive) {
            TextButton(
                onClick = cancelAll,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.heightIn(min = 28.dp),
            ) {
                Text(
                    stringResource(R.string.send_queue_cancel_all),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (hasFinished) {
            TextButton(
                onClick = clearFinished,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.heightIn(min = 28.dp),
            ) {
                Text(
                    stringResource(R.string.send_queue_clear),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}

/** The send queue's rows in the order they go: all of them, or the next [limit] and how many more. */
@Composable
internal fun SendQueueRows(
    state: CoreState,
    limit: Int?,
    onCancel: (String) -> Unit,
    onRetry: (String) -> Unit,
) {
    val items = remember(state.sendQueue) { sendQueueCardItems(state.sendQueue) }
    val shown = if (limit != null) items.take(limit) else items
    val showPeerChip = state.devices.size > 1
    Column(modifier = Modifier.fillMaxWidth()) {
        shown.forEachIndexed { index, item ->
            if (index > 0) {
                androidx.compose.material3.HorizontalDivider(
                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
                )
            }
            SendQueueRow(
                item = item,
                transfers = state.transfers,
                showPeerChip = showPeerChip,
                onCancel = { onCancel(item.id) },
                onRetry = { onRetry(item.id) },
            )
        }
        MoreRowsNote(count = items.size - shown.size)
    }
}

/** Under a list a Small card cuts short: how many more there are. */
@Composable
internal fun MoreRowsNote(count: Int) {
    if (count <= 0) return
    Text(
        text = stringResource(R.string.home_more_rows, count),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 4.dp),
    )
}

@Composable
internal fun queueReason(reason: String): String = when {
    reason == "Refused by receiving device" -> stringResource(R.string.queue_label_refused)
    reason == "Device unreachable" -> stringResource(R.string.queue_label_unreachable)
    reason == "Not enough storage space on receiving device" -> stringResource(R.string.queue_label_space)
    reason == "Interrupted by shutdown" -> stringResource(R.string.queue_label_interrupted)
    reason == "BLAKE3 integrity check failed" -> stringResource(R.string.queue_label_integrity)
    reason == "File sharing is disabled for this device" -> stringResource(R.string.queue_label_disabled)
    reason == "Cannot read source files" -> stringResource(R.string.queue_label_read_files)
    reason == "Failed to send" -> stringResource(R.string.queue_label_send)
    reason == "Expired (camera requests expire after 2 minutes)" -> stringResource(R.string.queue_label_camera_expiry)
    reason == "Expired (waited more than 24 hours)" -> stringResource(R.string.queue_label_day_expiry)
    reason == "Expired (waited more than 7 days)" -> stringResource(R.string.queue_label_week_expiry)
    reason.startsWith("File was deleted before sending: ") -> stringResource(R.string.queue_label_deleted, reason.substringAfter(": "))
    reason.startsWith("File was modified before sending: ") -> stringResource(R.string.queue_label_modified, reason.substringAfter(": "))
    reason.startsWith("Cannot read source file: ") -> stringResource(R.string.queue_label_read, reason.substringAfter(": "))
    else -> reason
}

@Composable
internal fun queueTitle(item: QueueItemUi, fallback: String): String {
    val title = when {
        item.kind == FfiQueueKind.CLIPBOARD_IMAGE -> stringResource(R.string.queue_label_image)
        item.kind == FfiQueueKind.CAMERA_REQUEST && item.title == "Take photo with phone" -> stringResource(R.string.queue_label_photo)
        item.kind == FfiQueueKind.CAMERA_REQUEST && item.title == "Scan document with phone" -> stringResource(R.string.queue_label_scan)
        item.kind == FfiQueueKind.FILES && item.filesTotal > 1 && item.title.endsWith(" (+${item.filesTotal - 1} more)") ->
            stringResource(R.string.queue_label_more, item.title.substringBeforeLast(" (+"), item.filesTotal - 1)
        else -> item.title
    }
    return remember(title, fallback) { formatQueueItemTitle(title, fallback) }
}

@Composable
private fun SendQueueRow(
    item: QueueItemUi,
    transfers: List<Transfer>,
    showPeerChip: Boolean = false,
    onCancel: () -> Unit,
    onRetry: () -> Unit,
) {
    val isFileKind = item.kind == FfiQueueKind.FILES ||
        item.kind == FfiQueueKind.FOLDER ||
        item.kind == FfiQueueKind.HANDOFF_DOCUMENT ||
        item.kind == FfiQueueKind.RECORDING
    val kindIcon = when (item.kind) {
        FfiQueueKind.CLIPBOARD, FfiQueueKind.CLIPBOARD_IMAGE -> NectarIcons.Clipboard
        FfiQueueKind.LINK -> NectarIcons.Link
        FfiQueueKind.FILES,
        FfiQueueKind.FOLDER,
        FfiQueueKind.HANDOFF_DOCUMENT,
        FfiQueueKind.RECORDING,
        FfiQueueKind.TASK_NOTIFY,
        FfiQueueKind.CAMERA_REQUEST -> NectarIcons.Send
    }
    val status = item.status
    val targetId = item.activeTransferId ?: item.id
    val activeTransfer = if (status is FfiQueueStatus.Sending && isFileKind) {
        transfers.firstOrNull {
            it.id == targetId &&
                it.direction == TransferDirection.OUTGOING &&
                (it.status is TransferStatus.Running || it.status is TransferStatus.Waiting)
        } ?: transfers.firstOrNull {
            it.deviceId == item.peerId &&
                it.direction == TransferDirection.OUTGOING &&
                (it.status is TransferStatus.Running || it.status is TransferStatus.Waiting)
        }
    } else {
        null
    }
    val progressDone = activeTransfer?.done?.toLong() ?: item.bytesDone
    val progressTotal = activeTransfer?.total?.toLong()?.takeIf { it > 0L } ?: item.totalBytes
    val progressPercent = if (status is FfiQueueStatus.Sending && isFileKind && progressTotal > 0L) {
        ((progressDone.toDouble() / progressTotal.toDouble()) * 100.0).roundToInt().coerceIn(0, 100)
    } else {
        null
    }
    val queueFallback = stringResource(queueKindLabel(item.kind))
    val displayTitle = queueTitle(item, queueFallback)
    val statusText = when (status) {
        is FfiQueueStatus.Waiting -> stringResource(R.string.send_queue_waiting_for, item.peerName)
        is FfiQueueStatus.Sending -> if (progressPercent != null) {
            stringResource(R.string.send_queue_sending_progress, progressPercent)
        } else {
            stringResource(R.string.send_queue_sending)
        }
        is FfiQueueStatus.Failed -> stringResource(R.string.send_queue_failed_reason, queueReason(status.error))
        is FfiQueueStatus.Expired -> stringResource(R.string.send_queue_expired_reason, queueReason(status.error))
    }
    val statusColor = when (status) {
        is FfiQueueStatus.Failed -> MaterialTheme.colorScheme.error
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                painter = painterResource(kindIcon),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(NectarIconSize.Md),
            )
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = displayTitle,
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (showPeerChip && item.peerName.isNotBlank()) {
                        Text(
                            text = item.peerName,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier
                                .bentoWell(
                                    cornerRadius = 8.dp,
                                    fillColor = MaterialTheme.colorScheme.secondaryContainer,
                                )
                                .padding(horizontal = 6.dp, vertical = 2.dp),
                        )
                    }
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.bodySmall,
                    color = statusColor,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            when (status) {
                is FfiQueueStatus.Waiting, is FfiQueueStatus.Sending -> {
                    IconButton(
                        onClick = onCancel,
                        modifier = Modifier.size(32.dp),
                    ) {
                        Icon(
                            painter = painterResource(NectarIcons.Close),
                            contentDescription = stringResource(R.string.action_cancel),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(NectarIconSize.Sm),
                        )
                    }
                }
                is FfiQueueStatus.Failed -> {
                    TextButton(onClick = onRetry) {
                        Text(stringResource(R.string.send_queue_retry))
                    }
                    TextButton(onClick = onCancel) {
                        Text(stringResource(R.string.send_queue_dismiss))
                    }
                }
                is FfiQueueStatus.Expired -> {
                    TextButton(onClick = onCancel) {
                        Text(stringResource(R.string.send_queue_dismiss))
                    }
                }
            }
        }
        if (status is FfiQueueStatus.Sending && isFileKind) {
            val reducedMotion = LocalReducedMotion.current
            if (progressPercent != null) {
                LinearProgressIndicator(
                    progress = { progressPercent / 100f },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else if (reducedMotion) {
                LinearProgressIndicator(
                    progress = { 0.5f },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/** Running transfers and the latest finished ones. */
@Composable
internal fun TransfersCard(
    state: CoreState,
    onAccept: (String) -> Unit,
    onCancel: (String) -> Unit,
    onPause: (String) -> Unit = {},
    onResume: (String) -> Unit = {},
    /** Takes the finished ones off the card; the card goes once nothing is left. */
    onClearFinished: () -> Unit = {},
) {
    val isGlass = LocalGlassTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 28.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(),
            )
            // Same insets and title as Home's cards, so the edges line up.
            .padding(horizontal = 18.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 28.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                stringResource(R.string.transfers_title),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f)
                    .semantics { heading() },
            )
            // Its label ends on the card's inset edge, like the other cards' chevrons.
            TransfersClearButton(state = state, onClearFinished = onClearFinished, modifier = Modifier.offset(x = 6.dp))
        }
        TransferRows(
            state = state,
            limit = null,
            onAccept = onAccept,
            onCancel = onCancel,
            onPause = onPause,
            onResume = onResume,
        )
    }
}

/** Clear on Transfers: takes the finished ones off. There only while there are some. */
@Composable
internal fun TransfersClearButton(
    state: CoreState,
    onClearFinished: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (!state.transfers.any { it.isFinished() }) return
    val clearDescription = stringResource(R.string.transfers_clear_description)
    TextButton(
        onClick = onClearFinished,
        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 6.dp, vertical = 0.dp),
        modifier = modifier
            .heightIn(min = 28.dp)
            .semantics { contentDescription = clearDescription },
    ) {
        Text(
            stringResource(R.string.transfers_clear),
            style = MaterialTheme.typography.labelMedium,
        )
    }
}

/** The transfers, newest first: all of them, or the latest [limit] and how many more. */
@Composable
internal fun TransferRows(
    state: CoreState,
    limit: Int?,
    onAccept: (String) -> Unit,
    onCancel: (String) -> Unit,
    onPause: (String) -> Unit = {},
    onResume: (String) -> Unit = {},
) {
    val shown = if (limit != null) state.transfers.take(limit) else state.transfers
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        shown.forEach { transfer ->
            TransferRow(
                transfer = transfer,
                pc = state.nameOf(transfer.deviceId).orEmpty(),
                onAccept = onAccept,
                onCancel = onCancel,
                onPause = onPause,
                onResume = onResume,
            )
        }
        MoreRowsNote(count = state.transfers.size - shown.size)
    }
}

@Composable
private fun TransferRow(
    transfer: Transfer,
    pc: String,
    onAccept: (String) -> Unit,
    onCancel: (String) -> Unit,
    onPause: (String) -> Unit = {},
    onResume: (String) -> Unit = {},
) {
    val context = LocalContext.current
    val incoming = transfer.direction == TransferDirection.INCOMING
    val status = transfer.status
    val title = transferTitle(context.resources, transfer)
    val peerName = pc.ifEmpty { stringResource(R.string.localsend_nearby_device) }
    val detail = when (status) {
        is TransferStatus.Requested ->
            stringResource(
                R.string.transfer_requested_from_size,
                peerName,
                Formatter.formatShortFileSize(context, transfer.total.toLong()),
            )
        is TransferStatus.Waiting -> stringResource(R.string.transfer_waiting, peerName)
        is TransferStatus.Running ->
            stringResource(
                if (incoming) R.string.transfer_receiving_progress else R.string.transfer_sending_progress,
                peerName,
                Formatter.formatShortFileSize(context, transfer.done.toLong()),
                Formatter.formatShortFileSize(context, transfer.total.toLong()),
            )
        is TransferStatus.Paused ->
            stringResource(
                R.string.transfer_paused_progress,
                Formatter.formatShortFileSize(context, transfer.done.toLong()),
                Formatter.formatShortFileSize(context, transfer.total.toLong()),
            )
        is TransferStatus.Done ->
            if (incoming) stringResource(R.string.transfer_received_from, peerName) else stringResource(R.string.transfer_sent_to, peerName)
        is TransferStatus.Cancelled -> stringResource(R.string.transfer_cancelled)
        is TransferStatus.Failed -> when (status.reason) {
            "denied" -> stringResource(R.string.transfer_denied, peerName)
            "unreachable" -> stringResource(R.string.transfer_unreachable, peerName)
            "noSpace" -> stringResource(R.string.transfer_no_space)
            "integrity" -> stringResource(R.string.transfer_failed_integrity)
            else -> stringResource(R.string.transfer_failed)
        }
    }
    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (status is TransferStatus.Running || status is TransferStatus.Waiting || status is TransferStatus.Paused) {
                    Spacer(Modifier.height(6.dp))
                    val reducedMotion = LocalReducedMotion.current
                    val progress = if (transfer.total == 0uL) {
                        if (status is TransferStatus.Paused) 0f else if (reducedMotion) 0.5f else 1f
                    } else {
                        (transfer.done.toDouble() / transfer.total.toDouble()).toFloat()
                    }
                    val isPaused = status is TransferStatus.Paused
                    val barAlpha = if (isPaused) 0.5f else 1f
                    LinearProgressIndicator(
                        progress = { progress },
                        color = MaterialTheme.colorScheme.primary.copy(alpha = barAlpha),
                        trackColor = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = barAlpha),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Spacer(Modifier.height(4.dp))
                Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (status is TransferStatus.Running || status is TransferStatus.Waiting) {
                TextButton(onClick = { onPause(transfer.id) }) { Text(stringResource(R.string.transfer_pause)) }
                TextButton(onClick = { onCancel(transfer.id) }) { Text(stringResource(R.string.action_cancel)) }
            } else if (status is TransferStatus.Paused) {
                TextButton(onClick = { onResume(transfer.id) }) { Text(stringResource(R.string.transfer_resume)) }
                TextButton(onClick = { onCancel(transfer.id) }) { Text(stringResource(R.string.action_cancel)) }
            }
        }
        if (status is TransferStatus.Requested) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { onAccept(transfer.id) }) {
                    Text(stringResource(R.string.action_accept))
                }
                OutlinedButton(onClick = { onCancel(transfer.id) }) {
                    Text(stringResource(R.string.action_decline))
                }
            }
        }
    }
}

/** Whether the phone serves its own hotspot and is on no other network ([CoreState.onOwnHotspot]), for [linkText]. */
internal val LocalOnOwnHotspot = compositionLocalOf { false }

@Composable
internal fun linkText(link: Link): String {
    val onOwnHotspot = LocalOnOwnHotspot.current
    return linkText(link, onOwnHotspot)
}

@Composable
private fun linkText(link: Link, onOwnHotspot: Boolean): String = when (link) {
    is Link.Online -> when {
        link.relayed -> stringResource(R.string.link_away)
        link.bluetooth -> stringResource(R.string.link_bluetooth)
        link.usb -> if (link.rttMs >= 1u) stringResource(R.string.link_usb_rtt, link.rttMs.toInt()) else stringResource(R.string.link_usb)
        link.usbNetwork -> if (link.rttMs >= 1u) {
            stringResource(R.string.link_usb_network_rtt, link.rttMs.toInt())
        } else {
            stringResource(R.string.link_usb_network)
        }
        // The phone isn't on Wi-Fi, but the PC is on its hotspot (#1351).
        LocalLinks.overOwnHotspot(link, onOwnHotspot) -> if (link.rttMs >= 1u) {
            stringResource(R.string.link_hotspot_rtt, link.rttMs.toInt())
        } else {
            stringResource(R.string.link_hotspot)
        }
        link.rttMs >= 1u -> stringResource(R.string.link_online_rtt, link.rttMs.toInt())
        else -> stringResource(R.string.link_online)
    }
    Link.Connecting -> stringResource(R.string.link_connecting)
    is Link.Offline -> when (val seen = link.lastSeen) {
        null -> stringResource(R.string.link_never)
        else -> {
            val now = System.currentTimeMillis()
            if (now - seen * 1000 < DateUtils.MINUTE_IN_MILLIS) {
                stringResource(R.string.link_offline_now)
            } else {
                stringResource(
                    R.string.link_offline_seen,
                    DateUtils.getRelativeTimeSpanString(seen * 1000, now, DateUtils.MINUTE_IN_MILLIS),
                )
            }
        }
    }
}

@Composable
private fun TimelineDialog(
    state: CoreState,
    queryPage: suspend (TimelineKind?, String?, String?, UInt) -> TimelinePage?,
    onCopyClip: (String) -> Unit,
    onResend: (TimelineEntry) -> Unit,
    onDelete: (Long) -> Unit,
    onClearAll: () -> Unit,
    loadClipImage: suspend (String) -> ByteArray?,
    onOpenChat: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    var search by remember { mutableStateOf("") }
    var kindFilter by remember { mutableStateOf<TimelineKind?>(null) }
    var deviceFilter by remember { mutableStateOf<String?>(null) }
    var pagedEntries by remember { mutableStateOf<List<TimelineEntry>>(state.timeline) }
    var hasMore by remember { mutableStateOf(state.timelineHasMore) }
    var loadingMore by remember { mutableStateOf(false) }
    // Bumped whenever the list starts over, so a page asked for before that is dropped.
    var listGeneration by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(state.timeline, search, kindFilter, deviceFilter) {
        listGeneration++
        val trimmed = search.trim().takeIf { it.isNotEmpty() }
        if (trimmed == null && kindFilter == null && deviceFilter == null) {
            pagedEntries = state.timeline
            hasMore = state.timelineHasMore
        } else {
            val page = queryPage(kindFilter, deviceFilter, trimmed, 0u)
            pagedEntries = page?.items ?: emptyList()
            hasMore = page?.hasMore ?: false
        }
    }

    val kindChips = listOf<Pair<TimelineKind?, String>>(
        null to stringResource(R.string.timeline_filter_all),
        TimelineKind.FILE to stringResource(R.string.timeline_filter_files),
        TimelineKind.CLIP to stringResource(R.string.timeline_filter_clips),
        TimelineKind.LINK to stringResource(R.string.timeline_filter_links),
        TimelineKind.PHOTO to stringResource(R.string.timeline_filter_photos),
        TimelineKind.RECORDING to stringResource(R.string.timeline_filter_recordings),
        TimelineKind.SESSION to stringResource(R.string.timeline_filter_sessions),
        TimelineKind.MESSAGE to stringResource(R.string.timeline_filter_notes),
    )

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = {
            Column {
                Text(stringResource(R.string.timeline_title))
                Spacer(Modifier.height(4.dp))
                Text(
                    stringResource(R.string.timeline_subtitle),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                val searchLabel = stringResource(R.string.timeline_search)
                OutlinedTextField(
                    value = search,
                    onValueChange = { search = it },
                    placeholder = { Text(searchLabel) },
                    singleLine = true,
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { contentDescription = searchLabel },
                )
                Row(
                    modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    kindChips.forEach { (kind, label) ->
                        FilterChip(
                            selected = kindFilter == kind,
                            onClick = { kindFilter = kind },
                            label = { Text(label) },
                        )
                    }
                }
                if (state.devices.size > 1) {
                    Row(
                        modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        FilterChip(
                            selected = deviceFilter == null,
                            onClick = { deviceFilter = null },
                            label = { Text(stringResource(R.string.timeline_filter_all)) },
                        )
                        state.devices.forEach { dev ->
                            FilterChip(
                                selected = deviceFilter == dev.id,
                                onClick = { deviceFilter = dev.id },
                                label = { Text(dev.name) },
                            )
                        }
                    }
                }
                when {
                    pagedEntries.isEmpty() && search.isBlank() && kindFilter == null && deviceFilter == null -> Text(
                        stringResource(R.string.timeline_empty),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    pagedEntries.isEmpty() -> Text(
                        stringResource(R.string.timeline_no_match, search.trim().ifEmpty { "…" }),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    else -> {
                        val todayLabel = stringResource(R.string.timeline_today)
                        val yesterdayLabel = stringResource(R.string.timeline_yesterday)
                        // The list's content runs again by itself when a state it reads
                        // changes, before this composable has made new labels: reading
                        // `pagedEntries` in there could see more entries than `dayLabels`
                        // has (#699). Both come from this one read instead.
                        val entries = pagedEntries
                        val dayLabels = remember(entries, todayLabel, yesterdayLabel) {
                            timelineDayLabels(entries, todayLabel, yesterdayLabel)
                        }
                        LazyColumn(
                            modifier = Modifier.fillMaxWidth().heightIn(max = 360.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            entries.forEachIndexed { idx, entry ->
                                val dayLabel = dayLabels[idx]
                                val prevDayLabel = if (idx > 0) dayLabels[idx - 1] else null
                                if (dayLabel != prevDayLabel) {
                                    item(key = "day_${entry.id}", contentType = "day_header") {
                                        Text(
                                            dayLabel,
                                            style = MaterialTheme.typography.labelMedium,
                                            color = MaterialTheme.colorScheme.primary,
                                            modifier = Modifier.padding(top = if (idx > 0) 6.dp else 0.dp),
                                        )
                                    }
                                }
                                item(key = entry.id, contentType = "timeline_row") {
                                    TimelineRow(
                                        entry = entry,
                                        devicePaired = state.device(entry.deviceId) != null,
                                        onCopyClip = onCopyClip,
                                        onResend = { onResend(entry) },
                                        onDelete = { onDelete(entry.id) },
                                        loadClipImage = loadClipImage,
                                        onOpenChat = { onOpenChat(entry.deviceId) },
                                    )
                                }
                            }
                            if (hasMore) {
                                item(key = "load_more") {
                                    OutlinedButton(
                                        // A second tap while a page loads would add that page twice:
                                        // a repeated key in this list crashes the app (#907, #918).
                                        enabled = !loadingMore,
                                        onClick = {
                                            val shown = pagedEntries
                                            val generation = listGeneration
                                            loadingMore = true
                                            scope.launch {
                                                try {
                                                    val trimmed = search.trim().takeIf { it.isNotEmpty() }
                                                    val next = queryPage(kindFilter, deviceFilter, trimmed, shown.size.toUInt())
                                                    if (next != null && generation == listGeneration) {
                                                        pagedEntries = appendTimelinePage(shown, next.items)
                                                        hasMore = next.hasMore
                                                    }
                                                } finally {
                                                    loadingMore = false
                                                }
                                            }
                                        },
                                        modifier = Modifier.fillMaxWidth(),
                                    ) {
                                        Text(stringResource(R.string.timeline_action_load_more))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
        dismissButton = {
            if (state.timeline.isNotEmpty()) {
                TextButton(onClick = onClearAll) {
                    Text(stringResource(R.string.timeline_action_clear_all))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.clipboard_history_done))
            }
        },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TimelineRow(
    entry: TimelineEntry,
    devicePaired: Boolean,
    onCopyClip: (String) -> Unit,
    onResend: () -> Unit,
    onDelete: () -> Unit,
    loadClipImage: suspend (String) -> ByteArray?,
    onOpenChat: () -> Unit,
) {
    val context = LocalContext.current
    val isNote = entry.kind == TimelineKind.MESSAGE
    val direction = if (entry.incoming) {
        stringResource(R.string.clipboard_history_from, entry.deviceName)
    } else {
        stringResource(R.string.clipboard_history_sent_to, entry.deviceName)
    }
    val justNowLabel = stringResource(R.string.clipboard_history_just_now)
    val meta = remember(entry.id, entry.timestamp, entry.sizeBytes, entry.durationSecs, entry.detail, direction, justNowLabel) {
        val now = System.currentTimeMillis()
        val whenText = if (now - entry.timestamp * 1000L < DateUtils.MINUTE_IN_MILLIS) {
            justNowLabel
        } else {
            DateUtils.getRelativeTimeSpanString(entry.timestamp * 1000L, now, DateUtils.MINUTE_IN_MILLIS).toString()
        }
        buildString {
            append(direction)
            append(" · ")
            append(whenText)
            if (entry.sizeBytes > 0uL) {
                append(" · ")
                append(Formatter.formatShortFileSize(context, entry.sizeBytes.toLong()))
            }
            if (entry.durationSecs > 0uL) {
                append(" · ")
                append(DateUtils.formatElapsedTime(entry.durationSecs.toLong()))
            }
            // A note's text is its title, not a detail (#698).
            if (entry.detail.isNotEmpty() && !isNote) {
                append(" · ")
                append(entry.detail)
            }
        }
    }

    val targetExists by produceState(
        initialValue = when (entry.kind) {
            TimelineKind.LINK -> true
            TimelineKind.FILE, TimelineKind.PHOTO, TimelineKind.RECORDING -> entry.target.startsWith("content://")
            else -> false
        },
        entry.target,
        entry.kind,
    ) {
        if (entry.kind == TimelineKind.FILE || entry.kind == TimelineKind.PHOTO || entry.kind == TimelineKind.RECORDING) {
            if (!entry.target.startsWith("content://") && entry.target.isNotEmpty()) {
                value = withContext(Dispatchers.IO) { File(entry.target).exists() }
            }
        }
    }
    val canOpen = when (entry.kind) {
        TimelineKind.LINK -> true
        TimelineKind.FILE, TimelineKind.PHOTO, TimelineKind.RECORDING -> targetExists
        else -> false
    }
    val canShowFolder = when (entry.kind) {
        TimelineKind.FILE, TimelineKind.PHOTO, TimelineKind.RECORDING -> entry.incoming || targetExists
        else -> false
    }
    val canCopy = when (entry.kind) {
        TimelineKind.CLIP -> entry.clipAvailable && entry.refId != null
        TimelineKind.LINK, TimelineKind.MESSAGE -> true
        else -> false
    }
    val canSendAgain = devicePaired && when (entry.kind) {
        TimelineKind.CLIP -> entry.clipAvailable && entry.refId != null
        TimelineKind.LINK -> true
        TimelineKind.FILE, TimelineKind.PHOTO, TimelineKind.RECORDING -> targetExists
        TimelineKind.SESSION, TimelineKind.MESSAGE -> false
    }

    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                meta,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                timelineTitle(entry),
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            val clipId = entry.refId
            if (entry.kind == TimelineKind.CLIP && entry.clipAvailable && clipId != null && entry.imageDataUrl != null) {
                val bitmap by produceState<ImageBitmap?>(initialValue = previewBitmapCache.get(clipId), clipId) {
                    if (value != null) return@produceState
                    val bytes = loadClipImage(clipId) ?: return@produceState
                    val decoded = withContext(Dispatchers.Default) { previewBitmap(bytes)?.asImageBitmap() }
                    if (decoded != null) previewBitmapCache.put(clipId, decoded)
                    value = decoded
                }
                bitmap?.let { img ->
                    Image(
                        bitmap = img,
                        contentDescription = stringResource(R.string.clipboard_history_image),
                        modifier = Modifier.fillMaxWidth().heightIn(max = 100.dp),
                        contentScale = ContentScale.Fit,
                    )
                }
            }
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                if (canOpen) {
                    FilledTonalButton(onClick = { openTimelineTarget(context, entry) }) {
                        Text(stringResource(R.string.timeline_action_open))
                    }
                }
                if (canShowFolder) {
                    TextButton(onClick = {
                        if (entry.incoming) {
                            // Download/Nectarlink, in the file manager picked in Settings (#1162).
                            app.nectarlink.android.files.ReceivedFolder.open(context)
                        } else {
                            runCatching {
                                context.startActivity(
                                    Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                                )
                            }
                        }
                    }) {
                        Text(stringResource(R.string.timeline_action_folder))
                    }
                }
                if (canCopy) {
                    FilledTonalButton(onClick = {
                        when (entry.kind) {
                            TimelineKind.CLIP -> entry.refId?.let(onCopyClip)
                            TimelineKind.LINK -> PhoneClipboard.write(context, entry.target.ifEmpty { entry.title })
                            TimelineKind.MESSAGE -> PhoneClipboard.write(context, entry.detail)
                            else -> Unit
                        }
                    }) {
                        Text(stringResource(R.string.timeline_action_copy))
                    }
                }
                if (canSendAgain) {
                    TextButton(onClick = onResend) {
                        Text(stringResource(R.string.timeline_action_send_again))
                    }
                }
                if (isNote && devicePaired) {
                    TextButton(onClick = onOpenChat) {
                        Text(stringResource(R.string.action_chat))
                    }
                }
                TextButton(onClick = onDelete) {
                    Text(stringResource(R.string.timeline_action_remove))
                }
            }
        }
    }
}

/** A PC file or folder's key in the files list. */
private fun RemoteStorageEntry.listKey(): String = path.ifEmpty { name }

/** What a timeline entry shows as its title: a note's text, which it keeps in `detail` (#698). */
internal fun timelineTitle(entry: TimelineEntry): String =
    if (entry.kind == TimelineKind.MESSAGE) entry.detail else entry.title

/**
 * [page] after [shown], each entry once: paging by offset repeats a row when
 * the timeline changed between pages, and the list's keys must be unique.
 */
internal fun appendTimelinePage(shown: List<TimelineEntry>, page: List<TimelineEntry>): List<TimelineEntry> {
    val ids = shown.mapTo(HashSet()) { it.id }
    return shown + page.filter { ids.add(it.id) }
}

private fun timelineDayLabels(
    entries: List<TimelineEntry>,
    todayLabel: String,
    yesterdayLabel: String,
): List<String> {
    if (entries.isEmpty()) return emptyList()
    val nowCal = Calendar.getInstance()
    val nowYear = nowCal.get(Calendar.YEAR)
    val nowDay = nowCal.get(Calendar.DAY_OF_YEAR)
    val itemCal = Calendar.getInstance()
    val fmt = DateFormat.getDateInstance(DateFormat.MEDIUM)
    val date = Date()
    return entries.map { entry ->
        val ms = entry.timestamp * 1000L
        itemCal.timeInMillis = ms
        val sameYear = nowYear == itemCal.get(Calendar.YEAR)
        val dayDiff = if (sameYear) nowDay - itemCal.get(Calendar.DAY_OF_YEAR) else -1
        when {
            sameYear && dayDiff == 0 -> todayLabel
            sameYear && dayDiff == 1 -> yesterdayLabel
            else -> {
                date.time = ms
                fmt.format(date)
            }
        }
    }
}

internal fun timelineDayLabel(timestampSecs: Long, todayLabel: String, yesterdayLabel: String): String {
    val nowCal = Calendar.getInstance()
    val itemCal = Calendar.getInstance().apply { timeInMillis = timestampSecs * 1000L }
    val sameYear = nowCal.get(Calendar.YEAR) == itemCal.get(Calendar.YEAR)
    val dayDiff = if (sameYear) nowCal.get(Calendar.DAY_OF_YEAR) - itemCal.get(Calendar.DAY_OF_YEAR) else -1
    return when {
        sameYear && dayDiff == 0 -> todayLabel
        sameYear && dayDiff == 1 -> yesterdayLabel
        else -> DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(timestampSecs * 1000L))
    }
}

private fun RemoteStorageEntry.isDirectoryEntry(): Boolean =
    kind.equals("dir", ignoreCase = true) ||
        kind.equals("directory", ignoreCase = true) ||
        kind.equals("folder", ignoreCase = true)

private fun parentRemotePath(path: String): String {
    val normalized = path.trim('/').replace('\\', '/')
    val slash = normalized.lastIndexOf('/')
    return if (slash <= 0) "" else normalized.substring(0, slash)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PcFilesSheet(
    device: Device,
    onListFiles: (path: String, onResult: (PcFolder) -> Unit) -> Unit,
    onGetFtpInfo: (onResult: (PcFtpResult) -> Unit) -> Unit,
    onDownloadFile: (remotePath: String, fileName: String, onSaved: (Uri?) -> Unit) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val snackbarHostState = remember { SnackbarHostState() }

    var currentPath by remember(device.id) { mutableStateOf("") }
    var entries by remember(device.id) { mutableStateOf<List<RemoteStorageEntry>>(emptyList()) }
    var loading by remember(device.id) { mutableStateOf(false) }
    var downloadingPath by remember(device.id) { mutableStateOf<String?>(null) }
    var refreshTick by remember(device.id) { mutableStateOf(0) }
    var problem by remember(device.id) { mutableStateOf<Int?>(null) }
    var showFtpPanel by remember(device.id) { mutableStateOf(false) }
    var ftpLoading by remember(device.id) { mutableStateOf(false) }
    var ftpResult by remember(device.id) { mutableStateOf<PcFtpResult?>(null) }
    var ftpHostIndex by remember(device.id) { mutableIntStateOf(0) }

    LaunchedEffect(device.id, showFtpPanel, refreshTick) {
        if (showFtpPanel) {
            ftpLoading = true
            onGetFtpInfo { res ->
                ftpResult = res
                ftpHostIndex = 0
                ftpLoading = false
            }
        }
    }

    LaunchedEffect(device.id, currentPath, refreshTick) {
        loading = true
        onListFiles(currentPath) { folder ->
            problem = folder.problem
            // The list's keys come from the PC, and a repeated key crashes the app.
            entries = folder.entries.distinctBy { it.listKey() }.sortedWith(
                compareBy<RemoteStorageEntry> { !it.isDirectoryEntry() }
                    .thenBy(String.CASE_INSENSITIVE_ORDER) { it.name },
            )
            loading = false
        }
    }

    val quickFolders = listOf(
        "" to stringResource(R.string.pc_files_root),
        "Downloads" to stringResource(R.string.pc_files_folder_downloads),
        "Documents" to stringResource(R.string.pc_files_folder_documents),
        "Desktop" to stringResource(R.string.pc_files_folder_desktop),
        "Pictures" to stringResource(R.string.pc_files_folder_pictures),
    )

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = glassModalContainerColor(),
        scrimColor = glassModalScrimColor(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        stringResource(R.string.pc_files_title, device.name),
                        style = MaterialTheme.typography.titleLarge,
                    )
                    val breadcrumb = if (currentPath.isEmpty()) {
                        stringResource(R.string.pc_files_root)
                    } else {
                        currentPath.replace('\\', '/')
                    }
                    Text(
                        breadcrumb,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (currentPath.isNotEmpty()) {
                    OutlinedButton(onClick = { currentPath = parentRemotePath(currentPath) }) {
                        Text(stringResource(R.string.pc_files_up))
                    }
                    Spacer(Modifier.width(4.dp))
                }
                IconButton(onClick = { refreshTick++ }) {
                    Icon(
                        painterResource(NectarIcons.Refresh),
                        contentDescription = stringResource(R.string.action_refresh),
                        modifier = Modifier.size(NectarIconSize.Lg),
                    )
                }
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilterChip(
                    selected = showFtpPanel,
                    onClick = { showFtpPanel = !showFtpPanel },
                    label = { Text(stringResource(R.string.pc_ftp_chip)) },
                )
                quickFolders.forEach { (folderPath, label) ->
                    FilterChip(
                        selected = !showFtpPanel && currentPath.equals(folderPath, ignoreCase = true),
                        onClick = {
                            showFtpPanel = false
                            currentPath = folderPath
                        },
                        label = { Text(label) },
                    )
                }
            }

            if (showFtpPanel) {
                PcFtpDetailsCard(
                    deviceName = device.name,
                    loading = ftpLoading,
                    result = ftpResult,
                    hostIndex = ftpHostIndex,
                    onCycleHost = { total ->
                        if (total > 1) ftpHostIndex = (ftpHostIndex + 1) % total
                    },
                    onCopy = { label, text, sensitive ->
                        copyFtpValue(context, label, text, sensitive)
                        scope.launch {
                            snackbarHostState.showSnackbar(
                                resources.getString(R.string.pc_ftp_copied, label),
                            )
                        }
                    },
                )
            }

            if (!showFtpPanel && (loading || downloadingPath != null)) {
                if (LocalReducedMotion.current) {
                    LinearProgressIndicator(progress = { 0.5f }, modifier = Modifier.fillMaxWidth())
                } else {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
            }

            if (!showFtpPanel) when {
                problem != null && !loading -> {
                    Text(
                        stringResource(problem ?: R.string.pc_files_error, device.name),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(vertical = 16.dp),
                    )
                }
                loading && entries.isEmpty() -> {
                    Text(
                        stringResource(R.string.pc_files_loading),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(vertical = 16.dp),
                    )
                }
                entries.isEmpty() && currentPath.isEmpty() -> {
                    // Quick-access folder list when root listing is empty.
                    LazyColumn(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(max = 380.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        val rootDefaults = quickFolders.drop(1)
                        items(rootDefaults, key = { it.first }) { (folderPath, label) ->
                            Surface(
                                shape = MaterialTheme.shapes.large,
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable(role = Role.Button) { currentPath = folderPath },
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 16.dp, vertical = 14.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Text(
                                        label,
                                        style = MaterialTheme.typography.titleSmall,
                                        modifier = Modifier.weight(1f),
                                    )
                                    Icon(
                                        painter = painterResource(NectarIcons.ChevronRight),
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(NectarIconSize.Sm),
                                    )
                                }
                            }
                        }
                    }
                }
                entries.isEmpty() -> {
                    Text(
                        stringResource(R.string.pc_files_empty),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(vertical = 16.dp),
                    )
                }
                else -> {
                    LazyColumn(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(max = 420.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        items(entries, key = { it.listKey() }) { entry ->
                            val isDir = entry.isDirectoryEntry()
                            val resolvedPath = entry.path.ifEmpty {
                                if (currentPath.isEmpty()) entry.name else "$currentPath/${entry.name}"
                            }
                            val isDownloading = downloadingPath == resolvedPath
                            val savedMessage = stringResource(R.string.pc_files_saved, entry.name)
                            val openActionLabel = stringResource(R.string.timeline_action_open)
                            val failedMessage = stringResource(R.string.pc_files_failed, entry.name)
                            Surface(
                                shape = MaterialTheme.shapes.large,
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable(
                                        enabled = downloadingPath == null,
                                        role = Role.Button,
                                    ) {
                                        if (isDir) {
                                            currentPath = resolvedPath
                                        } else {
                                            downloadingPath = resolvedPath
                                            onDownloadFile(resolvedPath, entry.name) { savedUri ->
                                                downloadingPath = null
                                                scope.launch {
                                                    if (savedUri != null) {
                                                        val res = snackbarHostState.showSnackbar(
                                                            message = savedMessage,
                                                            actionLabel = openActionLabel,
                                                            duration = SnackbarDuration.Short,
                                                        )
                                                        if (res == SnackbarResult.ActionPerformed) {
                                                            openSavedPcFile(context, savedUri, entry.name)
                                                        }
                                                    } else {
                                                        snackbarHostState.showSnackbar(
                                                            message = failedMessage,
                                                            duration = SnackbarDuration.Short,
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                    },
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 16.dp, vertical = 12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                                        Text(
                                            entry.name,
                                            style = MaterialTheme.typography.titleSmall,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        val meta = if (isDownloading) {
                                            stringResource(R.string.pc_files_downloading, entry.name)
                                        } else if (!isDir) {
                                            Formatter.formatShortFileSize(context, entry.size.toLong())
                                        } else {
                                            null
                                        }
                                        if (meta != null) {
                                            Spacer(Modifier.height(2.dp))
                                            Text(
                                                meta,
                                                style = MaterialTheme.typography.bodySmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                    if (isDir) {
                                        Icon(
                                            painter = painterResource(NectarIcons.ChevronRight),
                                            contentDescription = null,
                                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                            modifier = Modifier.size(NectarIconSize.Sm),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }

            SnackbarHost(hostState = snackbarHostState)
        }
    }
}

private fun openSavedPcFile(context: android.content.Context, uri: Uri, fileName: String) {
    runCatching {
        val mime = ReceivedFiles.mimeOf(fileName)
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, mime)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(Intent.createChooser(view, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

private fun copyFtpValue(
    context: android.content.Context,
    label: String,
    value: String,
    sensitive: Boolean,
) {
    val cm = context.getSystemService(android.content.ClipboardManager::class.java) ?: return
    val clip = android.content.ClipData.newPlainText(label, value).apply {
        if (sensitive) {
            val key = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
                android.content.ClipDescription.EXTRA_IS_SENSITIVE
            } else {
                "android.content.extra.IS_SENSITIVE"
            }
            description.extras = android.os.PersistableBundle().apply {
                putBoolean(key, true)
            }
        }
    }
    cm.setPrimaryClip(clip)
}

private fun formatFtpCertFingerprint(raw: String): String {
    val clean = raw.trim().uppercase(java.util.Locale.ROOT)
    if (clean.isEmpty()) return ""
    return clean.chunked(2).joinToString(":")
}

@Composable
private fun PcFtpDetailsCard(
    deviceName: String,
    loading: Boolean,
    result: PcFtpResult?,
    hostIndex: Int,
    onCycleHost: (Int) -> Unit,
    onCopy: (label: String, text: String, sensitive: Boolean) -> Unit,
) {
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                stringResource(R.string.pc_ftp_title),
                style = MaterialTheme.typography.titleMedium,
            )
            when {
                loading -> {
                    if (LocalReducedMotion.current) {
                        LinearProgressIndicator(progress = { 0.5f }, modifier = Modifier.fillMaxWidth())
                    } else {
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                }
                result?.info != null -> {
                    val info = result.info
                    val safeIdx = hostIndex.coerceIn(0, (info.hosts.size - 1).coerceAtLeast(0))
                    val host = info.hosts.getOrElse(safeIdx) { "" }
                    // Reconstruct URL strictly from validated components with
                    // percent-encoded credentials so a peer cannot inject
                    // authority delimiters (`@`, `#`, `?`, `:`) into the URL.
                    val scheme = if (info.requireTls) "ftpes" else "ftp"
                    val urlHost = if (host.contains(':')) "[$host]" else host
                    val encodedUser = Uri.encode(info.username)
                    val encodedPass = Uri.encode(info.password)
                    val url = "$scheme://$encodedUser:$encodedPass@$urlHost:${info.port}"
                    val formattedFp = formatFtpCertFingerprint(info.certFingerprint)
                    Text(
                        if (info.requireTls) {
                            stringResource(R.string.pc_ftp_protocol_ftps)
                        } else {
                            stringResource(R.string.pc_ftp_protocol_plain_warning)
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = if (info.requireTls) {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        } else {
                            MaterialTheme.colorScheme.error
                        },
                    )
                    val hostLabel = stringResource(R.string.pc_ftp_host)
                    val portLabel = stringResource(R.string.pc_ftp_port)
                    val userLabel = stringResource(R.string.pc_ftp_username)
                    val passLabel = stringResource(R.string.pc_ftp_password)
                    val fpLabel = stringResource(R.string.pc_ftp_cert_fingerprint)
                    val urlLabel = stringResource(R.string.pc_ftp_url)

                    FtpFieldRow(hostLabel, host, onCopy = { onCopy(hostLabel, host, false) })
                    FtpFieldRow(portLabel, info.port.toString(), onCopy = { onCopy(portLabel, info.port.toString(), false) })
                    FtpFieldRow(userLabel, info.username, onCopy = { onCopy(userLabel, info.username, false) })
                    FtpFieldRow(passLabel, info.password, onCopy = { onCopy(passLabel, info.password, true) })
                    if (info.requireTls && formattedFp.isNotEmpty()) {
                        FtpFieldRow(
                            label = fpLabel,
                            value = formattedFp,
                            maxLines = 4,
                            onCopy = { onCopy(fpLabel, formattedFp, false) },
                        )
                        Text(
                            stringResource(R.string.pc_ftp_cert_verify_hint),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }

                    if (info.folders.isNotEmpty()) {
                        Text(
                            stringResource(R.string.pc_ftp_folders, info.folders.joinToString(", ")),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        FilledTonalButton(
                            onClick = { onCopy(urlLabel, url, true) },
                            modifier = Modifier.weight(1f),
                        ) {
                            ButtonLabel(stringResource(R.string.pc_ftp_copy_url))
                        }
                        if (info.hosts.size > 1) {
                            OutlinedButton(onClick = { onCycleHost(info.hosts.size) }) {
                                ButtonLabel(stringResource(R.string.pc_ftp_other_address))
                            }
                        }
                    }
                }
                else -> {
                    Text(
                        stringResource(result?.problem ?: R.string.pc_ftp_not_enabled, deviceName),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun FtpFieldRow(
    label: String,
    value: String,
    maxLines: Int = 1,
    onCopy: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                label,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                value,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = maxLines,
                overflow = TextOverflow.Ellipsis,
            )
        }
        TextButton(onClick = onCopy) {
            Text(stringResource(R.string.clipboard_history_copy))
        }
    }
}

// The PC card's buttons sit two to a row, so the default 24 dp side padding
// leaves too little room for labels like "Browse PC files" on narrow phones.
internal val CardButtonPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 12.dp, vertical = 8.dp)

// One line that shrinks a little on narrow phones or with large font sizes
// before it would ever cut a word off.
@Composable
internal fun ButtonLabel(text: String) {
    val size = LocalTextStyle.current.fontSize.takeIf { it.isSpecified } ?: 14.sp
    Text(
        text,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        autoSize = TextAutoSize.StepBased(minFontSize = 11.sp, maxFontSize = size, stepSize = 0.5.sp),
    )
}

/** The localized fallback label for a queue item whose title is empty. */
private fun queueKindLabel(kind: FfiQueueKind): Int = when (kind) {
    FfiQueueKind.CLIPBOARD -> R.string.queue_kind_clipboard
    FfiQueueKind.CLIPBOARD_IMAGE -> R.string.queue_kind_clipboard_image
    FfiQueueKind.FILES -> R.string.queue_kind_files
    FfiQueueKind.FOLDER -> R.string.queue_kind_folder
    FfiQueueKind.LINK -> R.string.queue_kind_link
    FfiQueueKind.HANDOFF_DOCUMENT -> R.string.queue_kind_document
    FfiQueueKind.RECORDING -> R.string.queue_kind_recording
    FfiQueueKind.TASK_NOTIFY -> R.string.queue_kind_task_alert
    FfiQueueKind.CAMERA_REQUEST -> R.string.queue_kind_camera_request
}
