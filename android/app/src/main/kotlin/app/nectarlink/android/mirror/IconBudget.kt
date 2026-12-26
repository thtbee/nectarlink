// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * How big the icons in the app list for a PC may be (#1223). The core sends
 * at most [ONE_BYTES] for an icon and 768 KB for all of them, given out in
 * list order, so on a phone with a few hundred apps the apps at the end of
 * the list lost their icons. The list stays under [ALL_BYTES] here instead,
 * by drawing the biggest icons smaller.
 */
internal object IconBudget {
    /** One icon, at most: the protocol's `mirror::MAX_ICON_BYTES`. */
    const val ONE_BYTES = 8 * 1024

    /** All of one list's icons: under the core's 768 KB, with room to spare. */
    const val ALL_BYTES = 704 * 1024

    /** The sizes an icon is drawn at, in pixels, biggest first, until it fits. */
    val SIZES = intArrayOf(64, 48, 40, 32, 24)

    /**
     * The most bytes each icon may take for icons of [sizes] bytes to fit in
     * [budget] together: icons under it stay as they are, bigger ones are
     * drawn smaller. [ONE_BYTES] when they all fit already.
     */
    fun cap(sizes: List<Int>, budget: Int = ALL_BYTES): Int {
        if (sizes.sumOf { it.toLong() } <= budget) return ONE_BYTES
        val sorted = sizes.filter { it > 0 }.sorted()
        var left = budget.toLong()
        for ((i, size) in sorted.withIndex()) {
            // What's left, shared evenly by this icon and the bigger ones.
            val share = left / (sorted.size - i)
            if (size > share) return share.toInt()
            left -= size
        }
        return ONE_BYTES
    }
}
