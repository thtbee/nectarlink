// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.storage

import android.Manifest
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Point
import android.media.MediaScannerConnection
import android.media.ThumbnailUtils
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.Environment
import android.os.FileObserver
import android.os.storage.StorageManager
import android.os.storage.StorageVolume
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.Settings
import android.util.Size
import androidx.core.content.ContextCompat
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.core.CapabilityIds
import app.nectarlink.android.photos.MAX_THUMB_BYTES
import app.nectarlink.android.photos.THUMB_PX
import app.nectarlink.android.photos.encodeJpegThumbnail
import app.nectarlink.android.photos.sampleSizeFor
import app.nectarlink.core.FileToSend
import app.nectarlink.core.StorageEntry
import app.nectarlink.core.StorageFailure
import app.nectarlink.core.StorageReadFile
import app.nectarlink.core.StorageSpace
import app.nectarlink.core.StorageWriteDone
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.text.Normalizer
import java.util.Locale
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Callable
import java.util.concurrent.ExecutionException
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

/**
 * Exposes this phone's shared storage (or user-picked SAF folders when full
 * storage access is not granted) to paired PCs for browsing in File Explorer
 * (`docs/protocol/storage.md`). With full access, each SD card or USB drive
 * shows as a folder of its own at the root, named as Android names it.
 *
 * Security invariants:
 * - Paths are relative to the shared root; `..`, `.`, leading/trailing `/`,
 *   `\`, NUL, and control characters are rejected.
 * - Never exposes `/data`, `Android/data`, `Android/obb`, or NectarLink's own
 *   private directories.
 * - Symlinks resolving outside the canonical storage root (or into a blocked
 *   directory) are rejected.
 */
class PhoneStorage(
    context: Context,
    private val onChanged: (String) -> Unit = {},
) {
    private val context = context.applicationContext
    private val observers = LinkedHashMap<String, FileObserver>()
    private var watchEpoch = 0L

    /** Lists entries in `path` (`""` for the root). */
    fun list(path: String): List<StorageEntry> {
        if (!isValidDirPath(path)) {
            throw StorageFailure.Invalid("invalid directory path")
        }
        if (hasAllFilesAccess(context)) {
            val epoch = currentWatchEpoch()
            val volumes = removableVolumes()
            val (root, rel) = place(volumes, path)
            val blocked = blockedDirs(context, root)
            val dir = resolveExistingInRoot(root, blocked, rel, allowRoot = true)
            if (!dir.isDirectory) throw StorageFailure.NotFound()
            watchDirectory(path, dir, epoch)
            val children = dir.listFiles() ?: throw StorageFailure.Denied()
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            val out = ArrayList<StorageEntry>(children.size + volumes.size)
            if (path.isEmpty()) {
                for (volume in volumes) {
                    out.add(
                        StorageEntry(name = volume.name, size = 0uL, modified = volume.dir.lastModified(), isDir = true),
                    )
                }
            }
            val blockedPaths = blockedPaths(blocked)
            for (child in children) {
                val name = child.name
                if (!isValidName(name) || name.startsWith(".nectarlink")) continue
                val canon = runCatching { child.canonicalFile }.getOrNull() ?: continue
                if (!isInsideRoot(canonRoot, blockedPaths, canon)) continue
                val isDir = canon.isDirectory
                if (!isDir && !canon.isFile) continue
                out.add(
                    StorageEntry(
                        name = name,
                        size = if (isDir) 0uL else canon.length().coerceAtLeast(0L).toULong(),
                        modified = canon.lastModified(),
                        isDir = isDir,
                    ),
                )
            }
            return out
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        return listSaf(folders, path)
    }

    /** Opens `path` for ranged reading (`storage.read`). */
    fun openRead(path: String): StorageReadFile {
        if (!isValidPath(path)) {
            throw StorageFailure.Invalid("invalid file path")
        }
        if (hasAllFilesAccess(context)) {
            val (root, rel) = place(removableVolumes(), path)
            val file = resolveExistingInRoot(root, blockedDirs(context, root), rel, allowRoot = false)
            if (!file.isFile) throw StorageFailure.NotFound()
            return StorageReadFile(
                source = FileToSend.Path(
                    path = file.absolutePath,
                    name = file.name,
                    folder = null,
                ),
                size = file.length().coerceAtLeast(0L).toULong(),
                modified = file.lastModified(),
            )
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        return openReadSaf(folders, path)
    }

    /**
     * A hidden folder on the storage `path` is on, where an upload to it waits until
     * it's whole: putting it in its place is then a rename, not a second copy of a
     * file that may be gigabytes. Null when this app can't write there itself (a
     * folder picked in Android's file picker); the app's own folder does then.
     */
    fun stagingDir(path: String): String? {
        if (!isValidPath(path) || !hasAllFilesAccess(context)) return null
        val root = try {
            place(removableVolumes(), path).first
        } catch (_: StorageFailure.NotFound) {
            return null
        }
        if (!root.canWrite()) return null
        val dir = File(root, STAGING_DIR)
        removeOldStaged(dir, System.currentTimeMillis())
        return dir.absolutePath
    }

    /** Commits a staged upload at `stagedPath` into `path` (`storage.write`). */
    fun write(path: String, stagedPath: String, modified: Long?): StorageWriteDone {
        if (!isValidPath(path)) {
            throw StorageFailure.Invalid("invalid destination path")
        }
        val staged = File(stagedPath)
        if (!staged.isFile) {
            throw StorageFailure.Failed("missing staged file")
        }
        if (hasAllFilesAccess(context)) {
            val (root, rel) = place(removableVolumes(), path)
            val blocked = blockedDirs(context, root)
            val dest = resolveTargetInRoot(root, blocked, rel)
            val parent = dest.parentFile ?: throw StorageFailure.Denied()
            if (!parent.exists() && !parent.mkdirs() && !parent.isDirectory) {
                throw StorageFailure.Failed("cannot create parent folder")
            }
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            val canonParent = runCatching { parent.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (!isInsideRoot(canonRoot, blocked, canonParent)) {
                throw StorageFailure.Denied()
            }
            moveOrCopy(staged, dest)
            if (modified != null && modified >= 0L) {
                dest.setLastModified(modified)
            }
            MediaScannerConnection.scanFile(context, arrayOf(dest.absolutePath), null, null)
            // The date the file really has. Some phones can't set it, and the
            // PC compares this with what the phone lists later.
            return StorageWriteDone(
                size = dest.length().coerceAtLeast(0L).toULong(),
                modified = dest.lastModified(),
            )
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        return writeSaf(folders, path, staged, modified)
    }

    /** Creates a directory (and any missing parents) at `path` (`storage.mkdir`). */
    fun mkdir(path: String) {
        if (!isValidPath(path)) {
            throw StorageFailure.Invalid("invalid folder path")
        }
        if (hasAllFilesAccess(context)) {
            val (root, rel) = place(removableVolumes(), path)
            val blocked = blockedDirs(context, root)
            val dest = resolveTargetInRoot(root, blocked, rel)
            if (!dest.exists() && !dest.mkdirs() && !dest.isDirectory) {
                throw StorageFailure.Failed("cannot create folder")
            }
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            val canon = runCatching { dest.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (!isInsideRoot(canonRoot, blocked, canon)) {
                throw StorageFailure.Denied()
            }
            return
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        mkdirSaf(folders, path)
    }

    /**
     * Renames or moves `from` to `to` (`storage.rename`). With [replace], a file
     * already at `to` is replaced by a file, as a rename on a disk does (a safe
     * save's last step, #948); a folder at `to`, or anything without [replace],
     * refuses it.
     */
    fun rename(from: String, to: String, replace: Boolean = false) {
        if (!isValidPath(from) || !isValidPath(to)) {
            throw StorageFailure.Invalid("invalid rename path")
        }
        if (hasAllFilesAccess(context)) {
            val volumes = removableVolumes()
            val (root, fromRel) = place(volumes, from)
            val (toRoot, toRel) = place(volumes, to)
            // A rename can't cross from one storage to another.
            if (toRoot != root) throw StorageFailure.Failed("can't move between the phone's storage and an SD card")
            val blocked = blockedDirs(context, root)
            val src = resolveEntryInRoot(root, blocked, fromRel)
            val srcCanon = runCatching { src.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (containsBlockedDir(srcCanon, blocked)) {
                throw StorageFailure.Denied()
            }
            val dst = resolveTargetInRoot(root, blocked, toRel)
            val parent = dst.parentFile ?: throw StorageFailure.Denied()
            if (!parent.exists() && !parent.mkdirs() && !parent.isDirectory) {
                throw StorageFailure.Failed("cannot create destination parent")
            }
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            val canonParent = runCatching { parent.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (!isInsideRoot(canonRoot, blocked, canonParent)) {
                throw StorageFailure.Denied()
            }
            // Replace another file only when asked, and only a file with a file
            // (renameTo would replace anything); a change of letter case only is fine.
            val taken = (dst.exists() || isSymlink(dst)) &&
                !src.absolutePath.equals(dst.absolutePath, ignoreCase = true)
            if (taken) {
                val fileOverFile = src.isFile && dst.isFile && !isSymlink(dst)
                if (!(replace && fileOverFile)) {
                    throw StorageFailure.Failed("a file or folder with that name already exists")
                }
            }
            if (taken) {
                try {
                    swapIn(src, dst)
                } catch (e: IOException) {
                    throw StorageFailure.Failed(e.message ?: "rename failed")
                }
            } else if (!src.renameTo(dst)) {
                throw StorageFailure.Failed("rename failed")
            }
            MediaScannerConnection.scanFile(
                context,
                arrayOf(src.absolutePath, dst.absolutePath),
                null,
                null,
            )
            return
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        renameSaf(folders, from, to, replace)
    }

    /**
     * Deletes `path` (`storage.delete`).
     *
     * Media files indexed by Android's `MediaStore` on Android 11+ are moved to
     * the system trash (`IS_TRASHED = 1`) when possible; otherwise deletion
     * requires `confirmed = true` from the PC.
     */
    fun delete(path: String, confirmed: Boolean) {
        if (!isValidPath(path)) {
            throw StorageFailure.Invalid("invalid delete path")
        }
        if (hasAllFilesAccess(context)) {
            val (root, rel) = place(removableVolumes(), path)
            val blocked = blockedDirs(context, root)
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            val target = resolveEntryInRoot(root, blocked, rel)
            val targetCanon = runCatching { target.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (containsBlockedDir(targetCanon, blocked)) {
                throw StorageFailure.Denied()
            }
            if (!isSymlink(target) && target.isFile && isMediaFile(target) && moveToMediaStoreTrash(target)) {
                return
            }
            if (!confirmed) {
                throw StorageFailure.Denied()
            }
            deleteEntry(target, canonRoot, blocked)
            MediaScannerConnection.scanFile(context, arrayOf(target.absolutePath), null, null)
            return
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        if (!confirmed) throw StorageFailure.Denied()
        deleteSaf(folders, path)
    }

    /**
     * Deletes the folder at `path` only if nothing at all is in it, also nothing
     * [list] leaves out (`storage.delete` with `only_empty`).
     */
    fun removeEmptyFolder(path: String) {
        if (!isValidPath(path)) {
            throw StorageFailure.Invalid("invalid delete path")
        }
        if (hasAllFilesAccess(context)) {
            val (root, rel) = place(removableVolumes(), path)
            val blocked = blockedDirs(context, root)
            val target = resolveEntryInRoot(root, blocked, rel)
            val targetCanon = runCatching { target.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (containsBlockedDir(targetCanon, blocked)) {
                throw StorageFailure.Denied()
            }
            if (isSymlink(target) || !target.isDirectory) throw StorageFailure.NotFound()
            // The system deletes no folder with something in it.
            if (!target.delete()) throw StorageFailure.Failed("the folder isn't empty")
            return
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        val (folder, sub) = splitSafPath(folders, path)
        if (sub.isEmpty()) throw StorageFailure.Denied()
        val docId = resolveSafDocId(folder.uri, sub)
        if (!querySafDocMeta(folder.uri, docId).isDir) throw StorageFailure.NotFound()
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(folder.uri, docId)
        val columns = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
        val count = context.contentResolver.query(children, columns, null, null, null)?.use { it.count }
        if (count != 0) throw StorageFailure.Failed("the folder isn't empty")
        deleteSaf(folders, path)
    }

    /**
     * Returns a small JPEG thumbnail (<= 32 KiB, ~256 px) for a photo or video
     * at `path` (`storage.thumb`). Photo and video extensions only; runs on a
     * bounded worker pool with a per-request timeout.
     */
    fun thumb(path: String): ByteArray {
        if (!isValidPath(path)) {
            throw StorageFailure.Invalid("invalid file path")
        }
        val isVideo = when {
            isPhotoExtension(path) -> false
            isVideoExtension(path) -> true
            else -> throw StorageFailure.Unsupported()
        }
        if (hasAllFilesAccess(context)) {
            val (root, rel) = place(removableVolumes(), path)
            val file = resolveExistingInRoot(root, blockedDirs(context, root), rel, allowRoot = false)
            if (!file.isFile) throw StorageFailure.NotFound()
            return runThumbTask { signal ->
                val loaded = loadMediaStoreThumb(file, isVideo, signal)
                    ?: loadFileThumb(file, isVideo, signal)
                    ?: return@runThumbTask null
                encodeJpegThumbnail(loaded, THUMB_PX, MAX_THUMB_BYTES)
            }
        }
        val folders = safFolders(context)
        if (folders.isEmpty()) throw StorageFailure.Unsupported()
        val (folder, sub) = splitSafPath(folders, path)
        if (sub.isEmpty()) throw StorageFailure.NotFound()
        val docId = resolveSafDocId(folder.uri, sub)
        val meta = querySafDocMeta(folder.uri, docId)
        if (meta.isDir) throw StorageFailure.NotFound()
        val docUri = DocumentsContract.buildDocumentUriUsingTree(folder.uri, docId)
        return runThumbTask { signal ->
            val loaded = runCatching {
                DocumentsContract.getDocumentThumbnail(
                    context.contentResolver,
                    docUri,
                    Point(THUMB_PX, THUMB_PX),
                    signal,
                )
            }.getOrNull() ?: return@runThumbTask null
            encodeJpegThumbnail(loaded, THUMB_PX, MAX_THUMB_BYTES)
        }
    }

    private fun runThumbTask(block: (CancellationSignal) -> ByteArray?): ByteArray {
        val signal = CancellationSignal()
        val future = try {
            thumbPool.submit(Callable { block(signal) })
        } catch (_: RejectedExecutionException) {
            throw StorageFailure.Failed("thumbnail queue full")
        }
        return try {
            future.get(THUMB_TIMEOUT_MS, TimeUnit.MILLISECONDS)
                ?: throw StorageFailure.NotFound()
        } catch (_: TimeoutException) {
            signal.cancel()
            future.cancel(true)
            throw StorageFailure.Failed("thumbnail timed out")
        } catch (_: InterruptedException) {
            signal.cancel()
            future.cancel(true)
            Thread.currentThread().interrupt()
            throw StorageFailure.Failed("thumbnail interrupted")
        } catch (e: ExecutionException) {
            val cause = e.cause
            if (cause is StorageFailure) throw cause
            if (cause is Error) throw cause
            throw StorageFailure.Failed("thumbnail failed")
        }
    }

    private fun loadMediaStoreThumb(file: File, isVideo: Boolean, signal: CancellationSignal): Bitmap? {
        val collection = if (isVideo) {
            MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        } else {
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        }
        val projection = arrayOf(MediaStore.MediaColumns._ID)
        @Suppress("DEPRECATION")
        val selection = "${MediaStore.MediaColumns.DATA} = ?"
        val mediaId = runCatching {
            context.contentResolver.query(collection, projection, selection, arrayOf(file.absolutePath), null)
                ?.use { c -> if (c.moveToFirst()) c.getLong(0) else null }
        }.getOrNull() ?: return null
        val uri = ContentUris.withAppendedId(collection, mediaId)
        return runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                context.contentResolver.loadThumbnail(uri, Size(THUMB_PX, THUMB_PX), signal)
            } else {
                @Suppress("DEPRECATION")
                if (isVideo) {
                    MediaStore.Video.Thumbnails.getThumbnail(
                        context.contentResolver,
                        mediaId,
                        MediaStore.Video.Thumbnails.MINI_KIND,
                        null,
                    )
                } else {
                    MediaStore.Images.Thumbnails.getThumbnail(
                        context.contentResolver,
                        mediaId,
                        MediaStore.Images.Thumbnails.MINI_KIND,
                        null,
                    )
                }
            }
        }.getOrNull()
    }

    private fun loadFileThumb(file: File, isVideo: Boolean, signal: CancellationSignal): Bitmap? =
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val size = Size(THUMB_PX, THUMB_PX)
                if (isVideo) {
                    ThumbnailUtils.createVideoThumbnail(file, size, signal)
                } else {
                    ThumbnailUtils.createImageThumbnail(file, size, signal)
                }
            } else if (isVideo) {
                @Suppress("DEPRECATION")
                ThumbnailUtils.createVideoThumbnail(
                    file.absolutePath,
                    MediaStore.Images.Thumbnails.MINI_KIND,
                )
            } else {
                decodeDownsampledBitmap(file, THUMB_PX)
            }
        }.getOrNull()

    private fun decodeDownsampledBitmap(file: File, targetPx: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.absolutePath, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sampleSizeFor(bounds.outWidth, bounds.outHeight, targetPx)
        }
        return BitmapFactory.decodeFile(file.absolutePath, opts)
    }

    /**
     * Mounted SD cards and USB drives, each with its name at the root. A name
     * that a folder in internal storage already has gets a number after it.
     */
    private fun removableVolumes(): List<Volume> {
        val manager = context.getSystemService(StorageManager::class.java) ?: return emptyList()
        val internal = sharedRoot()
        val found = runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                manager.storageVolumes.mapNotNull { volume -> volume.directory?.let { volume to it } }
            } else {
                // Before Android 11 a volume has no directory of its own: take
                // it from this app's folder on the volume.
                context.getExternalFilesDirs(null).filterNotNull().mapNotNull { appDir ->
                    val dir = appDir.path.substringBefore("/Android/data/", missingDelimiterValue = "")
                    if (dir.isEmpty()) return@mapNotNull null
                    manager.getStorageVolume(File(dir))?.let { it to File(dir) }
                }
            }
        }.getOrDefault(emptyList())
        val removable = found.filter { (volume, _) -> volume.isRemovable && volume.isReadable() }
        val volumes = volumeNames(removable.map { (volume, dir) -> volume.getDescription(context) to dir }) { name ->
            File(internal, name).exists()
        }
            // In the same order. An ID of its own tells a card from another with its name.
            .zip(removable) { named, (volume, _) -> named.copy(id = volume.uuid?.takeIf { it.isNotBlank() }?.uppercase(Locale.ROOT)) }
        noteVolumes(volumes.map { it.name })
        return volumes
    }

    /**
     * What tells the storage the folder [path] is on from another (`storage.entries`): the
     * card's own ID, or [INTERNAL_ID]. `null` when Android doesn't say.
     */
    fun idOf(path: String): String? {
        if (!isValidDirPath(path)) return null
        if (hasAllFilesAccess(context)) {
            val volume = removableVolumes().firstOrNull { it.name == path.substringBefore('/') } ?: return INTERNAL_ID
            return volume.id
        }
        if (path.isEmpty()) return null
        val folder = runCatching { splitSafPath(safFolders(context), path).first }.getOrNull() ?: return null
        return treeStorageId(folder.uri)
    }

    /** How much room the storage has that [path] is on, or `null` when it isn't known which one that is. */
    fun spaceOf(path: String): StorageSpace? {
        if (!isValidDirPath(path)) return null
        val root = if (hasAllFilesAccess(context)) {
            removableVolumes().firstOrNull { it.name == path.substringBefore('/') }?.dir ?: sharedRoot()
        } else {
            if (idOf(path) != INTERNAL_ID) return null
            sharedRoot()
        }
        return spaceOn(root)
    }

    /** [locate], where a card that was here before and isn't now is gone, not a folder to make. */
    private fun place(volumes: List<Volume>, path: String): Pair<File, String> =
        locate(volumes, path, seen = seenVolumes.orEmpty())

    /** The names cards and drives have had at the root, also before the app was started. */
    @Volatile
    private var seenVolumes: Set<String>? = null

    @Synchronized
    private fun noteVolumes(names: List<String>) {
        val prefs = context.getSharedPreferences(VOLUMES_PREFS, Context.MODE_PRIVATE)
        val seen = seenVolumes ?: prefs.getStringSet(KEY_SEEN_VOLUMES, null).orEmpty().toSet()
        val now = seen + names
        if (now.size != seen.size) prefs.edit().putStringSet(KEY_SEEN_VOLUMES, now).apply()
        seenVolumes = now
    }

    private fun StorageVolume.isReadable(): Boolean =
        state == Environment.MEDIA_MOUNTED || state == Environment.MEDIA_MOUNTED_READ_ONLY

    @Synchronized
    fun stopWatching() {
        watchEpoch++
        for (obs in observers.values) {
            obs.stopWatching()
        }
        observers.clear()
    }

    @Synchronized
    private fun currentWatchEpoch(): Long = watchEpoch

    /** A listing begun before [stopWatching] adds no watcher after it. */
    @Synchronized
    private fun watchDirectory(relPath: String, dir: File, epoch: Long) {
        if (epoch != watchEpoch || observers.containsKey(relPath)) return
        if (observers.size >= MAX_WATCHED_DIRS) {
            val eldest = observers.entries.iterator().next()
            eldest.value.stopWatching()
            observers.remove(eldest.key)
        }
        val mask = FileObserver.CREATE or
            FileObserver.DELETE or
            FileObserver.MOVED_FROM or
            FileObserver.MOVED_TO or
            FileObserver.CLOSE_WRITE
        @Suppress("DEPRECATION")
        val observer = object : FileObserver(dir.absolutePath, mask) {
            override fun onEvent(event: Int, file: String?) {
                if (!isFolderChange(event, mask, file)) return
                onChanged(relPath)
            }
        }
        runCatching {
            observer.startWatching()
            observers[relPath] = observer
        }
    }

    private fun moveToMediaStoreTrash(file: File): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
        return runCatching {
            val volume = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL)
            val projection = arrayOf(MediaStore.Files.FileColumns._ID)
            @Suppress("DEPRECATION")
            val selection = "${MediaStore.MediaColumns.DATA} = ?"
            val args = arrayOf(file.absolutePath)
            val id = context.contentResolver.query(volume, projection, selection, args, null)?.use { c ->
                if (c.moveToFirst()) c.getLong(0) else null
            } ?: return false
            val itemUri = ContentUris.withAppendedId(volume, id)
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.IS_TRASHED, 1)
            }
            context.contentResolver.update(itemUri, values, null, null) > 0
        }.getOrDefault(false)
    }

    private fun moveOrCopy(staged: File, dest: File) {
        if (dest.exists() && dest.isDirectory) {
            throw StorageFailure.Invalid("destination is a directory")
        }
        if (staged.renameTo(dest)) return
        // Beside it already, on a phone that won't rename onto a file that's there.
        if (staged.parentFile?.parentFile?.name == STAGING_DIR) {
            try {
                swapIn(staged, dest)
            } catch (e: java.io.IOException) {
                throw StorageFailure.Failed(e.message ?: "write failed")
            }
            return
        }
        // Another volume (an SD card): copy beside the file first, then swap it
        // in, so a copy that fails partway leaves the file that was there as it was.
        val temp = File(dest.parentFile, ".nectarlink-part-${java.util.UUID.randomUUID()}-${dest.name}")
        try {
            FileInputStream(staged).use { input ->
                FileOutputStream(temp).use { output ->
                    input.copyTo(output)
                    output.fd.sync()
                }
            }
            if (temp.length() != staged.length()) throw IOException("the copy isn't complete")
            swapIn(temp, dest)
            staged.delete()
        } catch (e: Exception) {
            temp.delete()
            throw StorageFailure.Failed(e.message ?: "write failed")
        }
    }

    // ---- SAF (Storage Access Framework) fallback ----

    private fun resolveSafDocId(treeUri: Uri, segments: List<String>): String {
        var currentDocId = DocumentsContract.getTreeDocumentId(treeUri)
        for (seg in segments) {
            currentDocId = findChildSafDoc(treeUri, currentDocId, seg)?.docId
                ?: throw StorageFailure.NotFound()
        }
        return currentDocId
    }

    private data class SafDocMeta(
        val docId: String,
        val name: String,
        val mime: String,
        val size: Long,
        val modified: Long,
    ) {
        val isDir: Boolean get() = mime == DocumentsContract.Document.MIME_TYPE_DIR
    }

    private fun listSafChildren(treeUri: Uri, parentDocId: String): List<SafDocMeta> =
        listAllSafChildren(treeUri, parentDocId).filterNot { it.name.startsWith(".nectarlink") }

    /** [listSafChildren], once what the app's end left of earlier saves there is cleared up. */
    private fun listTidiedSafChildren(treeUri: Uri, parentDocId: String): List<SafDocMeta> {
        val all = listAllSafChildren(treeUri, parentDocId)
        if (all.any { !it.isDir && it.name.startsWith(".nectarlink-") }) {
            val swap = PickedFolderSwap(TreeDocs(context.contentResolver, treeUri))
            if (swap.tidy(all.filterNot { it.isDir }.map { it.docId to it.name })) return listSafChildren(treeUri, parentDocId)
        }
        return all.filterNot { it.name.startsWith(".nectarlink") }
    }

    private fun listAllSafChildren(treeUri: Uri, parentDocId: String): List<SafDocMeta> {
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
        val result = ArrayList<SafDocMeta>()
        context.contentResolver.query(childrenUri, projection, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val id = c.getString(0) ?: continue
                val name = c.getString(1) ?: continue
                val mime = c.getString(2) ?: "application/octet-stream"
                val size = if (c.isNull(3)) 0L else c.getLong(3)
                val modified = if (c.isNull(4)) 0L else c.getLong(4)
                if (isValidName(name)) {
                    result.add(SafDocMeta(id, name, mime, size, modified))
                }
            }
        } ?: throw StorageFailure.Denied()
        return result
    }

    /**
     * The child called `name`. Shared storage ignores case and how accents are
     * encoded, so `Rock` finds `rock` rather than making `Rock (1)` beside it.
     */
    private fun findChildSafDoc(treeUri: Uri, parentDocId: String, name: String): SafDocMeta? =
        findSafDoc(listSafChildren(treeUri, parentDocId), name)

    private fun findSafDoc(children: List<SafDocMeta>, name: String): SafDocMeta? {
        return children.firstOrNull { it.name == name }
            ?: nameKey(name).let { key -> children.firstOrNull { nameKey(it.name) == key } }
    }

    private fun querySafDocMeta(treeUri: Uri, docId: String): SafDocMeta {
        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
        context.contentResolver.query(docUri, projection, null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                val name = c.getString(0) ?: ""
                val mime = c.getString(1) ?: "application/octet-stream"
                val size = if (c.isNull(2)) 0L else c.getLong(2)
                val modified = if (c.isNull(3)) 0L else c.getLong(3)
                return SafDocMeta(docId, name, mime, size, modified)
            }
        }
        throw StorageFailure.NotFound()
    }

    private fun listSaf(folders: List<SafFolder>, path: String): List<StorageEntry> {
        if (path.isEmpty()) {
            return folders.map {
                StorageEntry(name = it.name, size = 0uL, modified = 0L, isDir = true)
            }
        }
        val (folder, sub) = splitSafPath(folders, path)
        val docId = resolveSafDocId(folder.uri, sub)
        return listTidiedSafChildren(folder.uri, docId).map {
            StorageEntry(
                name = it.name,
                size = if (it.isDir) 0uL else it.size.coerceAtLeast(0L).toULong(),
                modified = it.modified,
                isDir = it.isDir,
            )
        }
    }

    private fun openReadSaf(folders: List<SafFolder>, path: String): StorageReadFile {
        val (folder, sub) = splitSafPath(folders, path)
        if (sub.isEmpty()) throw StorageFailure.NotFound()
        val docId = resolveSafDocId(folder.uri, sub)
        val meta = querySafDocMeta(folder.uri, docId)
        if (meta.isDir) throw StorageFailure.NotFound()
        val docUri = DocumentsContract.buildDocumentUriUsingTree(folder.uri, docId)
        val pfd = context.contentResolver.openFileDescriptor(docUri, "r")
            ?: throw StorageFailure.NotFound()
        val fd = pfd.detachFd()
        return StorageReadFile(
            source = FileToSend.Fd(fd = fd, name = meta.name, folder = null),
            size = meta.size.coerceAtLeast(0L).toULong(),
            modified = meta.modified,
        )
    }

    private fun ensureSafDir(treeUri: Uri, segments: List<String>): String {
        var currentDocId = DocumentsContract.getTreeDocumentId(treeUri)
        for (seg in segments) {
            val existing = findChildSafDoc(treeUri, currentDocId, seg)
            currentDocId = if (existing != null) {
                if (!existing.isDir) throw StorageFailure.Invalid("path component is a file")
                existing.docId
            } else {
                val parentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, currentDocId)
                val created = DocumentsContract.createDocument(
                    context.contentResolver,
                    parentUri,
                    DocumentsContract.Document.MIME_TYPE_DIR,
                    seg,
                ) ?: throw StorageFailure.Failed("cannot create SAF directory")
                DocumentsContract.getDocumentId(created)
            }
        }
        return currentDocId
    }

    private fun writeSaf(
        folders: List<SafFolder>,
        path: String,
        staged: File,
        modified: Long?,
    ): StorageWriteDone {
        val (folder, sub) = splitSafPath(folders, path)
        if (sub.isEmpty()) throw StorageFailure.Invalid("cannot overwrite root folder")
        val parentDocId = ensureSafDir(folder.uri, sub.dropLast(1))
        val fileName = sub.last()
        val existing = findSafDoc(listTidiedSafChildren(folder.uri, parentDocId), fileName)
        if (existing != null && existing.isDir) throw StorageFailure.Invalid("destination is a directory")
        val size = staged.length()
        val saved = try {
            // Under the name the file has, which can differ in case from the one asked for.
            PickedFolderSwap(TreeDocs(context.contentResolver, folder.uri))
                .save(parentDocId, existing?.name ?: fileName, existing?.docId, size) { FileInputStream(staged) }
        } catch (e: IOException) {
            throw StorageFailure.Failed(e.message ?: "SAF write failed")
        }
        // A picked folder can't take the PC's date, so the file has the time it
        // was written. Say so: the PC compares this with what the phone lists later.
        val written = runCatching {
            querySafDocMeta(folder.uri, saved).modified
        }.getOrDefault(0L)
        return StorageWriteDone(
            size = size.toULong(),
            modified = if (written > 0L) written else System.currentTimeMillis(),
        )
    }

    private fun mkdirSaf(folders: List<SafFolder>, path: String) {
        val (folder, sub) = splitSafPath(folders, path)
        if (sub.isEmpty()) return
        ensureSafDir(folder.uri, sub)
    }

    private fun renameSaf(folders: List<SafFolder>, from: String, to: String, replace: Boolean) {
        val (srcFolder, srcSub) = splitSafPath(folders, from)
        val (dstFolder, dstSub) = splitSafPath(folders, to)
        if (srcFolder.uri != dstFolder.uri || srcSub.isEmpty() || dstSub.isEmpty()) {
            throw StorageFailure.Unsupported()
        }
        val treeUri = srcFolder.uri
        val docId = resolveSafDocId(treeUri, srcSub)
        // Only the very same path is nothing to do: one that differs only in
        // case is a rename (Photo.jpg to photo.jpg), as on all-files storage.
        if (srcSub == dstSub) return
        if (safPathWithin(dstSub, srcSub)) {
            throw StorageFailure.Invalid("cannot move a folder into itself")
        }
        val moving = querySafDocMeta(treeUri, docId)
        val srcParentId = resolveSafDocId(treeUri, srcSub.dropLast(1))
        val dstParentId = ensureSafDir(treeUri, dstSub.dropLast(1))
        // Anything at `to` refuses the move. With [replace], a file
        // takes the place of a file; never of a folder.
        val existing = findChildSafDoc(treeUri, dstParentId, dstSub.last())
        if (existing != null && existing.docId != docId) {
            if (!(replace && !existing.isDir && !moving.isDir)) {
                throw StorageFailure.Failed("a file or folder with that name already exists")
            }
            try {
                PickedFolderSwap(TreeDocs(context.contentResolver, treeUri))
                    .moveOver(docId, srcParentId, dstParentId, existing.docId, dstSub.last())
            } catch (e: IOException) {
                throw StorageFailure.Failed(e.message ?: "SAF rename failed")
            }
            return
        }

        var docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
        if (srcParentId != dstParentId) {
            val srcParentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, srcParentId)
            val dstParentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, dstParentId)
            docUri = DocumentsContract.moveDocument(
                context.contentResolver,
                docUri,
                srcParentUri,
                dstParentUri,
            ) ?: throw StorageFailure.Failed("SAF move failed")
        }
        if (moving.name != dstSub.last()) {
            DocumentsContract.renameDocument(context.contentResolver, docUri, dstSub.last())
                ?: throw StorageFailure.Failed("SAF rename failed")
        }
    }

    private fun deleteSaf(folders: List<SafFolder>, path: String) {
        val (folder, sub) = splitSafPath(folders, path)
        if (sub.isEmpty()) throw StorageFailure.Denied()
        val docId = resolveSafDocId(folder.uri, sub)
        val docUri = DocumentsContract.buildDocumentUriUsingTree(folder.uri, docId)
        if (!DocumentsContract.deleteDocument(context.contentResolver, docUri)) {
            throw StorageFailure.Failed("SAF delete failed")
        }
    }

    data class SafFolder(val name: String, val uri: Uri)

    companion object {
        private const val PREFS_NAME = "nectarlink_storage_saf"
        private const val VOLUMES_PREFS = "nectarlink_storage_volumes"
        private const val KEY_SEEN_VOLUMES = "seen"
        private const val KEY_TREES = "trees"
        /** Enough for a synced folder and the folders in it: past this, a PC finds changes only when it next looks. */
        private const val MAX_WATCHED_DIRS = 64
        private const val STAGING_DIR = ".nectarlink-staging"
        private const val STAGED_KEPT_MS = 24L * 60 * 60 * 1000

        /** Removes uploads in [dir] that broke off and that nothing went on with for a day. */
        internal fun removeOldStaged(dir: File, now: Long) {
            for (peer in dir.listFiles().orEmpty()) {
                for (part in peer.listFiles().orEmpty()) {
                    if (part.isFile && now - part.lastModified() > STAGED_KEPT_MS) part.delete()
                }
            }
        }

        /**
         * Whether a folder watcher's event is a change to report. Android also delivers
         * events outside the mask, such as IGNORED when a watcher stops: reporting that one
         * had the PC list the folder again, which pushed out the next watcher, and so on.
         * NectarLink's own temporary files don't count either.
         */
        internal fun isFolderChange(event: Int, mask: Int, file: String?): Boolean =
            (event and mask) != 0 && !(file != null && file.startsWith(".nectarlink"))

        /**
         * Puts the finished copy [temp] in place of [dest]. Some phones' shared storage
         * won't rename onto a file that's already there (#1495), so a file the PC
         * updates then never arrived: the one there is moved aside first, and when even
         * that rename fails, the copy is written over it directly.
         *
         * The file that was there is never lost on the way: it's kept under a temporary
         * name (moved, or copied where renames fail) until the new copy is in its place,
         * and put back if that fails. If even putting it back fails, it stays under that
         * name. [temp] is left for the caller when this throws.
         */
        internal fun swapIn(
            temp: File,
            dest: File,
            rename: (File, File) -> Boolean = File::renameTo,
            copy: (File, File) -> Unit = ::copyOver,
        ) {
            if (rename(temp, dest)) return
            if (!dest.exists()) {
                // Nothing there to keep.
                try {
                    copy(temp, dest)
                } catch (e: IOException) {
                    dest.delete()
                    throw IOException("can't put the copy in place: ${e.message}", e)
                }
                temp.delete()
                return
            }
            val old = File(dest.parentFile, ".nectarlink-old-${java.util.UUID.randomUUID()}-${dest.name}")
            val moved = rename(dest, old)
            if (!moved) {
                try {
                    copy(dest, old)
                } catch (e: IOException) {
                    // The file there wasn't touched.
                    old.delete()
                    throw IOException("can't keep the file there while replacing it: ${e.message}", e)
                }
            }
            try {
                if (!(moved && rename(temp, dest))) copy(temp, dest)
            } catch (e: IOException) {
                val restored = try {
                    if (moved) {
                        dest.delete()
                        if (!rename(old, dest)) copy(old, dest)
                    } else {
                        copy(old, dest)
                    }
                    true
                } catch (_: IOException) {
                    false
                }
                if (restored) old.delete()
                val kept = if (restored) "" else "; the file that was there is kept as ${old.name}"
                throw IOException("can't put the copy in place: ${e.message}$kept", e)
            }
            old.delete()
            temp.delete()
        }

        /** Writes [from] over [to] and syncs it. */
        private fun copyOver(from: File, to: File) {
            FileInputStream(from).use { input ->
                FileOutputStream(to).use { output ->
                    input.copyTo(output)
                    output.fd.sync()
                }
            }
        }

        private const val THUMB_POOL_THREADS = 4
        private const val THUMB_MAX_QUEUED = 8
        private const val THUMB_TIMEOUT_MS = 5_000L
        const val TOGGLE_NAME = "storage"

        private val thumbPool = ThreadPoolExecutor(
            THUMB_POOL_THREADS,
            THUMB_POOL_THREADS,
            30L,
            TimeUnit.SECONDS,
            ArrayBlockingQueue(THUMB_MAX_QUEUED),
            { r -> Thread(r, "nectarlink-storage-thumb").apply { isDaemon = true } },
        ).apply { allowCoreThreadTimeOut(true) }

        private val PHOTO_EXTENSIONS = setOf(
            "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "avif", "dng",
        )

        private val VIDEO_EXTENSIONS = setOf(
            "mp4", "mov", "mkv", "webm", "avi", "3gp", "m4v", "wmv", "ts",
        )

        private val MEDIA_EXTENSIONS = setOf(
            "jpg", "jpeg", "png", "webp", "gif", "heic", "heif",
            "mp4", "mov", "mkv", "webm", "avi",
            "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus",
        )

        fun sharedRoot(): File = Environment.getExternalStorageDirectory()

        internal fun offersAllFiles(play: Boolean, sdk: Int, legacy: Boolean): Boolean =
            !play && (sdk != Build.VERSION_CODES.Q || legacy)

        fun offersAllFiles(): Boolean = offersAllFiles(
            BuildConfig.PLAY,
            Build.VERSION.SDK_INT,
            Build.VERSION.SDK_INT != Build.VERSION_CODES.Q || Environment.isExternalStorageLegacy(),
        )

        /** Whether full shared-storage access (`MANAGE_EXTERNAL_STORAGE` on Android 11+) is granted. */
        fun hasAllFilesAccess(context: Context): Boolean =
            // The Play build never has it, even with an app-op left over from the GitHub
            // build it was installed over, or (Android 8 and 9) with the storage
            // permission Photos brings along.
            if (BuildConfig.PLAY) {
                false
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Environment.isExternalStorageManager()
            } else if (Build.VERSION.SDK_INT == Build.VERSION_CODES.Q && !Environment.isExternalStorageLegacy()) {
                false
            } else {
                ContextCompat.checkSelfPermission(
                    context,
                    Manifest.permission.READ_EXTERNAL_STORAGE,
                ) == PackageManager.PERMISSION_GRANTED &&
                    ContextCompat.checkSelfPermission(
                        context,
                        Manifest.permission.WRITE_EXTERNAL_STORAGE,
                    ) == PackageManager.PERMISSION_GRANTED
            }

        /** Whether this phone can serve storage right now (All files access or at least one SAF folder). */
        fun hasAnyAccess(context: Context): Boolean =
            hasAllFilesAccess(context) || safFolders(context).isNotEmpty()

        /** Capabilities offered by this phone's storage service when access is granted. */
        fun capabilities(context: Context): List<String> =
            if (hasAnyAccess(context)) listOf(CapabilityIds.STORAGE_READ, CapabilityIds.STORAGE_WRITE, CapabilityIds.STORAGE_THUMB) else emptyList()

        /**
         * Intent to open Android's "All files access" settings screen for NectarLink. Where
         * All files access isn't offered ([offersAllFiles]: the Play build, which Play keeps
         * from it, and Android 10's scoped storage) it opens the folder picker instead
         * ([PickFolderActivity]).
         */
        fun allFilesAccessIntent(context: Context): Intent {
            if (!offersAllFiles()) {
                return Intent(context, PickFolderActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val perApp = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.fromParts("package", context.packageName, null),
                ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (perApp.resolveActivity(context.packageManager) != null) {
                    return perApp
                }
                return Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            return Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }

        /**
         * Cleans a SAF folder display name for both storage path segments and
         * the `"$name|$uri"` SharedPreferences entry format (stripping `|`,
         * path separators, control chars, `.`/`..`, and capping UTF-8 bytes so
         * deduplication suffixes still satisfy [isValidName]).
         */
        internal fun sanitizeSafFolderName(rawName: String): String {
            val cleaned = rawName
                .filter { it != '/' && it != '\\' && it != '|' && !it.isISOControl() }
                .trim()
            if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") return "Folder"
            val sb = StringBuilder()
            var bytes = 0
            var i = 0
            while (i < cleaned.length) {
                val cp = cleaned.codePointAt(i)
                val count = Character.charCount(cp)
                val chunk = cleaned.substring(i, i + count)
                val next = chunk.toByteArray(Charsets.UTF_8).size
                if (bytes + next > 200) break
                sb.append(chunk)
                bytes += next
                i += count
            }
            val bounded = sb.toString().trim()
            return bounded.takeIf { isValidName(it) } ?: "Folder"
        }

        /**
         * Parses a `"$name|$uri"` SharedPreferences entry. Checks `|content://`
         * first so legacy entries saved with an unsanitized `|` in the folder
         * name still recover their real tree URI.
         */
        internal fun parseSafEntry(entry: String): Pair<String, String>? {
            val contentIdx = entry.indexOf("|content://", ignoreCase = true)
            val idx = if (contentIdx > 0) contentIdx else entry.indexOf('|')
            if (idx <= 0) return null
            val name = entry.substring(0, idx)
            val rawUri = entry.substring(idx + 1)
            if (rawUri.isEmpty()) return null
            return name to rawUri
        }

        /** Persists a folder picked via `ACTION_OPEN_DOCUMENT_TREE`. */
        fun addSafFolder(context: Context, treeUri: Uri) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            runCatching { context.contentResolver.takePersistableUriPermission(treeUri, flags) }
            val rawName = runCatching {
                val docId = DocumentsContract.getTreeDocumentId(treeUri)
                docId.substringAfterLast(':').substringAfterLast('/').ifEmpty { "Folder" }
            }.getOrDefault("Folder")
            val cleanName = sanitizeSafFolderName(rawName)
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val current = prefs.getStringSet(KEY_TREES, emptySet()).orEmpty().toMutableSet()
            current.removeAll { parseSafEntry(it)?.second == treeUri.toString() }
            var uniqueName = cleanName
            var suffix = 2
            val existingNames = current.mapNotNull { parseSafEntry(it)?.first }.toSet()
            while (uniqueName in existingNames) {
                uniqueName = "$cleanName ($suffix)"
                suffix++
            }
            current.add("$uniqueName|$treeUri")
            prefs.edit().putStringSet(KEY_TREES, current).apply()
        }

        /**
         * Removes a previously picked SAF folder. Releases write access right
         * away and hands the read grant over to [OutgoingFiles] so an active or
         * queued folder transfer referencing that tree can finish before read
         * access is revoked.
         */
        fun removeSafFolder(context: Context, name: String) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val current = prefs.getStringSet(KEY_TREES, emptySet()).orEmpty().toMutableSet()
            val removed = current.filter { parseSafEntry(it)?.first == name }
            current.removeAll(removed.toSet())
            prefs.edit().putStringSet(KEY_TREES, current).commit()
            for (entry in removed) {
                val rawUri = parseSafEntry(entry)?.second ?: continue
                // Received files are saved there too.
                if (rawUri in app.nectarlink.android.files.ReceiveDestination.trees(context)) continue
                val uri = runCatching { Uri.parse(rawUri) }.getOrNull()
                if (uri != null) {
                    runCatching {
                        context.contentResolver.releasePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                        )
                    }
                    app.nectarlink.android.files.OutgoingFiles.adoptGrantForPruning(context, rawUri)
                }
            }
        }

        /** Lists currently persisted SAF folders. */
        fun safFolders(context: Context): List<SafFolder> {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val persisted = runCatching {
                context.contentResolver.persistedUriPermissions
                    .filter { it.isReadPermission }
                    .map { it.uri }
                    .toSet()
            }.getOrNull()
            return filterPersistedSafEntries(
                rawEntries = prefs.getStringSet(KEY_TREES, emptySet()).orEmpty(),
                persistedUris = persisted,
                parseUri = { raw -> runCatching { Uri.parse(raw) }.getOrNull() },
            ).map { (name, uri) -> SafFolder(name, uri) }
        }

        /** Raw tree URI strings currently registered as Phone Storage SAF folders. */
        internal fun safFolderUriStrings(context: Context): Set<String> {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            return prefs.getStringSet(KEY_TREES, emptySet()).orEmpty()
                .mapNotNullTo(linkedSetOf()) { entry ->
                    parseSafEntry(entry)?.second
                }
        }

        internal fun <U> filterPersistedSafEntries(
            rawEntries: Set<String>,
            persistedUris: Set<U>?,
            parseUri: (String) -> U?,
        ): List<Pair<String, U>> = rawEntries
            .mapNotNull { entry ->
                val (name, rawUri) = parseSafEntry(entry) ?: return@mapNotNull null
                val uri = parseUri(rawUri) ?: return@mapNotNull null
                if (persistedUris != null && uri !in persistedUris) return@mapNotNull null
                name to uri
            }
            .sortedBy { it.first.lowercase() }

        /**
         * Names for removable volumes at the root, from their descriptions ("SD
         * card"): unique, and different from every name `taken` reports.
         */
        internal fun volumeNames(volumes: List<Pair<String, File>>, taken: (String) -> Boolean): List<Volume> {
            val used = HashSet<String>()
            return volumes.map { (description, dir) ->
                val base = description.filter { it != '/' && it != '\\' && !it.isISOControl() }
                    .trim()
                    .take(64)
                    .ifEmpty { "SD card" }
                var name = base
                var n = 2
                while (!isValidName(name) || name in used || taken(name)) {
                    name = "$base ($n)"
                    n++
                }
                used += name
                Volume(name, dir)
            }
        }

        /**
         * Where a protocol path lives: on the removable volume its first
         * segment names, at the rest of the path, or else in internal storage.
         * One that's only among the names [seen] before was taken out: nothing
         * is there, unless internal storage has a folder of that name. What was
         * meant for the card would otherwise go into a new folder there.
         */
        internal fun locate(
            volumes: List<Volume>,
            path: String,
            internal: File = sharedRoot(),
            seen: Set<String> = emptySet(),
        ): Pair<File, String> {
            val first = path.substringBefore('/')
            val volume = volumes.firstOrNull { it.name == first }
            if (volume == null) {
                if (first in seen && !File(internal, first).exists()) throw StorageFailure.NotFound()
                return internal to path
            }
            return volume.dir to path.substringAfter('/', missingDelimiterValue = "")
        }

        internal fun blockedDirs(context: Context, root: File): List<File> = buildList {
            add(File("/data"))
            add(File(root, "Android/data"))
            add(File(root, "Android/obb"))
            context.dataDir?.let { add(it) }
            context.filesDir?.let { add(it) }
            context.noBackupFilesDir?.let { add(it) }
            context.cacheDir?.let { add(it) }
            context.externalCacheDir?.let { add(it) }
            context.getExternalFilesDir(null)?.let { add(it) }
        }

        /** How shared storage compares names: case and accent encoding aside. */
        internal fun nameKey(name: String): String =
            Normalizer.normalize(name.lowercase(Locale.ROOT), Normalizer.Form.NFC)

        /** Whether [child] is strictly inside [parent], as shared storage compares names. */
        internal fun safPathWithin(child: List<String>, parent: List<String>): Boolean =
            child.size > parent.size && parent.indices.all { nameKey(child[it]) == nameKey(parent[it]) }

        /**
         * Splits a SAF relative path into its granted root folder and nested segments.
         * Falls back to [nameKey] matching (consistent with [findChildSafDoc]) so a
         * typed root folder name differing only in case or accent encoding still resolves.
         */
        internal fun splitSafPath(folders: List<SafFolder>, path: String): Pair<SafFolder, List<String>> {
            val parts = path.split('/')
            val rootName = parts.first()
            val folder = folders.firstOrNull { it.name == rootName }
                ?: nameKey(rootName).let { key -> folders.firstOrNull { nameKey(it.name) == key } }
                ?: throw StorageFailure.NotFound()
            return folder to parts.drop(1)
        }

        /** The ID of the phone's own storage: it's always the same one. */
        internal const val INTERNAL_ID = "internal"

        /** The room on the disk [root] is on. A disk that says nothing has 0 bytes in all. */
        internal fun spaceOn(root: File): StorageSpace? {
            val total = root.totalSpace
            if (total <= 0L) return null
            return StorageSpace(free = root.usableSpace.coerceIn(0L, total).toULong(), total = total.toULong())
        }

        /**
         * The ID of the storage a picked folder is on. Android's own file provider names it
         * first in the folder's ID (`1A2B-3C4D:Films`); of another app's folder it can't be told.
         */
        internal fun treeStorageId(tree: Uri): String? {
            if (tree.authority != "com.android.externalstorage.documents") return null
            val id = DocumentsContract.getTreeDocumentId(tree).substringBefore(':', missingDelimiterValue = "")
            return when (id) {
                "" -> null
                "primary", "home" -> INTERNAL_ID
                else -> id.uppercase(Locale.ROOT)
            }
        }

        internal fun isMediaFile(file: File): Boolean =
            file.extension.lowercase() in MEDIA_EXTENSIONS

        internal fun fileExtension(pathOrName: String): String {
            val name = pathOrName.substringAfterLast('/')
            val dot = name.lastIndexOf('.')
            if (dot <= 0 || dot == name.lastIndex) return ""
            return name.substring(dot + 1).lowercase(Locale.ROOT)
        }

        internal fun isPhotoExtension(pathOrName: String): Boolean =
            fileExtension(pathOrName) in PHOTO_EXTENSIONS

        internal fun isVideoExtension(pathOrName: String): Boolean =
            fileExtension(pathOrName) in VIDEO_EXTENSIONS

        /** Validates a single path segment (no `/`, `\`, `..`, `.`, NUL, or control chars). */
        internal fun isValidName(name: String): Boolean {
            if (name.isEmpty() || name.toByteArray(Charsets.UTF_8).size > 255 || name == "." || name == "..") return false
            return name.all { c -> c != '/' && c != '\\' && c != '\u0000' && !c.isISOControl() }
        }

        /** Validates a non-empty relative path (`a/b/c`). */
        internal fun isValidPath(path: String): Boolean {
            if (path.isEmpty() || path.toByteArray(Charsets.UTF_8).size > 1024 || path.startsWith('/') || path.endsWith('/')) {
                return false
            }
            val segments = path.split('/')
            return segments.size <= 32 && segments.all(::isValidName)
        }

        /** Validates a directory path (`""` for the root or a valid relative path). */
        internal fun isValidDirPath(path: String): Boolean =
            path.isEmpty() || isValidPath(path)

        /** Normalized path segments via [nameKey] for consistent comparison on case-insensitive storage. */
        private fun pathKeys(path: String): List<String> {
            val sep = File.separatorChar
            val hasLeadingSep = path.startsWith(sep)
            val segments = path.split(sep).filter { it.isNotEmpty() }.map(::nameKey)
            return if (hasLeadingSep) listOf("") + segments else segments
        }

        /** Whether [path] is [ancestor] itself or inside it, comparing normalized segments. */
        private fun isSameOrDescendant(path: List<String>, ancestor: List<String>): Boolean =
            ancestor.isNotEmpty() &&
                path.size >= ancestor.size &&
                ancestor.indices.all { path[it] == ancestor[it] }

        /** The blocked folders worked out once, for a pass over many files. */
        internal class BlockedPaths(val keys: List<List<String>>)

        internal fun blockedPaths(blocked: List<File>): BlockedPaths =
            BlockedPaths(blocked.map { b -> pathKeys(runCatching { b.canonicalPath }.getOrDefault(b.absolutePath)) })

        internal fun isInsideRoot(canonRoot: File, blocked: List<File>, candidate: File): Boolean =
            isInsideRoot(canonRoot, blockedPaths(blocked), candidate)

        internal fun isInsideRoot(canonRoot: File, blocked: BlockedPaths, candidate: File): Boolean {
            val rootPath = canonRoot.path
            val candPath = candidate.path
            val underRoot = candPath == rootPath ||
                candPath.startsWith(if (rootPath.endsWith(File.separator)) rootPath else "$rootPath${File.separator}")
            if (!underRoot) return false
            val candKeys = pathKeys(candPath)
            return blocked.keys.none { isSameOrDescendant(candKeys, it) }
        }

        internal fun isSymlink(file: File): Boolean =
            runCatching { Files.isSymbolicLink(file.toPath()) }.getOrDefault(false)

        /** True when `candidate` is or contains any directory in `blocked` (e.g. `Android` contains `Android/data`). */
        internal fun containsBlockedDir(candidate: File, blocked: List<File>): Boolean =
            containsBlockedDir(candidate, blockedPaths(blocked))

        internal fun containsBlockedDir(candidate: File, blocked: BlockedPaths): Boolean {
            val candPath = runCatching { candidate.canonicalPath }.getOrDefault(candidate.absolutePath)
            val candKeys = pathKeys(candPath)
            return blocked.keys.any { isSameOrDescendant(it, candKeys) }
        }

        /**
         * Resolves an entry inside `root` for `delete` or `rename`, canonicalizing
         * parent segments while preserving the final segment as the link itself if
         * it is a symbolic link (after verifying its target is also inside `root`).
         */
        internal fun resolveEntryInRoot(
            root: File,
            blocked: List<File>,
            rel: String,
        ): File {
            if (!isValidPath(rel)) throw StorageFailure.Invalid("invalid storage path")
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            if (!isInsideRoot(canonRoot, blocked, canonRoot)) throw StorageFailure.Denied()

            val segments = rel.split('/')
            var cur = canonRoot
            for (i in 0 until segments.size - 1) {
                cur = File(cur, segments[i])
                if (!cur.exists() && !isSymlink(cur)) {
                    throw StorageFailure.NotFound()
                }
                val target = runCatching { cur.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
                if (!isInsideRoot(canonRoot, blocked, target)) {
                    throw StorageFailure.Denied()
                }
                cur = target
            }
            val leaf = File(cur, segments.last())
            if (!leaf.exists() && !isSymlink(leaf)) {
                throw StorageFailure.NotFound()
            }
            val leafTarget = runCatching { leaf.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
            if (!isInsideRoot(canonRoot, blocked, leafTarget)) {
                throw StorageFailure.Denied()
            }
            return if (isSymlink(leaf)) leaf else leafTarget
        }

        /**
         * Deletes [target] for the PC. Not there to begin with is [StorageFailure.NotFound],
         * which the PC takes as done; and once it's gone it's deleted, even if a step
         * along the way said otherwise. Only a target still there is a failure.
         */
        internal fun deleteEntry(target: File, canonRoot: File, blocked: List<File>) {
            if (!target.exists() && !isSymlink(target)) throw StorageFailure.NotFound()
            if (!deleteTreeSafely(target, canonRoot, blocked) && (target.exists() || isSymlink(target))) {
                throw StorageFailure.Failed("delete failed")
            }
        }

        /**
         * Deletes `file` recursively without following symbolic links into target
         * directories and without deleting any ancestor of a blocked directory.
         */
        internal fun deleteTreeSafely(file: File, canonRoot: File, blocked: List<File>): Boolean =
            deleteTreeSafely(file, canonRoot, blockedPaths(blocked))

        private fun deleteTreeSafely(file: File, canonRoot: File, blocked: BlockedPaths): Boolean {
            if (isSymlink(file)) {
                return runCatching { Files.deleteIfExists(file.toPath()) }.getOrDefault(false) || file.delete()
            }
            val canon = runCatching { file.canonicalFile }.getOrNull() ?: return false
            if (!isInsideRoot(canonRoot, blocked, canon) || containsBlockedDir(canon, blocked)) {
                return false
            }
            if (file.isDirectory) {
                val children = file.listFiles() ?: return false
                for (child in children) {
                    if (!deleteTreeSafely(child, canonRoot, blocked)) {
                        return false
                    }
                }
            }
            return runCatching { Files.deleteIfExists(file.toPath()) }.getOrDefault(false) || file.delete()
        }

        /**
         * Resolves an existing path inside `root`, rejecting `..`, absolute
         * paths, blocked directories, and symlinks pointing outside `root`.
         */
        internal fun resolveExistingInRoot(
            root: File,
            blocked: List<File>,
            rel: String,
            allowRoot: Boolean,
        ): File {
            val valid = if (allowRoot) isValidDirPath(rel) else isValidPath(rel)
            if (!valid) throw StorageFailure.Invalid("invalid storage path")
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            if (!isInsideRoot(canonRoot, blocked, canonRoot)) throw StorageFailure.Denied()
            if (rel.isEmpty()) return canonRoot

            var cur = canonRoot
            for (seg in rel.split('/')) {
                cur = File(cur, seg)
                if (!cur.exists() && !isSymlink(cur)) {
                    throw StorageFailure.NotFound()
                }
                val target = runCatching { cur.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
                if (!isInsideRoot(canonRoot, blocked, target)) {
                    throw StorageFailure.Denied()
                }
                cur = target
            }
            val finalCanon = runCatching { cur.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            if (!finalCanon.exists()) throw StorageFailure.NotFound()
            if (!isInsideRoot(canonRoot, blocked, finalCanon)) throw StorageFailure.Denied()
            return finalCanon
        }

        /**
         * Resolves a target path (which may not exist yet) inside `root`,
         * verifying that every existing ancestor stays inside `root` and is
         * not a symlink escaping `root` or entering a blocked directory.
         */
        internal fun resolveTargetInRoot(
            root: File,
            blocked: List<File>,
            rel: String,
        ): File {
            if (!isValidPath(rel)) throw StorageFailure.Invalid("invalid storage path")
            val canonRoot = runCatching { root.canonicalFile }.getOrElse { throw StorageFailure.NotFound() }
            if (!isInsideRoot(canonRoot, blocked, canonRoot)) throw StorageFailure.Denied()

            var cur = canonRoot
            for (seg in rel.split('/')) {
                cur = File(cur, seg)
                if (cur.exists() || isSymlink(cur)) {
                    val target = runCatching { cur.canonicalFile }.getOrElse { throw StorageFailure.Denied() }
                    if (!isInsideRoot(canonRoot, blocked, target)) {
                        throw StorageFailure.Denied()
                    }
                    cur = target
                } else {
                    val absCheck = File(cur.absolutePath)
                    if (!isInsideRoot(canonRoot, blocked, absCheck)) {
                        throw StorageFailure.Denied()
                    }
                }
            }
            return cur
        }
    }
}

/** An SD card or USB drive, shown as the folder `name` at the root, and its own [id] if it has one. */
internal data class Volume(val name: String, val dir: File, val id: String? = null)
