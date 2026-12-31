// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.ComponentCallbacks
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.service.notification.NotificationListenerService
import android.util.Log
import android.net.Uri
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.audio.PcSpeakerPlayer
import app.nectarlink.android.clipboard.ClipboardSaver
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.android.files.OutgoingFiles
import app.nectarlink.android.files.ReceivedFiles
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
import app.nectarlink.android.mirror.AppWindowRequests
import app.nectarlink.android.mirror.AppWindows
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.recorder.RecordingsStore
import app.nectarlink.android.recorder.SavedRecording
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.service.PcAutoStart
import app.nectarlink.android.settings.CopiedSetting
import app.nectarlink.android.settings.NewPcSwitches
import app.nectarlink.android.settings.Place
import app.nectarlink.android.settings.SettingsFile
import app.nectarlink.android.settings.SettingsImport
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.MirrorService
import app.nectarlink.android.mirror.PcSoundVolume
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.ui.remote.typeLines
import app.nectarlink.android.ui.remote.typedOnPc
import app.nectarlink.android.ui.settings.CLIPBOARD_RECEIVE_TOGGLE
import app.nectarlink.android.ui.settings.DeviceAccess
import app.nectarlink.android.ui.settings.PHONE_SCREEN_TOGGLE
import app.nectarlink.android.webcam.WebcamRequests
import app.nectarlink.android.webcam.WebcamService
import app.nectarlink.android.wifi.CopiedPassword
import app.nectarlink.android.wifi.WIFI_SHARE_TOGGLE
import app.nectarlink.android.wifi.WifiOffers
import app.nectarlink.android.wifi.WifiSharing
import app.nectarlink.android.wifi.apart
import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOfferFailure
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.wifiNewOffer
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.core.AdbProbeAnswer
import app.nectarlink.core.DeviceInfo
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
import app.nectarlink.core.initLogging
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.android.asCoroutineDispatcher
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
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
import kotlinx.coroutines.flow.filter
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

    /** What the collaborators (timeline, transfers, clipboard, pairing, PC mirror) reach Core through. */
    private val host: CoreHost = object : CoreHost {
        override val context: Context get() = this@Core.context
        override val scope: CoroutineScope get() = this@Core.scope
        override val runScope: CoroutineScope? get() = this@Core.runScope
        override val state: StateFlow<CoreState> get() = _state
        override fun updateState(transform: (CoreState) -> CoreState) {
            _state.update(transform)
        }
        override val node: NectarlinkNode? get() = this@Core.node
        override suspend fun awaitStart() {
            startJob?.join()
        }
        override fun message(text: String) {
            _messages.tryEmit(text)
        }
        override fun describe(e: NectarlinkException): String = this@Core.describe(e)
        override fun command(block: suspend (NectarlinkNode) -> Unit) {
            this@Core.command(block)
        }
    }
    private val ringer = Ringer(this.context)

    /** Who makes the sound while a PC rings this phone. */
    val ringSource: StateFlow<Ringer.Source?> get() = ringer.source
    private val pcNotificationPoster = PcNotificationPoster(this.context)

    /** Shows and takes away other devices' notifications one after the other, as they came: a removal never overtakes its post. */
    private val mirroredNotifications: kotlinx.coroutines.CoroutineDispatcher = Dispatchers.Default.limitedParallelism(1)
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
            app.nectarlink.android.mic.MicRequests.show(this.context, pc, _state.value.distinctName(pc))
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
            MirrorRequests.show(this.context, request, _state.value.distinctName(pc))
        },
        onWebcam = { pc, request ->
            val session = WebcamService.session.value
            val updated = session.active && session.pcId == pc &&
                WebcamService.start(this.context, pc, request.height, request.fps, request.camera)
            if (!updated) {
                _state.update { it.copy(webcamRequest = request) }
                WebcamRequests.show(this.context, request, _state.value.distinctName(pc))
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
        nameOf = { pc -> _state.value.distinctName(pc) },
        modelOf = { id -> _state.value.devices.firstOrNull { it.id == id }?.model },
        onKeyboardFromPc = { pc, on -> setKeyboardFromPc(pc, on) },
        onPcScreenStopped = { pc -> pcScreenStopped(pc) },
        typingFrom = { pc -> pc in _state.value.keyboardFromPc },
        onKeyboardRefused = { pc -> keyboardAsksFirst(pc) },
        onAppWindowRefused = { pc, session, why ->
            scope.launch(Dispatchers.IO) {
                // The PC then says it in its own words. An older one shows these.
                runCatching {
                    when (why) {
                        AppWindowRequests.Unasked.NO_ANSWER -> node?.mirrorAsksFirst(pc, session)
                        AppWindowRequests.Unasked.CANT_ASK -> node?.mirrorCantAsk(pc, session)
                        null -> Unit
                    }
                }
                runCatching { node?.mirrorEnd(pc, session, why?.let { this@Core.context.getString(it.text) }) }
            }
        },
        onClipboardSynced = { clipboard.onClipboardSynced() },
        isLocalHistoryCopy = { clipboard.isLocalHistoryCopy() },
        onClipboardTextReceived = { clipboard.onClipboardTextReceived() },
        onClipboardImageReceived = { fileName, mime -> clipboard.onClipboardImageReceived(fileName, mime) },
        onAppWindowInputBlocked = { pc, session -> notifyInputBlocked(pc, session) },
        onSendNeedsAssist = { pc, session ->
            scope.launch(Dispatchers.IO) { runCatching { node?.mirrorSendNeedsAssist(pc, session) } }
        },
        onEnterBySend = { pc, session ->
            scope.launch(Dispatchers.IO) { runCatching { node?.mirrorEnterBySend(pc, session) } }
        },
    )

    /**
     * Follows the phone's battery, signal, colours, quick settings and wallpaper. Each change
     * there takes several calls to the system, and on some phones one of them stalls long
     * enough for the app to stop responding when it's made on the main thread (#1528).
     */
    private val monitorHandler = Handler(HandlerThread("nectarlink-monitors").apply { start() }.looper)
    private val monitors = monitorHandler.asCoroutineDispatcher("nectarlink-monitors")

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
        handler = monitorHandler,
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
    private val wallpaper = app.nectarlink.android.wallpaper.PhoneWallpaper(this.context, monitorHandler) {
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
        onScreenshot = { uri, takenAtMs -> clipboard.onScreenshot(uri, takenAtMs) },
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

    /** Which of [remoteOps]' keys and clicks waited too long behind a PC that hung. */
    private val inputBacklog = InputBacklog()

    private val _typingLost = MutableSharedFlow<String>(extraBufferCapacity = 8)

    /**
     * The PC some typing didn't reach. What a typing field here still holds isn't on
     * that PC, so the field starts over: taking it back would delete something else.
     */
    val typingLost: SharedFlow<String> = _typingLost.asSharedFlow()

    private val opsLock = Any()
    @Volatile private var isRunning = false

    /** Queues [op] for the node's run; false when no run is up to take it. */
    private fun enqueueNotificationOp(op: suspend (NectarlinkNode) -> Unit): Boolean =
        synchronized(opsLock) {
            isRunning && node != null && notificationOps.trySend(op).isSuccess
        }

    /** Queues [op] for the node's run; false when no run is up to take it. */
    private fun enqueueRemoteOp(op: suspend (NectarlinkNode) -> Unit): Boolean =
        synchronized(opsLock) {
            isRunning && node != null && remoteOps.trySend(op).isSuccess
        }

    private val _state = MutableStateFlow(CoreState())
    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 8)
    private val _queuedNotices = MutableSharedFlow<OfflineQueuedNotice>(extraBufferCapacity = 8)
    private val _clipSuggestions = MutableSharedFlow<ClipSuggestionNotice>(extraBufferCapacity = 4)
    private val _reportLogs = MutableSharedFlow<String>(extraBufferCapacity = 4)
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
    private val receiveFolderMutex = Mutex()
    private val startGuard = StartGuard()
    private val emptyStart = EmptyStart()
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
            node?.let { scope.launch { whileOpen { it.updateBattery(merged) } } }
        }
    }

    private val battery = BatteryMonitor(this.context, monitorHandler) { battery ->
        lastBattery = battery
        app.nectarlink.android.notifications.PhoneBatteryAlerts.onBattery(context, battery)
        pushBatteryAndSignal()
    }
    private val signal = SignalMonitor(this.context, monitorHandler) { snapshot ->
        val hadWifi = lastSignal.wifiBars != null
        val hasWifi = snapshot.wifiBars != null
        lastSignal = snapshot
        pushBatteryAndSignal()
        if (hadWifi != hasWifi && (hasWifi || _state.value.awayMode)) {
            node?.let { scope.launch { runCatching { it.networkChanged() } } }
        }
    }
    private val accent = AccentMonitor(this.context, monitorHandler) { seed ->
        node?.let { scope.launch { runCatching { it.updateAccent(seed) } } }
        scope.launch(Dispatchers.IO) { app.nectarlink.android.widget.Widgets.redraw(context) }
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
        combine(MirrorService.session, app.nectarlink.android.mirror.PhoneScreenShare.state) { pc, phone -> pc.active || phone.shown != null }
            .distinctUntilChanged(),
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
        // The volume buttons are the phone's own while it's a PC's speaker (#1641).
        scope.launch { pcSpeakerPlayer.playing.collect { pcMedia.phoneIsSpeaker(it) } }
        // A PC connecting over Bluetooth, or going offline, changes the link's status. The
        // first look is when the core starts, once the activity log is ready for it.
        scope.launch(Dispatchers.Default) {
            _state.map { s ->
                val pcs = s.devices.filter { !it.isAndroid }
                Pair(pcs.any { (it.link as? Link.Online)?.bluetooth == true }, pcs.any { !it.online })
            }.distinctUntilChanged().drop(1).collect { refreshBluetoothLinkStatus() }
        }
        // Headphones unplugged while this phone plays a PC's sound mute it.
        scope.launch(Dispatchers.Default) {
            pcSpeakerPlayer.playing.collect {
                app.nectarlink.android.audio.PcSoundMute.onPlaying(this@Core.context, it)
                app.nectarlink.android.audio.PcSoundInBackground.onPlaying(this@Core.context, it)
            }
        }
        // Phone as speaker turned off: turned on again, it's meant to be heard.
        scope.launch(Dispatchers.Default) {
            _state.map { it.pcSpeakerRelayOn }.distinctUntilChanged().drop(1).collect { on ->
                if (!on) app.nectarlink.android.audio.PcSoundMute.unmute(this@Core.context)
            }
        }
        // A PC typing here shows wherever the phone is, until it stops or leaves.
        scope.launch(Dispatchers.Default) {
            var shown = emptySet<String>()
            app.nectarlink.android.mirror.TypingNotice.clearOld(this@Core.context)
            _state.map { it.keyboardFromPc }.distinctUntilChanged().collect { typing ->
                app.nectarlink.android.mirror.TypingNotice.update(this@Core.context, shown, typing) { _state.value.nameOf(it) }
                shown = typing
            }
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
    private val _padRumble = MutableSharedFlow<app.nectarlink.android.ui.remote.PadRumble>(
        extraBufferCapacity = 8,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )

    /** How a game on a PC wants this phone's controller there to vibrate; each one replaces the last. */
    internal val padRumble: SharedFlow<app.nectarlink.android.ui.remote.PadRumble> = _padRumble.asSharedFlow()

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

    /** How long the last start took, for a problem report: until the core was up, and until Home could show. */
    @Volatile
    var startTook: String? = null
        private set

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
            val startedMs = android.os.SystemClock.elapsedRealtime()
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
            // Notification access on but the listener never connected (HyperOS, #1625).
            currentRunScope.launch(Dispatchers.IO) {
                runCatching { app.nectarlink.android.notifications.ListenerReconnect.watch(context) }
                    .onFailure { if (it !is CancellationException) Log.i(TAG, "the notification listener check failed", it) }
            }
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
            // With nothing paired, the helper has no connection to bring the app back for.
            currentRunScope.launch {
                _state.filter { it.status is CoreStatus.Ready }.map { it.devices.isNotEmpty() }.distinctUntilChanged()
                    .collect { Elevated.setAnyPaired(it) }
            }
            val initialAwayMode = app.nectarlink.android.ui.Preferences.isAwayModeEnabled(context)
            val initialUsbOnly = app.nectarlink.android.ui.Preferences.isUsbOnlyEnabled(context)
            val receivedInto = ReceivedFiles.receiveInto(context)
            // Only in the first start since the app was closed, not when it's just opened again.
            val close = emptyStart.due()
            val startEmpty = if (close != null) app.nectarlink.android.ui.Preferences.startEmpty(context) else emptySet()
            forgetHistory(startEmpty)
            val options = NodeOptions(
                dataDir = context.noBackupFilesDir.resolve(app.nectarlink.android.ui.Preferences.CORE_FOLDER).absolutePath,
                device = deviceInfo(context),
                appVersion = BuildConfig.VERSION_NAME,
                power = PowerLevel.BASIC,
                awayMode = initialAwayMode,
                usbOnly = initialUsbOnly,
                downloadsDir = receivedInto.absolutePath,
                copiedOnFrom = ReceivedFiles.cached(context).absolutePath,
                downloadsDirPicked = ReceivedFiles.isPicked(context, receivedInto),
                usbPort = 53319u.toUShort(),
                startEmpty = startEmpty.forCore(),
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
            close?.let(emptyStart::done)
            if (started.takeStartEmptyFailed()) _messages.tryEmit(context.getString(R.string.data_clear_failed))
            val coreUpMs = android.os.SystemClock.elapsedRealtime()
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
            moveKept(started)
            finishSettingsImport(started)
            settleNewPcs(started)
            val devices = runCatching { started.pairedDevices() }.getOrDefault(emptyList())
            val pcToggles = perPcToggles(started, devices.map { it.id })
            // Before the slower reading below: what the core tells of a device meanwhile needs it here.
            _state.update {
                it.withDevices(
                    devices,
                    pcToggles.storageAllowed,
                    pcToggles.micOff,
                    pcToggles.unlockAllowed,
                    pcToggles.controlAllowed,
                    pcToggles.linksOff,
                    pcToggles.backupAllowed,
                    pcToggles.contactsBackupAllowed,
                    pcToggles.accessOff,
                )
            }
            LinkChanges.catchUp(read = { runCatching { started.pairedDevices() }.getOrNull() }) { now ->
                _state.update { now.fold(it) { state, device -> state.reduce(Event.LinkChanged(device.id, device.link)) } }
            }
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
            val lsPairedHidden = if (lsEnabled) {
                runCatching { started.localsendPairedHidden().toInt() }.getOrDefault(0)
            } else {
                0
            }
            val epochBeforeRead = OutgoingFiles.currentGrantEpoch()
            val initialRawQueue = runCatching { started.sendQueue(null) }.getOrNull()
            if (initialRawQueue != null) {
                val activeUris = initialRawQueue.flatMap { it.files }.mapNotNull { it.uri }.toSet()
                OutgoingFiles.pruneUnusedGrants(context, activeUris, snapshotEpoch = epochBeforeRead)
            }
            val initialQueue = initialRawQueue?.map { it.toUi() }.orEmpty()
            updateLocalSendMulticast(lsEnabled)
            _state.update {
                it.copy(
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
                    localsendPairedHidden = lsPairedHidden,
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
            // Kept by the core for PCs that connect later. One with a newer version ignores it.
            if (!BuildConfig.DEBUG) {
                OwnBuild.channel(BuildConfig.VERSION_NAME)?.let { channel ->
                    runCatching { started.announceUpdate(channel, BuildConfig.VERSION_NAME) }
                        .onFailure { if (it is CancellationException) throw it }
                }
            }
            startTook = "core ${coreUpMs - startedMs} ms, ready ${android.os.SystemClock.elapsedRealtime() - startedMs} ms"
            timeline.pruneOldTempCaches()
            transfers.saveLeftovers()
            NotificationListener.instance?.refreshActive()
            startBluetoothLink(started)
            refreshBluetoothLinkStatus()
            proximityMonitor = app.nectarlink.android.proximity.ProximityMonitor(context, started).also {
                it.start(currentRunScope)
            }
            timeline.refreshDataRetention()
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
            currentRunScope.launch(Dispatchers.IO) { tellScreenChanges(started, options.device) }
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
                // The app's look is part of it: widgets can follow it (#1442).
                combine(_state, app.nectarlink.android.widget.Widgets.appearance(context)) { state, look ->
                    Triple(widgetInputs(state), look, state.activeMediaColor.takeIf { look.seed == "artwork" })
                }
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
            clipboard.onRunStarted()
            // Elevated, when set up and wireless debugging is on.
            currentRunScope.launch { Elevated.start() }
            currentRunScope.launch(Dispatchers.Main) {
                // Allow first Compose frame to draw before registering BroadcastReceivers and ContentObservers on Main.
                delay(48L)
                withContext(monitors) { battery.start() }
                // New charging limits: the PCs hear them, and what's posted is checked again (#1219).
                launch(monitors) {
                    app.nectarlink.android.notifications.BatteryLimits.flow(context).collect {
                        pushBatteryAndSignal()
                        app.nectarlink.android.notifications.PhoneBatteryAlerts.onLimits(context)
                    }
                }
                withContext(monitors) { accent.start() }
                app.nectarlink.android.mirror.PhoneScreenShare.tellMissed(context)
                network.start()
                if (NotificationListener.hasAccess(context)) phoneMedia.start()
                if (PhoneCalls.canFollow(context) || PhoneCalls.canReadLog(context)) calls.start()
                // smsAccess is in the key so a texts permission change looks again.
                _state
                    .map { s -> listOf(s.devices.any { it.online }, s.photoAccess, s.contactsAccess, s.smsAccess) }
                    .distinctUntilChanged()
                    .collect { (anyOnline, hasPhotoAccess, hasContactsAccess, _) ->
                        withContext(monitors) {
                            if (anyOnline) signal.start() else signal.stop()
                            followWhileOnline(anyOnline)
                        }
                        if (!anyOnline) {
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
                    inputBacklog.sending()
                    runCatching { op(started) }.onFailure { Log.w(TAG, "remote input failed", it) }
                    inputBacklog.answered()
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
     * Non-blocking and safe to call from any thread. [closed]: the user quit, so the next
     * start is a new session ([EmptyStart]).
     */
    fun stop(closed: Boolean = false): Job {
        val stopSeq = startGuard.recordStop()
        if (closed) emptyStart.closed()
        return scope.launch(Dispatchers.IO) {
            lifecycleMutex.withLock {
                if (activeStartSeq > stopSeq) return@withLock
                val activeJob = startJob
                val activeRun = runJob
                if (activeJob == null && node == null && activeRun == null) {
                    // Stopped in the background before the user quit.
                    if (closed) {
                        forgetHistory(app.nectarlink.android.ui.Preferences.startEmpty(context))
                        app.nectarlink.android.widget.Widgets.refreshAll(context, _state.value)
                    }
                    return@withLock
                }

                activeRun?.cancelAndJoin()
                activeJob?.cancelAndJoin()

                val activeNode = node
                synchronized(opsLock) {
                    isRunning = false
                    node = null
                    runScope = null
                    pcMirror.forgetRequests()
                    // Drain any pending operations so they don't replay on the next run.
                    while (notificationOps.tryReceive().isSuccess) {}
                    while (remoteOps.tryReceive().isSuccess) {}
                    // What waited for them goes too, or nothing after it is ever sent (#1631).
                    pendingMove.take()?.let { InputDrops.note(it.pcId, InputDrops.CONTROL, "dropped_at_stop") }
                    pendingPad.set(null)
                    waitingPosts.settle()
                    waitingScrolls.settle()
                    waitingLaser.settle()
                    waitingOutputVolumes.settle()
                    waitingBrightness.settle()
                    backlights.forgetAll()
                    triedOutputs.clear()
                    triedMutes.clear()
                }
                startJob = null
                runJob = null

                bluetoothLink.stop()
                proximityMonitor?.stop()
                proximityMonitor = null
                MirrorService.stopCurrent(app.nectarlink.core.MirrorEndReason.STOPPED)
                app.nectarlink.android.mirror.PhoneScreenShare.nodeStops(context)
                activeNode?.let { shutdownAndCloseNode(it) }
                storage.stopWatching()
                _state.value.devices.forEach { pcMedia.update(it.id, "", emptyList()) }
                app.nectarlink.android.mirror.SoftKeyboardHider.onReset()
                _state.value.keyboardFromPc.forEach { pcId ->
                    app.nectarlink.android.banking.AssistOnDemand.typing(context, pcId, false)
                }
                app.nectarlink.android.banking.AssistOnDemand.noPointers(context)
                runCatching { Elevated.stop() }

                withContext(monitors) {
                    battery.stop()
                    accent.stop()
                    signal.stop()
                    followWhileOnline(false)
                }
                withContext(Dispatchers.Main) {
                    network.stop()
                    calls.stop()
                    contacts.stop()
                    sms.stop()
                    photos.stop()
                    NotificationListener.setPcActive(false)
                    phoneMedia.stop()
                    pcSpeakerPlayer.stop()
                    ringer.stopRinging()
                }

                lastReportedBattery = null
                pairing.releaseMulticast()
                localsendMulticast?.runCatching { if (isHeld) release() }
                TransferPower.releaseAll(context)
                wakeTimers.values.forEach { it.cancel() }
                wakeTimers.clear()

                _state.update { it.withDevicesOffline().copy(status = CoreStatus.Starting) }
                if (closed) forgetHistory(app.nectarlink.android.ui.Preferences.startEmpty(context))
                app.nectarlink.android.widget.Widgets.refreshAll(context, _state.value)
            }
        }
    }

    /** Takes what a session that's over left on screen, in widgets and in notifications ([kinds]) away. */
    private fun forgetHistory(kinds: Set<StartEmptyKind>) {
        if (kinds.isEmpty()) return
        _state.update { it.withoutHistory(kinds) }
        if (StartEmptyKind.CLIPBOARD in kinds) app.nectarlink.android.clipboard.ClipboardNotifications.dismiss(context)
        if (StartEmptyKind.CHATS in kinds) app.nectarlink.android.chat.ChatNotifications.cancelAll(context)
    }

    private suspend fun shutdownAndCloseNode(node: NectarlinkNode) {
        // Ended here: nothing a PC saw comes back by itself (LostViews).
        app.nectarlink.android.mirror.ShareStops.stopAll()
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
        waitingPosts.settle()
        enqueueNotificationOp { node ->
            node.updatePower(powerLevel(), capabilities(granted))
            node.notificationsReset(showing)
        }
    }

    /** Posted notifications that wait: a progress bar's next step replaces the one not sent yet. */
    private val waitingPosts = WaitingUpdates<Notification>()

    fun notificationPosted(notification: Notification) {
        val place = waitingPosts.add(notification.key, notification) ?: return
        if (!enqueueNotificationOp { it.notificationPosted(place.take()) }) waitingPosts.settle(notification.key)
    }

    fun notificationRemoved(key: String) {
        // Posted again later, it goes after this.
        waitingPosts.settle(key)
        enqueueNotificationOp { it.notificationRemoved(key.whole()) }
    }

    fun notificationsRefreshed(showing: List<Notification>) {
        waitingPosts.settle()
        enqueueNotificationOp { it.notificationsReset(showing) }
    }

    @Volatile private var lastSensitiveAccess = false
    private val refreshAccessRunning = java.util.concurrent.atomic.AtomicBoolean(false)
    private val refreshAccessPending = java.util.concurrent.atomic.AtomicBoolean(false)

    /** Pushes the phone's current capability list to connected PCs after a setting change. */
    fun refreshCapabilities() {
        enqueueNotificationOp { it.updatePower(powerLevel(), capabilities(_state.value.notificationAccess)) }
    }

    /** What only a connected PC needs followed. On [monitors]. */
    private fun followWhileOnline(online: Boolean) {
        if (online) toggles.start() else toggles.stop()
        if (online) wallpaper.start() else wallpaper.stop()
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
                    // The picked folder may have been removed, or be there again.
                    if (app.nectarlink.android.files.ReceiveDestination.chosen(context) != null) refreshReceiveFolder()
                    val localNetwork = LocalNetwork.granted(context)
                    val closedOften = BackgroundAccess.oemGuideResId() != null &&
                        app.nectarlink.android.diag.Crashes.closedOften(context)
                    if (localNetwork && !_state.value.localNetwork) {
                        // Just allowed: reach the PCs now rather than at the next retry.
                        scope.launch { whileOpen { node?.networkChanged() } }
                    }
                    val prevPhotos = _state.value.photoAccess
                    val prevAllFiles = _state.value.storageAllFilesAccess
                    val currentNode = node
                    val pcToggles = currentNode?.let { perPcToggles(it, _state.value.devices.map { d -> d.id }) }
                    _state.update {
                        it.copy(
                            notificationAccess = granted,
                            backgroundUnrestricted = unrestricted,
                            closedOften = closedOften,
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
                                        contactsBackupAllowed = d.id in pcToggles.contactsBackupAllowed,
                                        accessOff = pcToggles.accessOff[d.id].orEmpty(),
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
                            withContext(monitors) { followWhileOnline(_state.value.devices.any { it.online }) }
                            // Looked at after the wait: a PC may have come or gone meanwhile.
                            val anyOnline = _state.value.devices.any { it.online }
                            if (granted) phoneMedia.start() else phoneMedia.stop()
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

    /** The timeline, its chats and the local data the phone keeps. */
    private val timeline: CoreTimeline = CoreTimeline(
        host,
        refreshClipboardHistory = { clipboard.refreshClipboardHistory() },
        refreshSendQueue = { refreshSendQueue() },
    )

    /** File sends, the send queue, transfer events and recordings on their way. */
    private val transfers: CoreTransfers = CoreTransfers(
        host,
        recordings,
        timeline,
        queued = { _queuedNotices.tryEmit(it) },
        onQueueRead = { clipboard.resendFailedClips(it) },
    )

    /** Clipboard sends, history, the startup sync and clips left in the queue. */
    private val clipboard: CoreClipboard = CoreClipboard(
        host,
        timeline,
        transfers,
        queued = { _queuedNotices.tryEmit(it) },
        suggested = { _clipSuggestions.tryEmit(it) },
    )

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
        if (event is Event.Transfer && transfers.skipsProgress(event.transfer)) return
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
            is Event.Transfer -> transfers.onTransfer(event.transfer)
            // Another phone tried to use this one as its touchpad target and isn't
            // let in yet: ask here (#651). The core asks once per run of each device.
            is Event.RemoteInputRequested -> {
                val asking = _state.value.devices.firstOrNull { it.id == event.id }
                if (asking != null && asking.isAndroid && !asking.controlAllowed) {
                    app.nectarlink.android.elevated.DeviceControlRequest.show(context, asking.id, _state.value.distinctName(asking.id))
                }
            }
            is Event.MediaChanged -> {
                val peer = peerOf(event.id).first
                val pcName = _state.value.nameOf(event.id).orEmpty()
                // Only a PC's players show here. A paired phone's music would otherwise
                // sit in this phone's media controls as if it were playing here (#454).
                pcMedia.update(event.id, pcName, if (peer) emptyList() else event.players)
            }
            is Event.NotificationPosted -> launchEvent("NotificationPosted", mirroredNotifications) {
                val (peer, name) = peerOf(event.id)
                pcNotificationPoster.post(event.id, event.notification, peer, name)
            }
            is Event.NotificationRemoved -> launchEvent("NotificationRemoved", mirroredNotifications) {
                pcNotificationPoster.cancel(event.id, event.key)
            }
            is Event.NotificationsReset -> launchEvent("NotificationsReset", mirroredNotifications) {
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
                // Refused at first, then allowed on the PC: here it is after all.
                pcMirror.shows(event.id)
                _pcMirrorCaptureFailed.compareAndSet(event.id, null)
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
                pcMirror.failedThere(event.id)
            }
            is Event.PcMirrorRefused -> pcScreenRefused(event.id)
            is Event.OtherPhoneInUse -> sayAnywhere(
                context.getString(
                    if (event.camera) R.string.webcam_other_phone else R.string.mic_other_phone,
                    _state.value.distinctName(event.id),
                ),
            )
            // Core keeps them only while the list is open on this phone.
            is Event.PcOutputs -> if (event.id in openPcOutputs) {
                _pcOutputs.update { it + (event.id to event.outputs) }
            }
            is Event.PadRumble -> _padRumble.tryEmit(
                app.nectarlink.android.ui.remote.PadRumble(event.id, event.strong.toInt(), event.weak.toInt()),
            )
            is Event.PcBacklights -> backlights.came(event.id, event.backlights)
            is Event.PhoneScreenOver -> _phoneScreenOver.tryEmit(event.id to event.why)
            is Event.PhoneScreenTouchBlocked -> _phoneScreenTouchBlocked.value = event.id
            is Event.PcMirrorSecureScreen -> {
                if (event.on) {
                    _pcMirrorSecureScreen.value = PcMirrorSecureScreenState(pcId = event.id, locked = event.locked)
                } else if (_pcMirrorSecureScreen.value?.pcId == event.id) {
                    _pcMirrorSecureScreen.value = null
                }
            }
            is Event.SecureDesktopActive,
            is Event.SecureDesktopFrame,
            is Event.SecureDesktopLive,
            is Event.SecureDesktopEnded,
            is Event.SecureDesktopEnrollAsk,
            is Event.SecureDesktopEnrollEnded,
            -> adminPrompts.on(event)
            // A PC that's gone isn't playing for this phone anymore; it
            // sends what plays when it's back.
            is Event.LinkChanged -> {
                if (event.link is Link.Offline) {
                    backlights.forget(event.id)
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
                    AppWindows.linkLost(event.id)
                    if (_pcMirrorConfig.value?.pcId == event.id) {
                        _pcMirrorConfig.value = null
                    }
                    if (lastPcMirrorKeyframe?.pcId == event.id) {
                        lastPcMirrorKeyframe = null
                    }
                    if (_pcMirrorSecureScreen.value?.pcId == event.id) {
                        _pcMirrorSecureScreen.value = null
                    }
                    adminPrompts.gone(event.id)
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
                    followPcOutputsAgain(event.id)
                    followPcBacklightsAgain(event.id)
                    // Maybe updated while away: it may take notes now.
                    timeline.chatMayWork(event.id)
                    transfers.retryWaitingRecordings(event.id)
                    // A clip that failed while it was away goes again (#1197).
                    clipboard.settleQueuedClips(event.id, mayResend = true)
                    // A clip copied before the app started or while the helper was away (#1315).
                    clipboard.trySyncStartupClipboard()
                    // Plugged into a PC with USB debugging allowed: it can start Elevated.
                    if (!Elevated.running) launchEvent("ElevatedUsb", Dispatchers.IO) { Elevated.startOverUsb() }
                    launchEvent("AccentSync", Dispatchers.Default) {
                        accent.syncNow()
                    }
                }
            }
            is Event.DeviceAdded -> {
                ConnectionService.start(context)
                // Paired again after a reinstall, it kept its switches and away limits:
                // show those, not the defaults of a new one.
                refreshNotificationAccess()
                val added = event.device.id
                launchEvent("DeviceAdded", Dispatchers.IO) {
                    node?.let {
                        moveKept(it)
                        if (settleNewPcs(it)) refreshNotificationAccess()
                    }
                    val limits = node?.proximitySettings(added) ?: return@launchEvent
                    _state.update { it.withProximitySettings(added, limits) }
                }
            }
            // What to listen for may have changed (#862).
            is Event.Proximity -> proximityMonitor?.poke()
            is Event.ProximityAsked -> app.nectarlink.android.proximity.ProximitySettingsAsks.asked(
                context,
                event.id,
                _state.value.distinctName(event.id),
            )
            // A PC heard of a new build: the updater checks the feed if it's for this phone.
            is Event.UpdateHint -> (context.applicationContext as? app.nectarlink.android.NectarlinkApplication)
                ?.updater?.onHint(event.channel, event.version)
            is Event.DeviceRemoved -> {
                backlights.forget(event.id)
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
                app.nectarlink.android.ui.remote.pages.PagesStore.forget(context, event.id)
                adminPrompts.unpaired(event.id)
                timeline.chatMayWork(event.id)
                // Paired again later, it asks again until chosen again.
                PcAutoStart.set(context, event.id, false)
                // Managing apps is turned on again by hand too. "Ask before sharing my
                // screen" and a clipboard that isn't shared stay: they only ever ask more
                // and send less. They go along to the new ID of a PC that was paired
                // again, which is known before this event.
                launchEvent("MoveKept", Dispatchers.IO) {
                    node?.let {
                        moveKept(it)
                        settleNewPcs(it)
                    }
                }
                app.nectarlink.android.mirror.AppManage.set(context, event.id, false)
                launchEvent("DeviceRemoved", Dispatchers.Default) {
                    pcMedia.update(event.id, "", emptyList())
                }
                launchEvent("DeviceRemovedNotifications", mirroredNotifications) {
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
            is Event.PairingFailed -> if (event.failure == PairingFailure.Expired && pairing.screenOpen) {
                launchEvent("PairingExpired", discoveryPace) { if (pairing.screenOpen) pairing.acceptPairing(true) }
            }
            is Event.ClipboardReceived -> launchEvent("ClipboardReceived", Dispatchers.IO) { clipboard.onClipboardReceived(event.id) }
            is Event.ClipboardHistoryChanged -> clipboard.requestHistoryReload()
            is Event.TimelineChanged -> timeline.requestReload()
            // Also on the timeline (TimelineChanged follows); a notification unless its chat is open.
            is Event.ChatReceived -> app.nectarlink.android.chat.ChatNotifications.show(
                context,
                event.id,
                _state.value.nameOf(event.id).orEmpty(),
                event.noteId,
                event.text,
            )
            is Event.ChatChanged -> app.nectarlink.android.chat.ChatNotifications.changed(
                context,
                event.id,
                _state.value.nameOf(event.id).orEmpty(),
                event.noteId,
                event.text,
            )
            is Event.LocalSendChanged -> launchEvent("LocalSendChanged", Dispatchers.IO) { syncLocalSendState() }
            is Event.QueueChanged -> refreshSendQueue()
            is Event.QueueDroppedOnUnpair -> {
                if (event.droppedCount > 0u) {
                    val name = event.deviceName.ifBlank { context.getString(R.string.your_pc) }
                    _messages.tryEmit(
                        context.resources.getQuantityString(
                            R.plurals.send_queue_dropped_unpair,
                            event.droppedCount.toInt(),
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
                    _state.value.distinctName(event.id),
                    event.what,
                )
                // Maybe allowed already, from Android's own settings: settled on this pass.
                refreshNotificationAccess()
            }
            is Event.WifiOffered -> {
                WifiSharing.offered(event.id, event.offer)
                val name = _state.value.distinctName(event.id)
                // With no way to ask here, the PC needn't wait.
                if (!WifiOffers.show(context, event.id, name, event.offer) &&
                    !WifiOffers.ask(context, event.id, name, event.offer) &&
                    WifiSharing.takeOffer(event.id, event.offer.id) != null
                ) {
                    finishWifi(event.id, event.offer.id, WifiOutcome.FAILED)
                }
            }
            is Event.WifiOfferEnded ->
                if (WifiSharing.takeOffer(event.id, event.offer) != null) WifiOffers.dismiss(context, event.id)
            is Event.WifiShareEnded -> WifiSharing.ended(event.id, event.offer, event.end)
            is Event.DiagLogAsked ->
                app.nectarlink.android.diag.LogRequests.show(context, event.id, _state.value.distinctName(event.id))
            is Event.ReportLogArrived -> _reportLogs.tryEmit(event.id)
            // Battery alerts for paired PCs, phones and tablets (#1098).
            is Event.Battery -> {
                val (_, name) = peerOf(event.id)
                app.nectarlink.android.notifications.PcBatteryAlerts.onBattery(context, event.id, name, event.battery)
            }
            else -> {}
        }
    }

    /** Offers PC [pcId] a network the user just picked; [WifiSharing.sends] says how it goes. */
    fun offerWifi(pcId: String, network: WifiNetwork) {
        val offer = wifiNewOffer()
        WifiSharing.offering(pcId, network, offer)
        scope.launch(Dispatchers.IO) {
            try {
                (node ?: throw WifiOfferFailure.Offline()).wifiOffer(pcId, offer, network)
            } catch (e: WifiOfferFailure) {
                WifiSharing.refused(pcId, offer, e)
            }
        }
    }

    /** The user is done with what goes to [pcId], or takes it back; says so when the password had left by then. */
    fun closeWifi(pcId: String) {
        val offer = WifiSharing.clear(pcId) ?: return
        scope.launch(Dispatchers.IO) {
            if (runCatching { node?.wifiCancel(pcId, offer) }.getOrNull() == true) {
                _messages.tryEmit(context.getString(R.string.wifi_cancel_late, apart(_state.value.distinctName(pcId))))
            }
        }
    }

    /** Fetches the network [pcId] offers, once its user here agreed; null when that's over. */
    internal suspend fun acceptWifi(pcId: String, offer: String): WifiNetwork? = withContext(Dispatchers.IO) {
        runCatching { node?.wifiAccept(pcId, offer) }.getOrNull()
    }

    /** Tells [pcId] what became of the network it offered. */
    internal fun finishWifi(pcId: String, offer: String, outcome: WifiOutcome) {
        scope.launch(Dispatchers.IO) { runCatching { node?.wifiFinish(pcId, offer, outcome) } }
    }

    private val copiedPassword = CopiedPassword()

    /** Takes a copied Wi-Fi password off the clipboard after a minute with Elevated, else when NectarLink is in front again. */
    internal fun clearCopiedLater(password: String) {
        val copiedAt = SystemClock.elapsedRealtime()
        copiedPassword.put(password, copiedAt)
        if (!Elevated.running) return
        scope.launch(Dispatchers.IO) {
            delay(COPIED_PASSWORD_MS)
            copiedPassword.takeAfter(copiedAt)?.let { PhoneClipboard.clearSensitive(context, it) }
        }
    }

    /** NectarLink's window has the focus, so Android lets it look at the clipboard. */
    internal fun onWindowFocused() {
        copiedPassword.takeOnReturn(SystemClock.elapsedRealtime())?.let { PhoneClipboard.clearSensitive(context, it) }
    }

    /** Executes the action for a smart clipboard suggestion. */
    fun runClipSuggestion(suggestion: app.nectarlink.core.ClipSuggestion) {
        LinkNotifications.runSuggestion(context, suggestion)
    }

    // ---- Files & Recordings ----

    /** Saves a finished voice recording and sends it to the chosen PC. */
    fun onRecordingFinished(
        pcId: String,
        file: java.io.File,
        durationMs: Long,
        markers: List<RecordingMarker>,
    ): SavedRecording = transfers.onRecordingFinished(pcId, file, durationMs, markers)

    /** Sends (or re-sends) a saved voice recording and its markers to `pcId`. */
    fun sendSavedRecording(pcId: String, recordingId: String) = transfers.sendSavedRecording(pcId, recordingId)

    /** Opens this phone's screen stream to a PC (after the user agreed). */
    suspend fun mirrorOpen(pcId: String): MirrorStream {
        startJob?.join()
        val node = checkNotNull(node) { "the core isn't running" }
        return node.mirrorOpen(pcId)
    }

    /** Someone here answered another phone's question about this screen: whether a yes counts. */
    suspend fun phoneScreenAnswer(ask: Long, yes: Boolean): Boolean {
        startJob?.join()
        return runCatching { node?.phoneScreenAnswer(ask.toULong(), yes) }.getOrNull() == true
    }

    /** Opens this phone's screen stream for question [ask], after its yes and Android's. */
    suspend fun phoneScreenOpen(ask: Long): MirrorStream {
        startJob?.join()
        val node = checkNotNull(node) { "the core isn't running" }
        return node.phoneScreenOpen(ask.toULong())
    }

    /** Ends showing this phone's screen to another one, or its question [ask] (null: whichever there is). */
    fun phoneScreenEnd(ask: Long?, why: app.nectarlink.core.PhoneScreenStop) {
        runCatching { node?.phoneScreenEnd(ask?.toULong(), why) }
            .onFailure { Log.w(TAG, "can't end showing the screen", it) }
    }

    /** Whether [deviceId], another phone, may ask for this one's screen (on by default). */
    fun setScreenAsksAllowed(deviceId: String, allowed: Boolean) = setDeviceAccess(deviceId, PHONE_SCREEN_TOGGLE, allowed)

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
     * debugging allowed can. Each is asked with a token of its own
     * ([newToken]), so only the one that starts the helper knows its token.
     * Returns the helper's port and token, or `null`.
     */
    suspend fun elevatedUsbStart(apk: String, newToken: () -> String, grants: List<String>): Pair<Int, String>? {
        startJob?.join()
        val node = node ?: return null
        val pcs = app.nectarlink.android.elevated.ElevatedPaths.usbStarters(_state.value.devices) { pc ->
            runCatching { node.peerOffers(pc.id, CapabilityIds.ELEVATED_USB) }.getOrDefault(false)
        }
        for (pc in pcs) {
            val token = newToken()
            val port = runCatching { node.elevatedUsbStart(pc.id, apk, token, grants) }.getOrNull()
            if (port != null) return port.toInt() to token
        }
        return null
    }

    /** Whether [pcId] showed that it has USB debugging access to this phone right now ([app.nectarlink.android.mirror.PcAdbAccess]). */
    suspend fun pcHasAdbAccess(pcId: String): Boolean {
        startJob?.join()
        return try {
            node?.hasAdbAccess(pcId) == true
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            false
        }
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

    /**
     * [pcId] isn't shown this phone's screen: it stops waiting. The stop it's told with ends
     * whatever is on between the two as session 0, so with anything else there it gets a notice
     * instead, which an older PC doesn't know: that one gives up by itself.
     */
    fun mirrorNotStarted(pcId: String) {
        val busy = usesScreenSession(pcId) || pcId in _state.value.keyboardFromPc
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { if (busy) node?.mirrorDeclined(pcId) else node?.mirrorStop(pcId, 0u) }
        }
    }

    /** Whether this phone shares its screen or sound with [pcId], or shows that PC's screen: a stop of session 0 ends it. */
    private fun usesScreenSession(pcId: String): Boolean =
        MirrorService.runsFor(pcId) || _pcMirrorConfig.value?.pcId == pcId

    /**
     * The camera doesn't start for [pcId], or its user said no: a PC that asked stops waiting.
     * A webcam that ran ends with its stream, so it needs no word of its own.
     */
    fun webcamNotStarted(pcId: String) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.webcamStop(pcId) }
        }
    }

    /** Not now: the PC stops waiting. */
    fun declineWebcamRequest(pcId: String) {
        clearWebcamRequest(pcId)
        webcamNotStarted(pcId)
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
        saveToggle(pcId, app.nectarlink.android.mic.MicService.TOGGLE_NAME, enabled) { state, kept -> state.withMicEnabled(pcId, kept) }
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
        val contactsBackupAllowed: Set<String>,
        val accessOff: Map<String, Set<String>>,
    )

    /**
     * Moves what this app keeps by a PC's ID to the one the PC has since it was paired
     * again. Also at the start, in case the app stopped in between. Blocking.
     */
    private fun moveKept(node: NectarlinkNode) {
        val replaced = runCatching { node.replacedDevices() }.getOrDefault(emptyList())
        if (replaced.isEmpty()) return
        val newIds = replaced.associate { it.oldId to it.newId }
        app.nectarlink.android.mirror.MirrorAsk.move(context, newIds)
        app.nectarlink.android.clipboard.ClipboardPeers.move(context, newIds)
    }

    /**
     * Gives a PC that was just paired the switches this phone starts one with
     * ([NewPcSwitches]), and says whether that turned any off. Also at the start, in case the
     * app stopped in between. Blocking.
     */
    private fun settleNewPcs(node: NectarlinkNode): Boolean {
        val paired = runCatching { node.pairedDevices() }.getOrNull() ?: return false
        val replaced = runCatching { node.replacedDevices() }.getOrDefault(emptyList()).associate { it.oldId to it.newId }
        return NewPcSwitches.settle(context, paired.filterNot { it.toDevice().isAndroid }.map { it.id }, replaced) { pc, switch ->
            node.setDeviceToggle(pc, switch, false)
        }
    }

    /** Saves this phone's settings to the file at [uri] (#1709). */
    fun exportSettings(uri: Uri) {
        scope.launch(Dispatchers.IO) {
            val saved = runCatching {
                val text = SettingsFile.export(context, _state.value)
                checkNotNull(context.contentResolver.openOutputStream(uri, "wt")).use { it.write(text.toByteArray(Charsets.UTF_8)) }
            }.onFailure { Log.w(TAG, "can't export the settings: ${it.javaClass.simpleName}") }.isSuccess
            _messages.tryEmit(context.getString(if (saved) R.string.settings_exported else R.string.settings_export_failed))
        }
    }

    /**
     * Puts another phone's settings to work here, as if each of [changes] had been changed in
     * Settings. Once [SettingsImport.begin] has them they're all finished, at the next start
     * if the app stops first.
     */
    internal fun importSettings(changes: Map<CopiedSetting, Any>) {
        scope.launch(Dispatchers.IO) {
            if (!SettingsImport.begin(context, changes)) {
                _messages.tryEmit(context.getString(R.string.settings_import_failed))
                return@launch
            }
            val application = context as app.nectarlink.android.NectarlinkApplication
            withContext(Dispatchers.Main) {
                for ((setting, value) in changes) {
                    // It's saved: at worst it counts from the next start.
                    runCatching { setting.after(application, value) }.onFailure { Log.w(TAG, "${setting.key} waits for the next start", it) }
                }
            }
            startJob?.join()
            node?.let(::finishSettingsImport)
            clipboard.refreshClipboardHistory()
            timeline.refresh()
            syncLocalSendState()
            _messages.tryEmit(context.getString(R.string.settings_imported))
        }
    }

    /** The imported settings the core keeps. Blocking. */
    private fun finishSettingsImport(node: NectarlinkNode) = SettingsImport.finishInCore(context) { place, value ->
        when (place) {
            Place.InCore.CLIPBOARD_HISTORY -> node.setClipboardHistoryEnabled(value as Boolean)
            Place.InCore.TIMELINE_DAYS -> node.setTimelineRetention((value as Int).toUInt(), CoreTimeline.MAX_ENTRIES)
            Place.InCore.LOCALSEND -> node.setLocalsendEnabled(value as Boolean)
        }
    }

    private fun perPcToggles(node: NectarlinkNode, ids: List<String>): PerPcToggles {
        val storage = mutableSetOf<String>()
        val micOff = mutableSetOf<String>()
        val unlock = mutableSetOf<String>()
        val control = mutableSetOf<String>()
        val linksOff = mutableSetOf<String>()
        val backup = mutableSetOf<String>()
        val contactsBackup = mutableSetOf<String>()
        val accessOff = mutableMapOf<String, Set<String>>()
        for (id in ids) {
            val toggles = runCatching { node.deviceToggles(id) }.getOrNull() ?: continue
            if (toggles.any { it.name == PhoneStorage.TOGGLE_NAME && it.enabled }) storage += id
            if (toggles.any { it.name == app.nectarlink.android.mic.MicService.TOGGLE_NAME && !it.enabled }) micOff += id
            if (toggles.any { it.name == UNLOCK_TOGGLE && it.enabled }) unlock += id
            if (toggles.any { it.name == CONTROL_TOGGLE && it.enabled }) control += id
            if (toggles.any { it.name == LINKS_TOGGLE && !it.enabled }) linksOff += id
            if (StoreCapabilities.backup() && toggles.any { it.name == BACKUP_TOGGLE && it.enabled }) backup += id
            if (StoreCapabilities.backup() && toggles.any { it.name == CONTACTS_BACKUP_TOGGLE && it.enabled }) contactsBackup += id
            accessOff[id] = toggles
                .filter { !it.enabled && (it.name in DeviceAccess.toggles || it.name == CLIPBOARD_RECEIVE_TOGGLE || it.name == WIFI_SHARE_TOGGLE || it.name == PHONE_SCREEN_TOGGLE) }
                .mapTo(mutableSetOf()) { it.name }
        }
        return PerPcToggles(storage, micOff, unlock, control, linksOff, backup, contactsBackup, accessOff)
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

    /** One save at a time, in the order the switches were tapped. */
    private val toggleSaves = Mutex()

    /** The newest tap on each device's switch: only that one says what shows in the end. */
    private val toggleTaps = java.util.concurrent.ConcurrentHashMap<Pair<String, String>, Any>()

    /**
     * Saves a device's switch in the core, which is what applies. When it can't be saved,
     * [show] puts the switch back to what the core has, and the user is told.
     */
    private fun saveToggle(deviceId: String, toggle: String, on: Boolean, show: (CoreState, Boolean) -> CoreState): Job {
        val key = deviceId to toggle
        val tap = Any().also { toggleTaps[key] = it }
        // Undispatched: it takes its place in line before the next tap can.
        return scope.launch(start = CoroutineStart.UNDISPATCHED) {
            toggleSaves.withLock {
                withContext(Dispatchers.IO) {
                    startJob?.join()
                    val running = node
                    val failed = runCatching {
                        checkNotNull(running) { "the core isn't running" }.setDeviceToggle(deviceId, toggle, on)
                    }.exceptionOrNull() ?: return@withContext
                    Log.w(TAG, "can't change a device's switch", failed)
                    _messages.tryEmit(context.getString(R.string.error_generic))
                    if (toggleTaps[key] !== tap) return@withContext
                    val kept = runCatching { running?.deviceToggles(deviceId) }.getOrNull()?.find { it.name == toggle }?.enabled
                    _state.update { show(it, kept ?: !on) }
                }
            }
        }
    }

    /**
     * Lets [deviceId] open web links in this phone's browser, or not (on by default).
     * The core refuses its links while off.
     */
    fun setLinksAllowed(deviceId: String, allowed: Boolean) {
        _state.update { it.withLinksAllowed(deviceId, allowed) }
        saveToggle(deviceId, LINKS_TOGGLE, allowed) { state, kept -> state.withLinksAllowed(deviceId, kept) }
    }

    /**
     * Lets [deviceId] use what [toggle] names on this phone (its texts, photos, screen...),
     * or not. The core refuses it while off, ends what's running and tells the device.
     */
    fun setDeviceAccess(deviceId: String, toggle: String, allowed: Boolean) {
        _state.update { it.withDeviceAccess(deviceId, toggle, allowed) }
        saveToggle(deviceId, toggle, allowed) { state, kept -> state.withDeviceAccess(deviceId, toggle, kept) }
    }

    /**
     * Lets PC [pcId] keep a backup of this phone's texts, picture messages and call history
     * (#755), or not (off by default). Read-only: the PC never changes the phone's messages.
     */
    fun setBackupAllowed(pcId: String, allowed: Boolean) {
        if (!StoreCapabilities.backup()) return
        _state.update { it.withBackupAllowed(pcId, allowed) }
        saveToggle(pcId, BACKUP_TOGGLE, allowed) { state, kept -> state.withBackupAllowed(pcId, kept) }
    }

    /**
     * Lets PC [pcId] keep this phone's contacts as a file (#1591), or not (off by default).
     * Read-only: the PC never changes the phone's contacts.
     */
    fun setContactsBackupAllowed(pcId: String, allowed: Boolean) {
        if (!StoreCapabilities.backup()) return
        _state.update { it.withContactsBackupAllowed(pcId, allowed) }
        saveToggle(pcId, CONTACTS_BACKUP_TOGGLE, allowed) { state, kept -> state.withContactsBackupAllowed(pcId, kept) }
    }

    /**
     * Lets [pcId] ask this phone to unlock it with the owner's fingerprint (off by default).
     * Off drops this phone's keys for that PC, and the core tells the PC to drop its copy.
     */
    fun setUnlockEnabled(pcId: String, enabled: Boolean) {
        _state.update { it.withUnlockEnabled(pcId, enabled) }
        saveToggle(pcId, UNLOCK_TOGGLE, enabled) { state, kept -> state.withUnlockEnabled(pcId, kept) }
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
        saveToggle(deviceId, CONTROL_TOGGLE, allowed) { state, kept -> state.withControlAllowed(deviceId, kept) }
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
            try {
                val currentNode = node ?: throw NectarlinkException.Offline()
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
                Log.w(TAG, "the PC didn't get the picture: $e")
                keepUndelivered(pcId, mime, data)
            }
        }
    }

    /** Keeps a picture [pcId] asked for and won't get in the gallery, and says so. */
    fun keepUndelivered(pcId: String, mime: String, data: ByteArray) {
        val name = _state.value.nameOf(pcId).orEmpty()
        scope.launch { app.nectarlink.android.camera.UndeliveredPicture.keep(context, name, mime, data) }
    }

    /** Notifies the requesting PC that a Continuity Camera capture was cancelled (`camera.cancel`). */
    fun cancelCameraCapture(pcId: String, requestId: String, reason: String? = null) {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            runCatching { node?.cancelCameraCapture(pcId, requestId, reason) }
        }
    }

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
        fromApp: Boolean = false,
        showOfflineToast: Boolean = false,
        onOpened: (() -> Unit)? = null,
    ) = transfers.sendFiles(pcId, uris, fromApp, showOfflineToast, onOpened)

    /** Sends a folder the user picked, with everything in it. */
    fun sendFolder(pcId: String, tree: Uri) = transfers.sendFolder(pcId, tree)

    fun acceptTransfer(id: String) = transfers.acceptTransfer(id)

    /**
     * Takes the sent, received, failed and cancelled transfers off Home. Only the list on Home:
     * the files and the Timeline keep them.
     */
    fun clearFinishedTransfers() = transfers.clearFinishedTransfers()

    fun cancelTransfer(id: String) = transfers.cancelTransfer(id)

    /** Copies a finished transfer's files to Downloads again, after that failed. */
    fun saveReceivedAgain(id: String) = transfers.saveAgain(id)

    fun pauseTransfer(id: String) = transfers.pauseTransfer(id)

    fun resumeTransfer(id: String) = transfers.resumeTransfer(id)

    // ---- Send Queue ----

    fun refreshSendQueue() = transfers.refreshSendQueue()

    fun cancelQueueItem(id: String) = transfers.cancelQueueItem(id)

    /** Cancels one file of a queued send of several ([CoreTransfers.cancelQueuedFile]). */
    fun cancelQueuedFile(id: String, index: Int, name: String) = transfers.cancelQueuedFile(id, index, name)

    fun cancelAllQueueItems(peerId: String? = null) = transfers.cancelAllQueueItems(peerId)

    fun retryQueueItem(id: String) = transfers.retryQueueItem(id)

    fun dismissQueueFullNotice() = transfers.dismissQueueFullNotice()

    fun clearFinishedQueueItems(peerId: String? = null) = transfers.clearFinishedQueueItems(peerId)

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
                    // With nothing connected, dial now whatever the wait. Otherwise the
                    // connected ones would be asked again each time.
                    if (currentState.devices.none { it.online }) command { it.dialNow() } else reconnectIfOffline()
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
     * USB tunnel that PC opens next may pair. Returns this phone's device ID with its
     * signature on the two, or null while the core isn't running: the PC asks only a phone
     * that answered it.
     */
    fun answerAdbProbe(pc: String, nonce: String): AdbProbeAnswer? =
        runCatching { node?.answerAdbProbe(pc, nonce) }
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

    /** The user agreed to send to the LocalSend device [id] although it doesn't encrypt: for the next send. */
    fun allowUnencryptedLocalSend(id: String) {
        runCatching { node?.localsendAllowUnencrypted(id) }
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
        val pairedHidden = if (enabled) {
            runCatching { currentNode.localsendPairedHidden().toInt() }.getOrDefault(0)
        } else {
            0
        }
        updateLocalSendMulticast(enabled)
        _state.update {
            it.copy(localsendEnabled = enabled, localsendPeers = peers, localsendPairedHidden = pairedHidden)
        }
    }

    // ---- Clipboard ----

    /** Called when Elevated connects or changes state; checks once for a pre-start clip (#1315). */
    fun onElevatedChanged() = clipboard.trySyncStartupClipboard()

    /**
     * With Elevated running and clipboard sharing on, reads the current clipboard
     * once when the app starts or the helper connects and syncs it like a fresh
     * copy if it is newer than what was last synced (#1315). Without Elevated,
     * nothing happens.
     */
    internal fun trySyncStartupClipboard() = clipboard.trySyncStartupClipboard()

    /**
     * Sends text (and optional HTML) to every connected PC (or to `pcId` when chosen via Direct Share);
     * returns what to tell the user. Waits for the core when the app was just launched.
     */
    suspend fun sendClipboard(text: String, pcId: String? = null, html: String? = null): String =
        clipboard.sendClipboard(text, pcId, html)

    /** Sends what a password manager copied, when the user chose that. Never queued. */
    suspend fun sendClipboardSensitive(text: String, pcId: String? = null): String =
        clipboard.sendClipboardSensitive(text, pcId)

    /** A password manager copied this in the background while Elevated is running. */
    fun onElevatedSensitiveCopied(text: String, timestampMs: Long = 0L) =
        clipboard.onElevatedSensitiveCopied(text, timestampMs)

    /**
     * Automatically sends non-sensitive text copied in the background while Elevated mode is running.
     * Skips clips NectarLink itself wrote from a PC (`PhoneClipboard.isRecentEcho`).
     */
    fun onElevatedClipboardChanged(text: String, html: String?, timestampMs: Long = 0L) =
        clipboard.onElevatedClipboardChanged(text, html, timestampMs)

    /** Automatically sends an image copied on the phone while Elevated is running (#1499). */
    fun onElevatedClipboardImageChanged(event: Elevated.ClipboardImageEvent) =
        clipboard.onElevatedClipboardImageChanged(event)

    /** Sends a copied image to the connected PCs (or to `pcId`, queueing if offline); returns what to tell the user. */
    suspend fun sendClipboardImage(uri: Uri, pcId: String? = null): String = clipboard.sendClipboardImage(uri, pcId)

    /** Sends an already-read clipboard image to the connected PCs (or to `pcId`, queueing if offline). */
    suspend fun sendClipboardImage(image: PhoneClipboard.ImageData, pcId: String? = null): String =
        clipboard.sendClipboardImage(image, pcId)

    fun setClipboardHistoryEnabled(enabled: Boolean) = clipboard.setClipboardHistoryEnabled(enabled)

    fun copyClipboardHistory(id: String) = clipboard.copyClipboardHistory(id)

    fun pinClipboardHistory(id: String, pinned: Boolean) = clipboard.pinClipboardHistory(id, pinned)

    fun deleteClipboardHistory(id: String) = clipboard.deleteClipboardHistory(id)

    fun clearClipboardHistory() = clipboard.clearClipboardHistory()

    suspend fun clipboardHistoryImage(id: String): ByteArray? = clipboard.clipboardHistoryImage(id)

    /** Saves an image clip from history (or Timeline) into `Pictures/Nectarlink` (#1361). */
    suspend fun saveClipboardHistoryImage(
        id: String,
        mime: String? = null,
        timestampSecs: Long? = null,
    ): ClipboardSaver.SavedItem? = clipboard.saveClipboardHistoryImage(id, mime, timestampSecs)

    // ---- Screen and input, phone to PC ----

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
        // PCs whose mouse is a mouse here go back to a finger, which Assist can play ([Elevated.supportsMouse]).
        refreshCapabilities()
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

    // ---- Timeline ----

    suspend fun queryTimelinePage(
        kind: TimelineKind?,
        deviceId: String?,
        search: String?,
        offset: UInt,
        limit: UInt = 100u,
    ): TimelinePage? = timeline.queryPage(kind, deviceId, search, offset, limit)

    // ---- Chat (#698) ----

    /** Changes each time the timeline was read again after a change: what's on it may differ. */
    val timelineRevision: StateFlow<Int> = timeline.revision

    /** Devices whose app turned a note down as unknown, until they connect again. */
    val chatUnsupported: StateFlow<Set<String>> = timeline.chatUnsupported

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
        timeline.chatEntries(deviceId, limit)

    /**
     * Writes a note to [deviceId]: it goes out now, or once the device connects. False (with a
     * message, or the composer saying why) if it couldn't be kept.
     */
    suspend fun sendChat(deviceId: String, text: String): Boolean = timeline.sendChat(deviceId, text)

    /** Changes a note this phone sent [deviceId]; false (with a message) if it couldn't. */
    suspend fun editChat(deviceId: String, noteId: String, text: String): Boolean =
        timeline.editChat(deviceId, noteId, text)

    /** Deletes a note in the chat with [deviceId], here and there. */
    fun deleteChat(deviceId: String, noteId: String) = timeline.deleteChat(deviceId, noteId)

    /** Lets a note that couldn't be sent to [deviceId] wait to go out again. */
    fun retryChat(deviceId: String, noteId: String) = timeline.retryChat(deviceId, noteId)

    fun setTimelineRetentionDays(days: UInt) = timeline.setRetentionDays(days)

    fun deleteTimelineEntry(id: Long) = timeline.deleteEntry(id)

    fun clearTimeline() = timeline.clear()

    /** Clears this phone's copy of the chat with [deviceId] ([CoreTimeline.clearChat]). */
    fun clearChat(deviceId: String) = timeline.clearChat(deviceId)

    // ---- Data retention & Clear everything ----

    fun clearMessageCache() = timeline.clearMessageCache()

    fun clearPhotoThumbnailsCache() = timeline.clearPhotoThumbnailsCache()

    fun clearReceivedFileHistory() = timeline.clearReceivedFileHistory()

    fun clearEverything() = timeline.clearEverything()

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
                            transfers.emitOfflineQueuedNotice(entry.deviceId, pcName)
                        }
                    } catch (e: NectarlinkException) {
                        if (e is NectarlinkException.QueueFull) {
                            transfers.reportQueueFull(e)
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
                                transfers.send(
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
                                transfers.reportQueueFull(e)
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

    /** Whether apps can run in windows of their own on a PC: the Elevated helper's displays, where Android allows them. */
    private fun runsAppWindows(): Boolean =
        Elevated.hasCapability(NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY) &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_ACTIVITIES_ON_SECONDARY_DISPLAYS)

    /** What this phone offers PCs (docs/protocol/capabilities.md). */
    private fun capabilities(notificationAccess: Boolean): List<String> =
        CLIPBOARD_CAPABILITIES +
            // A PC can ask the user to allow something here (perm.ask).
            listOf(app.nectarlink.android.notifications.PermissionAsks.CAPABILITY) +
            // Asks here about a Wi-Fi network a PC shares (#1781).
            listOf(CapabilityIds.WIFI_JOIN) +
            // Play on phone: shows a PC's playback, streamed from the PC.
            listOf(CapabilityIds.MEDIA_WATCH) +
            // Another phone or tablet can ask for this one's screen (#1775); someone here answers each time.
            listOf(CapabilityIds.MIRROR_CAPTURE_PHONE, CapabilityIds.MIRROR_VIEW_PHONE) +
            // Shows a paired phone's or tablet's notifications.
            listOf(CapabilityIds.NOTIFY_SHOW) +
            // Vibrates as a game on the PC asks this phone's Gamepad to (#741).
            listOf(CapabilityIds.INPUT_RUMBLE) +
            // Sends its home-screen wallpaper to a PC that shows it, or says why it can't.
            listOf(app.nectarlink.android.wallpaper.PhoneWallpaper.CAPABILITY) +
            // Phone as microphone: asks for the permission when a PC first wants it.
            (if (context.packageManager.hasSystemFeature(PackageManager.FEATURE_MICROPHONE)) listOf(CapabilityIds.MIC_STREAM) else emptyList()) +
            toggles.capabilities() +
            (if (notificationAccess) NOTIFICATION_CAPABILITIES + MEDIA_CAPABILITIES else emptyList()) +
            // Not in the Play build where it would rest on an app op (StoreCapabilities).
            (if (StoreCapabilities.notifySensitive(notificationAccess, NotificationListener.canReadSensitive(context), BuildConfig.PLAY, Build.VERSION.SDK_INT)) listOf(CapabilityIds.NOTIFY_SENSITIVE) else emptyList()) +
            (if (_state.value.photoAccess) PHOTO_CAPABILITIES else emptyList()) +
            // Without the place photos were taken, a PC's copy isn't whole: it isn't offered the
            // trash then, so its Move (0.1.7 too) stops before it copies anything. Delete still works.
            (if (_state.value.photoAccess && RecentPhotos.readsPlaces(context)) listOf(CapabilityIds.PHOTOS_PLACE) else emptyList()) +
            (if (_state.value.photoAccess && RecentPhotos.canTrash() && RecentPhotos.readsPlaces(context)) listOf(CapabilityIds.PHOTOS_TRASH) else emptyList()) +
            // The Play build moves photos a PC deletes to the trash only after Android asks on
            // the phone (Android 11 and later): the PC says to look there instead of "needs All files access".
            (if (StoreCapabilities.photosDeleteAsk(_state.value.photoAccess && RecentPhotos.readsPlaces(context), BuildConfig.PLAY, Build.VERSION.SDK_INT)) listOf(CapabilityIds.PHOTOS_DELETE_ASK) else emptyList()) +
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
            // An app's voice chat on a PC: the Elevated helper sets up its audio policy (Android 13+).
            (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && Elevated.appCallAudioAvailable) {
                listOf(CapabilityIds.CALL_AUDIO_APP)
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
            // A PC's backup of texts and calls (#755), and of contacts (#1591): read-only, each behind a switch of its own for that PC (off by default).
            // The core refuses requests when not offered, even with a saved GitHub toggle.
            (if (StoreCapabilities.backup()) listOf(BACKUP_CAPABILITY, CapabilityIds.BACKUP_CONTACTS) else emptyList()) +
            PhoneStorage.capabilities(context) +
            // Unlock a Windows or Linux PC with a strong biometric.
            (if (app.nectarlink.android.unlock.UnlockKeys.supported(context)) {
                listOf(CapabilityIds.UNLOCK_KEY, CapabilityIds.UNLOCK_LINUX_KEY)
            } else {
                emptyList()
            }) +
            // Answering a PC's administrator prompts: with a finger, never a face.
            (if (app.nectarlink.android.unlock.FingerCheck.supported(context)) listOf(CapabilityIds.INPUT_SECURE_DESKTOP) else emptyList()) +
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
            // A PC's shortcut that locks the phone without showing its screen (#1633). Assist
            // can lock it from Android 9.
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION) ||
                    (InputService.running && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P)) {
                listOf(CapabilityIds.MIRROR_LOCK)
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
            (if (runsAppWindows()) {
                // Sized by the PC's display scaling: real pixels and the dpi to draw at (#1590).
                listOf(CapabilityIds.MIRROR_VIRTUAL_DISPLAY, CapabilityIds.MIRROR_RESIZE_DPI) +
                    (if (Elevated.supportsAppProfiles) listOf(CapabilityIds.MIRROR_APP_PROFILES) else emptyList()) +
                    // Goes on with what an app has open on the phone, and gives it back.
                    (if (Elevated.supportsAppContinue) listOf(CapabilityIds.MIRROR_APP_CONTINUE) else emptyList()) +
                    // The phone's own desktop (DeX, Android's desktop mode), where it says it has one.
                    (if (Elevated.supportsDesktop(context)) listOf(CapabilityIds.MIRROR_DESKTOP) else emptyList()) +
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
                    // Only through the helper, which removes the main user's app and no copy of it.
                    // The system service's own call doesn't say whose app it removes.
                    Elevated.supportsAppManage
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
            // Sharper icons for the app list, which a PC gets from a phone with either.
            (if (runsAppWindows() || Elevated.supportsAppManage) listOf(CapabilityIds.MIRROR_APPS_ICONS) else emptyList()) +
            // Several of the PC's fingers at once, for key mapping in games (#739).
            (if (Elevated.supportsMultiTouch) listOf(CapabilityIds.MIRROR_TOUCH_MULTI) else emptyList()) +
            // The PC's mouse as a mouse in its mirror and app windows (#1856).
            (if (Elevated.supportsMouse) listOf(CapabilityIds.MIRROR_INPUT_MOUSE) else emptyList()) +
            // What a PC saw until the connection was lost goes on without a question (#1877).
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_SCREEN_MIRROR) || runsAppWindows()) {
                listOf(CapabilityIds.MIRROR_RESUME)
            } else {
                emptyList()
            }) +
            // The PC's mouse over the edge of its screen, with a pointer of the phone's own (#107).
            (if (Elevated.hasCapability(NectarlinkServiceContract.CAP_POINTER_FLOW)) {
                listOf(CapabilityIds.MIRROR_POINTER, CapabilityIds.MIRROR_POINTER_MOTION)
            } else {
                emptyList()
            }) +
            // ...at its bottom edge too, for a PC with this phone above it (#1450).
            (if (Elevated.takesPointerAtAnyEdge) listOf(CapabilityIds.MIRROR_POINTER_EDGES) else emptyList()) +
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
        // here. networkChanged asks the live sessions whether they are still there, with
        // time to wake up while the network is the same, and redials the rest.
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
            whileOpen { node?.networkChanged() }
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

    /** One at a time, so a quick open and close can't land out of order. */
    private val discoveryPace: kotlinx.coroutines.CoroutineDispatcher = Dispatchers.IO.limitedParallelism(1)

    /** Joining, hosting and comparing codes, and accepting pairing while the screen is open. */
    private val pairing: CorePairing = CorePairing(host, discoveryPace)

    /**
     * Pairs with a link that arrived before the core finished starting (the
     * app was launched by opening the link).
     */
    fun joinFromOutside(link: String) = pairing.joinFromOutside(link)

    /** Pairs with the PC whose QR code was scanned. */
    fun joinWithLink(link: String) = pairing.joinWithLink(link)

    /**
     * A pairing link for another phone or tablet to scan (this device hosts the pairing,
     * as a PC does); null if the core can't make one now.
     */
    suspend fun pairingLink(): String? = pairing.pairingLink()

    /** Pairs with a nearby PC that shows its pairing screen. */
    fun pairNearby(peer: String) = pairing.pairNearby(peer)

    fun confirmCode(matches: Boolean) = pairing.confirmCode(matches)

    fun comparePairingAsk() = pairing.compareAsk()

    fun ignorePairingAsk() = pairing.ignoreAsk()

    /**
     * Keeps local discovery working, and accepts pairing, while the pairing
     * screen is open ([CorePairing.setPairingScreenOpen]).
     */
    fun setPairingScreenOpen(open: Boolean) = pairing.setPairingScreenOpen(open)

    fun resetPairing() = pairing.resetPairing()

    /** Starts the last pairing again after it couldn't reach the PC. */
    fun tryPairingAgain() = pairing.tryAgain()

    /** What the last pairing that couldn't reach the PC points at. */
    fun pairingUnreached() = pairing.unreached()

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
        PcUnlockRefusal.TOO_OFTEN -> R.string.pc_unlock_too_often
    }

    /** Locks a PC, or puts it to sleep; says how it went. */
    fun pcPower(id: String, sleep: Boolean, say: (String) -> Unit = { _messages.tryEmit(it) }) {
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
            say(message)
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
    fun pcShutdown(id: String, say: (String) -> Unit = { _messages.tryEmit(it) }) {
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
            say(message)
        }
    }

    /** Asks a supported PC to restart; says how it went. */
    fun pcRestart(id: String, say: (String) -> Unit = { _messages.tryEmit(it) }) {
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
            say(message)
        }
    }

    /** Turns a PC's screens off and leaves the rest running; says how it went. */
    fun pcScreenOff(id: String, say: (String) -> Unit = { _messages.tryEmit(it) }) {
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
            say(message)
        }
    }

    /** Hibernates a PC that can (#355); says how it went. */
    fun pcHibernate(id: String, say: (String) -> Unit = { _messages.tryEmit(it) }) {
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
            say(message)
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
                runCatching { node.dialNow() }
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
                node.dialNow()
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
                    transfers.reportQueueFull(e)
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

    private val pendingMove = PendingMove()

    /** Moves a PC's cursor by `(dx, dy)` logical pixels over QUIC datagrams, coalescing rapid 120Hz touch samples. */
    fun remoteMove(id: String, dx: Float, dy: Float) {
        if (!pendingMove.add(id, dx, dy)) return
        val queued = enqueueRemoteOp { node ->
            val move = pendingMove.take() ?: return@enqueueRemoteOp
            if (move.dx != 0f || move.dy != 0f) {
                runCatching { node.remoteMove(move.pcId, move.dx, move.dy) }
                    .onFailure { InputDrops.failed(move.pcId, InputDrops.CONTROL, it) }
            }
        }
        if (!queued) {
            pendingMove.take()
            InputDrops.note(id, InputDrops.CONTROL, "not_running")
        }
    }

    /** Scrolls on a PC (`dy` > 0 scrolls down, `dx` > 0 scrolls right, in wheel notches). */
    fun remoteScroll(id: String, dx: Float, dy: Float, fast: Boolean = true) {
        val key = "$id $fast"
        val place = waitingScrolls.add(key, dx to dy) ?: return
        val queued = enqueueRemoteOp {
            val (x, y) = place.take()
            runCatching { it.remoteScroll(id, x, y, fast) }.onFailure { e -> InputDrops.failed(id, InputDrops.CONTROL, e) }
        }
        if (!queued) {
            waitingScrolls.settle(key)
            InputDrops.note(id, InputDrops.CONTROL, "not_running")
        }
    }

    /** Scroll steps that wait add up. */
    private val waitingScrolls = WaitingUpdates<Pair<Float, Float>> { a, b -> a.first + b.first to a.second + b.second }

    /** Of the laser's positions that wait, only the last is sent. */
    private val waitingLaser = WaitingUpdates<Pair<Float, Float>>()

    /** Presses, releases or clicks a mouse button (`"left"`, `"right"` or `"middle"`). */
    fun remoteButton(id: String, button: String, action: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        // A release always goes, or the PC's button would stay down.
        remoteCommand(id, onStatus, evenLate = action == "up") { it.remoteButton(id, button, action) }

    /**
     * Types Unicode text on a PC, splitting long strings into 256-byte chunks. A line break is a
     * press of Enter, as in the typing field; a part the PC doesn't take ends it. [evenLate]:
     * also when the PC hung for a while, for a sentence somebody said and still wants.
     */
    fun remoteText(
        id: String,
        text: String,
        evenLate: Boolean = false,
        onStatus: ((RemoteAccess) -> Unit)? = null,
    ) =
        remoteCommand(id, onStatus, typing = true, evenLate = evenLate) { node ->
            typeLines(
                typedOnPc(text),
                type = { line ->
                    for (chunk in app.nectarlink.android.ui.remote.UtteranceJoiner.chunkUtf8(line)) {
                        node.remoteText(id, chunk)
                        inputBacklog.answered()
                    }
                },
                enter = {
                    node.remoteKey(id, "enter", emptyList())
                    inputBacklog.answered()
                },
            )
        }

    /** Presses a named key or shortcut with optional modifiers on a PC. */
    fun remoteKey(id: String, key: String, mods: List<String> = emptyList(), onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(id, onStatus, typing = true) { it.remoteKey(id, key, mods) }

    private val holds = HoldQueue()

    /**
     * Tells a PC that offers `input.hold` ([CapabilityIds.INPUT_HOLD]) everything this phone has
     * down on it now: [keys] by name (`"w"`, `"ctrl"`, `"left"`, at most 8) and [buttons]
     * (`"left"`, `"right"`, `"middle"`). Call it on every change and again every 100 ms while
     * anything is down, then once with nothing: the PC lets go of it all a second after the last
     * call. Never for a PC without the capability; it isn't sent there.
     *
     * [onStatus] can be the PC's answer to the call before: this one isn't waited for, or the
     * pointer would wait too.
     */
    fun remoteHold(
        pcId: String,
        keys: List<String>,
        buttons: List<String>,
        onStatus: ((RemoteAccess) -> Unit)? = null,
    ) {
        val hold = holds.add(pcId, keys, buttons) ?: return
        if (hold.changed) {
            // What's held counts for the scrolls after it, not for those before.
            waitingScrolls.settle()
        }
        val stamp = inputBacklog.stamp()
        val queued = enqueueRemoteOp { node ->
            holds.sending(hold)
            // A release always goes. A press from before the PC hung doesn't.
            if (!hold.isEmpty && inputBacklog.isLate(stamp)) {
                InputDrops.note(pcId, InputDrops.CONTROL, "late")
                return@enqueueRemoteOp
            }
            try {
                node.remoteHold(pcId, hold.keys, hold.buttons)
                onStatus?.invoke(RemoteAccess.Allowed)
            } catch (e: NectarlinkException) {
                InputDrops.failed(pcId, InputDrops.CONTROL, e)
                onStatus?.invoke(
                    when (e) {
                        is NectarlinkException.Denied -> RemoteAccess.Denied
                        is NectarlinkException.Unsupported -> RemoteAccess.Unsupported
                        else -> RemoteAccess.Offline
                    },
                )
            }
        }
        if (!queued) {
            holds.sending(hold)
            InputDrops.note(pcId, InputDrops.CONTROL, "not_running")
        }
    }

    /** Sends a touchpad gesture (`"task_view"`, `"switcher_next"`...) to a PC that offers `input.gestures`. */
    fun remoteGesture(id: String, gesture: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(id, onStatus) { it.remoteGesture(id, gesture) }

    /**
     * Steps the screen magnifier (`"in"`, `"out"` or `"off"`) of a PC that offers
     * `input.magnifier`. [RemoteAccess.Unsupported] when that PC can't zoom right now.
     */
    fun remoteMagnify(id: String, action: String, onStatus: (RemoteAccess) -> Unit) =
        remoteCommand(id, onStatus) { it.remoteMagnify(id, action) }

    /** Sends a presentation slide command (`"next"`, `"previous"`, `"start"`, `"stop"`, `"black"`). */
    fun remoteSlide(id: String, action: String, onStatus: ((RemoteAccess) -> Unit)? = null) =
        remoteCommand(id, onStatus) { it.remoteSlide(id, action) }

    /** Moves or hides the laser pointer on a PC (`x`, `y` in `0..1`). */
    fun remoteLaser(id: String, on: Boolean, x: Float = 0.5f, y: Float = 0.5f) {
        if (!on) {
            waitingLaser.settle(id)
            enqueueRemoteOp { runCatching { it.remoteLaser(id, false, x, y) } }
            return
        }
        val place = waitingLaser.add(id, x to y) ?: return
        val queued = enqueueRemoteOp {
            val (atX, atY) = place.take()
            runCatching { it.remoteLaser(id, true, atX, atY) }
        }
        if (!queued) waitingLaser.settle(id)
    }

    /**
     * What the PC said when the Gamepad plugged its controller in. [OnlyBluetooth] is this phone's
     * own word: the controller's updates don't go over Bluetooth.
     */
    enum class PadAccess { Allowed, Denied, DriverMissing, Failed, Offline, OnlyBluetooth }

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
        val queued = enqueueRemoteOp { node ->
            val (targetId, latest) = pendingPad.getAndSet(null) ?: return@enqueueRemoteOp
            runCatching { sendPad(node, targetId, latest, reliable = false) }
        }
        if (!queued) pendingPad.set(null)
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

    /** Start, stop, keyframes, input and pen for a PC's screen on this phone, on the current run. */
    private val pcMirror: CoreMirror = CoreMirror(
        host,
        opsLock,
        remoteOp = { op -> enqueueRemoteOp(op) },
        captureFailed = _pcMirrorCaptureFailed,
        secureScreen = _pcMirrorSecureScreen,
        clearVideo = { id -> clearPcMirrorVideo(id) },
        backlog = inputBacklog,
        typingLost = { id -> _typingLost.tryEmit(id) },
    )

    /** Windows' administrator prompts of paired PCs, answered here ([AdminPrompts]). */
    internal val promptKeys = app.nectarlink.android.unlock.PromptKeys(context)
    internal val adminPrompts = AdminPrompts(promptKeys, remoteOp = { op -> enqueueRemoteOp(op) })

    /**
     * Asks a paired PC to start streaming its desktop screen to this phone (`mirror.start`,
     * session 0), or with [watch], what that PC player plays, with its sound (Play on phone).
     * With [sound] (Sound on phone), the PC's sound comes with its screen. With [camera], the
     * PC's webcam instead of its screen (`mirror.camera`): view only, without sound.
     * Without [byPerson], a PC that stopped or refused isn't asked again.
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
        byPerson: Boolean = true,
    ): Job? = pcMirror.startPcMirror(id, maxSize, fps, bitrate, watch, display, clearCachedVideo, sound, window, camera, byPerson)

    /** The PC that stopped showing its screen here or refused to ([CoreMirror.held]). */
    internal val pcMirrorHeld: StateFlow<CoreMirror.Held?> get() = pcMirror.held

    /** [pcId] ended this phone's view of it. */
    internal fun pcScreenStopped(pcId: String) = pcMirror.stoppedThere(pcId)

    /** The user of [pcId] said no to this phone, or didn't answer. */
    internal fun pcScreenRefused(pcId: String) = pcMirror.refusedThere(pcId)

    /** Stops an active PC-to-phone screen mirror session (`mirror.stop`, session 0). */
    fun stopPcMirror(id: String) = pcMirror.stopPcMirror(id)

    private fun clearPcMirrorVideo(id: String) {
        if (_pcMirrorConfig.value?.pcId == id) {
            _pcMirrorConfig.value = null
        }
        if (lastPcMirrorKeyframe?.pcId == id) {
            lastPcMirrorKeyframe = null
        }
    }

    /** Requests an immediate IDR keyframe from a paired PC streaming its screen. */
    fun requestPcMirrorKeyframe(id: String) = pcMirror.requestPcMirrorKeyframe(id)

    /** Sends a normalized touch, scroll, key, or text event to a paired PC during reverse mirroring. */
    fun sendPcMirrorInput(id: String, input: app.nectarlink.core.MirrorInputEvent) = pcMirror.sendPcMirrorInput(id, input)

    // ---- Another phone's or tablet's screen here (#1775) ----

    /** What ended a look at another phone's screen: its ID and why. */
    private val _phoneScreenOver = MutableSharedFlow<Pair<String, app.nectarlink.core.PhoneScreenEnd>>(extraBufferCapacity = 8)
    val phoneScreenOver: SharedFlow<Pair<String, app.nectarlink.core.PhoneScreenEnd>> = _phoneScreenOver.asSharedFlow()

    /** The phone shown here that refuses the taps it's sent (its maker's setting is off). */
    private val _phoneScreenTouchBlocked = MutableStateFlow<String?>(null)
    val phoneScreenTouchBlocked: StateFlow<String?> = _phoneScreenTouchBlocked.asStateFlow()

    private val screenAsks = ScreenAsks(scope)

    /**
     * Asks [id], a paired phone or tablet, for its screen. Null once someone is asked there:
     * [phoneScreenOver] says how it ends, and the picture comes as a PC's does ([pcMirrorPackets]).
     * Otherwise why nobody is asked. [wanted]: whether someone here still waits for it. A question
     * that was left before it went out is taken back.
     */
    suspend fun phoneScreenAsk(id: String, maxSize: Int, wanted: () -> Boolean): app.nectarlink.core.PhoneScreenEnd? {
        startJob?.join()
        return screenAsks.ask(wanted, ask = { sendPhoneScreenAsk(id, maxSize) }, leave = { leavePhoneScreen(id) })
    }

    private suspend fun sendPhoneScreenAsk(id: String, maxSize: Int): app.nectarlink.core.PhoneScreenEnd? {
        _phoneScreenTouchBlocked.value = null
        clearPcMirrorVideo(id)
        val node = node ?: return app.nectarlink.core.PhoneScreenEnd.LOST
        return try {
            node.phoneScreenAsk(id, maxSize.toUInt())
        } catch (e: NectarlinkException) {
            Log.w(TAG, "can't ask for the screen", e)
            when (e) {
                is NectarlinkException.Offline, is NectarlinkException.Timeout -> app.nectarlink.core.PhoneScreenEnd.LOST
                else -> app.nectarlink.core.PhoneScreenEnd.CANT_ASK
            }
        }
    }

    /** Stops looking at [id]'s screen, or waiting for it. */
    fun phoneScreenLeave(id: String) = screenAsks.leave { leavePhoneScreen(id) }

    private suspend fun leavePhoneScreen(id: String) {
        runCatching { node?.phoneScreenLeave(id) }
        clearPcMirrorVideo(id)
    }

    /** A finger, a key or text for the phone shown here, in order with everything else sent to it. */
    fun phoneScreenInput(id: String, input: app.nectarlink.core.MirrorInputEvent) = pcMirror.sendPhoneScreenInput(id, input)

    /** Whether [id] takes touches and keys now, and more than one finger. */
    fun phoneTakes(id: String): PhoneTakes = PhoneTakes(
        touch = runCatching { node?.peerOffers(id, CapabilityIds.MIRROR_INPUT) }.getOrNull() == true,
        fingers = runCatching { node?.peerOffers(id, CapabilityIds.MIRROR_TOUCH_MULTI) }.getOrNull() == true,
    )

    data class PhoneTakes(val touch: Boolean, val fingers: Boolean)

    /** Sends stylus [samples] to a PC that offers `mirror.pen`, at once on the calling thread. */
    fun sendPcMirrorPen(id: String, samples: List<app.nectarlink.core.PenSample>) = pcMirror.sendPcMirrorPen(id, samples)

    /** Sends one input in its turn, unless it's late ([InputBacklog]) and not [evenLate]. */
    private fun remoteCommand(
        pcId: String,
        onStatus: ((RemoteAccess) -> Unit)?,
        typing: Boolean = false,
        evenLate: Boolean = false,
        block: suspend (NectarlinkNode) -> Unit,
    ) {
        // A click or a key goes between the scrolls before and after it.
        waitingScrolls.settle()
        val stamp = inputBacklog.stamp()
        val queued = enqueueRemoteOp { node ->
            if (!evenLate && inputBacklog.isLate(stamp)) {
                InputDrops.note(pcId, InputDrops.CONTROL, "late")
                if (typing) _typingLost.tryEmit(pcId)
                return@enqueueRemoteOp
            }
            try {
                block(node)
                onStatus?.invoke(RemoteAccess.Allowed)
            } catch (e: NectarlinkException) {
                InputDrops.failed(pcId, InputDrops.CONTROL, e)
                if (typing) _typingLost.tryEmit(pcId)
                val status = when (e) {
                    is NectarlinkException.Denied -> RemoteAccess.Denied
                    is NectarlinkException.Unsupported -> RemoteAccess.Unsupported
                    else -> RemoteAccess.Offline
                }
                onStatus?.invoke(status)
            }
        }
        if (!queued) InputDrops.note(pcId, InputDrops.CONTROL, "not_running")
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
        val before = _state.value.device(id)?.deckState?.outputDevices?.firstOrNull { it.isDefault }?.id
        triedOutputs.begin(id, before)
        // Shown at once; the PC's next state confirms it.
        _state.update { it.withDefaultOutput(id, output) }
        // Nothing changed there, so the PC sends nothing: put back here.
        fun putBack() {
            triedOutputs.failed(id)?.let { had -> _state.update { it.withDefaultOutput(id, had) } }
        }
        val queued = enqueueRemoteOp { node ->
            try {
                node.setPcAudioOutput(id, output)
                triedOutputs.took(id, output)
            } catch (e: NectarlinkException) {
                putBack()
                val name = _state.value.nameOf(id).orEmpty()
                when (e) {
                    is NectarlinkException.Offline -> Unit
                    is NectarlinkException.Denied ->
                        _messages.tryEmit(context.getString(R.string.remote_denied_title, name))
                    is NectarlinkException.Timeout, is NectarlinkException.Unsupported -> _messages.tryEmit(describe(e))
                    // Windows can refuse it, and an output can be gone by now.
                    else -> _messages.tryEmit(context.getString(R.string.pc_output_switch_failed, name))
                }
            }
        }
        if (!queued) putBack()
    }

    private fun CoreState.withDefaultOutput(id: String, output: String): CoreState {
        val current = device(id)?.deckState ?: return this
        val outputs = current.outputDevices.map {
            if (it.id == PHONE_SPEAKER_OUTPUT) it else it.copy(isDefault = it.id == output)
        }
        return reduce(Event.DeckState(id = id, state = current.copy(outputDevices = outputs)))
    }

    private val _pcOutputs = MutableStateFlow<Map<String, List<app.nectarlink.core.PcOutput>>>(emptyMap())

    /** The outputs of the PCs whose list is open here, each with its own volume, by PC (#1731). */
    val pcOutputs: StateFlow<Map<String, List<app.nectarlink.core.PcOutput>>> = _pcOutputs.asStateFlow()

    /** The PCs whose list of outputs is open here. */
    private val openPcOutputs = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()

    /** The default output and the mutes shown here before the PC took them. */
    private val triedOutputs = TriedValues<String>()
    private val triedMutes = TriedValues<Boolean>()

    /** Of the volumes of an output that wait, only the last is sent. */
    private val waitingOutputVolumes = WaitingUpdates<Int>()

    /**
     * The list of PC [id]'s outputs is open here ([on]), or closed: the PC sends [pcOutputs]
     * only meanwhile. A PC from before it says nothing, and its outputs show without volumes.
     */
    fun watchPcOutputs(id: String, on: Boolean) {
        if (on) {
            openPcOutputs.add(id)
        } else {
            openPcOutputs.remove(id)
            _pcOutputs.update { it - id }
        }
        enqueueRemoteOp { node -> askForPcOutputs(node, id, on) }
    }

    /**
     * PC [id] has a new connection, and knows nothing of what was asked over the one before. When
     * that one was replaced at once, the open list never saw the PC offline and doesn't ask itself.
     */
    private fun followPcOutputsAgain(id: String) {
        if (id !in openPcOutputs) return
        // It can be closed before this has its turn.
        enqueueRemoteOp { node -> if (id in openPcOutputs) askForPcOutputs(node, id, true) }
    }

    private suspend fun askForPcOutputs(node: NectarlinkNode, id: String, on: Boolean) {
        try {
            node.watchPcOutputs(id, on)
        } catch (e: NectarlinkException) {
            Log.d(TAG, "a PC's outputs aren't followed: ${e.javaClass.simpleName}")
        }
    }

    /** Sets the volume (`0..=100`) of [output], one of PC [id]'s [pcOutputs], and of no other (`pc.output.set`). */
    fun setPcOutputVolume(id: String, output: String, volume: Int) {
        val key = "$id $output"
        val place = waitingOutputVolumes.add(key, volume.coerceIn(0, 100)) ?: return
        val queued = enqueueRemoteOp { node ->
            val level = place.take()
            sendPcOutput(id) { node.setPcOutput(id, output, level.toUByte(), null) }
        }
        if (!queued) waitingOutputVolumes.settle(key)
    }

    /** Mutes or unmutes [output], one of PC [id]'s [pcOutputs], and no other. */
    fun setPcOutputMuted(id: String, output: String, muted: Boolean) {
        val key = "$id $output"
        triedMutes.begin(key, _pcOutputs.value[id]?.firstOrNull { it.id == output }?.muted ?: !muted)
        // Shown at once; the PC's next list confirms it.
        showPcOutputMuted(id, output, muted)
        fun putBack() {
            triedMutes.failed(key)?.let { had -> showPcOutputMuted(id, output, had) }
        }
        val queued = enqueueRemoteOp { node ->
            if (sendPcOutput(id) { node.setPcOutput(id, output, null, muted) }) triedMutes.took(key, muted) else putBack()
        }
        if (!queued) putBack()
    }

    private fun showPcOutputMuted(id: String, output: String, muted: Boolean) = _pcOutputs.update { all ->
        val outputs = all[id] ?: return@update all
        all + (id to outputs.map { if (it.id == output) it.copy(muted = muted) else it })
    }

    /** Runs [send], and says why when the PC didn't take it. */
    private suspend fun sendPcOutput(id: String, send: suspend () -> Unit): Boolean = try {
        send()
        true
    } catch (e: NectarlinkException) {
        if (e is NectarlinkException.Denied) {
            _messages.tryEmit(context.getString(R.string.remote_denied_title, _state.value.nameOf(id).orEmpty()))
        } else if (e !is NectarlinkException.Offline) {
            _messages.tryEmit(describe(e))
        }
        false
    }

    private val backlights = PcBacklightLists()

    /**
     * The screens whose brightness a PC can set, by PC: as it last said while [watchPcBacklights]
     * was on, until it goes. No list yet is another thing than an empty one.
     */
    val pcBacklights: StateFlow<Map<String, List<app.nectarlink.core.PcBacklight>>> = backlights.lists

    /** Of the levels of a screen that wait, only the last is sent. */
    private val waitingBrightness = WaitingUpdates<Int>()

    /**
     * One place here shows PC [id]'s screens ([on]), or doesn't any more: the PC looks for changes
     * and tells them only while one does. Each call with true is followed by one with false.
     */
    fun watchPcBacklights(id: String, on: Boolean) {
        val changed = if (on) backlights.open(id) else backlights.close(id)
        if (changed) enqueueRemoteOp { node -> askForPcBacklights(node, id, on) }
    }

    /** PC [id] has a new connection, and knows nothing of what was asked over the one before. */
    private fun followPcBacklightsAgain(id: String) {
        if (!backlights.isOpen(id)) return
        // It can be closed before this has its turn.
        enqueueRemoteOp { node -> if (backlights.isOpen(id)) askForPcBacklights(node, id, true) }
    }

    private suspend fun askForPcBacklights(node: NectarlinkNode, id: String, on: Boolean) {
        try {
            node.watchPcBacklights(id, on)
        } catch (e: NectarlinkException) {
            Log.d(TAG, "a PC's brightness isn't followed: ${e.javaClass.simpleName}")
            // It won't tell of changes, so what it said before can be wrong.
            if (on) backlights.forget(id)
        }
    }

    /** Sets the brightness (`0..=100`) of [display], one of PC [id]'s [pcBacklights] (`pc.backlight.set`). */
    fun setPcBrightness(id: String, display: String, brightness: Int) {
        val key = "$id $display"
        val place = waitingBrightness.add(key, brightness.coerceIn(0, 100)) ?: return
        val queued = enqueueRemoteOp { node ->
            val level = place.take()
            sendPcOutput(id) { node.setPcBacklight(id, display, level.toUByte()) }
        }
        if (!queued) waitingBrightness.settle(key)
    }

    // ---- Phone storage (File Explorer on PC) ----

    /**
     * Measures the phone's screen again when it changes (a foldable opens or closes) and tells
     * the PCs when its shape isn't what [first], the details the core started with, said.
     */
    private suspend fun tellScreenChanges(node: NectarlinkNode, first: DeviceInfo) {
        var told = first.screen
        callbackFlow {
            val callbacks = object : ComponentCallbacks {
                override fun onConfigurationChanged(newConfig: Configuration) {
                    trySend(Unit)
                }

                @Deprecated("Deprecated in Java")
                override fun onLowMemory() = Unit
            }
            context.registerComponentCallbacks(callbacks)
            awaitClose { context.unregisterComponentCallbacks(callbacks) }
        }.collectLatest {
            // The screen may still be turning.
            delay(SCREEN_SETTLE_MS)
            val screen = measureScreenShape(context) ?: return@collectLatest
            if (told?.let { sameScreen(it, screen) } == true) return@collectLatest
            runCatching {
                // Opened or closed, it's the same device to the PCs, of the same kind.
                node.updateDeviceInfo(
                    deviceInfo(context, _state.value.activeMediaColor).copy(kind = first.kind, screen = screen),
                )
            }.onSuccess { told = screen }
                .onFailure { Log.w(TAG, "can't send the new screen shape", it) }
        }
    }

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
        // Disconnected here: what that PC saw doesn't come back by itself with the next connection.
        if (!on) app.nectarlink.android.mirror.ShareStops.stopAll(pcId)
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
        val saved = saveToggle(pcId, PhoneStorage.TOGGLE_NAME, enabled) { state, kept -> state.withStorageEnabled(pcId, kept) }
        scope.launch(Dispatchers.IO) {
            saved.join()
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

    /** Saves received files in the folder [tree] from now on (#1773), or (`null`) in Download/Nectarlink. */
    fun setReceiveFolder(tree: Uri?) {
        app.nectarlink.android.files.ReceiveDestination.choose(context, tree)
        refreshReceiveFolder()
    }

    /**
     * Tells the core where received files go now. Transfers under way keep the
     * folder they started with.
     */
    private fun refreshReceiveFolder() {
        scope.launch(Dispatchers.IO) {
            startJob?.join()
            receiveFolderMutex.withLock {
                val into = ReceivedFiles.receiveInto(context)
                runCatching { node?.setDownloadsDir(into.absolutePath, picked = ReceivedFiles.isPicked(context, into)) }
                    .onFailure { Log.i(TAG, "can't change the folder for received files: ${it.javaClass.name}") }
            }
        }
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

    /**
     * Gets `remotePath` from a paired PC (`storage.read`) into Downloads, as a transfer like
     * any other: on Home's Transfers card and in a notification, with Cancel. [onStarted]
     * hears on the main thread whether it's on its way.
     */
    fun downloadPcFile(deviceId: String, remotePath: String, onStarted: (Boolean) -> Unit) =
        transfers.fetchFromPc(deviceId, remotePath, onStarted)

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
        app.nectarlink.android.ui.remote.pages.PagesStore.forget(context, id)
        command { it.unpair(id) }
    }

    /** Takes [deviceId]'s clipboard on this phone, or not (on by default, #453). */
    fun setClipboardAccepted(deviceId: String, on: Boolean) = setDeviceAccess(deviceId, CLIPBOARD_RECEIVE_TOGGLE, on)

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

    /**
     * [pcId] wants to type here without the phone's screen, and this phone asks first: the PC
     * says so. One from before that notice only knows a stop, which it gets where nothing else
     * is on, or asked for, that it would end too.
     */
    private fun keyboardAsksFirst(pcId: String) {
        setKeyboardFromPc(pcId, false)
        val stop = !usesScreenSession(pcId) && !MirrorRequests.waitsForScreen(pcId)
        scope.launch(Dispatchers.IO) {
            runCatching { node?.mirrorAsksFirst(pcId, 0u) }
            if (stop) runCatching { node?.mirrorStop(pcId, 0u) }
        }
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
                whileOpen { block(node) }
            } catch (e: NectarlinkException.QueueFull) {
                transfers.reportQueueFull(e)
            } catch (e: NectarlinkException) {
                _messages.tryEmit(describe(e))
            }
        }
    }

    /** A message in the app, or over whatever is on screen while the app isn't. */
    private fun sayAnywhere(text: String) {
        if (ConnectionService.isProcessInForeground()) {
            _messages.tryEmit(text)
        } else {
            android.os.Handler(android.os.Looper.getMainLooper()).post {
                runCatching { android.widget.Toast.makeText(context, text, android.widget.Toast.LENGTH_LONG).show() }
            }
        }
    }

    private fun describe(e: NectarlinkException): String = when (e) {
        is NectarlinkException.Offline -> context.getString(R.string.error_not_connected)
        is NectarlinkException.NotPaired -> context.getString(R.string.error_not_paired)
        is NectarlinkException.Timeout -> context.getString(R.string.error_timed_out)
        is NectarlinkException.Unsupported -> context.getString(R.string.error_unsupported)
        is NectarlinkException.QueueFull -> app.nectarlink.android.files.QueueFullMessages.format(context, e)
        is NectarlinkException.NoSpace -> context.getString(R.string.error_no_space)
        is NectarlinkException.Unencrypted -> context.getString(R.string.error_unencrypted)
        else -> context.getString(R.string.error_generic)
    }

    enum class RemoteAccess { Allowed, Denied, Offline, Unsupported }

    private companion object {
        /** The core's per-device switch for opening the links a device sends (`links`). */
        const val LINKS_TOGGLE = NewPcSwitches.LINKS

        /** Offered while "Wake when PC is nearby" is set up (`nectarlink_core::beacon::WAKE`). */
        const val BEACON_WAKE = CapabilityIds.BEACON_WAKE

        /** How long setting up "Wake when PC is nearby" asks for the beacon: long enough for Android's search. */
        const val BEACON_SETUP_MS = 3 * 60_000L
        const val TAG = "Nectarlink"
        /** Longest name a device gives itself (the core keeps 64). */
        const val OWN_NAME_MAX = 64
        /** How long a PC may be away before its running tasks come off this phone. */
        const val TASKS_AWAY_MS = 30 * 60_000L
        /** How often, at most, waking the screen checks the connections. */
        const val RECONNECT_CHECK_EVERY_MS = 30_000L
        /** How long after the screen changed it is measured again. */
        const val SCREEN_SETTLE_MS = 1_000L
        /** What a device that takes notes offers (`chat.messages` in the protocol). */
        const val CHAT_CAPABILITY = CapabilityIds.CHAT_MESSAGES
        /** What a PC that plays the phone's sound sent as Opus offers (#1043). */
        const val MIRROR_AUDIO_OPUS = CapabilityIds.MIRROR_AUDIO_OPUS
        /** Offered while notification access is granted (docs/protocol/capabilities.md). */
        val NOTIFICATION_CAPABILITIES = listOf(CapabilityIds.NOTIFY_MIRROR, CapabilityIds.NOTIFY_REPLY, CapabilityIds.NOTIFY_LIVE)
        /** Sharing this phone's players, which also needs notification access. */
        val MEDIA_CAPABILITIES = listOf(CapabilityIds.MEDIA_CONTROL)
        /** The per-PC toggle for unlocking it with this phone (ADR 0009). */
        const val UNLOCK_TOGGLE = "unlock"
        /** The core's per-device remote input switch (`remote_input`). */
        const val CONTROL_TOGGLE = "remote_input"
        /** The per-PC switch for a backup of texts and calls on that PC (#755, off by default). */
        const val BACKUP_TOGGLE = "backup"
        /** The per-PC switch for a backup of contacts on that PC (#1591, off by default). */
        const val CONTACTS_BACKUP_TOGGLE = "contacts_backup"
        const val COPIED_PASSWORD_MS = 60_000L
        /** Offered so a PC can back up texts and calls once it's allowed (docs/protocol/backup.md). */
        const val BACKUP_CAPABILITY = CapabilityIds.BACKUP_READ

        /** Accepting the PC's clipboard, and sending this one when asked. */
        val CLIPBOARD_CAPABILITIES = listOf(CapabilityIds.CLIP_WRITE, CapabilityIds.CLIP_SHARE, CapabilityIds.MIRROR_CAPTURE, CapabilityIds.MIRROR_VIEW)
        /** With access to the phone's photos. */
        val PHOTO_CAPABILITIES = listOf(CapabilityIds.PHOTOS_READ, CapabilityIds.PHOTOS_STREAM, CapabilityIds.PHOTOS_TRASH_CHECK)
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
