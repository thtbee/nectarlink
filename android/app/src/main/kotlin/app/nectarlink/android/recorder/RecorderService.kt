// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.recorder

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaRecorder
import android.media.audiofx.AutomaticGainControl
import android.media.audiofx.NoiseSuppressor
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.service.ForegroundServiceStart
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.core.RecordingMarker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.sqrt

@androidx.compose.runtime.Immutable
data class RecorderSession(
    val active: Boolean = false,
    val paused: Boolean = false,
    val pcId: String? = null,
    val elapsedMs: Long = 0L,
    val level: Float = 0f,
    val markers: List<RecordingMarker> = emptyList(),
    val lastSavedId: String? = null,
    /** Another app or a call has the microphone: what's recorded now is silence. */
    val silenced: Boolean = false,
    /** Why the last recording ended by itself; null once a new one starts. */
    val problem: RecorderProblem? = null,
)

/** Why a recording ended without anyone stopping it, and the [text] that says so. */
enum class RecorderProblem(@get:androidx.annotation.StringRes val text: Int) {
    /** The microphone never opened, so there's no recording. */
    NoMicrophone(R.string.recorder_no_microphone),

    /** Something went wrong on the way; what was recorded until then is kept. */
    EndedEarly(R.string.recorder_ended_early),

    /** It's on the phone, but there was no room to finish it. */
    NotSaved(R.string.recorder_not_saved),
}

/**
 * Records voice in 48 kHz mono AAC (`.m4a`) in a foreground service of type
 * `microphone` so recording continues with the screen off or while the user
 * switches apps, and sends the finished recording to the chosen PC on stop.
 */
class RecorderService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var encodeJob: Job? = null

    @Volatile
    private var running = false

    @Volatile
    private var paused = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> {
                val pcId = intent.getStringExtra(EXTRA_PC)
                if (!running && pcId != null) {
                    startRecordingSession(pcId)
                } else if (running) {
                    val s = _session.value
                    val activePc = s.pcId ?: pcId.orEmpty()
                    val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0
                    runCatching {
                        ServiceCompat.startForeground(this, NOTIFICATION_ID, buildNotification(activePc, s.paused, s.elapsedMs), type)
                    }
                } else {
                    stopAfterForeground("")
                }
            }
            ACTION_PAUSE -> if (running && !paused) {
                paused = true
                _session.update { it.copy(paused = true, level = 0f) }
                updateNotification()
            }
            ACTION_RESUME -> if (running && paused) {
                paused = false
                _session.update { it.copy(paused = false) }
                updateNotification()
            }
            ACTION_STOP -> if (running) {
                running = false
            } else {
                if (intent.getBooleanExtra(ForegroundServiceStart.EXTRA_FOREGROUND_START, false)) {
                    stopAfterForeground("")
                } else {
                    stopSelf()
                }
            }
            else -> if (intent?.getBooleanExtra(ForegroundServiceStart.EXTRA_FOREGROUND_START, false) == true && !running) {
                stopAfterForeground("")
            }
        }
        return START_NOT_STICKY
    }

    private fun stopAfterForeground(pcId: String) {
        createChannel(this)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0
        runCatching {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, buildNotification(pcId, paused = false, elapsedMs = 0L), type)
        }
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun startRecordingSession(pcId: String) {
        if (!hasPermission(this)) {
            stopAfterForeground(pcId)
            return
        }
        createChannel(this)
        running = true
        paused = false
        _session.value = RecorderSession(
            active = true,
            paused = false,
            pcId = pcId,
            elapsedMs = 0L,
            level = 0f,
            markers = emptyList(),
            lastSavedId = _session.value.lastSavedId,
        )
        getSystemService(NotificationManager::class.java)?.cancel(PROBLEM_TAG, NOTIFICATION_ID)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        } else {
            0
        }
        val startedFg = runCatching {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, buildNotification(pcId, paused = false, elapsedMs = 0L), type)
        }.onFailure {
            Log.w(TAG, "can't enter recorder foreground service", it)
        }.isSuccess
        if (!startedFg) {
            ForegroundServiceStart.showRetry(this)
            running = false
            paused = false
            _session.value = RecorderSession(lastSavedId = _session.value.lastSavedId)
            stopSelf()
            return
        }

        val app = application as NectarlinkApplication
        encodeJob = scope.launch(Dispatchers.IO) {
            var savedId: String? = null
            var problem: RecorderProblem? = null
            try {
                val file = app.core.recordings.newRecordingFile()
                problem = record(file, pcId)
                if (problem == RecorderProblem.NoMicrophone) {
                    app.core.recordings.discard(file)
                } else {
                    val durationMs = app.core.recordings.finish(file)
                    if (durationMs != null) {
                        savedId = app.core.onRecordingFinished(pcId, file, durationMs, _session.value.markers).id
                    } else {
                        problem = RecorderProblem.NotSaved
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "recording failed", e)
                problem = RecorderProblem.NotSaved
            } finally {
                running = false
                paused = false
                _session.value = RecorderSession(
                    active = false,
                    paused = false,
                    pcId = pcId,
                    elapsedMs = 0L,
                    level = 0f,
                    markers = emptyList(),
                    lastSavedId = savedId ?: _session.value.lastSavedId,
                    problem = problem,
                )
                problem?.let { tell(pcId, it) }
                ServiceCompat.stopForeground(this@RecorderService, ServiceCompat.STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }
    }

    /** Records into [file]'s part until it's stopped; why, when it ended by itself. */
    @SuppressLint("MissingPermission")
    private fun record(file: File, pcId: String): RecorderProblem? {
        val minBuf = AudioRecord.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
        ).coerceAtLeast(FRAME_SAMPLES * 2 * 4)

        fun newRecorder(): AudioRecord? = runCatching {
            AudioRecord(
                MediaRecorder.AudioSource.MIC,
                SAMPLE_RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                minBuf,
            )
        }.getOrNull()
        var audioRecord = newRecorder()
        val recordings = (application as NectarlinkApplication).core.recordings
        var problem: RecorderProblem? = null

        var codec: MediaCodec? = null
        var writer: AdtsWriter? = null
        var noiseSuppressor: NoiseSuppressor? = null
        var agc: AutomaticGainControl? = null
        var totalSamples = 0L

        try {
            val activeCodec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
            codec = activeCodec
            val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, SAMPLE_RATE, CHANNELS).apply {
                setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
                setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE)
                setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 16_384)
            }
            activeCodec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            activeCodec.start()

            val activeWriter = AdtsWriter(recordings.partOf(file), AdtsFile.Format(SAMPLE_RATE, CHANNELS))
            writer = activeWriter
            var notedMarkers = emptyList<RecordingMarker>()
            recordings.note(file, pcId, notedMarkers)
            val bufferInfo = MediaCodec.BufferInfo()

            val pcmShorts = ShortArray(FRAME_SAMPLES)
            var frameTick = 0

            fun drainEncoder(endOfStream: Boolean) {
                if (endOfStream) {
                    val inIdx = activeCodec.dequeueInputBuffer(10_000L)
                    if (inIdx >= 0) {
                        val ptsUs = (totalSamples * 1_000_000L) / SAMPLE_RATE
                        activeCodec.queueInputBuffer(inIdx, 0, 0, ptsUs, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                    }
                }
                while (true) {
                    val outIdx = activeCodec.dequeueOutputBuffer(bufferInfo, if (endOfStream) 10_000L else 0L)
                    when {
                        outIdx == MediaCodec.INFO_TRY_AGAIN_LATER -> break
                        outIdx >= 0 -> {
                            val encoded = activeCodec.getOutputBuffer(outIdx)
                            if (bufferInfo.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                                bufferInfo.size = 0
                            }
                            if (bufferInfo.size > 0 && encoded != null) {
                                encoded.limit(bufferInfo.offset + bufferInfo.size)
                                encoded.position(bufferInfo.offset)
                                activeWriter.write(encoded)
                            }
                            activeCodec.releaseOutputBuffer(outIdx, false)
                            if (bufferInfo.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
                        }
                    }
                }
            }

            noiseSuppressor = runCatching {
                val sessionId = audioRecord?.audioSessionId ?: 0
                if (sessionId != 0 && NoiseSuppressor.isAvailable()) {
                    NoiseSuppressor.create(sessionId)?.apply { enabled = true }
                } else {
                    null
                }
            }.getOrNull()

            agc = runCatching {
                val sessionId = audioRecord?.audioSessionId ?: 0
                if (sessionId != 0 && AutomaticGainControl.isAvailable()) {
                    AutomaticGainControl.create(sessionId)?.apply { enabled = true }
                } else {
                    null
                }
            }.getOrNull()

            if (audioRecord?.state == AudioRecord.STATE_INITIALIZED) {
                runCatching { audioRecord.startRecording() }
            }
            val mic = MicWatch(SystemClock.elapsedRealtime())
            while (running || totalSamples < SAMPLE_RATE / 4) {
                if (paused && running) {
                    if (audioRecord?.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                        runCatching { audioRecord.stop() }
                    }
                    mic.resting(SystemClock.elapsedRealtime())
                    Thread.sleep(60L)
                    continue
                }
                if (audioRecord?.state == AudioRecord.STATE_INITIALIZED &&
                    audioRecord.recordingState != AudioRecord.RECORDSTATE_RECORDING
                ) {
                    runCatching { audioRecord.startRecording() }
                }
                val count = if (audioRecord?.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                    audioRecord.read(pcmShorts, 0, FRAME_SAMPLES)
                } else {
                    0
                }
                if (count <= 0) {
                    // Not silence: there's no microphone. After the audio server restarted, a
                    // new recorder works where the old one is gone for good.
                    val verdict = mic.missed(SystemClock.elapsedRealtime())
                    if (verdict == MicWatch.Verdict.GiveUp) {
                        Log.w(TAG, "the microphone doesn't answer")
                        problem = if (mic.heardAny) RecorderProblem.EndedEarly else RecorderProblem.NoMicrophone
                        break
                    }
                    if (verdict == MicWatch.Verdict.Reopen) {
                        Log.i(TAG, "opening the microphone again")
                        runCatching { audioRecord?.release() }
                        audioRecord = newRecorder()
                    }
                    Thread.sleep(20L)
                    continue
                }
                mic.heard(SystemClock.elapsedRealtime())

                // Compute RMS level for the live meter and add 1-LSB dither so silent virtual mics still mux cleanly.
                var sumSq = 0.0
                for (i in 0 until count) {
                    val s = pcmShorts[i].toInt()
                    sumSq += (s * s).toDouble()
                    if (s == 0 && (i and 1) == 0) {
                        pcmShorts[i] = 1
                    }
                }
                val rms = sqrt(sumSq / count.coerceAtLeast(1)) / 32768.0
                val meter = (rms * 4.5).toFloat().coerceIn(0f, 1f)

                val inIdx = activeCodec.dequeueInputBuffer(10_000L)
                if (inIdx >= 0) {
                    val inBuf: ByteBuffer? = activeCodec.getInputBuffer(inIdx)
                    if (inBuf != null) {
                        inBuf.clear()
                        inBuf.order(ByteOrder.nativeOrder())
                        val shortBuf = inBuf.asShortBuffer()
                        shortBuf.put(pcmShorts, 0, count)
                        val ptsUs = (totalSamples * 1_000_000L) / SAMPLE_RATE
                        activeCodec.queueInputBuffer(inIdx, 0, count * 2, ptsUs, 0)
                    }
                }
                totalSamples += count
                frameTick++
                if (frameTick % 3 == 0) {
                    val elapsedMs = (totalSamples * 1_000L) / SAMPLE_RATE
                    _session.update { it.copy(elapsedMs = elapsedMs, level = meter) }
                }
                if (frameTick % SILENCE_CHECK_FRAMES == 0) {
                    val silenced = isSilenced(audioRecord)
                    if (silenced != _session.value.silenced) {
                        _session.update { it.copy(silenced = silenced) }
                        updateNotification()
                    }
                }
                val markers = _session.value.markers
                if (markers !== notedMarkers) {
                    notedMarkers = markers
                    recordings.note(file, pcId, markers)
                }

                drainEncoder(endOfStream = false)
            }
            drainEncoder(endOfStream = true)
        } catch (e: Exception) {
            Log.w(TAG, "recording interrupted", e)
            problem = RecorderProblem.EndedEarly
        } finally {
            runCatching { noiseSuppressor?.release() }
            runCatching { agc?.release() }
            runCatching {
                if (audioRecord?.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                    audioRecord.stop()
                }
                audioRecord?.release()
            }
            runCatching {
                codec?.stop()
                codec?.release()
            }
            runCatching { writer?.close() }
        }
        return problem
    }

    /** Whether Android gives this recorder silence, as during a call or with the microphone switched off. */
    private fun isSilenced(recorder: AudioRecord?): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            runCatching { recorder?.activeRecordingConfiguration?.isClientSilenced == true }.getOrDefault(false)

    /** Says why a recording ended by itself; with the app in front, its screen does. */
    private fun tell(pcId: String, problem: RecorderProblem) {
        if (MirrorRequests.inForeground(this)) return
        val open = PendingIntent.getActivity(
            this,
            1,
            Intent(this, MainActivity::class.java).apply {
                putExtra("record_pc", pcId)
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.channel_recorder))
            .setContentText(getString(problem.text))
            .setStyle(NotificationCompat.BigTextStyle().bigText(getString(problem.text)))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        runCatching { getSystemService(NotificationManager::class.java)?.notify(PROBLEM_TAG, NOTIFICATION_ID, notification) }
    }

    private fun updateNotification() {
        val s = _session.value
        val pcId = s.pcId ?: return
        val nm = getSystemService(NotificationManager::class.java)
        nm?.notify(NOTIFICATION_ID, buildNotification(pcId, s.paused, s.elapsedMs))
    }

    private fun buildNotification(pcId: String, paused: Boolean, elapsedMs: Long): Notification {
        val core = (application as NectarlinkApplication).core
        val pcName = core.state.value.nameOf(pcId).orEmpty().ifEmpty { getString(R.string.your_pc) }

        val openIntent = Intent(this, MainActivity::class.java).apply {
            putExtra("record_pc", pcId)
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            this,
            1,
            openIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        val toggleAction = if (paused) ACTION_RESUME else ACTION_PAUSE
        val toggleLabel = getString(if (paused) R.string.recorder_resume else R.string.recorder_pause)
        val togglePending = PendingIntent.getService(
            this,
            2,
            Intent(this, RecorderService::class.java).setAction(toggleAction),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        val stopPending = PendingIntent.getService(
            this,
            3,
            Intent(this, RecorderService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        val title = if (paused) {
            getString(R.string.recorder_notification_paused, pcName)
        } else {
            getString(R.string.recorder_notification_recording, pcName)
        }

        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(
                when {
                    paused -> formatDuration(elapsedMs)
                    _session.value.silenced -> getString(R.string.recorder_silenced)
                    else -> pcName
                },
            )
            .setWhen(System.currentTimeMillis() - elapsedMs.coerceAtLeast(0L))
            .setShowWhen(!paused)
            .setUsesChronometer(!paused)
            .setContentIntent(openPending)
            .setOngoing(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, toggleLabel, togglePending)
            .addAction(0, getString(R.string.action_stop), stopPending)
            .build()
    }

    override fun onDestroy() {
        running = false
        encodeJob?.cancel()
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "RecorderService"
        private const val CHANNEL = "recorder"
        private const val NOTIFICATION_ID = 11
        private const val SAMPLE_RATE = 48_000
        private const val CHANNELS = 1
        private const val BIT_RATE = 128_000
        private const val FRAME_SAMPLES = 1024
        private const val PROBLEM_TAG = "recorder_problem"

        /** About twice a second. */
        private const val SILENCE_CHECK_FRAMES = 24

        private const val ACTION_START = "app.nectarlink.android.recorder.START"
        private const val ACTION_PAUSE = "app.nectarlink.android.recorder.PAUSE"
        private const val ACTION_RESUME = "app.nectarlink.android.recorder.RESUME"
        private const val ACTION_STOP = "app.nectarlink.android.recorder.STOP"
        private const val EXTRA_PC = "pc"

        private val _session = MutableStateFlow(RecorderSession())
        val session: StateFlow<RecorderSession> = _session.asStateFlow()

        fun currentSession(): RecorderSession = _session.value

        fun hasPermission(context: Context): Boolean =
            ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                PackageManager.PERMISSION_GRANTED

        fun start(context: Context, pcId: String) {
            if (!hasPermission(context) || _session.value.active) return
            val intent = Intent(context, RecorderService::class.java)
                .setAction(ACTION_START)
                .putExtra(EXTRA_PC, pcId)
            send(context, intent)
        }

        private fun send(context: Context, intent: Intent) {
            ForegroundServiceStart.capture(context, intent).onFailure {
                Log.w(TAG, "recorder action refused: ${intent.action}", it)
                ForegroundServiceStart.showRetry(context)
            }
        }

        fun pause(context: Context) {
            send(context, Intent(context, RecorderService::class.java).setAction(ACTION_PAUSE))
        }

        fun resume(context: Context) {
            send(context, Intent(context, RecorderService::class.java).setAction(ACTION_RESUME))
        }

        fun stop(context: Context) {
            send(context, Intent(context, RecorderService::class.java).setAction(ACTION_STOP))
        }

        fun addMarker(label: String? = null) {
            _session.update { s ->
                if (!s.active) return@update s
                val cleaned = label?.trim()?.take(80)?.ifEmpty { null }
                val marker = RecordingMarker(atMs = s.elapsedMs.coerceAtLeast(0L).toULong(), label = cleaned)
                s.copy(markers = s.markers + marker)
            }
        }

        fun formatDuration(ms: Long): String {
            val totalSecs = (ms.coerceAtLeast(0L)) / 1_000L
            val mins = totalSecs / 60L
            val secs = totalSecs % 60L
            return String.format(java.util.Locale.US, "%02d:%02d", mins, secs)
        }

        private fun createChannel(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java) ?: return
            val channel = NotificationChannel(
                CHANNEL,
                context.getString(R.string.channel_recorder),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                setShowBadge(false)
            }
            nm.createNotificationChannel(channel)
        }
    }
}
