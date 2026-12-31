// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.storage

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** What [PickedFolderSwap] needs from a picked folder. Every failure is an [IOException]. */
internal interface PickedDocs {
    /** Makes an empty file and returns its ID. The folder may give it another name. */
    fun create(parentId: String, name: String): String

    /** Renames a file and returns its ID, which may be a new one. */
    fun rename(id: String, name: String): String

    /** Moves a file to another folder and returns its ID, which may be a new one. */
    fun move(id: String, fromParentId: String, toParentId: String): String

    fun delete(id: String)

    fun name(id: String): String

    /** How many bytes the file really holds. */
    fun length(id: String): Long

    fun read(id: String): InputStream

    /** Replaces the file's content, and returns only once it's on the disk. */
    fun write(id: String, from: InputStream)
}

/**
 * Puts files in a picked folder so that neither the file that was there nor the new
 * one is lost: the new content is written beside it and its length checked, the old
 * file is moved aside, the new one takes its name, and only then does the old one go.
 * When a step fails, the old file goes back.
 *
 * It never renames onto a file that's there: folders differ in what they make of that
 * (some refuse it, Android's own makes `notes (1).txt`). A folder that can't rename at
 * all has the old content copied beside it first, then the file written over.
 */
internal class PickedFolderSwap(
    private val docs: PickedDocs,
    private val newId: () -> String = { UUID.randomUUID().toString() },
    private val settle: () -> Unit = { Thread.sleep(300) },
) {
    /** A file whose ID follows it through renames and moves. */
    private class Doc(var id: String)

    /** Saves [size] bytes from [open] as [name], over [existingId] when there is one. Returns the file's ID. */
    fun save(parentId: String, name: String, existingId: String?, size: Long, open: () -> InputStream): String {
        val part = writeNew(parentId, partName(name), size, open)
        if (existingId == null) {
            if (renamed(part, name, exact = false)) return part.id
            deleteQuietly(part)
            return writeNew(parentId, name, size, open).id
        }
        val existing = Doc(existingId)
        if (!renamed(existing, oldName(name), exact = false)) {
            // Room for the old content, which is copied next.
            deleteQuietly(part)
            overwrite(parentId, name, existing, size, open)
            return existing.id
        }
        putInPlace(part, existing, name) { deleteQuietly(part) }
        return part.id
    }

    /**
     * Moves the file [id] over the file [existingId], as [name]. When it fails both
     * files are where they were.
     */
    fun moveOver(id: String, fromParentId: String, toParentId: String, existingId: String, name: String) {
        val moving = Doc(id)
        val existing = Doc(existingId)
        if (!renamed(existing, oldName(name), exact = false)) {
            overwrite(toParentId, name, existing, docs.length(id)) { docs.read(id) }
            deleteQuietly(moving)
            return
        }
        val firstName: String
        try {
            firstName = docs.name(id)
            // Only now: the two may have the same name, and one folder can't hold both.
            if (fromParentId != toParentId) moving.id = docs.move(id, fromParentId, toParentId)
        } catch (e: IOException) {
            throw IOException("${e.message}${putBack(existing, name)}", e)
        }
        putInPlace(moving, existing, name) {
            runCatching { if (docs.name(moving.id) != firstName) moving.id = docs.rename(moving.id, firstName) }
            if (fromParentId != toParentId) {
                runCatching { moving.id = docs.move(moving.id, toParentId, fromParentId) }
            }
        }
    }

    /**
     * Clears up what the app's end left of earlier saves in a folder with these [children]
     * (ID to name): unfinished copies go, and an old file that was moved aside gets its
     * name back. When something has that, it gets a number: nobody can say whether that's
     * the new file or another one, and this may be the only copy of the old. A long name
     * comes back as much of it as was kept. Whether anything changed.
     */
    fun tidy(children: List<Pair<String, String>>): Boolean {
        val taken = children.mapTo(HashSet()) { (_, name) -> PhoneStorage.nameKey(name) }
        var changed = false
        for ((id, name) in children) {
            val (kind, save, end) = LEFTOVER.matchEntire(name)?.destructured ?: continue
            // One going on right now.
            if (save in started) continue
            if (kind == "part") {
                deleteQuietly(Doc(id))
                changed = true
            } else {
                val free = freeName(end, taken) ?: continue
                changed = renamed(Doc(id), free, exact = false) || changed
            }
        }
        return changed
    }

    /** Gives [new] its [name] now that [old] is aside, or puts [old] back and throws. */
    private fun putInPlace(new: Doc, old: Doc, name: String, undoNew: () -> Unit) {
        if (renamed(new, name, exact = true)) {
            deleteQuietly(old)
            return
        }
        // First, as it may stand in the old file's place by now.
        undoNew()
        throw IOException("can't put the copy in place${putBack(old, name)}")
    }

    /** Gives [old] its [name] back. What to add to the error when that fails too, else nothing. */
    private fun putBack(old: Doc, name: String): String =
        if (renamed(old, name, exact = true)) "" else keptAs(old)

    /** Writes over [existing], with its old content kept beside it until the new one is checked. */
    private fun overwrite(parentId: String, name: String, existing: Doc, size: Long, open: () -> InputStream) {
        val oldSize = docs.length(existing.id)
        val old = try {
            writeNew(parentId, oldName(name), oldSize) { docs.read(existing.id) }
        } catch (e: IOException) {
            throw IOException("can't keep the file there while replacing it: ${e.message}", e)
        }
        try {
            writeChecked(existing.id, size, open)
        } catch (e: IOException) {
            val restored = runCatching { writeChecked(existing.id, oldSize) { docs.read(old.id) } }.isSuccess
            val kept = if (restored) "" else keptAs(old)
            if (restored) deleteQuietly(old)
            throw IOException("can't write over the file there: ${e.message}$kept", e)
        }
        deleteQuietly(old)
    }

    private fun keptAs(old: Doc): String {
        val name = runCatching { docs.name(old.id) }.getOrNull() ?: old.id
        return "; the file that was there is kept as $name"
    }

    /** A new, complete file, or none. */
    private fun writeNew(parentId: String, name: String, size: Long, open: () -> InputStream): Doc {
        val doc = Doc(docs.create(parentId, name))
        try {
            writeChecked(doc.id, size, open)
        } catch (e: IOException) {
            deleteQuietly(doc)
            throw e
        }
        return doc
    }

    private fun writeChecked(id: String, size: Long, open: () -> InputStream) {
        open().use { docs.write(id, it) }
        var written = docs.length(id)
        // A folder app that takes the bytes through a pipe may still be writing the last ones.
        repeat(3) {
            if (written == size) return
            settle()
            written = docs.length(id)
        }
        if (written != size) throw IOException("only $written of $size bytes were saved")
    }

    /**
     * Whether [doc] has [name] now. With [exact] any other name the folder chose
     * (`notes (1).txt`) is a failure; [doc] follows the file either way.
     */
    private fun renamed(doc: Doc, name: String, exact: Boolean): Boolean {
        try {
            doc.id = docs.rename(doc.id, name)
        } catch (_: IOException) {
            return false
        }
        if (!exact) return true
        return try {
            PhoneStorage.nameKey(docs.name(doc.id)) == PhoneStorage.nameKey(storableName(name))
        } catch (_: IOException) {
            false
        }
    }

    private fun deleteQuietly(doc: Doc) {
        runCatching { docs.delete(doc.id) }
    }

    // `.nectarlink` keeps them out of what the PC sees; the name at the end says whose they are.
    private fun partName(name: String) = ".nectarlink-part-${startedId()}-${shortened(name)}"

    private fun oldName(name: String) = ".nectarlink-old-${startedId()}-${shortened(name)}"

    private fun startedId(): String = newId().also { started += it }

    companion object {
        /** The IDs of saves begun since the app started. Any other is left from before. */
        private val started = ConcurrentHashMap.newKeySet<String>()

        private val LEFTOVER = Regex("""\.nectarlink-(part|old)-([0-9a-f-]{36})-(.+)""", RegexOption.DOT_MATCHES_ALL)
        private const val SHORTENED_TO = 60

        /** [end], or with a number when that's [taken], where it's added. */
        private fun freeName(end: String, taken: MutableSet<String>): String? {
            // Where a long name was cut, a dot would hide the file.
            val name = if (end.length < SHORTENED_TO - 1) end else end.trimStart('.', ' ').ifEmpty { return null }
            val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
            val names = sequenceOf(name) + (1..99).asSequence().map { "${name.take(dot)} ($it)${name.drop(dot)}" }
            return names.firstOrNull { taken.add(PhoneStorage.nameKey(it)) }
        }

        /** The end of a name, short enough to fit behind a prefix and an ID in 255 bytes. */
        private fun shortened(name: String): String {
            var tail = name.takeLast(SHORTENED_TO)
            if (tail.first().isLowSurrogate()) tail = tail.drop(1)
            return tail
        }

        /** The name Android's own folders give a file: characters a FAT disk can't hold become `_`. */
        internal fun storableName(name: String): String =
            name.map { c -> if (c in "\"*/:<>?\\|" || c.code < 0x20 || c.code == 0x7f) '_' else c }.joinToString("")
    }
}

/**
 * Runs [block], which asks a folder app. Those throw whatever they like across the call, with
 * the document's name in it, and the message goes to the PC and its log: it says [what] didn't
 * work and the kind of failure, never the app's own words.
 */
internal inline fun <T> askFolderApp(what: String, block: () -> T): T = try {
    block()
} catch (e: FileNotFoundException) {
    throw IOException("$what: ${e.javaClass.simpleName}", e)
} catch (e: IOException) {
    throw e
} catch (e: RuntimeException) {
    throw IOException("$what: ${e.javaClass.simpleName}", e)
}

/** A folder picked in Android's folder picker, under [treeUri]. */
internal class TreeDocs(private val resolver: ContentResolver, private val treeUri: Uri) : PickedDocs {
    private fun uri(id: String): Uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, id)

    private inline fun <T> io(what: String, block: () -> T): T = askFolderApp(what, block)

    override fun create(parentId: String, name: String): String = io("can't create a file") {
        val made = DocumentsContract.createDocument(resolver, uri(parentId), "application/octet-stream", name)
            ?: throw IOException("can't create a file")
        DocumentsContract.getDocumentId(made)
    }

    override fun rename(id: String, name: String): String = io("can't rename") {
        val renamed = DocumentsContract.renameDocument(resolver, uri(id), name) ?: throw IOException("can't rename")
        DocumentsContract.getDocumentId(renamed)
    }

    override fun move(id: String, fromParentId: String, toParentId: String): String = io("can't move") {
        val moved = DocumentsContract.moveDocument(resolver, uri(id), uri(fromParentId), uri(toParentId))
            ?: throw IOException("can't move")
        DocumentsContract.getDocumentId(moved)
    }

    override fun delete(id: String): Unit = io("can't delete") {
        if (!DocumentsContract.deleteDocument(resolver, uri(id))) throw IOException("can't delete")
    }

    override fun name(id: String): String = io("can't read the name") {
        resolver.query(uri(id), arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        } ?: throw IOException("can't read the name")
    }

    override fun length(id: String): Long = io("can't read the length") {
        // From the file, not the folder's own list, which can lag behind.
        val stat = resolver.openFileDescriptor(uri(id), "r")?.use { it.statSize } ?: -1L
        if (stat >= 0L) return@io stat
        // No plain file behind it: count.
        read(id).use { input ->
            val buffer = ByteArray(64 * 1024)
            var total = 0L
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                total += n
            }
            total
        }
    }

    override fun read(id: String): InputStream = io("can't open the file") {
        resolver.openInputStream(uri(id)) ?: throw IOException("can't open the file")
    }

    override fun write(id: String, from: InputStream): Unit = io("can't write") {
        val target = resolver.openFileDescriptor(uri(id), "wt") ?: throw IOException("can't open the file")
        target.use { pfd ->
            from.copyTo(FileOutputStream(pfd.fileDescriptor), 64 * 1024)
            // A full disk may only show up here.
            try {
                Os.fsync(pfd.fileDescriptor)
            } catch (e: ErrnoException) {
                // A pipe to a folder app has nothing to sync.
                if (e.errno != OsConstants.EINVAL) throw IOException("can't write: ${e.message}", e)
            }
            // Says so when the folder app reported a failure of its own.
            if (pfd.canDetectErrors()) {
                try {
                    pfd.checkError()
                } catch (e: IOException) {
                    throw IOException("can't write: ${e.javaClass.simpleName}", e)
                }
            }
        }
    }
}
