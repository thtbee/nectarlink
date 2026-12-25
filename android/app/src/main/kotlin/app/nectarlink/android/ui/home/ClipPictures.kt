// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap

/**
 * History images already decoded for their rows, up to [PREVIEW_CACHE_BYTES] of
 * pixels. Counted by entries (24), it could hold about 190 MB of photos and
 * kept them for as long as the app ran (#1621).
 */
internal val previewBitmapCache = app.nectarlink.android.ui.deck.SizedLruCache<String, ImageBitmap>(
    PREVIEW_CACHE_BYTES,
) { it.width * it.height * 4 }

/** About six screenshots' worth of previews. */
internal const val PREVIEW_CACHE_BYTES = 16 * 1024 * 1024

/** A history image decoded small enough for its row (a clip can be a large photo). */
internal fun previewBitmap(bytes: ByteArray): android.graphics.Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= PREVIEW_PX) sample *= 2
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
}

private const val PREVIEW_PX = 720
