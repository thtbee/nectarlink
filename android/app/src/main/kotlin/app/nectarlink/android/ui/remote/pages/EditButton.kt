// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import app.nectarlink.android.ui.icons.NectarIconSize

/** What's being dragged on a board, and where each button is. */
@Stable
internal class BoardDrag(private val onDrop: (id: String, spot: DropSpot) -> Unit) {
    private val places = mutableStateMapOf<String, Rect>()
    private val runs = HashMap<String, Runs>()

    /** The dragged button, and how far it has come. */
    var id by mutableStateOf<String?>(null)
        private set
    var offset by mutableStateOf(Offset.Zero)
        private set
    private var finger = Offset.Zero

    /** Where it would go now. */
    val spot: DropSpot? get() = id?.let { dragged -> dropSpot(finger + offset, places.filterKeys { it != dragged }) { runs[it] ?: Runs.RIGHT } }

    fun placed(id: String, place: Rect, runs: Runs) {
        // While it's dragged its own place moves with it.
        if (id != this.id) places[id] = place
        this.runs[id] = runs
    }

    fun gone(id: String) {
        places.remove(id)
        runs.remove(id)
    }

    /** The finger went down [at] this point of the button [id]. */
    fun start(id: String, at: Offset) {
        finger = (places[id]?.topLeft ?: return) + at
        offset = Offset.Zero
        this.id = id
    }

    fun move(by: Offset) {
        offset += by
    }

    fun drop() {
        val dragged = id
        val to = spot
        cancel()
        if (dragged != null && to != null) onDrop(dragged, to)
    }

    fun cancel() {
        id = null
        offset = Offset.Zero
    }
}

/** The look of a button that can be changed: a dashed edge, a full one while it's selected. */
internal data class EditColors(val fill: Color, val content: Color, val edge: Color, val selected: Color)

/**
 * A button while editing: a tap selects it, a drag moves it. [longPress]: the buttons scroll, so a drag
 * begins with holding still.
 */
@Composable
internal fun EditButton(
    id: String,
    face: ButtonFace,
    selected: Boolean,
    colors: EditColors,
    shape: Shape,
    corner: Dp,
    drag: BoardDrag,
    runs: Runs,
    longPress: Boolean,
    onSelect: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit = { EditFace(face) },
) {
    val dragged = drag.id == id
    val spot = drag.spot?.takeIf { it.target == id }
    val currentSelect by rememberUpdatedState(onSelect)
    DisposableEffect(id) { onDispose { drag.gone(id) } }
    Surface(
        shape = shape,
        color = colors.fill,
        contentColor = colors.content.copy(alpha = if (face.faint) 0.6f else 1f),
        border = if (selected) BorderStroke(2.dp, colors.selected) else null,
        modifier = modifier
            .zIndex(if (dragged) 1f else 0f)
            .graphicsLayer {
                if (dragged) {
                    translationX = drag.offset.x
                    translationY = drag.offset.y
                    alpha = 0.85f
                }
            }
            .onGloballyPositioned { drag.placed(id, it.boundsInRoot(), runs) }
            .drawWithContent {
                drawContent()
                if (!selected) dashedEdge(colors.edge, corner)
            }
            .pointerInput(id, longPress) {
                val start = { at: Offset -> drag.start(id, at) }
                val move = { change: PointerInputChange, by: Offset ->
                    change.consume()
                    drag.move(by)
                }
                if (longPress) {
                    detectDragGesturesAfterLongPress(start, drag::drop, drag::cancel, move)
                } else {
                    detectDragGestures(start, drag::drop, drag::cancel, move)
                }
            }
            .semantics(mergeDescendants = true) {
                role = Role.Button
                this.selected = selected
                contentDescription = face.description
            }
            .clickable { currentSelect() },
    ) {
        Box(
            contentAlignment = Alignment.Center,
            // A bar on the side it would go to.
            modifier = Modifier.drawBehind { if (spot != null) dropMark(colors.selected, runs, spot.after) }.padding(horizontal = 3.dp),
        ) { content() }
    }
}

/** The name or icon of a button while editing. */
@Composable
internal fun EditFace(face: ButtonFace) {
    if (face.iconOnly) {
        Icon(painterResource(face.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
    } else {
        KeyLabel(face.label)
    }
}

private fun DrawScope.dashedEdge(color: Color, corner: Dp) {
    val width = 1.5.dp.toPx()
    drawRoundRect(
        color = color,
        topLeft = Offset(width / 2, width / 2),
        size = Size(size.width - width, size.height - width),
        cornerRadius = CornerRadius(corner.toPx().coerceAtMost(size.minDimension / 2)),
        style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(5.dp.toPx(), 4.dp.toPx()))),
    )
}

private fun DrawScope.dropMark(color: Color, runs: Runs, after: Boolean) {
    val thick = 4.dp.toPx()
    when {
        runs == Runs.DOWN -> drawRect(color, Offset(0f, if (after) size.height - thick else 0f), Size(size.width, thick))
        else -> drawRect(color, Offset(if (after == (runs == Runs.RIGHT)) size.width - thick else 0f, 0f), Size(thick, size.height))
    }
}
