// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.text.format.DateUtils
import android.util.Log
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.IntentCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.elevated.AppDisplay
import app.nectarlink.android.elevated.ElevatedDisplayStream
import app.nectarlink.android.service.ForegroundServiceStart
import app.nectarlink.core.MirrorEndReason
import app.nectarlink.core.MirrorStream
import app.nectarlink.services.client.NectarlinkServiceContract
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

@androidx.compose.runtime.Immutable
data class MirrorSession(
    val active: Boolean = false,
    val pcId: String? = null,
    val audio: Boolean = false,
    val stayAwake: Boolean = false,
    val screenOff: Boolean = false,
    /** Only the sound is shared, no picture. */
    val soundOnly: Boolean = false,
)

/**
 * Shares the screen with one PC while the user agreed: holds the screen
 * capture (Android wants a foreground service for it, with its own
 * notification and a Stop button) and runs the encoder.
 */
class MirrorService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val main = Handler(Looper.getMainLooper())
    private var projection: MediaProjection? = null
    private var encoder: ScreenEncoder? = null
    @Volatile private var elevatedSocket: ElevatedDisplayStream? = null
    /** Opening the helper's screen stream (off the main thread), before [elevatedSocket] is set. */
    @Volatile private var elevatedStarting = false
    /** When this session started sharing (elapsed realtime). */
    @Volatile private var startedAtMs = 0L
    /**
     * The picture's stream to the PC, kept open while the helper behind it went with the cable
     * ([CableReturn]). [stops] are those until then.
     */
    private class Kept(val stream: MirrorStream, val request: MirrorRequest, val stops: Int) {
        /** What the next helper is asked for now, through [startElevated] as every start. */
        var next: MirrorRequest? = null

        /** Whether the PC gets the sound too. It waits on its own, and may give up just before the picture does. */
        @Volatile var sound = false

        /** Android's own capture is on its way to take over. */
        @Volatile var androidTakesOver = false
    }

    @Volatile private var kept: Kept? = null
    /** Why this session was stopped, once it was: the first reason given (#1113). */
    @Volatile private var stoppedFor: MirrorEndReason? = null
    private var elevatedDisplayListener: android.hardware.display.DisplayManager.DisplayListener? = null
    private var resizeChannel: Channel<Triple<Int, Int, Int>>? = null
    private var resizeJob: Job? = null
    @Volatile private var sound: SoundCapture? = null
    private val soundStarts = SoundStarts()
    /** One sound stream opens at a time, so the one the PC keeps, its newest, is the one that's wanted. */
    private val soundOpening = Mutex()
    private var audioDeviceCallback: AudioDeviceCallback? = null
    @Volatile private var pcId: String? = null
    private var stayAwake: Boolean = false
    @Volatile private var screenOff: Boolean = false
    private var soundOnly: Boolean = false
    /** The stops until this session began ([ShareStops]). */
    private var stopsBefore = 0
    /** Which of its PC's mirrorings this is ([endedBy]). */
    @Volatile private var run: ULong? = null
    /** With [soundOnly]: go without the sound rather than ask for it (#1061). */
    private var noPrompt: Boolean = false
    /**
     * This mirror's screen turned off ahead of its stream ([StreamPower]),
     * until [applyPower] holds it, or the mirror stops. Its own, so a stop on
     * any path puts the screen back on, and another mirror's never does (#1424).
     */
    private val aheadPower = "${StreamPower.SCREEN}-ahead-${System.identityHashCode(this)}"

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val requiresForeground = intent?.getBooleanExtra(ForegroundServiceStart.EXTRA_FOREGROUND_START, false) == true
        if (intent?.action == ACTION_STOP) {
            if (requiresForeground && current == null) {
                createChannel(this)
                val type = fallbackForegroundType(Build.VERSION.SDK_INT)
                runCatching { ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(""), type) }
            }
            stopSharing(MirrorEndReason.STOPPED_HERE)
            return START_NOT_STICKY
        }
        val pc = intent?.getStringExtra(EXTRA_PC)
        val isElevated = intent?.getBooleanExtra(EXTRA_ELEVATED, false) == true
        val consent = intent?.let { IntentCompat.getParcelableExtra(it, EXTRA_CONSENT, Intent::class.java) }
        // Stop was tapped while this start was on its way.
        val stopped = pc != null && ShareStops.count(pc, ScreenYes.Sight.SCREEN).let { intent.getIntExtra(EXTRA_STOPS, it) != it }
        if (pc == null || stopped || (!isElevated && consent == null) || projection != null || elevatedSocket != null || elevatedStarting) {
            if (projection == null && elevatedSocket == null && !elevatedStarting) {
                createChannel(this)
                val type = fallbackForegroundType(Build.VERSION.SDK_INT)
                runCatching { ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(""), type) }
                stopSharing()
                if (pc != null && stopped) stoppedBefore(this, pc, soundOnly = intent.getBooleanExtra(EXTRA_SOUND_ONLY, false))
            }
            return START_NOT_STICKY
        }
        val core = (application as NectarlinkApplication).core
        val name = core.state.value.nameOf(pc).orEmpty()
        createChannel(this)
        val maxSize = intent.getIntExtra(EXTRA_MAX_SIZE, 1920)
        val fps = intent.getIntExtra(EXTRA_FPS, 60)
        val bitrate = intent.getIntExtra(EXTRA_BITRATE, 8_000_000)
        val audio = intent.getBooleanExtra(EXTRA_AUDIO, false)
        stayAwake = intent.getBooleanExtra(EXTRA_STAY_AWAKE, false)
        screenOff = intent.getBooleanExtra(EXTRA_SCREEN_OFF, false)
        soundOnly = intent.getBooleanExtra(EXTRA_SOUND_ONLY, false)
        noPrompt = soundOnly && intent.getBooleanExtra(EXTRA_NO_PROMPT, false)
        val run = MirrorRequest.runOf(intent)
        this.run = run

        stopsBefore = intent.getIntExtra(EXTRA_STOPS, ShareStops.count(pc, ScreenYes.Sight.SCREEN))

        if (isElevated) {
            val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0
            val startedFg = runCatching {
                ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(name), type)
            }.onFailure {
                Log.w(TAG, "can't enter mirror foreground service", it)
            }.isSuccess
            if (!startedFg) {
                stopSharing()
                return START_NOT_STICKY
            }
            pcId = pc
            current = this
            startedAtMs = SystemClock.elapsedRealtime()
            stoppedFor = null
            _session.value = MirrorSession(
                active = true,
                pcId = pc,
                audio = audio,
                stayAwake = stayAwake,
                screenOff = screenOff,
                soundOnly = soundOnly,
            )
            if (!soundOnly) PcInput.sharingStarted(this, pc)
            val soundStart = if (audio || soundOnly) soundStarts.restart() else null
            if (soundOnly) {
                scope.launch { startSound(core, pc, soundStart) }
                return START_NOT_STICKY
            }
            val fallbackRequest = MirrorRequest(
                pc, maxSize, fps, bitrate, audio, stayAwake, screenOff,
                noPrompt = intent.getBooleanExtra(EXTRA_NO_PROMPT, false),
                run = run,
            )
            elevatedStarting = true
            startElevatedStream(core, pc, name, fallbackRequest, soundStart)
            return START_NOT_STICKY
        }

        val forSound = soundOnly
        // The screen capture needs the service in the foreground first.
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION else 0
        val startedFg = runCatching {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(name), type)
        }.onFailure {
            Log.w(TAG, "can't enter mirror foreground service", it)
        }.isSuccess
        if (!startedFg) {
            // Promote with connectedDevice before stopSharing() so a refused or stale
            // mediaProjection start does not become ForegroundServiceDidNotStartInTimeException.
            runCatching {
                ServiceCompat.startForeground(
                    this,
                    NOTIFICATION_ID,
                    notification(""),
                    fallbackForegroundType(Build.VERSION.SDK_INT),
                )
            }
            stopSharing()
            startFailed(this, pc, forSound)
            return START_NOT_STICKY
        }
        val manager = getSystemService(MediaProjectionManager::class.java)
        val granted = runCatching {
            manager.getMediaProjection(intent.getIntExtra(EXTRA_RESULT, 0), consent!!)
        }.getOrNull()
        if (granted == null) {
            Log.w(TAG, "no screen capture")
            stopSharing()
            startFailed(this, pc, forSound)
            return START_NOT_STICKY
        }
        projection = granted
        // Takes over from the helper, in the same stream. The helper's sound doesn't come back then.
        val back = kept
        kept = null
        if (back != null) {
            val waiting = sound
            sound = null
            waiting?.stop()
        }
        pcId = pc
        current = this
        startedAtMs = SystemClock.elapsedRealtime()
        stoppedFor = null
        _session.value = MirrorSession(
            active = true,
            pcId = pc,
            audio = audio,
            stayAwake = stayAwake,
            screenOff = screenOff,
            soundOnly = soundOnly,
        )
        if (!soundOnly) PcInput.sharingStarted(this, pc)
        granted.registerCallback(object : MediaProjection.Callback() {
            // The user stopped it (from the status bar, or by locking).
            override fun onStop() = main.post { stopSharing(MirrorEndReason.CAPTURE_ENDED) }.let {}
        }, main)
        val soundStart = if (audio || soundOnly) soundStarts.restart() else null
        if (soundOnly) {
            scope.launch { startSound(core, pc, soundStart) }
            return START_NOT_STICKY
        }
        scope.launch {
            val stream = back?.stream ?: runCatching { core.mirrorOpen(pc, 0u, run) }.getOrElse {
                Log.w(TAG, "can't stream to the PC", it)
                main.post { stopSharing() }
                return@launch
            }
            val preferredCodec = core.mirrorCodecs(pc).firstOrNull() ?: "h264"
            main.post {
                val running = projection
                // Stopped meanwhile, and perhaps started anew.
                if (running == null || running !== granted) {
                    stream.end()
                    return@post
                }
                encoder = ScreenEncoder(this@MirrorService, running, stream, maxSize, fps, bitrate, preferredCodec, onSent = { pictureSent(pc) }) {
                    main.post { stopSharing() }
                }.also { it.start() }
                applyPower()
            }
            startSound(core, pc, soundStart)
        }
        return START_NOT_STICKY
    }

    private fun startElevatedStream(
        core: app.nectarlink.android.core.Core,
        pc: String,
        pcName: String,
        request: MirrorRequest,
        soundStart: Long?,
        /** This goes on in that stream, after its helper went with the cable. */
        back: Kept? = null,
    ) = scope.launch {
        // Turned off below for a mirror that then never started, however it
        // ended: back on unless another stream still wants it off (#1424).
        var handedOver = false
        var acquiredSocket: ElevatedDisplayStream? = null
        try {
            // The helper's socket: off the main thread, where Android refuses
            // network calls (and the phone then asked for screen-capture consent).
            val (initW, initH, initDpi) = ScreenEncoder.computeScreenSize(this@MirrorService, request.maxSize)
            // With the screen off (phone in a pocket) there's nothing to show yet. One that goes on
            // leaves the phone as its user has it now.
            if (back == null) app.nectarlink.android.elevated.Elevated.wakeScreen()
            // Straight off when it's meant to stay off, so it barely lights up.
            if (request.screenOff) {
                StreamPower.set(this@MirrorService, aheadPower, streaming = true, stayAwake = true, screenOff = true)
            }
            val preferredCodec = core.mirrorCodecs(pc).firstOrNull() ?: "h264"
            val codec = ScreenEncoder.selectCodec(preferredCodec)
            val cableHelper = CableReturn.cableHelper()
            val socket = app.nectarlink.android.elevated.Elevated.openScreen(
                initW,
                initH,
                initDpi,
                request.bitrate,
                request.fps,
                codec,
            )
            acquiredSocket = socket
            // Hand off on the main thread so a concurrent stopSharing() cannot interleave
            // between checking session ownership and installing elevatedSocket / watchDisplay.
            val accepted = withContext(Dispatchers.Main.immediate) {
                elevatedStarting = false
                if (pcId != pc || current !== this@MirrorService || stoppedFor != null || kept !== back) {
                    false
                } else if (socket == null) {
                    // One that only goes on asks nobody.
                    val asks = pendingElevated == null && back == null
                    stopSharing()
                    if (asks) askInstead(request, pcName)
                    false
                } else {
                    elevatedSocket = socket
                    kept = null
                    handedOver = true
                    watchDisplay(socket, request, initW, initH)
                    true
                }
            }
            if (!accepted) {
                return@launch
            }
            streamElevated(core, pc, pcName, request, socket!!, soundStart, cableHelper, back)
        } finally {
            if (!handedOver) {
                runCatching { acquiredSocket?.close() }
                StreamPower.set(this@MirrorService, aheadPower, streaming = false)
            }
        }
    }

    /** The helper couldn't share the screen: Android's own way asks, but not for a PC that came back by itself. */
    private fun askInstead(request: MirrorRequest, pcName: String) {
        if (request.noPrompt) {
            MirrorConsentActivity.onRefused(this, request.pcId)
        } else {
            MirrorRequests.show(this, request, pcName)
        }
    }

    /** Resizes the helper's picture when the phone's screen turns. */
    private fun watchDisplay(socket: ElevatedDisplayStream, request: MirrorRequest, initW: Int, initH: Int) {
        if (elevatedSocket !== socket) return
        var curW = initW
        var curH = initH
        resizeJob?.cancel()
        resizeChannel?.close()
        val pendingResizes = Channel<Triple<Int, Int, Int>>(Channel.CONFLATED)
        resizeChannel = pendingResizes
        resizeJob = scope.launch {
            for ((nw, nh, ndpi) in pendingResizes) {
                if (elevatedSocket !== socket) break
                socket.resize(nw, nh, ndpi)
            }
        }
        val displays = getSystemService(android.hardware.display.DisplayManager::class.java)
        val listener = object : android.hardware.display.DisplayManager.DisplayListener {
            override fun onDisplayChanged(displayId: Int) {
                if (displayId != android.view.Display.DEFAULT_DISPLAY) return
                val (nw, nh, ndpi) = ScreenEncoder.computeScreenSize(this@MirrorService, request.maxSize)
                if (nw != curW || nh != curH) {
                    curW = nw
                    curH = nh
                    if (elevatedSocket === socket) {
                        pendingResizes.trySend(Triple(nw, nh, ndpi))
                    }
                }
            }
            override fun onDisplayAdded(displayId: Int) {}
            override fun onDisplayRemoved(displayId: Int) {}
        }
        elevatedDisplayListener = listener
        displays?.registerDisplayListener(listener, main)
        applyPower()
        // The mirror's own power holds the screen now.
        StreamPower.set(this, aheadPower, streaming = false)
    }

    private fun unwatchDisplay() {
        elevatedDisplayListener?.let {
            getSystemService(android.hardware.display.DisplayManager::class.java)?.unregisterDisplayListener(it)
        }
        elevatedDisplayListener = null
        resizeJob?.cancel()
        resizeJob = null
        resizeChannel?.close()
        resizeChannel = null
    }

    /** The helper's packets to the PC, until either side ends; asks for consent if none came. */
    private suspend fun streamElevated(
        core: app.nectarlink.android.core.Core,
        pc: String,
        pcName: String,
        request: MirrorRequest,
        socket: ElevatedDisplayStream,
        soundStart: Long?,
        cableHelper: Long?,
        back: Kept?,
    ) {
        val stream = back?.stream ?: runCatching { core.mirrorOpen(pc, 0u, request.run) }.getOrElse {
            Log.w(TAG, "can't stream to the PC", it)
            main.post {
                if (elevatedSocket === socket && pcId == pc && current === this@MirrorService) stopSharing()
            }
            return
        }
        startSound(core, pc, soundStart)
        // One that goes on had its pictures: it never asks Android's question if this doesn't work.
        var gotConfig = back != null
        // What ended the helper's stream, when it ended by itself.
        var seen: MirrorEndReason? = null
        var streamClosed = false
        var waiting: Kept? = null
        try {
            val input = java.io.DataInputStream(socket.inputStream.buffered(1 shl 16))
            while (elevatedSocket === socket) {
                val length = input.readInt()
                if (length < 9 || length > 16 * 1024 * 1024) throw BadHelperPacket("packet length")
                val kind = input.readUnsignedByte()
                val time = input.readLong().toULong()
                val data = ByteArray(length - 9).also { input.readFully(it) }
                val result = when (kind) {
                    AppDisplay.KIND_CONFIG -> {
                        if (data.size != 16) throw BadHelperPacket("Invalid screen configuration length")
                        val fields = java.nio.ByteBuffer.wrap(data)
                        val (w, h) = fields.int to fields.int
                        fields.int // display id
                        val activeCodec = when (fields.int) {
                            AppDisplay.CODEC_ID_H264 -> "h264"
                            AppDisplay.CODEC_ID_H265 -> "h265"
                            AppDisplay.CODEC_ID_AV1 -> "av1"
                            else -> throw BadHelperPacket("Unsupported screen codec")
                        }
                        gotConfig = true
                        stream.send(
                            app.nectarlink.core.VideoPacketKind.CONFIG,
                            0u,
                            app.nectarlink.core.mirrorConfigCodec(activeCodec, w.toUInt(), h.toUInt(), 0u),
                        )
                    }
                    AppDisplay.KIND_KEYFRAME ->
                        stream.send(app.nectarlink.core.VideoPacketKind.KEYFRAME, time, data)
                    else ->
                        stream.send(app.nectarlink.core.VideoPacketKind.FRAME, time, data)
                }
                when (result) {
                    app.nectarlink.core.MirrorSendResult.CLOSED -> {
                        // The stream to the PC ended first; the core logged why.
                        streamClosed = true
                        break
                    }
                    app.nectarlink.core.MirrorSendResult.NEED_KEYFRAME,
                    app.nectarlink.core.MirrorSendResult.DROPPED -> requestElevatedKeyframe()
                    app.nectarlink.core.MirrorSendResult.QUEUED -> {
                        StreamPower.used(this@MirrorService)
                        if (kind != AppDisplay.KIND_CONFIG) pictureSent(pc)
                    }
                }
            }
        } catch (_: java.io.EOFException) {
            seen = MirrorEndReason.CAPTURE_ENDED
            if (gotConfig && cableHelper != null) waiting = keepStream(pc, request, socket, stream)
        } catch (e: BadHelperPacket) {
            Log.w(TAG, "the Elevated helper sent a bad screen packet: ${e.message}")
            seen = MirrorEndReason.BAD_PACKET
        } catch (e: java.io.IOException) {
            Log.d(TAG, "Elevated screen mirror ended", e)
            seen = MirrorEndReason.CAPTURE_FAILED
            if (gotConfig && cableHelper != null) waiting = keepStream(pc, request, socket, stream)
        } finally {
            if (waiting == null) endElevated(pc, pcName, request, socket, stream, gotConfig, seen, streamClosed)
        }
        waiting?.let { awaitReturn(pc, pcName, it, cableHelper!!) }
    }

    /** The helper's stream is over, and so is the mirroring, unless Android is asked instead. */
    private fun endElevated(
        pc: String,
        pcName: String,
        request: MirrorRequest,
        socket: ElevatedDisplayStream,
        stream: MirrorStream,
        gotConfig: Boolean,
        seen: MirrorEndReason?,
        streamClosed: Boolean,
    ) {
        val closedHere = elevatedSocket !== socket || stoppedFor != null
        val reason = elevatedEndReason(closedHere = closedHere, stoppedFor = stoppedFor, seen = seen)
        Log.i(TAG, "Elevated screen mirror ended: ${if (streamClosed) "the stream to the PC closed" else reason.name}")
        stream.endBecause(reason)
        val fallbackCandidate = shouldFallbackToConsent(
            closedHere = closedHere,
            gotConfig = gotConfig,
            streamClosed = streamClosed,
            samePc = pcId == pc,
        )
        if (!closedHere) {
            main.post {
                if (elevatedSocket !== socket || pcId != pc || current !== this@MirrorService) return@post
                val fallback = fallbackCandidate && shouldFallbackToConsent(
                    closedHere = stoppedFor != null,
                    gotConfig = gotConfig,
                    streamClosed = streamClosed,
                    samePc = pcId == pc,
                    hasPendingReplacement = pendingElevated != null,
                )
                stopSharing()
                if (fallback) askInstead(request, pcName)
            }
        }
    }

    /** Keeps [stream] open for another capture, with the session as it is; null when it was stopped or replaced. */
    private suspend fun keepStream(
        pc: String,
        request: MirrorRequest,
        socket: ElevatedDisplayStream,
        stream: MirrorStream,
    ): Kept? = withContext(Dispatchers.Main) {
        if (elevatedSocket !== socket || pcId != pc || current !== this@MirrorService || stoppedFor != null) return@withContext null
        val waiting = Kept(stream, request, ShareStops.count(pc, ScreenYes.Sight.SCREEN))
        waiting.sound = sound != null
        kept = waiting
        elevatedSocket = null
        runCatching { socket.close() }
        unwatchDisplay()
        waiting
    }

    /**
     * The helper of [waiting] went with the cable: the picture goes on through the next one, or
     * through Android's own capture where that asks nobody. Otherwise the mirroring ends.
     */
    private suspend fun awaitReturn(
        pc: String,
        pcName: String,
        waiting: Kept,
        cableHelper: Long,
    ) {
        val wanted = { kept === waiting && CableReturn.allowed(this, pc, ScreenYes.Sight.SCREEN, waiting.stops) }
        val runs = CableReturn.comesBack(cableHelper, NectarlinkServiceContract.CAP_SCREEN_MIRROR, wanted)
        withContext(Dispatchers.Main) {
            if (kept !== waiting) return@withContext
            // The PC may have changed these since it asked.
            val request = waiting.request.copy(audio = sound != null, stayAwake = stayAwake, screenOff = screenOff)
            if (runs) {
                waiting.next = request
                if (startElevated(this@MirrorService, request, waiting.stops)) return@withContext
            }
            waiting.androidTakesOver = !runs && wanted() && MirrorRequests.sharesUnasked(this@MirrorService)
            if (waiting.androidTakesOver && MirrorRequests.shareUnasked(this@MirrorService, request.copy(audio = sound != null || waiting.sound), pcName)) {
                main.postDelayed({ if (kept === waiting) stopSharing() }, ANDROID_TAKES_MS)
                return@withContext
            }
            waiting.stream.endBecause(MirrorEndReason.CAPTURE_ENDED)
            stopSharing()
        }
    }

    /** Goes on with [request] in the stream of [waiting], through the helper that runs now. On the main thread. */
    private fun goOn(waiting: Kept, request: MirrorRequest) {
        Log.i(TAG, "the mirroring goes on without the cable")
        val core = (application as NectarlinkApplication).core
        elevatedStarting = true
        startElevatedStream(core, request.pcId, core.state.value.nameOf(request.pcId).orEmpty(), request, soundStart = null, back = waiting)
    }

    private fun requestElevatedKeyframe() {
        elevatedSocket?.requestKeyframe()
    }

    /** Whether the PC turned the phone in this session ([PhoneRotation]). */
    private var rotationHeld = false

    /** Holds the screen in landscape or portrait while it's mirrored. */
    private fun holdRotation(landscape: Boolean) {
        if (!app.nectarlink.android.elevated.Elevated.running) return
        rotationHeld = true
        PhoneRotation.hold(this, landscape)
    }

    /** Lets the phone's own rotation take over again. */
    private fun releaseRotation() {
        if (!rotationHeld) return
        rotationHeld = false
        PhoneRotation.release(this)
    }

    private fun applyPower() {
        val capturingScreen = encoder != null && projection != null
        val active = streaming(
            screen = capturingScreen,
            elevatedScreen = elevatedSocket != null || kept != null,
            sound = sound != null,
        )
        val sdk = Build.VERSION.SDK_INT
        val panelOff = panelOff(screenOff, helperDisplay = elevatedSocket != null || kept != null, capturing = capturingScreen, sdk = sdk)
        val needsPanelOn = capturingScreen && captureNeedsPanelOn(sdk)
        StreamPower.set(this, StreamPower.SCREEN, active, stayAwake || screenOff, panelOff, needsPanelOn = needsPanelOn)
    }

    private fun syncPhoneQuiet() {
        val activeSound = sound
        val quiet = shouldQuietPhone(
            soundOnly = soundOnly,
            soundActive = activeSound != null,
            usesPlaybackCapture = activeSound?.usesPlaybackCapture == true,
            speakerOutput = if (soundOnly) true else PhoneQuiet.isSpeakerMediaOutput(this),
        )
        if (quiet) {
            cancelPendingQuietRestore()
            PhoneQuiet.start(this)
        } else {
            endPhoneQuiet(this, delayForPause = false)
        }
    }

    /**
     * Pauses the phone's media once when [capture] ends (if the user's setting is on
     * and media was playing through the PC session, #1445). Safe to call from any thread.
     */
    private fun pausePhoneMediaOnce(capture: SoundCapture?, replaced: Boolean): Boolean {
        if (capture == null) return false
        return capture.runEndPauseOnce {
            val pcSpeakerPlaying = (application as? NectarlinkApplication)?.core?.isPcSpeakerPlaying == true
            PhoneSoundPause.onSoundStopped(
                context = this,
                hadActiveSound = capture.sentSound,
                lastSoundAtMs = capture.lastSoundAtMs,
                replaced = replaced,
                pcSpeakerPlaying = pcSpeakerPlaying,
            )
        }
    }

    private fun startAudioOutputWatch() {
        if (audioDeviceCallback != null || soundOnly) return
        val audio = getSystemService(AudioManager::class.java) ?: return
        val callback = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) {
                syncPhoneQuiet()
            }

            override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>) {
                syncPhoneQuiet()
            }
        }
        audioDeviceCallback = callback
        audio.registerAudioDeviceCallback(callback, main)
    }

    private fun stopAudioOutputWatch() {
        val callback = audioDeviceCallback ?: return
        audioDeviceCallback = null
        getSystemService(AudioManager::class.java)?.unregisterAudioDeviceCallback(callback)
    }

    /**
     * The sound, on a stream of its own; the screen goes on without it if it can't. [start] is
     * its number from [soundStarts], none without sound: one that was called off meanwhile does nothing.
     */
    private suspend fun startSound(core: app.nectarlink.android.core.Core, pc: String, start: Long?) {
        if (start == null) return
        // Sharing only the sound, there's nothing left once it's gone.
        val cantStart = {
            main.post { if (soundStarts.take(start) && soundOnly && pcId == pc) stopSharing() }
        }
        if (!SoundCapture.canCapture(this)) {
            cantStart()
            return
        }
        val stream = soundOpening.withLock {
            if (!soundStarts.waits(start)) return
            runCatching { core.mirrorOpenAudio(pc, run) }
        }.getOrElse {
            Log.w(TAG, "can't send the sound", it)
            cantStart()
            return
        }
        // Compressed for a PC that plays Opus, about a tenth of the data (#1043).
        val opus = core.pcPlaysOpus(pc)
        main.post {
            // Stopped, turned off or started anew while the stream opened.
            if (!soundStarts.take(start)) {
                stream.end()
                return@post
            }
            val running = projection
            if ((running == null &&
                    !app.nectarlink.android.elevated.Elevated.hasCapability(NectarlinkServiceContract.CAP_DEVICE_AUDIO)) ||
                pcId != pc
            ) {
                stream.end()
                if (soundOnly && pcId == pc) stopSharing()
                return@post
            }
            var created: SoundCapture? = null
            val quiet = noPrompt
            val helperRun = app.nectarlink.android.elevated.Elevated.helperGeneration
            val capture = SoundCapture(
                running,
                stream,
                pcPlaysOpus = opus,
                onStreamLost = {
                    val lost = created
                    if (lost != null && sound === lost) {
                        pausePhoneMediaOnce(lost, replaced = stoppedFor == MirrorEndReason.REPLACED)
                    }
                },
                onSent = { StreamPower.used(this@MirrorService) },
                comesBack = { helper -> soundComesBack(pc, helper) { created } },
            ) {
                // Some phones refuse the helper's capture (Android 17, #518). Screen-capture
                // consent still works, but isn't asked for with every app window (#1061).
                // Not when this was stopped on purpose: `sound` is gone then. A capture
                // that sent sound clears the failure even then: stopping clears `sound`
                // before this runs, so it's checked on this capture itself.
                val ended = created
                if (ended != null && sound === ended) {
                    pausePhoneMediaOnce(ended, replaced = stoppedFor == MirrorEndReason.REPLACED)
                }
                if (running == null && ended != null &&
                    SoundFallback.ended(
                        sentSound = ended.sentSound,
                        stopped = sound !== ended,
                        soundOnly = soundOnly,
                        noPrompt = quiet,
                        run = helperRun,
                    )
                ) {
                    askForSound(pc)
                }
                main.post {
                    if (sound === created) {
                        sound = null
                        stopAudioOutputWatch()
                        endPhoneQuiet(this@MirrorService, delayForPause = ended?.shouldDelayUnmute == true)
                        applyPower()
                        // Sharing only the sound, there's nothing left once it's gone.
                        if (soundOnly && pcId == pc) stopSharing()
                    }
                }
            }
            created = capture
            sound = capture
            capture.start()
            // Sound alone also needs the phone awake and its Wi-Fi out of power save (#94).
            applyPower()
            // Playback capture leaves the phone's speaker playing; quiet it while the PC plays it (#94, #732).
            // Phone sound on this PC keeps its existing behaviour; mirror sound follows output device changes.
            if (!soundOnly && capture.usesPlaybackCapture) startAudioOutputWatch()
            syncPhoneQuiet()
            // Its volume keys set how loud it plays there (#577).
            if (soundOnly) PcSoundVolume.start(this, pc)
        }
    }

    /**
     * The sound's helper went with the cable: whether [capture] may go on with the next one.
     * The phone's speaker plays meanwhile, so its media pauses as it does when the sound ends (#1445).
     */
    private fun soundComesBack(pc: String, helper: Long, capture: () -> SoundCapture?): Boolean {
        val waiting = capture() ?: return false
        val stops = ShareStops.count(pc, ScreenYes.Sight.SCREEN)
        // Once: what's played here by hand meanwhile goes on when no other helper comes.
        pausePhoneMediaOnce(waiting, replaced = false)
        return CableReturn.comesBack(helper, NectarlinkServiceContract.CAP_DEVICE_AUDIO) {
            sound === waiting && CableReturn.allowed(this, pc, ScreenYes.Sight.SCREEN, stops)
        }
    }

    private fun askForSound(pc: String) {
        val request = MirrorRequest(pc, 1280, 30, 4_000_000, audio = true, soundOnly = true, run = run)
        MirrorRequests.show(this, request, "")
    }

    /** Whether this session's first picture went to the PC, and since when it runs (the clock's time). */
    @Volatile private var pictured = false
    private var since = 0L

    /** From its first picture on [pc] sees the screen, which people here should notice ([ScreenNotice]). */
    @SuppressLint("MissingPermission") // [ScreenNotice.firstToday] looked.
    private fun pictureSent(pc: String) {
        if (pictured) return
        pictured = true
        main.post {
            if (pcId != pc || current !== this || stoppedFor != null) return@post
            ScreenYes.sees(pc, ScreenYes.Sight.SCREEN)
            if (!ScreenNotice.firstToday(this, listOf(pc))) return@post
            val name = (application as NectarlinkApplication).core.state.value.nameOf(pc).orEmpty()
            runCatching { NotificationManagerCompat.from(this).notify(NOTIFICATION_ID, notification(name, loud = true)) }
                .onFailure { Log.w(TAG, "can't say that the screen is seen", it) }
        }
    }

    /** Who is shown the screen or sent the sound, since when, with Stop. */
    private fun notification(pcName: String, loud: Boolean = false): Notification {
        val stop = PendingIntent.getService(
            this, 0, Intent(this, MirrorService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        if (!loud) {
            // A session starts.
            since = System.currentTimeMillis()
            pictured = false
        }
        return ScreenNotice.builder(this, loud, since)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(
                getString(
                    if (soundOnly) R.string.mirror_sharing_sound else R.string.mirror_sharing,
                    pcName.ifEmpty { getString(R.string.your_pc) },
                ),
            )
            .setContentText(
                getString(R.string.mirror_since, DateUtils.formatDateTime(this, since, DateUtils.FORMAT_SHOW_TIME)),
            )
            .setOngoing(true)
            // Android otherwise holds it back for ten seconds with Elevated.
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, getString(R.string.action_stop), stop)
            .build()
    }

    /** Ends this session; [reason] says why in the phone's log (#1113), when it's the first given. */
    private fun stopSharing(reason: MirrorEndReason = MirrorEndReason.STOPPED) {
        if (stoppedFor == null) stoppedFor = reason
        val stoppedPc = pcId
        // The connection was lost, or the PC closed its window: it may come back to it for a moment.
        if (stoppedPc != null && pictured && sharesScreen(_session.value, stoppedPc) && mayComeBack(stoppedFor)) {
            LostViews.add(stoppedPc, LostViews.SCREEN, stopsBefore)
        }
        // Not for the sound alone, which no yes to the screen is about.
        stoppedPc?.takeIf { sharesScreen(_session.value, it) }?.let { viewEnds(this, it, stoppedFor ?: reason) }
        // Also for what is only starting: the next session of this PC, or with none here, any.
        if (reason == MirrorEndReason.STOPPED_HERE) ShareStops.stop(ScreenYes.Sight.SCREEN, stoppedPc)
        // Cleared and closed before the slow cleanup below, so the reader knows at
        // once the end came from here. pcId and current stay set until the end:
        // a start that arrives meanwhile still queues behind this session (#893).
        val socket = elevatedSocket
        elevatedSocket = null
        socket?.let { runCatching { it.close() } }
        kept?.stream?.endBecause(stoppedFor ?: reason)
        kept = null
        stoppedPc?.let { SoftKeyboardHider.onMirrorEnded(it) }
        // The PC counts its typing as over with the screen, not with the sound alone.
        stoppedPc?.takeIf { sharesScreen(_session.value, it) }
            ?.let { (application as NectarlinkApplication).core.setKeyboardFromPc(it, false) }
        releaseRotation()
        stayAwake = false
        screenOff = false
        soundOnly = false
        noPrompt = false
        elevatedStarting = false
        _session.value = MirrorSession()
        stoppedPc?.let { PcInput.sharingEnded(this, it) }
        StreamPower.set(this, StreamPower.SCREEN, streaming = false)
        StreamPower.set(this, aheadPower, streaming = false)
        unwatchDisplay()
        encoder?.stop(stoppedFor ?: reason)
        encoder = null
        // Also a sound that's only starting.
        soundStarts.cancel()
        val activeSound = sound
        sound = null
        val replaced = stoppedFor == MirrorEndReason.REPLACED
        val paused = pausePhoneMediaOnce(activeSound, replaced = replaced)
        activeSound?.stop()
        stopAudioOutputWatch()
        if (activeSound != null || pendingRestoreQuiet == null) {
            endPhoneQuiet(this, delayForPause = paused)
        }
        PcSoundVolume.stop()
        projection?.let { runCatching { it.stop() } }
        projection = null
        pcId = null
        if (current === this) current = null
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
        // The same PC asked for a new session while this one was still on (#893).
        main.post { launchPendingElevated() }
    }

    override fun onDestroy() {
        releaseRotation()
        stopSharing()
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "MirrorService"
        internal const val CHANNEL = "mirroring"
        private const val NOTIFICATION_ID = 4
        /** How long Android's own capture may take to go on with a mirroring. */
        private const val ANDROID_TAKES_MS = 5_000L
        private const val ACTION_STOP = "app.nectarlink.android.mirror.STOP"
        private const val EXTRA_PC = "pc"
        private const val EXTRA_ELEVATED = "elevated"
        private const val EXTRA_CONSENT = "consent"
        private const val EXTRA_RESULT = "result"
        private const val EXTRA_MAX_SIZE = "maxSize"
        private const val EXTRA_FPS = "fps"
        private const val EXTRA_BITRATE = "bitrate"
        private const val EXTRA_AUDIO = "audio"
        private const val EXTRA_STAY_AWAKE = "stayAwake"
        private const val EXTRA_SCREEN_OFF = "screenOff"
        private const val EXTRA_SOUND_ONLY = "soundOnly"
        private const val EXTRA_NO_PROMPT = "noPrompt"
        /** The stops until this start was allowed ([ShareStops]). */
        private const val EXTRA_STOPS = "stops"

        internal fun fallbackForegroundType(sdkInt: Int): Int =
            if (sdkInt >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0

        /** The service sharing the screen now, if any. */
        @Volatile private var current: MirrorService? = null

        // Made on first use: JVM unit tests load this class without a main looper.
        private val restoreQuietHandler by lazy { Handler(Looper.getMainLooper()) }
        @Volatile private var pendingRestoreQuiet: Runnable? = null

        private fun cancelPendingQuietRestore() {
            pendingRestoreQuiet?.let { restoreQuietHandler.removeCallbacks(it) }
            pendingRestoreQuiet = null
        }

        /**
         * Gives the phone's media volume back. After pausing media (#1445),
         * waits briefly so the player stops before the speaker volume comes back.
         */
        private fun endPhoneQuiet(context: Context, delayForPause: Boolean) {
            val app = context.applicationContext ?: context
            cancelPendingQuietRestore()
            if (!delayForPause || !PhoneQuiet.quiet(app)) {
                PhoneQuiet.end(app)
                return
            }
            val restore = Runnable {
                pendingRestoreQuiet = null
                if (current?.sound == null) PhoneQuiet.end(app)
            }
            pendingRestoreQuiet = restore
            restoreQuietHandler.postDelayed(restore, PhoneSoundPause.RESTORE_VOLUME_DELAY_MS)
        }

        private val _session = MutableStateFlow(MirrorSession())
        val session: StateFlow<MirrorSession> = _session.asStateFlow()

        fun createChannel(context: Context) {
            context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
                NotificationChannel(CHANNEL, context.getString(R.string.channel_mirroring), NotificationManager.IMPORTANCE_LOW),
            )
            ScreenNotice.createChannel(context)
        }

        /** Starts sharing with `request`'s PC, with the user's consent (from the capture prompt). */
        fun start(context: Context, request: MirrorRequest, result: Int, consent: Intent) {
            if (busyForAnother(context, request)) return
            // Only a mirroring that goes on, and waits for this, is taken over.
            if (current != null && (request.soundOnly || current?.kept?.androidTakesOver != true)) return
            val intent = Intent(context, MirrorService::class.java)
                .putExtra(EXTRA_PC, request.pcId)
                .putExtra(EXTRA_CONSENT, consent)
                .putExtra(EXTRA_RESULT, result)
                .putExtra(EXTRA_MAX_SIZE, request.maxSize)
                .putExtra(EXTRA_FPS, request.fps)
                .putExtra(EXTRA_BITRATE, request.bitrate)
                .putExtra(EXTRA_AUDIO, request.audio)
                .putExtra(EXTRA_STAY_AWAKE, request.stayAwake)
                .putExtra(EXTRA_SCREEN_OFF, request.screenOff)
                .putExtra(EXTRA_SOUND_ONLY, request.soundOnly)
                .putExtra(EXTRA_STOPS, ShareStops.count(request.pcId, ScreenYes.Sight.SCREEN))
                .putRun(request)
            val started = ForegroundServiceStart.start(context, intent).onFailure {
                Log.w(TAG, "can't start mirror service", it)
            }.isSuccess
            if (!started) startFailed(context, request.pcId, request.soundOnly)
        }

        /**
         * Whether another PC has the phone's screen or sound now, or another phone its screen, which
         * it keeps. The phone then says who, and the PC of [request] stops waiting. For what Android's
         * own capture is about to share: there's one of those at a time, so even the sound alone
         * would end what the other phone sees.
         */
        internal fun busyForAnother(context: Context, request: MirrorRequest): Boolean {
            val phone = PhoneScreenShare.state.value.shown?.name
            val taken = if (phone != null) {
                context.getString(R.string.mirror_already_shared, phone)
            } else {
                val other = current?.pcId?.takeIf { it != request.pcId } ?: return false
                alreadyShared(context, other)
            }
            startFailed(context, request.pcId, request.soundOnly, taken)
            return true
        }

        /**
         * The phone or tablet that sees the screen [request] is for: one device sees it at a time.
         * The sound alone goes beside it through the helper, which needs no capture of Android's.
         */
        private fun seenByPhone(request: MirrorRequest): String? =
            PhoneScreenShare.state.value.shown?.name.takeIf { !request.soundOnly }

        /** Says that [pcId] has the screen. */
        internal fun alreadyShared(context: Context, pcId: String): String {
            val name = (context.applicationContext as? NectarlinkApplication)?.core?.state?.value?.nameOf(pcId)
            return context.getString(R.string.mirror_already_shared, name.orEmpty().ifEmpty { context.getString(R.string.your_pc) })
        }

        /**
         * Says here that the sharing [pcId] asked for doesn't start, because of [why] if that's known,
         * and tells the PC. One that asked for the sound alone gives up by itself.
         */
        private fun startFailed(context: Context, pcId: String, soundOnly: Boolean, why: String? = null) {
            showStartFailed(context, why)
            if (!soundOnly) MirrorConsentActivity.onRefused(context, pcId)
        }

        /** The user here tapped Stop while a session of [pcId] was on its way to start. */
        private fun stoppedBefore(context: Context, pcId: String, soundOnly: Boolean) {
            if (soundOnly) return
            viewEnds(context, pcId, MirrorEndReason.STOPPED_HERE)
            MirrorConsentActivity.onRefused(context, pcId)
        }

        private fun showStartFailed(context: Context, why: String?) {
            val appContext = context.applicationContext ?: context
            val text = why ?: appContext.getString(R.string.mirror_start_failed)
            val show = Runnable {
                Toast.makeText(appContext, text, if (why == null) Toast.LENGTH_SHORT else Toast.LENGTH_LONG).show()
            }
            if (Looper.myLooper() == Looper.getMainLooper()) {
                show.run()
            } else {
                Handler(Looper.getMainLooper()).post(show)
            }
        }

        /**
         * Starts full-screen sharing with `request`'s PC immediately through
         * the Elevated shell helper, without a `MediaProjection` consent prompt. Not when
         * it was stopped here meanwhile: [stops] are those until its PC was found to be allowed.
         */
        fun startElevated(
            context: Context,
            request: MirrorRequest,
            stops: Int = ShareStops.count(request.pcId, ScreenYes.Sight.SCREEN),
        ): Boolean {
            if (ShareStops.count(request.pcId, ScreenYes.Sight.SCREEN) != stops) return false
            if (seenByPhone(request) != null) return false
            if (!app.nectarlink.android.elevated.Elevated.hasCapability(NectarlinkServiceContract.CAP_SCREEN_MIRROR)) {
                return false
            }
            val running = current
            // One that goes on ([awaitReturn]) keeps its session.
            running?.kept?.takeIf { it.next === request }?.let {
                running.goOn(it, request)
                return true
            }
            return when (elevatedStart(running?.pcId, running != null, request.pcId)) {
                ElevatedStart.Now -> launchElevated(context, request, stops)
                ElevatedStart.AfterCurrent -> {
                    // The PC goes from its sound alone (or a session it just ended)
                    // to the screen, and its stop can come after this start: take
                    // over once that session has stopped instead of asking for
                    // screen-capture consent (#893, #894).
                    pendingElevated = PendingElevated(context.applicationContext, request, SystemClock.elapsedRealtime(), stops)
                    if (running != null) {
                        running.main.post {
                            if (running.pcId == request.pcId) running.stopSharing(MirrorEndReason.REPLACED)
                        }
                    }
                    true
                }
                ElevatedStart.No -> false
            }
        }

        /**
         * Nothing running: start now. A session for the same PC: start after it
         * ends. Another PC's session, or one not yet tied to a PC: leave it be.
         */
        internal fun elevatedStart(runningPc: String?, running: Boolean, requestPc: String): ElevatedStart = when {
            !running -> ElevatedStart.Now
            runningPc == requestPc -> ElevatedStart.AfterCurrent
            else -> ElevatedStart.No
        }

        /** How long a start waiting for the previous session may wait. */
        internal const val PENDING_ELEVATED_MS = 10_000L

        private class PendingElevated(val context: Context, val request: MirrorRequest, val atMs: Long, val stops: Int)

        /** An Elevated start waiting for the same PC's previous session to stop. */
        @Volatile private var pendingElevated: PendingElevated? = null

        /** Starts the waiting Elevated session, if it's recent and nothing else runs. */
        private fun launchPendingElevated() {
            val pending = pendingElevated ?: return
            pendingElevated = null
            if (current != null || SystemClock.elapsedRealtime() - pending.atMs > PENDING_ELEVATED_MS) return
            val request = pending.request
            if (ShareStops.count(request.pcId, ScreenYes.Sight.SCREEN) != pending.stops) {
                return stoppedBefore(pending.context, request.pcId, request.soundOnly)
            }
            lastTakeover = request.pcId to SystemClock.elapsedRealtime()
            launchElevated(pending.context, request, pending.stops)
        }

        private fun Intent.putRun(request: MirrorRequest): Intent =
            request.run?.let { putExtra(MirrorRequest.EXTRA_RUN, it.toLong()) } ?: this

        internal fun launchElevated(context: Context, request: MirrorRequest, stops: Int): Boolean {
            val intent = Intent(context, MirrorService::class.java)
                .putExtra(EXTRA_PC, request.pcId)
                .putExtra(EXTRA_ELEVATED, true)
                .putExtra(EXTRA_MAX_SIZE, request.maxSize)
                .putExtra(EXTRA_FPS, request.fps)
                .putExtra(EXTRA_BITRATE, request.bitrate)
                .putExtra(EXTRA_AUDIO, request.audio)
                .putExtra(EXTRA_STAY_AWAKE, request.stayAwake)
                .putExtra(EXTRA_SCREEN_OFF, request.screenOff)
                .putExtra(EXTRA_SOUND_ONLY, request.soundOnly)
                .putExtra(EXTRA_NO_PROMPT, request.noPrompt)
                .putExtra(EXTRA_STOPS, stops)
                .putRun(request)
            return ForegroundServiceStart.start(context, intent).onFailure {
                Log.w(TAG, "can't start elevated mirror service", it)
            }.isSuccess
        }

        /** Whether a session that ended for [why] may go on by itself when its PC is back ([LostViews]): nothing here ended it. */
        internal fun mayComeBack(why: MirrorEndReason?): Boolean =
            why == MirrorEndReason.STOPPED || why == MirrorEndReason.STOPPED_BY_VIEWER

        /** [pcId] stops seeing the screen, because of [why]: what that means for its yes and its app windows. */
        internal fun viewEnds(context: Context, pcId: String, why: MirrorEndReason) {
            when (why) {
                // One Allow was for both, so one Stop is too. A PC that needn't ask keeps its app windows.
                MirrorEndReason.STOPPED_HERE -> {
                    ScreenYes.takeBack(pcId)
                    AppWindows.closeKept(pcId)
                    if (MirrorAsk.asks(context, pcId)) {
                        ShareStops.stop(ScreenYes.Sight.APP_WINDOWS, pcId)
                        AppWindows.closeFor(pcId)
                    }
                }
                // Android's own Stop, or the phone was locked, which app windows go on through.
                MirrorEndReason.CAPTURE_ENDED -> ScreenYes.takeBack(pcId)
                else -> ScreenYes.ended(pcId, ScreenYes.Sight.SCREEN)
            }
        }

        /** Whether this phone shares anything with [pcId] now: its screen, or only its sound. */
        fun runsFor(pcId: String): Boolean = current?.pcId == pcId

        /** Whether [pcId] gets only this phone's sound now. */
        fun soundOnlyFor(pcId: String): Boolean = _session.value.let { it.active && it.soundOnly && it.pcId == pcId }

        /** Whether [pcId] is being shown this phone's screen now, not only its sound. Not any more once that is stopping. */
        fun sharesScreenWith(pcId: String): Boolean = sharesScreen(_session.value, pcId) && current?.stoppedFor == null

        internal fun sharesScreen(session: MirrorSession, pcId: String): Boolean =
            session.active && !session.soundOnly && session.pcId == pcId

        /** The PC that is being shown this phone's screen now, not only its sound. */
        fun sharesScreenWith(): String? = _session.value.takeIf { it.active && !it.soundOnly }?.pcId

        /** Whether [pcId] has something here that began after its number [run]. */
        fun outlives(pcId: String, run: ULong): Boolean = current?.let { it.pcId == pcId && !endedBy(it.run, run) } == true

        /** The PC stopped its mirroring with number [run], and those before it. */
        fun stop(pcId: String, run: ULong) {
            // Also one that waits for the session before it to end: that one is ending already.
            if (pendingElevated?.request?.let { it.pcId == pcId && endedBy(it.run, run) } == true) pendingElevated = null
            val service = current ?: return
            service.main.post {
                if (service.pcId == pcId && endedBy(service.run, run)) service.stopSharing(MirrorEndReason.STOPPED_BY_VIEWER)
            }
        }

        /** The PC stopped watching. One that numbers its mirrorings says which: no need to guess by the time then. */
        fun stop(pcId: String) {
            val service = current ?: return
            // A 0.1.6 PC's stop for the session this one took over from can come
            // after it started: that stop isn't for it (#893).
            val takeover = lastTakeover
            if (lateStop(takeover?.first, takeover?.second, pcId, service.startedAtMs, SystemClock.elapsedRealtime())) {
                lastTakeover = null
                return
            }
            service.main.post { if (service.pcId == pcId) service.stopSharing(MirrorEndReason.STOPPED_BY_VIEWER) }
        }

        /** The PC whose session was taken over, and when (elapsed realtime). */
        @Volatile private var lastTakeover: Pair<String, Long>? = null

        /** How long after a takeover a stop for that PC may still be the old session's. */
        internal const val LATE_STOP_MS = 3_000L

        /**
         * Whether a stop for [pcId] is the late stop of the session taken over at
         * [takeoverAt]: it's for that PC, the running session started after the
         * takeover, and it's soon after.
         */
        internal fun lateStop(takeoverPc: String?, takeoverAt: Long?, pcId: String, startedAt: Long, now: Long): Boolean =
            takeoverPc == pcId && takeoverAt != null && startedAt >= takeoverAt && now - takeoverAt < LATE_STOP_MS

        /** The link to [pcId] dropped: end its session at once, before QUIC gives up. */
        fun linkLost(pcId: String) {
            val service = current ?: return
            service.main.post { if (service.pcId == pcId) service.stopSharing(MirrorEndReason.STOPPED) }
        }

        /** Stops any active screen mirroring session: from the UI unless [reason] says otherwise. */
        fun stopCurrent(reason: MirrorEndReason = MirrorEndReason.STOPPED_HERE) {
            val service = current
            if (service == null) {
                // One may be about to start.
                if (reason == MirrorEndReason.STOPPED_HERE) {
                    ShareStops.stop(ScreenYes.Sight.SCREEN)
                    AppWindows.closeKept()
                }
                return
            }
            service.main.post { service.stopSharing(reason) }
        }

        /**
         * Why the helper's stream to the PC ended, for the phone's log (#1113):
         * closed here, why it was stopped; otherwise what the stream saw end it.
         */
        internal fun elevatedEndReason(
            closedHere: Boolean,
            stoppedFor: MirrorEndReason?,
            seen: MirrorEndReason?,
        ): MirrorEndReason =
            if (closedHere) stoppedFor ?: MirrorEndReason.STOPPED else seen ?: MirrorEndReason.STOPPED

        /**
         * Whether an elevated screen stream that ended before producing a
         * frame should fall back to Android's screen-capture consent flow.
         * Never falls back after a deliberate stop here or once the PC closed
         * its stream.
         */
        internal fun shouldFallbackToConsent(
            closedHere: Boolean,
            gotConfig: Boolean,
            streamClosed: Boolean,
            samePc: Boolean,
            hasPendingReplacement: Boolean = false,
        ): Boolean = !closedHere && !gotConfig && !streamClosed && samePc && !hasPendingReplacement

        /** The PC needs a keyframe. */
        fun keyframe(pcId: String) {
            val service = current?.takeIf { it.pcId == pcId } ?: return
            service.encoder?.requestKeyframe()
            service.requestElevatedKeyframe()
        }

        /** Sends the sound to the PC, or stops so the phone plays it again (#178). */
        fun setSound(pcId: String, on: Boolean) {
            val service = current ?: return
            service.main.post {
                if (service.pcId != pcId || service.soundOnly) return@post
                if (on) {
                    // One that starts already is on its way.
                    val start = if (service.sound == null) service.soundStarts.begin() else null
                    if (start != null) {
                        val core = (service.application as NectarlinkApplication).core
                        service.scope.launch { service.startSound(core, pcId, start) }
                    }
                } else {
                    service.soundStarts.cancel()
                    val activeSound = service.sound
                    service.sound = null
                    service.kept?.sound = false
                    val paused = service.pausePhoneMediaOnce(activeSound, replaced = false)
                    activeSound?.stop()
                    service.stopAudioOutputWatch()
                    endPhoneQuiet(service, delayForPause = paused)
                    service.applyPower()
                }
            }
        }

        /**
         * Whether the phone is sending the PC anything, so it has to stay on the
         * network: the screen (captured, or through Elevated) or only its sound.
         */
        internal fun streaming(screen: Boolean, elevatedScreen: Boolean, sound: Boolean): Boolean =
            screen || elevatedScreen || sound

        /**
         * Whether a screen-capture mirror needs the phone's panel left on. Elevated turns the
         * screen off by the panel's power mode alone, which leaves the display drawing, so a
         * capture keeps moving behind a dark panel (#1298). Only from Android 15 can it fall
         * back to turning the whole display off, which froze a capture on its last frame (#520).
         */
        internal fun captureNeedsPanelOn(sdk: Int): Boolean = sdk >= Build.VERSION_CODES.VANILLA_ICE_CREAM

        /**
         * Whether the mirror turns the phone's panel off with Turn phone screen off: always for
         * the helper's own display, and for a screen capture where that leaves it drawing.
         */
        internal fun panelOff(screenOff: Boolean, helperDisplay: Boolean, capturing: Boolean, sdk: Int): Boolean =
            screenOff && (helperDisplay || (capturing && !captureNeedsPanelOn(sdk)))

        /**
         * Whether the phone's media volume should be turned to 0 while its sound plays on the PC (#94, #732).
         *
         * Phone sound on this PC (`soundOnly = true`) always quiets playback capture as before.
         * Screen mirroring with audio (`soundOnly = false`) quiets only when media would play on
         * the phone's built-in speaker.
         */
        internal fun shouldQuietPhone(
            soundOnly: Boolean,
            soundActive: Boolean,
            usesPlaybackCapture: Boolean,
            speakerOutput: Boolean,
        ): Boolean = soundActive && usesPlaybackCapture && (soundOnly || speakerOutput)

        /** The PC turned the mirrored screen (#473); needs Elevated. */
        fun rotate(pcId: String, landscape: Boolean) {
            val service = current ?: return
            service.main.post { if (service.pcId == pcId) service.holdRotation(landscape) }
        }

        /**
         * The phone's screen was lit on the phone (#1424): the mirror to [only]
         * (any PC when null) no longer turns it off, for the rest of this
         * mirroring, until its PC asks again. The PC it was off for, if it was.
         */
        fun screenLitHere(only: String?): String? {
            val service = current ?: return null
            val pc = service.pcId ?: return null
            if (!service.screenOff || (only != null && only != pc)) return null
            service.screenOff = false
            service.main.post {
                if (service.pcId == pc) {
                    _session.value = _session.value.copy(screenOff = false)
                    service.applyPower()
                }
            }
            return pc
        }

        /** Updates keep-awake and screen-off state while mirroring to [pcId]. */
        fun setPower(pcId: String, stayAwake: Boolean, screenOff: Boolean) {
            val service = current ?: return
            service.main.post {
                if (service.pcId == pcId) {
                    service.stayAwake = stayAwake
                    service.screenOff = screenOff
                    _session.value = _session.value.copy(
                        stayAwake = stayAwake,
                        screenOff = screenOff,
                    )
                    service.applyPower()
                }
            }
        }
    }
}

/** What to do with an Elevated start, given the session running now (if any). */
internal enum class ElevatedStart { Now, AfterCurrent, No }

/** The Elevated helper sent a screen packet that can't be right. */
private class BadHelperPacket(message: String) : java.io.IOException(message)
