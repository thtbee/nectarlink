// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.graphics.SurfaceTexture
import android.view.Surface
import android.view.TextureView
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.viewinterop.AndroidView

/**
 * The PC viewer's single persistent TextureView, positioned to the exact
 * fitted video rectangle. While a swipe moves it, a still of it moves
 * instead, and it stays hidden until a new screen's first frame, rather than
 * show the old one stretched.
 *
 * Its SurfaceTexture becomes the decoder's [surface] while it's there: a new
 * texture retires the old target, and a destroyed one is left to the last
 * decoder to release. [textureRef] holds the view for a still of it.
 * [shown], [zoom] and [zoomSpills] are read only while drawing, so they never
 * recompose it.
 */
@Composable
internal fun VideoSurface(
    surface: MutableState<DecoderTarget<Surface>?>,
    textureRef: TextureRef,
    swipe: ScreenSwipeState,
    aspect: () -> Float,
    baseCorner: Dp,
    shown: () -> Boolean,
    zoom: () -> PcZoom,
    // In full screen a zoom spills past the picture's frame, up to the viewer's edges.
    zoomSpills: () -> Boolean = { false },
) {
    Box(
        modifier = Modifier
            .swipePage(
                swipe,
                neighbourPage = false,
                aspect = aspect,
                baseCorner = baseCorner,
                alpha = { if (swipe.liveShowing) swipe.fade.value else 0f },
                clip = { !(zoomSpills() && zoom().zoomed) },
            )
            // Zoomed in the card, inside the picture's own frame: the bars beside it stay
            // put. In full screen the zoom spills over them, up to the viewer's edges.
            .graphicsLayer {
                val z = zoom()
                alpha = if (shown()) 1f else 0f
                transformOrigin = TransformOrigin(0f, 0f)
                scaleX = z.scale
                scaleY = z.scale
                translationX = z.x * size.width
                translationY = z.y * size.height
            },
    ) {
        DecoderTexture(surface, textureRef, Modifier.fillMaxSize())
    }
}

/**
 * The TextureView a decoder draws into. Its SurfaceTexture becomes [surface] while it's there: a
 * new texture retires the old target, and a destroyed one is left to the last decoder to release.
 * [textureRef] holds the view.
 */
@Composable
internal fun DecoderTexture(
    surface: MutableState<DecoderTarget<Surface>?>,
    textureRef: TextureRef,
    modifier: Modifier = Modifier,
) {
    AndroidView(
        factory = { ctx ->
            TextureView(ctx).apply {
                textureRef.view = this
                isOpaque = false
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    private var activeSt: SurfaceTexture? = null
                    private var activeTarget: DecoderTarget<Surface>? = null

                    override fun onSurfaceTextureAvailable(
                        st: SurfaceTexture,
                        width: Int,
                        height: Int,
                    ) {
                        if (activeSt === st && activeTarget?.output?.isValid == true) return
                        activeTarget?.retire()
                        activeSt = st
                        activeTarget = DecoderTarget(Surface(st)) { it.release() }
                        surface.value = activeTarget
                    }

                    override fun onSurfaceTextureSizeChanged(
                        st: SurfaceTexture,
                        width: Int,
                        height: Int,
                    ) = Unit

                    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                        if (activeSt !== st) return true
                        val old = activeTarget ?: return true
                        activeSt = null
                        activeTarget = null
                        if (surface.value === old) surface.value = null
                        // TextureView must leave the texture to the last decoder.
                        old.retire { st.release() }
                        return false
                    }

                    override fun onSurfaceTextureUpdated(st: SurfaceTexture) = Unit
                }
            }
        },
        onRelease = { if (textureRef.view === it) textureRef.view = null },
        modifier = modifier,
    )
}
