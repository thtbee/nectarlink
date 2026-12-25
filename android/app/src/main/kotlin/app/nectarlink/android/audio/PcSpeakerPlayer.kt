// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.audiofx.LoudnessEnhancer
import android.os.Build
import android.os.Process
import android.util.Log
import java.util.concurrent.LinkedBlockingDeque
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Plays live PCM-16LE audio frames streamed from a paired PC (`pc.audio.relay`)
 * on a low-latency output (`PERFORMANCE_MODE_LOW_LATENCY`), while a
 * dedicated `THREAD_PRIORITY_URGENT_AUDIO` worker keeps the cushion
 * [SpeakerCushion] describes, without ever calling `pause()`/`flush()`
 * mid-stream.
 */
class PcSpeakerPlayer(
    private val activity: ActivityWindow = ActivityWindow(ACTIVE_WINDOW_MS),
    /** Whether the sound is held back ([PcSoundMute]): it still counts as coming in. */
    private val muted: () -> Boolean = { PcSoundMute.muted.value },
) {
    private class AudioChunk(
        val sampleRate: Int,
        val channels: Int,
        val pcm: ByteArray,
    )

    private val queue = LinkedBlockingDeque<AudioChunk>(MAX_QUEUE_CHUNKS)

    /** How much sound may wait to play, in ms (Settings, #321). */
    @Volatile
    var bufferMs: Int = 40
    private val workerRunning = AtomicBoolean(false)
    private val watchdogRunning = AtomicBoolean(false)
    @Volatile
    private var watchdogThread: Thread? = null

    private val _playing = MutableStateFlow(false)

    /** True while audio frames arrived within the trailing [ACTIVE_WINDOW_MS]. */
    val playing: StateFlow<Boolean> = _playing.asStateFlow()

    @Volatile
    private var queuedBytes: Int = 0

    /** Sound dropped for piling up, in ms, for the log. */
    @Volatile
    private var droppedMs: Long = 0

    @Volatile
    var activePcId: String? = null
        private set

    fun playFrame(sampleRate: Int, channels: Int, pcm: ByteArray, pcId: String? = null) {
        if (pcm.isEmpty() || sampleRate <= 0 || channels <= 0) return
        if (pcId != null) {
            activePcId = pcId
        }
        activity.markActive()
        if (!_playing.value) {
            _playing.value = true
        }
        ensureWatchdog()
        if (muted()) return

        val safeRate = sampleRate.coerceIn(8_000, 96_000)
        val safeChannels = if (channels >= 2) 2 else 1
        // A few buffers at most, so a burst after a Wi-Fi stall is kept but
        // the delay stays bounded and the AudioTrack never needs a flush.
        val maxQueuedBytes = SpeakerCushion.mostQueuedBytes(safeRate, safeChannels, bufferMs)
        val bytesPerMs = SpeakerCushion.bytes(safeRate, safeChannels, 1).coerceAtLeast(1)

        synchronized(queue) {
            while (queuedBytes + pcm.size > maxQueuedBytes || queue.size >= MAX_QUEUE_CHUNKS - 1) {
                val dropped = queue.pollFirst() ?: break
                queuedBytes = (queuedBytes - dropped.pcm.size).coerceAtLeast(0)
                droppedMs += dropped.pcm.size / bytesPerMs
            }
            if (queue.offerLast(AudioChunk(safeRate, safeChannels, pcm))) {
                queuedBytes += pcm.size
            }
        }

        if (workerRunning.compareAndSet(false, true)) {
            Thread(::runAudioLoop, "nectarlink-pc-speaker").apply {
                isDaemon = true
                start()
            }
        }
    }

    fun stopForPc(pcId: String) {
        if (activePcId == pcId) {
            stop()
        }
    }

    fun stop() {
        activePcId = null
        activity.reset()
        _playing.value = false
        watchdogThread?.interrupt()
        synchronized(queue) {
            queue.clear()
            queuedBytes = 0
            // Poison pill with rate = 0 signals immediate stop.
            queue.offerFirst(AudioChunk(0, 0, ByteArray(0)))
        }
    }

    private fun ensureWatchdog() {
        if (watchdogRunning.compareAndSet(false, true)) {
            Thread(::runWatchdogLoop, "nectarlink-pc-speaker-watchdog").apply {
                isDaemon = true
                start()
            }
        }
    }

    private fun runWatchdogLoop() {
        watchdogThread = Thread.currentThread()
        try {
            while (true) {
                Thread.sleep(WATCHDOG_CHECK_INTERVAL_MS)
                if (!activity.isActive()) {
                    _playing.value = false
                    break
                }
            }
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            _playing.value = false
        } finally {
            watchdogThread = null
            watchdogRunning.set(false)
            if (activity.isActive() && watchdogRunning.compareAndSet(false, true)) {
                _playing.value = true
                Thread(::runWatchdogLoop, "nectarlink-pc-speaker-watchdog").apply {
                    isDaemon = true
                    start()
                }
            }
        }
    }

    private fun pollChunk(timeoutMs: Long): AudioChunk? {
        val chunk = if (timeoutMs <= 0L) {
            queue.pollFirst()
        } else {
            queue.pollFirst(timeoutMs, TimeUnit.MILLISECONDS)
        }
        if (chunk != null && chunk.pcm.isNotEmpty()) {
            synchronized(queue) {
                queuedBytes = (queuedBytes - chunk.pcm.size).coerceAtLeast(0)
            }
        }
        return chunk
    }

    private fun runAudioLoop() {
        runCatching {
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        }

        var track: AudioTrack? = null
        var enhancer: LoudnessEnhancer? = null
        var currentRate = 0
        var currentChannels = 0
        var needsPrebuffer = true
        // The track's underruns seen so far, and what the log last said.
        var underruns = 0
        var refills = 0
        var loggedRefills = 0
        var loggedDroppedMs = 0L
        var loggedAtNs = System.nanoTime()

        try {
            while (true) {
                val first = pollChunk(INACTIVITY_TIMEOUT_MS) ?: break
                if (first.sampleRate == 0) break
                // Queued just before the headphones went.
                if (muted()) continue

                if (track == null ||
                    track.state != AudioTrack.STATE_INITIALIZED ||
                    currentRate != first.sampleRate ||
                    currentChannels != first.channels
                ) {
                    releaseTrack(track, enhancer)
                    track = createTrack(first.sampleRate, first.channels)
                    enhancer = track?.let { createEnhancer(it.audioSessionId) }
                    currentRate = first.sampleRate
                    currentChannels = first.channels
                    needsPrebuffer = true
                    underruns = 0
                }

                val activeTrack = track ?: continue

                val nowUnderruns = runCatching { activeTrack.underrunCount }.getOrDefault(underruns)
                if (SpeakerCushion.ranDry(underruns, nowUnderruns)) {
                    // Ran dry (a Wi-Fi stall): playing on at once would run dry
                    // again at the next small delay, so gather a buffer first.
                    underruns = nowUnderruns
                    refills++
                    needsPrebuffer = true
                }

                if (needsPrebuffer) {
                    val target = SpeakerCushion.refillBytes(first.sampleRate, first.channels, bufferMs)
                    val most = SpeakerCushion.refillWaitMs(bufferMs)
                    var waitedMs = 0
                    while (queuedBytes + first.pcm.size < target && waitedMs < most) {
                        Thread.sleep(2)
                        waitedMs += 2
                    }
                    needsPrebuffer = false
                }

                if (activeTrack.playState != AudioTrack.PLAYSTATE_PLAYING) {
                    runCatching { activeTrack.play() }
                }

                val startedWriteNs = System.nanoTime()
                runCatching {
                    activeTrack.write(first.pcm, 0, first.pcm.size, AudioTrack.WRITE_BLOCKING)
                }.onFailure {
                    Log.w(TAG, "AudioTrack write failed", it)
                }
                val writeMs = (System.nanoTime() - startedWriteNs) / 1_000_000L
                if (writeMs > 25L) {
                    Log.d(TAG, "AudioTrack write blocked ${writeMs}ms (queuedBytes=$queuedBytes)")
                }
                val now = System.nanoTime()
                if (now - loggedAtNs >= LOG_EVERY_NS && (refills != loggedRefills || droppedMs != loggedDroppedMs)) {
                    Log.i(
                        TAG,
                        "ran dry ${refills - loggedRefills} times, dropped ${droppedMs - loggedDroppedMs} ms " +
                            "for piling up (buffer $bufferMs ms)",
                    )
                    loggedRefills = refills
                    loggedDroppedMs = droppedMs
                    loggedAtNs = now
                }
            }
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        } finally {
            // The track goes before a new worker can start and open another:
            // two at once can cost the fast mixer slot and stutter.
            releaseTrack(track, enhancer)
            workerRunning.set(false)
            // If new frames arrived just as the loop exited, restart the worker.
            val hasPending = synchronized(queue) {
                queue.peekFirst()?.let { it.sampleRate > 0 } == true
            }
            if (hasPending && workerRunning.compareAndSet(false, true)) {
                Thread(::runAudioLoop, "nectarlink-pc-speaker").apply {
                    isDaemon = true
                    start()
                }
            }
        }
    }

    private fun createTrack(sampleRate: Int, channels: Int): AudioTrack? {
        val channelMask = if (channels == 1) {
            AudioFormat.CHANNEL_OUT_MONO
        } else {
            AudioFormat.CHANNEL_OUT_STEREO
        }
        val minBuf = AudioTrack.getMinBufferSize(
            sampleRate,
            channelMask,
            AudioFormat.ENCODING_PCM_16BIT,
        )
        if (minBuf <= 0) {
            Log.w(TAG, "invalid minBufferSize=$minBuf for rate=$sampleRate channels=$channels")
            return null
        }
        val frameBytes = channels * 2
        // ~24 ms hardware buffer floor balances low latency with Wi-Fi jitter resilience.
        val targetBuf = minBuf.coerceAtLeast((sampleRate * frameBytes * 24) / 1000)

        return runCatching {
            val attrs = AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .apply {
                    // The PC's own sound must not go back to the PC with the
                    // phone's sound or a mirror, or it plays twice and can loop.
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        setAllowedCapturePolicy(AudioAttributes.ALLOW_CAPTURE_BY_SYSTEM)
                    }
                }
                .build()
            val format = AudioFormat.Builder()
                .setSampleRate(sampleRate)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setChannelMask(channelMask)
                .build()
            AudioTrack.Builder()
                .setAudioAttributes(attrs)
                .setAudioFormat(format)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(targetBuf)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .build()
        }.getOrElse {
            Log.w(TAG, "failed to create AudioTrack", it)
            null
        }
    }

    private fun createEnhancer(audioSessionId: Int): LoudnessEnhancer? {
        if (audioSessionId == AudioTrack.ERROR_BAD_VALUE || audioSessionId == 0) return null
        return runCatching {
            LoudnessEnhancer(audioSessionId).apply {
                // Subtle +1.5 dB (150 mB) presence lift for phone speakers.
                setTargetGain(150)
                enabled = true
            }
        }.getOrNull()
    }

    private fun releaseTrack(track: AudioTrack?, enhancer: LoudnessEnhancer?) {
        runCatching { enhancer?.release() }
        if (track == null) return
        runCatching {
            if (track.playState == AudioTrack.PLAYSTATE_PLAYING) {
                track.stop()
            }
        }
        runCatching { track.release() }
    }

    companion object {
        private const val TAG = "PcSpeakerPlayer"
        private const val INACTIVITY_TIMEOUT_MS = 30_000L
        private const val MAX_QUEUE_CHUNKS = 96
        const val ACTIVE_WINDOW_MS = 3_000L
        private const val WATCHDOG_CHECK_INTERVAL_MS = 1_000L

        /** How often, at most, the log says how the sound is doing. */
        private const val LOG_EVERY_NS = 30_000_000_000L
    }
}
