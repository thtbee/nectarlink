// SPDX-License-Identifier: GPL-3.0-or-later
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
 * output buffer is one Opus packet, sent as one frame packet.
 *
 * Used from the capture thread only.
 */
class OpusSoundEncoder private constructor(private val codec: MediaCodec, private val bytesPerFrame: Int) {
    private val info = MediaCodec.BufferInfo()

    /**
     * Feeds the first [length] bytes of [pcm] (16-bit, interleaved) captured
     * at [timeUs], then hands each finished packet to [send] with its time.
     * Returns false once [send] does (the PC stopped listening).
     */
    fun encode(pcm: ByteArray, length: Int, timeUs: Long, send: (ByteArray, Long) -> Boolean): Boolean {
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
            val time = info.presentationTimeUs
            val packet = if (isSoundPacket(info.flags, info.size)) {
                val buffer = checkNotNull(codec.getOutputBuffer(index)) { "no output buffer" }
                buffer.position(info.offset)
                buffer.limit(info.offset + info.size)
                ByteArray(info.size).also { buffer.get(it) }
            } else {
                null
            }
            codec.releaseOutputBuffer(index, false)
            if (packet != null && !send(packet, time)) return false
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
