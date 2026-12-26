// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.util.Log

/**
 * Compresses the phone's sound to Opus with Android's own encoder (Android 10
 * and later) for a PC that plays it (`mirror.audio.opus`, #1043): about
 * 16 KB/s instead of PCM's 190 KB/s, which matters most over the relay. Each
 * output buffer is one Opus packet, sent as one frame packet, with the time
 * its sound was captured ([CaptureTimes]).
 *
 * Used from the capture thread only.
 */
class OpusSoundEncoder private constructor(private val codec: MediaCodec, private val bytesPerFrame: Int) {
    private val info = MediaCodec.BufferInfo()
    private val times = CaptureTimes()

    /**
     * Feeds the first [length] bytes of [pcm] (16-bit, interleaved) captured
     * at [timeUs], then hands each finished packet to [send] with its time.
     * Returns false once [send] does (the PC stopped listening).
     */
    fun encode(pcm: ByteArray, length: Int, timeUs: Long, send: (ByteArray, Long) -> Boolean): Boolean {
        times.fed(length / bytesPerFrame, timeUs)
        var offset = 0
        var waits = 0
        while (offset < length) {
            val index = codec.dequeueInputBuffer(INPUT_WAIT_US)
            if (index < 0) {
                // Full: what's done goes out first, and that frees input.
                if (!drain(send)) return false
                check(++waits < MAX_INPUT_WAITS) { "the Opus encoder stopped taking sound" }
                continue
            }
            val buffer = checkNotNull(codec.getInputBuffer(index)) { "no input buffer" }
            buffer.clear()
            // Whole sample frames only, so a split never cuts a sample in two.
            val room = buffer.remaining() - buffer.remaining() % bytesPerFrame
            check(room > 0) { "the Opus encoder's input buffer can't hold a sample" }
            val n = minOf(length - offset, room)
            buffer.put(pcm, offset, n)
            codec.queueInputBuffer(index, 0, n, chunkTimeUs(timeUs, offset, bytesPerFrame), 0)
            offset += n
        }
        return drain(send)
    }

    /** Sends every packet the encoder has finished; false once [send] does. */
    private fun drain(send: (ByteArray, Long) -> Boolean): Boolean {
        while (true) {
            val index = codec.dequeueOutputBuffer(info, 0)
            if (index == MediaCodec.INFO_TRY_AGAIN_LATER) return true
            // Format or buffer changes: nothing to send.
            if (index < 0) continue
            val packet = if (isSoundPacket(info.flags, info.size)) {
                val buffer = checkNotNull(codec.getOutputBuffer(index)) { "no output buffer" }
                buffer.position(info.offset)
                buffer.limit(info.offset + info.size)
                ByteArray(info.size).also { buffer.get(it) }
            } else {
                null
            }
            codec.releaseOutputBuffer(index, false)
            // Not the encoder's own time: it counts on through the silences the
            // gate leaves out, and the PC's recorder needs those gaps.
            if (packet != null && !send(packet, times.next(packetFrames(packet)))) return false
        }
    }

    fun release() {
        runCatching { codec.stop() }
        runCatching { codec.release() }
    }

    companion object {
        private const val TAG = "OpusSoundEncoder"

        /** Clear for music in stereo; the PC plays it at 48 kHz. */
        const val BIT_RATE = 128_000

        private const val INPUT_WAIT_US = 10_000L

        /** About half a second without free input means the encoder is stuck. */
        private const val MAX_INPUT_WAITS = 50

        /**
         * Whether to send Opus rather than PCM: only to a PC that plays it, and
         * on Android 10 or later, which has the encoder. Without one (some
         * phones leave it out) [create] gives null and the sound stays PCM.
         */
        fun wanted(pcPlaysOpus: Boolean, sdk: Int = Build.VERSION.SDK_INT): Boolean =
            pcPlaysOpus && sdk >= Build.VERSION_CODES.Q

        /**
         * Whether an output buffer is a packet of sound: not the codec's own
         * header (OpusHead, sent with [MediaCodec.BUFFER_FLAG_CODEC_CONFIG]),
         * which the PC doesn't need, and not empty.
         */
        fun isSoundPacket(flags: Int, size: Int): Boolean =
            size > 0 && flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0

        /** The time of the part of a packet that starts [offset] bytes in. */
        fun chunkTimeUs(timeUs: Long, offset: Int, bytesPerFrame: Int, rate: Int = RATE): Long =
            timeUs + (offset / bytesPerFrame).toLong() * 1_000_000L / rate

        /** The rate the sound is captured at and sent at. */
        const val RATE = 48_000

        /** What Android's Opus encoder makes when a packet can't be read: 20 ms. */
        private const val DEFAULT_PACKET_FRAMES = 960

        /** RFC 6716 §3.1 frame durations at 48 kHz: SILK, Hybrid, and CELT configs. */
        private val SILK_FRAME_LENGTHS = intArrayOf(480, 960, 1920, 2880)
        private val HYBRID_FRAME_LENGTHS = intArrayOf(480, 960)
        private val CELT_FRAME_LENGTHS = intArrayOf(120, 240, 480, 960)

        /**
         * How many sample frames (at 48 kHz) an Opus packet holds, from its
         * table-of-contents byte (RFC 6716 §3.1): the frame length its config
         * gives, times its frame count. 20 ms for one that can't be read.
         */
        fun packetFrames(packet: ByteArray): Int {
            if (packet.isEmpty()) return DEFAULT_PACKET_FRAMES
            val toc = packet[0].toInt() and 0xFF
            val config = toc shr 3
            val frameLength = when {
                // SILK: 10, 20, 40 or 60 ms.
                config < 12 -> SILK_FRAME_LENGTHS[config % 4]
                // Hybrid: 10 or 20 ms.
                config < 16 -> HYBRID_FRAME_LENGTHS[config % 2]
                // CELT: 2.5, 5, 10 or 20 ms.
                else -> CELT_FRAME_LENGTHS[config % 4]
            }
            val count = when (toc and 0x3) {
                0 -> 1
                1, 2 -> 2
                else -> if (packet.size < 2) 0 else packet[1].toInt() and 0x3F
            }
            return if (count == 0) DEFAULT_PACKET_FRAMES else frameLength * count
        }

        /** An encoder for [channels] of 16-bit sound at [RATE], or null where the phone has none. */
        fun create(channels: Int): OpusSoundEncoder? {
            if (!wanted(pcPlaysOpus = true)) return null
            var codec: MediaCodec? = null
            return try {
                val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, RATE, channels).apply {
                    setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE)
                }
                val name = MediaCodecList(MediaCodecList.REGULAR_CODECS).findEncoderForFormat(format)
                if (name == null) {
                    Log.i(TAG, "no Opus encoder on this phone; the sound goes as PCM")
                    return null
                }
                val created = MediaCodec.createByCodecName(name)
                codec = created
                created.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                created.start()
                OpusSoundEncoder(created, channels * 2)
            } catch (e: Exception) {
                Log.w(TAG, "the Opus encoder didn't start; the sound goes as PCM", e)
                codec?.let { runCatching { it.release() } }
                null
            }
        }
    }
}

/**
 * Maps the encoder's packets back to when their sound was captured. The
 * encoder sees one unbroken run of sound, since the silences [SilenceGate]
 * leaves out never reach it; each packet takes the capture time of its first
 * sample instead, from a queue of what was fed in and when.
 */
internal class CaptureTimes(private val rate: Int = OpusSoundEncoder.RATE) {
    /** A run of sound fed in at once: its first sample's place, and its capture time. */
    private class Fed(val start: Long, val timeUs: Long)

    private val runs = ArrayDeque<Fed>()

    /** Sample frames fed in so far. */
    private var fedFrames = 0L

    /** Sample frames the packets handed out so far hold. */
    private var sentFrames = 0L

    /** [frames] sample frames captured at [timeUs] went into the encoder. */
    fun fed(frames: Int, timeUs: Long) {
        if (frames <= 0) return
        runs.addLast(Fed(fedFrames, timeUs))
        fedFrames += frames
    }

    /** The capture time of the next packet out, which holds [frames] sample frames. */
    fun next(frames: Int): Long {
        // Runs that ended before this packet starts are done with.
        while (runs.size > 1 && runs[1].start <= sentFrames) runs.removeFirst()
        val run = runs.firstOrNull()
        val time = if (run == null) {
            sentFrames * 1_000_000L / rate
        } else {
            run.timeUs + (sentFrames - run.start) * 1_000_000L / rate
        }
        sentFrames += frames.coerceAtLeast(0)
        return time
    }
}
