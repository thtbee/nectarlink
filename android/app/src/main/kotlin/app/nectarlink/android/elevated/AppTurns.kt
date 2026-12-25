// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * When an app window's display turns to its app's shape (#126): an app that
 * only runs one way up turns its display, so the display takes the same size
 * the other way round.
 *
 * Android can go on saying a display is turned for a while after it has
 * taken its app's shape, before it has caught up with the new size. Turning
 * it on that gave back the shape the app had just refused, which turned it
 * again, and the picture flipped between portrait and landscape several times
 * a second (#1040). So a turn never goes back to the shape the last one left
 * until the display has been seen upright since. Each new size then turns at
 * most once, whatever Android says in between.
 */
internal class AppTurns {
    /** Whether the shape the last turn left was landscape; null once the display has been upright since. */
    private var leftLandscape: Boolean? = null

    /**
     * The display's next size, or null to keep the one it has: `width` x
     * `height` is its size now and `sideways` whether Android has turned it
     * (90 or 270 degrees).
     */
    fun next(width: Int, height: Int, sideways: Boolean): Pair<Int, Int>? {
        if (!sideways) {
            leftLandscape = null
            return null
        }
        // A square display is the same either way round.
        if (width == height) return null
        val landscape = width > height
        // Turning would give the other shape: the one the last turn left.
        if (leftLandscape == !landscape) return null
        leftLandscape = landscape
        return height to width
    }
}
