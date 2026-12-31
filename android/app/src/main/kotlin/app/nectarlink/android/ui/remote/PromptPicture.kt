// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size

/** How far the picture is zoomed in, 1 for all of it, and how far its middle sits from the box's. */
internal data class PromptZoom(val zoom: Float = 1f, val pan: Offset = Offset.Zero)

/** Where the PC's picture lies in its box, and which spot of it a finger touches. */
internal object PromptPicture {
    private const val MOST = 6f

    /** Windows puts the question in the middle, so a tall phone starts zoomed in on that. */
    private const val MOST_AT_START = 3f

    /** The picture's size at zoom 1: as big as fits, [aspect] being its width by its height. */
    private fun fitted(box: Size, aspect: Float): Size =
        if (box.width / aspect <= box.height) Size(box.width, box.width / aspect) else Size(box.height * aspect, box.height)

    fun start(box: Size, aspect: Float): PromptZoom {
        if (box.minDimension <= 0f || aspect <= 0f) return PromptZoom()
        val whole = fitted(box, aspect)
        return PromptZoom((box.height / whole.height).coerceIn(1f, MOST_AT_START))
    }

    fun place(at: PromptZoom, box: Size, aspect: Float): Rect {
        val size = fitted(box, aspect) * at.zoom
        return Rect(Offset((box.width - size.width) / 2, (box.height - size.height) / 2) + at.pan, size)
    }

    /** After two fingers around [centroid] moved by [pan] and spread by [spread]. An edge never comes into a box it covers. */
    fun moved(from: PromptZoom, box: Size, aspect: Float, centroid: Offset, pan: Offset, spread: Float): PromptZoom {
        if (box.minDimension <= 0f || aspect <= 0f) return from
        val zoom = (from.zoom * spread).coerceIn(1f, MOST)
        // What's under the fingers stays under them.
        val fromMiddle = centroid - Offset(box.width / 2, box.height / 2)
        val wanted = fromMiddle - (fromMiddle - from.pan) * (zoom / from.zoom) + pan
        val size = fitted(box, aspect) * zoom
        val roomX = ((size.width - box.width) / 2).coerceAtLeast(0f)
        val roomY = ((size.height - box.height) / 2).coerceAtLeast(0f)
        return PromptZoom(zoom, Offset(wanted.x.coerceIn(-roomX, roomX), wanted.y.coerceIn(-roomY, roomY)))
    }

    /** The spot of the picture under [touch], each from 0 to 1, or null beside it. */
    fun spot(at: PromptZoom, box: Size, aspect: Float, touch: Offset): Offset? {
        val place = place(at, box, aspect)
        if (place.isEmpty || !place.contains(touch)) return null
        return Offset(
            ((touch.x - place.left) / place.width).coerceIn(0f, 1f),
            ((touch.y - place.top) / place.height).coerceIn(0f, 1f),
        )
    }
}
