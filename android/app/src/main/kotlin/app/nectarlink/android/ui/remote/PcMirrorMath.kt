// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.pm.ActivityInfo
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp

/**
 * Fitted video rectangle inside a container of `(containerWidth, containerHeight)`,
 * accounting for letterbox (top/bottom bars) or pillarbox (left/right bars) offsets.
 */
data class VideoViewportRect(
    val left: Float,
    val top: Float,
    val width: Float,
    val height: Float,
) {
    val right: Float get() = left + width
    val bottom: Float get() = top + height

    fun contains(x: Float, y: Float): Boolean =
        x >= left && x <= right && y >= top && y <= bottom
}

/**
 * How far the PC's screen is zoomed in on the phone: [scale] (1 is the whole
 * screen) and the picture's shift, as a fraction of the viewport's size, so it
 * keeps its place when the viewport changes size (rotating, full screen).
 */
data class PcZoom(val scale: Float = 1f, val x: Float = 0f, val y: Float = 0f) {
    val zoomed: Boolean get() = scale > 1f
}

/**
 * Sizes the card to the picture's shape within the room offered, never past it: where
 * there's no height (a very short split-screen window), it's 0 tall rather than sized from
 * the width alone and drawn over the controls beside it.
 */
internal fun Modifier.fitPicture(aspect: Float): Modifier = layout { measurable, constraints ->
    val fit = PcMirrorMath.fitPicture(constraints.maxWidth, constraints.maxHeight, aspect)
    val width = constraints.constrainWidth(fit.width)
    val height = constraints.constrainHeight(fit.height)
    val placeable = measurable.measure(Constraints.fixed(width, height))
    layout(width, height) { placeable.place(0, 0) }
}

/** Which control layout full screen picks from the black space beside the picture. */
enum class FullScreenControlsLayout { Overlay, IconRails, LabelRails }

/**
 * Pure coordinate and orientation math for the PC screen viewer (`PcMirrorView`),
 * shared between the live composable and unit tests in `RemoteMathTest`.
 */
object PcMirrorMath {
    private const val DEFAULT_ASPECT = 16f / 9f

    /**
     * The largest [aspect]-shaped size (`width / height`) inside [maxWidth] x [maxHeight]
     * pixels, never past either: with no height to spare it's 0 tall and 0 wide. An unbounded
     * side ([Constraints.Infinity]) follows from the other one.
     */
    fun fitPicture(maxWidth: Int, maxHeight: Int, aspect: Float): IntSize {
        val a = if (aspect.isFinite() && aspect > 0f) aspect else DEFAULT_ASPECT
        val wBounded = maxWidth != Constraints.Infinity
        val hBounded = maxHeight != Constraints.Infinity
        if (!wBounded && !hBounded) return IntSize.Zero
        val w = maxWidth.coerceAtLeast(0)
        val h = maxHeight.coerceAtLeast(0)
        // As wide as there's room, unless that's taller than the room.
        if (wBounded && (!hBounded || w / a <= h)) {
            return IntSize(w, (w / a).toInt().coerceAtMost(if (hBounded) h else Int.MAX_VALUE))
        }
        // As tall as there's room, then as wide as that shape allows.
        val width = (h * a).toInt()
        return IntSize(if (wBounded) width.coerceAtMost(w) else width, h)
    }

    /**
     * Computes the exact fitted video rectangle inside a container of `(containerWidth, containerHeight)`
     * while preserving `videoAspect` (`width / height`), letterboxing or pillarboxing as needed.
     */
    fun computeVideoViewport(
        containerWidth: Float,
        containerHeight: Float,
        videoAspect: Float,
    ): VideoViewportRect {
        val cw = containerWidth.coerceAtLeast(1f)
        val ch = containerHeight.coerceAtLeast(1f)
        val aspect = if (videoAspect.isFinite() && videoAspect > 0f) videoAspect else DEFAULT_ASPECT
        val containerAspect = cw / ch

        return if (containerAspect >= aspect) {
            // Container is wider than the video: pillarbox (bars on left and right).
            val fittedHeight = ch
            val fittedWidth = (ch * aspect).coerceAtMost(cw)
            val left = (cw - fittedWidth) * 0.5f
            VideoViewportRect(
                left = left,
                top = 0f,
                width = fittedWidth,
                height = fittedHeight,
            )
        } else {
            // Container is taller than the video: letterbox (bars on top and bottom).
            val fittedWidth = cw
            val fittedHeight = (cw / aspect).coerceAtMost(ch)
            val top = (ch - fittedHeight) * 0.5f
            VideoViewportRect(
                left = 0f,
                top = top,
                width = fittedWidth,
                height = fittedHeight,
            )
        }
    }

    /**
     * Maps a touch point `(touchX, touchY)` in container pixel coordinates into normalized
     * PC desktop coordinates in `[0f, 1f]`, accounting for letterbox or pillarbox bars.
     *
     * When `clampOutside` is `false` and the point falls in the black letterbox/pillarbox bars,
     * returns `null` so an initial tap on a black bar does not click the edge of the PC screen.
     */
    fun mapTouchToNormalized(
        touchX: Float,
        touchY: Float,
        viewport: VideoViewportRect,
        clampOutside: Boolean = true,
    ): Pair<Float, Float>? {
        if (!clampOutside && !viewport.contains(touchX, touchY)) {
            return null
        }
        val vw = viewport.width.coerceAtLeast(1f)
        val vh = viewport.height.coerceAtLeast(1f)
        val nx = ((touchX - viewport.left) / vw).coerceIn(0f, 1f)
        val ny = ((touchY - viewport.top) / vh).coerceIn(0f, 1f)
        return Pair(nx, ny)
    }

    /**
     * Convenience overload that computes the fitted viewport for `(containerWidth, containerHeight)`
     * and maps `(touchX, touchY)` to normalized PC coordinates in `[0f, 1f]`.
     */
    fun mapTouchToNormalized(
        touchX: Float,
        touchY: Float,
        containerWidth: Float,
        containerHeight: Float,
        videoAspect: Float,
        clampOutside: Boolean = true,
    ): Pair<Float, Float>? {
        val viewport = computeVideoViewport(containerWidth, containerHeight, videoAspect)
        return mapTouchToNormalized(touchX, touchY, viewport, clampOutside)
    }

    fun appRailWidth(sideMargin: Dp, rightInset: Dp): Dp {
        val rightMargin = sideMargin - rightInset
        return when {
            rightMargin >= ICON_RAIL_WIDTH_DP.dp -> rightMargin.coerceAtMost(RAIL_TILE_MAX_WIDTH)
            rightMargin >= COMPACT_APP_RAIL_WIDTH -> COMPACT_APP_RAIL_WIDTH
            else -> 0.dp
        }
    }

    /** The most the PC's screen zooms in. */
    const val MAX_ZOOM = 5f

    /** Full-screen side rails appear once each side margin reaches this width (dp). */
    const val MIN_RAIL_WIDTH_DP = 56f

    /** Rails narrower than this show icon tiles instead of text labels. */
    const val ICON_RAIL_WIDTH_DP = 72f

    /**
     * Picks the full-screen controls layout from the side margin beside the picture:
     * overlay row under 56 dp, icon rails from 56 dp up to 72 dp, label rails at 72 dp and up.
     */
    fun fullScreenControlsLayout(railWidthDp: Float): FullScreenControlsLayout = when {
        !railWidthDp.isFinite() || railWidthDp < MIN_RAIL_WIDTH_DP -> FullScreenControlsLayout.Overlay
        railWidthDp < ICON_RAIL_WIDTH_DP -> FullScreenControlsLayout.IconRails
        else -> FullScreenControlsLayout.LabelRails
    }

    /** Below this a zoom snaps back to the whole screen. */
    private const val ZOOM_SNAP = 1.03f

    /**
     * [zoom] after a pinch: scaled by [factor] around the fingers' midpoint
     * ([focusX], [focusY], in container pixels) and moved by ([panX], [panY]).
     * What's under the fingers stays under them, and the picture always fills
     * [bounds] where it's bigger than them, so no black shows at its edges.
     * [bounds] is where the zoomed picture may show: its own frame ([viewport],
     * the default), or the whole container in full screen, so a zoom also covers
     * the black beside the picture.
     */
    fun pinch(
        zoom: PcZoom,
        viewport: VideoViewportRect,
        focusX: Float,
        focusY: Float,
        factor: Float,
        panX: Float,
        panY: Float,
        bounds: VideoViewportRect = viewport,
    ): PcZoom {
        val vw = viewport.width.coerceAtLeast(1f)
        val vh = viewport.height.coerceAtLeast(1f)
        val step = if (factor.isFinite() && factor > 0f) factor else 1f
        val scale = (zoom.scale * step).coerceIn(1f, MAX_ZOOM)
        if (scale < ZOOM_SNAP) return PcZoom()
        fun shift(focus: Float, start: Float, size: Float, old: Float, pan: Float): Float {
            // The picture's point under the fingers before the pinch...
            val under = (focus - start - old * size) / zoom.scale
            // ...stays under them after it.
            val moved = focus + pan - start - under * scale
            return moved / size
        }
        return clampZoom(
            PcZoom(
                scale = scale,
                x = shift(focusX, viewport.left, vw, zoom.x, panX),
                y = shift(focusY, viewport.top, vh, zoom.y, panY),
            ),
            viewport,
            bounds,
        )
    }

    /**
     * [zoom] moved the least so the picture covers [bounds] on each side it's bigger
     * than them, and sits centred in them on a side it's smaller. With [bounds] the
     * picture's own frame this keeps it filling the frame; a zoom from another
     * shape of view (after turning the phone) is brought back in.
     */
    fun clampZoom(zoom: PcZoom, viewport: VideoViewportRect, bounds: VideoViewportRect = viewport): PcZoom {
        if (!zoom.zoomed) return PcZoom()
        fun axis(shift: Float, start: Float, size: Float, boundStart: Float, boundSize: Float): Float {
            val s = size.coerceAtLeast(1f)
            val length = zoom.scale * s
            return if (length >= boundSize) {
                shift.coerceIn((boundStart + boundSize - length - start) / s, (boundStart - start) / s)
            } else {
                (boundStart + (boundSize - length) / 2f - start) / s
            }
        }
        return PcZoom(
            scale = zoom.scale,
            x = axis(zoom.x, viewport.left, viewport.width, bounds.left, bounds.width),
            y = axis(zoom.y, viewport.top, viewport.height, bounds.top, bounds.height),
        )
    }

    /**
     * Where a zoomed picture may show in a ([containerWidth], [containerHeight]) container:
     * all of it when it [spills] (full screen), else the picture's own frame [viewport].
     */
    fun zoomBounds(containerWidth: Float, containerHeight: Float, viewport: VideoViewportRect, spills: Boolean): VideoViewportRect =
        if (spills) VideoViewportRect(0f, 0f, containerWidth.coerceAtLeast(1f), containerHeight.coerceAtLeast(1f)) else viewport

    /** Where the zoomed picture is drawn, in container pixels; [viewport] itself when not zoomed. */
    fun zoomedRect(viewport: VideoViewportRect, zoom: PcZoom): VideoViewportRect =
        if (!zoom.zoomed) {
            viewport
        } else {
            VideoViewportRect(
                left = viewport.left + zoom.x * viewport.width,
                top = viewport.top + zoom.y * viewport.height,
                width = viewport.width * zoom.scale,
                height = viewport.height * zoom.scale,
            )
        }

    /** Whether a touch at ([x], [y]) lands on the picture as it's shown: zoomed, and inside [bounds]. */
    fun touchesPicture(x: Float, y: Float, viewport: VideoViewportRect, zoom: PcZoom, bounds: VideoViewportRect = viewport): Boolean =
        bounds.contains(x, y) && zoomedRect(viewport, zoom).contains(x, y)

    /** The part of [zoomedRect] inside [bounds]: what of the picture is in view. */
    fun shownRect(viewport: VideoViewportRect, zoom: PcZoom, bounds: VideoViewportRect = viewport): VideoViewportRect {
        val r = zoomedRect(viewport, zoom)
        val left = maxOf(r.left, bounds.left)
        val top = maxOf(r.top, bounds.top)
        return VideoViewportRect(
            left = left,
            top = top,
            width = (minOf(r.right, bounds.right) - left).coerceAtLeast(0f),
            height = (minOf(r.bottom, bounds.bottom) - top).coerceAtLeast(0f),
        )
    }

    /**
     * Where a touch at ([touchX], [touchY]) lands on the unzoomed picture, in
     * container pixels, so [mapTouchToNormalized] finds the PC's point under
     * the finger.
     */
    fun unzoom(touchX: Float, touchY: Float, viewport: VideoViewportRect, zoom: PcZoom): Pair<Float, Float> {
        if (!zoom.zoomed) return touchX to touchY
        val vw = viewport.width.coerceAtLeast(1f)
        val vh = viewport.height.coerceAtLeast(1f)
        return Pair(
            viewport.left + (touchX - viewport.left - zoom.x * vw) / zoom.scale,
            viewport.top + (touchY - viewport.top - zoom.y * vh) / zoom.scale,
        )
    }

    fun isPhysicalLandscape(degrees: Int): Boolean =
        degrees in 60..120 || degrees in 240..300

    fun isPhysicalPortrait(degrees: Int): Boolean =
        (degrees in 0..30) || (degrees in 330..359) || (degrees in 150..210)

    fun shouldAutoEnterFullScreen(
        sensorDegrees: Int,
        autoRotateEnabled: Boolean,
        isFullScreen: Boolean,
        suppressWhileInLandscape: Boolean,
    ): Boolean =
        autoRotateEnabled &&
            !isFullScreen &&
            !suppressWhileInLandscape &&
            isPhysicalLandscape(sensorDegrees)

    /**
     * The orientation full screen asks for. It turns with the phone, upright too, unless
     * the rotate button chose a way round ([rotateLock]: true sideways, false upright).
     * Turning with the phone follows the phone's rotation lock: a locked phone stays as
     * it is. Watching stays sideways.
     */
    fun fullScreenOrientation(rotateLock: Boolean?, watching: Boolean): Int = when {
        rotateLock == true || watching -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        rotateLock == false -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        else -> ActivityInfo.SCREEN_ORIENTATION_USER
    }

    /**
     * Whether turning the phone upright leaves full screen. Only a full screen that turning
     * the phone sideways opened does: one opened with its button stays, upright or sideways,
     * until it's closed.
     */
    fun shouldAutoExitFullScreen(
        sensorDegrees: Int,
        autoRotateEnabled: Boolean,
        isFullScreen: Boolean,
        enteredViaButton: Boolean,
    ): Boolean =
        autoRotateEnabled &&
            isFullScreen &&
            !enteredViaButton &&
            isPhysicalPortrait(sensorDegrees)
}
