// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

import java.io.File
import java.io.RandomAccessFile

/**
 * An MP4 file's index (its `moov` box), written only when the file is closed. Without
 * it nothing can play the file: the frames in it can't be told apart.
 */
internal object Mp4Index {
    /** Whether [file] has its index. True as well when it can't be read: then nobody knows. */
    fun isPresent(file: File): Boolean = runCatching { find(file) != null }.getOrDefault(true)

    /** How long [file] plays, from its index; 0 when it doesn't say. */
    fun durationMs(file: File): Long = runCatching {
        val at = find(file)
        if (at == null) 0L else RandomAccessFile(file, "r").use { f -> durationAt(f, at) }
    }.getOrDefault(0L)

    private fun durationAt(f: RandomAccessFile, moov: Long): Long {
        // The movie header (`mvhd`) comes first in it.
        f.seek(moov + 12)
        if (f.readInt() != MVHD) return 0L
        val version = f.readInt() ushr 24
        f.skipBytes(if (version == 1) 16 else 8)
        val scale = f.readInt().toLong() and 0xFFFFFFFFL
        val length = if (version == 1) f.readLong() else f.readInt().toLong() and 0xFFFFFFFFL
        return if (scale > 0L && length > 0L) length * 1_000L / scale else 0L
    }

    /** Where the index starts, or null when the file ends without one. */
    private fun find(file: File): Long? = RandomAccessFile(file, "r").use { f -> findIn(f) }

    private fun findIn(f: RandomAccessFile): Long? {
        val end = f.length()
        var at = 0L
        while (at + 8 <= end) {
            f.seek(at)
            val short = f.readInt().toLong() and 0xFFFFFFFFL
            val type = f.readInt()
            val size = when (short) {
                0L -> end - at
                1L -> if (at + 16 <= end) f.readLong() else return null
                else -> short
            }
            if (size < 8 || at + size > end) return null
            if (type == MOOV) return at
            at += size
        }
        return null
    }

    private const val MOOV = 0x6D6F6F76
    private const val MVHD = 0x6D766864
}
