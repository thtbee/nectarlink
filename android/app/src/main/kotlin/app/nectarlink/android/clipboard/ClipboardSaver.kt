// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.clipboard

import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import androidx.core.content.edit
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.photos.RecentPhotos
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/**
 * Saves non-text clipboard content to local phone storage (#1361):
 * images go to `Pictures/Nectarlink` via `MediaStore.Images` (no storage
 * permission needed on Android 10+), and non-image files go to
 * `Download/Nectarlink` via [ReceivedFiles].
 */
object ClipboardSaver {
    private const val TAG = "ClipboardSaver"
    private const val PREFS = "clipboard"
    private const val AUTO_SAVE_IMAGES = "auto_save_images"

    /** Off by default so the gallery stays uncluttered unless the user opts in. */
    internal const val AUTO_SAVE_IMAGES_DEFAULT = false

    /** Subfolder under `Pictures/` (or app external Pictures on Android 8-9). */
    internal const val PICTURES_SUBFOLDER = "Nectarlink"

    /** Bounded cache limits for clipboard images kept for pasting and notification Save. */
    internal const val MAX_CACHE_FILES = 20
    internal const val MAX_CACHE_BYTES = 100L * 1024 * 1024

    private val NAME_TIMESTAMP: DateTimeFormatter =
        DateTimeFormatter.ofPattern("yyyyMMdd_HHmmss", Locale.US)

    /** A clipboard image or file saved to local storage. */
    data class SavedItem(
        val uri: Uri,
        val displayName: String,
        val mime: String,
        val isImage: Boolean,
    )

    /** Whether images copied from a paired device are saved to Pictures/Nectarlink automatically. */
    fun autoSaveImages(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getBoolean(AUTO_SAVE_IMAGES, AUTO_SAVE_IMAGES_DEFAULT)

    fun setAutoSaveImages(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit {
            putBoolean(AUTO_SAVE_IMAGES, enabled)
        }
    }

    /**
     * Resolves an image MIME type from [mime] or the leading magic bytes of [bytes],
     * falling back to `image/png`.
     */
    internal fun normalizeImageMime(mime: String?, bytes: ByteArray): String {
        val cleaned = mime?.trim()?.lowercase(Locale.US)
        if (cleaned != null && cleaned.startsWith("image/") && cleaned.length > "image/".length) {
            return if (cleaned == "image/jpg") "image/jpeg" else cleaned
        }
        return when {
            bytes.size >= 8 &&
                bytes[0] == 0x89.toByte() &&
                bytes[1] == 0x50.toByte() &&
                bytes[2] == 0x4E.toByte() &&
                bytes[3] == 0x47.toByte() -> "image/png"
            bytes.size >= 3 &&
                bytes[0] == 0xFF.toByte() &&
                bytes[1] == 0xD8.toByte() &&
                bytes[2] == 0xFF.toByte() -> "image/jpeg"
            bytes.size >= 12 &&
                bytes[0] == 'R'.code.toByte() &&
                bytes[1] == 'I'.code.toByte() &&
                bytes[2] == 'F'.code.toByte() &&
                bytes[3] == 'F'.code.toByte() &&
                bytes[8] == 'W'.code.toByte() &&
                bytes[9] == 'E'.code.toByte() &&
                bytes[10] == 'B'.code.toByte() &&
                bytes[11] == 'P'.code.toByte() -> "image/webp"
            bytes.size >= 6 &&
                bytes[0] == 'G'.code.toByte() &&
                bytes[1] == 'I'.code.toByte() &&
                bytes[2] == 'F'.code.toByte() &&
                bytes[3] == '8'.code.toByte() -> "image/gif"
            else -> "image/png"
        }
    }

    internal fun extensionForMime(mime: String): String = when (mime.lowercase(Locale.US)) {
        "image/jpeg", "image/jpg" -> "jpg"
        "image/webp" -> "webp"
        "image/gif" -> "gif"
        "image/bmp" -> "bmp"
        "image/heic" -> "heic"
        "image/heif" -> "heif"
        else -> "png"
    }

    internal fun buildImageFileName(
        timestampMs: Long,
        extension: String,
        zone: ZoneId = ZoneId.systemDefault(),
    ): String {
        val stamp = NAME_TIMESTAMP.format(Instant.ofEpochMilli(timestampMs).atZone(zone))
        val ext = extension.trimStart('.').ifBlank { "png" }
        return "Clipboard_$stamp.$ext"
    }

    /**
     * Keeps the clipboard image cache within [maxFiles] and [maxBytes] by deleting
     * the oldest files first, never deleting [keep].
     */
    internal fun pruneCache(
        dir: File,
        maxFiles: Int = MAX_CACHE_FILES,
        maxBytes: Long = MAX_CACHE_BYTES,
        keep: File? = null,
    ) {
        val files = dir.listFiles()?.filter { it.isFile } ?: return
        val keepPath = keep?.let { file -> runCatching { file.canonicalPath }.getOrElse { file.absolutePath } }
        var totalBytes = files.sumOf { it.length() }
        var remaining = files.size
        if (remaining <= maxFiles && totalBytes <= maxBytes) return

        val ordered = files.sortedWith(compareBy<File> { it.lastModified() }.thenBy { it.name })
        for (candidate in ordered) {
            if (remaining <= maxFiles && totalBytes <= maxBytes) break
            val candidatePath = runCatching { candidate.canonicalPath }.getOrElse { candidate.absolutePath }
            if (keepPath != null && candidatePath == keepPath) continue
            val len = candidate.length()
            if (candidate.delete()) {
                totalBytes = (totalBytes - len).coerceAtLeast(0L)
                remaining--
            }
        }
    }

    /**
     * Saves clipboard image [bytes] to `Pictures/Nectarlink` (MediaStore on Android 10+,
     * app external Pictures on Android 8-9). Returns `null` if [bytes] is empty or saving fails.
     */
    fun saveImage(
        context: Context,
        mime: String?,
        bytes: ByteArray,
        timestampMs: Long = System.currentTimeMillis(),
    ): SavedItem? {
        if (bytes.isEmpty()) return null
        return runCatching {
            val resolvedMime = normalizeImageMime(mime, bytes)
            val ext = extensionForMime(resolvedMime)
            val displayName = buildImageFileName(timestampMs, ext)
            val (uri, savedName) = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                toMediaStorePictures(context, displayName, resolvedMime, bytes) to displayName
            } else {
                toAppPictures(context, displayName, bytes)
            }
            SavedItem(uri = uri, displayName = savedName, mime = resolvedMime, isImage = true)
        }.onFailure {
            Log.w(TAG, "couldn't save clipboard image: ${it.javaClass.name}", it)
        }.getOrNull()
    }

    /**
     * Saves a cached clipboard image file from `cacheDir/clipboard` into `Pictures/Nectarlink`.
     * Rejects path traversal and returns `null` if the cached file was already evicted or cleared.
     */
    fun saveCachedImage(
        context: Context,
        fileName: String,
        mime: String?,
        timestampMs: Long = System.currentTimeMillis(),
    ): SavedItem? {
        if (fileName.isBlank() || '/' in fileName || '\\' in fileName || fileName == "." || fileName == "..") {
            return null
        }
        val cacheDir = File(context.cacheDir, PhoneClipboard.IMAGE_DIR)
        val file = File(cacheDir, fileName)
        val safeInside = runCatching {
            val root = cacheDir.canonicalFile
            val target = file.canonicalFile
            target.parentFile == root && target.isFile
        }.onFailure {
            Log.w(TAG, "couldn't check cached clipboard image path: ${it.javaClass.name}")
        }.getOrDefault(false)
        if (!safeInside) return null
        val bytes = runCatching { file.readBytes() }.onFailure {
            Log.w(TAG, "couldn't read cached clipboard image: ${it.javaClass.name}")
        }.getOrNull() ?: return null
        return saveImage(context, mime, bytes, timestampMs)
    }

    /**
     * Saves non-image clipboard bytes into `Download/Nectarlink` by reusing [ReceivedFiles.saveToDownloads].
     */
    fun saveFileBytes(
        context: Context,
        fileName: String,
        mime: String?,
        bytes: ByteArray,
    ): SavedItem? {
        if (bytes.isEmpty()) return null
        val cleanName = fileName.substringAfterLast('/').substringAfterLast('\\')
            .replace(Regex("""[\\/:*?"<>|]"""), "_")
            .ifBlank { "clipboard_file" }
        val tempDir = File(context.cacheDir, "clipboard_save_tmp").apply { mkdirs() }
        val tempFile = File(tempDir, "${System.nanoTime()}_$cleanName")
        return try {
            tempFile.writeBytes(bytes)
            val uri = ReceivedFiles.saveToDownloads(context, tempFile, cleanName) ?: return null
            val resolvedMime = mime?.takeIf { it.isNotBlank() } ?: ReceivedFiles.mimeOf(cleanName)
            SavedItem(uri = uri, displayName = cleanName, mime = resolvedMime, isImage = false)
        } catch (e: Exception) {
            val where = e.stackTrace.firstOrNull()?.let { " at ${it.className}.${it.methodName}:${it.lineNumber}" }.orEmpty()
            Log.w(TAG, "couldn't save clipboard file: ${e.javaClass.name}$where")
            null
        } finally {
            runCatching { tempFile.delete() }
        }
    }

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun toMediaStorePictures(
        context: Context,
        displayName: String,
        mime: String,
        bytes: ByteArray,
    ): Uri {
        val resolver = context.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, displayName)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(
                MediaStore.MediaColumns.RELATIVE_PATH,
                "${Environment.DIRECTORY_PICTURES}/$PICTURES_SUBFOLDER",
            )
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = checkNotNull(resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)) {
            "MediaStore insert returned null"
        }
        val mediaId = runCatching { ContentUris.parseId(uri) }.getOrDefault(-1L)
        if (mediaId > 0L) RecentPhotos.ignoreMediaId(mediaId)
        try {
            checkNotNull(resolver.openOutputStream(uri)) { "MediaStore output stream was null" }
                .use { out -> out.write(bytes) }
            resolver.update(
                uri,
                ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) },
                null,
                null,
            )
        } catch (e: Exception) {
            runCatching { resolver.delete(uri, null, null) }
            throw e
        }
        return uri
    }

    /** Android 8-9: app external Pictures/Nectarlink, shared through FileProvider. */
    private fun toAppPictures(context: Context, displayName: String, bytes: ByteArray): Pair<Uri, String> {
        val picturesRoot = checkNotNull(context.getExternalFilesDir(Environment.DIRECTORY_PICTURES)) {
            "External pictures directory unavailable"
        }
        val base = File(picturesRoot, PICTURES_SUBFOLDER)
        if (!base.exists() && !base.mkdirs() && !base.isDirectory) {
            throw IOException("Could not create ${base.name}")
        }
        val baseFile = File(displayName)
        var target = File(base, baseFile.name)
        var n = 2
        while (target.exists()) {
            val extSuffix = baseFile.extension.let { if (it.isEmpty()) "" else ".$it" }
            target = File(base, "${baseFile.nameWithoutExtension} ($n)$extSuffix")
            n++
        }
        try {
            target.writeBytes(bytes)
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", target)
            return uri to target.name
        } catch (e: Exception) {
            runCatching { target.delete() }
            throw e
        }
    }
}
