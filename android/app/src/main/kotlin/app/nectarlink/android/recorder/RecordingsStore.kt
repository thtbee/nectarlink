// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

import android.content.Context
import android.util.Log
import app.nectarlink.core.RecordingMarker
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferStatus
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

enum class DeliveryState {
    Idle,
    Waiting,
    Sending,
    Sent,
    Denied,
    Failed,
}

@androidx.compose.runtime.Immutable
data class SavedRecording(
    val id: String,
    val fileName: String,
    val createdAtMs: Long,
    val durationMs: Long,
    val sizeBytes: Long,
    val markers: List<RecordingMarker>,
    val targetPcId: String?,
    val transferId: String? = null,
    val delivery: DeliveryState = DeliveryState.Idle,
) {
    fun file(dir: File): File = dir.resolve(fileName)
}

/**
 * Keeps voice recordings in `filesDir/recordings` with their markers and
 * delivery status to the chosen PC.
 *
 * While one is recorded it's a `.part` file that plays up to where it stops ([AdtsFile]),
 * with its PC and markers beside it. [finish] makes its `.m4a`. One the app never came to
 * finish (killed, battery empty) is finished and listed at the next start.
 */
class RecordingsStore internal constructor(
    private val dir: File,
    private val wrap: (part: File, m4a: File) -> AdtsFile.Contents?,
) {
    constructor(context: Context) : this(context.applicationContext.filesDir.resolve("recordings"), AdtsFile::wrap)

    private val indexFile: File = dir.resolve("recordings.json")
    private val lock = Any()
    private val ioExecutor = java.util.concurrent.Executors.newSingleThreadExecutor { r ->
        Thread(r, "nectarlink-recordings-io").apply { isDaemon = true }
    }

    /** Files being recorded now: not leftovers. Guarded by [lock]. */
    private val underway = mutableSetOf<String>()

    /** Deleted, but Undo still shows: gone from the list, their files not yet. Guarded by [lock]. */
    private val deleted = mutableListOf<SavedRecording>()
    private val _recordings = MutableStateFlow<List<SavedRecording>>(emptyList())
    val recordings: StateFlow<List<SavedRecording>> = _recordings.asStateFlow()

    init {
        ioExecutor.execute {
            dir.mkdirs()
            val loaded = loadDisk()
            val recovered = recover(loaded.map { it.fileName }.toSet())
            synchronized(lock) {
                val current = _recordings.value
                val known = current.map { it.fileName }.toSet()
                _recordings.value = current +
                    (recovered + loaded).filterNot { it.fileName in known }.sortedByDescending { it.createdAtMs }
                // One added before the list was read was saved without the rest.
                if (recovered.isNotEmpty() || current.isNotEmpty()) save()
            }
        }
    }

    fun directory(): File = dir

    /** Waits for what's queued for the disk, and for the save that may queue in turn. */
    internal fun settleForTest() {
        repeat(2) { ioExecutor.submit {}.get() }
    }

    /** Picks a unique `Recording YYYY-MM-DD HH.mm.m4a` (or `(2)`, etc.) in `filesDir/recordings`. */
    fun newRecordingFile(nowMs: Long = System.currentTimeMillis()): File {
        synchronized(lock) {
            dir.mkdirs()
            val stem = "Recording " + SimpleDateFormat("yyyy-MM-dd HH.mm", Locale.US).format(Date(nowMs))
            var n = 1
            while (true) {
                val candidate = dir.resolve(if (n == 1) "$stem.m4a" else "$stem ($n).m4a")
                if (!candidate.exists() && !partOf(candidate).exists() && underway.add(candidate.name)) return candidate
                n++
            }
        }
    }

    /** Where [file]'s sound goes while it's recorded. */
    fun partOf(file: File): File = dir.resolve(file.name + PART)

    /** Keeps whose recording [file] is, and its markers so far, for when the app never comes to finish it. */
    fun note(file: File, pcId: String?, markers: List<RecordingMarker>) {
        runCatching {
            val note = JSONObject().put("markers", markersJson(markers))
            if (pcId != null) note.put("targetPcId", pcId)
            noteOf(file).writeText(note.toString())
        }
    }

    /**
     * Makes [file] from its finished part, and returns how long it is. Null when there's no
     * sound in it, or (a full phone) it can't be written: then the part waits for the next start.
     */
    fun finish(file: File): Long? = try {
        finishPart(file)?.durationMs
    } finally {
        synchronized(lock) { underway -= file.name }
    }

    /** Drops [file], which was never recorded into. */
    fun discard(file: File) {
        partOf(file).delete()
        noteOf(file).delete()
        synchronized(lock) { underway -= file.name }
    }

    private fun noteOf(file: File): File = dir.resolve(file.name + NOTE)

    private fun finishPart(file: File): AdtsFile.Contents? {
        val part = partOf(file)
        val tmp = dir.resolve(file.name + TMP)
        val contents = try {
            wrap(part, tmp)
        } catch (e: IOException) {
            Log.w(TAG, "a recording couldn't be finished; it's tried again at the next start", e)
            tmp.delete()
            return null
        }
        if (contents == null) {
            // Not even one whole frame of sound.
            tmp.delete()
            part.delete()
            noteOf(file).delete()
            return null
        }
        if (!tmp.renameTo(file)) {
            tmp.delete()
            return null
        }
        part.delete()
        noteOf(file).delete()
        return contents
    }

    /**
     * What an earlier run left behind: a recording it never finished, or finished and never
     * listed. Only a file nothing can play is deleted: an `.m4a` from an older version that
     * was cut off, which has no index.
     */
    private fun recover(known: Set<String>): List<SavedRecording> {
        val files = dir.listFiles().orEmpty()
        val busy = synchronized(lock) { underway.toSet() }
        val found = mutableListOf<SavedRecording>()
        for (half in files.filter { it.name.endsWith(M4A + TMP) && it.name.removeSuffix(TMP) !in busy }) half.delete()
        for (part in files.filter { it.name.endsWith(PART) }) {
            val file = dir.resolve(part.name.removeSuffix(PART))
            if (file.name in busy) continue
            val at = part.lastModified()
            val note = readNote(noteOf(file))
            val contents = runCatching { finishPart(file) }.getOrNull() ?: continue
            found += recovered(file, at, contents.durationMs, note)
        }
        for (file in files.filter { it.name.endsWith(M4A) && it.name !in known && it.name !in busy }) {
            if (found.any { it.fileName == file.name }) continue
            if (Mp4Index.isPresent(file)) {
                found += recovered(file, file.lastModified(), Mp4Index.durationMs(file), null)
            } else {
                file.delete()
            }
        }
        if (found.isNotEmpty()) Log.i(TAG, "recovered ${found.size} recordings")
        return found
    }

    private fun recovered(file: File, atMs: Long, durationMs: Long, note: Pair<String?, List<RecordingMarker>>?) =
        SavedRecording(
            id = "rec-$atMs-${file.name.hashCode().toUInt()}",
            fileName = file.name,
            createdAtMs = atMs,
            durationMs = durationMs,
            sizeBytes = file.length(),
            markers = note?.second.orEmpty(),
            targetPcId = note?.first,
        )

    private fun readNote(file: File): Pair<String?, List<RecordingMarker>>? = runCatching {
        val note = JSONObject(file.readText())
        note.optString("targetPcId", "").ifEmpty { null } to markersFrom(note.optJSONArray("markers"))
    }.getOrNull()

    fun get(id: String): SavedRecording? = _recordings.value.firstOrNull { it.id == id }

    fun fileFor(recording: SavedRecording): File = recording.file(dir)

    fun add(
        file: File,
        durationMs: Long,
        markers: List<RecordingMarker>,
        targetPcId: String?,
        waiting: Boolean,
    ): SavedRecording {
        synchronized(lock) {
            val rec = SavedRecording(
                id = "rec-${System.currentTimeMillis()}-${file.name.hashCode().toUInt()}",
                fileName = file.name,
                createdAtMs = System.currentTimeMillis(),
                durationMs = durationMs.coerceAtLeast(0L),
                sizeBytes = file.length().coerceAtLeast(0L),
                markers = markers,
                targetPcId = targetPcId,
                transferId = null,
                delivery = when {
                    targetPcId == null -> DeliveryState.Idle
                    waiting -> DeliveryState.Waiting
                    else -> DeliveryState.Sending
                },
            )
            val updated = listOf(rec) + _recordings.value.filterNot { it.fileName == file.name }
            _recordings.value = updated
            save()
            return rec
        }
    }

    /** Takes a recording off the list. Its file stays until [purge], so [restore] can bring it back. */
    fun delete(id: String) {
        synchronized(lock) {
            val target = get(id) ?: return
            deleted += target
            _recordings.value = _recordings.value.filterNot { it.id == id }
            save()
        }
    }

    /** Undoes [delete]. */
    fun restore(id: String) {
        synchronized(lock) {
            val target = deleted.firstOrNull { it.id == id } ?: return
            deleted -= target
            _recordings.value = (_recordings.value + target).sortedByDescending { it.createdAtMs }
            save()
        }
    }

    /** Deletes a [delete]d recording's file for good. One the app never came to is purged at the next start. */
    fun purge(id: String) {
        synchronized(lock) {
            val target = deleted.firstOrNull { it.id == id } ?: return
            deleted -= target
            ioExecutor.execute { runCatching { target.file(dir).delete() } }
            save()
        }
    }

    /** Writes the list as it is now. Call with [lock] held. */
    private fun save() {
        val listed = _recordings.value
        val gone = deleted.map { it.fileName }
        ioExecutor.execute { saveDisk(listed, gone) }
    }

    fun updateDelivery(
        id: String,
        pcId: String?,
        transferId: String?,
        delivery: DeliveryState,
    ) {
        synchronized(lock) {
            val current = _recordings.value
            val updated = current.map { rec ->
                if (rec.id == id) {
                    rec.copy(targetPcId = pcId, transferId = transferId, delivery = delivery)
                } else {
                    rec
                }
            }
            if (updated == current) return
            _recordings.value = updated
            save()
        }
    }

    fun onTransferEvent(transfer: Transfer, pcOnline: Boolean) {
        synchronized(lock) {
            val current = _recordings.value
            if (current.none { it.transferId == transfer.id }) return
            val updated = current.map { rec ->
                if (rec.transferId != transfer.id) return@map rec
                val nextDelivery = when (val status = transfer.status) {
                    is TransferStatus.Waiting, is TransferStatus.Requested, is TransferStatus.Paused -> DeliveryState.Waiting
                    is TransferStatus.Running -> DeliveryState.Sending
                    is TransferStatus.Done -> DeliveryState.Sent
                    is TransferStatus.Cancelled -> DeliveryState.Idle
                    is TransferStatus.Failed -> when (status.reason) {
                        "denied" -> DeliveryState.Denied
                        "unreachable" -> if (!pcOnline) DeliveryState.Waiting else DeliveryState.Failed
                        else -> if (!pcOnline) DeliveryState.Waiting else DeliveryState.Failed
                    }
                }
                rec.copy(delivery = nextDelivery)
            }
            if (updated == current) return
            _recordings.value = updated
            save()
        }
    }

    /** Recordings queued for `pcId` while it was offline. */
    fun waitingForPc(pcId: String): List<SavedRecording> =
        _recordings.value.filter { it.targetPcId == pcId && it.delivery == DeliveryState.Waiting }

    private fun loadDisk(): List<SavedRecording> {
        if (!indexFile.exists()) return emptyList()
        return runCatching {
            val arr = JSONArray(indexFile.readText())
            buildList {
                for (i in 0 until arr.length()) {
                    val obj = arr.optJSONObject(i) ?: continue
                    val fileName = obj.optString("fileName", "")
                    if (fileName.isEmpty()) continue
                    val file = dir.resolve(fileName)
                    if (!file.exists()) continue
                    if (obj.optBoolean("deleted")) {
                        // The app closed while Undo still showed.
                        file.delete()
                        continue
                    }
                    val markers = markersFrom(obj.optJSONArray("markers"))
                    val delivery = runCatching {
                        DeliveryState.valueOf(obj.optString("delivery", DeliveryState.Idle.name))
                    }.getOrDefault(DeliveryState.Idle)
                    add(
                        SavedRecording(
                            id = obj.optString("id", "rec-$i"),
                            fileName = fileName,
                            createdAtMs = obj.optLong("createdAtMs", file.lastModified()),
                            durationMs = obj.optLong("durationMs", 0L),
                            sizeBytes = file.length(),
                            markers = markers,
                            targetPcId = obj.optString("targetPcId", "").ifEmpty { null },
                            transferId = obj.optString("transferId", "").ifEmpty { null },
                            delivery = delivery,
                        ),
                    )
                }
            }
        }.getOrDefault(emptyList())
    }

    private fun markersFrom(from: JSONArray?): List<RecordingMarker> = buildList {
        for (j in 0 until (from?.length() ?: 0)) {
            val m = from?.optJSONObject(j) ?: continue
            val atMs = m.optLong("atMs", -1L)
            if (atMs < 0L) continue
            add(RecordingMarker(atMs = atMs.toULong(), label = m.optString("label", "").trim().ifEmpty { null }))
        }
    }

    private fun markersJson(markers: List<RecordingMarker>): JSONArray {
        val arr = JSONArray()
        for (m in markers) {
            arr.put(
                JSONObject().apply {
                    put("atMs", m.atMs.toLong())
                    if (m.label != null) put("label", m.label)
                },
            )
        }
        return arr
    }

    private fun saveDisk(items: List<SavedRecording>, gone: List<String>) {
        runCatching {
            dir.mkdirs()
            val arr = JSONArray()
            for (rec in items) {
                arr.put(
                    JSONObject().apply {
                        put("id", rec.id)
                        put("fileName", rec.fileName)
                        put("createdAtMs", rec.createdAtMs)
                        put("durationMs", rec.durationMs)
                        put("sizeBytes", rec.sizeBytes)
                        put("markers", markersJson(rec.markers))
                        if (rec.targetPcId != null) put("targetPcId", rec.targetPcId)
                        if (rec.transferId != null) put("transferId", rec.transferId)
                        put("delivery", rec.delivery.name)
                    },
                )
            }
            for (name in gone) arr.put(JSONObject().put("fileName", name).put("deleted", true))
            val tmp = dir.resolve("recordings.json.tmp")
            tmp.writeText(arr.toString())
            if (!tmp.renameTo(indexFile)) {
                indexFile.writeText(arr.toString())
                tmp.delete()
            }
        }
    }

    private companion object {
        const val TAG = "RecordingsStore"
        const val M4A = ".m4a"
        const val PART = ".part"
        const val NOTE = ".note"
        const val TMP = ".tmp"
    }
}
