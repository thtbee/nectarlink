// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileDescriptor
import java.io.FileOutputStream
import java.nio.file.Files
import java.util.Locale

/**
 * Files from a PC land in the app's cache first (the core writes them
 * there); this puts them where the user finds them: Download/Nectarlink.
 */
object ReceivedFiles {
    /** A received file where the user can open it, and its [folder] in Download/Nectarlink (`Trip/Day 1`). */
    data class Published(val uri: Uri, val name: String, val mime: String, val shareUri: Uri? = null, val folder: String? = null)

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
     * Moves a received file, or a folder with everything in it, into
     * Downloads. Returns what's there now; a file that failed stays where
     * it is, is left out and is told to [onFailed].
     */
    fun publish(
        context: Context,
        item: File,
        forSharing: Boolean = false,
        onFailed: (File) -> Unit = {},
    ): List<Published> =
        if (item.isDirectory) {
            item.walkTopDown().filter { it.isFile }.mapNotNull { file ->
                val fileParent = file.parentFile ?: return@mapNotNull null
                val itemParent = item.parentFile ?: return@mapNotNull null
                val folder = fileParent.relativeTo(itemParent).invariantSeparatorsPath
                publishFile(context, file, folder, forSharing, onFailed)
            }.toList().also {
                item.walkBottomUp().filter { it.isDirectory }.forEach { dir ->
                    if (dir.list()?.isEmpty() == true) dir.delete()
                }
            }
        } else {
            listOfNotNull(publishFile(context, item, folder = null, forSharing, onFailed))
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
            toAppDownloads(context, file, cleanName, folder)
        }
    }.getOrNull()

    /** `folder`: where it goes in Download/Nectarlink (`Trip/Day 1`). */
    private fun publishFile(
        context: Context,
        file: File,
        folder: String?,
        forSharing: Boolean,
        onFailed: (File) -> Unit,
    ): Published? = runCatching {
        if (!file.isFile) return null
        val mime = mimeOf(file.name)
        val uri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            toMediaStore(context, file, file.name, folder)
        } else {
            toAppDownloads(context, file, file.name, folder)
        }
        val shareUri = when {
            !forSharing -> null
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q -> uri
            else -> cacheForSharing(context, file)
        }
        file.delete()
        Published(uri, file.name, mime, shareUri, folder)
    }.onFailure {
        Log.w("Nectarlink", "couldn't save a received file to Downloads", it)
        onFailed(file)
    }.getOrNull()

    // MediaStore already has the permanent Downloads copy. Move the received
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

    /** Android 8–9: the app's own Downloads folder, shared through a FileProvider. */
    private fun toAppDownloads(context: Context, file: File, displayName: String, folder: String?): Uri {
        val base = File(context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), "Nectarlink")
        val dir = (if (folder == null) base else File(base, folder)).apply { mkdirs() }
        val baseFile = File(displayName)
        var target = File(dir, baseFile.name)
        var n = 2
        while (target.exists()) {
            target = File(
                dir,
                "${baseFile.nameWithoutExtension} ($n)${baseFile.extension.let { if (it.isEmpty()) "" else ".$it" }}",
            )
            n++
        }
        try {
            FileOutputStream(target).use { copySynced(file, it.fd) }
            check(target.length() == file.length()) { "the copy isn't complete" }
        } catch (e: Exception) {
            target.delete()
            throw e
        }
        return FileProvider.getUriForFile(context, "${context.packageName}.files", target)
    }

    /** Copies [file] and returns once it's on the disk: a full phone may only show up then. */
    private fun copySynced(file: File, to: FileDescriptor) {
        file.inputStream().use { it.copyTo(FileOutputStream(to), COPY_BUFFER) }
        to.sync()
    }

    private const val COPY_BUFFER = 1 shl 20
}
