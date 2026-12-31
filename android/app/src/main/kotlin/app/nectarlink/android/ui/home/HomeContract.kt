// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.PcFolder
import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.android.mirror.MirrorSession
import app.nectarlink.android.recorder.RecorderSession
import app.nectarlink.android.webcam.WebcamRequest
import app.nectarlink.android.webcam.WebcamSession
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.DeckState
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import app.nectarlink.services.client.NectarlinkServiceContract

// What Home shows and what it can do: HomeScreen's contract (S-HOME).
//
// Home reads no CoreState. HomeRoute maps the core's state to these slices with the pure
// selectors below and collects each through distinctUntilChanged, so a change Home
// doesn't show reaches no Home composable. What changes many times a second (transfer
// progress, a queued file's bytes, the recording clock, what plays and where it is) is kept
// out of [HomeUiState] and read through [HomeLiveState] only by the card that shows it.

/** The paired devices, and the names Home shows for any device. */
@Immutable
data class HomeDevicesSlice(
    val devices: List<Device> = emptyList(),
    val ringingDevices: Set<String> = emptySet(),
    /** The name of the device making this phone ring, "" if it has none; null when none is. */
    val ringingFrom: String? = null,
    /** What CoreState.nameOf gives for each ID it knows: paired, then discovered, then LocalSend. */
    val names: Map<String, String> = emptyMap(),
) {
    fun device(id: String): Device? = devices.firstOrNull { it.id == id }

    fun nameOf(id: String): String? = names[id]
}

/** What this phone may do: the setup card, the setup prompts and the mirror banner read these. */
@Immutable
data class HomeAccessSlice(
    val backgroundUnrestricted: Boolean = true,
    val closedOften: Boolean = false,
    val notificationAccess: Boolean = false,
    val inputAccess: Boolean = false,
    val assistBlocked: Boolean = false,
    /** Elevated can be set up on this phone ([CoreState.elevatedOffered]). */
    val elevatedOffered: Boolean = true,
    val elevated: Boolean = false,
    /** Clipboard sync through Elevated or the system service. */
    val clipboardSync: Boolean = false,
    /** Input injection through Elevated or the system service. */
    val inputInjection: Boolean = false,
    val smsAccess: Boolean = false,
    val callAccess: Boolean = false,
    val contactsAccess: Boolean = false,
    val photoAccess: Boolean = false,
    val localNetwork: Boolean = true,
    val remoteInputRequested: Boolean = false,
    val usbOnly: Boolean = false,
    val storageAllFilesAccess: Boolean = false,
    val storageHasSafFolders: Boolean = false,
)

/** What a PC asked of this phone and waits on. */
@Immutable
data class HomeRequestsSlice(
    val keyboardFromPc: Set<String> = emptySet(),
    val webcamRequest: WebcamRequest? = null,
    val micRequestFrom: String? = null,
    val storageRequestedFrom: String? = null,
)

@Immutable
data class HomeClipboardSlice(
    val enabled: Boolean = true,
    val history: List<ClipboardHistoryEntry> = emptyList(),
)

@Immutable
data class HomeTimelineSlice(
    /** The newest of it; Timeline's own page reads the rest. */
    val entries: List<TimelineEntry> = emptyList(),
)

@Immutable
data class HomeLocalSendSlice(
    val enabled: Boolean = false,
    val peers: List<LocalSendPeer> = emptyList(),
    /** Paired devices that answer LocalSend too: not listed, and the card says why. */
    val pairedHidden: Int = 0,
)

/** How much is waiting to send, without its progress ([HomeSendQueueSlice] has that). */
@Immutable
data class HomeQueueSummary(
    /** What the send queue's card lists ([sendQueueCardItems]). */
    val cardCount: Int = 0,
    /** Clips waiting for a PC, newest first, for their notice ([pendingClipsNewestFirst]). */
    val pendingClips: List<QueueItemUi> = emptyList(),
)

/** Everything Home shows from the core's state that changes at a human pace. */
@Immutable
data class HomeUiState(
    val devices: HomeDevicesSlice = HomeDevicesSlice(),
    val access: HomeAccessSlice = HomeAccessSlice(),
    val requests: HomeRequestsSlice = HomeRequestsSlice(),
    val clipboard: HomeClipboardSlice = HomeClipboardSlice(),
    val timeline: HomeTimelineSlice = HomeTimelineSlice(),
    val localSend: HomeLocalSendSlice = HomeLocalSendSlice(),
    val queue: HomeQueueSummary = HomeQueueSummary(),
    /** How many transfers the Transfers card lists; their progress is in [HomeTransfersSlice]. */
    val transferCount: Int = 0,
)

/** The Transfers card: every transfer with its progress, and the names of their devices. */
@Immutable
data class HomeTransfersSlice(
    val transfers: List<Transfer> = emptyList(),
    /** CoreState.nameOf for each transfer's device, "" where it knows none. */
    val names: Map<String, String> = emptyMap(),
    /** More than one paired device: a running transfer says which one it's with. */
    val namePeers: Boolean = false,
)

/** The send queue's card: its items and the outgoing transfers that show their progress. */
@Immutable
data class HomeSendQueueSlice(
    /** The whole queue, clips and what Transfers shows included: the card's actions tell them apart. */
    val items: List<QueueItemUi> = emptyList(),
    /** What the card lists ([sendQueueCardItems]). */
    val cardItems: List<QueueItemUi> = emptyList(),
    /** The running or waiting outgoing transfers, which a queued file's row shows. */
    val activeOutgoing: List<Transfer> = emptyList(),
    /** More than one paired device: each row names its own. */
    val showPeerChip: Boolean = false,
)

/** Selects [HomeUiState] from the core's state. Pure: equal inputs give equal slices. */
fun homeUiState(state: CoreState): HomeUiState = HomeUiState(
    devices = HomeDevicesSlice(
        devices = state.devices,
        ringingDevices = state.ringingDevices,
        ringingFrom = state.ringingFrom,
        names = homeNames(state),
    ),
    access = homeAccessSlice(state),
    requests = HomeRequestsSlice(
        keyboardFromPc = state.keyboardFromPc,
        webcamRequest = state.webcamRequest,
        micRequestFrom = state.micRequestFrom,
        storageRequestedFrom = state.storageRequestedFrom,
    ),
    clipboard = HomeClipboardSlice(
        enabled = state.clipboardHistoryEnabled,
        history = state.clipboardHistory,
    ),
    timeline = HomeTimelineSlice(
        entries = state.timeline,
    ),
    localSend = HomeLocalSendSlice(
        enabled = state.localsendEnabled,
        peers = state.localsendPeers,
        pairedHidden = state.localsendPairedHidden,
    ),
    queue = HomeQueueSummary(
        cardCount = sendQueueCardItems(state.sendQueue, state.transfers).size,
        pendingClips = pendingClipsNewestFirst(state.sendQueue),
    ),
    transferCount = transferCardItems(state.sendQueue, state.transfers).size,
)

/** Selects what this phone may do, for the setup card and prompts. */
fun homeAccessSlice(state: CoreState): HomeAccessSlice = HomeAccessSlice(
    backgroundUnrestricted = state.backgroundUnrestricted,
    closedOften = state.closedOften,
    notificationAccess = state.notificationAccess,
    inputAccess = state.inputAccess,
    assistBlocked = state.assistBlocked,
    elevatedOffered = state.elevatedOffered,
    elevated = state.elevated,
    clipboardSync = state.hasElevatedCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC),
    inputInjection = state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION),
    smsAccess = state.smsAccess,
    callAccess = state.callAccess,
    contactsAccess = state.contactsAccess,
    photoAccess = state.photoAccess,
    localNetwork = state.localNetwork,
    remoteInputRequested = state.remoteInputRequested,
    usbOnly = state.usbOnly,
    storageAllFilesAccess = state.storageAllFilesAccess,
    storageHasSafFolders = state.storageSafFolders.isNotEmpty(),
)

/** Selects the Transfers card's slice. */
fun homeTransfersSlice(state: CoreState): HomeTransfersSlice {
    val transfers = transferCardItems(state.sendQueue, state.transfers)
    return HomeTransfersSlice(
        transfers = transfers,
        names = transfers.map { it.deviceId }.distinct().associateWith { state.nameOf(it).orEmpty() },
        namePeers = state.devices.size > 1,
    )
}

/** Selects the send queue card's slice. */
fun homeSendQueueSlice(state: CoreState): HomeSendQueueSlice = HomeSendQueueSlice(
    items = state.sendQueue,
    cardItems = sendQueueCardItems(state.sendQueue, state.transfers),
    activeOutgoing = state.transfers.filter { it.isActiveOutgoing() },
    showPeerChip = state.devices.size > 1,
)

/**
 * The Now playing card: every PC's players and this phone's, in the order it shows them
 * ([mediaEntries]). Changes as a player plays on, so only that card reads it.
 */
@Immutable
internal data class HomeNowPlayingSlice(
    val entries: List<MediaEntry> = emptyList(),
)

/** Selects the Now playing card's slice. Pure: equal players and deck states give equal slices. */
internal fun homeNowPlayingSlice(
    pc: List<PcMedia.Player>,
    phone: PhoneMedia.Players,
    deckStates: Map<String, DeckState?>,
): HomeNowPlayingSlice = HomeNowPlayingSlice(mediaEntries(pc, phone, deckStates))

/** Each paired device's deck state, which the Now playing card shows a PC's volume and output from. */
internal fun homeDeckStates(state: CoreState): Map<String, DeckState?> =
    state.devices.associate { it.id to it.deckState }

/** Sending, and running or waiting: what a queued file's row follows. */
internal fun Transfer.isActiveOutgoing(): Boolean =
    direction == TransferDirection.OUTGOING &&
        (status is TransferStatus.Running || status is TransferStatus.Waiting)

/** CoreState.nameOf for every ID it knows (paired, discovered, LocalSend), as a map. */
private fun homeNames(state: CoreState): Map<String, String> {
    val ids = LinkedHashSet<String>()
    state.devices.forEach { ids += it.id }
    state.discovered.forEach { ids += it.id }
    state.localsendPeers.forEach { ids += it.id }
    return buildMap<String, String> { ids.forEach { id -> state.nameOf(id)?.let { put(id, it) } } }
}

/**
 * The fast-changing parts of Home. Each is read only inside the card or banner that shows
 * it, so a change recomposes that card and nothing else.
 */
@Stable
class HomeLiveState internal constructor(
    transfers: State<HomeTransfersSlice>,
    sendQueue: State<HomeSendQueueSlice>,
    recorder: State<RecorderSession>,
    nowPlaying: State<HomeNowPlayingSlice>,
) {
    val transfers: HomeTransfersSlice by transfers
    val sendQueue: HomeSendQueueSlice by sendQueue
    /** The recording, as often as its clock changes (once a second). */
    val recorder: RecorderSession by recorder
    /** What plays, with each player's position: read only by the Now playing card. */
    internal val nowPlaying: HomeNowPlayingSlice by nowPlaying
    /** Whether anything plays (the card's auto-hide): changes only when that does, not as players play on. */
    val hasMedia: Boolean by derivedStateOf { this.nowPlaying.entries.isNotEmpty() }
}

/** What streams from this phone now. The recorder's clock is in [HomeLiveState.recorder]. */
@Immutable
data class HomeSessions(
    val mirror: MirrorSession = MirrorSession(),
    /** The phone or tablet that sees this screen, if one does (#1775). */
    val shownTo: app.nectarlink.android.mirror.PhoneScreenShare.Question? = null,
    val webcam: WebcamSession = WebcamSession(),
    /** Whether the recorder is on: its banner is there. */
    val recorderActive: Boolean = false,
    /** The PC this phone's microphone streams to, if any. */
    val micStreamingTo: String? = null,
)

/** The one-at-a-time cards: What's new, trying Hive, Discord, and background connection off. */
@Immutable
data class HomeNotices(
    val showWhatsNewGuideBanner: Boolean = false,
    val showHiveInvite: Boolean = false,
    val showCommunityInvite: Boolean = false,
    val backgroundServiceEnabled: Boolean = true,
)

/** Cards Home places but doesn't own. */
@Immutable
data class HomeSlots(
    /** The crash card, when there's a crash to offer to report. */
    val crashCard: (@Composable () -> Unit)? = null,
    /** The update card, when there's an update (never in store builds, which update themselves). */
    val updateCard: (@Composable () -> Unit)? = null,
)

/** The paired devices' own controls. */
@Immutable
data class HomeDeviceActions(
    val onRing: (id: String, on: Boolean) -> Unit,
    val onStopRinging: () -> Unit,
    val onPower: (pcId: String, sleep: Boolean) -> Unit,
    val onUnlock: (pcId: String) -> Unit,
    val onHibernate: (pcId: String) -> Unit,
    val onShutdown: (pcId: String) -> Unit = {},
    val onRestart: (pcId: String) -> Unit,
    val onScreenOff: (pcId: String) -> Unit = {},
    val onPhoneSoundOnPc: (pcId: String) -> Unit = {},
    val onWake: (pcId: String) -> Unit,
    val onSetReconnect: (pcId: String, on: Boolean) -> Unit,
    val onSetPcAudio: (pcId: String, volume: Int?, muted: Boolean?) -> Unit = { _, _, _ -> },
    val onSetPcRadio: (pcId: String, wifi: Boolean?, bluetooth: Boolean?) -> Unit = { _, _, _ -> },
    val onSetPcBrightness: (pcId: String, display: String, brightness: Int) -> Unit = { _, _, _ -> },
    val onStopKeyboardFromPc: (pcId: String) -> Unit = {},
)

/** The screens Home opens. */
@Immutable
data class HomeOpenActions(
    val onPairNew: () -> Unit,
    val onRemote: (pcId: String) -> Unit,
    val onDeck: (pcId: String) -> Unit,
    val onDesk: (pcId: String) -> Unit = {},
    val onRecord: (pcId: String) -> Unit,
    val onWebcam: (pcId: String) -> Unit = {},
    /** Opens the chat with a paired device (#698). */
    val onChat: (deviceId: String) -> Unit = {},
    val onOpenClipboardHistory: () -> Unit = {},
    val onOpenTimeline: () -> Unit = {},
    val onOpenWhatsNew: () -> Unit = {},
    val onOpenFeaturesGuide: () -> Unit = {},
    val onOpenWalkthrough: () -> Unit = {},
)

/** Files: sending, browsing a PC's, and LocalSend. */
@Immutable
data class HomeFileActions(
    val onSendFiles: (pcId: String, uris: List<Uri>) -> Unit,
    val onSendFolder: (pcId: String, tree: Uri) -> Unit,
    val onListPcFiles: (pcId: String, path: String, onResult: (PcFolder) -> Unit) -> Unit = { _, _, onResult ->
        onResult(PcFolder(emptyList()))
    },
    val onDownloadPcFile: (pcId: String, remotePath: String, onStarted: (Boolean) -> Unit) -> Unit =
        { _, _, onStarted -> onStarted(false) },
    val onRefreshLocalSend: () -> Unit = {},
    /** The user agreed to send to a LocalSend device that doesn't encrypt: for the next send. */
    val onAllowUnencryptedLocalSend: (id: String) -> Unit = {},
)

/** The Transfers and send queue cards. */
@Immutable
data class HomeTransferActions(
    val onCancelTransfer: (id: String) -> Unit,
    val onPauseTransfer: (id: String) -> Unit = {},
    val onResumeTransfer: (id: String) -> Unit = {},
    val onAcceptTransfer: (id: String) -> Unit = {},
    /** Takes the finished transfers off Home's Transfers card. */
    val onClearFinishedTransfers: () -> Unit = {},
    val onCancelQueueItem: (id: String) -> Unit = {},
    val onCancelAllQueueItems: () -> Unit = {},
    val onRetryQueueItem: (id: String) -> Unit = {},
    val onClearFinishedQueueItems: () -> Unit = {},
)

/** What streams from this phone, and the requests to start something. */
@Immutable
data class HomeSessionActions(
    val onStopMirror: () -> Unit = {},
    val onStopShowing: () -> Unit = {},
    val onOpenWebcam: (pcId: String) -> Unit = {},
    val onStopWebcam: () -> Unit = {},
    val onOpenRecorder: (pcId: String) -> Unit = {},
    val onStopRecorder: () -> Unit = {},
    val onStartMic: (pcId: String) -> Unit = {},
    val onStopMic: () -> Unit = {},
    val onDeclineMicRequest: (pcId: String) -> Unit = {},
    val onAllowStorage: (pcId: String) -> Unit = {},
    val onDismissStorageRequest: () -> Unit = {},
    val onAcceptWebcamRequest: (WebcamRequest) -> Unit = {},
    val onDismissWebcamRequest: () -> Unit = {},
)

/** The one-at-a-time cards' buttons. */
@Immutable
data class HomeNoticeActions(
    val onDismissWhatsNewGuide: () -> Unit = {},
    val onTryHive: () -> Unit = {},
    val onDismissHiveInvite: () -> Unit = {},
    val onJoinDiscord: () -> Unit = {},
    val onDismissCommunityInvite: () -> Unit = {},
    val onTurnOnBackgroundService: () -> Unit = {},
)

/** What Home tells the screen around it. */
@Immutable
data class HomeHostActions(
    val onRefresh: () -> Unit,
    val onAccessChanged: () -> Unit,
    val onHighlightConsumed: () -> Unit = {},
    val onEditingChange: (Boolean) -> Unit = {},
    val onShowUndoSnackbar: (message: String, undoLabel: String, onUndo: () -> Unit) -> Unit = { _, _, _ -> },
    /** Remembers the device chosen on Home (#1469). */
    val onSelectDevice: (String) -> Unit = {},
)

/** Everything Home can do, grouped by purpose. */
@Immutable
data class HomeActions(
    val host: HomeHostActions,
    val devices: HomeDeviceActions,
    val open: HomeOpenActions,
    val files: HomeFileActions,
    val transfers: HomeTransferActions,
    val sessions: HomeSessionActions = HomeSessionActions(),
    val notices: HomeNoticeActions = HomeNoticeActions(),
)
