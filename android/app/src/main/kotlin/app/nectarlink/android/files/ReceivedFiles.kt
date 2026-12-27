// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.Manifest
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileDescriptor
import java.io.FileOutputStream
import java.nio.file.Files
import java.util.Locale
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * Files from a PC go to Download/Nectarlink, where the user finds them. The core
 * writes them there itself on Android 11 and newer. Where it can't, they land in
 * the app's cache first, and this copies them on. The user can pick another
 * folder for them ([ReceiveDestination]).
 */
object ReceivedFiles {
    /** Download/Nectarlink, where Android lets an app write its own files by path. */
    @Suppress("DEPRECATION")
    private val downloads: File
        get() = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).resolve("Nectarlink")

    /**
     * Where the core puts received files: straight in the folder the user picked,
     * or Download/Nectarlink, when this phone lets it, or else in the app's cache.
     */
    fun receiveInto(context: Context): File =
        if (ReceiveDestination.chosen(context) != null) {
            ReceiveDestination.direct(context) ?: cached(context)
        } else {
            intoDownloads(context)
        }

    /** Whether [into], from [receiveInto], is the folder the user picked itself: the core never makes that again when it's gone. */
    fun isPicked(context: Context, into: File): Boolean = into != cached(context) && into != downloads

    private fun intoDownloads(context: Context): File =
        downloads.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && takesFiles(it) }
            ?: cached(context)

    /**
     * Whether files go to the app's own Downloads folder, which Android deletes with the
     * app: on Android 8 and 9 without the storage permission. Nobody is asked for it just
     * for this, as with it a PC that may browse this phone sees all of its files. A
     * picked folder ([ReceiveDestination]) needs no permission.
     */
    internal fun keepsInOwnFolder(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.Q &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED

    /** Where received files wait to be copied to Downloads. */
    fun cached(context: Context): File = context.cacheDir.resolve("received")

    /** Whether received files can be made, renamed and deleted in [dir], in a folder of their own as the core does. */
    internal fun takesFiles(dir: File): Boolean = runCatching {
        val made = dir.mkdirs()
        val probe = Files.createTempDirectory(dir.toPath(), ".nectarlink-probe-").toFile()
        val name = probe.name + ".tmp"
        try {
            val part = probe.resolve(name)
            part.writeText("NectarLink")
            Files.move(part.toPath(), dir.resolve(name).toPath())
            dir.resolve(name).readText() == "NectarLink"
        } finally {
            dir.resolve(name).delete()
            probe.deleteRecursively()
            // No empty folder in Downloads before the first file comes.
            if (made) dir.delete()
        }
    }.onFailure { Log.i("Nectarlink", "can't receive straight into the folder: ${it.javaClass.name}") }.getOrDefault(false)

    /** Whether [file] is in Download/Nectarlink, or is that folder. */
    fun isInDownloads(file: File): Boolean = file.startsWith(downloads)

    /**
     * Whether [file] is where the user finds it: the core received it straight into
     * a folder on the phone's storage, which may not be the one picked now.
     */
    private fun isInPlace(file: File): Boolean =
        isInDownloads(file) || file.startsWith(ReceiveDestination.sharedStorage())

    /** The folder a received [item] that [isInPlace] was put in; for any other, Download/Nectarlink. */
    private fun placeOf(context: Context, item: File): ReceivedFolder.Place {
        val parent = item.parentFile
        if (parent == null || isInDownloads(item) || !isInPlace(item)) return ReceivedFolder.defaultPlace(context)
        return ReceivedFolder.placeAt(parent.relativeTo(ReceiveDestination.sharedStorage()).invariantSeparatorsPath)
    }

    /**
     * A received file where the user can open it, and its [folder] (`Trip/Day 1`) in [place].
     * [fellBack]: it was meant for the folder the user picked, which didn't take it.
     */
    internal data class Published(
        val uri: Uri,
        val name: String,
        val mime: String,
        val place: ReceivedFolder.Place,
        val shareUri: Uri? = null,
        val folder: String? = null,
        val fellBack: Boolean = false,
    )

    private val _savedIn = MutableStateFlow<Map<String, String>>(emptyMap())

    /** The name of the folder each transfer of this run was saved in, by the transfer's ID. */
    val savedIn: StateFlow<Map<String, String>> = _savedIn.asStateFlow()

    internal fun noteSavedIn(transferId: String, files: List<Published>) {
        val place = placeOf(files) ?: return
        _savedIn.update { it + (transferId to place.label) }
    }

    /**
     * The folder to name and show for [files]: the one they're in, or Download/Nectarlink
     * when some went there because the picked folder didn't take them.
     */
    internal fun placeOf(files: List<Published>): ReceivedFolder.Place? =
        (files.firstOrNull { it.fellBack } ?: files.firstOrNull())?.place

    internal const val SHARE_CACHE = "received-share"

    internal fun pruneShareCache(context: Context, cutoff: Long) {
        context.cacheDir.resolve(SHARE_CACHE).listFiles()?.forEach { dir ->
            if (dir.lastModified() in 1 until cutoff) runCatching { dir.deleteRecursively() }
        }
    }

    private val FALLBACK_MIMES = mapOf(
        "mkv" to "video/x-matroska",
        "mka" to "audio/x-matroska",
        "webm" to "video/webm",
        "opus" to "audio/opus",
    )

    internal fun extensionOf(name: String): String {
        val base = name.substringAfterLast('/').substringAfterLast('\\')
        val dot = base.lastIndexOf('.')
        if (dot <= 0 || dot == base.lastIndex) return ""
        return base.substring(dot + 1).lowercase(Locale.US)
    }

    internal fun mimeOf(
        name: String,
        mimeFromExtension: (String) -> String?,
    ): String {
        val ext = extensionOf(name)
        if (ext.isEmpty()) return "application/octet-stream"
        FALLBACK_MIMES[ext]?.let { return it }
        return mimeFromExtension(ext)?.takeIf { it.isNotBlank() } ?: "application/octet-stream"
    }

    fun mimeOf(name: String): String =
        mimeOf(name) { ext -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) }

    /**
     * Moves received files, and folders with everything in them, into [into], the folder
     * picked when they began to arrive (`null`: Downloads), unless they're in place
     * already. Once the picked folder doesn't take one, that and the rest go to Downloads.
     * Returns what's there now; a file that failed stays where it is, is left out and is
     * told to [onFailed].
     */
    internal fun publish(
        context: Context,
        items: List<File>,
        into: ReceiveDestination.Picked?,
        forSharing: Boolean = false,
        saverFor: (ReceiveDestination.Picked) -> ReceiveDestination.Saver? = { ReceiveDestination.saver(context, it) },
        onFailed: (File) -> Unit = {},
    ): List<Published> {
        val saver = into?.takeIf { items.any { !isInPlace(it) } }?.let(saverFor)
        val target = Target(into, saver)
        val published = items.flatMap { publishItem(context, it, target, forSharing, onFailed) }
        if (into != null && target.took && published.none { it.fellBack }) ReceiveDestination.worked(context, into)
        return published
    }

    /**
     * Where files are copied: with [saver] into the folder that was [picked], until it
     * fails once (a full card, or one that was pulled out). [took]: that folder got one.
     */
    private class Target(val picked: ReceiveDestination.Picked?, var saver: ReceiveDestination.Saver?, var took: Boolean = false)

    private fun publishItem(
        context: Context,
        item: File,
        target: Target,
        forSharing: Boolean,
        onFailed: (File) -> Unit,
    ): List<Published> =
        if (item.isDirectory) {
            item.walkTopDown().filter { it.isFile }.mapNotNull { file ->
                val fileParent = file.parentFile ?: return@mapNotNull null
                val itemParent = item.parentFile ?: return@mapNotNull null
                val folder = fileParent.relativeTo(itemParent).invariantSeparatorsPath
                publishFile(context, file, folder, placeOf(context, item), target, forSharing, onFailed)
            }.toList().also {
                if (!isInPlace(item)) {
                    item.walkBottomUp().filter { it.isDirectory }.forEach { dir ->
                        if (dir.list()?.isEmpty() == true) dir.delete()
                    }
                }
            }
        } else {
            listOfNotNull(publishFile(context, item, folder = null, placeOf(context, item), target, forSharing, onFailed))
        }

    /**
     * Saves a downloaded or temporary [file] into `Download/Nectarlink` under [fileName]
     * and returns its content [Uri], or `null` if saving failed.
     */
    fun saveToDownloads(
        context: Context,
        file: File,
        fileName: String = file.name,
        folder: String? = null,
    ): Uri? = runCatching {
        val cleanName = fileName.substringAfterLast('/').substringAfterLast('\\').ifBlank { file.name }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            toMediaStore(context, file, cleanName, folder)
        } else {
            toOlderDownloads(context, file, cleanName, folder).first
        }
    }.getOrNull()

    /** [folder]: where it goes in the received files' folder (`Trip/Day 1`). [place]: that folder, for a file in place. */
    private fun publishFile(
        context: Context,
        file: File,
        folder: String?,
        place: ReceivedFolder.Place,
        target: Target,
        forSharing: Boolean,
        onFailed: (File) -> Unit,
    ): Published? = runCatching {
        if (!file.isFile) return null
        val mime = mimeOf(file.name)
        if (isInPlace(file)) {
            if (target.picked != null && ReceiveDestination.holds(target.picked, file)) target.took = true
            val own = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
            return Published(scanned(context, file) ?: own, file.name, mime, place, own.takeIf { forSharing }, folder)
        }
        val saver = target.saver
        val picked = saver?.runCatching { save(file, folder) }
            ?.onFailure {
                Log.w("Nectarlink", "couldn't save a received file in the picked folder: ${it.javaClass.name}")
                target.saver = null
            }
            ?.getOrNull()
        if (picked != null) target.took = true
        var savedIn = saver?.place?.takeIf { picked != null } ?: ReceivedFolder.defaultPlace(context)
        val uri = picked ?: if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            toMediaStore(context, file, file.name, folder)
        } else {
            toOlderDownloads(context, file, file.name, folder).also { savedIn = it.second }.first
        }
        val shareUri = when {
            !forSharing -> null
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q -> uri
            else -> cacheForSharing(context, file)
        }
        file.delete()
        Published(uri, file.name, mime, savedIn, shareUri, folder, fellBack = target.picked != null && picked == null)
    }.onFailure {
        Log.w("Nectarlink", "couldn't save a received file to Downloads", it)
        onFailed(file)
    }.getOrNull()

    /** The address other apps know [file] by, once Android has it in its list of files; null when it doesn't take it. */
    private fun scanned(context: Context, file: File): Uri? {
        val uri = CompletableFuture<Uri?>()
        MediaScannerConnection.scanFile(context, arrayOf(file.path), null) { _, found -> uri.complete(found) }
        return runCatching { uri.get(SCAN_SECONDS, TimeUnit.SECONDS) }.getOrNull()
    }

    // The permanent copy is in Downloads or the picked folder already. Move the received
    // cache file within cache so the chooser can also grant a FileProvider URI.
    private fun cacheForSharing(context: Context, file: File): Uri? = runCatching {
        val root = context.cacheDir.resolve(SHARE_CACHE).apply { mkdirs() }
        val dir = Files.createTempDirectory(root.toPath(), "share-").toFile()
        try {
            val target = dir.resolve(file.name)
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", target)
            Files.move(file.toPath(), target.toPath())
            uri
        } catch (e: Exception) {
            dir.deleteRecursively()
            throw e
        }
    }.getOrNull()

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun toMediaStore(context: Context, file: File, displayName: String, folder: String?): Uri {
        val resolver = context.contentResolver
        // No MIME_TYPE: MediaProvider takes it from the name with its own
        // table. Passing ours let a mismatch (some phones map mkv to
        // video/webm) add a second extension, `Movie (1).mkv.webm` (#1542).
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, displayName)
            put(MediaStore.MediaColumns.RELATIVE_PATH, listOfNotNull(Environment.DIRECTORY_DOWNLOADS, "Nectarlink", folder).joinToString("/"))
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = checkNotNull(resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values))
        try {
            // 1 MiB at a time: the default 8 KiB made publishing a big file take a while.
            checkNotNull(resolver.openFileDescriptor(uri, "rw")).use { pfd ->
                copySynced(file, pfd.fileDescriptor)
                check(pfd.statSize == file.length()) { "the copy isn't complete" }
            }
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
        return uri
    }

    /**
     * Android 8–9: Download/Nectarlink with the storage permission, or else the app's own
     * Downloads folder. Shared through a FileProvider. Returns the place it went to as well.
     */
    private fun toOlderDownloads(context: Context, file: File, displayName: String, folder: String?): Pair<Uri, ReceivedFolder.Place> {
        if (!keepsInOwnFolder(context)) {
            val shared = ReceiveDestination.sharedStorage().resolve(ReceivedFolder.DEFAULT_FOLDER)
            runCatching { toFolder(context, shared, file, displayName, folder) }
                .onFailure { Log.w("Nectarlink", "couldn't save a received file in Downloads: ${it.javaClass.name}") }
                .onSuccess { return it to ReceivedFolder.placeAt(ReceivedFolder.DEFAULT_FOLDER) }
        }
        val own = File(context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), "Nectarlink")
        return toFolder(context, own, file, displayName, folder) to ReceivedFolder.ownPlace(context)
    }

    private fun toFolder(context: Context, base: File, file: File, displayName: String, folder: String?): Uri {
        val dir = (if (folder == null) base else File(base, folder)).apply { mkdirs() }
        val target = File(dir, numberedName(File(displayName).name) { File(dir, it).exists() })
        try {
            FileOutputStream(target).use { copySynced(file, it.fd) }
            check(target.length() == file.length()) { "the copy isn't complete" }
        } catch (e: Exception) {
            target.delete()
            throw e
        }
        // So galleries and players list what's in Downloads.
        if (isInDownloads(target)) MediaScannerConnection.scanFile(context, arrayOf(target.path), null, null)
        return FileProvider.getUriForFile(context, "${context.packageName}.files", target)
    }

    /** Copies [file] and returns once it's on the disk: a full phone may only show up then. */
    private fun copySynced(file: File, to: FileDescriptor) {
        file.inputStream().use { it.copyTo(FileOutputStream(to), COPY_BUFFER) }
        to.sync()
    }

    private const val COPY_BUFFER = 1 shl 20
    private const val SCAN_SECONDS = 10L
}
