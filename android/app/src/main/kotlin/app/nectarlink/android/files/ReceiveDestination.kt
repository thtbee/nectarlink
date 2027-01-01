// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.edit
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.storage.PickedDocs
import app.nectarlink.android.storage.PickedFolderSwap
import app.nectarlink.android.storage.TreeDocs
import java.io.File
import java.io.IOException

/**
 * The folder the user picked for received files (#1773), instead of
 * Download/Nectarlink. On the phone's own storage, where Android lets the app
 * write by path, the core receives straight into it ([direct]). Any other, such
 * as one on an SD card, gets its files copied through the permission that came
 * with the pick ([saver]). When neither works, they go to Download/Nectarlink
 * ([ReceivedFiles.publish]).
 *
 * It stays on this phone: the permission is worth nothing on another one.
 */
internal object ReceiveDestination {
    internal const val PREFS = "receive_folder"
    internal const val TREE = "tree"
    internal const val LABEL = "label"
    internal const val TREES = "trees"
    internal const val TOLD = "told"

    /** A folder the user picked, and its name for people ([label]). */
    data class Picked(val tree: Uri, val label: String)

    private const val GRANT = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The picked folder, or `null` for Download/Nectarlink. */
    fun chosen(context: Context): Uri? = prefs(context).getString(TREE, null)?.let(Uri::parse)

    /** The folder picked now, or `null` for Download/Nectarlink. */
    fun current(context: Context): Picked? = chosen(context)?.let { Picked(it, label(context).orEmpty()) }

    /** The picked folder's name for people (`Documents/From PC`, `SD card/Films`), or `null` for Download/Nectarlink. */
    fun label(context: Context): String? = prefs(context).getString(LABEL, null)

    /**
     * Every folder picked so far. Their permissions are kept: files saved there
     * still open from the Timeline and the chat through them.
     */
    fun trees(context: Context): Set<String> = prefs(context).getStringSet(TREES, null).orEmpty()

    /** Saves received files in [tree] from now on, or (`null`) in Download/Nectarlink. */
    fun choose(context: Context, tree: Uri?) {
        val picked = tree?.takeIf {
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || pathOf(it) != ReceivedFolder.DEFAULT_FOLDER
        }
        if (picked == null) {
            prefs(context).edit {
                remove(TREE)
                remove(LABEL)
                remove(TOLD)
            }
            return
        }
        runCatching { context.contentResolver.takePersistableUriPermission(picked, GRANT) }
        prefs(context).edit {
            putString(TREE, picked.toString())
            putString(LABEL, nameOf(context, picked))
            putStringSet(TREES, trees(context) + picked.toString())
            remove(TOLD)
        }
    }

    private fun pathOf(tree: Uri): String? =
        runCatching { pathIn(tree.authority, DocumentsContract.getTreeDocumentId(tree)) }.getOrNull()

    /**
     * Where a picked folder is on the phone's own storage (`Documents/From PC`,
     * empty for all of it), or `null` when it's elsewhere: an SD card, or
     * another app's folder.
     */
    internal fun pathIn(authority: String?, documentId: String): String? {
        if (authority != ReceivedFolder.STORAGE_AUTHORITY) return null
        val inside = documentId.substringAfter(':', "").trim('/')
        if (inside.split('/').any { it == ".." || it == "." }) return null
        return when (documentId.substringBefore(':', "")) {
            "primary" -> inside
            // The Documents shortcut some phones' pickers have.
            "home" -> if (inside.isEmpty()) "Documents" else "Documents/$inside"
            else -> null
        }
    }

    /** What to call a folder at [path] in the storage named [volume]; without a [volume], [path] says it all. */
    internal fun labelFor(volume: String?, path: String): String =
        listOfNotNull(volume, path.trim('/')).filter { it.isNotEmpty() }.joinToString("/")

    private fun nameOf(context: Context, tree: Uri): String {
        val id = runCatching { DocumentsContract.getTreeDocumentId(tree) }.getOrNull() ?: return tree.toString()
        pathIn(tree.authority, id)?.takeIf { it.isNotEmpty() }?.let { return it }
        if (tree.authority == ReceivedFolder.STORAGE_AUTHORITY) {
            val volume = id.substringBefore(':')
            return labelFor(volumeName(context, volume) ?: volume, id.substringAfter(':', ""))
        }
        return runCatching {
            TreeDocs(context.contentResolver, tree).name(id)
        }.getOrNull()?.takeIf { it.isNotBlank() } ?: id.substringAfterLast('/').substringAfterLast(':')
    }

    private fun volumeName(context: Context, id: String): String? = runCatching {
        val manager = context.getSystemService(StorageManager::class.java)
        val volume = if (id == "primary") {
            manager.primaryStorageVolume
        } else {
            manager.storageVolumes.firstOrNull { it.uuid.equals(id, ignoreCase = true) }
        }
        volume?.getDescription(context)?.takeIf { it.isNotBlank() }
    }.getOrNull()

    /** The picked folder that took a file by path in this run, so it isn't tried again each time. */
    @Volatile
    private var writable: File? = null

    /**
     * The picked folder, if the core can write there itself. Never makes a
     * folder that's gone: the user removed it.
     */
    fun direct(context: Context): File? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val path = chosen(context)?.let(::pathOf) ?: return null
        val dir = File(sharedStorage(), path)
        if (!dir.isDirectory) return null
        if (dir != writable) {
            if (!ReceivedFiles.takesFiles(dir)) return null
            writable = dir
        }
        return dir
    }

    @Suppress("DEPRECATION")
    internal fun sharedStorage(): File = Environment.getExternalStorageDirectory()

    /** Whether the picked folder takes files now. Asks the app it belongs to: not on the main thread. */
    fun reachable(context: Context): Boolean {
        val tree = chosen(context) ?: return true
        return direct(context) != null || takesFiles(context, tree)
    }

    private fun takesFiles(context: Context, tree: Uri): Boolean = runCatching {
        val resolver = context.contentResolver
        if (resolver.persistedUriPermissions.none { it.uri == tree && it.isReadPermission && it.isWritePermission }) return false
        val folder = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        resolver.query(folder, arrayOf(Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS), null, null, null)?.use { c ->
            c.moveToFirst() && c.getString(0) == Document.MIME_TYPE_DIR && (c.getInt(1) and Document.FLAG_DIR_SUPPORTS_CREATE) != 0
        } ?: false
    }.getOrDefault(false)

    /** Whether the core put [file] in [picked] itself. */
    fun holds(picked: Picked, file: File): Boolean =
        pathOf(picked.tree)?.let { file.startsWith(File(sharedStorage(), it)) } ?: false

    /** Copies files into [picked], or `null` when it can't be reached. */
    fun saver(context: Context, picked: Picked): Saver? {
        val tree = picked.tree.takeIf { takesFiles(context, it) } ?: return null
        val docs = TreeDocs(context.contentResolver, tree)
        val id = DocumentsContract.getTreeDocumentId(tree)
        val files = PickedFolderSaver(docs, TreeListing(context.contentResolver, tree), id)
        return TreeSaver(tree, files, ReceivedFolder.Place(picked.label, tree.authority.orEmpty(), id))
    }

    interface Saver {
        val place: ReceivedFolder.Place

        /** Copies [file] into [folder] of the picked folder and returns its address. */
        fun save(file: File, folder: String?): Uri
    }

    private class TreeSaver(
        private val tree: Uri,
        private val files: PickedFolderSaver,
        override val place: ReceivedFolder.Place,
    ) : Saver {
        override fun save(file: File, folder: String?): Uri =
            DocumentsContract.buildDocumentUriUsingTree(tree, files.save(file, folder))
    }

    /** [picked] took a file: when it's still the picked folder, the next time it doesn't is news again. */
    fun worked(context: Context, picked: Picked) {
        if (picked.tree == chosen(context) && prefs(context).contains(TOLD)) prefs(context).edit { remove(TOLD) }
    }

    /**
     * Whether to tell the user now that [picked] didn't take a file: once, until it works
     * again. When another folder is picked by now, that one's first time is still news.
     */
    fun tellNow(context: Context, picked: Picked?): Boolean {
        if (picked?.tree != chosen(context)) return true
        if (prefs(context).getBoolean(TOLD, false)) return false
        prefs(context).edit { putBoolean(TOLD, true) }
        return true
    }
}

/** Android's folder picker, for a folder on the phone or a card in it: not one in the cloud. */
internal class PickReceiveFolder : ActivityResultContracts.OpenDocumentTree() {
    override fun createIntent(context: Context, input: Uri?): Intent =
        super.createIntent(context, input).putExtra(Intent.EXTRA_LOCAL_ONLY, true)
}

/** [name], or with a number (`notes (2).txt`) when that's [taken]. */
internal fun numberedName(name: String, taken: (String) -> Boolean): String {
    if (!taken(name)) return name
    val dot = name.lastIndexOf('.')
    val base = if (dot > 0) name.substring(0, dot) else name
    val end = if (dot > 0) name.substring(dot) else ""
    return generateSequence(2) { it + 1 }.map { "$base ($it)$end" }.first { !taken(it) }
}

/** Something in a picked folder. */
internal data class PickedChild(val id: String, val name: String, val isDir: Boolean, val modified: Long)

/** What [PickedFolderSaver] needs besides [PickedDocs]. Failures are [IOException]s. */
internal interface PickedListing {
    fun children(parentId: String): List<PickedChild>

    /** Makes a folder and returns its ID. */
    fun makeDir(parentId: String, name: String): String
}

/**
 * Puts received files in a picked folder: whole and under a free name, or not at all
 * ([PickedFolderSwap]). Reads each folder's list once, so make one for each lot of files.
 */
internal class PickedFolderSaver(
    private val docs: PickedDocs,
    private val listing: PickedListing,
    private val rootId: String,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val swap = PickedFolderSwap(docs)
    private val listed = HashMap<String, HashMap<String, PickedChild>>()

    /** Copies [file] into [folder] (`Trip/Day 1`; `null`: the picked folder itself) and returns the copy's ID. */
    fun save(file: File, folder: String?): String {
        val parent = folder.orEmpty().split('/').filter { it.isNotEmpty() }.fold(rootId, ::dirIn)
        val children = childrenOf(parent)
        val name = numberedName(PickedFolderSwap.storableName(file.name)) { PhoneStorage.nameKey(it) in children }
        val id = swap.save(parent, name, null, file.length()) { file.inputStream() }
        children[PhoneStorage.nameKey(name)] = PickedChild(id, name, isDir = false, modified = now())
        return id
    }

    /** The folder [name] in [parentId], made if it isn't there. */
    private fun dirIn(parentId: String, name: String): String {
        val children = childrenOf(parentId)
        val wanted = PickedFolderSwap.storableName(name)
        children[PhoneStorage.nameKey(wanted)]?.takeIf { it.isDir }?.let { return it.id }
        val free = numberedName(wanted) { children[PhoneStorage.nameKey(it)]?.isDir == false }
        val key = PhoneStorage.nameKey(free)
        return children[key]?.id ?: listing.makeDir(parentId, free).also {
            children[key] = PickedChild(it, free, isDir = true, modified = now())
        }
    }

    private fun childrenOf(parentId: String): HashMap<String, PickedChild> = listed.getOrPut(parentId) {
        val children = listing.children(parentId)
        // What's left of a copy that the app's end or a pulled card cut off.
        children.filter { !it.isDir && it.name.startsWith(PART) && it.modified in 1 until now() - PART_KEPT_MS }
            .forEach { runCatching { docs.delete(it.id) } }
        children.associateByTo(HashMap()) { PhoneStorage.nameKey(it.name) }
    }

    private companion object {
        /** How [PickedFolderSwap] names a copy that isn't finished. */
        const val PART = ".nectarlink-part-"
        const val PART_KEPT_MS = 24L * 60 * 60 * 1000
    }
}

private class TreeListing(private val resolver: ContentResolver, private val tree: Uri) : PickedListing {
    /** Folder apps throw whatever they like across the call. */
    private inline fun <T> io(what: String, block: () -> T): T = try {
        block()
    } catch (e: RuntimeException) {
        throw IOException(what, e)
    }

    override fun children(parentId: String): List<PickedChild> = io("can't list the folder") {
        val columns = arrayOf(
            Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE,
            Document.COLUMN_LAST_MODIFIED,
        )
        resolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId), columns, null, null, null)?.use { c ->
            buildList {
                while (c.moveToNext()) {
                    val id = c.getString(0) ?: continue
                    val name = c.getString(1) ?: continue
                    add(PickedChild(id, name, c.getString(2) == Document.MIME_TYPE_DIR, if (c.isNull(3)) 0L else c.getLong(3)))
                }
            }
        } ?: throw IOException("can't list the folder")
    }

    override fun makeDir(parentId: String, name: String): String = io("can't make a folder") {
        val parent = DocumentsContract.buildDocumentUriUsingTree(tree, parentId)
        val made = DocumentsContract.createDocument(resolver, parent, Document.MIME_TYPE_DIR, name)
            ?: throw IOException("can't make a folder")
        DocumentsContract.getDocumentId(made)
    }
}
