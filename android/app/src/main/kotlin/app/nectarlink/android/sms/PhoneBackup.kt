// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.sms

import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.provider.CallLog
import android.util.Log
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.core.BackupPage
import app.nectarlink.core.BackupPartChunk
import app.nectarlink.core.BackupPartRow
import app.nectarlink.core.BackupRow
import app.nectarlink.core.BackupSet
import java.io.ByteArrayOutputStream
import java.io.InputStream

/**
 * A PC's backup of this phone's texts, picture messages and call history
 * (docs/protocol/backup.md, #755): whole rows, every column Android has, in the
 * order of their numbers. Only reads: nothing here writes to or deletes from the
 * phone. Needs the permission the phone already asks for to show texts on a PC
 * (or calls, for the call history); without it a set isn't [BackupPage.readable].
 */
internal object PhoneBackup {
    private const val TAG = "PhoneBackup"
    private val SMS: Uri by lazy { Uri.parse("content://sms") }
    private val MMS: Uri by lazy { Uri.parse("content://mms") }
    private val MMS_PARTS: Uri by lazy { Uri.parse("content://mms/part") }

    fun rows(context: Context, set: BackupSet, after: Long, limit: Int): BackupPage? {
        val readable = when (set) {
            BackupSet.SMS, BackupSet.MMS -> PhoneSms.canRead(context)
            BackupSet.CALLS -> PhoneCalls.canReadLog(context)
        }
        if (!readable) return BackupPage(readable = false, rows = emptyList())
        return try {
            val resolver = context.contentResolver
            val uri = when (set) {
                BackupSet.SMS -> SMS
                BackupSet.MMS -> MMS
                BackupSet.CALLS -> CallLog.Calls.CONTENT_URI
            }
            val rows = mutableListOf<BackupRow>()
            // Sorted by number, read only as far as a page: the messages store doesn't take a LIMIT everywhere.
            resolver.query(uri, null, "_id > ?", arrayOf(after.toString()), "_id ASC")?.use { c ->
                val idColumn = c.getColumnIndex("_id")
                if (idColumn < 0) return@use
                while (rows.size < limit && c.moveToNext()) {
                    val id = c.getLong(idColumn)
                    if (id <= after) continue
                    val cols = columnsOf(c)
                    rows += if (set == BackupSet.MMS) {
                        BackupRow(id = id, cols = cols, addrs = mmsAddrs(context, id), parts = mmsParts(context, id))
                    } else {
                        BackupRow(id = id, cols = cols, addrs = emptyList(), parts = emptyList())
                    }
                }
            }
            BackupPage(readable = true, rows = rows)
        } catch (e: SecurityException) {
            Log.w(TAG, "may not read ${set.name.lowercase()} for a backup: ${e.javaClass.name}")
            BackupPage(readable = false, rows = emptyList())
        } catch (e: Exception) {
            Log.w(TAG, "can't read ${set.name.lowercase()} for a backup: ${e.javaClass.name}")
            null
        }
    }

    /** The part a PC is reading piece by piece, left open where the last piece ended. */
    private class OpenPart(val id: Long, val size: Long, val input: InputStream, var position: Long)

    private val partLock = Any()
    private var openPart: OpenPart? = null

    /**
     * A picture message part's whole size and up to [max] of its bytes from [offset]; null when it can't be read.
     * The PC asks for a part's pieces in order, so the part stays open between them: it's opened (and its size
     * found) once per part, not once per piece.
     */
    fun part(context: Context, id: Long, offset: Long, max: Int): BackupPartChunk? {
        if (id <= 0 || offset < 0 || !PhoneSms.canRead(context)) return null
        return piece(id, offset, max) { openPartAt(context, id) }
    }

    /**
     * [part], with opening the part left to [open]: its whole size and its bytes from the start, or null when
     * it can't be read. Reuses the part left open by the last piece when this one starts at or after it.
     */
    internal fun piece(id: Long, offset: Long, max: Int, open: () -> Pair<Long, InputStream>?): BackupPartChunk? =
        synchronized(partLock) {
            try {
                val current = openPart?.takeIf { it.id == id && it.position <= offset } ?: run {
                    closePart()
                    val (size, input) = open() ?: return@synchronized null
                    OpenPart(id = id, size = size, input = input, position = 0).also { openPart = it }
                }
                val length = chunkLength(current.size, offset, max)
                val data = readRange(current.input, offset - current.position, length)
                current.position = offset + data.size
                // Done with it at its end, or when it ended early.
                if (data.size < length || current.position >= current.size) closePart()
                BackupPartChunk(size = current.size.toULong(), data = data)
            } catch (e: Exception) {
                closePart()
                Log.w(TAG, "can't read a picture message's part for a backup: ${e.javaClass.name}")
                null
            }
        }

    /** Part [id]'s whole size and its bytes from the start; null when it can't be read. */
    private fun openPartAt(context: Context, id: Long): Pair<Long, InputStream>? {
        val uri = Uri.parse("content://mms/part/$id")
        val resolver = context.contentResolver
        val size = resolver.openAssetFileDescriptor(uri, "r")?.use { it.length.takeIf { n -> n >= 0 } }
            ?: resolver.openInputStream(uri)?.use { input -> countBytes(input) }
            ?: return null
        val input = resolver.openInputStream(uri) ?: return null
        return size to input
    }

    private fun closePart() {
        val current = openPart ?: return
        openPart = null
        try {
            current.input.close()
        } catch (_: Exception) {
            // Done with it either way.
        }
    }

    private fun mmsAddrs(context: Context, message: Long): List<Map<String, String>> =
        context.contentResolver.query(Uri.parse("content://mms/$message/addr"), null, null, null, "_id ASC")?.use { c ->
            buildList { while (c.moveToNext() && size < MAX_ENTRIES) add(columnsOf(c)) }
        }.orEmpty()

    private fun mmsParts(context: Context, message: Long): List<BackupPartRow> =
        context.contentResolver.query(MMS_PARTS, null, "mid = ?", arrayOf(message.toString()), "_id ASC")?.use { c ->
            val idColumn = c.getColumnIndex("_id")
            buildList {
                while (idColumn >= 0 && c.moveToNext() && size < MAX_ENTRIES) {
                    add(BackupPartRow(id = c.getLong(idColumn), cols = columnsOf(c)))
                }
            }
        }.orEmpty()

    /** The row's columns that hold something, as text; pictures kept in a column (blobs) are left out. */
    private fun columnsOf(c: Cursor): Map<String, String> {
        val names = c.columnNames
        val values = arrayOfNulls<String>(names.size)
        for (i in names.indices) {
            values[i] = when (c.getType(i)) {
                Cursor.FIELD_TYPE_NULL, Cursor.FIELD_TYPE_BLOB -> null
                else -> c.getString(i)
            }
        }
        return columns(names, values)
    }

    /** [names] with their [values], without the empty ones and without overlong ones the protocol refuses. */
    internal fun columns(names: Array<String>, values: Array<String?>): Map<String, String> {
        val out = sortedMapOf<String, String>()
        for (i in names.indices) {
            val name = names[i]
            val value = values.getOrNull(i) ?: continue
            if (value.isEmpty() || name.isEmpty() || name.toByteArray().size > MAX_COLUMN_NAME) continue
            if (value.toByteArray().size > MAX_VALUE_BYTES) continue
            if (out.size >= MAX_COLUMNS) break
            out[name] = value
        }
        return out
    }

    /** How many bytes of a [size]-byte part a piece from [offset] holds: at most [max], none past the end. */
    internal fun chunkLength(size: Long, offset: Long, max: Int): Int =
        (size - offset).coerceIn(0L, max.coerceAtLeast(0).toLong()).toInt()

    private fun countBytes(input: java.io.InputStream): Long {
        val buffer = ByteArray(64 * 1024)
        var total = 0L
        while (true) {
            val n = input.read(buffer)
            if (n < 0) return total
            total += n
        }
    }

    /** [length] bytes of [input] from [offset] (fewer if it ends first). */
    internal fun readRange(input: java.io.InputStream, offset: Long, length: Int): ByteArray {
        var toSkip = offset
        while (toSkip > 0) {
            val skipped = input.skip(toSkip)
            if (skipped <= 0) {
                if (input.read() < 0) return ByteArray(0)
                toSkip -= 1
            } else {
                toSkip -= skipped
            }
        }
        val out = ByteArrayOutputStream(length)
        val buffer = ByteArray(64 * 1024)
        while (out.size() < length) {
            val n = input.read(buffer, 0, minOf(buffer.size, length - out.size()))
            if (n < 0) break
            out.write(buffer, 0, n)
        }
        return out.toByteArray()
    }

    // The protocol's bounds (docs/protocol/backup.md); the core cuts anything past them too.
    private const val MAX_COLUMNS = 128
    private const val MAX_COLUMN_NAME = 64
    private const val MAX_VALUE_BYTES = 256 * 1024
    private const val MAX_ENTRIES = 64
}
