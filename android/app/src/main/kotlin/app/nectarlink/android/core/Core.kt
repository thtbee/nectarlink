// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.service.notification.NotificationListenerService
import android.util.Log
import android.net.Uri
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.audio.PcSpeakerPlayer
import app.nectarlink.android.clipboard.AutoClipboardImage
import app.nectarlink.android.clipboard.ClipboardNotifications
import app.nectarlink.android.clipboard.ClipboardSaver
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.clipboard.StartupClipboardSync
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.android.files.OutgoingFiles
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.files.TransferNotifications
import app.nectarlink.android.files.TransferPower
import app.nectarlink.android.R
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.notifications.PcNotificationPoster
import app.nectarlink.android.calls.CallAudioService
import app.nectarlink.android.calls.CallAudioTest
import app.nectarlink.android.calls.CallCompanion
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.companion.PcCompanion
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.AppWindows
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.recorder.DeliveryState
import app.nectarlink.android.recorder.RecordingsStore
import app.nectarlink.android.recorder.SavedRecording
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.service.PcAutoStart
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.MirrorService
import app.nectarlink.android.mirror.PcSoundVolume
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.webcam.WebcamRequests
import app.nectarlink.android.webcam.WebcamService
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.Event
import app.nectarlink.core.EventListener
import app.nectarlink.core.FileToSend
import app.nectarlink.core.MirrorStream
import app.nectarlink.core.Link
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.NodeOptions
import app.nectarlink.core.Notification
import app.nectarlink.core.PairingFailure
import app.nectarlink.core.PcUnlockRefusal
import app.nectarlink.core.PowerLevel
import app.nectarlink.core.RecordingMarker
import app.nectarlink.core.RelayEdit
import app.nectarlink.core.RelayEditResult
import app.nectarlink.core.RelayProbe
import app.nectarlink.core.RelaySnapshot
import app.nectarlink.core.RemoteStorageEntry
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.TimelinePage
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import app.nectarlink.core.initLogging
import app.nectarlink.android.files.transferTitle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The app's single connection to `nectarlink-core`. Owns the node, folds
 * its events into [state], feeds it the phone's battery and network
 * changes, and runs commands for the UI.
 */
@androidx.compose.runtime.Stable
class Core(context: Context, private val scope: CoroutineScope) : EventListener {
    private val context = context.applicationContext.also { PhoneClipboard.init(it) }
    private val ringer = Ringer(this.context)
    private val pcNotificationPoster = PcNotificationPoster(this.context)
    private val pcSpeakerPlayer = PcSpeakerPlayer().also {
        it.bufferMs = app.nectarlink.android.ui.Preferences.pcSoundBufferMs(context)
    }

    /** Whether PC audio is currently playing through this phone's speaker ("Phone as speaker"). */
    val isPcSpeakerPlaying: Boolean
        get() = pcSpeakerPlayer.playing.value

    /** How much of the PC's sound to hold before playing it (#321). */
    fun setPcSoundBufferMs(ms: Int) {
        pcSpeakerPlayer.bufferMs = ms
    }
    /** What plays on this phone, for PCs (needs notification access), and for the media center (#536). */
    val phoneMedia = PhoneMedia(this.context) { players ->
        // The phone's own playback keeps its volume buttons (#643).
        pcMedia.phonePlaying(players.any { it.playing })
        // While the phone's sound plays on a PC, a player starting takes the keys back (#1043).
        PcSoundVolume.phonePlaying(players.filter { it.playing }.map { it.id }.toSet())
        syncActiveMediaColor()
        enqueueNotificationOp { it.mediaChanged(players) }
    }
    private val platform = PhonePlatform(
        this.context,
        ringer,
        phoneMedia,
        onLink = { pc, url -> LinkNotifications.show(this.context, _state.value.nameOf(pc).orEmpty(), url) },
        onMic = { pc ->
            // Asked on Home too, so it's seen with notifications off or while the app is open.
            _state.update { it.copy(micRequestFrom = pc) }
            app.nectarlink.android.mic.MicRequests.show(this.context, pc, _state.value.nameOf(pc).orEmpty())
            PcAutoStart.tryStart(this.context, PcAutoStart.Kind.MIC, pc)
            true
        },
        onMicStop = { pc -> clearMicRequest(pc) },
        onWatch = { pc, player, title, file ->
            app.nectarlink.android.media.WatchOffers.show(
                this.context,
                pc,
                _state.value.nameOf(pc).orEmpty(),
                player,
                title,
                file,
            )
        },
        onTask = { pc, task ->
            app.nectarlink.android.notifications.TaskNotifications.show(
                this.context,
                pc,
                _state.value.nameOf(pc).orEmpty(),
                task,
            )
        },
        calls = { calls },
        appCalls = { appCalls },
        contacts = { contacts },
        sms = { sms },
        toggles = { toggles },
        storage = { storage },
        onMirror = { pc, request ->
            MirrorRequests.show(this.context, request, _state.value.nameOf(pc).orEmpty())
        },
        onWebcam = { pc, request ->
            val session = WebcamService.session.value
            val updated = session.active && session.pcId == pc &&
                WebcamService.start(this.context, pc, request.height, request.fps, request.camera)
            if (!updated) {
                _state.update { it.copy(webcamRequest = request) }
                WebcamRequests.show(this.context, request, _state.value.nameOf(pc).orEmpty())
                PcAutoStart.tryStart(this.context, PcAutoStart.Kind.WEBCAM, pc)
            }
            true
        },
        appWindows = AppWindows(
            this.context,
            scope,
            open = { pc -> mirrorOpen(pc) },
            ended = { pc, session, reason -> node?.mirrorEnd(pc, session, reason) },
            nameOf = { pc -> _state.value.nameOf(pc).orEmpty() },
        ),
        nameOf = { pc -> _state.value.nameOf(pc).orEmpty() },
        onKeyboardFromPc = { pc, on -> setKeyboardFromPc(pc, on) },
        onClipboardSynced = { startupClipboardGate.onLiveActivity(Elevated.helperGeneration) },
        isLocalHistoryCopy = { copyingClipboardHistory.get() == true },
        onClipboardTextReceived = { pendingClipboardImage.set(null) },
        onClipboardImageReceived = { fileName, mime ->
            pendingClipboardImage.set(PendingClipboardImage(fileName, mime, System.currentTimeMillis()))
        },
        onAppWindowInputBlocked = { pc, session -> notifyInputBlocked(pc, session) },
    )
    private val storage = PhoneStorage(this.context) { path ->
        enqueueNotificationOp { it.storageChanged(path) }
    }
    private val bluetoothLink = app.nectarlink.android.bluetooth.BluetoothLink(this.context) {
        scope.launch(Dispatchers.Default) { refreshBluetoothLinkStatus() }
    }

    /** The Bluetooth link status last written to the activity log. */
    private val loggedBluetoothLinkStatus =
        java.util.concurrent.atomic.AtomicReference<app.nectarlink.android.bluetooth.BluetoothLinkStatus?>(null)
    private val toggles = PhoneToggles(
        this.context,
        onChanged = { state ->
            enqueueNotificationOp { node ->
                runCatching { node.togglesChanged(state) }.onFailure { Log.i(TAG, "toggles weren't reported", it) }
            }
        },
        onCapabilitiesChanged = { refreshNotificationAccess() },
    )
    private val sms = PhoneSms(this.context) {
        enqueueNotificationOp { it.smsChanged(null) }
    }
    // A new home-screen wallpaper: the PCs that show it get it again (docs/protocol/wallpaper.md).
    private val wallpaper = app.nectarlink.android.wallpaper.PhoneWallpaper(this.context) {
        enqueueNotificationOp { it.wallpaperChanged() }
    }
    private val calls = PhoneCalls(
        this.context,
        onChange = { call ->
            enqueueNotificationOp { node ->
                runCatching { node.callChanged(call) }.onFailure { Log.i(TAG, "a call wasn't reported", it) }
            }
        },
        onLogChanged = {
            enqueueNotificationOp { it.callLogChanged() }
        },
    )
    /** Calls in other apps (WhatsApp, Signal...), reported like the phone's own (#434). */
    internal val appCalls = app.nectarlink.android.calls.AppCalls(this.context) { call ->
        enqueueNotificationOp { node ->
            runCatching { node.callChanged(call) }.onFailure { Log.i(TAG, "an app call wasn't reported", it) }
        }
    }
    private val contacts = PhoneContacts(this.context) {
        enqueueNotificationOp { it.contactsChanged() }
    }
    private val photos = RecentPhotos(
        this.context,
        onPhoto = { photo ->
            enqueueNotificationOp { node ->
                runCatching { node.photoTaken(photo) }.onFailure { Log.i(TAG, "a new photo wasn't announced", it) }
            }
        },
        onScreenshot = ::onScreenshot,
        onChanged = {
            enqueueNotificationOp { it.photosChanged() }
        },
    )

    /** What plays on the PCs, in Android's media controls. */
    val pcMedia = PcMedia(
        context = this.context,
        scope = scope,
        onSeedColorChanged = { syncActiveMediaColor() },
        setPcAudio = { pc, volume, muted, keys -> setPcAudio(pc, volume, muted, byKeys = keys) },
    ) { pc, player, action, position ->
        command { it.mediaCommand(pc, player, action, position) }
    }.also {
        it.volumeKeys(app.nectarlink.android.ui.Preferences.isVolumeKeysControlPcEnabled(this.context))
        it.showNotification(app.nectarlink.android.ui.Preferences.isPcMediaNotificationEnabled(this.context))
    }

    private fun syncActiveMediaColor() {
        val nextColor = phoneMedia.activeSeedColor ?: pcMedia.activeSeedColor
        if (_state.value.activeMediaColor != nextColor) {
            _state.update { if (it.activeMediaColor != nextColor) it.copy(activeMediaColor = nextColor) else it }
        }
        accent.updateMediaColor(nextColor)
    }
    /**
     * Notification changes, in order: a removal must never overtake the post
     * it removes. Runs once the node is up.
     */
    private val notificationOps = Channel<suspend (NectarlinkNode) -> Unit>(Channel.UNLIMITED)

    /**
     * Remote input for PCs, sent one after another: a button's release must
     * never overtake its press (or the PC's button would stay down), nor a
     * laser update its "off".
     */
    private val remoteOps = Channel<suspend (NectarlinkNode) -> Unit>(Channel.UNLIMITED)

    private val opsLock = Any()
    // Guarded by opsLock and cleared when the current core run stops.
    private var lastPcMirrorRequest: Job? = null
    @Volatile private var isRunning = false

    private fun enqueueNotificationOp(op: suspend (NectarlinkNode) -> Unit) {
        synchronized(opsLock) {
            if (isRunning && node != null) {
                notificationOps.trySend(op)
            }
        }
    }

    private fun enqueueRemoteOp(op: suspend (NectarlinkNode) -> Unit) {
        synchronized(opsLock) {
            if (isRunning && node != null) {
                remoteOps.trySend(op)
            }
        }
    }

    private val _state = MutableStateFlow(CoreState())
    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 8)
    private val _queuedNotices = MutableSharedFlow<OfflineQueuedNotice>(extraBufferCapacity = 8)
    private val _clipSuggestions = MutableSharedFlow<ClipSuggestionNotice>(extraBufferCapacity = 4)
    private val _reportLogs = MutableSharedFlow<String>(extraBufferCapacity = 4)
    private val _timelineRevision = MutableStateFlow(0)
    private val _chatUnsupported = MutableStateFlow<Set<String>>(emptySet())
    private val copyingClipboardHistory = ThreadLocal<Boolean>()
    private val pendingClipboardImage = java.util.concurrent.atomic.AtomicReference<PendingClipboardImage?>(null)
    @Volatile private var node: NectarlinkNode? = null
    /** Listens for the PCs' beacons while the node runs (#862). */
    @Volatile private var proximityMonitor: app.nectarlink.android.proximity.ProximityMonitor? = null

    /** The session each PC was last seen connected through ([LinkChanges.sameConnection]). */
    private val sessionEpochs = java.util.concurrent.ConcurrentHashMap<String, ULong>()
    @Volatile private var screenInteractive: Boolean =
        this.context.getSystemService(android.os.PowerManager::class.java)?.isInteractive != false
    @Volatile private var startJob: Job? = null
    @Volatile private var runJob: Job? = null
    @Volatile private var runScope: CoroutineScope? = null
    @Volatile private var networkChange: Job? = null
    private val lifecycleMutex = Mutex()
    private val startGuard = StartGuard()
    @Volatile private var activeStartSeq = 0
    private val wakeTimers = java.util.concurrent.ConcurrentHashMap<String, Job>()
    /** Per PC gone offline: takes down its running tasks if it stays away. */
    private val taskTimers = java.util.concurrent.ConcurrentHashMap<String, Job>()

    @Volatile private var lastBattery: app.nectarlink.core.Battery? = null
    @Volatile private var lastSignal: SignalSnapshot = SignalSnapshot()
    @Volatile private var lastReportedBattery: app.nectarlink.core.Battery? = null

    private fun pushBatteryAndSignal() {
        val base = lastBattery ?: return
        val sig = lastSignal
        // The phone's own charging limits, so its PCs alert at the same levels (#1219).
        val limits = app.nectarlink.android.notifications.BatteryLimits.current(context)
        val merged = base.copy(
            cellBars = sig.cellBars,
            cellType = sig.cellType,
            wifiBars = sig.wifiBars,
            unplugAt = limits.unplugAtForPc?.toUByte(),
            plugInAt = limits.plugInAtForPc?.toUByte(),
        )
        if (merged != lastReportedBattery) {
            lastReportedBattery = merged
            node?.let { scope.launch { it.updateBattery(merged) } }
        }
    }

    private val battery = BatteryMonitor(this.context) { battery ->
        lastBattery = battery
        app.nectarlink.android.notifications.PhoneBatteryAlerts.onBattery(context, battery)
        pushBatteryAndSignal()
    }
    private val signal = SignalMonitor(this.context) { snapshot ->
        val hadWifi = lastSignal.wifiBars != null
        val hasWifi = snapshot.wifiBars != null
        lastSignal = snapshot
        pushBatteryAndSignal()
        if (hadWifi != hasWifi && (hasWifi || _state.value.awayMode)) {
            node?.let { scope.launch { runCatching { it.networkChanged() } } }
        }
    }
    private val accent = AccentMonitor(this.context) { seed ->
        node?.let { scope.launch { runCatching { it.updateAccent(seed) } } }
    }
    private val reconnect = ReconnectPolicy(this.context)
    private var lastNetwork: String? = null

    /** What [applyDialing] last found. Written on [dialing]. */
    @Volatile private var links = LocalLinks.UNKNOWN

    /** The mDNS addresses the running node was given, or null for a node not told yet. */
    @Volatile private var mdnsTold: List<String>? = null
    private var giveUpCheck: Job? = null

    /** Whether the phone's own network changed since the last settled burst, not just its tethering. */
    private val defaultNetworkChanged = AtomicBoolean(false)

    private val network: NetworkMonitor = NetworkMonitor(this.context) { defaultNetwork ->
        if (defaultNetwork) defaultNetworkChanged.set(true)
        // Network callbacks come in bursts; tell the core once they settle.
        networkChange?.cancel()
        networkChange = scope.launch {
            delay(150)
            val rechecked = withContext(dialing) { applyDialing() }
            // Tethering alone is handled: applyDialing asked the core to look
            // again if its addresses changed.
            if (!defaultNetworkChanged.getAndSet(false)) return@launch
            val currentLinks = links
            val currentState = _state.value
            if (LocalLinks.shouldRecheckNetwork(currentLinks, currentState.awayMode, rechecked)) {
                runCatching { node?.networkChanged() }
            }
            // A new Wi-Fi network turns wireless debugging off; Elevated turns it back on.
            if (!Elevated.running && currentLinks.wifi) Elevated.onNetworkChanged()
        }
    }

    // Android drops multicast (local discovery) unless a lock is held. The
    // connection service holds one while paired; this one covers pairing.
    private val pairingMulticast: WifiManager.MulticastLock? by lazy {
        this.context.getSystemService(WifiManager::class.java)
            ?.createMulticastLock("nectarlink-pairing")
            ?.apply { setReferenceCounted(false) }
    }

    // Holds a multicast lock while LocalSend LAN interop (UDP 224.0.0.167:53317) is enabled.
    private val localsendMulticast: WifiManager.MulticastLock? by lazy {
        this.context.getSystemService(WifiManager::class.java)
            ?.createMulticastLock("nectarlink-localsend")
            ?.apply { setReferenceCounted(false) }
    }

    val state: StateFlow<CoreState> = _state.asStateFlow()

    /** True while a user-facing stream or transfer is active. */
    val busy: StateFlow<Boolean> = combine(
        _state.map { s ->
            s.transfers.any { !it.isFinished() } ||
                s.sendQueue.any { it.status is FfiQueueStatus.Sending || it.status is FfiQueueStatus.Waiting }
        }.distinctUntilChanged(),
        MirrorService.session.map { it.active }.distinctUntilChanged(),
        WebcamService.session.map { it.active || it.connecting }.distinctUntilChanged(),
        MicService.streaming.map { it != null }.distinctUntilChanged(),
        // Phone as speaker: frames arriving, or the PC still has it on
        // (frames stop while the PC is silent, for example a paused song).
        combine(pcSpeakerPlayer.playing, _state.map { it.pcSpeakerRelayOn }) { playing, relayOn ->
            playing || relayOn
        }.distinctUntilChanged(),
    ) { hasTransfers: Boolean, isMirroring: Boolean, isWebcam: Boolean, isMic: Boolean, isSpeaker: Boolean ->
        hasTransfers || isMirroring || isWebcam || isMic || isSpeaker
    }.stateIn(scope, SharingStarted.Eagerly, false)

    init {
        // A PC connecting over Bluetooth, or going offline, changes the link's status. The
        // first look is when the core starts, once the activity log is ready for it.
        scope.launch(Dispatchers.Default) {
            _state.map { s ->
                val pcs = s.devices.filter { !it.isAndroid }
                Pair(pcs.any { (it.link as? Link.Online)?.bluetooth == true }, pcs.any { !it.online })
            }.distinctUntilChanged().drop(1).collect { refreshBluetoothLinkStatus() }
        }
    }

    /** Short messages for the user (a command failed). */
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    /** Undoable notices emitted when an outbound action is queued for an offline PC. */
    val queuedNotices: SharedFlow<OfflineQueuedNotice> = _queuedNotices.asSharedFlow()

    /** Context action suggestions for newly received clipboard text. */
    val clipSuggestions: SharedFlow<ClipSuggestionNotice> = _clipSuggestions.asSharedFlow()

    /** A paired device's log for the report being made arrived, or its user said no: its ID. */
    val reportLogs: SharedFlow<String> = _reportLogs.asSharedFlow()

    data class OfflineQueuedNotice(
        val message: String,
        val queueId: String?,
        val peerId: String?,
    )

    data class ClipSuggestionNotice(
        val message: String,
        val actionLabel: String,
        val suggestion: app.nectarlink.core.ClipSuggestion,
    )

    data class PcMirrorConfigState(
        val pcId: String,
        val codec: String,
        val width: Int,
        val height: Int,
        /** Counts every format the PC sent, so a newer one can be told from an older one. */
        val seq: Long = 0,
        /** Which of the PC's screens the stream shows, when the PC says (newer PCs). */
        val display: Int? = null,
    )

    data class PcMirrorPacket(
        val pcId: String,
        val keyframe: Boolean,
        val timeUs: Long,
        val data: ByteArray,
        /** The [PcMirrorConfigState.seq] of the last format before this packet. */
        val configSeq: Long = 0,
        /** The [PcMirrorConfigState.display] of that format. */
        val display: Int? = null,
        /** Counts this PC's packets from 1 (0: not counted), so a gap shows where some were dropped. */
        val seq: Long = 0,
    )

    /** Windows' secure desktop is up on [pcId] (a UAC prompt or Ctrl+Alt+Del, or with [locked] the lock screen). */
    data class PcMirrorSecureScreenState(
        val pcId: String,
        val locked: Boolean,
    )

    private val _pcMirrorConfig = MutableStateFlow<PcMirrorConfigState?>(null)
    val pcMirrorConfig: StateFlow<PcMirrorConfigState?> = _pcMirrorConfig.asStateFlow()
    private val _pcMirrorCaptureFailed = MutableStateFlow<String?>(null)
    val pcMirrorCaptureFailed: StateFlow<String?> = _pcMirrorCaptureFailed.asStateFlow()
    private val _pcMirrorSecureScreen = MutableStateFlow<PcMirrorSecureScreenState?>(null)
    val pcMirrorSecureScreen: StateFlow<PcMirrorSecureScreenState?> = _pcMirrorSecureScreen.asStateFlow()

    @Volatile private var lastPcMirrorKeyframe: PcMirrorPacket? = null
    private val pcMirrorPacketCounts =
        java.util.concurrent.ConcurrentHashMap<String, java.util.concurrent.atomic.AtomicLong>()
    private val pcMirrorConfigCount = java.util.concurrent.atomic.AtomicLong(0)
    /** The screen the PC's last format said it shows (null: it didn't say). */
    @Volatile private var pcMirrorConfigDisplay: Int? = null

    /**
     * How many stream formats the PC has sent. Packets with a higher
     * [PcMirrorPacket.configSeq] than this came from a stream that started later.
     */
    fun pcMirrorConfigSeq(): Long = pcMirrorConfigCount.get()

    fun latestPcMirrorKeyframe(pcId: String): PcMirrorPacket? =
        lastPcMirrorKeyframe?.takeIf { it.pcId == pcId }

    private val _pcMirrorPackets = MutableSharedFlow<PcMirrorPacket>(
        extraBufferCapacity = 32,
        onBufferOverflow = kotlinx.coroutines.channels.BufferOverflow.DROP_OLDEST,
    )
    val pcMirrorPackets: SharedFlow<PcMirrorPacket> = _pcMirrorPackets.asSharedFlow()

    /**
     * Starts the node (once). Safe to call repeatedly, from any thread: the
     * app calls it twice as it opens, and two calls at once used to start
     * two nodes with one identity, which kept taking the PC from each other.
     */
    private fun startFailed(e: Throwable) {
        Log.e(TAG, "core failed to start", e)
        _state.update { it.copy(status = CoreStatus.Failed(e.message ?: e.javaClass.simpleName)) }
    }

    fun start() = startCore(allowForegroundFallback = false)

    private fun startCore(allowForegroundFallback: Boolean) {
        if (app.nectarlink.android.ui.Preferences.isAppQuit(context)) return
        val token = startGuard.beginStart()
        scope.launch(Dispatchers.IO) {
            lifecycleMutex.withLock {
                if (app.nectarlink.android.ui.Preferences.isAppQuit(context)) return@withLock
                if (startGuard.isCancelled(token) || node != null || startJob?.isActive == true) return@withLock
                activeStartSeq = token.startSeq
                val currentRun = Job()
                runJob = currentRun
                val currentRunScope = CoroutineScope(scope.coroutineContext + currentRun)
                runScope = currentRunScope
                val job = currentRunScope.launch(Dispatchers.IO) {
            try {
                initLogging(
                    if (BuildConfig.DEBUG) "debug,iroh=info,iroh::net_report=error,swarm_discovery=error" else "info,iroh=warn,iroh::net_report=error,swarm_discovery=error",
                    app.nectarlink.android.diag.Crashes.dir(context).absolutePath,
                    context.dataDir.absolutePath,
                    BuildConfig.VERSION_NAME,
                )
            } catch (e: LinkageError) {
                // The core's library is missing or won't load on this phone.
                startFailed(e)
                return@launch
            }
            app.nectarlink.android.diag.Crashes.noteExits(context)
            // Today's count, and a report that couldn't be sent before; off the start path.
            currentRunScope.launch(Dispatchers.IO) { runCatching { app.nectarlink.android.diag.Reports.followUp(context) } }
            // The Elevated helper watches the clipboard only while some device takes
            // this phone's copies by itself (#655).
            currentRunScope.launch {
                combine(
                    _state.map { s -> s.devices.map { it.id } }.distinctUntilChanged(),
                    app.nectarlink.android.clipboard.ClipboardPeers.notShared(context),
                ) { ids, notShared -> ids.any { it !in notShared } }
                    .distinctUntilChanged()
                    .collect { app.nectarlink.android.elevated.Elevated.setClipboardWatch(it) }
            }
            val initialAwayMode = app.nectarlink.android.ui.Preferences.isAwayModeEnabled(context)
            val initialUsbOnly = app.nectarlink.android.ui.Preferences.isUsbOnlyEnabled(context)
            val options = NodeOptions(
                dataDir = context.noBackupFilesDir.resolve("core").absolutePath,
                device = deviceInfo(context),
                appVersion = BuildConfig.VERSION_NAME,
                power = PowerLevel.BASIC,
                awayMode = initialAwayMode,
                usbOnly = initialUsbOnly,
                downloadsDir = context.cacheDir.resolve("received").absolutePath,
                usbPort = 53319u.toUShort(),
            )
            val started = try {
                NectarlinkNode.start(options, GuardedPlatform(context, platform), KeystoreKeyProtector(context), this@Core)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // NectarlinkException, or a panic in the core, which comes as
                // another exception: the Failed screen, not a crash at every start.
                startFailed(e)
                return@launch
            } catch (e: LinkageError) {
                startFailed(e)
                return@launch
            }
            if (!currentRun.isActive || startGuard.isCancelled(token)) {
                shutdownAndCloseNode(started)
                return@launch
            }
            synchronized(opsLock) {
                node = started
                isRunning = true
            }
            mdnsTold = null
            val interactive = context.getSystemService(android.os.PowerManager::class.java)?.isInteractive != false
            screenInteractive = interactive
            if (!interactive) {
                runCatching { started.setScreenInteractive(false) }
            }
            withContext(dialing) { applyDialing() }
            val devices = runCatching { started.pairedDevices() }.getOrDefault(emptyList())
            val pcToggles = perPcToggles(started, devices.map { it.id })
            val pcIds = devices.filterNot { it.toDevice().isAndroid }.map { it.id }
            val proximitySettings = pcIds.associateWith { id ->
                runCatching { started.proximitySettings(id) }.getOrDefault(app.nectarlink.android.proximity.PROXIMITY_OFF)
            }
            val proximityViews = pcIds.mapNotNull { id -> runCatching { started.proximity(id) }.getOrNull()?.let { id to it } }.toMap()
            val clipHistEnabled = runCatching { started.clipboardHistoryEnabled() }.getOrDefault(true)
            val clipHist = if (clipHistEnabled) {
                runCatching { started.clipboardHistory(null) }.getOrDefault(emptyList())
            } else {
                emptyList()
            }
            val retention = runCatching { started.timelineRetention() }.getOrNull()
            val tlPage = runCatching { started.timelinePage(null, null, null, 0u, 100u) }.getOrNull()
            val lsEnabled = runCatching { started.localsendEnabled() }.getOrDefault(false)
            val lsPeers = if (lsEnabled) {
                runCatching { started.localsendPeers() }.getOrDefault(emptyList())
            } else {
                emptyList()
            }
            val epochBeforeRead = OutgoingFiles.currentGrantEpoch()
            val initialRawQueue = runCatching { started.sendQueue(null) }.getOrNull()
            if (initialRawQueue != null) {
                val activeUris = initialRawQueue.flatMap { it.files }.mapNotNull { it.uri }.toSet()
                OutgoingFiles.pruneUnusedGrants(context, activeUris, snapshotEpoch = epochBeforeRead)
            }
            val initialQueue = initialRawQueue?.map { it.toUi() }.orEmpty()
            updateLocalSendMulticast(lsEnabled)
            pruneOldTempCaches()
            _state.update {
                it.withDevices(
                    devices,
                    pcToggles.storageAllowed,
                    pcToggles.micOff,
                    pcToggles.unlockAllowed,
                    pcToggles.controlAllowed,
                    pcToggles.linksOff,
                    pcToggles.backupAllowed,
                ).copy(
                    sendQueue = initialQueue,
                    clipboardHistoryEnabled = clipHistEnabled,
                    clipboardHistory = clipHist,
                    timeline = tlPage?.items ?: emptyList(),
                    timelineTotal = tlPage?.total ?: 0u,
                    timelineHasMore = tlPage?.hasMore ?: false,
                    timelineRetentionDays = retention?.maxDays ?: 90u,
                    localsendEnabled = lsEnabled,
                    awayMode = initialAwayMode,
                    usbOnly = initialUsbOnly,
                    bluetoothLink = app.nectarlink.android.ui.Preferences.isBluetoothLinkEnabled(context),
                    localsendPeers = lsPeers,
                    proximitySettings = proximitySettings,
                    proximity = proximityViews,
                )
            }
            if (devices.isNotEmpty()) ConnectionService.start(context, allowForegroundFallback = allowForegroundFallback)
            // With the PCs known, the wait before giving up can start.
            onDialing { reviewDialing() }
            val companionAssociated = PcCompanion.isAssociated(context)
            if (companionAssociated && devices.isNotEmpty()) {
                PcCompanion.startObservingPresence(context)
            }
            _state.update {
                it.copy(status = CoreStatus.Ready(started.deviceId()))
            }
            NotificationListener.instance?.refreshActive()
            startBluetoothLink(started)
            refreshBluetoothLinkStatus()
            proximityMonitor = app.nectarlink.android.proximity.ProximityMonitor(context, started).also {
                it.start(currentRunScope)
            }
            refreshDataRetention()
            currentRunScope.launch(Dispatchers.IO) {
                // A rename in Android's settings reaches the PCs right away,
                // not at the next start (#87).
                callbackFlow {
                    val observer = object : android.database.ContentObserver(null) {
                        override fun onChange(selfChange: Boolean) {
                            trySend(Unit)
                        }
                    }
                    context.contentResolver.registerContentObserver(
                        android.provider.Settings.Global.getUriFor(android.provider.Settings.Global.DEVICE_NAME),
                        false,
                        observer,
                    )
                    awaitClose { context.contentResolver.unregisterContentObserver(observer) }
                }.collect {
                    runCatching { started.updateDeviceInfo(deviceInfo(context, _state.value.activeMediaColor)) }
                        .onFailure { Log.w(TAG, "can't send the new device name", it) }
                }
            }
            currentRunScope.launch(Dispatchers.IO) {
                _state
                    .map { s ->
                        s.devices.map { d -> Triple(d.id, d.name, d.online) }
                    }
                    .distinctUntilChanged()
                    .collect {
                        app.nectarlink.android.clipboard.DirectShareTargets.sync(context, _state.value.devices)
                    }
            }
            currentRunScope.launch(Dispatchers.IO) {
                // One collector for everything the widgets show; a burst of changes
                // makes one redraw 120 ms after the first (the first one draws at once).
                var first = true
                _state
                    .map { widgetInputs(it) }
                    .distinctUntilChanged()
                    .collectLatest {
                        if (!first) delay(120L)
                        first = false
                        app.nectarlink.android.widget.Widgets.refreshAll(context, _state.value)
                    }
            }
            currentRunScope.launch(Dispatchers.Default) {
                // The volume buttons reach a PC whose volume this phone may set.
                _state
                    .map { s ->
                        s.devices
                            .filter { it.online && it.has("media.pc_audio") }
                            .mapNotNull { d -> d.deckState?.let { d.id to PcMedia.PcLevel(it.volume.toInt(), it.muted) } }
                            .toMap()
                    }
                    .distinctUntilChanged()
                    .collect { pcMedia.levels(it) }
            }
            val initialInputEnabled = InputService.running || InputService.enabled(context)
            val initialElevated = Elevated.helperRunning
            val initialRomService = Elevated.romServiceActive
            val initialRomCaps = Elevated.romServiceCapabilities
            val initialInputAccess = InputService.running ||
                Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION) ||
                initialInputEnabled
            val initialAssistBlocked = HarmonyOs.assistBlocked(context)
            _state.update {
                it.copy(
                    companionAssociated = companionAssociated,
                    photoAccess = RecentPhotos.hasAccess(context),
                    photoPartialAccess = RecentPhotos.hasPartialAccess(context),
                    callAccess = PhoneCalls.hasAll(context),
                    contactsAccess = PhoneContacts.canRead(context),
                    smsAccess = PhoneSms.hasAll(context),
                    inputAccess = initialInputAccess,
                    assistBlocked = initialAssistBlocked,
                    harmonyNext = HarmonyOs.isNext,
                    elevated = initialElevated,
                    romServiceAvailable = initialRomService,
                    romServiceCapabilities = initialRomCaps,
                    dndAccess = PhoneToggles.hasDndAccess(context),
                    writeSettingsAccess = PhoneToggles.hasWriteSettings(context),
                    storageAllFilesAccess = PhoneStorage.hasAllFilesAccess(context),
                    storageSafFolders = PhoneStorage.safFolders(context).map { f -> f.name },
                )
            }
            started.updatePower(powerLevel(), capabilities(NotificationListener.hasAccess(context)))
            val runId = startupClipboardRunSeq.incrementAndGet()
            startupClipboardGate.onCoreStarted(runId)
            trySyncStartupClipboard()
            // Elevated, when set up and wireless debugging is on.
            currentRunScope.launch { Elevated.start() }
            currentRunScope.launch(Dispatchers.Main) {
                // Allow first Compose frame to draw before registering BroadcastReceivers and ContentObservers on Main.
                delay(48L)
                battery.start()
                // New charging limits: the PCs hear them, and what's posted is checked again (#1219).
                launch {
                    app.nectarlink.android.notifications.BatteryLimits.flow(context).collect {
                        pushBatteryAndSignal()
                        app.nectarlink.android.notifications.PhoneBatteryAlerts.onLimits(context)
                    }
                }
                accent.start()
                network.start()
                if (NotificationListener.hasAccess(context)) phoneMedia.start()
                if (PhoneCalls.canFollow(context) || PhoneCalls.canReadLog(context)) calls.start()
                // smsAccess is in the key so a texts permission change looks again.
                _state
                    .map { s -> listOf(s.devices.any { it.online }, s.photoAccess, s.contactsAccess, s.smsAccess) }
                    .distinctUntilChanged()
                    .collect { (anyOnline, hasPhotoAccess, hasContactsAccess, _) ->
                        if (anyOnline) {
                            signal.start()
                            toggles.start()
                            wallpaper.start()
                        } else {
                            signal.stop()
                            toggles.stop()
                            wallpaper.stop()
                            storage.stopWatching()
                            NotificationListener.setPcActive(false)
                        }
                        applyWatchers(PhoneWatchers.of(anyOnline, hasPhotoAccess, hasContactsAccess, PhoneSms.canRead(context)))
                    }
            }
            currentRunScope.launch {
                for (op in notificationOps) {
                    runCatching { op(started) }.onFailure { Log.w(TAG, "notification update failed", it) }
                }
            }
            currentRunScope.launch {
                for (op in remoteOps) {
                    runCatching { op(started) }.onFailure { Log.w(TAG, "remote input failed", it) }
                }
            }
        }
        startJob = job
    }
}
}

    /**
     * Shuts down the active node and all per-run collectors, monitors, and loops.
     * Sets status back to [CoreStatus.Starting] and clears node references.
     * Non-blocking and safe to call from any thread.
     */
    fun stop(): Job {
        val stopSeq = startGuard.recordStop()
        return scope.launch(Dispatchers.IO) {
            lifecycleMutex.withLock {
                if (activeStartSeq > stopSeq) return@withLock
                val activeJob = startJob
                val activeRun = runJob
                if (activeJob == null && node == null && activeRun == null) return@withLock

                activeRun?.cancelAndJoin()
                activeJob?.cancelAndJoin()

                val activeNode = node
                synchronized(opsLock) {
                    isRunning = false
                    node = null
                    runScope = null
                    lastPcMirrorRequest = null
                    // Drain any pending operations so they don't replay on the next run.
                    while (notificationOps.tryReceive().isSuccess) {}
                    while (remoteOps.tryReceive().isSuccess) {}
                }
                startJob = null
                runJob = null

                bluetoothLink.stop()
                proximityMonitor?.stop()
                proximityMonitor = null
                MirrorService.stopCurrent(app.nectarlink.core.MirrorEndReason.STOPPED)
                activeNode?.let { shutdownAndCloseNode(it) }
                storage.stopWatching()
                _state.value.devices.forEach { pcMedia.update(it.id, "", emptyList()) }
                app.nectarlink.android.mirror.SoftKeyboardHider.onReset()
                _state.value.keyboardFromPc.forEach { pcId ->
                    app.nectarlink.android.banking.AssistOnDemand.typing(context, pcId, false)
                }
                app.nectarlink.android.banking.AssistOnDemand.noPointers(context)
                runCatching { Elevated.stop() }

                withContext(Dispatchers.Main) {
                    battery.stop()
                    accent.stop()
                    network.stop()
                    calls.stop()
                    contacts.stop()
                    sms.stop()
                    signal.stop()
                    toggles.stop()
                    wallpaper.stop()
                    photos.stop()
                    NotificationListener.setPcActive(false)
                    phoneMedia.stop()
                    pcSpeakerPlayer.stop()
                    ringer.stopRinging()
                }

                lastReportedBattery = null
                pairingMulticast?.runCatching { if (isHeld) release() }
                localsendMulticast?.runCatching { if (isHeld) release() }
                TransferPower.releaseAll(context)
                wakeTimers.values.forEach { it.cancel() }
                wakeTimers.clear()

                _state.update { it.withDevicesOffline().copy(status = CoreStatus.Starting) }
                app.nectarlink.android.widget.Widgets.refreshAll(context, _state.value)
            }
        }
    }

    private suspend fun shutdownAndCloseNode(node: NectarlinkNode) {
        try {
            node.shutdown()
        } finally {
            runCatching { node.close() }
        }
    }

    // ---- Notifications (from NotificationListener) ----

    /**
     * The notification listener connected (with what's showing now) or lost
     * access. What this phone offers PCs follows.
     */
    fun notificationAccessChanged(granted: Boolean, showing: List<Notification>) {
        _state.update { it.copy(notificationAccess = granted) }
        if (granted && _state.value.devices.isNotEmpty()) ConnectionService.start(context)
        runScope?.launch(Dispatchers.Main) { if (granted) phoneMedia.start() else phoneMedia.stop() }
        enqueueNotificationOp { node ->
            node.updatePower(powerLevel(), capabilities(granted))
            node.notificationsReset(showing)
        }
    }

    fun notificationPosted(notification: Notification) {
        enqueueNotificationOp { it.notificationPosted(notification) }
    }

    fun notificationRemoved(key: String) {
        enqueueNotificationOp { it.notificationRemoved(key) }
    }

    fun notificationsRefreshed(showing: List<Notification>) {
        enqueueNotificationOp { it.notificationsReset(showing) }
    }

    @Volatile private var lastSensitiveAccess = false
    private val refreshAccessRunning = java.util.concurrent.atomic.AtomicBoolean(false)
    private val refreshAccessPending = java.util.concurrent.atomic.AtomicBoolean(false)
    private val lastTransferUiEmitMs = java.util.concurrent.ConcurrentHashMap<String, Long>()

    /** Pushes the phone's current capability list to connected PCs after a setting change. */
    fun refreshCapabilities() {
        enqueueNotificationOp { it.updatePower(powerLevel(), capabilities(_state.value.notificationAccess)) }
    }

    /** Starts or stops the photo, contact and text observers (on the main thread). */
    private fun applyWatchers(watchers: PhoneWatchers) {
        if (watchers.photos) photos.start() else photos.stop()
        if (watchers.contacts) contacts.start() else contacts.stop()
        if (watchers.sms) sms.start() else sms.stop()
    }

    /**
     * Re-reads every access the app's screens show (notification access, background
     * restrictions, SMS, calls, contacts, photos, storage, showing over other apps, Assist,
     * Elevated): the user may have changed any of them in Android's own settings. The one
     * refresh path, called whenever the app resumes, Settings shows, or a prompt answers.
     * Asks Android to reconnect the listener if it's allowed but not running. Coalesces rapid
     * concurrent calls into at most one follow-up pass.
     */
    fun refreshNotificationAccess() {
        refreshAccessPending.set(true)
        if (!refreshAccessRunning.compareAndSet(false, true)) return
        scope.launch(Dispatchers.IO) {
            try {
                while (refreshAccessPending.compareAndSet(true, false)) {
                    val granted = NotificationListener.hasAccess(context)
                    val sensitive = granted && NotificationListener.canReadSensitive(context)
                    val becameSensitive = sensitive && !lastSensitiveAccess
                    lastSensitiveAccess = sensitive
                    val unrestricted = BackgroundAccess.isUnrestricted(context)
                    val companionAssociated = PcCompanion.isAssociated(context)
                    if (companionAssociated) {
                        PcCompanion.startObservingPresence(context)
                    }
                    val photoAccess = RecentPhotos.hasAccess(context)
                    val photoPartialAccess = RecentPhotos.hasPartialAccess(context)
                    val callAccess = PhoneCalls.hasAll(context)
                    val contactsAccess = PhoneContacts.canRead(context)
                    val smsAccess = PhoneSms.hasAll(context)
                    val overlayAccess = android.provider.Settings.canDrawOverlays(context)
                    app.nectarlink.android.notifications.PermissionAsks.settleAsked(
                        context,
                        buildSet {
                            if (smsAccess) add("sms")
                            if (callAccess) add("phone")
                            if (contactsAccess) add("contacts")
                            if (photoAccess) add("photos")
                        },
                    )
                    val inputEnabled = InputService.enabled(context)
                    val elevated = Elevated.helperRunning
                    val romServiceAvailable = Elevated.romServiceActive
                    val romServiceCapabilities = Elevated.romServiceCapabilities
                    if (Elevated.hasSystemService(context) && !romServiceAvailable) {
                        scope.launch { Elevated.start() }
                    }
                    val inputAccess = InputService.running ||
                        Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION) ||
                        inputEnabled
                    val assistBlocked = HarmonyOs.assistBlocked(context)
                    val dndAccess = PhoneToggles.hasDndAccess(context)
                    val writeSettingsAccess = PhoneToggles.hasWriteSettings(context)
                    val storageAllFilesAccess = PhoneStorage.hasAllFilesAccess(context)
                    val storageSafFolders = PhoneStorage.safFolders(context).map { it.name }
                    if (!storageAllFilesAccess) storage.stopWatching()
                    val localNetwork = LocalNetwork.granted(context)
                    if (localNetwork && !_state.value.localNetwork) {
                        // Just allowed: reach the PCs now rather than at the next retry.
                        scope.launch { node?.networkChanged() }
                    }
                    val prevPhotos = _state.value.photoAccess
                    val prevAllFiles = _state.value.storageAllFilesAccess
                    val currentNode = node
                    val pcToggles = currentNode?.let { perPcToggles(it, _state.value.devices.map { d -> d.id }) }
                    _state.update {
                        it.copy(
                            notificationAccess = granted,
                            backgroundUnrestricted = unrestricted,
                            companionAssociated = companionAssociated,
                            photoAccess = photoAccess,
                            photoPartialAccess = photoPartialAccess,
                            callAccess = callAccess,
                            contactsAccess = contactsAccess,
                            smsAccess = smsAccess,
                            overlayAccess = overlayAccess,
                            inputAccess = inputAccess,
                            assistBlocked = assistBlocked,
                            harmonyNext = HarmonyOs.isNext,
                            elevated = elevated,
                            romServiceAvailable = romServiceAvailable,
                            romServiceCapabilities = romServiceCapabilities,
                            remoteInputRequested = if (inputAccess || assistBlocked) false else it.remoteInputRequested,
                            dndAccess = dndAccess,
                            writeSettingsAccess = writeSettingsAccess,
                            storageAllFilesAccess = storageAllFilesAccess,
                            storageSafFolders = storageSafFolders,
                            localNetwork = localNetwork,
                            devices = if (pcToggles != null) {
                                it.devices.map { d ->
                                    d.copy(
                                        storageEnabled = d.id in pcToggles.storageAllowed,
                                        micEnabled = d.id !in pcToggles.micOff,
                                        linksAllowed = d.id !in pcToggles.linksOff,
                                        unlockEnabled = d.id in pcToggles.unlockAllowed,
                                        controlAllowed = d.id in pcToggles.controlAllowed,
                                        backupAllowed = d.id in pcToggles.backupAllowed,
                                    )
                                }
                            } else {
                                it.devices
                            },
                        )
                    }
                    if (granted && NotificationListener.instance == null &&
                        NotificationListener.shouldRebind(quit = app.nectarlink.android.ui.Preferences.isAppQuit(context), allowed = true)
                    ) {
                        NotificationListenerService.requestRebind(NotificationListener.component(context))
                    } else if (becameSensitive) {
                        NotificationListener.instance?.refreshActive()
                    }
                    val currentScope = runScope
                    if (node != null && currentScope != null) {
                        currentScope.launch(Dispatchers.Main) {
                            val anyOnline = _state.value.devices.any { it.online }
                            if (granted) phoneMedia.start() else phoneMedia.stop()
                            if (anyOnline) toggles.start() else toggles.stop()
                            if (anyOnline) wallpaper.start() else wallpaper.stop()
                            if (!anyOnline) storage.stopWatching()
                            if (PhoneCalls.canFollow(context) || PhoneCalls.canReadLog(context)) calls.start() else calls.stop()
                            applyWatchers(PhoneWatchers.of(anyOnline, photoAccess, contactsAccess, PhoneSms.canRead(context)))
                        }
                        enqueueNotificationOp {
                            it.updatePower(powerLevel(), capabilities(_state.value.notificationAccess))
                            if (photoAccess && (!prevPhotos || photoPartialAccess)) it.photosChanged()
                            // What may be read of the wallpaper follows these (PhoneWallpaper.blockedBy).
                            if (photoAccess != prevPhotos || storageAllFilesAccess != prevAllFiles) it.wallpaperChanged()
                        }
                    }
                }
            } finally {
                refreshAccessRunning.set(false)
                if (refreshAccessPending.get()) {
                    refreshNotificationAccess()
                }
            }
        }
    }

    /** Voice recordings stored on this phone and their delivery status to PCs. */
    val recordings = RecordingsStore(this.context)

    // An exception here would reach the core as a panic: caught and recorded instead.
    // A VirtualMachineError (e.g. OutOfMemoryError) is recorded before rethrowing, as
    // GuardedPlatform does (#1491).
    override fun onEvent(event: Event) {
        try {
            handle(event)
        } catch (e: VirtualMachineError) {
            try {
                app.nectarlink.android.diag.Crashes.fatal(context, "Core.onEvent", e)
            } catch (_: Throwable) {
                // The heap may be full: the error itself matters more.
            }
            throw e
        } catch (e: Throwable) {
            app.nectarlink.android.diag.Crashes.caught(context, "Core.onEvent", e)
        }
    }

    /**
     * Runs async work started by [handle] on [scope], recording unexpected
     * exceptions under a named [where] tag instead of letting a background
     * event lambda take down the process (#1116).
     */
    private fun launchEvent(
        where: String,
        dispatcher: kotlin.coroutines.CoroutineContext = kotlin.coroutines.EmptyCoroutineContext,
        block: suspend () -> Unit,
    ): Job = scope.launch(dispatcher) {
        runEventAction(
            where = "Core.handle.$where",
            onCaught = { tag, err -> app.nectarlink.android.diag.Crashes.caught(context, tag, err) },
            block = block,
        )
    }

    private fun handle(event: Event) {
        if (event is Event.Transfer) {
            val transfer = event.transfer
            val isRunningProgress = transfer.status is TransferStatus.Running &&
                transfer.done > 0uL &&
                (transfer.total == 0uL || transfer.done < transfer.total)
            if (isRunningProgress) {
                val now = android.os.SystemClock.elapsedRealtime()
                val prev = lastTransferUiEmitMs[transfer.id] ?: 0L
                val wasRunning = _state.value.transfers.firstOrNull { it.id == transfer.id }?.status is TransferStatus.Running
                if (wasRunning && now - prev < 100L) {
                    return
                }
                lastTransferUiEmitMs[transfer.id] = now
            } else {
                lastTransferUiEmitMs.remove(transfer.id)
            }
        }
        val removedName = if (event is Event.DeviceRemoved) _state.value.nameOf(event.id) else null
        // What the link was before this event: a new round-trip time alone isn't a reconnect.
        val previousLink = (event as? Event.LinkChanged)?.let { changed ->
            _state.value.devices.firstOrNull { it.id == changed.id }?.link
        }
        // And which session it was on, against the one now: a PC whose app restarted
        // dialed again on the same path, with no Offline between.
        val (previousSession, session) = (event as? Event.LinkChanged)?.let { changed ->
            val now = runCatching { node?.sessionEpoch(changed.id) }.getOrNull()
            val before = if (now != null) sessionEpochs.put(changed.id, now) else sessionEpochs[changed.id]
            before to now
        } ?: (null to null)
        if (event.affectsCoreState()) {
            _state.update { it.reduce(event) }
        }
        when (event) {
            is Event.Transfer -> onTransfer(event.transfer)
            // Another phone tried to use this one as its touchpad target and isn't
            // let in yet: ask here (#651). The core asks once per run of each device.
            is Event.RemoteInputRequested -> {
                val asking = _state.value.devices.firstOrNull { it.id == event.id }
                if (asking != null && asking.isAndroid && !asking.controlAllowed) {
                    app.nectarlink.android.elevated.DeviceControlRequest.show(context, asking.id, asking.name)
                }
            }
            is Event.MediaChanged -> {
                val peer = peerOf(event.id).first
                val pcName = _state.value.nameOf(event.id).orEmpty()
                // Only a PC's players show here. A paired phone's music would otherwise
                // sit in this phone's media controls as if it were playing here (#454).
                pcMedia.update(event.id, pcName, if (peer) emptyList() else event.players)
            }
            is Event.NotificationPosted -> launchEvent("NotificationPosted", Dispatchers.Default) {
                val (peer, name) = peerOf(event.id)
                pcNotificationPoster.post(event.id, event.notification, peer, name)
            }
            is Event.NotificationRemoved -> launchEvent("NotificationRemoved", Dispatchers.Default) {
                pcNotificationPoster.cancel(event.id, event.key)
            }
            is Event.NotificationsReset -> launchEvent("NotificationsReset", Dispatchers.Default) {
                val (peer, name) = peerOf(event.id)
                pcNotificationPoster.reset(event.id, event.items, peer, name)
            }
            is Event.PcAudioFrame -> pcSpeakerPlayer.playFrame(
                event.sampleRate.toInt(),
                event.channels.toInt(),
                event.pcm,
                event.device,
            )
            is Event.CallAudioUplink -> CallAudioService.uplink(event.device, event.pcm)
            is Event.CallAudioTestUplink -> CallAudioTest.play(event.device, event.pcm)
            is Event.CallAudioTestEnded -> CallAudioTest.end(event.device)
            is Event.PcMirrorConfig -> {
                val display = event.display?.toInt()
                pcMirrorConfigDisplay = display
                if (lastPcMirrorKeyframe?.pcId == event.id) lastPcMirrorKeyframe = null
                _pcMirrorConfig.value = PcMirrorConfigState(
                    pcId = event.id,
                    codec = event.codec,
                    width = event.width.toInt(),
                    height = event.height.toInt(),
                    seq = pcMirrorConfigCount.incrementAndGet(),
                    display = display,
                )
            }
            is Event.PcMirrorFrame -> {
                val pkt = PcMirrorPacket(
                    pcId = event.id,
                    keyframe = event.keyframe,
                    timeUs = event.timeUs.toLong(),
                    data = event.data,
                    configSeq = pcMirrorConfigCount.get(),
                    display = pcMirrorConfigDisplay,
                    seq = pcMirrorPacketCounts.getOrPut(event.id) { java.util.concurrent.atomic.AtomicLong() }
                        .incrementAndGet(),
                )
                if (pkt.keyframe) {
                    lastPcMirrorKeyframe = pkt
                }
                _pcMirrorPackets.tryEmit(pkt)
            }
            is Event.PcMirrorEnded -> {
                if (_pcMirrorConfig.value?.pcId == event.id) {
                    _pcMirrorConfig.value = null
                }
                if (lastPcMirrorKeyframe?.pcId == event.id) {
                    lastPcMirrorKeyframe = null
                }
                if (_pcMirrorSecureScreen.value?.pcId == event.id) {
                    _pcMirrorSecureScreen.value = null
                }
            }
            is Event.PcMirrorCaptureFailed -> {
                if (_pcMirrorSecureScreen.value?.pcId == event.id) {
                    _pcMirrorSecureScreen.value = null
                }
                _pcMirrorCaptureFailed.value = event.id
            }
            is Event.PcMirrorSecureScreen -> {
                if (event.on) {
                    _pcMirrorSecureScreen.value = PcMirrorSecureScreenState(pcId = event.id, locked = event.locked)
                } else if (_pcMirrorSecureScreen.value?.pcId == event.id) {
                    _pcMirrorSecureScreen.value = null
                }
            }
            // A PC that's gone isn't playing for this phone anymore; it
            // sends what plays when it's back.
            is Event.LinkChanged -> {
                if (event.link is Link.Offline) {
                    app.nectarlink.android.banking.AssistOnDemand.typing(context, event.id, false)
                    app.nectarlink.android.banking.AssistOnDemand.pointer(context, event.id, false)
                    app.nectarlink.android.mirror.SoftKeyboardHider.onSessionEnded(event.id)
                    launchEvent("LinkOfflineMedia", Dispatchers.Default) {
                        pcMedia.update(event.id, "", emptyList())
                    }
                    // A PC away this long won't say how its running tasks ended.
                    taskTimers.remove(event.id)?.cancel()
                    taskTimers[event.id] = launchEvent("LinkOfflineTasks") {
                        delay(TASKS_AWAY_MS)
                        taskTimers.remove(event.id)
                        app.nectarlink.android.notifications.TaskNotifications.cancelRunning(context, event.id)
                    }
                    pcSpeakerPlayer.stopForPc(event.id)
                    // A call heard on that PC is back on the phone now, not after QUIC gives up.
                    CallAudioService.linkLost(event.id)
                    // Sound or screen shared with that PC stops at once on a link drop (#1445).
                    MirrorService.linkLost(event.id)
                    if (_pcMirrorConfig.value?.pcId == event.id) {
                        _pcMirrorConfig.value = null
                    }
                    if (lastPcMirrorKeyframe?.pcId == event.id) {
                        lastPcMirrorKeyframe = null
                    }
                    if (_pcMirrorSecureScreen.value?.pcId == event.id) {
                        _pcMirrorSecureScreen.value = null
                    }
                }
                // Only a link that came up, or moved to another path, starts the work of a
                // new connection: the round-trip time changes every few heartbeats on
                // Wi-Fi, and redoing all this each time cost battery for nothing.
                val link = event.link
                if (LinkChanges.sameConnection(previousLink, link, previousSession, session)) return
                // Listening for a PC's beacon depends on the path (#862).
                proximityMonitor?.poke()
                // After the state has the new link: learn the network, or count the wait (#397).
                onDialing {
                    learnNetwork(link)
                    reviewDialing()
                }
                if (event.link is Link.Online) {
                    wakeTimers.remove(event.id)?.cancel()
                    taskTimers.remove(event.id)?.cancel()
                    // Maybe updated while away: it may take notes now.
                    _chatUnsupported.update { it - event.id }
                    retryWaitingRecordings(event.id)
                    // A clip that failed while it was away goes again (#1197).
                    settleQueuedClips(event.id, mayResend = true)
                    // A clip copied before the app started or while the helper was away (#1315).
                    trySyncStartupClipboard()
                    // Plugged into a PC with USB debugging allowed: it can start Elevated.
                    if (!Elevated.running) launchEvent("ElevatedUsb", Dispatchers.IO) { Elevated.startOverUsb() }
                    launchEvent("AccentSync", Dispatchers.Default) {
                        accent.syncNow()
                    }
                }
            }
            is Event.DeviceAdded -> ConnectionService.start(context)
            // What to listen for may have changed (#862).
            is Event.Proximity -> proximityMonitor?.poke()
            is Event.ProximityAsked -> app.nectarlink.android.proximity.ProximitySettingsAsks.asked(
                context,
                event.id,
                _state.value.nameOf(event.id).orEmpty(),
            )
            // A PC heard of a new build: the updater checks the feed if it's for this phone.
            is Event.UpdateHint -> (context.applicationContext as? app.nectarlink.android.NectarlinkApplication)
                ?.updater?.onHint(event.channel, event.version)
            is Event.DeviceRemoved -> {
                app.nectarlink.android.banking.AssistOnDemand.typing(context, event.id, false)
                app.nectarlink.android.banking.AssistOnDemand.pointer(context, event.id, false)
                app.nectarlink.android.mirror.SoftKeyboardHider.onSessionEnded(event.id)
                sessionEpochs.remove(event.id)
                wakeTimers.remove(event.id)?.cancel()
                taskTimers.remove(event.id)?.cancel()
                app.nectarlink.android.notifications.TaskNotifications.cancelRunning(context, event.id)
                app.nectarlink.android.chat.ChatNotifications.cancel(context, event.id)
                app.nectarlink.android.notifications.PcBatteryAlerts.forget(context, event.id)
                app.nectarlink.android.ui.remote.PcControlModePrefs.forget(context, event.id)
                app.nectarlink.android.ui.remote.ScreenControlsPrefs.forget(context, event.id)
                _chatUnsupported.update { it - event.id }
                // Paired again later, it asks again until chosen again.
                PcAutoStart.set(context, event.id, false)
                launchEvent("DeviceRemoved", Dispatchers.Default) {
                    pcMedia.update(event.id, "", emptyList())
                    pcNotificationPoster.cancelAll(event.id)
                }
                pcSpeakerPlayer.stopForPc(event.id)
                if (_pcMirrorConfig.value?.pcId == event.id) {
                    _pcMirrorConfig.value = null
                }
                if (lastPcMirrorKeyframe?.pcId == event.id) {
                    lastPcMirrorKeyframe = null
                }
                val noDevicesRemaining = _state.value.devices.isEmpty()
                PcCompanion.disassociateForRemovedPc(context, removedName, noDevicesRemaining)
                if (noDevicesRemaining) ConnectionService.stop(context)
            }
            is Event.Paired -> ConnectionService.start(context)
            // Accepting pairing lapses after a while; renewed quietly while the screen stays open.
            is Event.PairingFailed -> if (event.failure == PairingFailure.Expired && pairingScreenOpen) {
                launchEvent("PairingExpired", discoveryPace) { if (pairingScreenOpen) acceptPairing(true) }
            }
            is Event.ClipboardReceived -> launchEvent("ClipboardReceived", Dispatchers.IO) { onClipboardReceived(event.id) }
            is Event.ClipboardHistoryChanged -> clipboardHistoryReload.request()
            is Event.TimelineChanged -> timelineReload.request()
            // Also on the timeline (TimelineChanged follows); a notification unless its chat is open.
            is Event.ChatReceived -> app.nectarlink.android.chat.ChatNotifications.show(
                context,
                event.id,
                _state.value.nameOf(event.id).orEmpty(),
                event.text,
            )
            is Event.LocalSendChanged -> launchEvent("LocalSendChanged", Dispatchers.IO) { syncLocalSendState() }
            is Event.QueueChanged -> refreshSendQueue()
            is Event.QueueDroppedOnUnpair -> {
                if (event.droppedCount > 0u) {
                    val name = event.deviceName.ifBlank { context.getString(R.string.your_pc) }
                    _messages.tryEmit(
                        context.getString(
                            R.string.send_queue_dropped_unpair,
                            event.droppedCount.toInt(),
                            name,
                        ),
                    )
                }
                refreshSendQueue()
            }
            is Event.PermissionAsked -> {
                // Remembered even with notifications off: Settings lists it as needing the user.
                app.nectarlink.android.notifications.PermissionAsks.noteAsked(context, event.id, event.what)
                app.nectarlink.android.notifications.PermissionAsks.show(
                    context,
                    event.id,
                    _state.value.nameOf(event.id).orEmpty(),
                    event.what,
                )
                // Maybe allowed already, from Android's own settings: settled on this pass.
                refreshNotificationAccess()
            }
            is Event.DiagLogAsked ->
                app.nectarlink.android.diag.LogRequests.show(context, event.id, _state.value.nameOf(event.id).orEmpty())
            is Event.ReportLogArrived -> _reportLogs.tryEmit(event.id)
            // Battery alerts for paired PCs, phones and tablets (#1098).
            is Event.Battery -> {
                val (_, name) = peerOf(event.id)
                app.nectarlink.android.notifications.PcBatteryAlerts.onBattery(context, event.id, name, event.battery)
            }
            else -> {}
        }
    }

    private data class PendingClipboardImage(
        val fileName: String,
        val mime: String,
        val receivedAtMs: Long,
    )

    private fun onClipboardReceived(pcId: String) {
        val receivedImage = pendingClipboardImage.getAndSet(null)
        if (receivedImage != null) {
            val pcName = _state.value.nameOf(pcId).orEmpty()
            if (ClipboardSaver.autoSaveImages(context)) {
                val saved = ClipboardSaver.saveCachedImage(
                    context = context,
                    fileName = receivedImage.fileName,
                    mime = receivedImage.mime,
                    timestampMs = receivedImage.receivedAtMs,
                )
                if (saved != null) {
                    ClipboardNotifications.showSaved(context, pcName, saved.uri, saved.mime)
                } else {
                    ClipboardNotifications.showSavePrompt(context, pcName, receivedImage.fileName, receivedImage.mime)
                }
            } else {
                ClipboardNotifications.showSavePrompt(context, pcName, receivedImage.fileName, receivedImage.mime)
            }
            return
        }
        if (!app.nectarlink.android.ui.Preferences.isSuggestClipboardActionsEnabled(context)) return
        val suggestion = runCatching { node?.lastClipSuggestion() }.getOrNull() ?: return
        val pcName = _state.value.nameOf(pcId).orEmpty()
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val message = context.getString(R.string.clip_received_from, from)
        val actionLabel = LinkNotifications.actionLabel(context, suggestion.kind)
        _clipSuggestions.tryEmit(ClipSuggestionNotice(message, actionLabel, suggestion))
        LinkNotifications.showClipSuggestion(context, pcName, suggestion)
    }

    /** Executes the action for a smart clipboard suggestion. */
    fun runClipSuggestion(suggestion: app.nectarlink.core.ClipSuggestion) {
        LinkNotifications.runSuggestion(context, suggestion)
    }

    // ---- Files & Recordings ----

    private fun onTransfer(transfer: Transfer) {
        val pc = _state.value.nameOf(transfer.deviceId).orEmpty()
        val pcOnline = _state.value.device(transfer.deviceId)?.online == true
        TransferPower.update(context, transfer, _state.value.device(transfer.deviceId)?.link)
        recordings.onTransferEvent(transfer, pcOnline)
        TransferNotifications.update(context, transfer, pc)
        if (transfer.direction == TransferDirection.OUTGOING && transfer.isFinished()) {
            if (OutgoingFiles.onOutgoingTransferFinished(transfer.id)) {
                refreshSendQueue()
            }
        }
        val done = transfer.status as? TransferStatus.Done ?: return
        if (transfer.direction != TransferDirection.INCOMING) {
            scope.launch(Dispatchers.IO) { refreshDataRetention() }
            return
        }
        // Out of the app's cache, into Downloads, then tell the user.
        scope.launch(Dispatchers.IO) {
            if (transfer.shareOnArrival) pruneOldTempCaches()
            val published = done.saved.flatMap {
                ReceivedFiles.publish(context, java.io.File(it), forSharing = transfer.shareOnArrival)
            }
            if (published.isNotEmpty()) {
                if (published.size == 1 && transfer.files <= 1u && !transfer.recording) {
                    val first = published.first()
                    val label = transfer.names.firstOrNull()?.takeIf(String::isNotBlank)
                        ?: first.name.ifBlank { "File" }
                    PhoneClipboard.setFileUri(context, first.uri, label)
                }
                val title = transferTitle(context.resources, transfer)
                val detail = if (transfer.files > 1u) {
                    context.resources.getQuantityString(R.plurals.transfer_files, transfer.files.toInt(), transfer.files.toInt())
                } else {
                    ""
                }
                node?.updateTimelineByRef(
                    transfer.id,
                    TimelineKind.FILE,
                    title,
                    detail,
                    published.first().uri.toString(),
                    transfer.total,
                )
                refreshTimeline()
            } else {
                refreshDataRetention()
            }
            TransferNotifications.received(context, transfer, published, pc)
        }
    }

    /** Saves a finished voice recording and sends it to the chosen PC. */
    fun onRecordingFinished(
        pcId: String,
        file: java.io.File,
        durationMs: Long,
        markers: List<RecordingMarker>,
    ): SavedRecording {
        val online = _state.value.device(pcId)?.online == true
        val saved = recordings.add(
            file = file,
            durationMs = durationMs,
            markers = markers,
            targetPcId = pcId,
            waiting = !online,
        )
        sendSavedRecording(pcId, saved.id)
        return saved
    }

    /** Sends (or re-sends) a saved voice recording and its markers to `pcId`. */
    fun sendSavedRecording(pcId: String, recordingId: String) {
        val rec = recordings.get(recordingId) ?: return
        val file = recordings.fileFor(rec)
        if (!file.exists()) return
        val online = _state.value.device(pcId)?.online == true
        recordings.updateDelivery(
            id = recordingId,
            pcId = pcId,
            transferId = rec.transferId,
            delivery = if (online) DeliveryState.Sending else DeliveryState.Waiting,
        )
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val node = node ?: return@launch
            try {
                val tid = node.sendRecording(
                    pcId,
                    FileToSend.Path(
                        path = file.absolutePath,
                        name = file.name,
                        folder = null,
                    ),
                    rec.markers,
                )
                val nowOnline = _state.value.device(pcId)?.online == true
                val existing = _state.value.transfers.firstOrNull { it.id == tid }
                val delivery = when (existing?.status) {
                    is TransferStatus.Done -> DeliveryState.Sent
                    is TransferStatus.Running -> DeliveryState.Sending
                    is TransferStatus.Waiting -> DeliveryState.Waiting
                    else -> if (nowOnline) DeliveryState.Sending else DeliveryState.Waiting
                }
                recordings.updateDelivery(
                    id = recordingId,
                    pcId = pcId,
                    transferId = tid,
                    delivery = delivery,
                )
            } catch (e: NectarlinkException) {
                val name = _state.value.nameOf(pcId).orEmpty()
                when (e) {
                    is NectarlinkException.Denied -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Denied)
                        _messages.tryEmit(context.getString(R.string.recorder_denied_text, name))
                    }
                    is NectarlinkException.Offline -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Waiting)
                    }
                    is NectarlinkException.QueueFull -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Failed)
                        reportQueueFull(e)
                    }
                    else -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Failed)
                        _messages.tryEmit(describe(e))
                    }
                }
            }
        }
    }

    private fun retryWaitingRecordings(pcId: String) {
        val activeIds = _state.value.transfers.filterNot { it.isFinished() }.map { it.id }.toSet()
        for (rec in recordings.waitingForPc(pcId)) {
            if (rec.transferId == null || rec.transferId !in activeIds) {
                sendSavedRecording(pcId, rec.id)
            }
        }
    }

    /** Opens this phone's screen stream to a PC (after the user agreed). */
    suspend fun mirrorOpen(pcId: String): MirrorStream {
        startJob?.join()
        val node = checkNotNull(node) { "the core isn't running" }
        return node.mirrorOpen(pcId)
    }

    /** Whether [pcId] plays this phone's sound sent as Opus (#1043), from what it offered when it last connected. */
    fun pcPlaysOpus(pcId: String): Boolean =
        runCatching { node?.peerOffers(pcId, MIRROR_AUDIO_OPUS) }.getOrNull() == true

    /** Opens this phone's sound stream to a PC that asked for it with the screen. */
    suspend fun mirrorOpenAudio(pcId: String): MirrorStream {
        startJob?.join()
        val node = checkNotNull(node) { "the core isn't running" }
        return node.mirrorOpenAudio(pcId)
    }

    /**
     * Elevated over USB (`docs/protocol/elevated-usb.md`): asks each connected
     * PC to start this phone's helper; only one it's plugged into with USB
     * debugging allowed can. Returns the helper's port, or `null`.
     */
    suspend fun elevatedUsbStart(apk: String, token: String, grants: List<String>): Int? {
        startJob?.join()
        val node = node ?: return null
        for (pc in _state.value.devices.filter { it.online }) {
            val port = runCatching { node.elevatedUsbStart(pc.id, apk, token, grants) }.getOrNull()
            if (port != null) return port.toInt()
        }
        return null
    }

    /** Accepted codecs from the connected PC; an unknown receiver gets H.264. */
    suspend fun webcamCodecs(pcId: String): List<String> {
        startJob?.join()
        return runCatching { node?.webcamCodecs(pcId) }.getOrNull() ?: listOf("h264")
    }

    /** A PC's available screens, default first. A portal can list them only while sharing. */
    suspend fun pcDisplays(pcId: String, wantPreviews: Boolean = false): List<app.nectarlink.core.PcDisplay>? {
        startJob?.join()
        return try {
            node?.pcDisplays(pcId, wantPreviews)
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }
    }

    suspend fun pcWindows(pcId: String): List<app.nectarlink.core.PcWindow>? {
        startJob?.join()
        return try {
            node?.pcWindows(pcId)
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }
    }

    /** Accepted screen codecs from the connected PC; unknown receivers use H.264. */
    suspend fun mirrorCodecs(pcId: String): List<String> {
        startJob?.join()
        return runCatching { node?.mirrorCodecs(pcId) }.getOrNull() ?: listOf("h264")
    }

    /** Opens this phone's camera stream to a PC (`webcam`), or emits a message on failure. */
    suspend fun webcamOpenOrMessage(pcId: String): MirrorStream? {
        startJob?.join()
        val node = node ?: return null
        return try {
            node.webcamOpen(pcId)
        } catch (e: NectarlinkException) {
            val name = _state.value.nameOf(pcId).orEmpty()
            val msg = when (e) {
                is NectarlinkException.Denied -> context.getString(R.string.webcam_denied_text, name)
                else -> describe(e)
            }
            _messages.tryEmit(msg)
            null
        }
    }

    /** Opens this phone's microphone stream to [pcId] (docs/protocol/mic.md); null if it can't. */
    suspend fun micOpen(pcId: String): MirrorStream? {
        startJob?.join()
        val node = node ?: return null
        return try {
            node.micOpen(pcId)
        } catch (e: NectarlinkException) {
            _messages.tryEmit(describe(e))
            null
        }
    }

    /** Whether [id] is a paired phone or tablet (not a PC), and its name. */
    private fun peerOf(id: String): Pair<Boolean, String> {
        val device = _state.value.devices.firstOrNull { it.id == id }
        return (device?.isAndroid == true) to device?.name.orEmpty()
    }

    /** Dismisses a paired phone's or tablet's notification there (dismissed here). */
    fun dismissPeerNotification(id: String, key: String) {
        command { it.dismissPeerNotification(id, key) }
    }

    /** Stops this phone's microphone stream to [pcId] and tells the PC. */
    fun micStop(pcId: String) {
        command { it.micStop(pcId) }
    }

    /** Opens the call's other party to [pcId] (`call.audio`); null if the link is gone. */
    suspend fun callAudioOpen(pcId: String): MirrorStream? {
        val node = node ?: return null
        return try {
            node.callAudioOpen(pcId)
        } catch (e: NectarlinkException) {
            Log.w(TAG, "can't send the call's sound", e)
            null
        }
    }

    /** Gives the call's sound back to this phone and tells [pcId]. */
    fun callAudioStop(pcId: String) {
        command { it.callAudioStop(pcId) }
    }

    /**
     * The phone stopped letting NectarLink reach the call's sound while the call went on
     * (#1183): the sound is back on this phone, and [pcId] is told why, so it says so.
     * [detail] is what the helper said about it (which way failed and how), for both logs.
     */
    fun callAudioLost(pcId: String, detail: String?) {
        command { it.callAudioLost(pcId, detail) }
    }

    /**
     * Asks paired device [id] for its part of the report being made (and, with [log], its
     * user to share its recent log). Null when the core isn't running.
     */
    suspend fun reportAsk(id: String, log: Boolean, justNow: Boolean): app.nectarlink.core.ReportPeer? {
        val node = node ?: return null
        return withContext(Dispatchers.IO) { node.reportAsk(id, log, justNow) }
    }

    /** Share or Don't share on [pcId]'s request for this phone's log. */
    fun answerLogRequest(pcId: String, share: Boolean) {
        scope.launch(Dispatchers.IO) {
            val currentNode = node ?: return@launch
            runCatching { currentNode.reportLogAnswer(pcId, share) }
                .onFailure { Log.i(TAG, "couldn't answer the log request", it) }
        }
    }

    /** The PC's request for the microphone is answered or withdrawn: take it off Home and the shade. */
    fun clearMicRequest(pcId: String) {
        app.nectarlink.android.mic.MicRequests.dismiss(context, pcId)
        _state.update { if (it.micRequestFrom == pcId) it.copy(micRequestFrom = null) else it }
    }

    /** Not now: the PC stops waiting. */
    fun declineMicRequest(pcId: String) {
        clearMicRequest(pcId)
        micStop(pcId)
    }

    /**
     * Lets [pcId] ask for this phone's microphone, or not (on by default). Turning it off
     * also ends a stream to that PC, and the core tells the PC.
     */
    fun setMicEnabled(pcId: String, enabled: Boolean) {
        _state.update { it.withMicEnabled(pcId, enabled) }
        if (!enabled) app.nectarlink.android.mic.MicRequests.dismiss(context, pcId)
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(pcId, app.nectarlink.android.mic.MicService.TOGGLE_NAME, enabled) }
                .onFailure { Log.w(TAG, "can't change the microphone toggle", it) }
        }
    }

    /**
     * Which PCs may browse this phone's storage, which may not ask for its microphone, and
     * which may ask it to unlock them.
     */
    private class PerPcToggles(
        val storageAllowed: Set<String>,
        val micOff: Set<String>,
        val unlockAllowed: Set<String>,
        val controlAllowed: Set<String>,
        val linksOff: Set<String>,
        val backupAllowed: Set<String>,
    )

    private fun perPcToggles(node: NectarlinkNode, ids: List<String>): PerPcToggles {
        val storage = mutableSetOf<String>()
        val micOff = mutableSetOf<String>()
        val unlock = mutableSetOf<String>()
        val control = mutableSetOf<String>()
        val linksOff = mutableSetOf<String>()
        val backup = mutableSetOf<String>()
        for (id in ids) {
            val toggles = runCatching { node.deviceToggles(id) }.getOrNull() ?: continue
            if (toggles.any { it.name == PhoneStorage.TOGGLE_NAME && it.enabled }) storage += id
            if (toggles.any { it.name == app.nectarlink.android.mic.MicService.TOGGLE_NAME && !it.enabled }) micOff += id
            if (toggles.any { it.name == UNLOCK_TOGGLE && it.enabled }) unlock += id
            if (toggles.any { it.name == CONTROL_TOGGLE && it.enabled }) control += id
            if (toggles.any { it.name == LINKS_TOGGLE && !it.enabled }) linksOff += id
            if (StoreCapabilities.backup() && toggles.any { it.name == BACKUP_TOGGLE && it.enabled }) backup += id
        }
        return PerPcToggles(storage, micOff, unlock, control, linksOff, backup)
    }

    /**
     * The Bluetooth beacon frames PC [pcId] may broadcast around now, for
     * "Wake when PC is nearby" to look for; empty until that PC has given its
     * beacon secret, which an older PC never does.
     */
    fun peerBeaconFrames(pcId: String): List<ByteArray> =
        runCatching { node?.peerBeaconFrames(pcId) }.getOrNull().orEmpty()

    /** The beacon UUIDs a macOS PC [pcId] may broadcast around now; empty for other PCs. */
    fun peerBeaconUuids(pcId: String): List<String> =
        runCatching { node?.peerBeaconUuids(pcId) }.getOrNull().orEmpty()

    // ---- Proximity awareness (#862) ----

    suspend fun pcSupportsProximity(pcId: String): Boolean = withContext(Dispatchers.IO) {
        runCatching { node?.peerOffers(pcId, "proximity") }.getOrNull() == true
    }

    /** Changes what this phone limits while it's away from PC [pcId], and how near counts. */
    fun setProximitySettings(pcId: String, settings: app.nectarlink.core.ProximitySettings) {
        _state.update { it.withProximitySettings(pcId, settings) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setProximitySettings(pcId, settings) }
                .onFailure { Log.w(TAG, "can't change the proximity settings", it) }
        }
    }

    /** "I'm at <PC>": counts as near PC [pcId] for an hour, or stops. */
    fun setProximityOverride(pcId: String, on: Boolean) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.setProximityOverride(pcId, on) }
                .onFailure { Log.w(TAG, "can't change I'm at", it) }
        }
    }

    /** Nearby devices or Bluetooth may have changed: the beacon listener looks again. */
    fun proximityAccessChanged() {
        proximityMonitor?.poke()
    }

    /**
     * "Measure where I sit": listens to PC [pcId]'s beacon for a few seconds
     * and, if it heard it, sets "At the desk" at that strength. False when it
     * heard nothing (the settings stay as they were). Finishes even if the
     * screen that asked goes away, so nothing is left half changed.
     */
    suspend fun measureProximity(pcId: String): Boolean = withContext(Dispatchers.IO + kotlinx.coroutines.NonCancellable) {
        startJob?.join()
        val currentNode = node ?: return@withContext false
        val before = _state.value.proximitySettings[pcId] ?: app.nectarlink.android.proximity.PROXIMITY_OFF
        // "On the same network" doesn't listen for the beacon; "In the same room" does.
        val listening = if (before.level == app.nectarlink.core.ProximityLevel.NETWORK) {
            before.copy(level = app.nectarlink.core.ProximityLevel.ROOM)
        } else {
            before
        }
        if (listening != before) runCatching { currentNode.setProximitySettings(pcId, listening) }
        val monitor = proximityMonitor
        monitor?.setFast(true)
        val median = try {
            delay(app.nectarlink.core.proximityCalibrationMs().toLong())
            runCatching { currentNode.proximityMedian(pcId) }.getOrNull()
        } finally {
            monitor?.setFast(false)
        }
        // The switches stay editable while it listens: build on what they
        // say now, not on what they said when it started.
        val latest = _state.value.proximitySettings[pcId] ?: before
        if (median == null) {
            // The level it listened at was only for the core, never shown.
            if (listening != before) runCatching { currentNode.setProximitySettings(pcId, latest) }
            return@withContext false
        }
        setProximitySettings(
            pcId,
            latest.copy(level = app.nectarlink.core.ProximityLevel.DESK, deskEnter = app.nectarlink.core.proximityDeskEnter(median)),
        )
        true
    }

    /** Until when (elapsed realtime) this phone asks for its PCs' beacon while "Wake when PC is nearby" is set up. */
    @Volatile private var beaconSetupUntilMs = 0L

    /**
     * Asks the PCs for their beacon for a few minutes, so Android can find one
     * while "Wake when PC is nearby" is set up: a PC broadcasts only while a
     * phone asks for it, and a phone asks for good once it's set up.
     */
    fun wantBeaconForSetup() {
        beaconSetupUntilMs = android.os.SystemClock.elapsedRealtime() + BEACON_SETUP_MS
        enqueueNotificationOp { it.updatePower(powerLevel(), capabilities(_state.value.notificationAccess)) }
        scope.launch {
            delay(BEACON_SETUP_MS + 1_000)
            enqueueNotificationOp { it.updatePower(powerLevel(), capabilities(_state.value.notificationAccess)) }
        }
    }

    /**
     * Lets [deviceId] open web links in this phone's browser, or not (on by default).
     * The core refuses its links while off.
     */
    fun setLinksAllowed(deviceId: String, allowed: Boolean) {
        _state.update { it.withLinksAllowed(deviceId, allowed) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(deviceId, LINKS_TOGGLE, allowed) }
                .onFailure { Log.w(TAG, "can't change the links toggle", it) }
        }
    }

    /**
     * Lets PC [pcId] keep a backup of this phone's texts, picture messages and call history
     * (#755), or not (off by default). Read-only: the PC never changes the phone's messages.
     */
    fun setBackupAllowed(pcId: String, allowed: Boolean) {
        if (!StoreCapabilities.backup()) return
        _state.update { it.withBackupAllowed(pcId, allowed) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(pcId, BACKUP_TOGGLE, allowed) }
                .onFailure { Log.w(TAG, "can't change the backup toggle", it) }
        }
    }

    /**
     * Lets [pcId] ask this phone to unlock it with the owner's fingerprint (off by default).
     * Off drops this phone's keys for that PC, and the core tells the PC to drop its copy.
     */
    fun setUnlockEnabled(pcId: String, enabled: Boolean) {
        _state.update { it.withUnlockEnabled(pcId, enabled) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(pcId, UNLOCK_TOGGLE, enabled) }
                .onFailure { Log.w(TAG, "can't change the unlock toggle", it) }
        }
    }

    /**
     * Lets another phone [deviceId] use this one as its touchpad and keyboard
     * target, or stops it (#651). Off by default; turning it off takes the
     * pointer away at once.
     */
    fun setControlAllowed(deviceId: String, allowed: Boolean) {
        _state.update { it.withControlAllowed(deviceId, allowed) }
        if (!allowed) app.nectarlink.android.elevated.DeviceControl.stop()
        app.nectarlink.android.elevated.DeviceControlRequest.dismiss(context, deviceId)
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(deviceId, CONTROL_TOGGLE, allowed) }
                .onFailure { Log.w(TAG, "can't change the control toggle", it) }
        }
    }

    fun clearWebcamRequest(pcId: String? = null) {
        if (pcId != null) WebcamRequests.dismiss(context, pcId)
        _state.update { s ->
            if (pcId == null || s.webcamRequest?.pcId == pcId) s.copy(webcamRequest = null) else s
        }
    }

    /** Sends a captured photo or scanned document back to the requesting PC (`camera.result`). */
    fun sendCameraCaptureResult(
        pcId: String,
        requestId: String,
        mode: String,
        fileName: String,
        mime: String,
        width: Int,
        height: Int,
        data: ByteArray,
    ) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            try {
                currentNode.sendCameraCaptureResult(
                    pcId = pcId,
                    requestId = requestId,
                    mode = mode,
                    fileName = fileName,
                    mime = mime,
                    width = width.coerceAtLeast(1).toUInt(),
                    height = height.coerceAtLeast(1).toUInt(),
                    data = data,
                )
            } catch (e: NectarlinkException) {
                _messages.tryEmit(describe(e))
            }
        }
    }

    /** Notifies the requesting PC that a Continuity Camera capture was cancelled (`camera.cancel`). */
    fun cancelCameraCapture(pcId: String, requestId: String, reason: String? = null) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.cancelCameraCapture(pcId, requestId, reason) }
        }
    }

    /** Active `(pcId, sorted URI strings)` opens/enqueues so rapid duplicate sends never race (#1542). */
    private val inFlightFileSends: MutableSet<Pair<String, List<String>>> =
        java.util.concurrent.ConcurrentHashMap.newKeySet()

    /**
     * Sends picked or shared files to a PC; problems arrive as messages.
     *
     * [onOpened] runs once every URI has been opened (or rejected), before
     * the transfer starts, so a short-lived caller can hold its temporary
     * read URI grants until the file descriptors are detached.
     */
    fun sendFiles(
        pcId: String,
        uris: List<Uri>,
        handoff: Boolean = false,
        showOfflineToast: Boolean = false,
        onOpened: (() -> Unit)? = null,
    ) {
        val sendKey = if (uris.isNotEmpty()) {
            // A handoff of a file being sent normally is a different send.
            pcId to (uris.map { it.toString() }.sorted() + if (handoff) listOf("handoff") else emptyList())
        } else {
            null
        }
        if (sendKey != null && !inFlightFileSends.add(sendKey)) {
            runCatching { onOpened?.invoke() }
            return
        }
        scope.launch(Dispatchers.IO) {
            var handedToSend = false
            try {
                val opened = try {
                    OutgoingFiles.openResultAndNotify(
                        open = { OutgoingFiles.open(context, uris) },
                        onTooMany = { err ->
                            val msg = err.limit?.let { context.getString(R.string.transfer_too_many_picked, it) }
                                ?: context.getString(R.string.transfer_too_many)
                            _messages.tryEmit(msg)
                            if (showOfflineToast) {
                                android.os.Handler(android.os.Looper.getMainLooper()).post {
                                    android.widget.Toast.makeText(context, msg, android.widget.Toast.LENGTH_LONG).show()
                                }
                            }
                        },
                        onOpened = onOpened,
                    )
                } catch (e: Exception) {
                    Log.w(TAG, "can't open outgoing files: ${e.javaClass.name}")
                    refreshSendQueue()
                    return@launch
                } ?: run {
                    refreshSendQueue()
                    return@launch
                }
                handedToSend = true
                send(
                    pcId,
                    opened.files,
                    handoff,
                    holdToken = opened.holdToken,
                    showOfflineToast = showOfflineToast,
                    onSettled = sendKey?.let { key -> { inFlightFileSends.remove(key) } },
                )
            } finally {
                if (!handedToSend && sendKey != null) {
                    inFlightFileSends.remove(sendKey)
                }
            }
        }
    }

    /** Sends a folder the user picked, with everything in it. */
    fun sendFolder(pcId: String, tree: Uri) {
        val sendKey = pcId to listOf("tree:$tree")
        if (!inFlightFileSends.add(sendKey)) return
        scope.launch(Dispatchers.IO) {
            var handedToSend = false
            try {
                val opened = try {
                    OutgoingFiles.openFolder(context, tree)
                } catch (_: OutgoingFiles.TooManyFiles) {
                    refreshSendQueue()
                    _messages.tryEmit(context.getString(R.string.transfer_too_many))
                    return@launch
                } catch (e: Exception) {
                    Log.w(TAG, "can't read a picked folder: ${e.javaClass.name}")
                    refreshSendQueue()
                    OutgoingFiles.OpenedFiles(emptyList(), null)
                }
                handedToSend = true
                send(
                    pcId,
                    opened.files,
                    holdToken = opened.holdToken,
                    onSettled = { inFlightFileSends.remove(sendKey) },
                )
            } finally {
                if (!handedToSend) {
                    inFlightFileSends.remove(sendKey)
                }
            }
        }
    }

    private fun send(
        pcId: String,
        files: List<FileToSend>,
        handoff: Boolean = false,
        holdToken: Long? = null,
        showOfflineToast: Boolean = false,
        onSettled: (() -> Unit)? = null,
    ) {
        if (files.isEmpty()) {
            if (holdToken != null) {
                OutgoingFiles.releaseGrantHold(holdToken)
            }
            onSettled?.invoke()
            refreshSendQueue()
            val msg = context.getString(R.string.transfer_nothing)
            _messages.tryEmit(msg)
            if (showOfflineToast) {
                android.os.Handler(android.os.Looper.getMainLooper()).post {
                    android.widget.Toast.makeText(context, msg, android.widget.Toast.LENGTH_SHORT).show()
                }
            }
            return
        }
        scope.launch(Dispatchers.IO) {
            var handedToCore = false
            var holdSettled = false
            try {
                startJob?.join()
                val node = node ?: return@launch
                // A LocalSend device isn't paired, so it's never online here, but a
                // send to it goes out at once rather than waiting for it.
                val isLocalSend = _state.value.localsendPeers.any { it.id == pcId }
                val wasOnline = _state.value.device(pcId)?.online == true || isLocalSend
                try {
                    val singleFileName = if (files.size == 1) {
                        when (val f = files[0]) {
                            is FileToSend.Fd -> f.name.takeIf { f.folder == null }
                            is FileToSend.Path -> f.name.takeIf { f.folder == null }
                            is FileToSend.Uri -> f.name.takeIf { f.folder == null }
                        }
                    } else {
                        null
                    }
                    handedToCore = true
                    val returnedId = if (handoff && singleFileName != null && app.nectarlink.core.isSafeHandoffDocument(singleFileName)) {
                        node.sendHandoffFiles(pcId, files)
                    } else {
                        node.sendFiles(pcId, files)
                    }
                    if (holdToken != null) {
                        if (isLocalSend || returnedId.startsWith("ls_")) {
                            OutgoingFiles.bindGrantHoldToTransfer(holdToken, returnedId)
                        } else {
                            OutgoingFiles.releaseGrantHold(holdToken)
                        }
                        holdSettled = true
                    }
                    refreshSendQueue()
                    if (!wasOnline) {
                        val name = _state.value.nameOf(pcId).orEmpty()
                        val qid = runCatching { node.latestQueuedIdForPeer(pcId) }.getOrNull()
                            ?: returnedId.takeIf { it.isNotBlank() }
                        emitOfflineQueuedNotice(pcId, name, qid)
                        if (showOfflineToast) {
                            val displayName = name.ifBlank { context.getString(R.string.your_pc) }
                            val msg = context.getString(R.string.send_queue_offline_toast, displayName)
                            android.os.Handler(android.os.Looper.getMainLooper()).post {
                                android.widget.Toast.makeText(context, msg, android.widget.Toast.LENGTH_SHORT).show()
                            }
                        }
                    }
                } catch (e: NectarlinkException) {
                    if (holdToken != null && !holdSettled) {
                        OutgoingFiles.releaseGrantHold(holdToken)
                        holdSettled = true
                    }
                    refreshSendQueue()
                    if (e is NectarlinkException.QueueFull) {
                        reportQueueFull(e)
                    } else {
                        val name = _state.value.nameOf(pcId).orEmpty()
                        _messages.tryEmit(
                            if (e is NectarlinkException.Denied) context.getString(R.string.transfer_off_for, name) else describe(e),
                        )
                    }
                }
            } finally {
                onSettled?.invoke()
                if (holdToken != null && !holdSettled) {
                    OutgoingFiles.releaseGrantHold(holdToken)
                    refreshSendQueue()
                }
                if (!handedToCore) {
                    OutgoingFiles.closeAll(files)
                }
            }
        }
    }

    fun acceptTransfer(id: String) {
        scope.launch(Dispatchers.IO) { runCatching { node?.acceptTransfer(id) } }
    }

    /**
     * Takes the sent, received, failed and cancelled transfers off Home. Only the list on Home:
     * the files and the Timeline keep them.
     */
    fun clearFinishedTransfers() {
        _state.update { s -> s.copy(transfers = s.transfers.withoutFinished()) }
    }

    fun cancelTransfer(id: String) {
        scope.launch(Dispatchers.IO) { runCatching { node?.cancelTransfer(id) } }
    }

    fun pauseTransfer(id: String) {
        scope.launch(Dispatchers.IO) { runCatching { node?.pauseTransfer(id) } }
    }

    fun resumeTransfer(id: String) {
        scope.launch(Dispatchers.IO) { runCatching { node?.resumeTransfer(id) } }
    }

    // ---- Send Queue ----

    private val refreshQueueRunning = java.util.concurrent.atomic.AtomicBoolean(false)
    private val refreshQueuePending = java.util.concurrent.atomic.AtomicBoolean(false)

    fun refreshSendQueue() {
        refreshQueuePending.set(true)
        if (!refreshQueueRunning.compareAndSet(false, true)) return
        scope.launch(Dispatchers.IO) {
            try {
                while (refreshQueuePending.compareAndSet(true, false)) {
                    val currentNode = node ?: break
                    val epochBeforeRead = OutgoingFiles.currentGrantEpoch()
                    val rawItems = runCatching { currentNode.sendQueue(null) }.getOrNull()
                    if (rawItems != null) {
                        val activeUris = rawItems.flatMap { it.files }.mapNotNull { it.uri }.toSet()
                        if (!OutgoingFiles.pruneUnusedGrants(context, activeUris, snapshotEpoch = epochBeforeRead)) {
                            // A grant hold changed while reading send_queue; re-loop for a fresh snapshot.
                            refreshQueuePending.set(true)
                        }
                    }
                    val items = rawItems?.map { it.toUi() }.orEmpty()
                    _state.update { prev ->
                        val merged = items.map { item ->
                            if (item.kind.isFileBacked() && item.status is app.nectarlink.core.FfiQueueStatus.Sending) {
                                val targetId = item.activeTransferId ?: item.id
                                val liveTransfer = prev.transfers.firstOrNull {
                                    it.id == targetId && it.direction == TransferDirection.OUTGOING
                                }
                                val prevItem = prev.sendQueue.firstOrNull { it.id == item.id }
                                val liveDone = maxOf(
                                    item.bytesDone,
                                    liveTransfer?.done?.toLong() ?: 0L,
                                    prevItem?.bytesDone ?: 0L,
                                )
                                val liveTotal = if (item.totalBytes > 0L) {
                                    item.totalBytes
                                } else {
                                    liveTransfer?.total?.toLong() ?: prevItem?.totalBytes ?: 0L
                                }
                                item.copy(
                                    totalBytes = liveTotal.coerceAtLeast(0L),
                                    bytesDone = liveDone.coerceIn(0L, liveTotal.coerceAtLeast(0L)),
                                )
                            } else {
                                item
                            }
                        }
                        prev.copy(sendQueue = merged)
                    }
                    resendFailedClips(items)
                }
            } finally {
                refreshQueueRunning.set(false)
                if (refreshQueuePending.get()) {
                    refreshSendQueue()
                }
            }
        }
    }

    fun cancelQueueItem(id: String) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.cancelQueueItem(id) }
            refreshSendQueue()
        }
    }

    fun cancelAllQueueItems(peerId: String? = null) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.cancelAllQueueItems(peerId) }
            refreshSendQueue()
        }
    }

    fun retryQueueItem(id: String) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            try {
                node?.retryQueueItem(id)
            } catch (e: NectarlinkException.QueueFull) {
                reportQueueFull(e)
            } catch (_: Exception) {
                // Handled by refresh below.
            }
            refreshSendQueue()
        }
    }

    fun dismissQueueFullNotice() {
        _state.update { if (it.queueFullNotice != null) it.copy(queueFullNotice = null) else it }
    }

    private fun reportQueueFull(e: NectarlinkException.QueueFull) {
        val notice = app.nectarlink.android.files.QueueFullMessages.notice(context, e)
        _state.update { it.copy(queueFullNotice = notice) }
        TransferNotifications.queueRefused(context, notice.title, notice.message)
    }

    fun clearFinishedQueueItems(peerId: String? = null) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.clearFinishedQueueItems(peerId) }
            refreshSendQueue()
        }
    }

    // ---- Clips left in the queue (#1197) ----

    /** When a clip last started on its way to each PC: a clip queued for it before then is old. */
    private val clipSentAtMs = java.util.concurrent.ConcurrentHashMap<String, Long>()

    /**
     * Clips already sent again by themselves, with the connection (session epoch) it was on:
     * once per connection, so another failure waits for Resend or Dismiss, or the next one.
     */
    private val clipsResent = java.util.concurrent.ConcurrentHashMap<String, ULong>()

    /** PCs whose queued clips are being looked at now, so a burst of queue changes looks once. */
    private val clipsSettling: MutableSet<String> = java.util.concurrent.ConcurrentHashMap.newKeySet()

    /** A clip went to [pcId] (or was queued for it), started at [startedAtMs]. */
    private fun noteClipSent(pcId: String, startedAtMs: Long) {
        clipSentAtMs.merge(pcId, startedAtMs, ::maxOf)
        settleQueuedClips(pcId, mayResend = false)
    }

    /** A clip that failed for a PC that's here gets its one more go on this connection. */
    private fun resendFailedClips(queue: List<QueueItemUi>) {
        // Sent or gone from the queue: nothing to remember about it.
        val queued = queue.map { it.id }.toSet()
        clipsResent.keys.retainAll(queued)
        val online = _state.value.devices.filter { it.online }.map { it.id }.toSet()
        queue.filter {
            it.kind.isClipboard() && it.status is FfiQueueStatus.Failed && it.peerId in online &&
                clipsResent[it.id] == null
        }
            .map { it.peerId }
            .distinct()
            .forEach { settleQueuedClips(it, mayResend = true) }
    }

    /**
     * Drops the clips queued for [pcId] that something newer replaced and, when [mayResend],
     * sends a failed one again while [pcId] is connected ([ClipboardResend]).
     */
    private fun settleQueuedClips(pcId: String, mayResend: Boolean) {
        if (mayResend && !clipsSettling.add(pcId)) return
        scope.launch(Dispatchers.IO) {
            try {
                startJob?.join()
                if (mayResend) {
                    // A link that just came up, or the try that just failed on it: give it a
                    // moment first.
                    delay(CLIP_RESEND_SETTLE_MS)
                }
                val currentNode = node ?: return@launch
                // Which connection this is; none while the PC is away, and then nothing goes again.
                val epoch = if (mayResend) runCatching { currentNode.sessionEpoch(pcId) }.getOrNull() else null
                val queue = runCatching { currentNode.sendQueue(pcId).map { it.toUi() } }.getOrNull() ?: return@launch
                val plan = ClipboardResend.plan(
                    queue = queue,
                    peerId = pcId,
                    nowMs = System.currentTimeMillis(),
                    lastSentAtMs = clipSentAtMs[pcId],
                    resent = clipsResent.filterValues { it == epoch }.keys,
                    mayResend = epoch != null,
                )
                if (plan.isEmpty) return@launch
                for (id in plan.drop) {
                    clipsResent.remove(id)
                    runCatching { currentNode.cancelQueueItem(id) }
                        .onFailure { Log.d(TAG, "old clip not dropped from the queue: ${it.javaClass.name}") }
                }
                if (plan.resend != null && epoch != null) {
                    clipsResent[plan.resend] = epoch
                    runCatching { currentNode.retryQueueItem(plan.resend) }
                        .onFailure { Log.d(TAG, "failed clip not sent again: ${it.javaClass.name}") }
                }
                refreshSendQueue()
            } finally {
                if (mayResend) clipsSettling.remove(pcId)
            }
        }
    }

    private fun emitOfflineQueuedNotice(pcId: String, pcName: String, queueId: String? = null) {
        val resolvedQueueId = queueId ?: runCatching { node?.latestQueuedIdForPeer(pcId) }.getOrNull()
        val displayName = pcName.ifBlank { context.getString(R.string.your_pc) }
        val message = context.getString(R.string.send_queue_offline_toast, displayName)
        _queuedNotices.tryEmit(
            OfflineQueuedNotice(
                message = message,
                queueId = resolvedQueueId,
                peerId = pcId,
            ),
        )
    }

    // ---- When the phone looks for its PCs (#397) ----

    /** One at a time: the network, links, settings and the timer all change these. */
    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    private val dialing = Dispatchers.Default.limitedParallelism(1)

    private fun onDialing(block: () -> Unit) {
        scope.launch(dialing) { block() }
    }

    /**
     * Tells the core whether to dial PCs: only with Wi-Fi, Ethernet, USB, a
     * VPN or the phone's own hotspot or tethering, and then only as Known
     * networks only and Stop looking after allow. Returns whether it asked
     * the core to look at the network again. Runs on [dialing].
     */
    private fun applyDialing(): Boolean {
        val previous = links
        val current = network.links()
        links = current
        val local = current.local
        val node = node
        if (node != null && current.mdnsAddresses != mdnsTold) {
            runCatching { node.setLanAddresses(current.mdnsAddresses) }
            mdnsTold = current.mdnsAddresses
        }
        // A hotspot or tethering that started or stopped changes no default
        // network, but iroh still has to pick up (or drop) its address.
        val recheck = node != null && current.mdnsAddresses != previous.mdnsAddresses
        if (recheck) scope.launch { runCatching { node.networkChanged() } }
        // Known networks only judges the network the phone is on. With only
        // mobile data that's none, so a PC on the hotspot or cable is always
        // allowed, as over a USB link. Sharing Wi-Fi, the Wi-Fi is judged.
        val id = reconnect.currentNetwork()
        if (id != lastNetwork) {
            // Somewhere else now: worth trying again, with the wait from the start.
            lastNetwork = id
            reconnect.reset()
            cancelGiveUpCheck()
        }
        runCatching { node?.setLocalNetwork(local && reconnect.allows(id)) }
        val pause = when {
            !local || _state.value.usbOnly -> null
            reconnect.gaveUp -> DialingPause.GaveUp
            reconnect.unknownNetwork(id) -> DialingPause.UnknownNetwork
            else -> null
        }
        _state.update { it.copy(hasNetwork = local, onOwnHotspot = current.onOwnHotspot, dialingPause = pause) }
        reviewDialing()
        return recheck
    }

    /** Counts how long no PC has been reachable, and stops looking once it's been too long. Runs on [dialing]. */
    private fun reviewDialing() {
        val state = _state.value
        val anyOnline = state.devices.any { it.online }
        val trying = state.hasNetwork && state.dialingPause == null && !state.awayMode && !state.usbOnly &&
            state.devices.any { !it.isAndroid && it.reconnect }
        val now = android.os.SystemClock.elapsedRealtime()
        val gaveUpBefore = reconnect.gaveUp
        reconnect.note(anyOnline, trying, now)
        if (reconnect.gaveUp != gaveUpBefore) {
            // Gave up just now, or a PC came back after it had: tell the core.
            applyDialing()
            return
        }
        val left = reconnect.remainingMs(now)
        if (!trying || anyOnline || left == null) {
            cancelGiveUpCheck()
        } else if (giveUpCheck == null) {
            giveUpCheck = scope.launch(dialing) {
                delay(left + 1_000L)
                giveUpCheck = null
                reviewDialing()
            }
        }
    }

    private fun cancelGiveUpCheck() {
        giveUpCheck?.cancel()
        giveUpCheck = null
    }

    /** A PC came online directly: the network the phone is on now is one where PCs are found. */
    private fun learnNetwork(link: Link) {
        // Not over the cable, through adb or USB tethering: that says nothing about the Wi-Fi.
        if (link is Link.Online && !link.relayed && !link.usb && !link.usbNetwork) {
            reconnect.learn(reconnect.currentNetwork())
        }
    }

    /** NectarLink was opened: look for PCs again, even after giving up or while backing off. */
    fun retryReconnecting() {
        onDialing {
            if (reconnect.gaveUp) {
                reconnect.reset()
                cancelGiveUpCheck()
                applyDialing()
            } else {
                val currentState = _state.value
                if (LocalLinks.shouldNudgeOnResume(
                        hasOfflineReconnectingPeer = currentState.devices.any { !it.isAndroid && !it.online && it.reconnect },
                        hasNetwork = currentState.hasNetwork,
                        awayMode = currentState.awayMode,
                        usbOnly = currentState.usbOnly,
                        dialingPaused = currentState.dialingPause != null,
                    )
                ) {
                    reconnectIfOffline()
                }
            }
        }
    }

    val reconnectKnownOnly: Boolean get() = reconnect.knownOnly
    val reconnectGiveUpMinutes: Int get() = reconnect.giveUpMinutes
    val reconnectKnownNetworks: Int get() = reconnect.knownCount

    fun setReconnectKnownOnly(on: Boolean) {
        reconnect.knownOnly = on
        onDialing { applyDialing() }
    }

    fun setReconnectGiveUpMinutes(minutes: Int) {
        reconnect.giveUpMinutes = minutes
        onDialing {
            reconnect.reset()
            cancelGiveUpCheck()
            applyDialing()
        }
    }

    fun forgetReconnectNetworks() {
        reconnect.forgetNetworks()
        onDialing { applyDialing() }
    }

    // ---- LocalSend interop & Mobile Data (Away mode) ----

    fun setAwayMode(enabled: Boolean) {
        app.nectarlink.android.ui.Preferences.setAwayModeEnabled(context, enabled)
        _state.update { it.copy(awayMode = enabled) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.setAwayMode(enabled) }
        }
        onDialing { reviewDialing() }
    }

    /** Reaches PCs only through a USB cable (the Quick Settings tile and Settings both switch this). */
    fun setUsbOnly(enabled: Boolean) {
        app.nectarlink.android.ui.Preferences.setUsbOnlyEnabled(context, enabled)
        _state.update { it.copy(usbOnly = enabled) }
        if (!enabled) {
            // Back to the usual: running, and in the foreground while a PC is paired.
            startCore(allowForegroundFallback = true)
            if (_state.value.devices.isNotEmpty()) ConnectionService.start(context, allowForegroundFallback = true)
        }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.setUsbOnly(enabled) }
            updateLocalSendMulticast(_state.value.localsendEnabled)
        }
        onDialing { applyDialing() }
    }

    /**
     * Hands the core a nonce the PC [pc] sent through adb
     * ([app.nectarlink.android.usb.AdbProbeProvider], which answers only the shell), so the
     * USB tunnel that PC opens next may pair. Returns this phone's device ID, or null while
     * the core isn't running: the PC asks only a phone that answered it.
     */
    fun allowUsbPairing(pc: String, nonce: String): String? =
        runCatching { node?.allowUsbPairing(pc, nonce) }
            .onFailure { Log.w(TAG, "couldn't hand the core a USB nonce", it) }
            .getOrNull()

    /** Lets PCs reach this phone over Bluetooth when nothing else does, or stops it (#313). */
    fun setBluetoothLink(enabled: Boolean) {
        app.nectarlink.android.ui.Preferences.setBluetoothLinkEnabled(context, enabled)
        _state.update { it.copy(bluetoothLink = enabled) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val running = node
            if (enabled && running != null) startBluetoothLink(running) else bluetoothLink.stop()
            refreshBluetoothLinkStatus()
        }
    }

    /**
     * Looks at the Bluetooth link again: Settings came back to the front, where the
     * permission may have been allowed or Bluetooth turned on or paired meanwhile.
     */
    fun recheckBluetoothLink() {
        scope.launch(Dispatchers.IO) {
            node?.let { startBluetoothLink(it) }
            refreshBluetoothLinkStatus()
        }
    }

    private fun startBluetoothLink(node: NectarlinkNode) {
        if (!app.nectarlink.android.ui.Preferences.isBluetoothLinkEnabled(context)) return
        if (!app.nectarlink.android.bluetooth.BluetoothLink.hasPermission(context)) return
        val port = runCatching { node.startBluetoothListener() }.getOrNull() ?: return
        bluetoothLink.start(port.toInt())
    }

    /** Works out the Bluetooth link's status for Settings, and logs each change at info level. */
    private fun refreshBluetoothLinkStatus() {
        val link = app.nectarlink.android.bluetooth.BluetoothLink
        val pcs = _state.value.devices.filter { !it.isAndroid }
        val facts = app.nectarlink.android.bluetooth.BluetoothLinkFacts(
            enabled = app.nectarlink.android.ui.Preferences.isBluetoothLinkEnabled(context),
            hasAdapter = link.hasAdapter(context),
            permitted = link.hasPermission(context),
            adapterOn = link.isOn(context),
            pcPaired = link.hasPairedPc(context),
            connectedOverBluetooth = pcs.any { (it.link as? Link.Online)?.bluetooth == true },
            pcOffline = pcs.any { !it.online },
        )
        val status = app.nectarlink.android.bluetooth.BluetoothLinkStatusLogic.status(facts)
        _state.update { if (it.bluetoothLinkStatus == status) it else it.copy(bluetoothLinkStatus = status) }
        if (loggedBluetoothLinkStatus.getAndSet(status) != status) {
            Log.i(TAG, "Bluetooth link: ${status.logWord}")
            // The activity log, which a report includes.
            runCatching { app.nectarlink.core.logBluetoothLinkState(status.logWord) }
        }
    }

    internal fun onScreenInteractiveChanged(interactive: Boolean) {
        screenInteractive = interactive
        updateLocalSendMulticast(_state.value.localsendEnabled, interactive)
        scope.launch(discoveryPace) {
            startJob?.join()
            runCatching { node?.setScreenInteractive(screenInteractive) }
        }
    }

    private fun updateLocalSendMulticast(
        enabled: Boolean,
        interactive: Boolean = context.getSystemService(android.os.PowerManager::class.java)?.isInteractive != false,
    ) {
        val shouldHold = enabled && interactive && isRunning && !_state.value.usbOnly
        localsendMulticast?.runCatching { if (shouldHold) { if (!isHeld) acquire() } else if (isHeld) release() }
    }

    suspend fun relaySnapshot(): RelaySnapshot? = withContext(Dispatchers.IO) {
        runCatching { node?.relaySnapshot() }.getOrNull()
    }

    suspend fun editRelay(url: String, action: RelayEdit): RelayEditResult = withContext(Dispatchers.IO) {
        runCatching { node?.editRelay(url, action) }.getOrNull() ?: RelayEditResult.FAILED
    }

    suspend fun checkRelays(): List<RelayProbe> = try {
        node?.checkRelays().orEmpty()
    } catch (e: CancellationException) {
        throw e
    } catch (e: IllegalStateException) {
        // The node can be closed while the settings dialog is open.
        emptyList()
    }

    fun setLocalSendEnabled(enabled: Boolean) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            try {
                currentNode.setLocalsendEnabled(enabled)
            } catch (e: NectarlinkException) {
                _messages.tryEmit(describe(e))
            }
            updateLocalSendMulticast(enabled)
            syncLocalSendState()
        }
    }

    fun refreshLocalSend() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.refreshLocalsend() }
            syncLocalSendState()
        }
    }

    private fun syncLocalSendState() {
        val currentNode = node ?: return
        val enabled = runCatching { currentNode.localsendEnabled() }.getOrDefault(false)
        val peers = if (enabled) {
            runCatching { currentNode.localsendPeers() }.getOrDefault(emptyList())
        } else {
            emptyList()
        }
        updateLocalSendMulticast(enabled)
        _state.update { it.copy(localsendEnabled = enabled, localsendPeers = peers) }
    }

    // ---- Clipboard ----

    @Volatile private var lastAutoSentClip: Pair<String, String?>? = null
    @Volatile private var lastAutoSentAtMs: Long = 0L
    private val startupClipboardRunSeq = AtomicLong(0L)
    private val startupClipboardGate = StartupClipboardSync.Gate()
    private val _askStartupSync = MutableStateFlow(false)
    val askStartupSync = _askStartupSync.asStateFlow()

    fun answerStartupSync(allow: Boolean) {
        PhoneClipboard.setStartupSync(context, allow)
        _askStartupSync.value = false
        if (allow) trySyncStartupClipboard()
    }

    /** Called when Elevated connects or changes state; checks once for a pre-start clip (#1315). */
    fun onElevatedChanged() {
        trySyncStartupClipboard()
    }

    /**
     * With Elevated running and clipboard sharing on, reads the current clipboard
     * once when the app starts or the helper connects and syncs it like a fresh
     * copy if it is newer than what was last synced (#1315). Without Elevated,
     * nothing happens.
     */
    internal fun trySyncStartupClipboard() {
        if (!Elevated.helperRunning) return
        val runId = startupClipboardRunSeq.get()
        val helperGen = Elevated.helperGeneration
        if (runId <= 0L || helperGen <= 0L) return
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            if (!Elevated.helperRunning || Elevated.helperGeneration != helperGen) return@launch
            val targets = autoClipboardTargets()
            // Ask before reading the clipboard or opening the short connection window.
            if (BuildConfig.PLAY && PhoneClipboard.startupSync(context) != true) {
                if (targets.isNotEmpty() && !startupClipboardGate.isSettled(runId, helperGen)) {
                    _askStartupSync.value = PhoneClipboard.startupSync(context) == null
                }
                return@launch
            }
            val nowElapsed = android.os.SystemClock.elapsedRealtime()
            if (!startupClipboardGate.beginAttempt(
                    coreRunId = runId,
                    helperGeneration = helperGen,
                    elevatedRunning = Elevated.helperRunning,
                    hasOnlineTarget = targets.isNotEmpty(),
                    nowElapsedMs = nowElapsed,
                )
            ) {
                return@launch
            }
            var settled = false
            try {
                val read = Elevated.readClipboard()
                if (read is Elevated.ClipboardRead.Unavailable) {
                    return@launch
                }
                settled = true
                // A live copy or incoming PC clip may have arrived while the helper read was in flight.
                if (startupClipboardGate.isSettled(runId, helperGen)) return@launch
                val candidate = when (read) {
                    is Elevated.ClipboardRead.Clip -> StartupClipboardSync.Candidate(
                        text = read.text,
                        html = read.html,
                        sensitive = read.sensitive,
                        own = read.own,
                        timestampMs = read.timestampMs,
                    )
                    Elevated.ClipboardRead.Empty -> null
                    Elevated.ClipboardRead.Unavailable -> return@launch
                }
                val latestHistory = _state.value.clipboardHistory.maxByOrNull { it.timestamp }
                val lastSynced = StartupClipboardSync.effectiveLastSynced(
                    persisted = PhoneClipboard.lastSynced(context),
                    latestHistoryTimestampSec = latestHistory?.timestamp,
                    latestHistoryText = latestHistory?.takeIf { it.kind == ClipboardItemKind.TEXT }?.text,
                )
                val recentEcho = candidate != null && PhoneClipboard.isRecentEcho(
                    candidate.text,
                    if (candidate.sensitive) null else candidate.html,
                )
                val liveTargets = autoClipboardTargets()
                val decision = StartupClipboardSync.decide(
                    elevatedRunning = Elevated.helperRunning,
                    sharingEnabled = liveTargets.isNotEmpty(),
                    candidate = candidate,
                    lastSynced = lastSynced,
                    recentEcho = recentEcho,
                    syncPasswords = PhoneClipboard.syncPasswords(context),
                    play = BuildConfig.PLAY,
                )
                when (decision) {
                    is StartupClipboardSync.Decision.SyncText -> {
                        val clipTs = candidate?.timestampMs ?: 0L
                        lastAutoSentClip = decision.text to decision.html
                        lastAutoSentAtMs = android.os.SystemClock.elapsedRealtime()
                        PhoneClipboard.recordLocalCopy(decision.text, decision.html)
                        var sentAny = false
                        for (pc in liveTargets) {
                            val startedAtMs = System.currentTimeMillis()
                            runCatching { currentNode.sendClipboardRich(pc.id, decision.text, decision.html, null) }
                                .onSuccess {
                                    noteClipSent(pc.id, startedAtMs)
                                    sentAny = true
                                }
                                .onFailure { Log.d(TAG, "startup clipboard not sent: ${it.javaClass.name}") }
                        }
                        if (sentAny) {
                            PhoneClipboard.recordSyncedText(
                                context,
                                decision.text,
                                decision.html,
                                maxOf(System.currentTimeMillis(), clipTs),
                            )
                        }
                    }
                    is StartupClipboardSync.Decision.SyncSensitive -> {
                        val clipTs = candidate?.timestampMs ?: 0L
                        var sentAny = false
                        for (pc in liveTargets) {
                            val startedAtMs = System.currentTimeMillis()
                            runCatching { currentNode.sendClipboardPrivate(pc.id, decision.text) }
                                .onSuccess {
                                    noteClipSent(pc.id, startedAtMs)
                                    sentAny = true
                                }
                                .onFailure { Log.d(TAG, "startup private clip not sent: ${it.javaClass.name}") }
                        }
                        if (sentAny) {
                            PhoneClipboard.recordSyncedText(
                                context,
                                decision.text,
                                null,
                                maxOf(System.currentTimeMillis(), clipTs),
                            )
                        }
                    }
                    is StartupClipboardSync.Decision.Skip -> Unit
                }
            } finally {
                startupClipboardGate.finishAttempt(runId, helperGen, settled)
            }
        }
    }

    /**
     * Sends text (and optional HTML) to every connected PC (or to `pcId` when chosen via Direct Share);
     * returns what to tell the user. Waits for the core when the app was just launched.
     */
    suspend fun sendClipboard(text: String, pcId: String? = null, html: String? = null): String =
        sendToPcs(
            image = false,
            pcId = pcId,
            onAccepted = {
                PhoneClipboard.recordSyncedText(context, text, html)
                startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
            },
        ) { node, pc -> node.sendClipboardRich(pc, text, html, null) }

    /** Sends what a password manager copied, when the user chose that. Never queued. */
    suspend fun sendClipboardSensitive(text: String, pcId: String? = null): String =
        sendToPcs(
            image = false,
            pcId = pcId,
            onAccepted = {
                PhoneClipboard.recordSyncedText(context, text, null)
                startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
            },
        ) { node, pc -> node.sendClipboardPrivate(pc, text) }

    /** A password manager copied this in the background while Elevated is running. */
    fun onElevatedSensitiveCopied(text: String, timestampMs: Long = 0L) {
        if (text.isBlank()) return
        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
        if (!PhoneClipboard.syncPasswords(context) || PhoneClipboard.isRecentEcho(text, null)) return
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            var sentAny = false
            for (pc in autoClipboardTargets()) {
                val startedAtMs = System.currentTimeMillis()
                runCatching { currentNode.sendClipboardPrivate(pc.id, text) }
                    .onSuccess {
                        noteClipSent(pc.id, startedAtMs)
                        sentAny = true
                    }
                    .onFailure { Log.d(TAG, "private clip not sent: ${it.javaClass.name}") }
            }
            if (sentAny) {
                PhoneClipboard.recordSyncedText(context, text, null, maxOf(System.currentTimeMillis(), timestampMs))
            }
        }
    }

    /**
     * Automatically sends non-sensitive text copied in the background while Elevated mode is running.
     * Skips clips NectarLink itself wrote from a PC (`PhoneClipboard.isRecentEcho`).
     */
    /** Tells [pcId] how loud to play this phone's sound (#577): the volume keys. */
    fun mirrorVolume(pcId: String, level: Int) {
        scope.launch(Dispatchers.IO) {
            runCatching { node?.mirrorVolume(pcId, level.coerceIn(0, 100).toUByte()) }
                .onFailure { Log.w(TAG, "can't tell the PC the sound volume", it) }
        }
    }

    /**
     * The phone's screen, turned off while PCs mirror it, was lit on the phone
     * (#1424): it stays on for the rest of that mirroring, for [only] (every
     * PC when null), and each PC it was off for is told [why].
     */
    fun screenLitHere(why: app.nectarlink.core.ScreenLit, only: String? = null) {
        val pcs = platform.screenLitHere(only)
        if (pcs.isEmpty()) return
        Log.i(TAG, "the phone's screen was lit on the phone (${why.name.lowercase()}): on for the rest of this mirroring")
        scope.launch(Dispatchers.IO) {
            for (pc in pcs) {
                runCatching { node?.mirrorScreenLit(pc, why) }
                    .onFailure { Log.w(TAG, "can't tell the PC the phone's screen is on", it) }
            }
        }
    }

    private val screenAlerts = app.nectarlink.android.mirror.ScreenBack.Alerts()

    /**
     * A call rings or an alarm goes off (a full-screen notification, [key]
     * posted for time [at], or the phone ringing when [key] is null): a screen
     * turned off for PCs lights, so it shows (#1424).
     */
    fun lightScreenForAlert(key: String? = null, at: Long = 0L) {
        if (!app.nectarlink.android.mirror.StreamPower.dark) return
        if (key != null && !screenAlerts.firstTime(key, at)) return
        screenLitHere(app.nectarlink.core.ScreenLit.ALERT)
    }

    /** Elevated's taps are refused: tells the PC that sent the last ones what to turn on. */
    fun onElevatedInputBlocked() {
        val (pcId, session) = PhonePlatform.lastMirrorInput ?: return
        val appWindow = session != PhonePlatform.SCREEN
        // Assist takes the PC's input on the phone's own screen (#1288), not in app windows (#1509).
        if (!Elevated.shouldNotifyInputBlocked(InputService.running, appWindow)) return
        if (appWindow && !Elevated.markAppWindowInputBlockedNotified(pcId, session)) return
        notifyInputBlocked(pcId, session)
    }

    /** Tells a PC that the phone refused Elevated's input for [session] (#1509). */
    fun notifyInputBlocked(pcId: String, session: UInt) {
        scope.launch(Dispatchers.IO) {
            runCatching { node?.mirrorInputBlocked(pcId, session) }
        }
    }

    fun onElevatedClipboardChanged(text: String, html: String?, timestampMs: Long = 0L) {
        if (text.isBlank() || PhoneClipboard.isRecentEcho(text, html)) return
        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
        val now = android.os.SystemClock.elapsedRealtime()
        val key = text to html
        if (lastAutoSentClip == key && (now - lastAutoSentAtMs) in 0..1_500L) return
        lastAutoSentClip = key
        lastAutoSentAtMs = now
        PhoneClipboard.recordLocalCopy(text, html)
        scope.launch(Dispatchers.IO) {
            if (Build.FINGERPRINT.startsWith("generic") || Build.HARDWARE.contains("ranchu")) {
                delay(80)
            }
            startJob?.join()
            val currentNode = node ?: return@launch
            var sentAny = false
            for (pc in autoClipboardTargets()) {
                val startedAtMs = System.currentTimeMillis()
                runCatching { currentNode.sendClipboardRich(pc.id, text, html, null) }
                    .onSuccess {
                        noteClipSent(pc.id, startedAtMs)
                        sentAny = true
                    }
                    .onFailure { Log.d(TAG, "auto clipboard not sent: ${it.javaClass.name}") }
            }
            if (sentAny) {
                PhoneClipboard.recordSyncedText(context, text, html, maxOf(System.currentTimeMillis(), timestampMs))
            }
        }
    }

    /**
     * Where a copy goes by itself: connected devices this phone shares its
     * clipboard with, less PCs it's away from with "Clipboard sync only while
     * I'm near" on (#862). Sending it yourself still works.
     */
    private fun autoClipboardTargets(): List<Device> {
        val current = node
        return _state.value.devices.filter {
            it.online && app.nectarlink.android.clipboard.ClipboardPeers.shares(context, it.id) &&
                !(current != null && runCatching { current.proximityPausesClipboard(it.id) }.getOrDefault(false))
        }
    }

    private val autoImageSendLock = Mutex()
    private val autoClipboardImageTracker = AutoClipboardImage.Tracker()
    private val newestScreenshotAtMs = AtomicLong()

    /**
     * Automatically sends an image copied on the phone while Elevated is running (#1499).
     * Shares [autoImageSendLock] and [autoClipboardImageTracker] with [onScreenshot] so a
     * screenshot synced automatically isn't sent twice, skips PC echoes, enforces the 20 MiB
     * background cap with a notice, and respects per-device clipboard sharing and proximity.
     */
    fun onElevatedClipboardImageChanged(event: Elevated.ClipboardImageEvent) {
        scope.launch(Dispatchers.IO) {
            autoImageSendLock.withLock {
                startJob?.join()
                val currentNode = node ?: return@withLock
                val targets = autoClipboardTargets()
                val nowElapsed = android.os.SystemClock.elapsedRealtime()
                when (event) {
                    is Elevated.ClipboardImageEvent.TooLarge -> {
                        val parsedUri = runCatching { Uri.parse(event.uri) }.getOrNull()
                        val decision = autoClipboardImageTracker.preflight(
                            source = AutoClipboardImage.Source.CLIPBOARD,
                            uri = event.uri,
                            targetIds = targets.map { it.id },
                            sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                            timestampMs = event.timestampMs,
                            sensitive = false,
                            own = false,
                            recentUriEcho = parsedUri != null && PhoneClipboard.isRecentUriEcho(parsedUri),
                            nowElapsedMs = nowElapsed,
                        )
                        if (decision is AutoClipboardImage.Decision.NotifyTooLarge && decision.showNotice) {
                            autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, nowElapsed)
                            notifyAutoClipboardImageTooLarge()
                        }
                    }
                    is Elevated.ClipboardImageEvent.Ready -> {
                        val parsedUri = runCatching { Uri.parse(event.uri) }.getOrNull()
                        val preflight = autoClipboardImageTracker.preflight(
                            source = AutoClipboardImage.Source.CLIPBOARD,
                            uri = event.uri,
                            targetIds = targets.map { it.id },
                            sizeBytes = event.size,
                            timestampMs = event.timestampMs,
                            sensitive = false,
                            own = false,
                            recentUriEcho = parsedUri != null && PhoneClipboard.isRecentUriEcho(parsedUri),
                            nowElapsedMs = nowElapsed,
                        )
                        val candidateTargetIds = when (preflight) {
                            is AutoClipboardImage.Decision.Proceed -> preflight.targetIds
                            is AutoClipboardImage.Decision.NotifyTooLarge -> {
                                if (preflight.showNotice) {
                                    autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, nowElapsed)
                                    notifyAutoClipboardImageTooLarge()
                                }
                                return@withLock
                            }
                            is AutoClipboardImage.Decision.Skip -> return@withLock
                        }
                        val rawBytes = Elevated.fetchClipboardImage(event.seq) ?: return@withLock
                        val image = when (
                            val prepared = PhoneClipboard.prepareImageBytes(
                                rawBytes,
                                AutoClipboardImage.MAX_BYTES,
                            )
                        ) {
                            is PhoneClipboard.ImageResult.Ready -> prepared.image
                            PhoneClipboard.ImageResult.TooLarge -> {
                                val tooLargeNow = android.os.SystemClock.elapsedRealtime()
                                val notice = autoClipboardImageTracker.preflight(
                                    source = AutoClipboardImage.Source.CLIPBOARD,
                                    uri = event.uri,
                                    targetIds = candidateTargetIds,
                                    sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                                    timestampMs = event.timestampMs,
                                    sensitive = false,
                                    own = false,
                                    recentUriEcho = false,
                                    nowElapsedMs = tooLargeNow,
                                )
                                if (notice is AutoClipboardImage.Decision.NotifyTooLarge && notice.showNotice) {
                                    autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, tooLargeNow)
                                    notifyAutoClipboardImageTooLarge()
                                }
                                return@withLock
                            }
                            PhoneClipboard.ImageResult.Unreadable -> return@withLock
                        }
                        val contentHash = AutoClipboardImage.imageHash(image.bytes)
                        val liveTargetIds = autoClipboardTargets()
                            .map { it.id }
                            .filter { it in candidateTargetIds }
                        val afterElapsed = android.os.SystemClock.elapsedRealtime()
                        val postDecision = autoClipboardImageTracker.decideAfterRead(
                            source = AutoClipboardImage.Source.CLIPBOARD,
                            uri = event.uri,
                            contentHash = contentHash,
                            sizeBytes = image.bytes.size.toLong(),
                            targetIds = liveTargetIds,
                            timestampMs = event.timestampMs,
                            recentImageHashEcho = PhoneClipboard.isRecentImageHashEcho(contentHash),
                            nowElapsedMs = afterElapsed,
                        )
                        val sendTargetIds = when (postDecision) {
                            is AutoClipboardImage.Decision.Proceed -> postDecision.targetIds
                            is AutoClipboardImage.Decision.NotifyTooLarge -> {
                                if (postDecision.showNotice) {
                                    autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, afterElapsed)
                                    notifyAutoClipboardImageTooLarge()
                                }
                                return@withLock
                            }
                            is AutoClipboardImage.Decision.Skip -> return@withLock
                        }
                        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
                        val sentIds = mutableSetOf<String>()
                        for (pcId in sendTargetIds) {
                            val startedAtMs = System.currentTimeMillis()
                            runCatching { currentNode.sendClipboardImageLive(pcId, image.mime, image.bytes) }
                                .onSuccess {
                                    noteClipSent(pcId, startedAtMs)
                                    sentIds += pcId
                                }
                                .onFailure { Log.d(TAG, "auto clipboard image not sent: ${it.javaClass.name}") }
                        }
                        if (sentIds.isNotEmpty()) {
                            autoClipboardImageTracker.recordSent(
                                uri = event.uri,
                                contentHash = contentHash,
                                targetIds = sentIds,
                                source = AutoClipboardImage.Source.CLIPBOARD,
                                timestampMs = event.timestampMs,
                                nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                            )
                            PhoneClipboard.recordSyncedNonText(context, maxOf(System.currentTimeMillis(), event.timestampMs))
                        }
                    }
                }
            }
        }
    }

    private fun notifyAutoClipboardImageTooLarge() {
        val message = context.getString(R.string.clip_auto_image_too_large, AutoClipboardImage.MAX_MIB)
        if (!LinkNotifications.showClipImageTooLarge(context, AutoClipboardImage.MAX_MIB)) {
            _messages.tryEmit(message)
        }
    }

    private fun onScreenshot(uri: Uri, takenAtMs: Long) {
        if (takenAtMs < PhoneClipboard.screenshotSyncSince(context) || !RecentPhotos.hasImageAccess(context)) return
        val targets = autoClipboardTargets().filter { !it.isAndroid }.map { it.id }.toSet()
        if (targets.isEmpty()) return
        if (takenAtMs <= newestScreenshotAtMs.getAndAccumulate(takenAtMs, ::maxOf)) return
        fun stillAllowed() = takenAtMs == newestScreenshotAtMs.get() &&
            takenAtMs >= PhoneClipboard.screenshotSyncSince(context) && RecentPhotos.hasImageAccess(context)
        // A slow older transfer must complete before a newer one writes the clipboard.
        runScope?.launch(Dispatchers.IO) {
            autoImageSendLock.withLock {
                val currentNode = node ?: return@withLock
                if (!stillAllowed()) return@withLock
                val uriString = uri.toString()
                val preflight = autoClipboardImageTracker.preflight(
                    source = AutoClipboardImage.Source.SCREENSHOT,
                    uri = uriString,
                    targetIds = targets.toList(),
                    sizeBytes = null,
                    timestampMs = takenAtMs,
                    sensitive = false,
                    own = false,
                    recentUriEcho = PhoneClipboard.isRecentUriEcho(uri),
                    nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                )
                val preflightTargets = (preflight as? AutoClipboardImage.Decision.Proceed)?.targetIds?.toSet()
                    ?: return@withLock
                val image = (PhoneClipboard.readImage(context, uri) as? PhoneClipboard.ImageResult.Ready)?.image ?: return@withLock
                val contentHash = AutoClipboardImage.imageHash(image.bytes)
                val liveTargets = autoClipboardTargets()
                    .filter { !it.isAndroid && it.id in preflightTargets }
                    .map { it.id }
                val postDecision = autoClipboardImageTracker.decideAfterRead(
                    source = AutoClipboardImage.Source.SCREENSHOT,
                    uri = uriString,
                    contentHash = contentHash,
                    sizeBytes = image.bytes.size.toLong(),
                    targetIds = liveTargets,
                    timestampMs = takenAtMs,
                    recentImageHashEcho = PhoneClipboard.isRecentImageHashEcho(contentHash),
                    nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                    maxBytes = Long.MAX_VALUE,
                )
                val sendTargetIds = (postDecision as? AutoClipboardImage.Decision.Proceed)?.targetIds
                    ?: return@withLock
                val sentIds = mutableSetOf<String>()
                for (pcId in sendTargetIds) {
                    if (!stillAllowed()) break
                    val startedAtMs = System.currentTimeMillis()
                    runCatching { currentNode.sendClipboardImageLive(pcId, image.mime, image.bytes) }
                        .onSuccess {
                            noteClipSent(pcId, startedAtMs)
                            sentIds += pcId
                        }
                }
                if (sentIds.isNotEmpty()) {
                    autoClipboardImageTracker.recordSent(
                        uri = uriString,
                        contentHash = contentHash,
                        targetIds = sentIds,
                        source = AutoClipboardImage.Source.SCREENSHOT,
                        timestampMs = takenAtMs,
                        nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                    )
                    PhoneClipboard.recordSyncedNonText(context)
                    startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
                }
            }
        }
    }

    private fun targetPcsForSend(pcId: String?): List<Device> {
        val all = _state.value.devices
        if (pcId != null) {
            return all.filter { it.id == pcId }
        }
        val online = all.filter { it.online }
        return if (online.isNotEmpty()) online else all
    }

    /** Sends a copied image to the connected PCs (or to `pcId`, queueing if offline); returns what to tell the user. */
    suspend fun sendClipboardImage(uri: Uri, pcId: String? = null): String {
        startJob?.join()
        val targets = targetPcsForSend(pcId)
        if (targets.isEmpty()) return context.getString(R.string.clip_no_pc)
        val image = when (val read = withContext(Dispatchers.IO) { PhoneClipboard.readImage(context, uri) }) {
            is PhoneClipboard.ImageResult.Ready -> read.image
            PhoneClipboard.ImageResult.TooLarge -> return context.getString(R.string.clip_image_too_large)
            PhoneClipboard.ImageResult.Unreadable -> return context.getString(R.string.clip_image_unreadable)
        }
        return sendClipboardImage(image, pcId)
    }

    /** Sends an already-read clipboard image to the connected PCs (or to `pcId`, queueing if offline). */
    suspend fun sendClipboardImage(image: PhoneClipboard.ImageData, pcId: String? = null): String =
        sendToPcs(
            image = true,
            pcId = pcId,
            onAccepted = {
                PhoneClipboard.recordSyncedNonText(context)
                startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
            },
        ) { node, pc -> node.sendClipboardImage(pc, image.mime, image.bytes) }

    private suspend fun sendToPcs(
        image: Boolean,
        pcId: String? = null,
        onAccepted: (() -> Unit)? = null,
        send: suspend (NectarlinkNode, String) -> Unit,
    ): String {
        startJob?.join()
        val node = node ?: return context.getString(R.string.clip_no_pc)
        val pcs = targetPcsForSend(pcId)
        if (pcs.isEmpty()) return context.getString(R.string.clip_no_pc)
        val sentTo = mutableListOf<String>()
        val queuedTo = mutableListOf<Device>()
        var lastQueueId: String? = null
        var failure: String? = null
        for (pc in pcs) {
            val wasOnline = pc.online
            val startedAtMs = System.currentTimeMillis()
            try {
                send(node, pc.id)
                // Went or was queued: a clip still queued from before is old now (#1197).
                noteClipSent(pc.id, startedAtMs)
                if (wasOnline) {
                    sentTo += pc.name
                } else {
                    queuedTo += pc
                    lastQueueId = runCatching { node.latestQueuedIdForPeer(pc.id) }.getOrNull()
                }
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.QueueFull) {
                    reportQueueFull(e)
                }
                failure = when (e) {
                    is NectarlinkException.Denied -> context.getString(R.string.clip_off_for, pc.name)
                    is NectarlinkException.TooLarge -> context.getString(
                        if (image) R.string.clip_image_too_large else R.string.clip_too_large,
                    )
                    is NectarlinkException.Unsupported ->
                        if (image) context.getString(R.string.clip_image_unsupported, pc.name) else describe(e)
                    else -> describe(e)
                }
            }
        }
        if (sentTo.isNotEmpty() || queuedTo.isNotEmpty()) {
            onAccepted?.invoke()
        }
        if (queuedTo.isNotEmpty()) {
            refreshSendQueue()
            val names = queuedTo.joinToString { it.name }
            val msg = context.getString(R.string.send_queue_offline_toast, names)
            _queuedNotices.tryEmit(
                OfflineQueuedNotice(
                    message = msg,
                    queueId = if (queuedTo.size == 1) lastQueueId else null,
                    peerId = queuedTo.singleOrNull()?.id,
                ),
            )
            if (sentTo.isEmpty()) {
                return msg
            }
        }
        return if (sentTo.isNotEmpty()) context.getString(R.string.clip_sent_to, sentTo.joinToString()) else failure.orEmpty()
    }

    /** Reloads for a burst of clips, one at a time (#1217). */
    private val clipboardHistoryReload = Coalesced(scope, Dispatchers.IO) {
        refreshClipboardHistory()
        refreshTimeline()
    }
    private val timelineReload = Coalesced(scope, Dispatchers.IO) { refreshTimeline() }

    private fun refreshClipboardHistory() {
        val currentNode = node ?: return
        val enabled = runCatching { currentNode.clipboardHistoryEnabled() }.getOrDefault(true)
        val items = if (enabled) {
            runCatching { currentNode.clipboardHistory(null) }.getOrDefault(emptyList())
        } else {
            emptyList()
        }
        _state.update { it.copy(clipboardHistoryEnabled = enabled, clipboardHistory = items) }
        refreshDataRetention()
    }

    fun setClipboardHistoryEnabled(enabled: Boolean) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setClipboardHistoryEnabled(enabled) }
            refreshClipboardHistory()
        }
    }

    fun copyClipboardHistory(id: String) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            try {
                copyingClipboardHistory.set(true)
                try {
                    currentNode.copyClipboardHistory(id)
                } finally {
                    copyingClipboardHistory.remove()
                }
                // Android 13 and later confirm copies themselves.
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                    _messages.tryEmit(context.getString(R.string.clipboard_history_copied))
                }
            } catch (e: NectarlinkException) {
                _messages.tryEmit(describe(e))
            }
        }
    }

    fun pinClipboardHistory(id: String, pinned: Boolean) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            node?.pinClipboardHistory(id, pinned)
            refreshClipboardHistory()
        }
    }

    fun deleteClipboardHistory(id: String) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            node?.deleteClipboardHistory(id)
            refreshClipboardHistory()
        }
    }

    fun clearClipboardHistory() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.clearClipboardHistory() }
            refreshClipboardHistory()
        }
    }

    suspend fun clipboardHistoryImage(id: String): ByteArray? = withContext(Dispatchers.IO) {
        startJob?.join()
        node?.clipboardHistoryImage(id)
    }

    /** Saves an image clip from history (or Timeline) into `Pictures/Nectarlink` (#1361). */
    suspend fun saveClipboardHistoryImage(
        id: String,
        mime: String? = null,
        timestampSecs: Long? = null,
    ): ClipboardSaver.SavedItem? = withContext(Dispatchers.IO) {
        startJob?.join()
        val currentNode = node ?: return@withContext null
        val bytes = runCatching { currentNode.clipboardHistoryImage(id) }.getOrNull() ?: return@withContext null
        val entry = _state.value.clipboardHistory.firstOrNull { it.id == id }
        val resolvedMime = mime?.takeIf { it.isNotBlank() } ?: entry?.mime
        val tsMs = (timestampSecs ?: entry?.timestamp)?.takeIf { it > 0L }?.times(1000L)
            ?: System.currentTimeMillis()
        ClipboardSaver.saveImage(context, resolvedMime, bytes, tsMs)
    }

    // ---- Timeline ----

    private fun refreshTimeline() {
        val currentNode = node ?: return
        val retention = runCatching { currentNode.timelineRetention() }.getOrNull()
        val page = runCatching { currentNode.timelinePage(null, null, null, 0u, 100u) }.getOrNull()
        _state.update {
            it.copy(
                timeline = page?.items ?: it.timeline,
                timelineTotal = page?.total ?: it.timelineTotal,
                timelineHasMore = page?.hasMore ?: it.timelineHasMore,
                timelineRetentionDays = retention?.maxDays ?: it.timelineRetentionDays,
            )
        }
        _timelineRevision.update { it + 1 }
        refreshDataRetention()
    }

    suspend fun queryTimelinePage(
        kind: TimelineKind?,
        deviceId: String?,
        search: String?,
        offset: UInt,
        limit: UInt = 100u,
    ): TimelinePage? = withContext(Dispatchers.IO) {
        startJob?.join()
        runCatching { node?.timelinePage(kind, deviceId, search, offset, limit) }.getOrNull()
    }

    // ---- Chat (#698) ----

    /** Changes each time the timeline was read again after a change: what's on it may differ. */
    val timelineRevision: StateFlow<Int> = _timelineRevision.asStateFlow()

    /** Devices whose app turned a note down as unknown, until they connect again. */
    val chatUnsupported: StateFlow<Set<String>> = _chatUnsupported.asStateFlow()

    /**
     * Whether [deviceId]'s app takes notes, from what it offered when it last
     * connected; true when that can't be told (no core yet).
     */
    fun chatOffered(deviceId: String): Boolean =
        runCatching { node?.peerOffers(deviceId, CHAT_CAPABILITY) }.getOrNull() ?: true

    /**
     * The newest [limit] entries of the chat with [deviceId] (newest first):
     * its notes and the files, photos and recordings sent between the two,
     * and whether there are more.
     */
    suspend fun chatEntries(deviceId: String, limit: Int): Pair<List<TimelineEntry>, Boolean>? =
        withContext(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@withContext null
            val reads = app.nectarlink.android.ui.chat.CHAT_KINDS.map { kind ->
                newestEntries(currentNode, kind, deviceId, limit) ?: return@withContext null
            }
            app.nectarlink.android.ui.chat.newestOf(reads, limit)
        }

    /** The newest [limit] entries of one kind for [deviceId] (newest first), and whether there are more. */
    private fun newestEntries(
        node: NectarlinkNode,
        kind: TimelineKind,
        deviceId: String,
        limit: Int,
    ): Pair<List<TimelineEntry>, Boolean>? {
        val items = ArrayList<TimelineEntry>()
        var hasMore = true
        while (hasMore && items.size < limit) {
            val pageSize = minOf(CHAT_PAGE, limit - items.size).toUInt()
            val page = runCatching {
                node.timelinePage(kind, deviceId, null, items.size.toUInt(), pageSize)
            }.getOrNull() ?: return null
            items += page.items
            hasMore = page.hasMore && page.items.isNotEmpty()
        }
        return items to hasMore
    }

    /** Sends a note to [deviceId]; false (with a message, or the composer saying why) if it wasn't. */
    suspend fun sendChat(deviceId: String, text: String): Boolean = withContext(Dispatchers.IO) {
        startJob?.join()
        val currentNode = node ?: return@withContext false
        try {
            currentNode.sendChat(deviceId, text)
            true
        } catch (e: NectarlinkException) {
            onChatFailed(deviceId, e)
            false
        }
    }

    /** Changes a note this phone sent [deviceId]; false (with a message) if it couldn't. */
    suspend fun editChat(deviceId: String, noteId: String, text: String): Boolean = withContext(Dispatchers.IO) {
        startJob?.join()
        val currentNode = node ?: return@withContext false
        try {
            currentNode.editChat(deviceId, noteId, text)
            true
        } catch (e: NectarlinkException) {
            onChatFailed(deviceId, e)
            false
        }
    }

    /** Deletes a note in the chat with [deviceId], here and there. */
    fun deleteChat(deviceId: String, noteId: String) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            try {
                currentNode.deleteChat(deviceId, noteId)
            } catch (e: NectarlinkException) {
                // Already gone: the chat shows that once it reads the timeline again.
                if (e !is NectarlinkException.NotFound) _messages.tryEmit(describe(e))
            }
        }
    }

    private fun onChatFailed(deviceId: String, e: NectarlinkException) {
        when (e) {
            // The composer says so from now on.
            is NectarlinkException.Unsupported -> _chatUnsupported.update { it + deviceId }
            is NectarlinkException.Offline -> _messages.tryEmit(
                context.getString(R.string.chat_not_connected, _state.value.nameOf(deviceId).orEmpty()),
            )
            else -> _messages.tryEmit(describe(e))
        }
    }

    fun setTimelineRetentionDays(days: UInt) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.setTimelineRetention(days, 5_000u) }
            refreshTimeline()
        }
    }

    fun deleteTimelineEntry(id: Long) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.deleteTimelineEntry(id) }
            refreshTimeline()
        }
    }

    fun clearTimeline() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.clearTimeline() }.onFailure {
                Log.w(TAG, "couldn't clear the Timeline", it)
                _messages.tryEmit(context.getString(R.string.data_clear_failed))
            }
            refreshTimeline()
        }
    }

    // ---- Data retention & Clear everything ----

    private fun pruneOldTempCaches() {
        val cutoff = System.currentTimeMillis() - 24L * 60 * 60 * 1000
        ReceivedFiles.pruneShareCache(context, cutoff)
        listOf("continuity_camera", "clipboard").forEach { dirName ->
            java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                if (file.isFile && file.lastModified() in 1 until cutoff) {
                    runCatching { file.delete() }
                }
            }
        }
    }

    private fun refreshDataRetention() {
        val counts = runCatching { node?.dataRetentionCounts() }.getOrNull()
        val photoFiles = listOf("continuity_camera", "clipboard").sumOf { dirName ->
            java.io.File(context.cacheDir, dirName).listFiles()?.count { it.isFile } ?: 0
        }
        val mmsFiles = java.io.File(context.cacheDir, "mms")
            .listFiles()
            ?.count { it.isFile && it.name.endsWith(".mms", ignoreCase = true) } ?: 0
        _state.update {
            it.copy(
                receivedFileRecords = counts?.receivedFileRecords?.toInt() ?: it.receivedFileRecords,
                cachedPhotoFiles = photoFiles,
                cachedMmsFiles = mmsFiles,
            )
        }
    }

    fun clearMessageCache() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            java.io.File(context.cacheDir, "mms").listFiles()?.forEach { file ->
                if (file.isFile && file.name.endsWith(".mms", ignoreCase = true)) {
                    runCatching { file.delete() }
                }
            }
            runCatching { node?.clearMessageCache() }.onFailure {
                Log.w(TAG, "couldn't clear the message cache", it)
                _messages.tryEmit(context.getString(R.string.data_clear_failed))
            }
            refreshDataRetention()
        }
    }

    fun clearPhotoThumbnailsCache() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            ClipboardNotifications.dismiss(context)
            listOf("continuity_camera", "clipboard", "clipboard_save_tmp").forEach { dirName ->
                java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                    runCatching { file.deleteRecursively() }
                }
            }
            refreshDataRetention()
        }
    }

    fun clearReceivedFileHistory() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            listOf("received", ReceivedFiles.SHARE_CACHE).forEach { dirName ->
                java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                    if (dirName == "received" && file.name == ".nectarlink-incoming") return@forEach
                    runCatching { file.deleteRecursively() }
                }
            }
            _state.update { s -> s.copy(transfers = s.transfers.filterNot { it.isFinished() }) }
            runCatching { node?.clearReceivedFileHistory() }.onFailure {
                Log.w(TAG, "couldn't clear the received file history", it)
                _messages.tryEmit(context.getString(R.string.data_clear_failed))
            }
            refreshTimeline()
            refreshDataRetention()
        }
    }

    fun clearEverything() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val failed = runCatching { node?.clearAllLocalData() }
                .onFailure { Log.w(TAG, "couldn't clear local data", it) }
                .isFailure
            ClipboardNotifications.dismiss(context)
            listOf("mms", "continuity_camera", "clipboard", "clipboard_save_tmp", "received", ReceivedFiles.SHARE_CACHE).forEach { dirName ->
                java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                    if (dirName == "received" && file.name == ".nectarlink-incoming") return@forEach
                    runCatching { file.deleteRecursively() }
                }
            }
            _state.update { s -> s.copy(transfers = s.transfers.filterNot { it.isFinished() }) }
            refreshClipboardHistory()
            refreshTimeline()
            refreshSendQueue()
            refreshDataRetention()
            _messages.tryEmit(
                context.getString(if (failed) R.string.data_clear_failed else R.string.data_cleared_everything_toast),
            )
        }
    }

    fun resendTimelineEntry(entry: TimelineEntry) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            val pcName = _state.value.nameOf(entry.deviceId).orEmpty().ifEmpty { context.getString(R.string.your_pc) }
            val wasOnline = _state.value.device(entry.deviceId)?.online == true
            when (entry.kind) {
                TimelineKind.CLIP -> {
                    val clipId = entry.refId ?: return@launch
                    try {
                        currentNode.resendClipboardHistory(clipId, entry.deviceId)
                        if (wasOnline) {
                            _messages.tryEmit(context.getString(R.string.clip_sent_to, pcName))
                        } else {
                            refreshSendQueue()
                            emitOfflineQueuedNotice(entry.deviceId, pcName)
                        }
                    } catch (e: NectarlinkException) {
                        if (e is NectarlinkException.QueueFull) {
                            reportQueueFull(e)
                        } else {
                            _messages.tryEmit(describe(e))
                        }
                    }
                }
                TimelineKind.LINK -> {
                    val url = entry.target.ifEmpty { entry.title }
                    val msg = openLinkOnPc(entry.deviceId, url)
                    if (wasOnline) {
                        _messages.tryEmit(msg)
                    }
                }
                TimelineKind.FILE, TimelineKind.PHOTO -> {
                    val targets = entry.target.split('\n').map(String::trim).filter(String::isNotEmpty)
                    when {
                        targets.isNotEmpty() && targets.all { it.startsWith("content://") } ->
                            sendFiles(entry.deviceId, targets.map(Uri::parse))
                        else -> {
                            val existing = targets.map { java.io.File(it) }.filter { it.exists() }
                            if (existing.isNotEmpty()) {
                                send(
                                    entry.deviceId,
                                    existing.map { f ->
                                        FileToSend.Path(
                                            path = f.absolutePath,
                                            name = f.name,
                                            folder = null,
                                        )
                                    },
                                )
                            }
                        }
                    }
                }
                TimelineKind.RECORDING -> {
                    val target = entry.target
                    if (target.isNotEmpty() && java.io.File(target).exists()) {
                        val f = java.io.File(target)
                        try {
                            currentNode.sendRecording(
                                entry.deviceId,
                                FileToSend.Path(path = f.absolutePath, name = f.name, folder = null),
                                emptyList(),
                            )
                        } catch (e: NectarlinkException) {
                            if (e is NectarlinkException.QueueFull) {
                                reportQueueFull(e)
                            } else {
                                _messages.tryEmit(describe(e))
                            }
                        }
                    }
                }
                TimelineKind.SESSION, TimelineKind.MESSAGE -> Unit
            }
        }
    }

    /** What this phone offers PCs (docs/protocol/capabilities.md). */
    private fun capabilities(notificationAccess: Boolean): List<String> =
        CLIPBOARD_CAPABILITIES +
            // A PC can ask the user to allow something here (perm.ask).
            listOf(app.nectarlink.android.notifications.PermissionAsks.CAPABILITY) +
            // Play on phone: shows a PC's playback, streamed from the PC.
            listOf(CapabilityIds.MEDIA_WATCH) +
            // Shows a paired phone's or tablet's notifications.
            listOf(CapabilityIds.NOTIFY_SHOW) +
            // Sends its home-screen wallpaper to a PC that shows it, or says why it can't.
            listOf(app.nectarlink.android.wallpaper.PhoneWallpaper.CAPABILITY) +
            // Phone as microphone: asks for the permission when a PC first wants it.
            (if (context.packageManager.hasSystemFeature(PackageManager.FEATURE_MICROPHONE)) listOf(CapabilityIds.MIC_STREAM) else emptyList()) +
            toggles.capabilities() +
            (if (notificationAccess) NOTIFICATION_CAPABILITIES + MEDIA_CAPABILITIES else emptyList()) +
            // Not in the Play build where it would rest on an app op (StoreCapabilities).
            (if (StoreCapabilities.notifySensitive(notificationAccess, NotificationListener.canReadSensitive(context), BuildConfig.PLAY, Build.VERSION.SDK_INT)) listOf(CapabilityIds.NOTIFY_SENSITIVE) else emptyList()) +
            (if (_state.value.photoAccess) PHOTO_CAPABILITIES else emptyList()) +
            (if (_state.value.photoAccess && RecentPhotos.canTrash()) listOf(CapabilityIds.PHOTOS_TRASH) else emptyList()) +
            // The Play build moves photos a PC deletes to the trash only after Android asks on
            // the phone (Android 11 and later): the PC says to look there instead of "needs All files access".
            (if (StoreCapabilities.photosDeleteAsk(_state.value.photoAccess, BuildConfig.PLAY, Build.VERSION.SDK_INT)) listOf(CapabilityIds.PHOTOS_DELETE_ASK) else emptyList()) +
            (if (PhoneCalls.canFollow(context)) listOf(CapabilityIds.CALL_STATE) else emptyList()) +
            (if (PhoneCalls.canControl(context)) listOf(CapabilityIds.CALL_CONTROL) else emptyList()) +
            (if (PhoneCalls.canControl(context) && CallCompanion.allowed(context)) listOf(CapabilityIds.CALL_INCALL) else emptyList()) +
            // A call's sound on the PC: only where the Elevated helper found it can reach it
            // (Android 13+ and the phone's audio HAL), so PCs show no button that can't work.
            (if (PhoneCalls.canControl(context) &&
                    Elevated.hasCapability(NectarlinkServiceContract.CAP_CALL_AUDIO) &&
                    Elevated.callAudioSupported) {
                listOf(CapabilityIds.CALL_AUDIO)
            } else {
                emptyList()
            }) +
            // A PC's "Test call audio": plays its microphone on the speaker and sends it back. Needs no call and no Elevated.
            listOf(CapabilityIds.CALL_AUDIO_TEST) +
            (if (PhoneCalls.canReadLog(context)) listOf(CapabilityIds.CALL_LOG) else emptyList()) +
            (if (PhoneCalls.canDial(context)) listOf(CapabilityIds.CALL_DIAL) else emptyList()) +
            (if (PhoneCalls.canListSims(context)) listOf(CapabilityIds.CALL_SIMS) else emptyList()) +
            (if (PhoneContacts.canRead(context)) listOf(CapabilityIds.CONTACTS_READ) else emptyList()) +
            (if (PhoneSms.canRead(context)) listOf(CapabilityIds.SMS_READ) else emptyList()) +
            (if (PhoneSms.canSend(context)) listOf(CapabilityIds.SMS_SEND) else emptyList()) +
            (if (PhoneSms.canSend(context) && PhoneSms.canListSims(context)) listOf(CapabilityIds.SMS_SIMS) else emptyList()) +
            // One group text to several numbers (#720): an MMS, so a phone that texts.
            (if (PhoneSms.canSendGroup(context)) listOf(CapabilityIds.SMS_GROUP) else emptyList()) +
            // Marking texts read goes through the messaging app's own notification button (notification access), and the Elevated helper
            // also writes the phone's messages: Android lets only the default SMS app (or the shell) change them, and the app keeps its own state.
            // The Play build marks texts read only through the messaging app's own button.
            (if (PhoneSms.canRead(context) && ((Elevated.helperRunning && !BuildConfig.PLAY) || NotificationListener.hasAccess(context))) listOf(CapabilityIds.SMS_MARK_READ) else emptyList()) +
            // Marking texts unread and deleting them only the Elevated helper can do, in the phone's messages: Android lets only the
            // default SMS app (or the shell) change them. Deleting asks the PC's user each time.
            // Not in the Play build, which doesn't write the phone's messages as the shell.
            (if (PhoneSms.canRead(context) && Elevated.helperRunning && !BuildConfig.PLAY) listOf(CapabilityIds.SMS_MARK_UNREAD, CapabilityIds.SMS_DELETE) else emptyList()) +
            // A PC's backup of texts and calls (#755): read-only, behind the "backup" switch for that PC (off by default).
            // The core refuses requests when not offered, even with a saved GitHub toggle.
            (if (StoreCapabilities.backup()) listOf(BACKUP_CAPABILITY) else emptyList()) +
            PhoneStorage.capabilities(context) +
            // Unlock a Windows or Linux PC with a strong biometric.
            (if (app.nectarlink.android.unlock.UnlockKeys.supported(context)) {
                listOf(CapabilityIds.UNLOCK_KEY, CapabilityIds.UNLOCK_LINUX_KEY)
            } else {
                emptyList()
            }) +
            // Wakes when a PC's Bluetooth beacon is near, or is being set up to: that PC broadcasts it then.
            (if (PcCompanion.wantsBeacon(PcCompanion.isAssociated(context), beaconSetupUntilMs, android.os.SystemClock.elapsedRealtime())) {
                listOf(BEACON_WAKE)
            } else {
                emptyList()
            }) +
            (if (WebcamService.hasPermission(context)) listOf(CapabilityIds.CAMERA_STREAM) else emptyList()) +
            (if (context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) listOf(CapabilityIds.CAMERA_CAPTURE) else emptyList()) +
            (if (InputService.running || Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION)) {
                listOf(CapabilityIds.MIRROR_INPUT)
            } else {
                emptyList()
            }) +
            // Another phone's touchpad and keyboard here (#651): a pointer of this
            // device's own, which needs the Elevated helper.
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_POINTER_FLOW) &&
                    Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION)) {
                listOf(CapabilityIds.INPUT_INJECT)
            } else {
                emptyList()
            }) +
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)) listOf(CapabilityIds.CLIP_READ_AUTO) else emptyList()) +
            // Apps in windows of their own run on displays the Elevated helper makes,
            // and only where Android runs apps on other displays: some phones
            // (Android Go ones among them) leave that out and open the app on the
            // phone's own screen instead (#635).
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY) &&
                    Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
                    context.packageManager.hasSystemFeature(PackageManager.FEATURE_ACTIVITIES_ON_SECONDARY_DISPLAYS)) {
                listOf(CapabilityIds.MIRROR_VIRTUAL_DISPLAY) +
                    (if (Elevated.supportsAppProfiles) listOf(CapabilityIds.MIRROR_APP_PROFILES) else emptyList()) +
                    // A clicked notification's own screen in its app's window (#879): from
                    // Android 12, which says whether its intent starts an activity.
                    (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) listOf(CapabilityIds.MIRROR_NOTIFICATION_LINK) else emptyList())
            } else {
                emptyList()
            }) +
            // A PC can uninstall an app through Elevated (D349); in the Play build, through
            // Android's own dialog on the phone, once its apps may go to PCs at all.
            (if (if (BuildConfig.PLAY) {
                    app.nectarlink.android.ui.Disclosures.appsShared(context)
                } else {
                    Elevated.hasCapability(NectarlinkServiceContract.CAP_UNINSTALL_PACKAGES)
                }
            ) {
                // The Play build also says the phone asks first, so a PC says to look there.
                if (BuildConfig.PLAY) listOf(CapabilityIds.MIRROR_APPS_UNINSTALL, CapabilityIds.MIRROR_APPS_UNINSTALL_ASK) else listOf(CapabilityIds.MIRROR_APPS_UNINSTALL)
            } else {
                emptyList()
            }) +
            // ...and look after its apps through the shell helper (#762); the
            // system service has no calls for it.
            // With every app listed for System apps, to remove and restore (#762).
            (if (Elevated.supportsAppManage) listOf(CapabilityIds.MIRROR_APPS_MANAGE, CapabilityIds.MIRROR_APPS_ALL) else emptyList()) +
            // Several of the PC's fingers at once, for key mapping in games (#739).
            (if (Elevated.supportsMultiTouch) listOf(CapabilityIds.MIRROR_TOUCH_MULTI) else emptyList()) +
            // The PC's mouse over the edge of its screen, with a pointer of the phone's own (#107).
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_POINTER_FLOW)) listOf(CapabilityIds.MIRROR_POINTER) else emptyList()) +
            // Picking the phone up lights its screen, turned off while mirroring (#1424).
            (if (Elevated.watchesPickup) listOf(CapabilityIds.MIRROR_SCREEN_PICKUP) else emptyList()) +
            // Asked for when a PC wants the sound, or streamed via Elevated helper.
            (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ||
                    Elevated.hasCapability(NectarlinkServiceContract.CAP_DEVICE_AUDIO)) {
                listOf(CapabilityIds.MIRROR_AUDIO_PLAYBACK)
            } else {
                emptyList()
            }) +
            // The same sound on its own, without the screen.
            (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ||
                    Elevated.hasCapability(NectarlinkServiceContract.CAP_DEVICE_AUDIO)) {
                listOf(CapabilityIds.MIRROR_SOUND, CapabilityIds.MIRROR_VOLUME)
            } else {
                emptyList()
            }) +
            (if (app.nectarlink.android.mirror.ScreenEncoder.supportsHevcDecoder()) listOf(CapabilityIds.MIRROR_DECODE_HEVC) else emptyList()) +
            // What the phone runs on, and whether its system refuses Assist (#541):
            // a PC then shows the screen view-only and says why.
            HarmonyOs.capabilities(context)

    /**
     * The phone was unlocked: redial a paired PC that's offline now instead
     * of at its next retry, which can be up to two minutes off.
     */
    fun reconnectIfOffline() {
        // Not only when a device shows offline: while the phone slept, its own
        // timers stood still, so a PC that already dropped it still shows online
        // here. networkChanged pings the live sessions (2 s) and redials the rest.
        val currentNode = node ?: return
        val now = android.os.SystemClock.elapsedRealtime()
        if (now - lastReconnectCheck < RECONNECT_CHECK_EVERY_MS) return
        lastReconnectCheck = now
        scope.launch { runCatching { currentNode.networkChanged() } }
    }

    private var lastReconnectCheck = Long.MIN_VALUE / 2

    /**
     * Triggers an immediate network/presence reconnect (e.g. when woken by
     * CompanionDeviceService on BLE proximity beacon appearance).
     */
    fun reconnectNow() {
        if (!app.nectarlink.android.ui.Preferences.canReconnectInBackground(context)) return
        start()
        // A PC at the edge of Bluetooth range can appear again and again.
        val now = android.os.SystemClock.elapsedRealtime()
        if (now - lastReconnectNow < RECONNECT_CHECK_EVERY_MS) return
        lastReconnectNow = now
        scope.launch {
            if (!app.nectarlink.android.ui.Preferences.canReconnectInBackground(context)) return@launch
            node?.networkChanged()
            if (!Elevated.running) Elevated.start()
        }
    }

    private var lastReconnectNow = Long.MIN_VALUE / 2

    /**
     * Elevated while the wireless debugging helper runs, Assist when the
     * user turned on control from the PC (docs/PLAN.md §4.6).
     */
    private fun powerLevel(): PowerLevel = when {
        Elevated.helperRunning || Elevated.romServiceCapabilities != 0L -> PowerLevel.ELEVATED
        InputService.running -> PowerLevel.ASSIST
        else -> PowerLevel.BASIC
    }

    // ---- Pairing ----

    /**
     * Pairs with a link that arrived before the core finished starting (the
     * app was launched by opening the link).
     */
    fun joinWhenReady(link: String) {
        scope.launch {
            startJob?.join()
            joinWithLink(link)
        }
    }

    /** Pairs with the PC whose QR code was scanned. */
    fun joinWithLink(link: String) = command {
        _state.update { it.copy(pairing = PairingState.Joining) }
        try {
            it.pairingJoin(link)
        } catch (e: NectarlinkException) {
            val failure = when (e) {
                is NectarlinkException.InvalidPairingLink -> PairingFailure.Other("not a NectarLink code")
                is NectarlinkException.Denied -> PairingFailure.Rejected
                else -> PairingFailure.Unreachable
            }
            _state.update { s -> s.copy(pairing = PairingState.Failed(failure)) }
        }
    }

    /**
     * A pairing link for another phone or tablet to scan (this device hosts the pairing,
     * as a PC does); null if the core can't make one now.
     */
    suspend fun pairingLink(): String? {
        startJob?.join()
        val node = node ?: return null
        return try {
            node.pairingStartQr()
        } catch (e: NectarlinkException) {
            _messages.tryEmit(describe(e))
            null
        }
    }

    /** Pairs with a nearby PC that shows its pairing screen. */
    fun pairNearby(peer: String) = command {
        _state.update { it.copy(pairing = PairingState.Connecting(peer)) }
        try {
            it.pairingStartNearby(peer)
        } catch (e: NectarlinkException) {
            _state.update { s ->
                if (s.pairing is PairingState.Connecting) s.copy(pairing = PairingState.Failed(PairingFailure.Unreachable)) else s
            }
        }
    }

    fun confirmCode(matches: Boolean) {
        val comparing = _state.value.pairing as? PairingState.Comparing ?: return
        _state.update {
            it.copy(
                pairing = if (matches) PairingState.Confirmed(comparing.peer, comparing.code)
                else PairingState.Failed(PairingFailure.Declined),
            )
        }
        scope.launch(Dispatchers.IO) {
            // The result comes as an event; with no answer sent there won't be one.
            val sent = runCatching { node?.pairingConfirm(matches) != null }.getOrDefault(false)
            if (matches && !sent) {
                val failed = PairingState.Failed(PairingFailure.Other("the answer didn't reach the core"))
                _state.update { s -> if (s.pairing is PairingState.Confirmed) s.copy(pairing = failed) else s }
            }
        }
    }

    /**
     * Keeps local discovery working while the pairing screen is open, and has
     * it ask the network who's there often only then: asking all the time
     * kept the phone awake.
     *
     * While it's open the phone also accepts pairing, as a PC's pairing
     * screen does, so pairing works from either side: picking the PC here,
     * or this phone in the PC's list of nearby devices. Before, the phone
     * refused the PC, which said it couldn't reach the phone.
     */
    fun setPairingScreenOpen(open: Boolean) {
        pairingScreenOpen = open
        pairingMulticast?.runCatching { if (open) acquire() else release() }
        scope.launch(discoveryPace) {
            runCatching { node?.setDiscoveryFast(open) }
            acceptPairing(open)
        }
    }

    @Volatile private var pairingScreenOpen = false

    /** Starts (or renews) accepting pairing while the pairing screen is open; stops when it closes. */
    private suspend fun acceptPairing(open: Boolean) {
        startJob?.join()
        val node = node ?: return
        if (open) {
            runCatching { node.pairingStartQr() }.onFailure { Log.w(TAG, "can't accept pairing", it) }
        } else if (_state.value.pairing !is PairingState.Comparing && _state.value.pairing !is PairingState.Confirmed) {
            // Left mid-comparison, the screen comes back to it; otherwise stop accepting.
            runCatching { node.pairingCancel() }
        }
    }

    /** One at a time, so a quick open and close can't land out of order. */
    private val discoveryPace = Dispatchers.IO.limitedParallelism(1)

    fun resetPairing() {
        _state.update { it.copy(pairing = PairingState.Idle) }
        scope.launch(Dispatchers.IO) { runCatching { node?.pairingCancel() } }
    }

    // ---- Devices ----

    fun ring(id: String, on: Boolean) = command { it.ring(id, on) }

    /** Tells paired PCs that `version` is out on `channel`, so they needn't wait for their next check. */
    fun announceUpdate(channel: String, version: String) = command { it.announceUpdate(channel, version) }

    /**
     * Asks PC [id] to unlock; it then asks this phone for the fingerprint. Why it
     * won't goes to [report], the app's messages unless something off screen, like
     * a home-screen widget, shows it itself.
     */
    fun unlockPc(id: String, report: (String) -> Unit = { _messages.tryEmit(it) }) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            try {
                node.unlockFromPhone(id)
            } catch (e: NectarlinkException) {
                val name = _state.value.nameOf(id).orEmpty()
                report(
                    when (e) {
                        is NectarlinkException.PcUnlockRefused ->
                            context.getString(pcUnlockRefusalText(e.reason), name)
                        // A PC before 0.1.7 doesn't say why.
                        is NectarlinkException.Denied -> context.getString(R.string.pc_unlock_unavailable)
                        else -> describe(e)
                    }
                )
            }
        }
    }

    /** What the phone says when a PC won't start an unlock it asked for (#981). */
    private fun pcUnlockRefusalText(reason: PcUnlockRefusal): Int = when (reason) {
        PcUnlockRefusal.OFF -> R.string.pc_unlock_off
        PcUnlockRefusal.AWAY -> R.string.pc_unlock_away
        PcUnlockRefusal.NOT_LOCKED -> R.string.pc_unlock_not_locked
        PcUnlockRefusal.PASSWORD_FIRST -> R.string.pc_unlock_password_first
        PcUnlockRefusal.NOT_ENROLLED -> R.string.pc_unlock_not_enrolled
        PcUnlockRefusal.NOT_READY -> R.string.pc_unlock_not_ready
        PcUnlockRefusal.BUSY -> R.string.pc_unlock_busy
    }

    /** Locks a PC, or puts it to sleep; says how it went. */
    fun pcPower(id: String, sleep: Boolean) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            val name = _state.value.nameOf(id).orEmpty()
            val message = try {
                node.pcPower(id, sleep)
                context.getString(if (sleep) R.string.pc_sleeping else R.string.pc_locked, name)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) context.getString(R.string.pc_actions_off, name) else describe(e)
            }
            _messages.tryEmit(message)
        }
    }

    /** Asks a PC to play this phone's sound (#398); says if it can't. */
    fun askPcForPhoneSound(id: String) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            val name = _state.value.nameOf(id).orEmpty()
            try {
                node.askPcForPhoneSound(id)
            } catch (e: NectarlinkException) {
                _messages.tryEmit(
                    if (e is NectarlinkException.Denied) context.getString(R.string.phone_sound_on_pc_off, name) else describe(e),
                )
            }
        }
    }

    /** Shuts a PC down (D372); says how it went. */
    fun pcShutdown(id: String) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            val name = _state.value.nameOf(id).orEmpty()
            val message = try {
                node.pcShutdown(id)
                context.getString(R.string.pc_shutting_down, name)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) context.getString(R.string.pc_actions_off, name) else describe(e)
            }
            _messages.tryEmit(message)
        }
    }

    /** Asks a supported PC to restart. */
    fun pcRestart(id: String) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            val name = _state.value.nameOf(id).orEmpty()
            val message = try {
                node.pcRestart(id)
                context.getString(R.string.pc_restart_requested, name)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) context.getString(R.string.pc_actions_off, name) else describe(e)
            }
            _messages.tryEmit(message)
        }
    }

    /** Turns a PC's screens off and leaves the rest running; says how it went. */
    fun pcScreenOff(id: String) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            val name = _state.value.nameOf(id).orEmpty()
            val message = try {
                node.pcScreenOff(id)
                context.getString(R.string.pc_screen_off_done, name)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) context.getString(R.string.pc_actions_off, name) else describe(e)
            }
            _messages.tryEmit(message)
        }
    }

    /** Hibernates a PC that can (#355); says how it went. */
    fun pcHibernate(id: String) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            val name = _state.value.nameOf(id).orEmpty()
            val message = try {
                node.pcHibernate(id)
                context.getString(R.string.pc_hibernating, name)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) context.getString(R.string.pc_actions_off, name) else describe(e)
            }
            _messages.tryEmit(message)
        }
    }

    /**
     * Sends Wake-on-LAN magic packets to a sleeping or shut-down PC and waits
     * up to ~60 s for it to connect before showing troubleshooting tips.
     */
    fun wake(id: String) {
        wakeTimers.remove(id)?.cancel()
        _state.update { it.withWakeState(id, WakeState.Waking) }
        val timer = scope.launch(Dispatchers.IO) {
            startJob?.join()
            val node = node ?: return@launch
            repeat(15) {
                delay(4_000)
                val dev = _state.value.device(id)
                if (dev == null || dev.online || dev.wakeState != WakeState.Waking) return@launch
                runCatching { node.refresh() }
            }
            _state.update { s ->
                val dev = s.device(id)
                if (dev != null && !dev.online && dev.wakeState == WakeState.Waking) {
                    s.withWakeState(id, WakeState.TimedOut)
                } else {
                    s
                }
            }
        }
        wakeTimers[id] = timer
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val node = node ?: return@launch
            try {
                node.wake(id, wakeNetwork())
                node.refresh()
            } catch (e: NectarlinkException) {
                wakeTimers.remove(id)?.cancel()
                _state.update { it.withWakeState(id, WakeState.Idle) }
                val name = _state.value.nameOf(id).orEmpty().ifBlank { context.getString(R.string.your_pc) }
                val msg = when (e) {
                    is NectarlinkException.Unsupported -> context.getString(R.string.wake_not_ready, name)
                    is NectarlinkException.Network -> context.getString(R.string.wake_send_failed, name)
                    else -> describe(e)
                }
                _messages.tryEmit(msg)
            }
        }
    }

    /**
     * The phone's Wi-Fi or Ethernet network for Wake-on-LAN, so the packets
     * also go out there when a VPN or mobile data is the default network
     * (#923). Null when the phone isn't on one.
     */
    @Suppress("DEPRECATION")
    private fun wakeNetwork(): ULong? = runCatching {
        val manager = context.getSystemService(android.net.ConnectivityManager::class.java) ?: return null
        (listOfNotNull(manager.activeNetwork) + manager.allNetworks).distinct().firstOrNull { network ->
            val caps = manager.getNetworkCapabilities(network) ?: return@firstOrNull false
            val lan = caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) ||
                caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_ETHERNET)
            lan && !caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN)
        }?.networkHandle?.toULong()
    }.getOrNull()

    /** Opens a link, video with timestamp, or map location on a PC; returns what to tell the user. */
    suspend fun openLinkOnPc(id: String, url: String): String {
        startJob?.join()
        val node = node ?: return context.getString(R.string.clip_no_pc)
        val name = _state.value.nameOf(id).orEmpty()
        val wasOnline = _state.value.device(id)?.online == true
        val handoff = app.nectarlink.core.extractHandoffLink(url)
        val finalUrl = if (
            handoff != null &&
            handoff.kind == app.nectarlink.core.HandoffKind.VIDEO_LINK &&
            handoff.timestampSecs == null
        ) {
            val activeSecs = phoneMedia.activePositionSeconds()
            if (activeSecs != null) app.nectarlink.core.withVideoTimestamp(handoff.url, activeSecs) else handoff.url
        } else {
            handoff?.url ?: url
        }
        return try {
            node.openLink(id, finalUrl)
            if (wasOnline) {
                context.getString(R.string.link_opened_on, name)
            } else {
                refreshSendQueue()
                val qid = runCatching { node.latestQueuedIdForPeer(id) }.getOrNull()
                val displayName = name.ifBlank { context.getString(R.string.your_pc) }
                val msg = context.getString(R.string.send_queue_offline_toast, displayName)
                _queuedNotices.tryEmit(
                    OfflineQueuedNotice(
                        message = msg,
                        queueId = qid,
                        peerId = id,
                    ),
                )
                msg
            }
        } catch (e: NectarlinkException) {
            when (e) {
                is NectarlinkException.QueueFull -> {
                    reportQueueFull(e)
                    describe(e)
                }
                is NectarlinkException.Denied -> context.getString(R.string.links_off_on_pc, name)
                else -> describe(e)
            }
        }
    }

    // ---- Remote input (phone -> PC) ----

    /** Checks whether a PC accepts mouse, keyboard and presentation input from this phone. */
    suspend fun remoteCheck(id: String): RemoteAccess {
        startJob?.join()
        val node = node ?: return RemoteAccess.Offline
        return try {
            node.remoteCheck(id)
            RemoteAccess.Allowed
        } catch (e: NectarlinkException) {
            when (e) {
                is NectarlinkException.Denied -> RemoteAccess.Denied
                is NectarlinkException.Unsupported -> RemoteAccess.Unsupported
                else -> RemoteAccess.Offline
            }
        }
    }

    private val pendingMoveLock = Any()
    private var pendingMovePcId: String? = null
    private var pendingMoveDx: Float = 0f
    private var pendingMoveDy: Float = 0f
    private var pendingMoveQueued: Boolean = false

    /** Moves a PC's cursor by `(dx, dy)` logical pixels over QUIC datagrams, coalescing rapid 120Hz touch samples. */
    fun remoteMove(id: String, dx: Float, dy: Float) {
        val shouldQueue = synchronized(pendingMoveLock) {
            if (pendingMovePcId != null && pendingMovePcId != id) {
                pendingMoveDx = 0f
                pendingMoveDy = 0f
            }
            pendingMovePcId = id
            pendingMoveDx += dx
            pendingMoveDy += dy
            if (!pendingMoveQueued) {
                pendingMoveQueued = true
                true
            } else {
                false
            }
        }
        if (shouldQueue) {
            enqueueRemoteOp { node ->
                val (targetId, totalDx, totalDy) = synchronized(pendingMoveLock) {
                    val t = pendingMovePcId
                    val x = pendingMoveDx
                    val y = pendingMoveDy
                    pendingMoveDx = 0f
                    pendingMoveDy = 0f
                    pendingMoveQueued = false
                    Triple(t, x, y)
                }
                if (targetId != null && (totalDx != 0f || totalDy != 0f)) {
                    runCatching { node.remoteMove(targetId, totalDx, totalDy) }
                }
            }
        }
    }

    /** Scrolls on a PC (`dy` > 0 scrolls down, `dx` > 0 scrolls right, in wheel notches). */
    fun remoteScroll(id: String, dx: Float, dy: Float, fast: Boolean = true) {
        enqueueRemoteOp { runCatching { it.remoteScroll(id, dx, dy, fast) } }
    }

    /** Presses, releases or clicks a mouse button (`"left"`, `"right"` or `"middle"`). */
    fun remoteButton(id: String, button: String, action: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(onStatus) { it.remoteButton(id, button, action) }

    /** Types Unicode text on a PC, splitting long strings into 256-byte chunks. */
    fun remoteText(id: String, text: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(onStatus) { node ->
            for (chunk in app.nectarlink.android.ui.remote.UtteranceJoiner.chunkUtf8(text)) {
                node.remoteText(id, chunk)
            }
        }

    /** Presses a named key or shortcut with optional modifiers on a PC. */
    fun remoteKey(id: String, key: String, mods: List<String> = emptyList(), onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(onStatus) { it.remoteKey(id, key, mods) }

    /** Sends a touchpad gesture (`"task_view"`, `"switcher_next"`...) to a PC that offers `input.gestures`. */
    fun remoteGesture(id: String, gesture: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(onStatus) { it.remoteGesture(id, gesture) }

    /**
     * Steps the screen magnifier (`"in"`, `"out"` or `"off"`) of a PC that offers
     * `input.magnifier`. [RemoteAccess.Unsupported] when that PC can't zoom right now.
     */
    fun remoteMagnify(id: String, action: String, onStatus: (RemoteAccess) -> Unit) =
        remoteCommand(onStatus) { it.remoteMagnify(id, action) }

    /** Sends a presentation slide command (`"next"`, `"previous"`, `"start"`, `"stop"`, `"black"`). */
    fun remoteSlide(id: String, action: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(onStatus) { it.remoteSlide(id, action) }

    /** Moves or hides the laser pointer on a PC (`x`, `y` in `0..1`). */
    fun remoteLaser(id: String, on: Boolean, x: Float = 0.5f, y: Float = 0.5f) {
        enqueueRemoteOp { runCatching { it.remoteLaser(id, on, x, y) } }
    }

    /** What the PC said when the Gamepad plugged its controller in. */
    enum class PadAccess { Allowed, Denied, DriverMissing, Failed, Offline }

    /**
     * Plugs this phone's controller into a PC with [pad] (reliably) and says how it went:
     * [PadAccess.DriverMissing] when the PC (Windows) lacks the driver for it.
     */
    suspend fun remotePadPlugIn(id: String, pad: app.nectarlink.android.ui.remote.PadSnapshot): PadAccess {
        startJob?.join()
        val node = node ?: return PadAccess.Offline
        return try {
            sendPad(node, id, pad, reliable = true)
            PadAccess.Allowed
        } catch (e: NectarlinkException) {
            when (e) {
                is NectarlinkException.Denied -> PadAccess.Denied
                is NectarlinkException.Unsupported -> PadAccess.DriverMissing
                is NectarlinkException.Internal -> PadAccess.Failed
                else -> PadAccess.Offline
            }
        }
    }

    private val pendingPad = java.util.concurrent.atomic.AtomicReference<Pair<String, app.nectarlink.android.ui.remote.PadSnapshot>?>(null)

    /**
     * Sends this phone's controller as it is now in a datagram. Called on every change and
     * every 100 ms while the Gamepad is open. With [coalesce] (a stick moved, or the repeat),
     * only the newest waiting one is sent; without (a button or trigger changed), it goes
     * out as is, so a quick tap's press and release both reach the PC.
     */
    fun remotePad(id: String, pad: app.nectarlink.android.ui.remote.PadSnapshot, coalesce: Boolean) {
        if (!coalesce) {
            // This one is newer than any waiting update, which then has nothing to send.
            pendingPad.set(null)
            enqueueRemoteOp { node -> runCatching { sendPad(node, id, pad, reliable = false) } }
            return
        }
        if (pendingPad.getAndSet(id to pad) != null) return
        enqueueRemoteOp { node ->
            val (targetId, latest) = pendingPad.getAndSet(null) ?: return@enqueueRemoteOp
            runCatching { sendPad(node, targetId, latest, reliable = false) }
        }
    }

    /** Unplugs this phone's controller from a PC. */
    fun remotePadOff(id: String) {
        pendingPad.set(null)
        // In the same queue as the updates, so none lands after it and plugs it back in.
        enqueueRemoteOp { runCatching { it.remotePadOff(id) } }
    }

    private suspend fun sendPad(
        node: NectarlinkNode,
        id: String,
        pad: app.nectarlink.android.ui.remote.PadSnapshot,
        reliable: Boolean,
    ) = node.remotePad(
        id,
        pad.buttons.toUShort(),
        pad.lt.coerceIn(0, 255).toUByte(),
        pad.rt.coerceIn(0, 255).toUByte(),
        pad.lx.coerceIn(-32768, 32767).toShort(),
        pad.ly.coerceIn(-32768, 32767).toShort(),
        pad.rx.coerceIn(-32768, 32767).toShort(),
        pad.ry.coerceIn(-32768, 32767).toShort(),
        reliable,
    )

    // Order just the screen requests, so a resumed view cannot overtake its stop
    // and a slow mirror reply does not hold up remote input.
    private fun enqueuePcMirrorRequest(op: suspend (NectarlinkNode) -> Unit): Job? =
        synchronized(opsLock) {
            val currentRun = runScope ?: return@synchronized null
            val previous = lastPcMirrorRequest
            currentRun.launch {
                previous?.join()
                startJob?.join()
                ensureActive()
                val activeNode = node ?: return@launch
                try {
                    op(activeNode)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.w(TAG, "PC mirror request failed", e)
                }
            }.also { lastPcMirrorRequest = it }
        }

    /**
     * Asks a paired PC to start streaming its desktop screen to this phone (`mirror.start`,
     * session 0), or with [watch], what that PC player plays, with its sound (Play on phone).
     * With [sound] (Sound on phone), the PC's sound comes with its screen. With [camera], the
     * PC's webcam instead of its screen (`mirror.camera`): view only, without sound.
     */
    fun startPcMirror(
        id: String,
        maxSize: Int = 1280,
        fps: Int = 30,
        bitrate: Int = 4_000_000,
        watch: String? = null,
        display: Int? = null,
        clearCachedVideo: Boolean = false,
        sound: Boolean = false,
        window: String? = null,
        camera: Boolean = false,
    ): Job? = enqueuePcMirrorRequest { node ->
        _pcMirrorCaptureFailed.compareAndSet(id, null)
        if (_pcMirrorSecureScreen.value?.pcId == id) _pcMirrorSecureScreen.value = null
        if (clearCachedVideo) clearPcMirrorVideo(id)
        try {
            node.startPcMirror(
                id,
                maxSize.coerceIn(320, if (watch == null) 2560 else 1920).toUInt(),
                fps.coerceIn(10, if (watch == null) 90 else 60).toUInt(),
                bitrate.coerceIn(500_000, 20_000_000).toUInt(),
                watch,
                display?.takeIf { window == null && !camera }?.toUInt(),
                sound && window == null && !camera,
                window.takeIf { !camera },
                camera,
            )
        } catch (e: NectarlinkException) {
            // A webcam the PC hasn't allowed yet is waiting on its prompt, not failed:
            // once allowed there, the stream arrives without asking again.
            if (window != null || (camera && e !is NectarlinkException.Denied)) {
                _pcMirrorCaptureFailed.value = id
            }
            _messages.tryEmit(describe(e))
        }
    }

    /** Stops an active PC-to-phone screen mirror session (`mirror.stop`, session 0). */
    fun stopPcMirror(id: String) {
        _pcMirrorCaptureFailed.compareAndSet(id, null)
        if (_pcMirrorSecureScreen.value?.pcId == id) _pcMirrorSecureScreen.value = null
        clearPcMirrorVideo(id)
        enqueuePcMirrorRequest { node ->
            node.mirrorStop(id, 0u)
        }
    }

    private fun clearPcMirrorVideo(id: String) {
        if (_pcMirrorConfig.value?.pcId == id) {
            _pcMirrorConfig.value = null
        }
        if (lastPcMirrorKeyframe?.pcId == id) {
            lastPcMirrorKeyframe = null
        }
    }

    /** Requests an immediate IDR keyframe from a paired PC streaming its screen. */
    fun requestPcMirrorKeyframe(id: String) {
        enqueueRemoteOp { runCatching { it.requestPcMirrorKeyframe(id) } }
    }

    /** Sends a normalized touch, scroll, key, or text event to a paired PC during reverse mirroring. */
    fun sendPcMirrorInput(id: String, input: app.nectarlink.core.MirrorInputEvent) {
        enqueueRemoteOp { node ->
            runCatching { node.sendPcMirrorInput(id, input) }
                .onFailure { android.util.Log.w("Nectarlink", "screen input not sent", it) }
        }
    }

    @Volatile private var penFailureLogged = false

    /**
     * Sends stylus [samples] to a PC that offers `mirror.pen`, at once on the
     * calling thread: it only hands a datagram to the connection, so it never
     * waits, and skipping the remote-op queue keeps the pen's latency low. A
     * failure (PC gone, pen refused) is logged once; the PC lifts the pen when
     * it stops hearing from it.
     */
    fun sendPcMirrorPen(id: String, samples: List<app.nectarlink.core.PenSample>) {
        if (samples.isEmpty()) return
        val node = node ?: return
        runCatching { node.sendPcMirrorPen(id, samples) }
            .onSuccess { penFailureLogged = false }
            .onFailure {
                if (!penFailureLogged) {
                    penFailureLogged = true
                    android.util.Log.w("Nectarlink", "pen input not sent", it)
                }
            }
    }

    private fun remoteCommand(onStatus: ((RemoteAccess) -> Unit)?, block: suspend (NectarlinkNode) -> Unit) {
        enqueueRemoteOp { node ->
            try {
                block(node)
                onStatus?.invoke(RemoteAccess.Allowed)
            } catch (e: NectarlinkException) {
                val status = when (e) {
                    is NectarlinkException.Denied -> RemoteAccess.Denied
                    is NectarlinkException.Unsupported -> RemoteAccess.Unsupported
                    else -> RemoteAccess.Offline
                }
                onStatus?.invoke(status)
            }
        }
    }

    // ---- Deck (phone -> PC) ----

    enum class DeckPressResult { Ok, Denied, Offline, NotFound, Failed }

    /** Presses a Deck tile on a paired PC (`deck.press`). */
    suspend fun deckPress(id: String, tile: String): DeckPressResult {
        startJob?.join()
        val node = node ?: return DeckPressResult.Offline
        return try {
            node.deckPress(id, tile)
            DeckPressResult.Ok
        } catch (e: NectarlinkException) {
            when (e) {
                is NectarlinkException.Denied -> DeckPressResult.Denied
                is NectarlinkException.Offline -> DeckPressResult.Offline
                is NectarlinkException.NotFound -> DeckPressResult.NotFound
                else -> {
                    _messages.tryEmit(describe(e))
                    DeckPressResult.Failed
                }
            }
        }
    }

    /**
     * The picture `image` on a tile of PC `id`'s Deck (#490), a PNG, once the
     * core has fetched it (a `DeckLayout` event follows when it has); null
     * until then. Blocking: call it off the main thread.
     */
    fun deckImage(id: String, image: String): ByteArray? =
        runCatching { node?.deckImage(id, image) }.getOrNull()

    /**
     * Sets the PC's master volume (`0..=100` or `200`/`201` for phone speaker relay) and/or mute state (`pc.audio.set`).
     * [byKeys]: from this phone's volume buttons, which a Windows PC turns into its own volume keys (#643).
     */
    fun setPcAudio(id: String, volume: Int? = null, muted: Boolean? = null, byKeys: Boolean = false) {
        val isSpeakerRelayToggle = volume == 200 || volume == 201
        val wireVol = if (isSpeakerRelayToggle) {
            volume.toUByte()
        } else {
            volume?.coerceIn(0, 100)?.toUByte()
        }
        // Optimistic local state update so the slider, mute button, and phone speaker switch don't snap back while the RPC runs.
        _state.update { s ->
            val current = s.device(id)?.deckState
            if (current != null) {
                val updatedOutputs = when (volume) {
                    201 -> if (current.outputDevices.any { it.id == PHONE_SPEAKER_OUTPUT }) {
                        current.outputDevices
                    } else {
                        current.outputDevices + app.nectarlink.core.AudioOutputDevice(
                            id = PHONE_SPEAKER_OUTPUT,
                            name = "Phone speaker (NectarLink)",
                            isDefault = false,
                        )
                    }
                    200 -> current.outputDevices.filterNot { it.id == PHONE_SPEAKER_OUTPUT }
                    else -> current.outputDevices
                }
                s.reduce(
                    Event.DeckState(
                        id = id,
                        state = current.copy(
                            volume = if (isSpeakerRelayToggle) current.volume else (wireVol ?: current.volume),
                            muted = muted ?: current.muted,
                            outputDevices = updatedOutputs,
                        ),
                    ),
                )
            } else {
                s
            }
        }
        enqueueRemoteOp { node ->
            try {
                if (byKeys && !isSpeakerRelayToggle) {
                    node.setPcAudioByKeys(id, wireVol, muted)
                } else {
                    node.setPcAudio(id, wireVol, muted)
                }
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) {
                    val name = _state.value.nameOf(id).orEmpty()
                    _messages.tryEmit(context.getString(R.string.remote_denied_title, name))
                } else if (e !is NectarlinkException.Offline) {
                    _messages.tryEmit(describe(e))
                }
            }
        }
    }

    /** Turns the PC's Wi-Fi and/or Bluetooth on or off (`pc.radio.set`, #636). */
    fun setPcRadio(id: String, wifi: Boolean? = null, bluetooth: Boolean? = null) {
        // Shown at once; the PC's next state confirms it or puts it back.
        _state.update { s ->
            val current = s.device(id)?.deckState ?: return@update s
            s.reduce(
                Event.DeckState(
                    id = id,
                    state = current.copy(wifi = wifi ?: current.wifi, bluetooth = bluetooth ?: current.bluetooth),
                ),
            )
        }
        enqueueRemoteOp { node ->
            try {
                node.setPcRadio(id, wifi, bluetooth)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) {
                    val name = _state.value.nameOf(id).orEmpty()
                    _messages.tryEmit(context.getString(R.string.remote_denied_title, name))
                } else if (e !is NectarlinkException.Offline) {
                    _messages.tryEmit(describe(e))
                }
            }
        }
    }

    /** Makes [output], one of the PC's audio outputs, its default (`pc.audio.set { output }`). */
    fun setPcAudioOutput(id: String, output: String) {
        // Shown at once; the PC's next state confirms it or puts it back.
        _state.update { s ->
            val current = s.device(id)?.deckState ?: return@update s
            s.reduce(
                Event.DeckState(
                    id = id,
                    state = current.copy(
                        outputDevices = current.outputDevices.map {
                            if (it.id == PHONE_SPEAKER_OUTPUT) it else it.copy(isDefault = it.id == output)
                        },
                    ),
                ),
            )
        }
        enqueueRemoteOp { node ->
            try {
                node.setPcAudioOutput(id, output)
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.Denied) {
                    val name = _state.value.nameOf(id).orEmpty()
                    _messages.tryEmit(context.getString(R.string.remote_denied_title, name))
                } else if (e !is NectarlinkException.Offline) {
                    _messages.tryEmit(describe(e))
                }
            }
        }
    }

    // ---- Phone storage (File Explorer on PC) ----

    /** Turns phone storage access in File Explorer on or off for `pcId` (off by default). */
    /**
     * Gives this phone a name of its own on the PCs it's paired with, or ""
     * to go by Android's (#648). Connected PCs get it at once.
     */
    fun setOwnName(name: String) {
        val clean = name.trim().take(OWN_NAME_MAX)
        app.nectarlink.android.ui.Preferences.setOwnName(context, clean)
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val running = node ?: return@launch
            runCatching { running.updateDeviceInfo(deviceInfo(context, _state.value.activeMediaColor)) }
                .onFailure { Log.w(TAG, "can't send the new device name", it) }
        }
    }

    /** Stops reconnecting to a paired PC by itself ("Stop reconnecting"), or starts again. */
    fun setReconnect(pcId: String, on: Boolean) {
        _state.update { it.reduce(Event.ReconnectChanged(pcId, on)) }
        onDialing { reviewDialing() }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setReconnect(pcId, on) }
                .onFailure { Log.w(TAG, "set reconnect failed", it) }
        }
    }

    fun setStorageEnabled(pcId: String, enabled: Boolean) {
        _state.update { it.withStorageEnabled(pcId, enabled) }
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(pcId, PhoneStorage.TOGGLE_NAME, enabled) }
            enqueueNotificationOp {
                it.updatePower(powerLevel(), capabilities(_state.value.notificationAccess))
            }
        }
    }

    fun dismissStorageRequest() {
        _state.update { it.copy(storageRequestedFrom = null) }
    }

    fun addSafFolder(treeUri: Uri) {
        PhoneStorage.addSafFolder(context, treeUri)
        refreshNotificationAccess()
    }

    fun removeSafFolder(name: String) {
        PhoneStorage.removeSafFolder(context, name)
        refreshSendQueue()
        refreshNotificationAccess()
    }

    /**
     * Play on phone: up to [length] bytes from [offset] of the video file a PC offered.
     * Blocks; call off the main thread.
     */
    fun readWatchFile(pcId: String, offset: Long, length: Long): ByteArray {
        val running = node ?: throw java.io.IOException("NectarLink isn't running")
        return running.watchFileRead(pcId, offset.toULong(), length.toULong()).data
    }

    /** Lists files and folders in `path` on a paired PC (`storage.list`). */
    fun listPcFiles(
        deviceId: String,
        path: String,
        onResult: (PcFolder) -> Unit,
    ) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val folder = try {
                PcFolder(node?.listRemoteStorage(deviceId, path).orEmpty())
            } catch (e: NectarlinkException) {
                Log.i(TAG, "can't list a PC's folder: $e")
                PcFolder(
                    emptyList(),
                    when (e) {
                        is NectarlinkException.Denied -> R.string.pc_files_not_shared
                        is NectarlinkException.Offline, is NectarlinkException.NotPaired -> R.string.pc_files_offline
                        is NectarlinkException.Unsupported -> R.string.pc_files_update
                        is NectarlinkException.NotFound -> R.string.pc_files_not_found
                        else -> R.string.pc_files_error
                    },
                )
            }
            withContext(Dispatchers.Main) {
                onResult(folder)
            }
        }
    }

    /** Downloads `remotePath` from a paired PC (`storage.read`) and saves it into Downloads. */
    fun downloadPcFile(
        deviceId: String,
        remotePath: String,
        fileName: String,
        onSaved: (Uri?) -> Unit,
    ) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node
            if (currentNode == null) {
                withContext(Dispatchers.Main) { onSaved(null) }
                return@launch
            }
            val cacheDir = java.io.File(context.cacheDir, "pc_downloads").apply { mkdirs() }
            val safeName = fileName.replace(Regex("""[\\/:*?"<>|]"""), "_").ifBlank { "file" }
            val tempFile = java.io.File(cacheDir, "${System.currentTimeMillis()}_$safeName")
            val ok = runCatching {
                currentNode.downloadRemoteStorage(deviceId, remotePath, tempFile.absolutePath)
            }.getOrDefault(false)
            val savedUri = if (ok && tempFile.exists()) {
                ReceivedFiles.saveToDownloads(context, tempFile, safeName)
            } else {
                null
            }
            runCatching { tempFile.delete() }
            withContext(Dispatchers.Main) {
                onSaved(savedUri)
            }
        }
    }

    /** Asks an online relay peer to broadcast a Wake-on-LAN magic packet (`wake.relay`). */
    fun wakeViaRelay(relayPeerId: String, mac: String, broadcast: String? = null) {
        command { it.wakeViaRelay(relayPeerId, mac, broadcast) }
    }

    /** Reconnects to PCs that aren't connected and syncs connected ones. */
    fun refresh() {
        refreshNotificationAccess()
        command { it.refresh() }
    }

    fun unpair(id: String) {
        app.nectarlink.android.clipboard.ClipboardPeers.forget(context, id)
        app.nectarlink.android.ui.remote.PcControlModePrefs.forget(context, id)
        app.nectarlink.android.ui.remote.ScreenControlsPrefs.forget(context, id)
        command { it.unpair(id) }
    }

    /** Takes [deviceId]'s clipboard on this phone, or not (on by default, #453). */
    fun setClipboardAccepted(deviceId: String, on: Boolean) {
        app.nectarlink.android.clipboard.ClipboardPeers.setAccepted(context, deviceId, on)
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setDeviceToggle(deviceId, CLIPBOARD_RECEIVE_TOGGLE, on) }
                .onFailure { Log.w(TAG, "can't change the clipboard toggle", it) }
        }
    }

    /** Stops this phone ringing. */
    fun stopRinging() = command { it.stopRinging() }

    /** Records whether `pcId` is currently typing on this phone without mirroring. */
    fun setKeyboardFromPc(pcId: String, on: Boolean) {
        _state.update {
            it.copy(keyboardFromPc = if (on) it.keyboardFromPc + pcId else it.keyboardFromPc - pcId)
        }
        app.nectarlink.android.banking.AssistOnDemand.typing(context, pcId, on)
        app.nectarlink.android.mirror.SoftKeyboardHider.onKeyboardSession(pcId, on)
    }

    /** Stops remote keyboard typing from `pcId` and notifies the PC. */
    fun stopKeyboardFromPc(pcId: String) {
        _state.update { it.copy(keyboardFromPc = it.keyboardFromPc - pcId) }
        app.nectarlink.android.banking.AssistOnDemand.typing(context, pcId, false)
        app.nectarlink.android.mirror.SoftKeyboardHider.onKeyboardSession(pcId, false)
        val currentNode = node ?: return
        scope.launch(Dispatchers.IO) {
            runCatching { currentNode.mirrorStop(pcId, 0u) }
        }
    }

    /** Runs a command on the node, turning errors into a message. */
    private fun command(block: suspend (NectarlinkNode) -> Unit) {
        scope.launch {
            startJob?.join()
            val node = node ?: return@launch
            try {
                block(node)
            } catch (e: NectarlinkException.QueueFull) {
                reportQueueFull(e)
            } catch (e: NectarlinkException) {
                _messages.tryEmit(describe(e))
            }
        }
    }

    private fun describe(e: NectarlinkException): String = when (e) {
        is NectarlinkException.Offline -> context.getString(R.string.error_not_connected)
        is NectarlinkException.NotPaired -> context.getString(R.string.error_not_paired)
        is NectarlinkException.Timeout -> context.getString(R.string.error_timed_out)
        is NectarlinkException.Unsupported -> context.getString(R.string.error_unsupported)
        is NectarlinkException.QueueFull -> app.nectarlink.android.files.QueueFullMessages.format(context, e)
        else -> context.getString(R.string.error_generic)
    }

    enum class RemoteAccess { Allowed, Denied, Offline, Unsupported }

    private companion object {
        /** See `ClipboardPeers`: the core refuses that device's clipboard when off. */
        const val CLIPBOARD_RECEIVE_TOGGLE = "clipboard_receive"

        /** The core's per-device switch for opening the links a device sends (`links`). */
        const val LINKS_TOGGLE = "links"

        /** Offered while "Wake when PC is nearby" is set up (`nectarlink_core::beacon::WAKE`). */
        const val BEACON_WAKE = CapabilityIds.BEACON_WAKE

        /** How long setting up "Wake when PC is nearby" asks for the beacon: long enough for Android's search. */
        const val BEACON_SETUP_MS = 3 * 60_000L
        const val TAG = "Nectarlink"
        /** Longest name a device gives itself (the core keeps 64). */
        const val OWN_NAME_MAX = 64
        /** How long a PC may be away before its running tasks come off this phone. */
        const val TASKS_AWAY_MS = 30 * 60_000L
        /** How long a PC that just connected has before a failed clip is sent to it again (#1197). */
        const val CLIP_RESEND_SETTLE_MS = 2_000L
        /** The most entries the core gives in one page (`MAX_TIMELINE_PAGE_LIMIT`). */
        const val CHAT_PAGE = 250
        /** How often, at most, waking the screen checks the connections. */
        const val RECONNECT_CHECK_EVERY_MS = 30_000L
        /** What a device that takes notes offers (`chat.messages` in the protocol). */
        const val CHAT_CAPABILITY = CapabilityIds.CHAT_MESSAGES
        /** What a PC that plays the phone's sound sent as Opus offers (#1043). */
        const val MIRROR_AUDIO_OPUS = CapabilityIds.MIRROR_AUDIO_OPUS
        /** Offered while notification access is granted (docs/protocol/capabilities.md). */
        val NOTIFICATION_CAPABILITIES = listOf(CapabilityIds.NOTIFY_MIRROR, CapabilityIds.NOTIFY_REPLY, CapabilityIds.NOTIFY_LIVE)
        /** Sharing this phone's players, which also needs notification access. */
        val MEDIA_CAPABILITIES = listOf(CapabilityIds.MEDIA_CONTROL)
        /** Accepting the PC's clipboard, and sending this one when asked. */
        /** The per-PC toggle for unlocking it with this phone (ADR 0009). */
        const val UNLOCK_TOGGLE = "unlock"
        /** The core's per-device remote input switch (`remote_input`). */
        const val CONTROL_TOGGLE = "remote_input"
        /** The per-PC switch for a backup of texts and calls on that PC (#755, off by default). */
        const val BACKUP_TOGGLE = "backup"
        /** Offered so a PC can back up texts and calls once it's allowed (docs/protocol/backup.md). */
        const val BACKUP_CAPABILITY = CapabilityIds.BACKUP_READ

        val CLIPBOARD_CAPABILITIES = listOf(CapabilityIds.CLIP_WRITE, CapabilityIds.CLIP_SHARE, CapabilityIds.MIRROR_CAPTURE, CapabilityIds.MIRROR_VIEW)
        /** With access to the phone's photos. */
        val PHOTO_CAPABILITIES = listOf(CapabilityIds.PHOTOS_READ, CapabilityIds.PHOTOS_TRASH_CHECK)
    }
}

/** A folder on a PC: its files, or why they can't be listed (a string resource). */
data class PcFolder(
    val entries: List<RemoteStorageEntry>,
    @androidx.annotation.StringRes val problem: Int? = null,
)

/**
 * Runs one async action launched by [Core.handle], rethrowing coroutine
 * cancellation and letting fatal [Error]s propagate, while catching and
 * recording unexpected [Exception]s under [where] (#1116).
 */
internal suspend fun runEventAction(
    where: String,
    onCaught: (String, Exception) -> Unit,
    block: suspend () -> Unit,
) {
    try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        onCaught(where, e)
    }
}
