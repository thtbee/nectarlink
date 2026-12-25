// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animateOffsetAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.theme.LocalReducedMotion

/** Where a picture [aspect] wide for its height sits in [area] when all of it shows, bars beside it. */
internal fun fittedPicture(area: Size, aspect: Float): Rect {
    if (area.width <= 0f || area.height <= 0f || aspect <= 0f) return Rect(Offset.Zero, area)
    val size = if (aspect > area.width / area.height) {
        Size(area.width, area.width / aspect)
    } else {
        Size(area.height * aspect, area.height)
    }
    return Rect(Offset((area.width - size.width) / 2f, (area.height - size.height) / 2f), size)
}

/**
 * The document the camera sees, outlined and filled; with none found ([quad] null), only
 * corner marks of the frame to hold it in. [aspect] is the camera picture's, which the
 * corners are fractions of.
 */
@Composable
internal fun FoundDocument(quad: QuadCorners?, aspect: Float, color: Color, modifier: Modifier = Modifier) {
    val at = (quad ?: DocumentScannerProcessor.DEFAULT_QUAD).ordered()
    // The standard spring (docs/design/tokens.json): the outline glides to where the paper is.
    val move: AnimationSpec<Offset> =
        if (LocalReducedMotion.current) snap() else spring(dampingRatio = 0.77f, stiffness = 380f)
    val a by animateOffsetAsState(Offset(at.topLeft.x, at.topLeft.y), move, label = "corner a")
    val b by animateOffsetAsState(Offset(at.topRight.x, at.topRight.y), move, label = "corner b")
    val c by animateOffsetAsState(Offset(at.bottomRight.x, at.bottomRight.y), move, label = "corner c")
    val d by animateOffsetAsState(Offset(at.bottomLeft.x, at.bottomLeft.y), move, label = "corner d")
    Canvas(modifier) {
        val picture = fittedPicture(size, aspect)
        val corners = listOf(a, b, c, d).map {
            Offset(picture.left + it.x * picture.width, picture.top + it.y * picture.height)
        }
        if (quad == null) drawCornerMarks(corners, Color.White) else drawOutline(corners, color)
    }
}

private fun DrawScope.drawOutline(corners: List<Offset>, color: Color) {
    val path = Path().apply {
        moveTo(corners[0].x, corners[0].y)
        for (corner in corners.drop(1)) lineTo(corner.x, corner.y)
        close()
    }
    drawPath(path, color = color.copy(alpha = 0.18f))
    drawPath(path, color = color, style = Stroke(width = 3.dp.toPx(), join = StrokeJoin.Round))
}

private fun DrawScope.drawCornerMarks(corners: List<Offset>, color: Color) {
    val length = 24.dp.toPx()
    for (i in corners.indices) {
        for (next in listOf(corners[(i + 1) % 4], corners[(i + 3) % 4])) {
            val way = next - corners[i]
            val far = way.getDistance()
            if (far <= 0f) continue
            val end = corners[i] + way * (minOf(length, far / 2f) / far)
            drawLine(color.copy(alpha = 0.7f), corners[i], end, 2.dp.toPx(), StrokeCap.Round)
        }
    }
}
