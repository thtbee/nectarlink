// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.webcam

import android.content.Context
import android.graphics.Outline
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewOutlineProvider
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import app.nectarlink.android.webcam.WebcamPreviewTarget

internal data class PreviewOutlineInputs(
    val shape: Shape,
    val density: Float,
    val fontScale: Float,
    val direction: LayoutDirection,
)

/** Display sink only: destroying this surface never reconfigures the camera. */
internal class WebcamPreviewView(
    context: Context,
    private val onTargetChanged: (WebcamPreviewTarget?) -> Unit,
) : SurfaceView(context), SurfaceHolder.Callback {
    private var enabled = false
    private var surfaceWidth = 0
    private var surfaceHeight = 0
    private var lastOutlineInputs: PreviewOutlineInputs? = null
    private var previewShape: Shape? = null
    private var previewDensity: Density? = null
    private var previewDirection: LayoutDirection? = null
    private val previewOutlineProvider = object : ViewOutlineProvider() {
        override fun getOutline(view: View, outline: Outline) {
            val shape = previewShape ?: return
            val density = previewDensity ?: return
            val direction = previewDirection ?: return
            when (val result = shape.createOutline(Size(view.width.toFloat(), view.height.toFloat()), direction, density)) {
                is androidx.compose.ui.graphics.Outline.Rectangle -> outline.setRect(0, 0, view.width, view.height)
                is androidx.compose.ui.graphics.Outline.Rounded -> {
                    val path = Path().apply { addRoundRect(result.roundRect) }.asAndroidPath()
                    @Suppress("DEPRECATION")
                    outline.setConvexPath(path)
                }
                is androidx.compose.ui.graphics.Outline.Generic -> {
                    @Suppress("DEPRECATION")
                    outline.setConvexPath(result.path.asAndroidPath())
                }
            }
        }
    }

    init {
        holder.addCallback(this)
        clipToOutline = true
    }

    fun setPreviewVisible(visible: Boolean) {
        enabled = visible
        publishTarget()
    }

    private fun publishTarget() {
        onTargetChanged(if (enabled && holder.surface.isValid && surfaceWidth > 0 && surfaceHeight > 0) {
            WebcamPreviewTarget(holder.surface, surfaceWidth, surfaceHeight)
        } else null)
    }

    override fun surfaceCreated(holder: SurfaceHolder) {}

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        surfaceWidth = width
        surfaceHeight = height
        publishTarget()
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        surfaceWidth = 0
        surfaceHeight = 0
        onTargetChanged(null)
    }

    fun setPreviewShape(shape: Shape, density: Density, direction: LayoutDirection) {
        val next = PreviewOutlineInputs(shape, density.density, density.fontScale, direction)
        if (lastOutlineInputs == next) return
        lastOutlineInputs = next
        previewShape = shape
        previewDensity = density
        previewDirection = direction
        if (outlineProvider !== previewOutlineProvider) {
            outlineProvider = previewOutlineProvider
        }
        invalidateOutline()
    }
}
