// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import android.graphics.Bitmap
import java.io.ByteArrayOutputStream

/** Shared target size and byte cap for gallery and storage thumbnails (256 px, 32 KiB). */
internal const val THUMB_PX = 256
internal const val MAX_THUMB_BYTES = 32 * 1024

/** [width] x [height] scaled down to fit [maxPx] on its longer side, never up. */
internal fun fitWithin(width: Int, height: Int, maxPx: Int): Pair<Int, Int> {
    val longer = maxOf(width, height)
    if (longer <= maxPx || longer <= 0) return width to height
    fun scaled(side: Int) = maxOf(1, (side.toLong() * maxPx / longer).toInt())
    return if (width >= height) maxPx to scaled(height) else scaled(width) to maxPx
}

/** Largest power-of-two `inSampleSize` keeping the longer side at least [targetPx]. */
internal fun sampleSizeFor(width: Int, height: Int, targetPx: Int): Int {
    val longer = maxOf(width, height)
    if (longer <= targetPx || targetPx <= 0) return 1
    var sample = 1
    while (longer / (sample * 2) >= targetPx) {
        sample *= 2
    }
    return sample
}

/**
 * Steps JPEG quality down from 82 in increments of 15 (down to 37) until the
 * encoded output fits within [maxBytes], or returns `null` if it never fits.
 */
internal fun encodeWithinBudget(
    maxBytes: Int,
    encode: (quality: Int, out: ByteArrayOutputStream) -> Boolean,
): ByteArray? {
    if (maxBytes <= 0) return null
    val out = ByteArrayOutputStream(maxBytes.coerceAtMost(MAX_THUMB_BYTES))
    var quality = 82
    while (quality >= 35) {
        out.reset()
        if (!encode(quality, out)) return null
        val size = out.size()
        if (size in 1..maxBytes) {
            return out.toByteArray()
        }
        quality -= 15
    }
    return null
}

/**
 * Scales [loaded] down to fit [targetPx] on its longer side (never up) and
 * JPEG-encodes it within [maxBytes]. Always recycles [loaded].
 */
internal fun encodeJpegThumbnail(loaded: Bitmap, targetPx: Int, maxBytes: Int): ByteArray? {
    if (loaded.width <= 0 || loaded.height <= 0 || targetPx <= 0 || maxBytes <= 0) {
        loaded.recycle()
        return null
    }
    val (w, h) = fitWithin(loaded.width, loaded.height, targetPx)
    val bitmap = if (w == loaded.width && h == loaded.height) {
        loaded
    } else {
        Bitmap.createScaledBitmap(loaded, w, h, true).also { loaded.recycle() }
    }
    return try {
        encodeWithinBudget(maxBytes) { quality, out ->
            bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)
        }
    } finally {
        bitmap.recycle()
    }
}
