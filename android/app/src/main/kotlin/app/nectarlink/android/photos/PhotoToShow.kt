// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.annotation.RequiresApi
import app.nectarlink.core.FileToSend
import java.io.File
import java.util.Locale
import kotlin.math.roundToInt

/*
 * A photo a PC asked only to show, in a format it can't (HEIC on Windows and
 * Linux, say: docs/protocol/photos.md §2.5), goes as a JPEG of it. Saving or
 * opening it still asks for the file as it is.
 */

private const val TAG = "PhotoToShow"

/** The longest side of a JPEG made to show: enough for a PC's screen, and a bitmap that fits in memory. */
private const val MAX_SHOW_PX = 4096
private const val SHOW_QUALITY = 90
private const val SHOW_DIR = "photo-show"

/**
 * Whether a photo called [name], of the MIME type whose usual extension is
 * [mimeExtension], goes as a JPEG to a PC that [shows] these formats
 * (lowercase extensions; empty: it asked for the file as it is).
 */
internal fun needsJpegToShow(name: String, mimeExtension: String?, shows: List<String>): Boolean {
    if (shows.isEmpty()) return false
    val extension = name.substringAfterLast('.', "").lowercase(Locale.ROOT)
    return extension !in shows && mimeExtension?.lowercase(Locale.ROOT) !in shows
}

/** [name] with its extension made `.jpg`. */
internal fun jpegNameOf(name: String): String {
    val dot = name.lastIndexOf('.')
    val stem = if (dot > 0) name.substring(0, dot) else name
    return "$stem.jpg"
}

/**
 * The photo at [uri] as an upright JPEG named after [name], at most
 * [MAX_SHOW_PX] a side; `null` when it can't be decoded here (then it goes as
 * it is, and the PC shows its preview).
 */
@RequiresApi(Build.VERSION_CODES.P)
internal fun jpegToShow(context: Context, uri: Uri, name: String): FileToSend? = runCatching {
    val source = ImageDecoder.createSource(context.contentResolver, uri)
    // ImageDecoder turns the picture by its orientation tag; the JPEG has none.
    val decoded = ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        val (width, height) = info.size.width to info.size.height
        val longest = maxOf(width, height)
        if (longest > MAX_SHOW_PX) {
            val scale = MAX_SHOW_PX.toDouble() / longest
            decoder.setTargetSize(
                (width * scale).roundToInt().coerceAtLeast(1),
                (height * scale).roundToInt().coerceAtLeast(1),
            )
        }
    }
    val bitmap = if (decoded.hasAlpha()) onWhite(decoded).also { decoded.recycle() } else decoded
    try {
        val dir = File(context.cacheDir, SHOW_DIR).apply { mkdirs() }
        val file = File.createTempFile("show", ".jpg", dir)
        try {
            file.outputStream().use { out ->
                check(bitmap.compress(Bitmap.CompressFormat.JPEG, SHOW_QUALITY, out)) { "can't encode it" }
            }
            // The open descriptor keeps the bytes after the name is gone.
            val fd = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
            FileToSend.Fd(name = jpegNameOf(name), fd = fd.detachFd(), folder = null)
        } finally {
            file.delete()
        }
    } finally {
        bitmap.recycle()
    }
}.onFailure { Log.w(TAG, "can't make a JPEG of a photo to show; sending it as it is", it) }.getOrNull()

/** JPEG has no transparency: lays the picture on white. */
private fun onWhite(bitmap: Bitmap): Bitmap {
    val flat = Bitmap.createBitmap(bitmap.width, bitmap.height, Bitmap.Config.ARGB_8888)
    Canvas(flat).apply {
        drawColor(Color.WHITE)
        drawBitmap(bitmap, 0f, 0f, null)
    }
    return flat
}
