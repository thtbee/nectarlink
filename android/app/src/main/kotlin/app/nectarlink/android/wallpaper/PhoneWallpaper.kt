// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wallpaper

import android.Manifest
import android.app.WallpaperColors
import android.app.WallpaperManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CapabilityIds
import app.nectarlink.android.core.OemBrand
import app.nectarlink.android.core.PhoneDisplay
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.core.PhoneWallpaper as CorePhoneWallpaper
import java.io.ByteArrayOutputStream
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** A part of a picture, in its pixels: [left] and [top] in, [right] and [bottom] just past. */
data class Crop(val left: Int, val top: Int, val right: Int, val bottom: Int) {
    val width: Int get() = right - left
    val height: Int get() = bottom - top
}

/**
 * This phone's home-screen wallpaper for a PC's Home (`docs/protocol/wallpaper.md`).
 *
 * The core asks for it ([read]) only while a PC set to show it is connected
 * and that PC's Photos switch is on here. [start] watches for a new wallpaper
 * and calls `onChange`, so the core reads and sends it again.
 *
 * Android lets an app read the wallpaper's picture with All files access on
 * Android 13 and later, and with the photos permission before. The Google
 * Play build never has All files access, so on Android 13 and later it says
 * so (`store`) instead. Live wallpapers have no picture to send (`live`).
 */
class PhoneWallpaper(
    context: Context,
    private val handler: Handler = Handler(Looper.getMainLooper()),
    private val onChange: () -> Unit,
) {
    private val context = context.applicationContext
    private var started = false

    private val emit = Runnable { onChange() }

    private fun changedSoon() {
        // A new wallpaper fires both callbacks, and the colors more than once.
        handler.removeCallbacks(emit)
        handler.postDelayed(emit, CHANGE_SETTLE_MS)
    }

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // A new wallpaper for sure: follow it and remember which it is.
            seenId = wallpaperId()
            followedAt = SystemClock.elapsedRealtime()
            changedSoon()
        }
    }

    // Some phones (Samsung's wallpaper host among them) report the colours as
    // changed again and again with the same wallpaper, and each report would
    // read, encode and send the picture anew. Colours count only when the
    // wallpaper's ID moved, or now and then in case a host keeps its ID.
    private var seenId: Int? = null
    private var followedAt = 0L

    private val colorsListener = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
        WallpaperManager.OnColorsChangedListener { _, which ->
            if ((which and WallpaperManager.FLAG_SYSTEM) == 0) return@OnColorsChangedListener
            val id = wallpaperId()
            val now = SystemClock.elapsedRealtime()
            if (colorsChangeCounts(id, seenId, now, followedAt)) {
                seenId = id
                followedAt = now
                changedSoon()
            }
        }
    } else {
        null
    }

    private fun wallpaperId(): Int? = runCatching {
        context.getSystemService(WallpaperManager::class.java)?.getWallpaperId(WallpaperManager.FLAG_SYSTEM)
            ?.takeIf { it >= 0 }
    }.getOrNull()

    /** Watches for a new home-screen wallpaper (on [handler]'s thread, as [stop]). */
    fun start() {
        if (started) return
        started = true
        // The core reads the wallpaper when it starts watching: a colours report
        // with this same wallpaper right after isn't a change.
        seenId = wallpaperId()
        followedAt = SystemClock.elapsedRealtime()
        @Suppress("DEPRECATION")
        val filter = IntentFilter(Intent.ACTION_WALLPAPER_CHANGED)
        runCatching {
            ContextCompat.registerReceiver(context, receiver, filter, null, handler, ContextCompat.RECEIVER_NOT_EXPORTED)
        }.onFailure { Log.w(TAG, "wallpaper receiver failed", it) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            colorsListener?.let { listener ->
                runCatching {
                    context.getSystemService(WallpaperManager::class.java)
                        ?.addOnColorsChangedListener(listener, handler)
                }.onFailure { Log.w(TAG, "wallpaper colors listener failed", it) }
            }
        }
    }

    fun stop() {
        if (!started) return
        started = false
        handler.removeCallbacks(emit)
        runCatching { context.unregisterReceiver(receiver) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            colorsListener?.let { listener ->
                runCatching {
                    context.getSystemService(WallpaperManager::class.java)
                        ?.removeOnColorsChangedListener(listener)
                }
            }
        }
    }

    companion object {
        private const val TAG = "PhoneWallpaper"

        /** How often a colours report with the same wallpaper ID still counts. */
        internal const val COLORS_FALLBACK_MS = 10 * 60 * 1000L

        /**
         * Whether a colours-changed report should read the wallpaper again: when its ID
         * changed (or is first seen), or, with the same or an unreadable ID, at most every
         * [COLORS_FALLBACK_MS].
         */
        internal fun colorsChangeCounts(idNow: Int?, idSeen: Int?, nowMs: Long, followedAtMs: Long): Boolean = when {
            followedAtMs == 0L -> true
            idNow != null && idNow != idSeen -> true
            else -> nowMs - followedAtMs >= COLORS_FALLBACK_MS
        }

        /**
         * Samsung One UI's system wallpaper host: wraps ordinary static Gallery
         * photos (such as `LayeredWallpaperService`) while still serving the
         * photo through `WallpaperManager.getWallpaperFile(FLAG_SYSTEM)`.
         */
        private const val SAMSUNG_WALLPAPER_PACKAGE = "com.samsung.android.wallpaper.live"

        /** Offered to PCs by every phone that answers `wallpaper.watch`. */
        const val CAPABILITY = CapabilityIds.WALLPAPER_SEND

        // Why there's no picture (`docs/protocol/wallpaper.md`).
        const val LIVE = "live"
        const val ACCESS = "access"
        const val STORE = "store"
        const val NONE = "none"

        /** The picture fits in this box, at the phone screen's shape. */
        const val MAX_WIDTH = 360
        const val MAX_HEIGHT = 780

        /** Most bytes in one picture; the core refuses more. */
        const val MAX_BYTES = 80 * 1024

        /** JPEG qualities tried in turn until the picture fits [MAX_BYTES]. */
        val QUALITIES = listOf(82, 72, 62, 52, 42)

        private const val CHANGE_SETTLE_MS = 1_000L

        /**
         * Whether a `WallpaperInfo` component is a live wallpaper with no static
         * picture to read. Android's `ImageWallpaper` and Samsung One UI's
         * `com.samsung.android.wallpaper.live` host static Gallery photos too,
         * so they aren't rejected up front.
         */
        fun isLiveService(packageName: String?, serviceName: String?): Boolean {
            if (packageName.isNullOrEmpty()) return false
            if (packageName == SAMSUNG_WALLPAPER_PACKAGE) return false
            if (serviceName == "ImageWallpaper" || serviceName?.endsWith(".ImageWallpaper") == true) return false
            return true
        }

        /**
         * Why the wallpaper can't be sent, or null when it can be read.
         * Android 13 and later lets only apps with All files access read it
         * (others get Android's default picture instead of the real one); the
         * Play build never has that. Before Android 13 the photos permission
         * is enough.
         */
        fun blockedBy(sdk: Int, play: Boolean, live: Boolean, allFilesAccess: Boolean, photosPermission: Boolean): String? =
            when {
                live -> LIVE
                sdk >= Build.VERSION_CODES.TIRAMISU && play -> STORE
                sdk >= Build.VERSION_CODES.TIRAMISU -> if (allFilesAccess) null else ACCESS
                else -> if (photosPermission) null else ACCESS
            }

        /**
         * The picture's size: the phone screen's shape, as big as fits in
         * [maxWidth] by [maxHeight] (portrait, whichever way the phone is held).
         */
        fun targetSize(screenWidth: Int, screenHeight: Int, maxWidth: Int = MAX_WIDTH, maxHeight: Int = MAX_HEIGHT): Pair<Int, Int> {
            val shortSide = minOf(screenWidth, screenHeight)
            val longSide = maxOf(screenWidth, screenHeight)
            if (shortSide <= 0) return maxWidth to maxHeight
            val scale = minOf(maxWidth.toDouble() / shortSide, maxHeight.toDouble() / longSide)
            val w = (shortSide * scale).toInt().coerceIn(1, maxWidth)
            val h = (longSide * scale).toInt().coerceIn(1, maxHeight)
            return w to h
        }

        /**
         * The middle part of a [sourceWidth] by [sourceHeight] picture that
         * has [width] by [height]'s shape, as the home screen shows it.
         */
        fun cropRect(sourceWidth: Int, sourceHeight: Int, width: Int, height: Int): Crop {
            if (sourceWidth <= 0 || sourceHeight <= 0 || width <= 0 || height <= 0) return Crop(0, 0, 0, 0)
            val wanted = width.toDouble() / height
            return if (sourceWidth.toDouble() / sourceHeight > wanted) {
                val w = (sourceHeight * wanted).roundToInt().coerceIn(1, sourceWidth)
                val left = (sourceWidth - w) / 2
                Crop(left, 0, left + w, sourceHeight)
            } else {
                val h = (sourceWidth / wanted).roundToInt().coerceIn(1, sourceHeight)
                val top = (sourceHeight - h) / 2
                Crop(0, top, sourceWidth, top + h)
            }
        }

        /**
         * The power of two to decode a [sourceWidth] by [sourceHeight] file
         * at, so it's still at least [width] by [height] once cut to that
         * shape: never the whole picture in memory for a tiny one.
         */
        fun sampleSize(sourceWidth: Int, sourceHeight: Int, width: Int, height: Int): Int {
            val crop = cropRect(sourceWidth, sourceHeight, width, height)
            if (crop.width <= 0 || crop.height <= 0) return 1
            var sample = 1
            while (crop.width / (sample * 2) >= width && crop.height / (sample * 2) >= height) {
                sample *= 2
            }
            return sample
        }

        /** The first of [sizes] (JPEGs at falling quality) that fits [MAX_BYTES], or null. */
        fun firstThatFits(sizes: Sequence<ByteArray>, maxBytes: Int = MAX_BYTES): ByteArray? =
            sizes.firstOrNull { it.size <= maxBytes }

        /**
         * Reads the home-screen wallpaper and shrinks it to a small JPEG, or
         * says why not. Slow: called off the main thread by the core.
         */
        fun read(context: Context): CorePhoneWallpaper {
            val app = context.applicationContext
            val manager = runCatching { WallpaperManager.getInstance(app) }.getOrNull()
                ?: return without(NONE)
            val info = runCatching {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    manager.getWallpaperInfo(WallpaperManager.FLAG_SYSTEM)
                } else {
                    manager.wallpaperInfo
                }
            }.getOrNull()
            val live = isLiveService(info?.packageName, info?.serviceName)
            val photosPermission = ContextCompat.checkSelfPermission(app, Manifest.permission.READ_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
            blockedBy(
                sdk = Build.VERSION.SDK_INT,
                play = BuildConfig.PLAY,
                live = live,
                allFilesAccess = PhoneStorage.hasAllFilesAccess(app),
                photosPermission = photosPermission,
            )?.let { return without(it) }

            val (width, height) = screenSize(app).let { (w, h) -> targetSize(w, h) }
            var ownFile = false
            var picture = try {
                fromFile(manager, width, height)?.also { ownFile = true } ?: fromDrawable(manager, width, height)
            } catch (e: SecurityException) {
                Log.i(TAG, "the wallpaper can't be read", e)
                return without(ACCESS)
            } catch (e: Exception) {
                Log.w(TAG, "the wallpaper couldn't be read", e)
                null
            } catch (e: OutOfMemoryError) {
                Log.w(TAG, "the wallpaper is too big to read", e)
                null
            } ?: return without(if (info != null) LIVE else NONE)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1 && mayBeAnother(ownFile)) {
                val shown = shownColors(manager)
                if (!mayBeSame(shown, mainColors(picture))) {
                    picture.recycle()
                    val same = lockScreens(manager, width, height, shown)
                    Log.i(TAG, "the wallpaper Android gives isn't the one on the screen, the lock screen's is: ${same != null}")
                    picture = same ?: return without(LIVE)
                }
            }
            val jpeg = try {
                firstThatFits(QUALITIES.asSequence().map { quality -> encode(picture, quality) })
            } finally {
                picture.recycle()
            }
            return if (jpeg != null) CorePhoneWallpaper(jpeg = jpeg, why = "") else without(NONE)
        }

        /**
         * Whether the picture could be another one than the home screen shows: for a wallpaper that
         * something else draws, Android gives the built-in one. OxygenOS and ColorOS do that with a
         * style on it (Blur).
         */
        internal fun mayBeAnother(ownFile: Boolean, brand: OemBrand = BackgroundAccess.detectOem()): Boolean =
            !ownFile || brand == OemBrand.ONEPLUS || brand == OemBrand.OPPO_REALME

        /** The lock screen's picture, when it's clearly the one on the home screen too, without its style. */
        @RequiresApi(Build.VERSION_CODES.O_MR1)
        private fun lockScreens(manager: WallpaperManager, width: Int, height: Int, shown: List<Int>): Bitmap? {
            val picture = runCatching { fromFile(manager, width, height, WallpaperManager.FLAG_LOCK) }.getOrNull() ?: return null
            if (isSame(shown, mainColors(picture))) return picture
            picture.recycle()
            return null
        }

        @RequiresApi(Build.VERSION_CODES.O_MR1)
        private fun WallpaperColors.main() = listOfNotNull(primaryColor, secondaryColor, tertiaryColor).map { it.toArgb() }

        /** The main colours of the wallpaper on the home screen, as Android says them; empty when it doesn't. */
        @RequiresApi(Build.VERSION_CODES.O_MR1)
        private fun shownColors(manager: WallpaperManager): List<Int> =
            runCatching { manager.getWallpaperColors(WallpaperManager.FLAG_SYSTEM)?.main() }.getOrNull().orEmpty()

        @RequiresApi(Build.VERSION_CODES.O_MR1)
        private fun mainColors(picture: Bitmap): List<Int> =
            runCatching { WallpaperColors.fromBitmap(picture).main() }.getOrNull().orEmpty()

        /**
         * Whether two pictures' main colours (the first one weighs most) could be of the same
         * picture. Only no likeness at all says no: a part of a wide wallpaper, or one that's
         * dimmed, has other colours too. True when either isn't known.
         */
        internal fun mayBeSame(shown: List<Int>, found: List<Int>): Boolean {
            if (shown.isEmpty() || found.isEmpty()) return true
            return found.any { apart(shown.first(), it) <= ALIKE } || shown.any { apart(found.first(), it) <= ALIKE }
        }

        /**
         * Whether they surely are: each one's main colour is in the other, and its second one too
         * where both have one. Two dark pictures share the first without being the same.
         */
        internal fun isSame(shown: List<Int>, found: List<Int>): Boolean {
            val counted = min(2, min(shown.size, found.size))
            fun isIn(colors: List<Int>, others: List<Int>) =
                colors.take(counted).all { color -> others.any { apart(color, it) <= ALIKE } }
            return counted > 0 && isIn(shown, found) && isIn(found, shown)
        }

        /** How far two colours are apart for the eye, from 0 to about 765. */
        private fun apart(a: Int, b: Int): Double {
            fun part(color: Int, shift: Int) = (color shr shift) and 0xff
            val red = part(a, 16) - part(b, 16)
            val green = part(a, 8) - part(b, 8)
            val blue = part(a, 0) - part(b, 0)
            val redMean = (part(a, 16) + part(b, 16)) / 2.0
            return sqrt((2 + redMean / 256) * red * red + 4.0 * green * green + (2 + (255 - redMean) / 256) * blue * blue)
        }

        private const val ALIKE = 150.0

        private fun without(why: String) = CorePhoneWallpaper(jpeg = null, why = why)

        /** The screen's full size in pixels. */
        private fun screenSize(context: Context): Pair<Int, Int> {
            val screen = PhoneDisplay.size(context)
            if (screen.first > 0 && screen.second > 0) return screen
            val metrics = context.resources.displayMetrics
            return metrics.widthPixels to metrics.heightPixels
        }

        /** The wallpaper's own file, decoded no bigger than needed; null when it has none (the built-in one). */
        private fun fromFile(
            manager: WallpaperManager,
            width: Int,
            height: Int,
            which: Int = WallpaperManager.FLAG_SYSTEM,
        ): Bitmap? {
            val file = manager.getWallpaperFile(which) ?: return null
            val options = BitmapFactory.Options()
            var seeked = false
            val decodedFromFirst = file.use { descriptor ->
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeFileDescriptor(descriptor.fileDescriptor, null, bounds)
                if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
                options.inSampleSize = sampleSize(bounds.outWidth, bounds.outHeight, width, height)
                // Some OEMs (Samsung One UI's LayeredWallpaperService) serve
                // the wallpaper over a pipe, where lseek fails with ESPIPE;
                // open a fresh descriptor below when that happens.
                seeked = runCatching {
                    android.system.Os.lseek(descriptor.fileDescriptor, 0L, android.system.OsConstants.SEEK_SET)
                }.isSuccess
                if (seeked) {
                    BitmapFactory.decodeFileDescriptor(descriptor.fileDescriptor, null, options)
                } else {
                    null
                }
            }
            val decoded = if (seeked) {
                decodedFromFirst
            } else {
                manager.getWallpaperFile(which)?.use { descriptor ->
                    BitmapFactory.decodeFileDescriptor(descriptor.fileDescriptor, null, options)
                }
            } ?: return null
            return fit(decoded, width, height)
        }

        /** The wallpaper as Android draws it (the built-in one has no file). */
        private fun fromDrawable(manager: WallpaperManager, width: Int, height: Int): Bitmap? {
            val drawable: Drawable = manager.drawable ?: return null
            if (drawable is BitmapDrawable) {
                val bitmap = drawable.bitmap ?: return null
                return fit(bitmap, width, height, recycleSource = false)
            }
            val w = drawable.intrinsicWidth.takeIf { it > 0 } ?: width
            val h = drawable.intrinsicHeight.takeIf { it > 0 } ?: height
            val crop = cropRect(w, h, width, height)
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            val scale = width.toFloat() / crop.width
            canvas.scale(scale, scale)
            canvas.translate(-crop.left.toFloat(), -crop.top.toFloat())
            drawable.setBounds(0, 0, w, h)
            drawable.draw(canvas)
            return bitmap
        }

        /** [source] cut to [width] by [height]'s shape from its middle, and scaled to it. */
        private fun fit(source: Bitmap, width: Int, height: Int, recycleSource: Boolean = true): Bitmap {
            val crop = cropRect(source.width, source.height, width, height)
            val out = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            Canvas(out).drawBitmap(
                source,
                Rect(crop.left, crop.top, crop.right, crop.bottom),
                Rect(0, 0, width, height),
                Paint(Paint.FILTER_BITMAP_FLAG),
            )
            if (recycleSource && source !== out) source.recycle()
            return out
        }

        private fun encode(bitmap: Bitmap, quality: Int): ByteArray {
            val out = ByteArrayOutputStream(MAX_BYTES)
            bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)
            return out.toByteArray()
        }
    }
}
