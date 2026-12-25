// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.contacts

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri

/** Contact photo decoding bounded before Android allocates the full image. */
internal object ContactPhotoDecode {
    /** The power-of-two sample size that decodes a large image near [edge] pixels. */
    internal fun sampleSize(width: Int, height: Int, edge: Int): Int {
        if (width <= 0 || height <= 0 || edge <= 0) return 0
        val longest = maxOf(width, height)
        var sample = 1
        while (sample < (1 shl 30) && longest / (sample * 2) >= edge) sample *= 2
        return sample
    }

    /** Decodes [uri] with enough downsampling that a huge source can't allocate its full size. */
    fun decode(resolver: ContentResolver, uri: Uri, edge: Int): Bitmap? = runCatching {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) } ?: return null
        val sample = sampleSize(bounds.outWidth, bounds.outHeight, edge)
        if (sample == 0) return null
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
    }.getOrNull()
}
