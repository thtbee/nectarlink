// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect

/** Where a dragged button would go: beside [target], [after] it or before. */
internal data class DropSpot(val target: String, val after: Boolean)

/** How the buttons of a board run, for telling before from after. */
internal enum class Runs { RIGHT, LEFT, DOWN }

/**
 * Where a button dragged to [at] would go among [places], which are the other buttons where they show;
 * [runs] says for each which way its row goes. Null when it isn't over any.
 */
internal fun dropSpot(at: Offset, places: Map<String, Rect>, runs: (String) -> Runs): DropSpot? {
    val (target, place) = places.entries.firstOrNull { it.value.contains(at) } ?: return null
    val after = when (runs(target)) {
        Runs.RIGHT -> at.x > place.center.x
        Runs.LEFT -> at.x < place.center.x
        Runs.DOWN -> at.y > place.center.y
    }
    return DropSpot(target, after)
}
