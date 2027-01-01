// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.lifecycleScope
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.service.AwakeRenewal
import app.nectarlink.android.service.ForegroundServiceStart
import app.nectarlink.android.service.NetworkAwake
import app.nectarlink.android.ui.MainActivity
import java.util.concurrent.atomic.AtomicInteger
import app.nectarlink.core.WebcamControlFailure
import app.nectarlink.core.WebcamControlRequest
import app.nectarlink.core.WebcamControlsInfo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

@androidx.compose.runtime.Immutable
data class WebcamSession(
    val active: Boolean = false,
    val connecting: Boolean = false,
    val pcId: String? = null,
    val width: Int = 1280,
    val height: Int = 720,
    val fps: Int = 30,
    val camera: String = "back",
    val zoomRatio: Float = 1f,
    val minZoomRatio: Float = 1f,
    val maxZoomRatio: Float = 4f,
    val hasFlash: Boolean = false,
    val torchOn: Boolean = false,
    val supports4k: Boolean = false,
    val capabilitiesKnown: Boolean = false,
) {
    /**
     * The resolution streaming (720, 1080 or 2160), from the picture's short
     * side: upright, the phone streams 1080 × 1920 for 1080p.
     */
    val resolution: Int get() = resolutionOf(width, height)
}

/** 720, 1080 or 2160 for a picture of [width] × [height], either way up. */
internal fun resolutionOf(width: Int, height: Int): Int {
    val short = minOf(width, height)
    return when {
        short >= 2000 -> 2160
        short >= 1000 -> 1080
        else -> 720
    }
}

/** Fields rendered in the ongoing webcam foreground notification. */
internal data class WebcamNotificationFields(
    val pcId: String,
    val pcName: String,
    val width: Int,
    val height: Int,
    val camera: String,
)

/**
 * Streams the phone's camera as negotiated HEVC or H.264 to a paired PC (`docs/protocol/webcam.md`).
 * Runs as a `camera` foreground service with an ongoing notification and a
 * Stop action so streaming continues if the user switches apps or locks the
 * screen.
 */
class WebcamService : LifecycleService() {
    private val main = Handler(Looper.getMainLooper())
    private val awakeRenewal = AwakeRenewal()
    private var encoder: CameraEncoder? = null
    private var pcId: String? = null
    private var sessionSeq = 0
    private var lastNotification: WebcamNotificationFields? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        when (intent?.action) {
            ACTION_STOP -> {
                stopStreaming()
                return START_NOT_STICKY
            }
            ACTION_START -> {
                val targetPc = intent.getStringExtra(EXTRA_PC)
                if (targetPc == null || !hasPermission(this)) {
                    enterForegroundForStop(targetPc.orEmpty())
                    stopStreaming()
                    return START_NOT_STICKY
                }
                val height = intent.getIntExtra(EXTRA_HEIGHT, _session.value.height)
                val fps = intent.getIntExtra(EXTRA_FPS, 30).coerceIn(15, 60)
                val camera = intent.getStringExtra(EXTRA_CAMERA) ?: _session.value.camera
                if (encoder != null && pcId == targetPc) {
                    val s = _session.value
                    val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA else 0
                    val fields = notificationFields(targetPc, s.width, s.height, camera)
                    val posted = runCatching {
                        ServiceCompat.startForeground(this, NOTIFICATION_ID, buildNotification(fields), type)
                    }.isSuccess
                    if (posted) lastNotification = fields
                    encoder?.setCamera(camera)
                    encoder?.setResolutionHeight(height)
                    return START_NOT_STICKY
                }
                startStreamingSession(targetPc, height, fps, camera)
            }
        }
        return START_NOT_STICKY
    }

    private fun startStreamingSession(targetPc: String, height: Int, fps: Int, camera: String) {
        val seq = ++sessionSeq
        encoder?.stop()
        encoder = null
        pcId = targetPc
        current = this
        lastNotification = null
        WebcamRequests.dismiss(this, targetPc)

        val normCamera = if (camera == "front") "front" else "back"
        val prevSession = _session.value
        val keepKnown = prevSession.capabilitiesKnown && prevSession.camera == normCamera
        val initialHeight = normalizeRequestedHeight(
            height,
            prevSession.copy(camera = normCamera, capabilitiesKnown = keepKnown),
        )
        val initialWidth = CameraEncoder.widthForHeight(initialHeight)
        val fgHeight = CameraEncoder.normalizeHeight(height, supports4k = keepKnown && prevSession.supports4k)
        val fgWidth = CameraEncoder.widthForHeight(fgHeight)

        createChannel(this)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
        } else {
            0
        }
        val fgFields = notificationFields(targetPc, fgWidth, fgHeight, normCamera)
        val startedFg = runCatching {
            ServiceCompat.startForeground(
                this,
                NOTIFICATION_ID,
                buildNotification(fgFields),
                type,
            )
        }.onFailure { e ->
            Log.w(TAG, "can't enter camera foreground service", e)
        }.isSuccess
        if (!startedFg) {
            ForegroundServiceStart.showRetry(this, R.string.start_failed_camera)
            stopStreaming()
            (application as NectarlinkApplication).core.declineWebcamRequest(targetPc)
            return
        }
        lastNotification = fgFields
        // With the screen off the phone would doze, miss the PC's keep-alives and be dropped.
        NetworkAwake.hold(this, AWAKE, AWAKE_MAX_MS)
        awakeRenewal.taken(SystemClock.elapsedRealtime())

        val prevMaxZoom = prevSession.maxZoomRatio.coerceAtLeast(prevSession.minZoomRatio)
        _session.value = WebcamSession(
            active = true,
            connecting = true,
            pcId = targetPc,
            width = initialWidth,
            height = initialHeight,
            fps = fps,
            camera = normCamera,
            zoomRatio = prevSession.zoomRatio.coerceIn(prevSession.minZoomRatio, prevMaxZoom),
            minZoomRatio = prevSession.minZoomRatio,
            maxZoomRatio = prevMaxZoom,
            hasFlash = if (keepKnown) prevSession.hasFlash else false,
            supports4k = if (keepKnown) prevSession.supports4k else false,
            capabilitiesKnown = keepKnown,
        )

        val core = (application as NectarlinkApplication).core
        core.clearWebcamRequest(targetPc)

        lifecycleScope.launch(Dispatchers.IO) {
            var probedCamera = normCamera
            var supports4k = CameraEncoder.supports4k(this@WebcamService, probedCamera)
            var hasFlash = CameraEncoder.cameraHasFlash(this@WebcamService, probedCamera)
            var maxZoom = CameraEncoder.cameraMaxZoom(this@WebcamService, probedCamera)

            val stream = core.webcamOpenOrMessage(targetPc)
            if (stream == null) {
                main.post {
                    if (sessionSeq == seq) stopStreaming()
                    if (pcId != targetPc) core.webcamNotStarted(targetPc)
                }
                return@launch
            }
            val currentCam = _session.value.camera
            if (currentCam != probedCamera) {
                probedCamera = currentCam
                supports4k = CameraEncoder.supports4k(this@WebcamService, probedCamera)
                hasFlash = CameraEncoder.cameraHasFlash(this@WebcamService, probedCamera)
                maxZoom = CameraEncoder.cameraMaxZoom(this@WebcamService, probedCamera)
            }
            val preferredCodec = if ("h265" in core.webcamCodecs(targetPc)) "h265" else "h264"
            main.post {
                if (sessionSeq != seq || pcId != targetPc || current !== this@WebcamService) {
                    runCatching { stream.end() }
                    if (pcId != targetPc) core.webcamNotStarted(targetPc)
                    return@post
                }
                val latest = _session.value
                val normHeight = CameraEncoder.normalizeHeight(latest.height, supports4k)
                val normWidth = CameraEncoder.widthForHeight(normHeight)
                val safeMaxZoom = maxZoom.coerceAtLeast(latest.minZoomRatio)
                val initialZoom = latest.zoomRatio.coerceIn(latest.minZoomRatio, safeMaxZoom)
                _session.update { s ->
                    s.copy(
                        width = normWidth,
                        height = normHeight,
                        camera = probedCamera,
                        zoomRatio = initialZoom,
                        maxZoomRatio = safeMaxZoom,
                        hasFlash = hasFlash,
                        supports4k = supports4k,
                        capabilitiesKnown = true,
                    )
                }
                updateNotification()
                val camEncoder = CameraEncoder(
                    context = this@WebcamService,
                    lifecycleOwner = this@WebcamService,
                    stream = stream,
                    initialHeight = normHeight,
                    askedFps = fps,
                    initialCamera = probedCamera,
                    preferredCodec = preferredCodec,
                    initialZoomRatio = initialZoom,
                    onSent = {
                        if (awakeRenewal.due(SystemClock.elapsedRealtime())) {
                            NetworkAwake.renew(this@WebcamService, AWAKE, AWAKE_MAX_MS)
                        }
                    },
                    onStateChanged = { live ->
                        var applied = false
                        _session.update { s ->
                            val next = applyLiveStateIfCurrent(
                                activeSeq = sessionSeq,
                                callbackSeq = seq,
                                isCurrentService = current === this@WebcamService,
                                session = s,
                                live = live,
                            )
                            applied = next != null
                            next ?: s
                        }
                        if (applied) updateNotification()
                    },
                    onControlsChanged = { controls ->
                        if (current === this@WebcamService && sessionSeq == seq) {
                            (application as NectarlinkApplication).core.webcamControlsChanged(targetPc, controls)
                        }
                    },
                    onEnded = { sentVideo ->
                        if (current === this@WebcamService && sessionSeq == seq) {
                            stopStreaming()
                        }
                        // Without video, the PC never saw a stream end.
                        if (!sentVideo && pcId != targetPc) core.webcamNotStarted(targetPc)
                    },
                )
                camEncoder.setUiPreview(uiPreviewTarget)
                encoder = camEncoder
                camEncoder.start()
                if (latest.camera != probedCamera) {
                    camEncoder.setCamera(latest.camera)
                }
            }
        }
    }

    private fun notificationFields(targetPc: String, width: Int, height: Int, camera: String): WebcamNotificationFields {
        val core = (application as NectarlinkApplication).core
        val pcName = core.state.value.nameOf(targetPc).orEmpty().ifEmpty { getString(R.string.your_pc) }
        return WebcamNotificationFields(targetPc, pcName, width, height, camera)
    }

    private fun updateNotification() {
        val s = _session.value
        val targetPc = s.pcId ?: return
        val fields = notificationFields(targetPc, s.width, s.height, s.camera)
        if (fields == lastNotification) return
        val nm = getSystemService(NotificationManager::class.java) ?: return
        nm.notify(NOTIFICATION_ID, buildNotification(fields))
        lastNotification = fields
    }

    private fun buildNotification(fields: WebcamNotificationFields): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            putExtra("webcam_pc", fields.pcId)
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            this,
            10,
            openIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stopPending = PendingIntent.getService(
            this,
            11,
            Intent(this, WebcamService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val camLabel = getString(
            if (fields.camera == "front") R.string.webcam_camera_front else R.string.webcam_camera_back,
        ).lowercase()

        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.webcam_notification_streaming, fields.pcName))
            .setContentText(getString(R.string.webcam_notification_detail, fields.width, fields.height, camLabel))
            .setContentIntent(openPending)
            .setOngoing(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, getString(R.string.action_stop), stopPending)
            .build()
    }

    private fun enterForegroundForStop(targetPc: String) {
        if (current != null) return
        createChannel(this)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA else 0
        runCatching {
            ServiceCompat.startForeground(
                this,
                NOTIFICATION_ID,
                buildNotification(notificationFields(targetPc, 1280, 720, "back")),
                type,
            )
        }
    }

    private fun stopStreaming() {
        sessionSeq++
        val runningEncoder = encoder
        encoder = null
        pcId = null
        lastNotification = null
        if (current === this) current = null
        runningEncoder?.stop()
        NetworkAwake.release(this, AWAKE)
        _session.update {
            it.copy(
                active = false,
                connecting = false,
                pcId = null,
                torchOn = false,
            )
        }
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        stopStreaming()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "WebcamService"
        private const val CHANNEL = "webcam"
        private const val NOTIFICATION_ID = 8
        private const val AWAKE = "webcam"
        private const val AWAKE_MAX_MS = 4 * 60 * 60 * 1000L

        private const val ACTION_START = "app.nectarlink.android.webcam.START"
        private const val ACTION_STOP = "app.nectarlink.android.webcam.STOP"

        internal fun applyLiveStateIfCurrent(
            activeSeq: Int,
            callbackSeq: Int,
            isCurrentService: Boolean,
            session: WebcamSession,
            live: CameraLiveState,
        ): WebcamSession? {
            if (!isCurrentService || activeSeq != callbackSeq) return null
            return session.copy(
                active = true,
                connecting = false,
                width = live.width,
                height = live.height,
                fps = live.fps,
                camera = live.camera,
                zoomRatio = live.zoomRatio,
                minZoomRatio = live.minZoomRatio,
                maxZoomRatio = live.maxZoomRatio,
                hasFlash = live.hasFlash,
                torchOn = live.torchOn,
                supports4k = live.supports4k,
                capabilitiesKnown = true,
            )
        }
        private const val EXTRA_PC = "pc"
        private const val EXTRA_HEIGHT = "height"
        private const val EXTRA_FPS = "fps"
        private const val EXTRA_CAMERA = "camera"

        @Volatile private var current: WebcamService? = null
        @Volatile private var uiPreviewTarget: WebcamPreviewTarget? = null

        private val _session = MutableStateFlow(WebcamSession())
        val session: StateFlow<WebcamSession> = _session.asStateFlow()
        private val probeScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        private val probeSeq = AtomicInteger(0)

        fun hasPermission(context: Context): Boolean =
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED &&
                context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)

        fun start(
            context: Context,
            pcId: String,
            height: Int = _session.value.height,
            fps: Int = 30,
            camera: String = _session.value.camera,
        ): Boolean {
            if (!hasPermission(context)) return false
            val intent = Intent(context, WebcamService::class.java)
                .setAction(ACTION_START)
                .putExtra(EXTRA_PC, pcId)
                .putExtra(EXTRA_HEIGHT, height)
                .putExtra(EXTRA_FPS, fps)
                .putExtra(EXTRA_CAMERA, camera)
            return ForegroundServiceStart.capture(context, intent).onFailure {
                Log.w(TAG, "can't start webcam service", it)
                if (context is android.app.Activity) ForegroundServiceStart.showRetry(context, R.string.start_failed_camera)
            }.isSuccess
        }

        fun stop(context: Context) {
            val srv = current
            if (srv != null) {
                srv.main.post { srv.stopStreaming() }
            } else {
                runCatching { context.stopService(Intent(context, WebcamService::class.java)) }
            }
        }

        fun stopForPc(context: Context, pcId: String) {
            val srv = current ?: return
            srv.main.post {
                if (srv.pcId == pcId) srv.stopStreaming()
            }
        }

        fun keyframe(pcId: String) {
            current?.takeIf { it.pcId == pcId }?.encoder?.requestKeyframe()
        }

        /**
         * Changes the streaming camera's focus, exposure and white balance as
         * [pcId] asked (`webcam.control`); throws [WebcamControlFailure] when
         * that PC isn't the one the camera streams to, or it can't.
         */
        fun control(pcId: String, request: WebcamControlRequest): WebcamControlsInfo {
            val encoder = current?.takeIf { it.pcId == pcId }?.encoder
                ?: throw WebcamControlFailure.NotStreaming()
            return encoder.applyControl(request)
        }

        internal fun normalizeRequestedHeight(height: Int, session: WebcamSession): Int =
            CameraEncoder.normalizeHeight(
                height,
                supports4k = if (session.capabilitiesKnown) session.supports4k else true,
            )

        internal fun applyProbedCapabilities(
            session: WebcamSession,
            camera: String,
            hasFlash: Boolean,
            maxZoomRatio: Float,
            supports4k: Boolean,
        ): WebcamSession {
            if (session.camera != camera) return session
            val safeMax = maxZoomRatio.coerceAtLeast(session.minZoomRatio)
            val nextHeight = if (session.active) {
                session.height
            } else {
                CameraEncoder.normalizeHeight(session.height, supports4k)
            }
            val nextWidth = if (session.active) {
                session.width
            } else {
                CameraEncoder.widthForHeight(nextHeight)
            }
            return session.copy(
                width = nextWidth,
                height = nextHeight,
                hasFlash = hasFlash,
                maxZoomRatio = safeMax,
                zoomRatio = session.zoomRatio.coerceIn(session.minZoomRatio, safeMax),
                supports4k = supports4k,
                capabilitiesKnown = true,
            )
        }

        private fun probeCapabilitiesAsync(appContext: Context, cam: String) {
            val seq = probeSeq.incrementAndGet()
            probeScope.launch {
                val supports4k = CameraEncoder.supports4k(appContext, cam)
                val flash = CameraEncoder.cameraHasFlash(appContext, cam)
                val maxZoom = CameraEncoder.cameraMaxZoom(appContext, cam)
                if (probeSeq.get() != seq) return@launch
                _session.update { s ->
                    applyProbedCapabilities(s, cam, flash, maxZoom, supports4k)
                }
            }
        }

        fun refreshCapabilities(context: Context) {
            val appContext = context.applicationContext
            val cam = _session.value.camera
            probeCapabilitiesAsync(appContext, cam)
        }

        fun setCamera(camera: String, context: Context? = null) {
            val norm = if (camera == "front") "front" else "back"
            val ctx = (context ?: current)?.applicationContext
            _session.update { s ->
                val sameCamera = s.camera == norm
                s.copy(
                    camera = norm,
                    torchOn = if (sameCamera) s.torchOn else false,
                    capabilitiesKnown = if (sameCamera) s.capabilitiesKnown else false,
                )
            }
            if (ctx != null) {
                probeCapabilitiesAsync(ctx, norm)
            }
            current?.encoder?.setCamera(norm)
        }

        fun setResolutionHeight(height: Int) {
            var chosen = height
            _session.update { s ->
                val norm = normalizeRequestedHeight(height, s)
                chosen = norm
                s.copy(width = CameraEncoder.widthForHeight(norm), height = norm)
            }
            current?.encoder?.setResolutionHeight(chosen)
        }

        fun setZoomRatio(ratio: Float) {
            _session.update { it.copy(zoomRatio = ratio) }
            current?.encoder?.setZoomRatio(ratio)
        }

        fun setTorch(on: Boolean) {
            _session.update { it.copy(torchOn = on) }
            current?.encoder?.setTorch(on)
        }

        internal fun attachUiPreview(target: WebcamPreviewTarget?) {
            uiPreviewTarget = target
            current?.encoder?.setUiPreview(target)
        }

        fun createChannel(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java) ?: return
            val channel = NotificationChannel(
                CHANNEL,
                context.getString(R.string.channel_webcam),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                setShowBadge(false)
            }
            nm.createNotificationChannel(channel)
        }
    }
}
