// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.Closeable
import java.io.DataInputStream
import java.io.EOFException
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer

/**
 * AAC sound as ADTS: every frame carries its own header, so a file that was cut off
 * plays up to its last whole frame. An `.m4a` can't: its index is only written when
 * it's closed. A recording is written like this, and wrapped into its `.m4a` at the end.
 */
internal object AdtsFile {
    const val HEADER_BYTES = 7
    const val SAMPLES_PER_FRAME = 1024
    private const val MAX_FRAME_BYTES = 8191
    private val RATES = intArrayOf(96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000)

    data class Format(val sampleRate: Int, val channels: Int)

    /** What [read] or [wrap] found. */
    data class Contents(val format: Format, val frames: Long) {
        val durationMs: Long get() = frames * SAMPLES_PER_FRAME * 1_000L / format.sampleRate
    }

    /** The header of an AAC LC frame of [payload] bytes, without a checksum. */
    fun header(payload: Int, format: Format): ByteArray {
        val rate = RATES.indexOf(format.sampleRate)
        require(rate >= 0 && format.channels in 1..2) { "no ADTS header for $format" }
        val size = payload + HEADER_BYTES
        require(payload > 0 && size <= MAX_FRAME_BYTES) { "frame of $payload bytes" }
        return byteArrayOf(
            0xFF.toByte(),
            0xF1.toByte(),
            ((AAC_LC - 1 shl 6) or (rate shl 2) or (format.channels shr 2)).toByte(),
            ((format.channels and 3 shl 6) or (size shr 11)).toByte(),
            (size shr 3).toByte(),
            ((size and 7 shl 5) or 0x1F).toByte(),
            0xFC.toByte(),
        )
    }

    /**
     * Hands every whole frame of [file] to [onFrame] (its bytes, how many, which one), up to
     * where it was cut off. Null when it doesn't hold even one.
     */
    fun read(file: File, onFrame: (ByteArray, Int, Long) -> Unit = { _, _, _ -> }): Contents? {
        var format: Format? = null
        var frames = 0L
        val header = ByteArray(HEADER_BYTES)
        val frame = ByteArray(MAX_FRAME_BYTES)
        DataInputStream(BufferedInputStream(file.inputStream(), 64 * 1024)).use { input ->
            while (true) {
                try {
                    input.readFully(header)
                } catch (_: EOFException) {
                    break
                }
                val payload = payloadOf(header) ?: break
                val found = formatOf(header) ?: break
                if (format != null && found != format) break
                try {
                    input.readFully(frame, 0, payload)
                } catch (_: EOFException) {
                    break
                }
                format = found
                onFrame(frame, payload, frames)
                frames++
            }
        }
        return format?.let { Contents(it, frames) }
    }

    private fun payloadOf(header: ByteArray): Int? {
        // The sync word, and a header without a checksum: the only kind written here.
        if (header[0] != 0xFF.toByte() || header[1] != 0xF1.toByte()) return null
        val size = (header[3].toInt() and 3 shl 11) or (header[4].toInt() and 0xFF shl 3) or (header[5].toInt() and 0xFF shr 5)
        return (size - HEADER_BYTES).takeIf { it > 0 }
    }

    private fun formatOf(header: ByteArray): Format? {
        val second = header[2].toInt() and 0xFF
        val rate = RATES.getOrNull(second shr 2 and 0xF) ?: return null
        val channels = (second and 1 shl 2) or (header[3].toInt() and 0xFF shr 6)
        return Format(rate, channels).takeIf { channels in 1..2 }
    }

    /** AAC's own description of [format] (AudioSpecificConfig), which an `.m4a` wants. */
    fun config(format: Format): ByteArray {
        val bits = (AAC_LC shl 11) or (RATES.indexOf(format.sampleRate) shl 7) or (format.channels shl 3)
        return byteArrayOf((bits shr 8).toByte(), bits.toByte())
    }

    /** Writes [adts] as [m4a], without encoding it again. Null when there's no sound in it. */
    @Throws(IOException::class)
    fun wrap(adts: File, m4a: File): Contents? {
        val format = firstFormat(adts) ?: return null
        val muxer = MediaMuxer(m4a.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        try {
            val track = muxer.addTrack(
                MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, format.sampleRate, format.channels).apply {
                    setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
                    setByteBuffer("csd-0", ByteBuffer.wrap(config(format)))
                },
            )
            muxer.start()
            val info = MediaCodec.BufferInfo()
            val contents = read(adts) { bytes, size, index ->
                info.set(0, size, index * SAMPLES_PER_FRAME * 1_000_000L / format.sampleRate, MediaCodec.BUFFER_FLAG_KEY_FRAME)
                muxer.writeSampleData(track, ByteBuffer.wrap(bytes, 0, size), info)
            } ?: return null
            // Writes the index: a failure here (a full phone) must not pass for a finished file.
            muxer.stop()
            return contents
        } catch (e: IllegalStateException) {
            throw IOException("can't write the recording", e)
        } finally {
            runCatching { muxer.release() }
        }
    }

    private fun firstFormat(adts: File): Format? {
        val header = ByteArray(HEADER_BYTES)
        val whole = DataInputStream(adts.inputStream()).use { input ->
            try {
                input.readFully(header)
                true
            } catch (_: EOFException) {
                false
            }
        }
        return if (whole && payloadOf(header) != null) formatOf(header) else null
    }

    private const val AAC_LC = 2
}

/**
 * Writes a recording's frames to [file] as they come. What's a second old has reached the
 * system, so it outlives the app; what's ten seconds old is on the disk, for a flat battery.
 */
internal class AdtsWriter(file: File, private val format: AdtsFile.Format) : Closeable {
    private val out = FileOutputStream(file)
    private val buffered = BufferedOutputStream(out, 32 * 1024)
    private var frames = 0L

    @Throws(IOException::class)
    fun write(frame: ByteBuffer) {
        val size = frame.remaining()
        if (size == 0) return
        buffered.write(AdtsFile.header(size, format))
        val bytes = ByteArray(size)
        frame.get(bytes)
        buffered.write(bytes)
        frames++
        val perSecond = format.sampleRate / AdtsFile.SAMPLES_PER_FRAME
        if (frames % perSecond == 0L) buffered.flush()
        if (frames % (perSecond * 10L) == 0L) runCatching { out.fd.sync() }
    }

    override fun close() {
        buffered.close()
    }
}
