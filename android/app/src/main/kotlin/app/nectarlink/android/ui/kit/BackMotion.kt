// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import androidx.compose.animation.core.CubicBezierEasing
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Where the two pages of a back swipe are: the numbers of Android's own animation between two
 * activities (`CrossActivityBackAnimation` in its window manager), so a swipe inside NectarLink
 * feels like one out of it. In pixels, for pages of [width] x [height]. Android doesn't mirror it for
 * languages that read right to left: it's about the finger's edge of the screen.
 */
internal class BackMotion(
    private val width: Float,
    private val height: Float,
    /** The room a page under a finger leaves to the screen's edges, 8 dp. */
    private val margin: Float,
    /** How far beside its place the page below waits, 96 dp. */
    private val aside: Float,
) {
    /** A page's place: its top left corner, and its size as a share of its own. */
    data class Place(val left: Float, val top: Float, val scale: Float)

    /**
     * The page that leaves, [progress] of the way (0 to 1). It shrinks, and to the right, where it
     * leaves, unless the finger comes from there: then it stays in the middle.
     * It goes up and down with the finger, which moved by [dragY]. [fromRight]: the edge the
     * finger came from, or null for a button held down.
     */
    fun leaving(progress: Float, fromRight: Boolean?, dragY: Float): Place {
        val scale = 1f - (1f - MIN_SCALE) * progress
        val sideways = if (fromRight == false) max(0f, width * (1f - MIN_SCALE) / 2f - margin) * progress else 0f
        return centered(scale, sideways, vertical(scale, dragY))
    }

    /** The page below meanwhile: as small, and a little to the left, where it comes from. */
    fun below(progress: Float, dragY: Float): Place {
        val scale = 1f - (1f - MIN_SCALE) * progress
        return centered(scale, -aside, vertical(scale, dragY))
    }

    /** Where the page that was at [from] when the finger let go ends up, already gone by then. */
    fun gone(from: Place): Place = Place(from.left + aside, 0f, 1f)

    private fun centered(scale: Float, x: Float, y: Float) =
        Place(width * (1f - scale) / 2f + x, height * (1f - scale) / 2f + y, scale)

    /** Slower the further the finger goes, and never past the margin. */
    private fun vertical(scale: Float, dragY: Float): Float {
        val half = height / 2f
        if (half <= 0f) return 0f
        val ratio = min(half, abs(dragY)) / half
        val eased = 1f - (1f - ratio) * (1f - ratio)
        val room = max(0f, height * (1f - scale) / 2f - margin)
        return room * eased * if (dragY < 0f) -1f else 1f
    }

    /** [place], smaller by [factor] around its own middle. */
    fun shrunk(place: Place, factor: Float): Place = Place(
        place.left + width * place.scale * (1f - factor) / 2f,
        place.top + height * place.scale * (1f - factor) / 2f,
        place.scale * factor,
    )

    companion object {
        const val MIN_SCALE = 0.9f

        /** How long the pages take to their places once the finger let go. */
        const val COMMIT_MS = 450

        /** How long the page takes back to its place when the finger changes its mind. */
        const val CANCEL_MS = 200

        val FULL = Place(0f, 0f, 1f)

        /** From how far the finger went to how far the page goes: quick to answer, slow to end. */
        val GESTURE = CubicBezierEasing(0.1f, 0.1f, 0f, 1f)

        /** Letting go. */
        val COMMIT = CubicBezierEasing(0.2f, 0f, 0f, 1f)

        /** The leaving page is gone in the first fifth of the way. */
        const val GONE_BY = 0.2f

        fun leavingAlpha(linear: Float): Float = max(0f, 1f - linear / GONE_BY)

        /**
         * How dark the page below is under the one that leaves. Android's is 0.8 in the dark, where
         * its pages are grey; on ours, black already, nothing would be left to see.
         */
        fun dim(dark: Boolean): Float = if (dark) 0.4f else 0.2f

        fun between(from: Place, to: Place, share: Float) = Place(
            from.left + (to.left - from.left) * share,
            from.top + (to.top - from.top) * share,
            from.scale + (to.scale - from.scale) * share,
        )

        /**
         * How hard the page is pushed as the finger lets go, in sizes a second, from the
         * [speed] of the swipe (its whole way a second). A flick that hardly moved the page
         * still gets a small push, so it shows where it went.
         */
        fun push(speed: Float, progress: Float): Float {
            val push = speed * (1f - MIN_SCALE) * 2f
            return (if (progress < 0.1f) max(push, 1.2f) else push).coerceIn(0f, 10f)
        }
    }
}
