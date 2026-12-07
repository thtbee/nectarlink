// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.photos

/** [width] x [height] scaled down to fit [maxPx] on its longer side, never up. */
internal fun fitWithin(width: Int, height: Int, maxPx: Int): Pair<Int, Int> {
    val longer = maxOf(width, height)
    if (longer <= maxPx || longer <= 0) return width to height
    fun scaled(side: Int) = maxOf(1, (side.toLong() * maxPx / longer).toInt())
    return if (width >= height) maxPx to scaled(height) else scaled(width) to maxPx
}
