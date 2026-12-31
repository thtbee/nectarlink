// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.os.Build
import android.os.SystemClock
import android.util.Log
import androidx.core.content.ContextCompat
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.ElevatedAudioStream
import app.nectarlink.core.MirrorSendResult
import app.nectarlink.core.MirrorStream
import app.nectarlink.core.VideoPacketKind
import app.nectarlink.core.mirrorAudioConfig
import app.nectarlink.core.mirrorOpusConfig
import app.nectarlink.services.client.NectarlinkServiceContract

/**
 * The phone's sound while its screen is shared: what apps play (media, games,
 * and apps that don't say), captured via Android 10+
 * [AudioPlaybackCaptureConfiguration] or via the Elevated `shell` helper's
 * internal submix (`"A"` stream) as 48 kHz stereo PCM in 10 ms packets,
 * none while it's silent ([SilenceGate]). To a PC that plays Opus, it goes
 * compressed ([OpusSoundEncoder], #1043).
 */
class SoundCapture(
    private val projection: MediaProjection?,
    private val stream: MirrorStream,
    /** Whether the PC plays Opus (`mirror.audio.opus`); the sound goes as PCM otherwise. */
    private val pcPlaysOpus: Boolean = false,
    /** Called right when the PC stream closes, before the Elevated submix releases the speaker. */
    private val onStreamLost: () -> Unit = {},
    /** Called for each packet that went to the PC, on the capture's thread. */
    private val onSent: () -> Unit = {},
    /**
     * The helper a PC started over the cable (its number) ended: waits for another on the
     * capture's thread, and says whether the sound may go on ([CableReturn]).
     */
    private val comesBack: (Long) -> Boolean = { false },
    /** Called once the sound stops (the PC stopped listening, or capture failed). */
    private val onEnded: () -> Unit = {},
) {
    @Volatile private var running = false
    @Volatile private var elevatedSocket: ElevatedAudioStream? = null
    @Volatile private var thread: Thread? = null

    /**
     * After [start]: whether the sound comes through Android's playback
     * capture, which leaves the phone's speaker playing (the Elevated helper's
     * remote submix takes the sound off it).
     */
    var usesPlaybackCapture = false
        private set

    /** Whether any sound got as far as being sent. */
    @Volatile
    var sentSound = false
        private set

    /** Elapsed realtime when [SilenceGate] last heard audible sound in this session, or 0. */
    @Volatile
    var lastSoundAtMs = 0L
        private set

    /** When the helper's first sound came (elapsed realtime, in nanoseconds), or 0. */
    private var helperSoundAt = 0L

    private val endPauseGate = PhoneSoundPause.EndPauseGate()

    /** Whether restoring speaker volume after stopping this capture should wait for media pause (#1445). */
    internal val shouldDelayUnmute: Boolean
        get() = endPauseGate.shouldDelayUnmute

    /** Runs the one-shot pause-on-stop check for this capture session. */
    internal fun runEndPauseOnce(pause: () -> Boolean): Boolean = endPauseGate.runOnce(pause)

    @SuppressLint("MissingPermission")
    fun start() {
        val proj = projection
        if (proj != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val record = runCatching {
                val config = AudioPlaybackCaptureConfiguration.Builder(proj)
                    .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
                    .addMatchingUsage(AudioAttributes.USAGE_GAME)
                    .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
                    .build()
                val format = AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(RATE)
                    .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
                    .build()
                val minimum = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_STEREO, AudioFormat.ENCODING_PCM_16BIT)
                AudioRecord.Builder()
                    .setAudioFormat(format)
                    .setBufferSizeInBytes(maxOf(minimum, PACKET_BYTES * 8))
                    .setAudioPlaybackCaptureConfig(config)
                    .build()
            }.getOrNull()

            if (record != null && record.state == AudioRecord.STATE_INITIALIZED) {
                running = true
                usesPlaybackCapture = true
                val worker = Thread({ runRecord(record) }, "sound-capture").apply {
                    priority = Thread.MAX_PRIORITY
                }
                thread = worker
                worker.start()
                return
            }
            record?.runCatching { release() }
        }

        if (Elevated.hasCapability(NectarlinkServiceContract.CAP_DEVICE_AUDIO)) {
            running = true
            val worker = Thread({ runElevated() }, "sound-capture-elevated").apply {
                priority = Thread.MAX_PRIORITY
            }
            thread = worker
            worker.start()
            return
        }

        Log.w(TAG, "no sound capture available")
        stream.end()
        onEnded()
    }

    private fun runRecord(record: AudioRecord) {
        var sender: SoundSender? = null
        try {
            record.startRecording()
            sentSound = true
            val out = SoundSender.open(stream, pcPlaysOpus)
            sender = out
            if (!out.config()) {
                onStreamLost()
                return
            }
            val started = SystemClock.elapsedRealtimeNanos()
            val packet = ByteArray(PACKET_BYTES)
            val gate = SilenceGate()
            while (running) {
                var filled = 0
                while (filled < packet.size && running) {
                    val read = record.read(packet, filled, packet.size - filled)
                    if (read < 0) return
                    filled += read
                }
                if (!running) return
                // Nothing goes out while the phone is silent (see SilenceGate).
                if (!gate.shouldSend(packet)) continue
                if (gate.lastPacketAudible) lastSoundAtMs = SystemClock.elapsedRealtime()
                val time = (SystemClock.elapsedRealtimeNanos() - started) / 1000
                if (!out.send(packet, time)) {
                    onStreamLost()
                    return
                }
                onSent()
            }
        } catch (e: Exception) {
            Log.w(TAG, "sound capture stopped", e)
        } finally {
            sender?.release()
            running = false
            if (thread === Thread.currentThread()) thread = null
            runCatching { record.stop() }
            record.release()
            stream.end()
            onEnded()
        }
    }

    private fun runElevated() {
        val out = SoundSender.open(stream, pcPlaysOpus)
        try {
            var attempt = 0
            while (running) {
                val helper = CableReturn.cableHelper()
                val helperEnded = captureElevatedOnce(out)
                if (helperEnded && running && sentSound && helper != null && comesBack(helper)) continue
                if (!retryHelper(attempt, sentSound, helperEnded && running)) return
                // The helper gave nothing: most likely the last session's capture
                // still holds the phone's sound (#1327). One more try, after it lets go.
                Log.i(TAG, "the helper sent no sound; trying once more")
                attempt++
                Thread.sleep(HELPER_RETRY_MS)
            }
        } catch (_: InterruptedException) {
            // Stopped while waiting to try again.
        } catch (e: Exception) {
            Log.w(TAG, "elevated sound capture stopped", e)
        } finally {
            out.release()
            running = false
            if (thread === Thread.currentThread()) thread = null
            elevatedSocket = null
            stream.end()
            onEnded()
        }
    }

    /**
     * One capture through the helper. True when the helper ended it (no stream,
     * or its stream closed), false when this side or the PC did.
     */
    private fun captureElevatedOnce(out: SoundSender): Boolean {
        val sock = Elevated.openAudioStream() ?: return true
        elevatedSocket = sock
        // Stopped while it opened: `stop` couldn't close it yet.
        if (!running) {
            runCatching { sock.close() }
            return false
        }
        try {
            val input = sock.inputStream
            val packet = ByteArray(PACKET_BYTES)
            val gate = SilenceGate()
            // Another helper's sound goes on in the same format and time.
            var configSent = sentSound
            var returned = sentSound
            while (running) {
                var filled = 0
                while (filled < packet.size && running) {
                    val read = input.read(packet, filled, packet.size - filled)
                    if (read <= 0) return true
                    filled += read
                }
                if (!running) return false
                if (returned) {
                    returned = false
                    endPauseGate.playsAgain()
                }
                if (!configSent) {
                    configSent = true
                    sentSound = true
                    helperSoundAt = SystemClock.elapsedRealtimeNanos()
                    if (!out.config()) {
                        onStreamLost()
                        return false
                    }
                }
                // Nothing goes out while the phone is silent (see SilenceGate).
                if (!gate.shouldSend(packet)) continue
                if (gate.lastPacketAudible) lastSoundAtMs = SystemClock.elapsedRealtime()
                val time = (SystemClock.elapsedRealtimeNanos() - helperSoundAt) / 1000
                if (!out.send(packet, time)) {
                    onStreamLost()
                    return false
                }
                onSent()
            }
            return false
        } catch (e: Exception) {
            if (running) Log.w(TAG, "elevated sound capture stopped", e)
            return true
        } finally {
            if (elevatedSocket === sock) elevatedSocket = null
            runCatching { sock.close() }
        }
    }

    fun stop() {
        running = false
        runCatching { elevatedSocket?.close() }
        elevatedSocket = null
        val worker = thread
        thread = null
        if (worker != null && worker !== Thread.currentThread()) {
            worker.interrupt()
        }
    }

    /**
     * Sends the sound's format, then its packets: as PCM, or through
     * [encoder] as Opus when the PC plays it and the phone has an encoder.
     */
    private class SoundSender(private val stream: MirrorStream, private val encoder: OpusSoundEncoder?) {
        /** Sends the format; false once the PC stopped listening. */
        fun config(): Boolean {
            val format = if (encoder != null) {
                mirrorOpusConfig(CHANNELS.toUByte())
            } else {
                mirrorAudioConfig(RATE.toUInt(), CHANNELS.toUByte())
            }
            return stream.send(VideoPacketKind.CONFIG, 0u, format) != MirrorSendResult.CLOSED
        }

        /**
         * Sends one packet of PCM captured [timeUs] in; false once the PC
         * stopped listening or the encoder failed. An encoder failure is
         * caught here, so the Elevated path never takes it for the helper's.
         */
        fun send(packet: ByteArray, timeUs: Long): Boolean {
            val opus = encoder ?: return stream.send(VideoPacketKind.FRAME, timeUs.toULong(), packet.copyOf()) != MirrorSendResult.CLOSED
            return encodeOrStop({ Log.w(TAG, "the Opus encoder failed; the sound stops", it) }) {
                opus.encode(packet, packet.size, timeUs) { bytes, time ->
                    stream.send(VideoPacketKind.FRAME, time.coerceAtLeast(0L).toULong(), bytes) != MirrorSendResult.CLOSED
                }
            }
        }

        fun release() {
            encoder?.release()
        }

        companion object {
            fun open(stream: MirrorStream, pcPlaysOpus: Boolean): SoundSender {
                val encoder = if (OpusSoundEncoder.wanted(pcPlaysOpus)) OpusSoundEncoder.create(CHANNELS) else null
                return SoundSender(stream, encoder)
            }
        }
    }

    companion object {
        private const val TAG = "SoundCapture"
        private const val RATE = 48_000
        private const val CHANNELS = 2
        /** 10 ms of 16-bit stereo. */
        private const val PACKET_BYTES = RATE / 100 * CHANNELS * 2

        /** How many times the helper is asked before its capture counts as failed. */
        internal const val HELPER_TRIES = 2

        /** The pause before asking the helper again, for its last capture to let go. */
        internal const val HELPER_RETRY_MS = 750L

        /**
         * Whether to ask the helper again after try [attempt] (from 0): only when
         * the helper itself ended it before any sound, and tries are left.
         */
        internal fun retryHelper(attempt: Int, sentSound: Boolean, helperEnded: Boolean): Boolean =
            helperEnded && !sentSound && attempt + 1 < HELPER_TRIES

        /**
         * Runs [encode]; an exception from it (the encoder stuck or broken)
         * goes to [failed] and counts as this side stopping the sound: false,
         * as when the PC stops listening, not as the helper ending it.
         */
        internal inline fun encodeOrStop(failed: (Exception) -> Unit, encode: () -> Boolean): Boolean =
            try {
                encode()
            } catch (e: Exception) {
                failed(e)
                false
            }

        /** Whether this phone can share its sound (Elevated helper or Android 10+ with RECORD_AUDIO). */
        fun canCapture(context: Context): Boolean =
            Elevated.hasCapability(NectarlinkServiceContract.CAP_DEVICE_AUDIO) ||
                (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
                    ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
    }
}
