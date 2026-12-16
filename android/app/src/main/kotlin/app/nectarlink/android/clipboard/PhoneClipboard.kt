// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.clipboard

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.core.content.FileProvider
import app.nectarlink.android.files.OutgoingFiles
import java.io.File

/**
 * The phone's clipboard. Android lets an app read it only while that app
 * is in front (and focused); writing works any time.
 */
object PhoneClipboard {
    private const val TAG = "PhoneClipboard"

    /** The largest image sent (docs/protocol/clipboard.md). */
    private const val MAX_IMAGE_BYTES = 32L * 1024 * 1024

    /** ARGB_8888 uses four bytes a pixel; don't decode past the wire limit in memory. */
    private const val MAX_DECODED_PIXELS = MAX_IMAGE_BYTES / 4

    /** Where images from a PC are kept while they're on the clipboard. */
    internal const val IMAGE_DIR = "clipboard"
    private val imageSeq = java.util.concurrent.atomic.AtomicLong(0L)

    @Volatile private var appContext: Context? = null
    @Volatile private var lastWrittenText: String? = null
    @Volatile private var lastWrittenHtml: String? = null
    @Volatile private var lastWrittenUri: Uri? = null
    @Volatile private var lastWrittenImageHash: String? = null
    @Volatile private var lastWrittenAtMs: Long = 0L
    private const val ECHO_WINDOW_MS = 6_000L

    private const val PREFS = "clipboard"
    private const val STARTUP_SYNC = "startup_sync"

    fun startupSync(context: Context): Boolean? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).let {
            if (it.contains(STARTUP_SYNC)) it.getBoolean(STARTUP_SYNC, false) else null
        }

    fun setStartupSync(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(STARTUP_SYNC, enabled).apply()
    }
    private const val SYNC_PASSWORDS = "sync_passwords"
    private const val SCREENSHOT_SYNC_SINCE = "screenshot_sync_since"
    private const val LAST_SYNCED_AT_MS = "last_synced_at_ms"
    private const val LAST_SYNCED_HASH = "last_synced_hash"
    private val lastSyncedLock = Any()

    private fun normalizeClipText(s: String): String = s.replace("\r\n", "\n").replace('\r', '\n')

    fun init(context: Context) {
        appContext = context.applicationContext
    }

    sealed interface Read {
        data class Text(val text: String, val html: String? = null) : Read
        /** An image, still to be read with [readImage] (the app holds access to it for now). */
        data class Image(val uri: Uri) : Read
        /** Marked sensitive by the app it came from (a password manager): not sent. */
        data object Private : Read
        /** The same, when the user chose to sync those. */
        data class Sensitive(val text: String) : Read
        data object Empty : Read
    }

    /** An image ready to send: PNG or JPEG, as the protocol allows. */
    class ImageData(val mime: String, val bytes: ByteArray)

    sealed interface ImageResult {
        class Ready(val image: ImageData) : ImageResult
        data object TooLarge : ImageResult
        data object Unreadable : ImageResult
    }

    /** True when `(text, html)` was written to the phone clipboard by NectarLink itself within the last few seconds. */
    fun isRecentEcho(text: String, html: String? = null): Boolean {
        val last = lastWrittenText ?: return false
        if (normalizeClipText(last) != normalizeClipText(text)) return false
        if ((android.os.SystemClock.elapsedRealtime() - lastWrittenAtMs) !in 0..ECHO_WINDOW_MS) return false
        if (!html.isNullOrBlank() && lastWrittenHtml == null) return false
        return true
    }

    /** True when `uri` was placed on the phone clipboard by NectarLink itself within the last few seconds. */
    fun isRecentUriEcho(uri: Uri): Boolean {
        val last = lastWrittenUri ?: return false
        if (last != uri) return false
        return (android.os.SystemClock.elapsedRealtime() - lastWrittenAtMs) in 0..ECHO_WINDOW_MS
    }

    /** True when an image with SHA-256 [hash] was written to the phone clipboard by NectarLink recently. */
    fun isRecentImageHashEcho(hash: String): Boolean {
        val last = lastWrittenImageHash ?: return false
        if (last != hash) return false
        return (android.os.SystemClock.elapsedRealtime() - lastWrittenAtMs) in 0..ECHO_WINDOW_MS
    }

    /** Records a local phone copy so a plain-text bounce-back (e.g. emulator host clipboard pipe) won't overwrite it. */
    fun recordLocalCopy(text: String, html: String?) {
        lastWrittenText = text
        lastWrittenHtml = html?.takeIf(String::isNotBlank)
        lastWrittenImageHash = null
        lastWrittenAtMs = android.os.SystemClock.elapsedRealtime()
    }

    internal sealed interface ItemChoice<out U> {
        data class Text(val index: Int, val text: String, val coerced: Boolean) : ItemChoice<Nothing>
        data class Image<out U>(val uri: U) : ItemChoice<U>
        data object Empty : ItemChoice<Nothing>
    }

    internal class ClipCandidate<out U>(
        val text: CharSequence? = null,
        val uri: U? = null,
        val hasUri: Boolean = uri != null,
        val isUriEcho: Boolean = false,
        val uriMime: () -> String? = { null },
        val coercedText: () -> CharSequence? = { null },
    )

    internal fun <U : Any> selectClipItem(
        items: List<ClipCandidate<U>>,
        descHasImage: Boolean = false,
        isTextEcho: (String) -> Boolean = { false },
    ): ItemChoice<U> {
        for ((index, item) in items.withIndex()) {
            val direct = item.text?.toString()?.takeIf(String::isNotBlank)
            if (direct != null) {
                return ItemChoice.Text(index, direct, coerced = false)
            }
            // Checked before coercing to text, which would turn it into its address.
            val uri = item.uri
            if (uri != null) {
                if (item.isUriEcho) return ItemChoice.Empty
                val mime = item.uriMime()
                if (mime?.startsWith("image/") == true || (mime == null && descHasImage)) {
                    return ItemChoice.Image(uri)
                }
            }
        }
        val coerced = items.asSequence()
            .withIndex()
            // Never call coerceToText on an item with any URI (including blocked URIs),
            // because Android opens a ContentResolver stream on the URI and can read
            // provider text or binary bytes as UTF-8.
            .filter { (_, item) -> !item.hasUri }
            .firstNotNullOfOrNull { (index, item) ->
                item.coercedText()?.toString()?.takeIf(String::isNotBlank)?.let { index to it }
            }
        return if (coerced != null && !isTextEcho(coerced.second)) {
            ItemChoice.Text(coerced.first, coerced.second, coerced = true)
        } else {
            ItemChoice.Empty
        }
    }

    fun read(context: Context): Read {
        appContext = context.applicationContext
        val clip = manager(context)?.primaryClip ?: return Read.Empty
        if (clip.description.isSensitive()) {
            if (!syncPasswords(context)) return Read.Private
            val text = (0 until clip.itemCount).firstNotNullOfOrNull { clip.getItemAt(it).text?.toString() }
            return text?.takeIf(String::isNotBlank)?.let { Read.Sensitive(it) } ?: Read.Empty
        }
        val resolver = context.contentResolver
        val descHasImage = (0 until clip.description.mimeTypeCount)
            .any { clip.description.getMimeType(it)?.startsWith("image/") == true }
        val candidates = (0 until clip.itemCount).map { i ->
            val item = clip.getItemAt(i)
            val rawUri = item.uri
            val uri = rawUri?.takeIf {
                OutgoingFiles.isAllowedShareUri(
                    scheme = it.scheme,
                    authority = it.authority,
                    appPackage = context.packageName,
                    allowOwnAuthority = true,
                )
            }
            ClipCandidate(
                text = item.text,
                uri = uri,
                hasUri = rawUri != null,
                isUriEcho = uri != null && isRecentUriEcho(uri),
                uriMime = { uri?.let { runCatching { resolver.getType(it) }.getOrNull() } },
                coercedText = { if (rawUri == null) item.coerceToText(context) else null },
            )
        }
        return when (val choice = selectClipItem(candidates, descHasImage, ::isRecentEcho)) {
            is ItemChoice.Text -> {
                if (choice.coerced) {
                    Read.Text(choice.text)
                } else {
                    val item = clip.getItemAt(choice.index)
                    val cs = item.text
                    val html = item.htmlText?.takeIf(String::isNotBlank) ?: run {
                        if (cs is android.text.Spanned &&
                            cs.getSpans(0, cs.length, android.text.style.CharacterStyle::class.java).isNotEmpty()
                        ) {
                            android.text.Html.toHtml(cs, android.text.Html.TO_HTML_PARAGRAPH_LINES_CONSECUTIVE)
                                .takeIf(String::isNotBlank)
                        } else if (clip.description?.label == "host clipboard" && isRecentEcho(choice.text)) {
                            lastWrittenHtml
                        } else {
                            null
                        }
                    }
                    Read.Text(choice.text, html)
                }
            }
            is ItemChoice.Image -> Read.Image(choice.uri)
            ItemChoice.Empty -> Read.Empty
        }
    }

    /**
     * Reads a copied image for sending (blocking; call off the main thread).
     * PNG and JPEG go as they are; other formats are converted to PNG.
     */
    fun readImage(context: Context, uri: Uri): ImageResult = runCatching {
        if (!OutgoingFiles.isAllowedShareUri(
                scheme = uri.scheme,
                authority = uri.authority,
                appPackage = context.packageName,
                allowOwnAuthority = true,
            )
        ) {
            return ImageResult.Unreadable
        }
        val resolver = context.contentResolver
        val bytes = resolver.openFileDescriptor(uri, "r")?.use { pfd ->
            if (!OutgoingFiles.isSafeOpenedFd(context, pfd, allowClipboardCache = true)) {
                return ImageResult.Unreadable
            }
            val size = pfd.statSize
            if (size > MAX_IMAGE_BYTES) return ImageResult.TooLarge
            ParcelFileDescriptor.AutoCloseInputStream(pfd).use { input ->
                // Read one byte past the limit to notice a source that didn't say its size.
                val buffer = input.readNBytesCompat(MAX_IMAGE_BYTES.toInt() + 1)
                if (buffer.size > MAX_IMAGE_BYTES) return ImageResult.TooLarge
                buffer
            }
        } ?: return ImageResult.Unreadable
        prepareImageBytes(bytes, MAX_IMAGE_BYTES)
    }.getOrElse {
        Log.w(TAG, "can't read the copied image: ${it.javaClass.name}")
        ImageResult.Unreadable
    }

    /**
     * Prepares raw image [bytes] for the `clip.image` stream, enforcing [maxBytes].
     * Valid PNG and JPEG payloads pass through without re-encoding; other formats
     * (WebP, HEIC, GIF, BMP) are decoded safely within [MAX_DECODED_PIXELS] and
     * converted to PNG.
     */
    fun prepareImageBytes(
        bytes: ByteArray,
        maxBytes: Long = MAX_IMAGE_BYTES,
    ): ImageResult = runCatching {
        if (bytes.isEmpty()) return ImageResult.Unreadable
        if (bytes.size.toLong() > maxBytes) return ImageResult.TooLarge
        val wireMime = AutoClipboardImage.detectWireMime(bytes)
        if (wireMime != null) {
            return ImageResult.Ready(ImageData(wireMime, bytes))
        }
        // Decode bounds first: a small HEIC/WebP can be tens of
        // thousands of pixels across, and decoding it whole can take
        // the app down with an OutOfMemoryError.
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return ImageResult.Unreadable
        val options = BitmapFactory.Options().apply {
            inSampleSize = bitmapSampleSize(bounds.outWidth, bounds.outHeight, MAX_DECODED_PIXELS)
        }
        val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) ?: return ImageResult.Unreadable
        val png = java.io.ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        bitmap.recycle()
        if (png.size().toLong() > maxBytes) ImageResult.TooLarge else ImageResult.Ready(ImageData("image/png", png.toByteArray()))
    }.getOrElse {
        Log.w(TAG, "can't prepare the copied image: ${it.javaClass.name}")
        ImageResult.Unreadable
    }

    /**
     * Converts a shell-helper clipboard read ([app.nectarlink.android.elevated.Elevated.ClipboardRead])
     * into a [Read] value matching [read], respecting [syncPasswords] (#1315).
     */
    internal fun fromElevatedRead(
        read: app.nectarlink.android.elevated.Elevated.ClipboardRead,
        syncPasswords: Boolean,
    ): Read = when (read) {
        is app.nectarlink.android.elevated.Elevated.ClipboardRead.Clip -> when {
            read.text.isBlank() -> Read.Empty
            read.sensitive && !syncPasswords -> Read.Private
            read.sensitive -> Read.Sensitive(read.text)
            else -> Read.Text(read.text, read.html?.takeIf(String::isNotBlank))
        }
        app.nectarlink.android.elevated.Elevated.ClipboardRead.Empty,
        app.nectarlink.android.elevated.Elevated.ClipboardRead.Unavailable,
        -> Read.Empty
    }

    /** What was last synced between this phone and a paired device (#1315). */
    fun lastSynced(context: Context): StartupClipboardSync.LastSynced = synchronized(lastSyncedLock) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        StartupClipboardSync.LastSynced(
            timestampMs = prefs.getLong(LAST_SYNCED_AT_MS, 0L),
            contentHash = prefs.getString(LAST_SYNCED_HASH, null)?.takeIf(String::isNotEmpty),
        )
    }

    /**
     * Records a synced text/HTML clip (in either direction) as a SHA-256 hash and
     * timestamp so startup sync never loops or re-sends older clips (#1315).
     * Plaintext is never written to preferences.
     */
    fun recordSyncedText(
        context: Context,
        text: String,
        html: String?,
        timestampMs: Long = System.currentTimeMillis(),
    ) = synchronized(lastSyncedLock) {
        val hash = StartupClipboardSync.contentHash(text, html)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putLong(LAST_SYNCED_AT_MS, timestampMs.coerceAtLeast(0L))
            .putString(LAST_SYNCED_HASH, hash)
            .apply()
    }

    /**
     * Advances the last-synced timestamp for a non-text clip (image or screenshot)
     * without discarding the last text hash, so older text won't sync over it (#1315).
     */
    fun recordSyncedNonText(context: Context, timestampMs: Long = System.currentTimeMillis()) = synchronized(lastSyncedLock) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putLong(LAST_SYNCED_AT_MS, timestampMs.coerceAtLeast(0L))
            .apply()
    }

    /** Puts text (and optional HTML) a PC sent on the clipboard. */
    /** Whether what password managers mark sensitive also goes to PCs. */
    fun syncPasswords(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(SYNC_PASSWORDS, false)

    fun setSyncPasswords(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(SYNC_PASSWORDS, on).apply()
    }

    fun screenshotSyncSince(context: Context): Long =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getLong(SCREENSHOT_SYNC_SINCE, Long.MAX_VALUE)

    fun setScreenshotSync(context: Context, on: Boolean) {
        val editor = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
        if (on) editor.putLong(SCREENSHOT_SYNC_SINCE, System.currentTimeMillis()) else editor.remove(SCREENSHOT_SYNC_SINCE)
        editor.apply()
    }

    /** A password from a PC: marked sensitive, so Android hides it and keyboards don't keep it. */
    fun writeSensitive(context: Context, text: String): Boolean = runCatching {
        appContext = context.applicationContext
        val mgr = manager(context) ?: return false
        lastWrittenText = text
        lastWrittenHtml = null
        lastWrittenUri = null
        lastWrittenImageHash = null
        lastWrittenAtMs = android.os.SystemClock.elapsedRealtime()
        if (app.nectarlink.android.elevated.Elevated.setClipboard(text, null, sensitive = true)) {
            return@runCatching true
        }
        val clip = ClipData.newPlainText("Nectarlink", text)
        clip.description.extras = android.os.PersistableBundle().apply {
            putBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY", true)
            putBoolean("android.content.extra.IS_REMOTE_DEVICE", true)
            putBoolean("android.content.extra.IS_SENSITIVE", true)
        }
        mgr.setPrimaryClip(clip)
        true
    }.getOrDefault(false)

    /**
     * Takes a password from a PC off the clipboard, if it's still what's there. Android
     * hides the clipboard from apps in the background: without Elevated, a phone that
     * can't tell leaves it, since it could be something the user copied since.
     */
    fun clearSensitive(context: Context, text: String) {
        if (app.nectarlink.android.elevated.Elevated.clearClipboard(text)) return
        runCatching {
            val mgr = manager(context) ?: return
            val now = mgr.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString() ?: return
            if (normalizeClipText(now) != normalizeClipText(text)) return
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                mgr.clearPrimaryClip()
            } else {
                mgr.setPrimaryClip(ClipData.newPlainText("Nectarlink", ""))
            }
        }
    }

    fun write(context: Context, text: String, html: String? = null): Boolean = runCatching {
        appContext = context.applicationContext
        val cleanHtml = html?.takeIf(String::isNotBlank)
        if (isRecentEcho(text) && (cleanHtml == null || cleanHtml == lastWrittenHtml)) {
            return@runCatching true
        }
        val mgr = manager(context) ?: return false
        val existingText = runCatching {
            mgr.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
        }.getOrNull()
        lastWrittenText = text
        lastWrittenHtml = cleanHtml
        lastWrittenUri = null
        lastWrittenImageHash = null
        lastWrittenAtMs = android.os.SystemClock.elapsedRealtime()
        if (existingText != null && normalizeClipText(existingText) == normalizeClipText(text) && cleanHtml == null) {
            return@runCatching true
        }
        // The shell's copy can ask SystemUI not to show it; the app's can't.
        if (app.nectarlink.android.elevated.Elevated.setClipboard(text, cleanHtml)) return@runCatching true
        val clip = if (cleanHtml != null) {
            ClipData.newHtmlText("Nectarlink", text, cleanHtml)
        } else {
            ClipData.newPlainText("Nectarlink", text)
        }
        runCatching {
            val extras = (clip.description.extras ?: android.os.PersistableBundle()).apply {
                putBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY", true)
                putBoolean("android.content.extra.IS_REMOTE_DEVICE", true)
            }
            clip.description.extras = extras
        }
        mgr.setPrimaryClip(clip)
        true
    }.getOrDefault(false)

    /**
     * Puts an image a PC sent on the clipboard: kept in the app's bounded cache and
     * shared through its FileProvider, so the app that pastes (or a notification Save
     * action) can read it. Older cached images are pruned past [ClipboardSaver.MAX_CACHE_FILES]
     * or [ClipboardSaver.MAX_CACHE_BYTES].
     */
    fun writeImage(context: Context, mime: String, bytes: ByteArray): Boolean =
        writeImageFile(context, mime, bytes) != null

    /** Same as [writeImage], returning the cached file on success. */
    internal fun writeImageFile(context: Context, mime: String, bytes: ByteArray): File? = runCatching {
        appContext = context.applicationContext
        val dir = File(context.cacheDir, IMAGE_DIR).apply { mkdirs() }
        val resolvedMime = ClipboardSaver.normalizeImageMime(mime, bytes)
        val extension = ClipboardSaver.extensionForMime(resolvedMime)
        // A new name each time: apps cache what they read by address, and a pending
        // Save notification needs its own file even if another image arrives soon after.
        val file = File(dir, "Image ${System.currentTimeMillis()}_${imageSeq.incrementAndGet()}.$extension")
        file.writeBytes(bytes)
        ClipboardSaver.pruneCache(dir, keep = file)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        lastWrittenUri = uri
        lastWrittenImageHash = AutoClipboardImage.imageHash(bytes)
        lastWrittenText = uri.toString()
        lastWrittenHtml = null
        lastWrittenAtMs = android.os.SystemClock.elapsedRealtime()
        val clip = ClipData.newUri(context.contentResolver, "Nectarlink", uri)
        runCatching {
            val extras = (clip.description.extras ?: android.os.PersistableBundle()).apply {
                putBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY", true)
                putBoolean("android.content.extra.IS_REMOTE_DEVICE", true)
            }
            clip.description.extras = extras
        }
        if (manager(context)?.setPrimaryClip(clip) != null) file else null
    }.getOrElse {
        Log.w(TAG, "can't put an image on the clipboard: ${it.javaClass.name}", it)
        null
    }

    /**
     * Places a received file's content [Uri] onto the phone clipboard so the user can
     * immediately paste it into chat or email apps, while recording the URI to suppress
     * clipboard echo back to the PC.
     */
    fun setFileUri(context: Context, uri: Uri, label: String = "NectarLink file"): Boolean = runCatching {
        appContext = context.applicationContext
        lastWrittenUri = uri
        lastWrittenImageHash = null
        lastWrittenText = uri.toString()
        lastWrittenHtml = null
        lastWrittenAtMs = android.os.SystemClock.elapsedRealtime()
        val mgr = manager(context) ?: return false
        val clip = ClipData.newUri(context.contentResolver, label.ifBlank { "NectarLink file" }, uri)
        runCatching {
            val extras = (clip.description.extras ?: android.os.PersistableBundle()).apply {
                putBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY", true)
                putBoolean("android.content.extra.IS_REMOTE_DEVICE", true)
            }
            clip.description.extras = extras
        }
        mgr.setPrimaryClip(clip)
        true
    }.getOrElse {
        Log.w(TAG, "can't put a file URI on the clipboard: ${it.javaClass.name}")
        false
    }

    /** Overload using the cached application [Context] when available. */
    fun setFileUri(uri: Uri, label: String = "NectarLink file"): Boolean {
        val ctx = appContext ?: return false
        return setFileUri(ctx, uri, label)
    }

    /** BitmapFactory sample size (a power of two) that brings the decoded image under `maxPixels`. */
    internal fun bitmapSampleSize(width: Int, height: Int, maxPixels: Long): Int {
        var sample = 1
        while (sample < (1 shl 30)) {
            val pixels = (width.toLong() / sample) * (height.toLong() / sample)
            if (pixels in 1..maxPixels) return sample
            sample *= 2
        }
        return sample
    }

    private fun manager(context: Context) = context.getSystemService(ClipboardManager::class.java)

    private fun ClipDescription.isSensitive(): Boolean {
        val key = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ClipDescription.EXTRA_IS_SENSITIVE
        } else {
            "android.content.extra.IS_SENSITIVE"
        }
        return extras?.getBoolean(key) == true
    }

    /** `readNBytes`, which needs Android 13. */
    private fun java.io.InputStream.readNBytesCompat(limit: Int): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        while (out.size() < limit) {
            val read = read(buffer, 0, minOf(buffer.size, limit - out.size()))
            if (read < 0) break
            out.write(buffer, 0, read)
        }
        return out.toByteArray()
    }
}
