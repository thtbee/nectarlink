// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.content.Context
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

/**
 * Transfers whose files arrived and that the user hasn't been told of yet: written down
 * before files in the app's cache are copied to Downloads, and forgotten once that's
 * done. So a copy that fails, or the app ending in the middle of one, can be made up
 * for later ("Try again" on the notification, or the app's next start).
 */
internal object UnsavedFiles {
    /** Where [Transfer.id] is written down. The ID is the sender's, so it isn't used as a name. */
    private fun entry(context: Context, id: String): File =
        File(dir(context), UUID.nameUUIDFromBytes(id.toByteArray()).toString() + ".json")

    private fun dir(context: Context): File = context.noBackupFilesDir.resolve("unsaved")

    fun add(context: Context, transfer: Transfer, pcName: String) {
        val saved = (transfer.status as? TransferStatus.Done)?.saved ?: return
        val json = JSONObject()
            .put("id", transfer.id)
            .put("device", transfer.deviceId)
            .put("pc", pcName)
            .put("names", JSONArray(transfer.names))
            .put("files", transfer.files.toLong())
            .put("total", transfer.total.toLong())
            .put("recording", transfer.recording)
            .put("saved", JSONArray(saved))
        runCatching {
            dir(context).mkdirs()
            entry(context, transfer.id).writeText(json.toString())
        }
    }

    fun remove(context: Context, id: String) {
        entry(context, id).delete()
    }

    /** Transfer [id] and its PC's name, or null when nothing of it is left to save. */
    fun get(context: Context, id: String): Pair<Transfer, String>? = read(entry(context, id))

    /** Every transfer with files left to save. Those whose files are gone are forgotten. */
    fun all(context: Context): List<Pair<Transfer, String>> =
        dir(context).listFiles().orEmpty().mapNotNull(::read)

    private fun read(file: File): Pair<Transfer, String>? {
        if (!file.isFile) return null
        val entry = runCatching {
            val json = JSONObject(file.readText())
            val left = json.getJSONArray("saved").strings().filter { File(it).exists() }
            if (left.isEmpty()) return@runCatching null
            val total = json.getLong("total").toULong()
            // Never opened or shared by itself any more: it's late, and nobody asked just now.
            Transfer(
                id = json.getString("id"),
                deviceId = json.getString("device"),
                direction = TransferDirection.INCOMING,
                names = json.getJSONArray("names").strings(),
                files = json.getLong("files").toUInt(),
                total = total,
                done = total,
                status = TransferStatus.Done(saved = left),
                recording = json.getBoolean("recording"),
                markers = emptyList(),
                openOnArrival = false,
                shareOnArrival = false,
            ) to json.getString("pc")
        }.getOrNull()
        if (entry == null) file.delete()
        return entry
    }

    private fun JSONArray.strings(): List<String> = List(length()) { getString(it) }
}
