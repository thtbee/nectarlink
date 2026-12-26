// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.media.MediaCodec
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * A picture size the phone's encoder really takes (#1225). Hardware
 * encoders have limits of their own: a Galaxy Tab A9+'s H.264 encoder takes
 * 1920x1088 at most, so its 1920x1200 screen at Balanced never started. A
 * size the encoder can't take is scaled down, keeping its shape, until it
 * can, rather than failing.
 */
object EncoderSize {
    /** Sides stay multiples of this, as the sizes asked for are. */
    private const val ALIGN = 16
    /** No smaller than this on the long side; below it, the size goes as asked. */
    private const val MIN_LONG = 160

    /** What an encoder takes: how its sides align, and whether it can encode a size. */
    class Limits(val widthAlignment: Int, val heightAlignment: Int, val supports: (width: Int, height: Int) -> Boolean)

    /**
     * [width] x [height] if the encoder takes it; otherwise the largest size
     * of the same shape (to the nearest aligned pixel) it does take. As asked
     * when [limits] is unknown or nothing smaller fits either.
     */
    fun fit(width: Int, height: Int, limits: Limits?): Pair<Int, Int> {
        if (limits == null || width <= 0 || height <= 0 || limits.supports(width, height)) return width to height
        val alignW = lcm(ALIGN, limits.widthAlignment.coerceAtLeast(1))
        val alignH = lcm(ALIGN, limits.heightAlignment.coerceAtLeast(1))
        val long = max(width, height)
        var side = (long - 1) / ALIGN * ALIGN
        while (side >= MIN_LONG) {
            val scale = side.toDouble() / long
            val w = aligned(width * scale, alignW)
            val h = aligned(height * scale, alignH)
            if (limits.supports(w, h)) return w to h
            side -= ALIGN
        }
        return width to height
    }

    /** What [codec] takes for [mime], or null when it doesn't say. */
    fun limits(codec: MediaCodec, mime: String): Limits? = runCatching {
        codec.codecInfo.getCapabilitiesForType(mime).videoCapabilities?.let { video ->
            Limits(video.widthAlignment, video.heightAlignment) { w, h ->
                runCatching { video.isSizeSupported(w, h) }.getOrDefault(false)
            }
        }
    }.getOrNull()

    /** [v] to the nearest multiple of [align], at least one. */
    private fun aligned(v: Double, align: Int): Int = ((v / align).roundToInt() * align).coerceAtLeast(align)

    private fun lcm(a: Int, b: Int): Int = a / gcd(a, b) * b

    private tailrec fun gcd(a: Int, b: Int): Int = if (b == 0) a else gcd(b, a % b)
}
