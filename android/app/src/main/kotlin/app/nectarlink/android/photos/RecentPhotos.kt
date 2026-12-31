// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.Manifest
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Log
import android.util.Size
import android.webkit.MimeTypeMap
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import app.nectarlink.core.FileToSend
import app.nectarlink.core.Photo
import app.nectarlink.core.PhotoAlbum
import app.nectarlink.core.PhotoItem
import app.nectarlink.core.PhotoThumb
import app.nectarlink.core.ReadFailure
import java.util.concurrent.Callable
import java.util.concurrent.Executors

/**
 * Photos, screenshots and videos for PCs (docs/protocol/photos.md): watches
 * the phone's gallery while the app runs, reports each new photo with a small
 * preview, notifies PCs when the library changes, and answers gallery album,
 * item, thumbnail, and full-file queries.
 */
internal class RecentPhotos(
    context: Context,
    private val onPhoto: (Photo) -> Unit,
    private val onScreenshot: (Uri, Long) -> Unit,
    private val onChanged: () -> Unit = {},
) {
    private val context = context.applicationContext
    private val prefs = prefsOf(context)
    private val handler = Handler(Looper.getMainLooper())
    private var observer: ContentObserver? = null
    @Volatile private var watchingSince = Long.MAX_VALUE
    private val check = Runnable { checkExecutor.execute { checkNow() } }

    /** Starts watching (when allowed); only photos from now on are new. */
    fun start() {
        if (observer != null || !hasAccess(context)) return
        watchingSince = System.currentTimeMillis()
        if (!prefs.contains(LAST_SEEN)) prefs.edit { putLong(LAST_SEEN, watchingSince / 1000) }
        observer = object : ContentObserver(handler) {
            // A new picture changes several rows (pending, then done): wait
            // for it to settle.
            override fun onChange(selfChange: Boolean) {
                handler.removeCallbacks(check)
                handler.postDelayed(check, SETTLE_MS)
            }
        }.also {
            context.contentResolver.registerContentObserver(IMAGES_URI, true, it)
            context.contentResolver.registerContentObserver(VIDEOS_URI, true, it)
        }
    }

    fun stop() {
        observer?.let { context.contentResolver.unregisterContentObserver(it) }
        observer = null
        watchingSince = Long.MAX_VALUE
        handler.removeCallbacks(check)
    }

    @Synchronized
    private fun checkNow() {
        onChanged()
        val nowSeconds = System.currentTimeMillis() / 1000
        val lastSeen = prefs.getLong(LAST_SEEN, nowSeconds)
        val lastId = prefs.getLong(LAST_ID, Long.MAX_VALUE)
        val window = newSince(lastSeen, lastId, nowSeconds)
        var newest = window.after
        var newestId = window.afterId
        val columns = arrayOf(
            MediaStore.Images.Media._ID,
            MediaStore.Images.Media.DISPLAY_NAME,
            MediaStore.Images.Media.SIZE,
            MediaStore.Images.Media.DATE_ADDED,
            MediaStore.Images.ImageColumns.DATE_TAKEN,
            MediaStore.Images.ImageColumns.BUCKET_DISPLAY_NAME,
        )
        val pending = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) " AND ${MediaStore.Images.Media.IS_PENDING} = 0" else ""
        val found = runCatching {
            context.contentResolver.query(
                IMAGES_URI,
                columns,
                "(${MediaStore.Images.Media.DATE_ADDED} > ? OR (${MediaStore.Images.Media.DATE_ADDED} = ? AND ${MediaStore.Images.Media._ID} > ?)) " +
                    "AND ${MediaStore.Images.Media.DATE_ADDED} <= ?$pending",
                arrayOf(window.after.toString(), window.after.toString(), window.afterId.toString(), window.until.toString()),
                "${MediaStore.Images.Media.DATE_ADDED} ASC, ${MediaStore.Images.Media._ID} ASC",
            )?.use { cursor ->
                buildList {
                    while (cursor.moveToNext()) {
                        val added = cursor.getLong(3)
                        val id = cursor.getLong(0)
                        newest = added
                        newestId = id
                        val album = cursor.getString(5).orEmpty()
                        val name = cursor.getString(1) ?: "photo.jpg"
                        val taken = cursor.getLong(4).takeIf { it > 0 }
                        add(Found(id, name, cursor.getLong(2), added, taken, album))
                    }
                }
            }.orEmpty()
        }.getOrElse {
            Log.w(TAG, "can't look for new photos", it)
            return
        }
        if (newest != lastSeen || newestId != lastId) {
            prefs.edit {
                putLong(LAST_SEEN, newest)
                putLong(LAST_ID, newestId)
            }
        }
        val report = found.filterNot { isIgnoredMediaId(it.id) || it.id == lastId }
        val now = System.currentTimeMillis()
        report.mapNotNull { photo ->
            val taken = photo.taken ?: return@mapNotNull null
            if (isFreshScreenshot(photo.album, photo.name, taken, watchingSince, now)) photo to taken else null
        }.maxByOrNull { it.second }?.let { (photo, taken) ->
            onScreenshot(ContentUris.withAppendedId(IMAGES_URI, photo.id), taken)
        }
        // A burst (a camera's burst mode, a downloaded album) isn't news
        // photo by photo: only the latest few.
        for (photo in report.takeLast(MAX_PER_CHECK)) {
            val thumb = encodeThumbnail(context, IMAGES_URI, photo.id, isVideo = false, PREVIEW_PX, MAX_PREVIEW_BYTES) ?: continue
            onPhoto(Photo(IMAGE_PREFIX + photo.id, photo.name, photo.size.coerceAtLeast(0L).toULong(), photo.taken?.div(1000) ?: photo.added, photo.album.contains("Screenshot", ignoreCase = true), thumb))
        }
    }

    private data class Found(
        val id: Long, val name: String, val size: Long, val added: Long, val taken: Long?, val album: String,
    )

    companion object {
        private const val TAG = "RecentPhotos"
        private val checkExecutor = Executors.newSingleThreadExecutor { r ->
            Thread(r, "nectarlink-photos-check").apply { isDaemon = true }
        }
        private val thumbPool = Executors.newFixedThreadPool(
            minOf(6, Runtime.getRuntime().availableProcessors().coerceAtLeast(2)),
        ) { r ->
            Thread(r, "nectarlink-photo-thumb").apply { isDaemon = true }
        }
        private const val LAST_SEEN = "lastSeen"
        private const val LAST_ID = "lastId"
        private const val PLACE_ASKED = "placeAsked"
        private const val IMAGE_PREFIX = "media:"
        private const val VIDEO_PREFIX = "video:"
        private const val SETTLE_MS = 1500L
        /** How far back a check looks when it can't go on from the last photo, in seconds. */
        private const val LOOK_BACK_S = 10L
        private const val MAX_PER_CHECK = 3
        private const val PREVIEW_PX = 512
        private const val MAX_PREVIEW_BYTES = 96 * 1024
        private const val MAX_BATCH = 24
        private const val MAX_IGNORED_MEDIA_IDS = 128
        private val ignoredMediaIds = LinkedHashSet<Long>()

        /**
         * Remembers a MediaStore image ID saved by NectarLink itself (for example a
         * received clipboard image) so [checkNow] does not echo it back to the PC as
         * a new phone photo (#1361).
         */
        fun ignoreMediaId(id: Long) {
            if (id <= 0L) return
            synchronized(ignoredMediaIds) {
                ignoredMediaIds.add(id)
                while (ignoredMediaIds.size > MAX_IGNORED_MEDIA_IDS) {
                    val oldest = ignoredMediaIds.iterator().next()
                    ignoredMediaIds.remove(oldest)
                }
            }
        }

        internal fun isIgnoredMediaId(id: Long): Boolean = synchronized(ignoredMediaIds) { id in ignoredMediaIds }

        internal fun clearIgnoredMediaIdsForTest() = synchronized(ignoredMediaIds) { ignoredMediaIds.clear() }
        private val IMAGES_URI: Uri = MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        private val VIDEOS_URI: Uri = MediaStore.Video.Media.EXTERNAL_CONTENT_URI

        /**
         * The gallery's order: when taken, or else when last written (as [dateOf]). A missing,
         * zero or negative taken time counts as unknown.
         */
        private val DATE_KEY =
            "CASE WHEN ${MediaStore.MediaColumns.DATE_TAKEN} > 0 THEN ${MediaStore.MediaColumns.DATE_TAKEN} " +
                "ELSE ${MediaStore.MediaColumns.DATE_MODIFIED} * 1000 END"

        /**
         * The place photos and videos were taken, which Android 10 and later blanks in what an
         * app without this reads. Asked for with the photos, never as access to them: refused
         * alone, the photos still show, without their place.
         */
        private val placePermission: Array<String> =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) arrayOf(Manifest.permission.ACCESS_MEDIA_LOCATION) else emptyArray()

        /** Full access to images is needed to see new screenshots automatically. Access to images comes first. */
        val imagePermissions: Array<String> = when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> arrayOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
                *placePermission,
            )
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> arrayOf(Manifest.permission.READ_MEDIA_IMAGES, *placePermission)
            else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, *placePermission)
        }

        fun hasImageAccess(context: Context): Boolean =
            ContextCompat.checkSelfPermission(context, imagePermissions.first()) == PackageManager.PERMISSION_GRANTED

        /** Permissions to request from the user for photos and videos. */
        val permissions: Array<String> = when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> arrayOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO,
                Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
                *placePermission,
            )
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> arrayOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO,
                *placePermission,
            )
            else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, *placePermission)
        }

        /** Whether the user granted access to all photos and videos. */
        fun hasFullAccess(context: Context): Boolean =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                ContextCompat.checkSelfPermission(context, Manifest.permission.READ_MEDIA_IMAGES) == PackageManager.PERMISSION_GRANTED &&
                    ContextCompat.checkSelfPermission(context, Manifest.permission.READ_MEDIA_VIDEO) == PackageManager.PERMISSION_GRANTED
            } else {
                ContextCompat.checkSelfPermission(context, Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
            }

        /**
         * Whether the app sees some photos or videos: all photos (what
         * versions before the gallery asked for), all videos, or the ones
         * the user picked (Android 14's "Select photos and videos").
         */
        fun hasAccess(context: Context): Boolean = hasFullAccess(context) || listOfNotNull(
            Manifest.permission.READ_MEDIA_IMAGES.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU },
            Manifest.permission.READ_MEDIA_VIDEO.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU },
            Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED.takeIf {
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE
            },
        ).any { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED }

        /** Whether it sees only some of them: the user can allow the rest. */
        fun hasPartialAccess(context: Context): Boolean = hasAccess(context) && !hasFullAccess(context)

        /**
         * Whether photos and videos opened here come whole, with the place they were taken.
         * Android 14 and later also gives that to an app with All files access.
         */
        fun readsPlaces(context: Context): Boolean =
            hasPlacePermission(context) ||
                (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE && canTrash())

        /**
         * What to ask someone who allowed all photos before the place was asked for with them;
         * empty when there's nothing to ask, or it was asked before. Android gives it without a
         * question, as it's in the group they allowed. Not with only some photos allowed: there
         * Android would ask about those again.
         */
        fun placeToAsk(context: Context): Array<String> =
            if (hasFullAccess(context) && !hasPlacePermission(context) && !prefsOf(context).getBoolean(PLACE_ASKED, false)) {
                placePermission
            } else {
                emptyArray()
            }

        private fun hasPlacePermission(context: Context): Boolean =
            placePermission.all { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED }

        /** [placeToAsk] was asked: not again by itself, only from Settings. */
        fun placeAsked(context: Context) = prefsOf(context).edit { putBoolean(PLACE_ASKED, true) }

        private fun prefsOf(context: Context) = context.getSharedPreferences("photos", Context.MODE_PRIVATE)

        /** Lists photo and video albums (MediaStore buckets), Camera and Screenshots first. */
        fun albums(context: Context): List<PhotoAlbum> {
            if (!hasAccess(context)) return emptyList()
            class Bucket(val id: String, val name: String) {
                var count = 0
                var newest = Long.MIN_VALUE to Long.MIN_VALUE
                var cover: String? = null
            }
            val buckets = LinkedHashMap<String, Bucket>()
            for ((uri, prefix) in listOf(IMAGES_URI to IMAGE_PREFIX, VIDEOS_URI to VIDEO_PREFIX)) {
                reading("albums") {
                    val answer = context.contentResolver.query(
                        uri,
                        arrayOf(
                            MediaStore.MediaColumns._ID,
                            MediaStore.MediaColumns.BUCKET_ID,
                            MediaStore.MediaColumns.BUCKET_DISPLAY_NAME,
                            MediaStore.MediaColumns.DATE_TAKEN,
                            MediaStore.MediaColumns.DATE_MODIFIED,
                        ),
                        notPending(),
                        null,
                        null,
                    ) ?: throw ReadFailure.Failed("no answer")
                    answer.use { cursor ->
                        while (cursor.moveToNext()) {
                            val id = cursor.getLong(0)
                            val bucketId = cursor.getString(1)?.takeIf { it.isNotBlank() } ?: continue
                            val bucket = buckets.getOrPut(bucketId) {
                                Bucket(bucketId, cursor.getString(2)?.takeIf { it.isNotBlank() } ?: "Photos")
                            }
                            bucket.count += 1
                            val key = dateOf(cursor, 3, 4) to id
                            if (compareValuesBy(key, bucket.newest, { it.first }, { it.second }) > 0) {
                                bucket.newest = key
                                bucket.cover = prefix + id
                            }
                        }
                    }
                }
            }
            return buckets.values
                .sortedWith(
                    compareBy<Bucket> {
                        when {
                            it.name.equals("Camera", ignoreCase = true) -> 0
                            it.name.equals("Screenshots", ignoreCase = true) -> 1
                            else -> 2
                        }
                    }.thenByDescending { it.count }.thenBy { it.name.lowercase() },
                )
                .map { PhotoAlbum(id = it.id, name = it.name, count = it.count.toUInt(), cover = it.cover) }
        }

        /**
         * Lists photos and videos (in `album` when given), newest first by
         * when they were taken, then by media ID. With `before`, only those
         * after the previous page's last item (`before`, `beforeId`).
         */
        fun list(context: Context, album: String?, before: Long?, beforeId: String, limit: Int): List<PhotoItem> {
            if (!hasAccess(context) || limit <= 0) return emptyList()
            val max = limit.coerceIn(1, 200)
            // Images and videos share one ID space (MediaStore's files table).
            val lastId = parseId(beforeId)?.second
            val out = ArrayList<Pair<PhotoItem, Long>>(max * 2)
            for ((uri, prefix) in listOf(IMAGES_URI to IMAGE_PREFIX, VIDEOS_URI to VIDEO_PREFIX)) {
                val isVideo = prefix == VIDEO_PREFIX
                val columns = arrayOf(
                    MediaStore.MediaColumns._ID,
                    MediaStore.MediaColumns.DISPLAY_NAME,
                    MediaStore.MediaColumns.SIZE,
                    MediaStore.MediaColumns.DATE_TAKEN,
                    MediaStore.MediaColumns.DATE_MODIFIED,
                    MediaStore.MediaColumns.WIDTH,
                    MediaStore.MediaColumns.HEIGHT,
                    MediaStore.MediaColumns.BUCKET_ID,
                ) + if (isVideo) arrayOf(MediaStore.Video.VideoColumns.DURATION) else emptyArray()
                val clauses = listOfNotNull(notPending()).toMutableList()
                val args = mutableListOf<String>()
                if (!album.isNullOrBlank()) {
                    clauses += "${MediaStore.MediaColumns.BUCKET_ID} = ?"
                    args += album
                }
                // Arguments arrive as text, and SQLite orders any number before
                // any text unless told otherwise (the date has no column type).
                if (before != null) {
                    if (lastId != null) {
                        clauses += "($DATE_KEY < CAST(? AS INTEGER) OR ($DATE_KEY = CAST(? AS INTEGER) AND " +
                            "${MediaStore.MediaColumns._ID} < CAST(? AS INTEGER)))"
                        args += listOf(before.toString(), before.toString(), lastId.toString())
                    } else {
                        clauses += "$DATE_KEY < CAST(? AS INTEGER)"
                        args += before.toString()
                    }
                }
                reading("gallery items") {
                    val selection = clauses.joinToString(" AND ").ifEmpty { null }
                    val selectionArgs = args.toTypedArray().ifEmpty { null }
                    val queryArgs = Bundle().apply {
                        if (selection != null) putString(ContentResolver.QUERY_ARG_SQL_SELECTION, selection)
                        if (selectionArgs != null) putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, selectionArgs)
                        putString(
                            ContentResolver.QUERY_ARG_SQL_SORT_ORDER,
                            "$DATE_KEY DESC, ${MediaStore.MediaColumns._ID} DESC",
                        )
                        putInt(ContentResolver.QUERY_ARG_LIMIT, max + 1)
                    }
                    val answer = context.contentResolver.query(
                        uri,
                        columns,
                        queryArgs,
                        null,
                    ) ?: throw ReadFailure.Failed("no answer")
                    answer.use { cursor ->
                        var count = 0
                        while (count < max && cursor.moveToNext()) {
                            val id = cursor.getLong(0)
                            val fallback = if (isVideo) "VID_$id.mp4" else "IMG_$id.jpg"
                            out += PhotoItem(
                                id = prefix + id,
                                name = cursor.getString(1)?.takeIf { it.isNotBlank() } ?: fallback,
                                date = dateOf(cursor, 3, 4),
                                size = cursor.getLong(2).coerceAtLeast(0L).toULong(),
                                width = cursor.getInt(5).coerceAtLeast(0).toUInt(),
                                height = cursor.getInt(6).coerceAtLeast(0).toUInt(),
                                duration = if (isVideo) cursor.getLong(8).coerceIn(0L, UInt.MAX_VALUE.toLong()).toUInt() else null,
                                album = cursor.getString(7)?.takeIf { it.isNotBlank() },
                            ) to id
                            count += 1
                        }
                    }
                }
            }
            return out.sortedWith(compareByDescending<Pair<PhotoItem, Long>> { it.first.date }.thenByDescending { it.second })
                .take(max)
                .map { it.first }
        }

        /** Photos count as new when added after [after] (or then, with an ID above [afterId]), up to [until]. */
        internal data class NewSince(val after: Long, val afterId: Long, val until: Long)

        /**
         * Which photos a check at [now] (Unix seconds) looks for, given the last one seen. One
         * saved while the phone's clock was ahead has a date still to come: waiting for that
         * would leave out every photo taken until then. The check then looks at the last few
         * seconds instead, and goes on from there.
         */
        internal fun newSince(lastSeen: Long, lastId: Long, now: Long): NewSince =
            if (lastSeen <= now) NewSince(lastSeen, lastId, now + LOOK_BACK_S)
            else NewSince(now - LOOK_BACK_S, Long.MAX_VALUE, now + LOOK_BACK_S)

        /**
         * Runs a query for a PC. A phone that can't answer says so: an empty list would tell
         * the PC there's nothing. A kind of media the app wasn't given has nothing to list.
         */
        private inline fun reading(what: String, block: () -> Unit) {
            try {
                block()
            } catch (e: SecurityException) {
                Log.w(TAG, "not allowed to list $what", e)
            } catch (e: Exception) {
                Log.w(TAG, "can't list $what", e)
                throw e as? ReadFailure ?: ReadFailure.Failed(e.javaClass.name)
            }
        }

        /** Only finished files (Android 10+ marks ones still being written as pending). */
        private fun notPending(): String? =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) "${MediaStore.MediaColumns.IS_PENDING} = 0" else null

        /** When it was taken (ms), or else when the file was last written; as [DATE_KEY]. */
        private fun dateOf(cursor: Cursor, taken: Int, modified: Int): Long {
            val takenMs = cursor.getLong(taken)
            return if (!cursor.isNull(taken) && takenMs > 0) takenMs else cursor.getLong(modified) * 1000L
        }

        /** Loads small JPEG thumbnails (<= 32 KiB, ~256 px) for a batch of item IDs. */
        fun thumbs(context: Context, ids: List<String>): List<PhotoThumb> {
            if (!hasAccess(context) || ids.isEmpty()) return emptyList()
            val batch = ids.take(MAX_BATCH)
            if (batch.size == 1) {
                val rawId = batch[0]
                val (uri, mediaId, isVideo) = parseId(rawId) ?: return emptyList()
                val bytes = encodeThumbnail(context, uri, mediaId, isVideo, THUMB_PX, MAX_THUMB_BYTES)
                    ?: return emptyList()
                return listOf(PhotoThumb(id = rawId, data = bytes))
            }
            val futures = batch.map { rawId ->
                parseId(rawId)?.let { (uri, mediaId, isVideo) ->
                    thumbPool.submit(
                        Callable<PhotoThumb?> {
                            encodeThumbnail(context, uri, mediaId, isVideo, THUMB_PX, MAX_THUMB_BYTES)
                                ?.let { PhotoThumb(id = rawId, data = it) }
                        },
                    )
                }
            }
            return futures.mapNotNull { future ->
                if (future == null) return@mapNotNull null
                try {
                    future.get()
                } catch (_: InterruptedException) {
                    Thread.currentThread().interrupt()
                    null
                } catch (_: Exception) {
                    null
                }
            }
        }

        fun canTrash(): Boolean =
            // The Play build asks on the phone instead (photos.delete.ask), even with an
            // All files app-op left over from the GitHub build it was installed over.
            !app.nectarlink.android.BuildConfig.PLAY &&
                android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R &&
                android.os.Environment.isExternalStorageManager()

        /**
         * Moves photos and videos a PC asked to delete to the trash, where they can
         * still be restored. Without All files access, Android would ask on the
         * phone for each batch: those stay. Returns how many went.
         */
        fun moveToTrash(context: Context, ids: List<String>): Int {
            if (!canTrash()) return 0
            val trashed = android.content.ContentValues().apply { put(MediaStore.MediaColumns.IS_TRASHED, 1) }
            return ids.take(MAX_BATCH).count { rawId ->
                val (collection, mediaId, _) = parseId(rawId) ?: return@count false
                runCatching {
                    context.contentResolver.update(
                        ContentUris.withAppendedId(collection, mediaId), trashed, null, null,
                    ) > 0
                }.getOrDefault(false)
            }
        }

        /** The content URIs of the photos and videos [ids] names (a PC's batch at most), for Android's own trash request. */
        fun contentUris(ids: List<String>): List<Uri> = ids.take(MAX_BATCH).mapNotNull { rawId ->
            parseId(rawId)?.let { (collection, mediaId, _) -> ContentUris.withAppendedId(collection, mediaId) }
        }

        /**
         * Opens a photo or video a PC asked for; `null` when it's gone or not
         * one of ours. [shows]: the PC asked only to show it, and shows these
         * still image formats; a photo in another one goes as a JPEG of it.
         */
        fun open(context: Context, id: String, shows: List<String> = emptyList()): FileToSend? {
            if (!hasAccess(context)) return null
            val (collection, mediaId, isVideo) = parseId(id) ?: return null
            val uri = ContentUris.withAppendedId(collection, mediaId)
            val fallback = if (isVideo) "VID_$mediaId.mp4" else "IMG_$mediaId.jpg"
            val columns = arrayOf(MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.MIME_TYPE)
            val (shownName, mime) = runCatching {
                context.contentResolver.query(uri, columns, null, null, null)?.use {
                    if (it.moveToFirst()) it.getString(0) to it.getString(1) else null
                }
            }.getOrNull() ?: (null to null)
            val name = shownName?.takeIf { it.isNotBlank() } ?: fallback
            if (!isVideo && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                val mimeExtension = mime?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
                if (needsJpegToShow(name, mimeExtension, shows)) {
                    jpegToShow(context, uri, name)?.let { return it }
                }
            }
            val fd = runCatching { context.contentResolver.openFileDescriptor(uri, "r") }.getOrNull() ?: return null
            return FileToSend.Fd(name = name, fd = fd.detachFd(), folder = null)
        }

        private fun parseId(id: String): Triple<Uri, Long, Boolean>? = when {
            id.startsWith(IMAGE_PREFIX) -> id.removePrefix(IMAGE_PREFIX).toLongOrNull()?.let { Triple(IMAGES_URI, it, false) }
            id.startsWith(VIDEO_PREFIX) -> id.removePrefix(VIDEO_PREFIX).toLongOrNull()?.let { Triple(VIDEOS_URI, it, true) }
            else -> null
        }

        private fun encodeThumbnail(
            context: Context,
            collection: Uri,
            mediaId: Long,
            isVideo: Boolean,
            targetPx: Int,
            maxBytes: Int,
        ): ByteArray? = runCatching {
            val uri = ContentUris.withAppendedId(collection, mediaId)
            val loaded = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                context.contentResolver.loadThumbnail(uri, Size(targetPx, targetPx), null)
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
            } ?: return null
            // loadThumbnail only samples down by whole steps, so a screenshot or a
            // 4:3 photo can come back larger than asked; the PC refuses a preview
            // over its size limit, so fit it here.
            encodeJpegThumbnail(loaded, targetPx, maxBytes)
        }.getOrElse {
            Log.i(TAG, "no thumbnail for media item", it)
            null
        }
    }
}

// shortcut: standard screenshot names and albums, extend when another OEM layout is verified.
internal fun isFreshScreenshot(album: String, name: String, taken: Long?, since: Long, now: Long): Boolean =
    taken != null && taken >= since && now - taken in 0..15_000L &&
        (album.equals("Screenshots", ignoreCase = true) || album.equals("Screenshot", ignoreCase = true)) &&
        name.startsWith("Screenshot", ignoreCase = true)
