// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import java.io.File
import java.nio.file.Files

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

    fun mimeOf(name: String): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"

    /**
     * Moves a received file, or a folder with everything in it, into
     * Downloads. Returns what's there now; a file that failed stays where
     * it is and is left out.
     */
    fun publish(context: Context, item: File, forSharing: Boolean = false): List<Published> =
        if (item.isDirectory) {
            item.walkTopDown().filter { it.isFile }.mapNotNull { file ->
                val fileParent = file.parentFile ?: return@mapNotNull null
                val itemParent = item.parentFile ?: return@mapNotNull null
                val folder = fileParent.relativeTo(itemParent).invariantSeparatorsPath
                publishFile(context, file, folder, forSharing)
            }.toList().also {
                item.walkBottomUp().filter { it.isDirectory }.forEach { dir ->
                    if (dir.list()?.isEmpty() == true) dir.delete()
                }
            }
        } else {
            listOfNotNull(publishFile(context, item, folder = null, forSharing = forSharing))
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
        val mime = mimeOf(cleanName)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            toMediaStore(context, file, cleanName, mime, folder)
        } else {
            toAppDownloads(context, file, cleanName, folder)
        }
    }.getOrNull()

    /** `folder`: where it goes in Download/Nectarlink (`Trip/Day 1`). */
    private fun publishFile(context: Context, file: File, folder: String?, forSharing: Boolean): Published? = runCatching {
        if (!file.isFile) return null
        val mime = mimeOf(file.name)
        val uri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            toMediaStore(context, file, file.name, mime, folder)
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
    private fun toMediaStore(context: Context, file: File, displayName: String, mime: String, folder: String?): Uri {
        val resolver = context.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, displayName)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, listOfNotNull(Environment.DIRECTORY_DOWNLOADS, "Nectarlink", folder).joinToString("/"))
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = checkNotNull(resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values))
        try {
            // 1 MiB at a time: the default 8 KiB made publishing a big file take a while.
            checkNotNull(resolver.openOutputStream(uri)).use { out -> file.inputStream().use { it.copyTo(out, COPY_BUFFER) } }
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
        file.copyTo(target, bufferSize = COPY_BUFFER)
        return FileProvider.getUriForFile(context, "${context.packageName}.files", target)
    }

    private const val COPY_BUFFER = 1 shl 20
}
