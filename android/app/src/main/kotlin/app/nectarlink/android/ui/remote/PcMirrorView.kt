// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.app.Activity
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.database.ContentObserver
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.OrientationEventListener
import android.view.Surface
import android.view.TextureView
import android.view.accessibility.AccessibilityManager
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.annotation.DrawableRes
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.DialogProperties
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.KeepScreenOn
import app.nectarlink.android.ui.SCREEN_RESOLUTIONS
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.settings.AdaptiveChoice
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.deck.deckTileIcon
import app.nectarlink.android.ui.deck.deckTileLabel
import app.nectarlink.android.ui.deck.isLiveHighlighted
import app.nectarlink.android.ui.deck.liveBadgeText
import app.nectarlink.android.ui.deck.rememberDeckTilePress
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.nectarSwitchColors
import app.nectarlink.core.DeckLayout
import app.nectarlink.core.DeckState
import app.nectarlink.core.DeckTile
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PcDisplay
import app.nectarlink.core.PenContact
import app.nectarlink.core.PenSample
import app.nectarlink.core.PenTool
import app.nectarlink.core.TouchPhase
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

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

/** What a two-finger touch on the PC's screen turns out to be. */
internal enum class TwoFingerKind { Undecided, Scroll, Zoom }

/**
 * What two fingers do once they spread by [spreadChange] or move by
 * [centroidMove] past [slop]: zoom the phone's view when they spread, else
 * scroll the PC. With [viewOnly] (drawing zoomed in with the pen), any move
 * pans and zooms the phone's view, never the PC's canvas.
 */
internal fun decideTwoFingerKind(spreadChange: Float, centroidMove: Float, slop: Float, viewOnly: Boolean): TwoFingerKind =
    when {
        spreadChange > slop -> TwoFingerKind.Zoom
        centroidMove > slop -> if (viewOnly) TwoFingerKind.Zoom else TwoFingerKind.Scroll
        else -> TwoFingerKind.Undecided
    }

/**
 * Where two fingers started, to tell a scroll from a pinch. Compose's centroid and spread
 * count only fingers that were already down, so on the event the second finger lands they
 * see one finger and a spread of 0: measured from there, any two-finger move reads as a
 * pinch and never scrolls the PC. The start is taken once [steadyFingers] (fingers down
 * since the last event) holds steady, and again whenever it changes.
 */
internal class TwoFingerStart {
    private var fingers = 0
    private var spread = 0f
    private var centroidX = 0f
    private var centroidY = 0f

    fun kind(
        steadyFingers: Int,
        spread: Float,
        centroidX: Float,
        centroidY: Float,
        slop: Float,
        viewOnly: Boolean,
    ): TwoFingerKind {
        if (steadyFingers < 2 || steadyFingers != fingers) {
            fingers = if (steadyFingers < 2) 0 else steadyFingers
            this.spread = spread
            this.centroidX = centroidX
            this.centroidY = centroidY
            return TwoFingerKind.Undecided
        }
        return decideTwoFingerKind(
            spreadChange = abs(spread - this.spread),
            centroidMove = hypot(centroidX - this.centroidX, centroidY - this.centroidY),
            slop = slop,
            viewOnly = viewOnly,
        )
    }
}

/** The fingers down since the last event: the ones Compose's centroid and spread count. */
private fun PointerEvent.steadyFingers(): Int {
    var n = 0
    for (i in 0 until changes.size) {
        val c = changes[i]
        if (c.pressed && c.previousPressed) n++
    }
    return n
}

/**
 * Sizes the card to the picture's shape within the room offered, never past it: where
 * there's no height (a very short split-screen window), it's 0 tall rather than sized from
 * the width alone and drawn over the controls beside it.
 */
private fun Modifier.fitPicture(aspect: Float): Modifier = layout { measurable, constraints ->
    val fit = PcMirrorMath.fitPicture(constraints.maxWidth, constraints.maxHeight, aspect)
    val width = constraints.constrainWidth(fit.width)
    val height = constraints.constrainHeight(fit.height)
    val placeable = measurable.measure(Constraints.fixed(width, height))
    layout(width, height) { placeable.place(0, 0) }
}

/** Which control layout full screen picks from the black space beside the picture. */
enum class FullScreenControlsLayout { Overlay, IconRails, LabelRails }

/**
 * How long a touch waits before pressing on the PC, so a second finger landing
 * (to zoom or scroll) doesn't click first. Moving sooner presses at once.
 */
private const val PRESS_HOLD_MS = 90L

/**
 * Pure coordinate and orientation math for the PC screen viewer (`PcMirrorView`),
 * shared between the live composable and unit tests in `RemoteMathTest`.
 */
object PcMirrorMath {
    private const val DEFAULT_ASPECT = 16f / 9f

    /**
     * Computes the exact fitted video rectangle inside a container of `(containerWidth, containerHeight)`
     * while preserving `videoAspect` (`width / height`), letterboxing or pillarboxing as needed.
     */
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
     * [viewport], so no black shows at its edges.
     */
    fun pinch(
        zoom: PcZoom,
        viewport: VideoViewportRect,
        focusX: Float,
        focusY: Float,
        factor: Float,
        panX: Float,
        panY: Float,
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
            return (moved / size).coerceIn(1f - scale, 0f)
        }
        return PcZoom(
            scale = scale,
            x = shift(focusX, viewport.left, vw, zoom.x, panX),
            y = shift(focusY, viewport.top, vh, zoom.y, panY),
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

    fun shouldAutoExitFullScreen(
        sensorDegrees: Int,
        autoRotateEnabled: Boolean,
        isFullScreen: Boolean,
        enteredViaButton: Boolean,
        sawPhysicalLandscapeSinceEnter: Boolean,
    ): Boolean =
        autoRotateEnabled &&
            isFullScreen &&
            (!enteredViaButton || sawPhysicalLandscapeSinceEnter) &&
            isPhysicalPortrait(sensorDegrees)
}

/** A keyframe didn't fit the decoder because the PC's picture got bigger. */
private class DecoderOutgrown : Exception("the PC's picture outgrew the decoder")

/**
 * Extracts leading H.264 SPS (NAL type 7) and PPS (NAL type 8) parameter sets from an Annex-B
 * keyframe so hardware decoders on Qualcomm/Exynos/MediaTek receive explicit `BUFFER_FLAG_CODEC_CONFIG`.
 */
private fun extractH264CodecConfig(data: ByteArray): Pair<ByteArray, ByteArray>? {
    var i = 0
    var firstPlayableNalOffset = -1
    var sawSpsOrPps = false
    while (i + 4 < data.size) {
        val scLen = if (data[i].toInt() == 0 && data[i + 1].toInt() == 0 && data[i + 2].toInt() == 1) {
            3
        } else if (i + 4 < data.size && data[i].toInt() == 0 && data[i + 1].toInt() == 0 && data[i + 2].toInt() == 0 && data[i + 3].toInt() == 1) {
            4
        } else {
            i++
            continue
        }
        val nalHeaderIdx = i + scLen
        if (nalHeaderIdx >= data.size) break
        val nalType = data[nalHeaderIdx].toInt() and 0x1F
        if (nalType == 7 || nalType == 8) {
            sawSpsOrPps = true
        } else if (nalType == 5 || nalType == 1) {
            firstPlayableNalOffset = i
            break
        }
        i = nalHeaderIdx + 1
    }
    return if (sawSpsOrPps && firstPlayableNalOffset > 0 && firstPlayableNalOffset < data.size) {
        Pair(
            data.copyOfRange(0, firstPlayableNalOffset),
            data.copyOfRange(firstPlayableNalOffset, data.size),
        )
    } else {
        null
    }
}

private fun isSystemAutoRotateOn(context: Context): Boolean =
    runCatching {
        Settings.System.getInt(
            context.contentResolver,
            Settings.System.ACCELEROMETER_ROTATION,
            0,
        ) == 1
    }.getOrDefault(false)

/**
 * Live PC-to-Phone Reverse Mirroring viewer ("View Your PC").
 * Decodes the PC's low-latency H.264/H.265/AV1 stream onto a single persistent [TextureView]
 * across portrait and immersive landscape full-screen modes, mapping touch, Mouse pointer,
 * drag, two-finger scroll, pinch zoom, right-click, and keyboard input back to the PC.
 *
 * With [watch] (Play on phone), it shows what that PC player plays instead, full screen,
 * and sends the PC nothing: a tap calls [onTap].
 *
 * [touchpadSensitivity] sets the pointer speed in full-screen Mouse mode (defaults to `1f`).
 */
private val COMPACT_APP_RAIL_WIDTH = PcMirrorMath.MIN_RAIL_WIDTH_DP.dp

/** The tallest and shortest a full-screen control gets. */
private val RAIL_TILE_MAX = 56.dp
private val RAIL_TILE_MIN = 40.dp
private val RAIL_TILE_MAX_WIDTH = 132.dp
private val RAIL_GAP = 6.dp
private val RAIL_SHAPE = RoundedCornerShape(12.dp)

private data class ViewerButton(
    val label: String,
    val description: String = label,
    @DrawableRes val icon: Int? = null,
    val selected: Boolean? = null,
    val enabled: Boolean = true,
    val onClick: () -> Unit,
)

/**
 * A column of full-screen controls in the space beside the picture. Both
 * columns share one tile size ([tiles] is the longer one's count), so the two
 * sides line up and every control has the same shape.
 */
@Composable
private fun FullScreenRail(
    width: Dp,
    tiles: Int,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.(tileHeight: Dp) -> Unit,
) {
    BoxWithConstraints(
        modifier = modifier
            .fillMaxHeight()
            .width(width)
            // Taps between the buttons stay here instead of reaching the picture.
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        val vertical = 12.dp
        val horizontal = if (width < PcMirrorMath.ICON_RAIL_WIDTH_DP.dp) 4.dp else 6.dp
        val fits = (maxHeight - vertical * 2 - RAIL_GAP * (tiles - 1)) / tiles.coerceAtLeast(1)
        val tileHeight = fits.coerceIn(RAIL_TILE_MIN, RAIL_TILE_MAX)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = horizontal, vertical = vertical),
            verticalArrangement = Arrangement.spacedBy(RAIL_GAP, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            content(tileHeight)
        }
    }
}

@Composable
private fun RailButton(
    button: ViewerButton,
    height: Dp,
    iconOnly: Boolean = false,
    floating: Boolean = false,
    onClick: () -> Unit = button.onClick,
) {
    RailTile(
        height = height,
        selected = button.selected == true,
        description = button.description,
        onClick = onClick,
        floating = floating,
        enabled = button.enabled,
    ) {
        if (iconOnly && button.icon != null) {
            Icon(
                painter = painterResource(button.icon),
                contentDescription = null,
                modifier = Modifier.size(NectarIconSize.Md),
            )
        } else {
            // One word stays whole on one line and shrinks to fit; two words may
            // take two lines, broken between them.
            val words = button.label.trim().split(' ').count { it.isNotEmpty() }
            Text(
                button.label,
                style = MaterialTheme.typography.labelLarge,
                textAlign = TextAlign.Center,
                maxLines = if (words > 1) 2 else 1,
                softWrap = words > 1,
                autoSize = TextAutoSize.StepBased(
                    minFontSize = 9.sp,
                    maxFontSize = MaterialTheme.typography.labelLarge.fontSize,
                    stepSize = 0.5.sp,
                ),
            )
        }
    }
}

/** Small top-edge handle that reveals the full-screen overlay controls without covering the taskbar. */
@Composable
private fun OverlayHandle(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        contentAlignment = Alignment.TopCenter,
        modifier = modifier
            .size(width = 64.dp, height = 48.dp)
            .clip(RoundedCornerShape(bottomStart = 12.dp, bottomEnd = 12.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(top = 6.dp),
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .background(Color.Black.copy(alpha = 0.40f), RoundedCornerShape(percent = 50))
                .padding(horizontal = 6.dp, vertical = 4.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(width = 36.dp, height = 5.dp)
                    .background(Color.White.copy(alpha = 0.50f), RoundedCornerShape(percent = 50)),
            )
        }
    }
}

@Composable
private fun OverlayKey(button: ViewerButton, showIcon: Boolean, onClick: () -> Unit) {
    TextButton(
        onClick = onClick,
        enabled = button.enabled,
        colors = ButtonDefaults.textButtonColors(
            contentColor = if (button.selected == true) MaterialTheme.colorScheme.primary else Color.White,
        ),
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
        modifier = Modifier
            .height(36.dp)
            .then(if (showIcon) Modifier.widthIn(max = 220.dp) else Modifier)
            .semantics {
                contentDescription = button.description
                button.selected?.let { selected = it }
            },
    ) {
        if (showIcon) ViewerButtonIcon(button)
        Text(button.label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
    }
}

@Composable
private fun ViewerButtonIcon(button: ViewerButton) {
    if (button.icon != null) {
        Icon(painterResource(button.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
        Spacer(Modifier.width(6.dp))
    }
}

@Composable
private fun HiddenScreenControls(buttons: List<ViewerButton>) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        IconButton(
            onClick = { expanded = true },
            colors = IconButtonDefaults.iconButtonColors(containerColor = Color.Black.copy(alpha = 0.58f), contentColor = Color.White),
            modifier = Modifier.size(38.dp),
        ) {
            Icon(painterResource(NectarIcons.MoreVertical), stringResource(R.string.remote_more_controls))
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for (button in buttons) {
                DropdownMenuItem(
                    text = { Text(button.label) },
                    enabled = button.enabled,
                    modifier = Modifier.semantics {
                        contentDescription = button.description
                        button.selected?.let { selected = it }
                    },
                    trailingIcon = {
                        if (button.selected == true) Icon(painterResource(NectarIcons.Check), contentDescription = null)
                    },
                    onClick = {
                        expanded = false
                        button.onClick()
                    },
                )
            }
        }
    }
}

/** A button label on one line that shrinks to fit, rather than cut a word off, on narrow phones or with large fonts. */
@Composable
private fun FitLabel(text: String, overflow: TextOverflow = TextOverflow.Clip) {
    val size = LocalTextStyle.current.fontSize.takeIf { it.isSpecified } ?: 14.sp
    Text(
        text,
        maxLines = 1,
        softWrap = false,
        overflow = overflow,
        autoSize = TextAutoSize.StepBased(minFontSize = 9.sp, maxFontSize = size, stepSize = 0.5.sp),
    )
}

/** The one shape and size every full-screen control has. */
@Composable
private fun RailTile(
    height: Dp,
    selected: Boolean,
    description: String,
    onClick: () -> Unit,
    emphasizeSelection: Boolean = false,
    floating: Boolean = false,
    enabled: Boolean = true,
    content: @Composable () -> Unit,
) {
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = RAIL_SHAPE,
        color = when {
            !selected && floating -> Color(0xCC14161B)
            !selected -> Color.White.copy(alpha = 0.08f)
            emphasizeSelection -> Color.White
            else -> MaterialTheme.colorScheme.secondaryContainer
        },
        contentColor = when {
            !enabled -> Color.White.copy(alpha = 0.5f)
            !selected -> Color.White
            emphasizeSelection -> Color.Black
            else -> MaterialTheme.colorScheme.onSecondaryContainer
        },
        modifier = Modifier
            // A wide black margin (a tablet, a narrow PC screen) doesn't stretch them into slabs.
            .widthIn(max = RAIL_TILE_MAX_WIDTH)
            .fillMaxWidth()
            .height(height)
            .semantics {
                contentDescription = description
                this.selected = selected
            },
    ) {
        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 4.dp)) {
            content()
        }
    }
}

/** What [PcMirrorView] keys its view-only state by while it shows the PC's webcam. */
private const val PC_CAMERA_SOURCE = "camera"

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PcMirrorView(
    pcId: String,
    pcName: String,
    core: Core,
    modifier: Modifier = Modifier,
    isFullScreen: Boolean = false,
    onFullScreenChange: (Boolean) -> Unit = {},
    watch: String? = null,
    window: String? = null,
    camera: Boolean = false,
    selectedDisplay: Int? = null,
    onDisplayChange: (Int) -> Unit = {},
    onChooseSource: (() -> Unit)? = null,
    sourceSelectionTick: Int = 0,
    onTap: () -> Unit = {},
    touchpadSensitivity: Float? = null,
    onStatus: (Core.RemoteAccess) -> Unit = {},
    resolution: Int = if (watch != null) 1080 else 720,
    frameRate: Int = 30,
    onStreamQuality: () -> Unit = {},
    screenControls: ScreenControls = ScreenControls.Default,
) {
    val context = LocalContext.current
    val activeActions = if (isFullScreen) {
        screenControls.fullscreen.leftActions + screenControls.fullscreen.rightActions
    } else {
        screenControls.normal.actions
    }
    // The PC's webcam is view only, as an app window is: its place in what follows.
    val viewOnly = window ?: PC_CAMERA_SOURCE.takeIf { camera }
    val controlsEnabled = watch == null && viewOnly == null
    val showDeckControls = controlsEnabled && activeActions.any { it is ScreenAction.Deck }
    // Only what this view uses of the PC, so other state changes don't recompose it.
    val pcInfo by remember(core, pcId, showDeckControls) {
        core.state.map { PcViewInfo.of(it.device(pcId), showDeckControls) }.distinctUntilChanged()
    }.collectAsStateWithLifecycle(remember(core, pcId, showDeckControls) {
        PcViewInfo.of(core.state.value.device(pcId), showDeckControls)
    })
    val view = LocalView.current
    val configuration = LocalConfiguration.current
    val reducedMotion = LocalReducedMotion.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val keyboardFocusRequester = remember { FocusRequester() }

    val mirrorConfig by core.pcMirrorConfig.collectAsStateWithLifecycle()
    val failedPc by core.pcMirrorCaptureFailed.collectAsStateWithLifecycle()
    val secureScreenState by core.pcMirrorSecureScreen.collectAsStateWithLifecycle()
    val captureFailed = failedPc == pcId
    val chooseAfterFailure = onChooseSource
    val activeConfig = mirrorConfig?.takeIf { it.pcId == pcId }
    val effectiveCodec = activeConfig?.codec ?: "h264"

    // Sound on phone: the PC's sound with its screen, from a PC that sends it.
    val pcSendsSound = pcInfo.sendsSound
    val soundOffered = PcViewerSound.offered(watching = watch != null || viewOnly != null, pcSends = pcSendsSound)
    var soundOn by remember { mutableStateOf(PcViewerSound.isOn(context)) }
    val withSound = PcViewerSound.asks(soundOn, watching = watch != null || viewOnly != null, pcSends = pcSendsSound)
    val secureScreen = secureScreenState?.takeIf { it.pcId == pcId && controlsEnabled }
    val inlineWindow = viewOnly != null && !isFullScreen
    var showKeyboardBar by rememberSaveable { mutableStateOf(false) }
    // Full screen only: Touch (direct taps) or Mouse (pointer ring dragged like a touchpad).
    // Pauses back to Touch when leaving full screen for portrait.
    var controlMode by remember(pcId) { mutableStateOf(PcControlModePrefs.get(context, pcId)) }
    val mouseActive = isFullScreen && controlMode == PcControlMode.Mouse && controlsEnabled
    val mouseSensitivity = touchpadSensitivity ?: 1f
    var typed by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue("")) }
    LaunchedEffect(viewOnly, sourceSelectionTick) {
        showKeyboardBar = false
        typed = TextFieldValue("")
    }
    // Pinch zoom belongs to the selected source.
    var zoom by remember(pcId, viewOnly, sourceSelectionTick, inlineWindow) { mutableStateOf(PcZoom()) }
    // The stylus as the PC's pen tablet, on a PC that takes it, unless this
    // phone's Settings make it a finger; fingers stay gestures.
    val stylusPrefs by remember(context) { PcPenPrefs.prefs(context) }.collectAsStateWithLifecycle()
    val currentStylusPrefs by rememberUpdatedState(stylusPrefs)
    val penTaken = pcInfo.takesPen && controlsEnabled && stylusPrefs.useAsPen
    val currentPenTaken by rememberUpdatedState(penTaken)
    val pen = remember(pcId) { PenTracker() }
    var penNear by remember(pcId) { mutableStateOf(false) }
    // The newest sample while the pen is near, kept once it goes, for the
    // hover ring: read only while drawing, so a moving pen redraws the ring
    // without recomposing the viewer.
    var penMark by remember(pcId) { mutableStateOf<PenSample?>(null) }
    var penHovering by remember(pcId) { mutableStateOf(false) }
    // The one-time hint, the first time the pen comes near a PC that takes it.
    var showPenHint by remember { mutableStateOf(false) }
    LaunchedEffect(penNear, penTaken) {
        if (penNear && penTaken && PcPenPrefs.takePenHint(context)) showPenHint = true
    }
    // Low latency from the moment the pen comes near until a while after it goes.
    var penInUse by remember(pcId) { mutableStateOf(false) }
    LaunchedEffect(penNear) {
        if (!penNear) delay(PenMath.LOW_LATENCY_LINGER_MS)
        penInUse = penNear
    }
    val penLowLatency = penTaken && penInUse
    DisposableEffect(view, penLowLatency) {
        // Every pen sample as it comes, rather than batched (and resampled) once a frame.
        if (penLowLatency && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_POINTER)
        }
        val wifi = if (penLowLatency) holdLowLatencyWifi(context) else null
        onDispose {
            wifi?.let { if (it.isHeld) runCatching { it.release() } }
            if (penLowLatency && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_NONE)
            }
        }
    }
    DisposableEffect(pcId, penTaken) {
        onDispose {
            pen.away(SystemClock.uptimeMillis())?.let { core.sendPcMirrorPen(pcId, listOf(it)) }
            penNear = false
            penHovering = false
        }
    }
    var appZoomEnabled by remember(pcId, viewOnly, sourceSelectionTick, isFullScreen) { mutableStateOf(false) }

    // Full-screen immersion mode: hide sidebars/overlay controls, restore from the faint top handle (#1308).
    var controlsHidden by rememberSaveable(pcId) { mutableStateOf(false) }
    var autoHiddenControls by remember(pcId) { mutableStateOf(false) }
    var revealedControlsAtMs by remember(pcId) { mutableLongStateOf(0L) }
    val autoHideGamepad by remember(context) { GamepadPrefs.autoHideControls(context) }.collectAsStateWithLifecycle()
    val currentAutoHideGamepad by rememberUpdatedState(autoHideGamepad)
    val currentControlsHidden by rememberUpdatedState(controlsHidden)
    LaunchedEffect(isFullScreen) {
        if (!isFullScreen) {
            controlsHidden = false
            autoHiddenControls = false
        }
    }

    // Physical USB-C / Bluetooth controller passthrough while viewing the PC screen (#1308).
    val padRef = remember(pcId) { java.util.concurrent.atomic.AtomicReference(PadSnapshot()) }
    var padAccess by remember(pcId) { mutableStateOf<Core.PadAccess?>(null) }
    var padPluggedIn by remember(pcId) { mutableStateOf(false) }
    var padDriverWarned by remember(pcId) { mutableStateOf(false) }
    val padLifecycle = LocalLifecycleOwner.current.lifecycle
    val padLifecycleState by padLifecycle.currentStateFlow.collectAsStateWithLifecycle()
    val padOnScreen = padLifecycleState.isAtLeast(Lifecycle.State.STARTED)
    val physicalPadEligible = controlsEnabled && pcInfo.takesGamepad && !showKeyboardBar
    val padAllowedState = padAccess == Core.PadAccess.Allowed && padOnScreen &&
        physicalPadEligible && pcInfo.online && !captureFailed && secureScreen == null
    val padSending by rememberUpdatedState(padAllowedState)
    val physicalGamepad = rememberPhysicalGamepadBridge(
        enabled = physicalPadEligible,
        trackSnapshotState = false,
        onActiveInput = { now ->
            if (isFullScreen && controlsEnabled && PhysicalGamepadMapper.shouldAutoHide(
                    autoHideEnabled = currentAutoHideGamepad,
                    currentlyHidden = currentControlsHidden,
                    activePhysicalInput = true,
                    nowMs = now,
                    revealedManuallyAtMs = revealedControlsAtMs,
                )
            ) {
                controlsHidden = true
                autoHiddenControls = true
            }
        },
        onSnapshotChanged = { snap, buttonsOrTriggersChanged, _ ->
            padRef.set(snap)
            if (padSending) {
                core.remotePad(pcId, snap, coalesce = !buttonsOrTriggersChanged)
            }
        },
    )
    val physicalPadRecent = rememberPhysicalGamepadRecentlyActive(physicalGamepad.lastActivityMs)
    KeepScreenOn(pcInfo.online && physicalPadRecent)

    val padDriverText = stringResource(R.string.gamepad_driver_text, pcName)
    LaunchedEffect(
        pcId,
        pcInfo.online,
        pcInfo.takesGamepad,
        controlsEnabled,
        captureFailed,
        secureScreen,
        physicalGamepad.hasController,
        padOnScreen,
    ) {
        val wantPad = controlsEnabled && pcInfo.takesGamepad && pcInfo.online &&
            !captureFailed && secureScreen == null && physicalGamepad.hasController && padOnScreen
        if (!wantPad) {
            if (padPluggedIn || padAccess != null) {
                padPluggedIn = false
                padAccess = null
                padRef.set(PadSnapshot())
                core.remotePadOff(pcId)
            }
            return@LaunchedEffect
        }
        padPluggedIn = true
        var result = core.remotePadPlugIn(pcId, padRef.get())
        while (result == Core.PadAccess.Denied && pcInfo.online) {
            padAccess = result
            delay(1_500)
            result = core.remotePadPlugIn(pcId, padRef.get())
        }
        padAccess = result
        if (result == Core.PadAccess.DriverMissing && !padDriverWarned) {
            padDriverWarned = true
            Toast.makeText(context, padDriverText, Toast.LENGTH_LONG).show()
        }
    }
    LaunchedEffect(pcId, padAllowedState, physicalGamepad.hasController) {
        if (!padAllowedState || !physicalGamepad.hasController) return@LaunchedEffect
        while (true) {
            core.remotePad(pcId, padRef.get(), coalesce = true)
            delay(100L)
        }
    }
    LaunchedEffect(physicalGamepad.hasController, autoHiddenControls) {
        if (!physicalGamepad.hasController && autoHiddenControls) {
            controlsHidden = false
            autoHiddenControls = false
        }
    }
    DisposableEffect(pcId) {
        onDispose {
            if (padPluggedIn) {
                padPluggedIn = false
                core.remotePadOff(pcId)
            }
        }
    }

    var viewingSession by remember(core, pcId, watch) { mutableStateOf<Any?>(null) }
    var asked by remember(core, pcId, watch) { mutableStateOf(false) }
    fun stopViewing() {
        viewingSession = null
        if (asked) {
            asked = false
            android.util.Log.i("PcMirrorView", "stopPcMirror")
            core.stopPcMirror(pcId)
        }
    }
    if (watch == null) {
        // Stop on the lifecycle event, even when the view cannot recompose in the background.
        LifecycleStartEffect(core, pcId) {
            viewingSession = Any()
            onStopOrDispose { stopViewing() }
        }
    } else {
        // Play on phone keeps its sound when the activity goes into the background.
        DisposableEffect(core, pcId, watch) {
            viewingSession = Any()
            onDispose { stopViewing() }
        }
    }
    val session = viewingSession
    val canView = session != null && (watch != null || pcInfo.online)
    var requestTick by remember(pcId) { mutableIntStateOf(0) }
    val attempt = remember(core, pcId, watch, session, canView, requestTick, sourceSelectionTick) { Any() }
    var surface by remember { mutableStateOf<DecoderTarget<Surface>?>(null) }
    var hasRenderedFrame by remember(attempt) { mutableStateOf(false) }
    var initialRequestFinished by remember(attempt) { mutableStateOf(false) }
    var reconnectTick by remember { mutableIntStateOf(0) }
    fun setSoundOn(on: Boolean) {
        soundOn = on
        PcViewerSound.setOn(context, on)
        reconnectTick++
    }
    // Portal IDs are scoped to the current grant, not to the Activity or the PC.
    var displays by remember(attempt) { mutableStateOf<List<PcDisplay>>(emptyList()) }
    var display by remember(attempt) { mutableStateOf(selectedDisplay) }
    LaunchedEffect(attempt, hasRenderedFrame, captureFailed) {
        if (canView && controlsEnabled && hasRenderedFrame && !captureFailed && displays.isEmpty()) {
            val available = core.pcDisplays(pcId)
            ensureActive()
            if (viewingSession === session && available != null) displays = available
        }
    }
    // The screen that streams. With none asked for, that's the PC's main one.
    val screenIndex = ScreenSwipeMath.currentIndex(displays, display, { it.id.toInt() }, { it.primary })
    val currentScreenIndex by rememberUpdatedState(screenIndex)
    val showScreens = canView && controlsEnabled && !captureFailed && displays.size > 1
    // Each switch to another screen is one generation: the request and the decoder
    // restart together for it, in whichever order their effects run.
    var streamGen by remember(attempt) { mutableIntStateOf(0) }
    // The generation whose first frame is on the video.
    var renderedGen by remember(attempt) { mutableIntStateOf(-1) }
    // Packets from before a switch show the old screen: the decoder drops them.
    var streamGate by remember(attempt) { mutableStateOf(StreamGate()) }
    val startedGen = remember(attempt) { intArrayOf(0) }
    fun switchStep(index: Int) {
        val screen = displays.getOrNull(index) ?: return
        if (viewingSession !== session) return
        // Any format from here on: the PC stops the capture of an earlier switch
        // that may never have sent one.
        streamGate = StreamGate(gen = streamGen + 1, since = core.pcMirrorConfigSeq(), display = screen.id.toInt())
        display = screen.id.toInt()
        onDisplayChange(screen.id.toInt())
        streamGen++
        zoom = PcZoom()
    }
    val swipeScope = rememberCoroutineScope()
    val swipe = remember { ScreenSwipeState(swipeScope) }
    val pressRef = remember { PressRef() }
    // Mouse mode pointer (0..1 on the PC screen) and last Touch tap on this screen.
    // Reset to centre on a new viewing session or screen switch.
    var pointerPos by remember(attempt) { mutableStateOf(PointerPos()) }
    var lastTouchPos by remember(attempt) { mutableStateOf<PointerPos?>(null) }
    var mouseHolding by remember(attempt) { mutableStateOf(false) }
    var showMouseHint by remember { mutableStateOf(false) }

    fun toggleControlMode() {
        val next = if (controlMode == PcControlMode.Mouse) PcControlMode.Touch else PcControlMode.Mouse
        if (next == PcControlMode.Mouse) {
            pointerPos = MouseModeMath.clampPointerToVisible(MouseModeMath.initialPointer(lastTouchPos), zoom)
        }
        controlMode = next
        PcControlModePrefs.set(context, pcId, next)
    }

    // The picture shows another screen's card until its first frame: a click
    // now would land on the screen it switched away from.
    fun leftClick() {
        if (!controlsEnabled || !hasRenderedFrame || captureFailed || swipe.awaitingFrame || secureScreen != null) return
        val p = pointerPos
        core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
        core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
    }

    fun rightClick(status: ((Core.RemoteAccess) -> Unit)? = null) {
        if (!controlsEnabled || !hasRenderedFrame || captureFailed || swipe.awaitingFrame || secureScreen != null) return
        if (mouseActive) {
            val p = pointerPos
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
        }
        core.remoteButton(pcId, "right", "click", status)
    }

    LaunchedEffect(secureScreen != null) {
        if (secureScreen != null) {
            pressRef.press?.release()
            mouseHolding = false
        }
    }

    LaunchedEffect(mouseActive) {
        if (mouseActive) {
            if (PcControlModePrefs.takeMouseHint(context)) {
                showMouseHint = true
            }
        } else {
            mouseHolding = false
            showMouseHint = false
        }
    }
    LaunchedEffect(showMouseHint) {
        if (showMouseHint) {
            delay(5_000L)
            showMouseHint = false
        }
    }
    LaunchedEffect(mouseActive, attempt, hasRenderedFrame, captureFailed) {
        if (mouseActive && hasRenderedFrame && !captureFailed && !swipe.awaitingFrame) {
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, pointerPos.x, pointerPos.y))
        }
    }
    SideEffect {
        swipe.count = if (showScreens) displays.size else 0
        swipe.reduced = reducedMotion
    }
    LaunchedEffect(attempt) { swipe.reset(currentScreenIndex) }
    LaunchedEffect(screenIndex, displays.size) { swipe.follow(screenIndex) }
    // Quick swipes in a row ask for where they end, once. A swipe under way may go on further.
    LaunchedEffect(swipe.anchor, swipe.awaitingFrame, swipe.dragging) {
        if (!swipe.awaitingFrame || swipe.dragging) return@LaunchedEffect
        delay(ScreenSwipeMath.SWITCH_DEBOUNCE_MS)
        ScreenSwipeMath.switchRequest(swipe.anchor, currentScreenIndex)?.let { switchStep(it) }
    }
    // The screen shown is the one streaming, and its first frame is here.
    LaunchedEffect(swipe.awaitingFrame, swipe.anchor, screenIndex, renderedGen, streamGen) {
        if (swipe.awaitingFrame && swipe.anchor == screenIndex && renderedGen == streamGen) {
            swipe.frameArrived()
        }
    }
    val nextScreen = {
        if (showScreens && viewingSession === session) {
            swipe.cycle()
            // The first tap teaches the three-finger swipe (works in both Touch and Mouse modes).
            if (ScreenSwipeTips.takeButtonHint(context)) swipe.showHint()
        }
    }

    // Full-screen overlay & auto-rotate state
    var overlayVisible by remember { mutableStateOf(true) }
    var overlayRevealTick by remember { mutableIntStateOf(0) }
    var enteredViaButton by rememberSaveable { mutableStateOf(false) }
    var sawPhysicalLandscapeSinceEnter by rememberSaveable { mutableStateOf(false) }
    var suppressAutoEnterInLandscape by rememberSaveable { mutableStateOf(false) }
    var autoRotateEnabled by remember { mutableStateOf(isSystemAutoRotateOn(context)) }
    val accessibilityManager = remember(context) {
        context.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager
    }
    var touchExplorationEnabled by remember(accessibilityManager) {
        mutableStateOf(accessibilityManager?.isTouchExplorationEnabled == true)
    }
    DisposableEffect(accessibilityManager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { enabled ->
            touchExplorationEnabled = enabled
        }
        accessibilityManager?.addTouchExplorationStateChangeListener(listener)
        touchExplorationEnabled = accessibilityManager?.isTouchExplorationEnabled == true
        onDispose {
            accessibilityManager?.removeTouchExplorationStateChangeListener(listener)
        }
    }

    val currentIsFullScreen by rememberUpdatedState(isFullScreen)
    val currentOnFullScreenChange by rememberUpdatedState(onFullScreenChange)

    val initialRequestedOrientation = remember {
        (context as? Activity)?.requestedOrientation ?: ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }

    fun bumpOverlay() {
        overlayVisible = true
        overlayRevealTick++
    }

    fun enterFullScreen(fromButton: Boolean) {
        enteredViaButton = fromButton
        sawPhysicalLandscapeSinceEnter = !fromButton
        overlayVisible = true
        overlayRevealTick++
        currentOnFullScreenChange(true)
    }

    fun exitFullScreen(fromManualCollapse: Boolean) {
        if (fromManualCollapse) {
            suppressAutoEnterInLandscape = true
        }
        enteredViaButton = false
        sawPhysicalLandscapeSinceEnter = false
        currentOnFullScreenChange(false)
    }

    BackHandler(enabled = isFullScreen) {
        if (showKeyboardBar) {
            showKeyboardBar = false
        } else {
            exitFullScreen(fromManualCollapse = true)
        }
    }

    // Observe Settings.System.ACCELEROMETER_ROTATION changes in real time.
    DisposableEffect(context) {
        autoRotateEnabled = isSystemAutoRotateOn(context)
        val uri = Settings.System.getUriFor(Settings.System.ACCELEROMETER_ROTATION)
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                autoRotateEnabled = isSystemAutoRotateOn(context)
            }
        }
        if (uri != null) {
            runCatching {
                context.contentResolver.registerContentObserver(uri, false, observer)
            }
        }
        onDispose {
            runCatching { context.contentResolver.unregisterContentObserver(observer) }
        }
    }

    // Listen to physical orientation via OrientationEventListener so auto-rotate into and out of
    // full-screen works even while requestedOrientation is locked to SENSOR_LANDSCAPE.
    DisposableEffect(context, controlsEnabled) {
        val listener = object : OrientationEventListener(context) {
            override fun onOrientationChanged(orientation: Int) {
                if (orientation == ORIENTATION_UNKNOWN) return
                val sysAuto = isSystemAutoRotateOn(context)
                autoRotateEnabled = sysAuto
                if (PcMirrorMath.isPhysicalLandscape(orientation)) {
                    if (currentIsFullScreen) {
                        sawPhysicalLandscapeSinceEnter = true
                    } else if (
                        PcMirrorMath.shouldAutoEnterFullScreen(
                            sensorDegrees = orientation,
                            autoRotateEnabled = sysAuto,
                            isFullScreen = currentIsFullScreen,
                            suppressWhileInLandscape = suppressAutoEnterInLandscape,
                        )
                    ) {
                        enterFullScreen(fromButton = false)
                    }
                } else if (PcMirrorMath.isPhysicalPortrait(orientation)) {
                    if (suppressAutoEnterInLandscape) {
                        suppressAutoEnterInLandscape = false
                        val activity = context as? Activity
                        if (!currentIsFullScreen && sysAuto) {
                            activity?.requestedOrientation = initialRequestedOrientation
                        }
                    }
                    if (
                        PcMirrorMath.shouldAutoExitFullScreen(
                            sensorDegrees = orientation,
                            autoRotateEnabled = sysAuto,
                            isFullScreen = currentIsFullScreen,
                            enteredViaButton = enteredViaButton,
                            sawPhysicalLandscapeSinceEnter = sawPhysicalLandscapeSinceEnter,
                        )
                    ) {
                        exitFullScreen(fromManualCollapse = false)
                    }
                }
            }
        }
        // Watching stays full screen, however the phone is held.
        if (controlsEnabled && listener.canDetectOrientation()) {
            listener.enable()
        }
        onDispose {
            listener.disable()
        }
    }

    // Also follow configuration orientation changes when system auto-rotate is enabled
    // (for example, emulator window rotation).
    LaunchedEffect(configuration.orientation, autoRotateEnabled, controlsEnabled) {
        if (!autoRotateEnabled || !controlsEnabled) return@LaunchedEffect
        if (
            configuration.orientation == Configuration.ORIENTATION_LANDSCAPE &&
            !isFullScreen &&
            !suppressAutoEnterInLandscape
        ) {
            enterFullScreen(fromButton = false)
        } else if (
            configuration.orientation == Configuration.ORIENTATION_PORTRAIT &&
            isFullScreen &&
            !enteredViaButton
        ) {
            exitFullScreen(fromManualCollapse = false)
        }
    }

    var appliedFullScreen by remember { mutableStateOf(false) }

    // Apply orientation and immersive system bars for full-screen vs portrait.
    LaunchedEffect(isFullScreen, viewOnly, autoRotateEnabled, suppressAutoEnterInLandscape, view) {
        val activity = context as? Activity ?: return@LaunchedEffect
        val activityWindow = activity.window ?: return@LaunchedEffect
        val controller = WindowCompat.getInsetsController(activityWindow, view)

        if (isFullScreen) {
            appliedFullScreen = true
            activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsetsCompat.Type.systemBars())
        } else if (appliedFullScreen) {
            controller.show(WindowInsetsCompat.Type.systemBars())
            activity.requestedOrientation = if (viewOnly == null && (!autoRotateEnabled || suppressAutoEnterInLandscape)) {
                ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            } else {
                initialRequestedOrientation
            }
        }
    }

    // On while the PC's screen is showing here. It used to set the window's flag and
    // never clear it, so the phone stopped sleeping anywhere in the app afterwards.
    app.nectarlink.android.ui.KeepScreenOn(hasRenderedFrame || swipe.awaitingFrame)

    PcScreenRefreshRate(frameRate, watch == null && hasRenderedFrame && !captureFailed)

    // Restore previous requestedOrientation and system bars when leaving PcMirrorView.
    DisposableEffect(view) {
        val activity = context as? Activity
        val window = activity?.window
        onDispose {
            if (window != null) {
                WindowCompat.getInsetsController(window, view)
                    .show(WindowInsetsCompat.Type.systemBars())
            }
            activity?.requestedOrientation = initialRequestedOrientation
        }
    }

    // Auto-fade the full-screen slim overlay 3 seconds after the last action on the bar.
    // Under TalkBack, keep the row shown so every button stays reachable.
    LaunchedEffect(isFullScreen, overlayVisible, overlayRevealTick, touchExplorationEnabled) {
        if (isFullScreen && touchExplorationEnabled) {
            overlayVisible = true
        } else if (isFullScreen && overlayVisible) {
            delay(3_000L)
            overlayVisible = false
        }
    }

    // Focus the text field and open the IME when the keyboard bar is toggled on.
    LaunchedEffect(showKeyboardBar, controlsEnabled, captureFailed) {
        if (controlsEnabled && !captureFailed && showKeyboardBar) {
            runCatching { keyboardFocusRequester.requestFocus() }
            keyboardController?.show()
        } else {
            keyboardController?.hide()
        }
    }

    // In full screen, closing the phone's keyboard (via Back or its hide key) closes the
    // keys row too so the picture gets its room back immediately.
    val imeVisible = WindowInsets.isImeVisible
    var sawImeOpenForBar by remember { mutableStateOf(false) }
    LaunchedEffect(showKeyboardBar, isFullScreen, imeVisible) {
        if (!showKeyboardBar || !isFullScreen) {
            sawImeOpenForBar = false
        } else if (imeVisible) {
            sawImeOpenForBar = true
        } else if (sawImeOpenForBar) {
            sawImeOpenForBar = false
            showKeyboardBar = false
        }
    }

    val maxSize = when (resolution) {
        480 -> 854
        1080 -> 1920
        1440 -> 2560
        else -> 1280
    }
    val baseBitrate = when (resolution) {
        480 -> 2_000_000
        1080 -> 8_000_000
        1440 -> 12_000_000
        else -> 4_000_000
    }
    val bitrate = when {
        frameRate > 60 -> (baseBitrate * 2).coerceAtMost(20_000_000)
        frameRate > 30 -> baseBitrate * 3 / 2
        else -> baseBitrate
    }

    LaunchedEffect(attempt, maxSize, frameRate, bitrate, streamGen, withSound) {
        if (!canView || viewingSession !== session) return@LaunchedEffect
        val initialRequest = !initialRequestFinished
        if (!initialRequest && captureFailed) return@LaunchedEffect
        // Another screen: the old one's cached frame and format don't belong to it.
        val switching = streamGen != startedGen[0]
        startedGen[0] = streamGen
        if (!switching) {
            streamGate = StreamGate(gen = streamGen, since = core.pcMirrorConfigSeq(), display = display)
        }
        hasRenderedFrame = false
        android.util.Log.i(
            "PcMirrorView",
            "startPcMirror maxSize=$maxSize fps=$frameRate bitrate=$bitrate sound=$withSound",
        )
        val request = core.startPcMirror(
            pcId,
            maxSize = maxSize,
            fps = frameRate,
            bitrate = bitrate,
            watch = watch,
            display = display,
            clearCachedVideo = true,
            sound = withSound,
            window = window,
            camera = camera,
        ) ?: return@LaunchedEffect
        asked = true
        if (initialRequest) {
            // Let the queued request clear the old video cache before starting the decoder.
            request.join()
            initialRequestFinished = true
        }
    }

    val decoderMutex = remember { Mutex() }
    var useSoftwareDecoder by remember(pcId, effectiveCodec) { mutableStateOf(false) }

    // Hardware MediaCodec decode loop bound to the current Surface and normalized codec.
    // Resolution and orientation changes keep the same Surface and MediaCodec instance.
    LaunchedEffect(
        attempt,
        surface,
        effectiveCodec,
        useSoftwareDecoder,
        reconnectTick,
        streamGen,
        streamGate,
        captureFailed,
        initialRequestFinished,
    ) {
        if (!canView || !initialRequestFinished || captureFailed) return@LaunchedEffect
        val target = surface ?: return@LaunchedEffect
        val targetSurface = target.output.takeIf { it.isValid } ?: return@LaunchedEffect
        hasRenderedFrame = false
        val gen = streamGen
        // After a switch, only the new screen's packets, starting at a keyframe.
        val gate = streamGate.takeIf { it.gen == gen }
        val since = gate?.since ?: -1L
        val wantedDisplay = gate?.display
        val width = (activeConfig?.width ?: 1280).coerceAtLeast(PcDecoderFeed.MIN_SIDE)
        val height = (activeConfig?.height ?: 720).coerceAtLeast(PcDecoderFeed.MIN_SIDE)
        fun outgrown(): Boolean {
            val now = core.pcMirrorConfig.value?.takeIf { it.pcId == pcId } ?: return false
            return PcDecoderFeed.outgrew(width, height, now.width, now.height)
        }
        val mime = when (effectiveCodec) {
            "h265" -> MediaFormat.MIMETYPE_VIDEO_HEVC
            "av1" -> "video/av01"
            else -> MediaFormat.MIMETYPE_VIDEO_AVC
        }

        withContext(Dispatchers.Default) {
            decoderMutex.withLock {
                ensureActive()
                var codec: MediaCodec? = null
                val codecLock = Any()
                if (!target.begin()) return@withLock
                try {
                    val created = createVideoDecoder(mime, preferSoftware = useSoftwareDecoder)
                    codec = created
                    ensureActive()
                    val lowLatencyFormat = MediaFormat.createVideoFormat(mime, width, height).apply {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                            setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                        }
                        setInteger(MediaFormat.KEY_PRIORITY, 0)
                    }
                    try {
                        created.configure(lowLatencyFormat, targetSurface, null, 0)
                    } catch (_: Throwable) {
                        ensureActive()
                        runCatching { created.reset() }
                        val plainFormat = MediaFormat.createVideoFormat(mime, width, height)
                        created.configure(plainFormat, targetSurface, null, 0)
                    }
                    ensureActive()
                    created.start()

                    fun queueRaw(bytes: ByteArray, timeUs: Long, flags: Int): Boolean = synchronized(codecLock) {
                        val inIdx = created.dequeueInputBuffer(10_000L)
                        if (inIdx < 0) return false
                        val inBuf = created.getInputBuffer(inIdx)
                        if (inBuf != null && bytes.size <= inBuf.capacity()) {
                            inBuf.clear()
                            inBuf.put(bytes)
                            created.queueInputBuffer(inIdx, 0, bytes.size, timeUs, flags)
                            return true
                        } else {
                            created.queueInputBuffer(inIdx, 0, 0, 0L, 0)
                            // Asking for another keyframe wouldn't help: it won't fit either.
                            if (inBuf != null && outgrown()) throw DecoderOutgrown()
                            return false
                        }
                    }

                    // One for the whole stream: it's only touched under codecLock.
                    val bufferInfo = MediaCodec.BufferInfo()
                    fun drainOutputs(renderedLocal: java.util.concurrent.atomic.AtomicBoolean): Boolean {
                        var newlyRendered = false
                        synchronized(codecLock) {
                            while (targetSurface.isValid) {
                                val outIdx = created.dequeueOutputBuffer(bufferInfo, 0L)
                                if (outIdx >= 0) {
                                    created.releaseOutputBuffer(outIdx, true)
                                    if (renderedLocal.compareAndSet(false, true)) {
                                        newlyRendered = true
                                    }
                                } else if (outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                                    continue
                                } else {
                                    break
                                }
                            }
                        }
                        return newlyRendered
                    }

                    fun queuePacket(
                        packet: Core.PcMirrorPacket,
                        renderedLocal: java.util.concurrent.atomic.AtomicBoolean,
                    ): Boolean {
                        if (packet.keyframe && effectiveCodec == "h264") {
                            val split = extractH264CodecConfig(packet.data)
                            if (split != null) {
                                val (csd, idrSlice) = split
                                queueRaw(csd, packet.timeUs, MediaCodec.BUFFER_FLAG_CODEC_CONFIG)
                                drainOutputs(renderedLocal)
                                if (!queueRaw(idrSlice, packet.timeUs, MediaCodec.BUFFER_FLAG_KEY_FRAME)) {
                                    core.requestPcMirrorKeyframe(pcId)
                                }
                                return drainOutputs(renderedLocal)
                            }
                        }
                        val flags = if (packet.keyframe) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                        if (!queueRaw(packet.data, packet.timeUs, flags)) {
                            core.requestPcMirrorKeyframe(pcId)
                        }
                        return drainOutputs(renderedLocal)
                    }

                    val gateStart = SystemClock.uptimeMillis()
                    var needKeyframe = since >= 0
                    var askedKeyframe = false
                    var lastSeq = 0L
                    fun admit(packet: Core.PcMirrorPacket): Boolean {
                        val waited = SystemClock.uptimeMillis() - gateStart
                        if (!ScreenSwipeMath.freshPacket(packet.configSeq, since, waited, packet.display, wantedDisplay)) {
                            return false
                        }
                        if (needKeyframe) {
                            if (!packet.keyframe) {
                                if (!askedKeyframe) {
                                    askedKeyframe = true
                                    core.requestPcMirrorKeyframe(pcId)
                                }
                                return false
                            }
                            needKeyframe = false
                        }
                        return true
                    }

                    suspend fun markRendered() = withContext(Dispatchers.Main) {
                        hasRenderedFrame = true
                        renderedGen = gen
                    }

                    coroutineScope {
                        val renderedLocal = java.util.concurrent.atomic.AtomicBoolean(false)
                        // Periodic output drainer so static PC screens render even when no new packet arrives.
                        val drainJob = launch {
                            while (isActive && targetSurface.isValid) {
                                if (drainOutputs(renderedLocal)) markRendered()
                                delay(12L)
                            }
                        }

                        // Keyframe retry watchdog until the first frame is rendered on screen.
                        val watchdogJob = launch {
                            delay(1500L)
                            while (isActive && !renderedLocal.get()) {
                                core.requestPcMirrorKeyframe(pcId)
                                delay(1500L)
                            }
                        }

                        try {
                            // The last keyframe first, once subscribed, so none is missed in between.
                            core.pcMirrorPackets
                                .onSubscription { core.latestPcMirrorKeyframe(pcId)?.let { emit(it) } }
                                .collect { packet ->
                                    if (packet.pcId != pcId || !targetSurface.isValid) return@collect
                                    // Packets dropped while this fell behind: the next ones lean on
                                    // them, so wait for a keyframe rather than show a smeared picture.
                                    if (PcDecoderFeed.missed(lastSeq, packet.seq)) {
                                        needKeyframe = true
                                        askedKeyframe = false
                                    }
                                    lastSeq = maxOf(lastSeq, packet.seq)
                                    if (!admit(packet)) return@collect
                                    if (queuePacket(packet, renderedLocal)) markRendered()
                                }
                        } finally {
                            watchdogJob.cancel()
                            drainJob.cancel()
                        }
                    }
                } catch (e: Throwable) {
                    if (e is CancellationException) throw e
                    ensureActive()
                    if (!targetSurface.isValid || surface !== target) return@withLock
                    if (outgrown()) {
                        // A shared window grew (#968): set the decoder up again at the new size,
                        // rather than moving to the software decoder for good.
                        android.util.Log.i("PcMirrorView", "the PC's picture grew; restarting the decoder", e)
                        withContext(Dispatchers.Main) { if (surface === target) reconnectTick++ }
                        return@withLock
                    }
                    android.util.Log.w("PcMirrorView", "decoder failed (software=$useSoftwareDecoder); retrying", e)
                    if (!useSoftwareDecoder) {
                        withContext(Dispatchers.Main) {
                            if (surface === target && targetSurface.isValid) useSoftwareDecoder = true
                        }
                        core.requestPcMirrorKeyframe(pcId)
                    } else {
                        delay(800L)
                        withContext(Dispatchers.Main) { reconnectTick++ }
                    }
                } finally {
                    synchronized(codecLock) {
                        runCatching { codec?.stop() }
                        runCatching { codec?.release() }
                    }
                    target.end()
                }
            }
        }
    }

    fun screenAspect(index: Int): Float? = displays.getOrNull(index)?.let {
        if (it.width > 0u && it.height > 0u) it.width.toFloat() / it.height.toFloat() else null
    }
    // The stream's shape; before its format comes, the screen's own.
    val streamAspect = activeConfig?.takeIf { it.width > 0 && it.height > 0 }
        ?.let { it.width.toFloat() / it.height.toFloat() }
        ?: screenAspect(screenIndex)
        ?: (16f / 9f)
    // A new screen's picture grows from its card's shape to its real one.
    val shownAspect = remember { Animatable(streamAspect) }
    LaunchedEffect(streamAspect, swipe.awaitingFrame, swipe.anchor) {
        if (swipe.awaitingFrame) {
            shownAspect.snapTo(screenAspect(swipe.anchor) ?: streamAspect)
        } else if (swipe.takeBoundsAnimation() && !reducedMotion && abs(shownAspect.value - streamAspect) > 0.001f) {
            shownAspect.animateTo(streamAspect, tween(ScreenSwipeMath.BOUNDS_MS, easing = FastOutSlowInEasing))
        } else {
            shownAspect.snapTo(streamAspect)
        }
    }
    // The picture's shape: the card's while a new screen is on its way.
    val aspect = if (swipe.awaitingFrame) screenAspect(swipe.anchor) ?: streamAspect else shownAspect.value
    val currentAspect by rememberUpdatedState(aspect)

    // Full viewer size (before IME padding) sets stable rail widths; viewportSize is the video box.
    var fullAreaSize by remember { mutableStateOf(IntSize.Zero) }
    var viewportSize by remember { mutableStateOf(IntSize.Zero) }
    // A drag doesn't survive turning the phone; a move jumps to its end.
    LaunchedEffect(viewportSize) { swipe.sizeChanged() }
    val localDensity = LocalDensity.current
    val textureRef = remember { TextureRef() }
    fun pageAspect(index: Int): Float {
        val snap = swipe.snapshot
        return when {
            snap != null && snap.index == index -> snap.aspect
            index == swipe.anchor -> aspect
            else -> screenAspect(index) ?: streamAspect
        }
    }
    fun pageWidth(index: Int): Float = PcMirrorMath.computeVideoViewport(
        viewportSize.width.toFloat(),
        viewportSize.height.toFloat(),
        pageAspect(index),
    ).width
    SideEffect {
        swipe.density = localDensity.density
        swipe.gapPx = with(localDensity) { ScreenSwipeMath.GAP_DP.dp.toPx() }
        swipe.widthPx = pageWidth(swipe.anchor).coerceAtLeast(viewportSize.width / 3f).coerceAtLeast(1f)
        swipe.pageWidth = ::pageWidth
        swipe.onCommit = {
            // A press held on the old screen lets go; the new screen opens whole and centred.
            pressRef.press?.cut()
            zoom = PcZoom()
            lastTouchPos = null
            pointerPos = PointerPos()
        }
        swipe.onCrossed = {
            view.performHapticFeedback(
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE
                } else {
                    HapticFeedbackConstants.CLOCK_TICK
                },
            )
        }
        swipe.snapshotLive = snapshot@{
            val texture = textureRef.view ?: return@snapshot null
            if (!hasRenderedFrame || !texture.isAvailable || texture.width < 2 || texture.height < 2) {
                return@snapshot null
            }
            val bitmap = runCatching { texture.getBitmap(texture.width / 2, texture.height / 2) }.getOrNull()
                ?: return@snapshot null
            PageSnapshot(swipe.anchor, bitmap.asImageBitmap(), aspect, zoom)
        }
    }
    // The first time a PC with several screens shows here, the pill says how to swipe.
    LaunchedEffect(showScreens, hasRenderedFrame) {
        if (showScreens && hasRenderedFrame && !swipe.busy &&
            ScreenSwipeTips.takeSwipeHint(context)
        ) {
            swipe.showHint()
        }
    }
    val railWidth = with(LocalDensity.current) {
        if (fullAreaSize.width <= 0 || fullAreaSize.height <= 0) {
            0.dp
        } else {
            PcMirrorMath.computeVideoViewport(
                fullAreaSize.width.toFloat(),
                fullAreaSize.height.toFloat(),
                aspect,
            ).left.toDp()
        }
    }
    val controlsLayout = if (isFullScreen && controlsEnabled && !captureFailed) {
        PcMirrorMath.fullScreenControlsLayout(railWidth.value)
    } else {
        FullScreenControlsLayout.Overlay
    }
    val useRails = isFullScreen && controlsEnabled && !captureFailed && !controlsHidden && controlsLayout != FullScreenControlsLayout.Overlay
    val compactRail = controlsLayout == FullScreenControlsLayout.IconRails
    val viewportDescription = stringResource(
        if (mouseActive) R.string.pc_mirror_viewport_desc_mouse else R.string.pc_mirror_viewport_desc,
        pcName,
    )
    val appFullScreen = viewOnly != null && watch == null && isFullScreen
    val safeDrawing = WindowInsets.safeDrawing
    val layoutDirection = LocalLayoutDirection.current
    val rightInset = with(LocalDensity.current) { safeDrawing.getRight(this, layoutDirection).toDp() }
    val appRailWidth = PcMirrorMath.appRailWidth(railWidth, rightInset)
    val appHasSideControls = appFullScreen && appRailWidth > 0.dp
    val appVideoPadding = appRailWidth + rightInset
    fun toggleAppZoom() {
        appZoomEnabled = !appZoomEnabled
        if (!appZoomEnabled) zoom = PcZoom()
        bumpOverlay()
    }
    val appZoomLabel = stringResource(R.string.pc_mirror_zoom)
    val fullScreenLabel = stringResource(R.string.pc_mirror_fullscreen)
    val exitFullScreenLabel = stringResource(R.string.pc_mirror_exit_fullscreen)
    val showControlsLabel = stringResource(R.string.pc_mirror_show_controls)
    val hideControlsLabel = stringResource(R.string.pc_mirror_hide_controls)
    val modeLabel = stringResource(
        if (mouseActive) R.string.pc_mirror_mode_mouse else R.string.pc_mirror_mode_touch,
    )
    val modeDescription = stringResource(
        if (mouseActive) R.string.pc_mirror_mode_mouse_desc else R.string.pc_mirror_mode_touch_desc,
    )
    val mouseHintText = stringResource(R.string.pc_mirror_mouse_hint)
    val leftClickLabel = stringResource(R.string.pc_mirror_left_click)
    val rightClickLabel = stringResource(R.string.pc_mirror_right_click)
    val taskViewLabel = stringResource(R.string.pc_mirror_task_view)
    val escLabel = stringResource(R.string.remote_key_esc)
    val escDescription = stringResource(R.string.remote_key_esc_desc)
    val copyLabel = stringResource(R.string.remote_key_copy)
    val pasteLabel = stringResource(R.string.remote_key_paste)
    val undoLabel = stringResource(R.string.remote_key_undo)
    val switchWindowLabel = stringResource(R.string.deck_default_switch_window)
    val keyboardLabel = stringResource(
        if (showKeyboardBar) R.string.pc_mirror_hide_keyboard else R.string.pc_mirror_keyboard,
    )
    val qualityShortLabel = pcMirrorResolutionLabel(resolution)
    val qualityLabel = pcMirrorQualityLabel(resolution, frameRate)
    val qualityA11yLabel = stringResource(R.string.pc_mirror_quality_desc, qualityLabel)
    // The screen on show, or on its way after a swipe.
    val shownScreen = if (showScreens) swipe.anchor.coerceIn(0, displays.size - 1) else screenIndex
    val screenLabel = stringResource(R.string.pc_mirror_screen, shownScreen + 1)
    val screenA11yLabel = stringResource(R.string.pc_mirror_screen_desc, shownScreen + 1, displays.size)
    val canUseVideo = canView && hasRenderedFrame && !captureFailed
    val currentCanZoom by rememberUpdatedState(canUseVideo)
    val canSendInput = controlsEnabled && canUseVideo && !swipe.awaitingFrame && secureScreen == null
    val currentCanSendInput by rememberUpdatedState(canSendInput)
    // Input stopped (a secure screen on the PC, the picture lost, the app in
    // the background): a pen near goes away now, not at its next event,
    // which may never come, so fingers work again and the repeats stop.
    LaunchedEffect(canSendInput) {
        if (!canSendInput) {
            pen.away(SystemClock.uptimeMillis())?.let { core.sendPcMirrorPen(pcId, listOf(it)) }
            penNear = false
            penHovering = false
        }
    }
    // A phone with a stylus says so once the PC shows its screen, so the PC
    // readies its pen tablet before the first stroke.
    LaunchedEffect(attempt, penTaken, canSendInput) {
        if (penTaken && canSendInput && !pen.near && hasStylus()) {
            PcPenPrefs.markStylusSeen(context)
            core.sendPcMirrorPen(pcId, listOf(PenMath.hello(SystemClock.uptimeMillis())))
        }
    }

    val qualityButton = ViewerButton(qualityShortLabel, qualityA11yLabel, onClick = onStreamQuality)
    val buttons = mutableMapOf<ScreenAction, ViewerButton>(
        Builtin.Mode to ViewerButton(
            modeLabel, modeDescription, NectarIcons.forMirrorMode(mouseActive), selected = mouseActive,
            onClick = ::toggleControlMode,
        ),
        Builtin.RightClick to ViewerButton(rightClickLabel, icon = Builtin.RightClick.icon) {
            rightClick(if (isFullScreen) onStatus else null)
        },
        Builtin.TaskView to ViewerButton(taskViewLabel, icon = Builtin.TaskView.icon) {
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("recents"))
        },
        Builtin.Keyboard to ViewerButton(keyboardLabel, icon = NectarIcons.forKeyboard(showKeyboardBar), selected = showKeyboardBar) {
            showKeyboardBar = !showKeyboardBar
        },
        Builtin.Escape to ViewerButton(escLabel, escDescription) { core.remoteKey(pcId, "escape", onStatus = onStatus) },
        Builtin.Copy to ViewerButton(copyLabel, icon = Builtin.Copy.icon) { core.remoteKey(pcId, "copy", onStatus = onStatus) },
        Builtin.Paste to ViewerButton(pasteLabel, icon = Builtin.Paste.icon) { core.remoteKey(pcId, "paste", onStatus = onStatus) },
        Builtin.SwitchWindow to ViewerButton(switchWindowLabel, icon = Builtin.SwitchWindow.icon) {
            core.remoteKey(pcId, "tab", listOf("alt"), onStatus)
        },
        Builtin.Undo to ViewerButton(undoLabel, icon = Builtin.Undo.icon) { core.remoteKey(pcId, "undo", onStatus = onStatus) },
        Builtin.Quality to qualityButton,
    )
    if (mouseActive) buttons[Builtin.LeftClick] = ViewerButton(leftClickLabel, icon = Builtin.LeftClick.icon, onClick = ::leftClick)
    if (showScreens) buttons[Builtin.Monitor] = ViewerButton(screenLabel, screenA11yLabel, Builtin.Monitor.icon, onClick = nextScreen)

    if (showDeckControls && !captureFailed) {
        val resources = LocalResources.current
        val deckTiles = remember(pcInfo.deckLayout) {
            pcInfo.deckLayout?.pages.orEmpty().flatMap { it.tiles }.associateBy { it.id }
        }
        val canPress: (DeckTile) -> Boolean = { tile ->
            currentCanSendInput && session != null && viewingSession === session &&
                core.state.value.device(pcId)?.takeIf { it.online }?.deckLayout?.pages?.any { tile in it.tiles } == true
        }
        val pressDeck = rememberDeckTilePress(pcId, pcName, attempt, canPress) { tile ->
            swipeScope.launch {
                if (!canPress(tile)) return@launch
                val message = when (core.deckPress(pcId, tile.id)) {
                    Core.DeckPressResult.Ok, Core.DeckPressResult.Failed -> null
                    Core.DeckPressResult.NotFound -> resources.getString(R.string.screen_controls_missing_tile)
                    Core.DeckPressResult.Offline -> resources.getString(R.string.remote_offline_text, pcName)
                    Core.DeckPressResult.Denied -> {
                        val access = core.remoteCheck(pcId)
                        onStatus(access)
                        val text = when (access) {
                            Core.RemoteAccess.Allowed -> R.string.deck_commands_denied_title
                            Core.RemoteAccess.Denied -> R.string.remote_denied_title
                            Core.RemoteAccess.Offline -> R.string.remote_offline_text
                            Core.RemoteAccess.Unsupported -> R.string.remote_unsupported_text
                        }
                        resources.getString(text, pcName)
                    }
                }
                if (message != null) Toast.makeText(context, message, Toast.LENGTH_SHORT).show()
            }
        }
        val state = pcInfo.deckState
        for (ref in activeActions.filterIsInstance<ScreenAction.Deck>()) {
            val tile = deckTiles[ref.id]?.takeUnless { isNumberedDeckTileId(it.id) } ?: continue
            key(ref) {
                val label = deckTileLabel(tile)
                val badge = state?.let { liveBadgeText(tile, it) }
                buttons[ref] = ViewerButton(
                    label = label,
                    description = if (badge == null) label else stringResource(R.string.deck_tile_with_badge, label, badge),
                    icon = deckTileIcon(tile, state),
                    selected = state != null && isLiveHighlighted(tile, state),
                    enabled = canSendInput,
                ) { pressDeck(tile) }
            }
        }
    }

    val customFullscreen = screenControls.fullscreen != ScreenControls.Default.fullscreen
    val normalActions = screenControls.normal.actions.filter { it in buttons }
    val leftActions = screenControls.fullscreen.leftActions.filter { it in buttons }
    val rightActions = screenControls.fullscreen.rightActions.filter { it in buttons }
    val (startActions, endActions) = if (customFullscreen && layoutDirection == LayoutDirection.Rtl) {
        rightActions to leftActions
    } else {
        leftActions to rightActions
    }
    val overlayActions = (if (customFullscreen) activeActions else ScreenControls.defaultOverlay).filter { it in buttons }
    val showOverlayControls = isFullScreen && controlsEnabled && !captureFailed && !controlsHidden && !useRails && overlayActions.isNotEmpty()
    val hideSoundRow = normalActions.isEmpty() && !screenControls.normal.touchpadVisible
    val hiddenActions = if (controlsEnabled && !captureFailed) {
        val defaults = if (isFullScreen) ScreenControls.defaultOverlay else ScreenControls.Default.normal.actions
        val hidden = defaults.filterNot { it in activeActions }.mapNotNull { buttons[it] }
        if (!isFullScreen && hideSoundRow && soundOffered) {
            hidden + ViewerButton(stringResource(R.string.pc_mirror_sound_on_phone), selected = soundOn) { setSoundOn(!soundOn) }
        } else {
            hidden
        }
    } else {
        emptyList()
    }

    // Unified Box -> Row -> Column so AndroidView(TextureView) stays in the exact same
    // composition slot across portrait, overlay full-screen, and rail full-screen transitions,
    // while keeping full-screen side rails at full height beside the video and keys row.
    val railTiles = maxOf(startActions.size, endActions.size + if (customFullscreen) 0 else 2)
    // Outside full screen the card takes the picture's own shape, so no black bars show
    // above and below it, and the viewer is only as tall as its content: what's left over
    // goes to whatever sits under it (the touchpad). A failed capture keeps the room its
    // message and buttons need.
    val hugPicture = !isFullScreen && !captureFailed
    Box(
        modifier = modifier
            .then(if (inlineWindow || hugPicture) Modifier.fillMaxWidth() else Modifier.fillMaxSize())
            .then(if (isFullScreen) Modifier.background(Color.Black) else Modifier)
            .onSizeChanged { fullAreaSize = it }
            .then(if (isFullScreen) Modifier.imePadding() else Modifier),
    ) {
        Row(modifier = if (inlineWindow || hugPicture) Modifier.fillMaxWidth() else Modifier.fillMaxSize()) {
            if (useRails && startActions.isNotEmpty()) {
                FullScreenRail(width = railWidth, tiles = railTiles, modifier = Modifier.palmGuard(pen) { currentPenTaken }) { h ->
                    for (id in startActions) key(id) {
                        RailButton(buttons.getValue(id), h, iconOnly = compactRail)
                    }
                }
            }

            Column(
                modifier = Modifier
                    .weight(1f)
                    .then(if (inlineWindow || hugPicture) Modifier else Modifier.fillMaxHeight())
                    .then(if (appHasSideControls) Modifier.padding(horizontal = appVideoPadding) else Modifier),
                verticalArrangement = Arrangement.spacedBy(if (isFullScreen) 0.dp else 10.dp),
            ) {
                // Video viewport container: rounded card in portrait, edge-to-edge black canvas in full screen.
                val outerShape = if (isFullScreen) RoundedCornerShape(0.dp) else RoundedCornerShape(18.dp)

                Box(
                    modifier = Modifier
                        .then(
                            if (hugPicture) {
                                // As wide as the column when the picture's height fits, else as
                                // tall as the room and narrower (a portrait monitor), centred.
                                Modifier
                                    .weight(1f, fill = false)
                                    .fitPicture(aspect)
                                    .align(Alignment.CenterHorizontally)
                            } else {
                                Modifier.fillMaxWidth().weight(1f)
                            },
                        )
                        .clip(outerShape)
                        .background(Color.Black)
                        .onSizeChanged { viewportSize = it },
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .semantics { contentDescription = viewportDescription }
                            .pointerInput(appFullScreen, appHasSideControls) {
                                if (appFullScreen && !appHasSideControls) {
                                    detectTapGestures { bumpOverlay() }
                                }
                            }
                            .then(if (penTaken) Modifier.pointerHoverIcon(HIDDEN_PEN_POINTER) else Modifier)
                            .pointerInput(pcId, penTaken) {
                                if (!penTaken) return@pointerInput
                                penInput(
                                    pen = pen,
                                    aspect = { currentAspect },
                                    zoom = { zoom },
                                    canSend = { currentCanSendInput },
                                    adjust = { PenMath.withPrefs(it, currentStylusPrefs) },
                                    send = { core.sendPcMirrorPen(pcId, it) },
                                    onNear = { penNear = it },
                                    onSample = { sample ->
                                        if (sample != null) penMark = sample
                                        penHovering = sample?.contact == PenContact.HOVER
                                    },
                                )
                            }
                            .pointerInput(pcId, attempt, viewOnly, watch, mouseActive, mouseSensitivity, appZoomEnabled) {
                                if (viewOnly != null) {
                                    if (appZoomEnabled) {
                                        detectTransformGestures { centroid, pan, factor, _ ->
                                            if (currentCanZoom) {
                                                val viewport = PcMirrorMath.computeVideoViewport(
                                                    size.width.toFloat(), size.height.toFloat(), currentAspect,
                                                )
                                                zoom = PcMirrorMath.pinch(
                                                    zoom, viewport, centroid.x, centroid.y, factor, pan.x, pan.y,
                                                )
                                            }
                                        }
                                    }
                                    return@pointerInput
                                }
                                if (watch != null) {
                                    // Watching: nothing goes to the PC.
                                    detectTapGestures(onTap = { onTap() })
                                    return@pointerInput
                                }
                                if (mouseActive) {
                                    mouseGestures(
                                        pcId = pcId,
                                        core = core,
                                        sensitivity = mouseSensitivity,
                                        aspect = { currentAspect },
                                        getZoom = { zoom },
                                        setZoom = { zoom = it },
                                        getPointer = { pointerPos },
                                        setPointer = { pointerPos = it },
                                        onHoldingChange = { mouseHolding = it },
                                        onHoldHaptic = {
                                            view.performHapticFeedback(
                                                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                                                    HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE
                                                } else {
                                                    HapticFeedbackConstants.CLOCK_TICK
                                                },
                                            )
                                        },
                                        onDismissHint = { showMouseHint = false },
                                        onStatus = onStatus,
                                        inputBlocked = { !currentCanSendInput },
                                        swipe = swipe,
                                        pressRef = pressRef,
                                        pen = pen,
                                        penTaken = { currentPenTaken },
                                        penSession = { currentPenTaken && penInUse },
                                    )
                                    return@pointerInput
                                }
                                val tapSlop = viewConfiguration.touchSlop
                                val scrollStepPx = 16.dp.toPx().coerceAtLeast(1f)
                                val tapTimeoutMs = 280L
                                val doubleTapWindowMs = 300L
                                var lastTapUpTimeMs = 0L
                                var lastTapPos = Offset.Zero

                                awaitEachGesture {
                                    val cw = size.width.toFloat().coerceAtLeast(1f)
                                    val ch = size.height.toFloat().coerceAtLeast(1f)
                                    val viewport = PcMirrorMath.computeVideoViewport(cw, ch, currentAspect)

                                    // The PC's point under a finger, through the zoom.
                                    fun pcPoint(at: Offset): Pair<Float, Float>? {
                                        val (x, y) = PcMirrorMath.unzoom(at.x, at.y, viewport, zoom)
                                        return PcMirrorMath.mapTouchToNormalized(x, y, viewport, clampOutside = true)
                                    }

                                    val first = awaitFirstDown(requireUnconsumed = false)
                                    if (pen.ownsTouch(first, currentPenTaken, SystemClock.uptimeMillis())) {
                                        return@awaitEachGesture
                                    }
                                    val downTime = System.currentTimeMillis()
                                    val downPos = first.position
                                    // A touch on the black bars beside the picture doesn't click its edge.
                                    val initialMapped = if (currentCanSendInput && viewport.contains(downPos.x, downPos.y)) {
                                        pcPoint(downPos)
                                    } else null
                                    val touchStartedInVideo = initialMapped != null
                                    var lastX = initialMapped?.first ?: 0.5f
                                    var lastY = initialMapped?.second ?: 0.5f
                                    if (touchStartedInVideo) {
                                        lastTouchPos = PointerPos(lastX, lastY)
                                    }
                                    var twoFingerGesture = false
                                    var didTwoFingerScroll = false
                                    var didPinch = false
                                    var maxPointers = 1
                                    var totalMoved = 0f
                                    var scrollAccumX = 0f
                                    var scrollAccumY = 0f
                                    // Two fingers: undecided until they spread or close (zoom) or
                                    // move together (scroll) past the touch slop.
                                    var twoFingerKind = TwoFingerKind.Undecided
                                    val twoFingerStart = TwoFingerStart()
                                    // Three fingers landing together: sideways switches the PC's
                                    // screen, anything else does nothing on the PC.
                                    var threeFinger: ThreeFingerKind? = null
                                    var thirdFingerLate = false
                                    var oneFingerDrag = false
                                    var penTookOver = false
                                    var swipeMoved = Offset.Zero
                                    var swipeBegun = false
                                    val swipeVelocity = VelocityTracker()

                                    // The press waits a moment, so a second finger landing to zoom or
                                    // scroll never clicks the PC first. Moving or holding sends it.
                                    // While a switch waits for the new screen, nothing goes to the PC.
                                    val press = PcPress(
                                        switching = { !currentCanSendInput },
                                        onDown = {
                                            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, lastX, lastY))
                                        },
                                        onUp = {
                                            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, lastX, lastY))
                                        },
                                    )
                                    pressRef.press = press
                                    fun sendDown() {
                                        if (touchStartedInVideo) press.press()
                                    }

                                    try {
                                        while (true) {
                                            val holding = touchStartedInVideo && !press.down && !twoFingerGesture && press.live()
                                            val event = if (holding) {
                                                val waited = System.currentTimeMillis() - downTime
                                                withTimeoutOrNull((PRESS_HOLD_MS - waited).coerceAtLeast(1L)) { awaitPointerEvent() }
                                            } else {
                                                awaitPointerEvent()
                                            }
                                            if (event == null) {
                                                sendDown()
                                                continue
                                            }
                                            if (pen.blocksFingers(SystemClock.uptimeMillis())) {
                                                // The pen came near: this touch was the palm under it.
                                                penTookOver = true
                                                break
                                            }
                                            val changes = event.changes
                                            var pressedCount = 0
                                            var primaryChange: PointerInputChange? = null
                                            for (i in 0 until changes.size) {
                                                val c = changes[i]
                                                if (c.pressed) {
                                                    if (primaryChange == null) primaryChange = c
                                                    pressedCount++
                                                }
                                            }
                                            if (pressedCount > maxPointers) {
                                                maxPointers = pressedCount
                                            }
                                            if (threeFinger == null && !thirdFingerLate && pressedCount >= 3) {
                                                val sinceFirst = changes[0].uptimeMillis - first.uptimeMillis
                                                val counts = ScreenSwipeMath.thirdFingerCounts(
                                                    elapsedMs = sinceFirst,
                                                    twoFingerUndecided = twoFingerKind == TwoFingerKind.Undecided,
                                                    dragStarted = oneFingerDrag,
                                                )
                                                if (counts) {
                                                    threeFinger = ThreeFingerKind.Undecided
                                                    if (!twoFingerGesture) {
                                                        twoFingerGesture = true
                                                        // A press held on the PC lets go first.
                                                        press.release()
                                                    }
                                                } else {
                                                    thirdFingerLate = true
                                                }
                                            }
                                            if (threeFinger != null) {
                                                // Nothing goes to the PC. Sideways moves the pages when
                                                // the PC has another screen to show.
                                                if (pressedCount == 0) {
                                                    if (swipeBegun) swipe.end(swipeVelocity.calculateVelocity().x)
                                                    break
                                                }
                                                val step = event.sharedMove()
                                                swipeMoved += step
                                                swipeVelocity.addPosition(changes[0].uptimeMillis, swipeMoved)
                                                if (threeFinger == ThreeFingerKind.Undecided) {
                                                    threeFinger = ScreenSwipeMath.lock(swipeMoved.x, swipeMoved.y, tapSlop)
                                                    if (threeFinger == ThreeFingerKind.Sideways) {
                                                        swipeBegun = swipe.begin()
                                                        // The pages catch up with the fingers.
                                                        if (swipeBegun) swipe.drag(swipeMoved.x)
                                                    }
                                                } else if (swipeBegun) {
                                                    swipe.drag(step.x)
                                                }
                                                for (i in 0 until changes.size) {
                                                    changes[i].consume()
                                                }
                                                continue
                                            }
                                            if (pressedCount == 0 || primaryChange == null) {
                                                if (!twoFingerGesture) {
                                                    sendDown()
                                                    press.release()
                                                }
                                                break
                                            }
                                            if (pressedCount >= 2) {
                                                if (!twoFingerGesture) {
                                                    twoFingerGesture = true
                                                    // Only a press already sent (a drag) needs letting go.
                                                    press.release()
                                                }
                                                if (twoFingerKind == TwoFingerKind.Undecided) {
                                                    val spread = event.calculateCentroidSize()
                                                    val centroid = event.calculateCentroid()
                                                    // Drawing zoomed in, two fingers move the view, not the canvas.
                                                    twoFingerKind = twoFingerStart.kind(
                                                        steadyFingers = event.steadyFingers(),
                                                        spread = spread,
                                                        centroidX = centroid.x,
                                                        centroidY = centroid.y,
                                                        slop = tapSlop,
                                                        viewOnly = zoom.zoomed && currentPenTaken && penInUse,
                                                    )
                                                }
                                                when (twoFingerKind) {
                                                    TwoFingerKind.Zoom -> {
                                                        val centroid = event.calculateCentroid()
                                                        val pan = event.calculatePan()
                                                        // The new screen opens whole, not zoomed behind its card.
                                                        if (centroid.isSpecified && !swipe.awaitingFrame) {
                                                            didPinch = true
                                                            zoom = PcMirrorMath.pinch(
                                                                zoom = zoom,
                                                                viewport = viewport,
                                                                focusX = centroid.x - pan.x,
                                                                focusY = centroid.y - pan.y,
                                                                factor = event.calculateZoom(),
                                                                panX = pan.x,
                                                                panY = pan.y,
                                                            )
                                                        }
                                                    }
                                                    TwoFingerKind.Scroll -> {
                                                        val prev = primaryChange.previousPosition
                                                        val cur = primaryChange.position
                                                        val d = primaryChange.positionChange()
                                                        totalMoved += hypot(d.x, d.y)
                                                        scrollAccumY += (prev.y - cur.y) / scrollStepPx
                                                        scrollAccumX += (cur.x - prev.x) / scrollStepPx
                                                        if (abs(scrollAccumX) > 0.05f || abs(scrollAccumY) > 0.05f) {
                                                            didTwoFingerScroll = true
                                                            val sendDx = scrollAccumX.coerceIn(-10f, 10f)
                                                            val sendDy = scrollAccumY.coerceIn(-10f, 10f)
                                                            scrollAccumX = 0f
                                                            scrollAccumY = 0f
                                                            if (press.live()) {
                                                                core.sendPcMirrorInput(
                                                                    pcId,
                                                                    MirrorInputEvent.Scroll(lastX, lastY, sendDx, sendDy),
                                                                )
                                                            }
                                                        }
                                                    }
                                                    TwoFingerKind.Undecided -> Unit
                                                }
                                                for (i in 0 until changes.size) {
                                                    changes[i].consume()
                                                }
                                            } else if (!twoFingerGesture && touchStartedInVideo) {
                                                val cur = primaryChange.position
                                                val d = primaryChange.positionChange()
                                                totalMoved += hypot(d.x, d.y)
                                                // A drag starts where the finger went down.
                                                if (totalMoved > tapSlop) {
                                                    sendDown()
                                                    oneFingerDrag = true
                                                }
                                                val mapped = if (press.held && press.live()) pcPoint(cur) else null
                                                if (mapped != null) {
                                                    val (nx, ny) = mapped
                                                    if (abs(nx - lastX) > 0.002f || abs(ny - lastY) > 0.002f) {
                                                        lastX = nx
                                                        lastY = ny
                                                        lastTouchPos = PointerPos(lastX, lastY)
                                                        core.sendPcMirrorInput(
                                                            pcId,
                                                            MirrorInputEvent.Touch(TouchPhase.MOVE, lastX, lastY),
                                                        )
                                                    }
                                                }
                                                for (i in 0 until changes.size) {
                                                    changes[i].consume()
                                                }
                                            }
                                        }
                                    } finally {
                                        // The gesture stopped short (the view went, or its mode changed).
                                        press.release()
                                        if (swipeBegun) swipe.abandon()
                                        if (pressRef.press === press) pressRef.press = null
                                    }
                                    if (penTookOver) return@awaitEachGesture

                                    val upTime = System.currentTimeMillis()
                                    val elapsed = upTime - downTime
                                    if (twoFingerGesture && maxPointers == 2 && !didTwoFingerScroll && !didPinch &&
                                        elapsed <= tapTimeoutMs && touchStartedInVideo
                                    ) {
                                        // A quick tap with two fingers, not three, right-clicks where it lands.
                                        if (press.live()) {
                                            core.sendPcMirrorInput(
                                                pcId,
                                                MirrorInputEvent.Touch(TouchPhase.MOVE, lastX, lastY),
                                            )
                                            core.remoteButton(pcId, "right", "click")
                                        }
                                        lastTapUpTimeMs = 0L
                                    } else if (maxPointers == 1 && elapsed <= tapTimeoutMs && totalMoved <= tapSlop * 1.5f) {
                                        val isDoubleTap =
                                            (upTime - lastTapUpTimeMs) <= doubleTapWindowMs &&
                                                hypot(downPos.x - lastTapPos.x, downPos.y - lastTapPos.y) <= tapSlop * 3f
                                        if (isDoubleTap && zoom.zoomed) {
                                            // Zoomed in, a double tap shows the whole screen again.
                                            lastTapUpTimeMs = 0L
                                            zoom = PcZoom()
                                        } else if (isDoubleTap && !currentIsFullScreen) {
                                            lastTapUpTimeMs = 0L
                                            enterFullScreen(fromButton = true)
                                        } else {
                                            lastTapUpTimeMs = upTime
                                            lastTapPos = downPos
                                        }
                                    } else {
                                        lastTapUpTimeMs = 0L
                                    }
                                }
                            },
                    ) {
                val pageCorner = if (isFullScreen) 0.dp else 12.dp
                val snap = swipe.snapshot
                val anchorScreen = displays.getOrNull(swipe.anchor)
                // A screen on its way shows its card, which stays under its picture as it fades in.
                if (anchorScreen != null && (swipe.awaitingFrame || swipe.fade.value < 1f)) {
                    ScreenCard(
                        number = swipe.anchor + 1,
                        width = anchorScreen.width.toInt(),
                        height = anchorScreen.height.toInt(),
                        ring = swipe.ring,
                        modifier = Modifier.swipePage(swipe, neighbourPage = false, aspect = { aspect }, baseCorner = pageCorner),
                    )
                }
                // Single persistent TextureView positioned to the exact fitted video rectangle.
                // While a swipe moves it, a still of it moves instead, and it stays hidden
                // until a new screen's first frame, rather than show the old one stretched.
                Box(
                    modifier = Modifier
                        .swipePage(
                            swipe,
                            neighbourPage = false,
                            aspect = { aspect },
                            baseCorner = pageCorner,
                            alpha = { if (swipe.liveShowing) swipe.fade.value else 0f },
                        )
                        // Zoomed, inside the picture's own frame: the bars beside it stay put.
                        .graphicsLayer {
                            alpha = if (hasRenderedFrame && !captureFailed) 1f else 0f
                            transformOrigin = TransformOrigin(0f, 0f)
                            scaleX = zoom.scale
                            scaleY = zoom.scale
                            translationX = zoom.x * size.width
                            translationY = zoom.y * size.height
                        },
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
                                        surface = activeTarget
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
                                        if (surface === old) surface = null
                                        // TextureView must leave the texture to the last decoder.
                                        old.retire { st.release() }
                                        return false
                                    }

                                    override fun onSurfaceTextureUpdated(st: SurfaceTexture) = Unit
                                }
                            }
                        },
                        onRelease = { if (textureRef.view === it) textureRef.view = null },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                if (snap != null && snap.index == swipe.anchor) {
                    SnapshotPage(
                        snap,
                        Modifier.swipePage(swipe, neighbourPage = false, aspect = { snap.aspect }, baseCorner = pageCorner),
                    )
                }
                // The screen beside it. With animations off, nothing slides in.
                val neighbour = swipe.neighbour
                if (neighbour != null && !reducedMotion) {
                    val neighbourModifier = Modifier.swipePage(
                        swipe,
                        neighbourPage = true,
                        aspect = { pageAspect(neighbour) },
                        baseCorner = pageCorner,
                    )
                    val neighbourScreen = displays.getOrNull(neighbour)
                    if (snap != null && snap.index == neighbour) {
                        SnapshotPage(snap, neighbourModifier)
                    } else if (neighbourScreen != null) {
                        ScreenCard(
                            number = neighbour + 1,
                            width = neighbourScreen.width.toInt(),
                            height = neighbourScreen.height.toInt(),
                            ring = false,
                            modifier = neighbourModifier,
                        )
                    }
                }

                // A switch keeps its own card up instead.
                if ((!hasRenderedFrame && !swipe.awaitingFrame) || captureFailed || secureScreen != null) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                        modifier = Modifier
                            .align(Alignment.Center)
                            .widthIn(max = 360.dp)
                            .padding(horizontal = 16.dp)
                            .background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(16.dp))
                            .padding(horizontal = 20.dp, vertical = 16.dp),
                    ) {
                        if (captureFailed) {
                            Text(
                                text = stringResource(
                                    if (chooseAfterFailure != null) R.string.pc_mirror_source_unavailable
                                    else R.string.pc_mirror_capture_failed,
                                ),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                            if (chooseAfterFailure != null) {
                                TextButton(onClick = {
                                    if (isFullScreen) exitFullScreen(fromManualCollapse = true)
                                    chooseAfterFailure()
                                }) {
                                    Text(stringResource(R.string.pc_mirror_choose_source))
                                }
                            } else {
                                TextButton(onClick = { requestTick++ }) {
                                    Text(stringResource(R.string.action_try_again))
                                }
                            }
                        } else if (secureScreen != null) {
                            Text(
                                text = stringResource(
                                    if (secureScreen.locked) R.string.pc_mirror_pc_locked
                                    else R.string.pc_mirror_secure_screen,
                                ),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurface,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                            )
                        } else {
                            CircularProgressIndicator(
                                modifier = Modifier.size(28.dp),
                                strokeWidth = 2.5.dp,
                            )
                            Text(
                                text = stringResource(R.string.pc_mirror_connecting, pcName),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                        }
                    }
                }

                        // Mouse mode pointer ring: marks where the next click lands, independent of stream lag.
                        if (mouseActive && hasRenderedFrame && !swipe.awaitingFrame && !swipe.dragging) {
                            Canvas(modifier = Modifier.fillMaxSize()) {
                                val vp = PcMirrorMath.computeVideoViewport(size.width, size.height, aspect)
                                val (cx, cy) = MouseModeMath.pointerInContainer(pointerPos, vp, zoom)
                                val center = Offset(cx, cy)
                                val radius = 12.dp.toPx()
                                if (mouseHolding) {
                                    drawCircle(
                                        color = Color.White.copy(alpha = 0.22f),
                                        radius = radius,
                                        center = center,
                                    )
                                }
                                drawCircle(
                                    color = Color.Black.copy(alpha = 0.72f),
                                    radius = radius,
                                    center = center,
                                    style = Stroke(width = 4.dp.toPx()),
                                )
                                drawCircle(
                                    color = Color.White,
                                    radius = radius,
                                    center = center,
                                    style = Stroke(width = 2.dp.toPx()),
                                )
                            }
                        }

                        // The pen's hover ring: where the tip lands, before the PC's
                        // cursor comes back in the video. Gone while it touches.
                        if (penTaken) {
                            val ringShown = penHovering && hasRenderedFrame && !swipe.awaitingFrame && !swipe.dragging
                            val ringAlpha by animateFloatAsState(
                                targetValue = if (ringShown) 1f else 0f,
                                // It shows at once, and fades as the tip touches or the pen goes.
                                animationSpec = tween(if (ringShown || reducedMotion) 0 else PenMath.RING_FADE_MS),
                                label = "penRing",
                            )
                            Canvas(modifier = Modifier.fillMaxSize()) {
                                val mark = penMark ?: return@Canvas
                                val vp = PcMirrorMath.computeVideoViewport(size.width, size.height, aspect)
                                val (cx, cy) = MouseModeMath.pointerInContainer(PointerPos(mark.x, mark.y), vp, zoom)
                                drawPenRing(Offset(cx, cy), eraser = mark.tool == PenTool.ERASER, alpha = ringAlpha)
                            }
                        }

                        // Which screen shows, at the top of the picture.
                        val pillTopExtra = if (showOverlayControls && overlayVisible) 58.dp else 10.dp
                        ScreenPill(
                            visible = swipe.pill && showScreens,
                            screens = displays.mapIndexed { i, screen ->
                                PillScreen(
                                    widthDp = ScreenSwipeMath.shapeWidthDp(screen.width.toInt(), screen.height.toInt()),
                                    current = i == swipe.anchor,
                                    target = swipe.crossed && i == swipe.neighbour,
                                )
                            },
                            current = shownScreen,
                            hint = swipe.hint,
                            crossings = swipe.crossings,
                            reduced = reducedMotion,
                            modifier = Modifier.layout { measurable, constraints ->
                                val placeable = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
                                val vp = PcMirrorMath.computeVideoViewport(
                                    constraints.maxWidth.toFloat(),
                                    constraints.maxHeight.toFloat(),
                                    aspect,
                                )
                                layout(constraints.maxWidth, constraints.maxHeight) {
                                    placeable.place(
                                        (constraints.maxWidth - placeable.width) / 2,
                                        (vp.top + pillTopExtra.toPx()).roundToInt(),
                                    )
                                }
                            },
                        )
                    }

                    // One-time hint the first time the user enters Mouse mode.
                    if (mouseActive) {
                        androidx.compose.animation.AnimatedVisibility(
                            visible = showMouseHint,
                            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
                            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .padding(horizontal = 20.dp, vertical = 14.dp),
                        ) {
                            Text(
                                text = mouseHintText,
                                style = MaterialTheme.typography.labelMedium,
                                color = Color.White,
                                textAlign = TextAlign.Center,
                                modifier = Modifier
                                    .background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(16.dp))
                                    .padding(horizontal = 14.dp, vertical = 8.dp)
                                    .semantics { liveRegion = LiveRegionMode.Polite },
                            )
                        }
                    }

                    // Keep the full-screen exit and hidden actions reachable even with empty panels.
                    val cornerInsets = if (isFullScreen) {
                        Modifier.windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.End))
                    } else {
                        Modifier
                    }
                    val showCornerControls = if (isFullScreen) customFullscreen && !controlsHidden else !captureFailed
                    if (controlsEnabled && showCornerControls) {
                        Row(
                            modifier = Modifier.align(if (isFullScreen) Alignment.TopEnd else Alignment.BottomEnd)
                                .then(cornerInsets).padding(10.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            if (hiddenActions.isNotEmpty()) HiddenScreenControls(hiddenActions)
                            if (isFullScreen) {
                                IconButton(
                                    onClick = {
                                        controlsHidden = true
                                        autoHiddenControls = false
                                    },
                                    colors = IconButtonDefaults.iconButtonColors(
                                        containerColor = Color.Black.copy(alpha = 0.58f),
                                        contentColor = Color.White,
                                    ),
                                    modifier = Modifier.size(38.dp).semantics {
                                        contentDescription = hideControlsLabel
                                    },
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.VisibilityOff),
                                        contentDescription = null,
                                        tint = Color.White,
                                        modifier = Modifier.size(NectarIconSize.Md),
                                    )
                                }
                            }
                            IconButton(
                                onClick = {
                                    if (isFullScreen) exitFullScreen(fromManualCollapse = true)
                                    else enterFullScreen(fromButton = true)
                                },
                                colors = IconButtonDefaults.iconButtonColors(
                                    containerColor = Color.Black.copy(alpha = 0.58f),
                                    contentColor = Color.White,
                                ),
                                modifier = Modifier.size(38.dp).semantics {
                                    contentDescription = if (isFullScreen) exitFullScreenLabel else fullScreenLabel
                                },
                            ) {
                                ExpandCollapseIcon(isFullScreen)
                            }
                        }
                    }

                    // Faint top-edge handle when full-screen controls were hidden for immersion (#1308).
                    if (isFullScreen && controlsEnabled && !captureFailed && controlsHidden) {
                        OverlayHandle(
                            description = showControlsLabel,
                            onClick = {
                                controlsHidden = false
                                autoHiddenControls = false
                                revealedControlsAtMs = SystemClock.uptimeMillis()
                                bumpOverlay()
                            },
                            modifier = Modifier.align(Alignment.TopCenter).palmGuard(pen) { currentPenTaken },
                        )
                    }

                    // Slim overlay row in full screen when margins are too narrow for rails.
                    // Both the handle and the row live at the top edge so they never cover the PC taskbar.
                    if (showOverlayControls) {
                        if (!overlayVisible && !touchExplorationEnabled) {
                            OverlayHandle(
                                description = showControlsLabel,
                                onClick = { bumpOverlay() },
                                modifier = Modifier.align(Alignment.TopCenter).palmGuard(pen) { currentPenTaken },
                            )
                        }
                        // Leave room for the fixed corner buttons on a customized screen.
                        val endPadding = when {
                            !customFullscreen -> 16.dp
                            hiddenActions.isEmpty() -> 54.dp
                            else -> 96.dp
                        }
                        androidx.compose.animation.AnimatedVisibility(
                            visible = overlayVisible,
                            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
                            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .then(if (customFullscreen) cornerInsets else Modifier)
                                .padding(start = 16.dp, end = endPadding, top = 10.dp, bottom = 10.dp),
                        ) {
                            Surface(
                                shape = RoundedCornerShape(24.dp),
                                color = Color(0xCC14161B),
                                contentColor = Color.White,
                                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.16f)),
                            ) {
                                Row(
                                    modifier = Modifier
                                        .horizontalScroll(rememberScrollState())
                                        .padding(horizontal = 10.dp, vertical = 4.dp),
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    for (id in overlayActions) key(id) {
                                        val button = buttons.getValue(id)
                                        OverlayKey(button, showIcon = id is ScreenAction.Deck) {
                                            bumpOverlay()
                                            button.onClick()
                                        }
                                    }
                                    if (!customFullscreen) {
                                        IconButton(
                                            onClick = {
                                                controlsHidden = true
                                                autoHiddenControls = false
                                                overlayVisible = false
                                            },
                                            colors = IconButtonDefaults.iconButtonColors(
                                                containerColor = Color.White.copy(alpha = 0.12f),
                                                contentColor = Color.White,
                                            ),
                                            modifier = Modifier
                                                .size(34.dp)
                                                .semantics { contentDescription = hideControlsLabel },
                                        ) {
                                            Icon(
                                                painter = painterResource(NectarIcons.VisibilityOff),
                                                contentDescription = null,
                                                tint = Color.White,
                                                modifier = Modifier.size(NectarIconSize.Sm),
                                            )
                                        }
                                        IconButton(
                                            onClick = { exitFullScreen(fromManualCollapse = true) },
                                            colors = IconButtonDefaults.iconButtonColors(
                                                containerColor = Color.White.copy(alpha = 0.12f),
                                                contentColor = Color.White,
                                            ),
                                            modifier = Modifier
                                                .size(34.dp)
                                                .semantics { contentDescription = exitFullScreenLabel },
                                        ) {
                                            ExpandCollapseIcon(isFullScreen = true)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Keyboard input bar: sits below the weight(1f) video container inside the center
                // column so side rails stay full height and opening the IME never covers the picture.
                if (controlsEnabled && !captureFailed && showKeyboardBar) {
                    val typePlaceholder = stringResource(R.string.remote_type_placeholder, pcName)
                    val enterLabel = stringResource(R.string.pc_mirror_enter)
                    val backspaceLabel = stringResource(R.string.pc_mirror_backspace)

                    // Every letter reaches the PC as it's typed. The field keeps what was
                    // typed so the keyboard can autocorrect; a correction goes over as
                    // Backspaces and the new word.
                    fun type(next: TextFieldValue) {
                        if (!canSendInput) return
                        val diff = typingDiff(typed.text, next.text)
                        repeat(diff.backspaces) { core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("backspace")) }
                        if (diff.added.isNotEmpty()) core.sendPcMirrorInput(pcId, MirrorInputEvent.Text(diff.added))
                        typed = next
                    }

                    fun pressEnter() {
                        if (!canSendInput) return
                        core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("enter"))
                        typed = TextFieldValue("")
                    }

                    fun pressBackspace() {
                        if (!canSendInput) return
                        val text = typed.text
                        if (text.isEmpty()) {
                            core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("backspace"))
                        } else {
                            // The last character goes from the field and the PC alike.
                            val kept = text.substring(0, text.offsetByCodePoints(text.length, -1))
                            type(TextFieldValue(kept, TextRange(kept.length)))
                        }
                    }

                    if (isFullScreen) {
                        // Compact full-screen keys row: 44 dp single-line field and 40 dp visual
                        // Enter/Backspace icons inside 48 dp touch targets.
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(Color(0xFF101216))
                                .padding(horizontal = 8.dp, vertical = 4.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            BasicTextField(
                                value = typed,
                                onValueChange = { type(it) },
                                singleLine = true,
                                textStyle = MaterialTheme.typography.bodyMedium.copy(color = Color.White),
                                cursorBrush = SolidColor(Color.White),
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                                keyboardActions = KeyboardActions(onSend = { pressEnter() }),
                                modifier = Modifier
                                    .weight(1f)
                                    .height(44.dp)
                                    .focusRequester(keyboardFocusRequester)
                                    .semantics { contentDescription = typePlaceholder },
                                decorationBox = { innerTextField ->
                                    Box(
                                        contentAlignment = Alignment.CenterStart,
                                        modifier = Modifier
                                            .fillMaxSize()
                                            .background(Color.White.copy(alpha = 0.08f), RoundedCornerShape(10.dp))
                                            .border(1.dp, Color.White.copy(alpha = 0.30f), RoundedCornerShape(10.dp))
                                            .padding(horizontal = 12.dp),
                                    ) {
                                        if (typed.text.isEmpty()) {
                                            Text(
                                                text = typePlaceholder,
                                                style = MaterialTheme.typography.bodyMedium,
                                                color = Color.White.copy(alpha = 0.55f),
                                                maxLines = 1,
                                            )
                                        }
                                        innerTextField()
                                    }
                                },
                            )
                            IconButton(
                                onClick = { pressEnter() },
                                modifier = Modifier
                                    .size(48.dp)
                                    .semantics { contentDescription = enterLabel },
                            ) {
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .size(40.dp)
                                        .background(
                                            MaterialTheme.colorScheme.secondaryContainer,
                                            RoundedCornerShape(10.dp),
                                        ),
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.KeyboardReturn),
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.onSecondaryContainer,
                                        modifier = Modifier.size(NectarIconSize.Md),
                                    )
                                }
                            }
                            IconButton(
                                onClick = { pressBackspace() },
                                modifier = Modifier
                                    .size(48.dp)
                                    .semantics { contentDescription = backspaceLabel },
                            ) {
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .size(40.dp)
                                        .background(Color.White.copy(alpha = 0.10f), RoundedCornerShape(10.dp))
                                        .border(1.dp, Color.White.copy(alpha = 0.22f), RoundedCornerShape(10.dp)),
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.Backspace),
                                        contentDescription = null,
                                        tint = Color.White,
                                        modifier = Modifier.size(NectarIconSize.Md),
                                    )
                                }
                            }
                        }
                    } else {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            OutlinedTextField(
                                value = typed,
                                onValueChange = { type(it) },
                                placeholder = { Text(typePlaceholder) },
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                                keyboardActions = KeyboardActions(onSend = { pressEnter() }),
                                colors = OutlinedTextFieldDefaults.colors(),
                                modifier = Modifier
                                    .weight(1f)
                                    .focusRequester(keyboardFocusRequester)
                                    .semantics { contentDescription = typePlaceholder },
                            )
                            FilledTonalButton(
                                onClick = { pressEnter() },
                                modifier = Modifier.semantics { contentDescription = enterLabel },
                            ) {
                                Text(enterLabel)
                            }
                            OutlinedButton(
                                onClick = { pressBackspace() },
                                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                                modifier = Modifier.semantics { contentDescription = backspaceLabel },
                            ) {
                                Icon(
                                    painter = painterResource(NectarIcons.Backspace),
                                    contentDescription = null,
                                    modifier = Modifier.size(NectarIconSize.Md),
                                )
                            }
                        }
                    }
                }

                // The webcam's own screen has its Full screen button, and its stream no quality choice.
                if (inlineWindow && watch == null && !camera) {
                    Row(
                        modifier = Modifier.align(Alignment.CenterHorizontally),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        OutlinedButton(
                            onClick = onStreamQuality,
                            modifier = Modifier.semantics { contentDescription = qualityA11yLabel },
                        ) { FitLabel(qualityLabel) }
                        if (!captureFailed) {
                            IconButton(
                                onClick = { enterFullScreen(fromButton = true) },
                                modifier = Modifier.semantics { contentDescription = fullScreenLabel },
                            ) { ExpandCollapseIcon(isFullScreen = false) }
                        }
                    }
                }

                // Portrait action bar
                if (!isFullScreen && controlsEnabled && !captureFailed) {
                    val showSound = soundOffered && !hideSoundRow
                    if (normalActions.isNotEmpty() || showSound) {
                        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            if (normalActions.isNotEmpty()) {
                                // Measure after the fixed input and sound rows. The video itself
                                // still takes whatever is left in the viewer's column.
                                PortraitActions(
                                    actions = normalActions,
                                    buttons = buttons,
                                    streamAspect = streamAspect,
                                    modifier = Modifier.weight(1f, fill = false),
                                )
                            }
                            if (showSound) {
                                SoundOnPhoneRow(checked = soundOn, onCheckedChange = ::setSoundOn)
                            }
                        }
                    }
                }
            }

            if (useRails && (endActions.isNotEmpty() || !customFullscreen)) {
                FullScreenRail(width = railWidth, tiles = railTiles, modifier = Modifier.palmGuard(pen) { currentPenTaken }) { h ->
                    for (id in endActions) key(id) {
                        RailButton(buttons.getValue(id), h, iconOnly = compactRail)
                    }
                    if (!customFullscreen) {
                        RailTile(
                            height = h,
                            selected = false,
                            description = hideControlsLabel,
                            onClick = {
                                controlsHidden = true
                                autoHiddenControls = false
                            },
                        ) {
                            Icon(
                                painter = painterResource(NectarIcons.VisibilityOff),
                                contentDescription = null,
                                tint = Color.White,
                                modifier = Modifier.size(NectarIconSize.Md),
                            )
                        }
                        RailTile(
                            height = h,
                            selected = false,
                            description = exitFullScreenLabel,
                            onClick = { exitFullScreen(fromManualCollapse = true) },
                        ) {
                            ExpandCollapseIcon(isFullScreen = true)
                        }
                    }
                }
            }
        }

        if (appFullScreen) {
            val floating = !appHasSideControls
            androidx.compose.animation.AnimatedVisibility(
                visible = appHasSideControls || overlayVisible || captureFailed,
                enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
                exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
                modifier = Modifier.align(AbsoluteAlignment.CenterRight)
                    .windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Right + WindowInsetsSides.Vertical)),
            ) {
                FullScreenRail(
                    width = if (floating) COMPACT_APP_RAIL_WIDTH else appRailWidth,
                    tiles = if (captureFailed) 1 else if (camera) 2 else 3,
                    modifier = Modifier.palmGuard(pen) { currentPenTaken },
                ) { height ->
                    if (!captureFailed) {
                        RailTile(
                            height,
                            selected = appZoomEnabled,
                            description = appZoomLabel,
                            emphasizeSelection = true,
                            floating = floating,
                            onClick = ::toggleAppZoom,
                        ) {
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                ZoomInIcon()
                                Text(
                                    appZoomLabel,
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                    autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = 11.sp),
                                )
                            }
                        }
                        if (!camera) {
                            RailButton(qualityButton, height, floating = floating) {
                                bumpOverlay()
                                onStreamQuality()
                            }
                        }
                    }
                    RailTile(
                        height,
                        selected = false,
                        description = exitFullScreenLabel,
                        floating = floating,
                        onClick = { exitFullScreen(fromManualCollapse = true) },
                    ) {
                        ExpandCollapseIcon(isFullScreen = true)
                    }
                }
            }
        }

        // At the bottom of the screen like a snackbar, never over the small picture.
        if (penTaken) {
            val hintLines = remember(pcInfo.os) { PenMath.hintLines(pcInfo.os, hasAirCommand(context)) }
            PenHint(
                visible = showPenHint,
                lines = hintLines,
                reducedMotion = reducedMotion,
                onDismiss = { showPenHint = false },
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .windowInsetsPadding(safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                    .padding(horizontal = 16.dp, vertical = 14.dp),
            )
        }
    }
}

internal fun screenControlRowSizes(count: Int, capacity: Int): List<Int> {
    if (count == 0) return emptyList()
    val rows = (count - 1) / capacity + 1
    val base = count / rows
    val remainder = count % rows
    return List(rows) { if (it < remainder) base + 1 else base }
}

@Composable
private fun PortraitActions(
    actions: List<ScreenAction>,
    buttons: Map<ScreenAction, ViewerButton>,
    streamAspect: Float,
    modifier: Modifier,
) {
    val gap = 8.dp
    val verticalPadding = 10.dp
    val density = LocalDensity.current
    val lineHeight = with(density) { MaterialTheme.typography.labelLarge.lineHeight.toDp() }
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val minButtonWidth = with(density) { maxOf(48.dp, 16.dp + 36.sp.toDp()) }
        val capacity = ((maxWidth + gap) / (minButtonWidth + gap)).toInt().coerceIn(1, 5)
        val rowSizes = remember(actions.size, capacity) { screenControlRowSizes(actions.size, capacity) }
        val minRowHeight = maxOf(48.dp, verticalPadding * 2 + lineHeight)
        val available = (maxHeight - 10.dp).coerceAtLeast(0.dp) // Gap to the video.
        val frameHeight = maxWidth / streamAspect
        val videoRoomWithOneRow = (available - minRowHeight).coerceAtLeast(available / 3)
        val minVideoHeight = minOf(frameHeight, 96.dp, videoRoomWithOneRow)
        val panelHeight = minOf(available - minVideoHeight, maxOf(minRowHeight, available - frameHeight))

        Column(
            Modifier.fillMaxWidth().heightIn(max = panelHeight).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
            var start = 0
            for (size in rowSizes) {
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(gap),
                ) {
                    for (id in actions.subList(start, start + size)) key(id) {
                        val button = buttons.getValue(id)
                        val isDeck = id is ScreenAction.Deck
                        val buttonModifier = Modifier.weight(1f).semantics {
                            contentDescription = button.description
                            if (isDeck) button.selected?.let { selected = it }
                        }
                        val compactLabel = id == Builtin.Monitor || id == Builtin.Quality
                        val padding = PaddingValues(
                            horizontal = if (compactLabel) 10.dp else 8.dp,
                            vertical = verticalPadding,
                        )
                        val label: @Composable RowScope.() -> Unit = {
                            FitLabel(button.label, overflow = if (isDeck) TextOverflow.Ellipsis else TextOverflow.Clip)
                        }
                        if (id == Builtin.Keyboard || button.selected == true) {
                            FilledTonalButton(
                                onClick = button.onClick,
                                modifier = buttonModifier,
                                enabled = button.enabled,
                                contentPadding = padding,
                                content = label,
                            )
                        } else {
                            OutlinedButton(
                                onClick = button.onClick,
                                modifier = buttonModifier,
                                enabled = button.enabled,
                                contentPadding = padding,
                                content = label,
                            )
                        }
                    }
                }
                start += size
            }
        }
    }
}

/** The Sound on phone switch under the PC's screen, with what it does to the PC. */
@Composable
private fun SoundOnPhoneRow(checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .toggleable(value = checked, role = Role.Switch, onValueChange = onCheckedChange)
            .padding(horizontal = 4.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.pc_mirror_sound_on_phone), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(R.string.pc_mirror_sound_on_phone_desc),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        // The whole row is the switch, for touch and for TalkBack.
        Switch(checked = checked, onCheckedChange = null, colors = nectarSwitchColors())
    }
}

/** Ask for a faster display only while the PC stream is actually visible. */
@Composable
internal fun PcScreenRefreshRate(frameRate: Int, active: Boolean) {
    if (!active || frameRate <= 60) return
    val window = LocalActivity.current?.window ?: return
    val requested = rememberScreenFrameRates().highRefreshRate ?: return
    LifecycleStartEffect(window, requested) {
        val previous = window.attributes.preferredRefreshRate
        window.attributes = window.attributes.apply { preferredRefreshRate = requested }
        onStopOrDispose {
            if (window.attributes.preferredRefreshRate == requested) {
                window.attributes = window.attributes.apply { preferredRefreshRate = previous }
            }
        }
    }
}

@Composable
private fun pcMirrorResolutionLabel(resolution: Int): String = stringResource(
    when (resolution) {
        480 -> R.string.pc_mirror_quality_480p
        1080 -> R.string.pc_mirror_quality_1080p
        1440 -> R.string.pc_mirror_quality_1440p
        else -> R.string.pc_mirror_quality_720p
    },
)

@Composable
internal fun pcMirrorQualityLabel(resolution: Int, frameRate: Int): String =
    pcMirrorResolutionLabel(resolution) + " · " + stringResource(R.string.pc_mirror_fps, frameRate)

@Composable
internal fun PcMirrorQualityPicker(
    resolution: Int,
    frameRate: Int,
    onDismiss: () -> Unit,
    onApply: (Int, Int) -> Unit,
) {
    var pendingResolution by rememberSaveable(resolution) { mutableIntStateOf(resolution) }
    var requestedFrameRate by rememberSaveable(frameRate) { mutableIntStateOf(frameRate) }
    val pendingFrameRate = rememberScreenFrameRates().effective(requestedFrameRate)
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.padding(horizontal = 16.dp).width(420.dp),
        properties = DialogProperties(usePlatformDefaultWidth = false),
        title = { Text(stringResource(R.string.pc_mirror_quality_desc, pcMirrorQualityLabel(pendingResolution, pendingFrameRate))) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                PcMirrorResolutionChoices(pendingResolution) { pendingResolution = it }
                PcMirrorFrameRateChoices(pendingFrameRate) { requestedFrameRate = it }
            }
        },
        confirmButton = {
            TextButton(onClick = { onApply(pendingResolution, pendingFrameRate) }) {
                Text(stringResource(R.string.action_done))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}

@Composable
internal fun PcMirrorResolutionChoices(selected: Int, onSelect: (Int) -> Unit) {
    StreamQualityChoices(
        stringResource(R.string.webcam_resolution_label), SCREEN_RESOLUTIONS, selected, onSelect,
    ) { pcMirrorResolutionLabel(it) }
}

@Composable
internal fun PcMirrorFrameRateChoices(selected: Int, onSelect: (Int) -> Unit) {
    StreamQualityChoices(
        stringResource(R.string.pc_mirror_frame_rate), rememberScreenFrameRates().choices, selected, onSelect,
    ) { stringResource(R.string.pc_mirror_fps, it) }
}

@Composable
private fun StreamQualityChoices(
    title: String,
    choices: List<Int>,
    selected: Int,
    onSelect: (Int) -> Unit,
    label: @Composable (Int) -> String,
) {
    Text(title, style = MaterialTheme.typography.titleSmall)
    AdaptiveChoice(
        options = choices.map { it.toString() to label(it) },
        selected = selected.toString(),
        contentLabel = title,
        onSelect = { onSelect(it.toInt()) },
    )
}

@Composable
private fun ZoomInIcon() {
    val color = LocalContentColor.current
    Canvas(Modifier.size(28.dp).padding(3.dp)) {
        val center = Offset(size.width * 0.42f, size.height * 0.42f)
        val radius = size.minDimension * 0.28f
        val strokeWidth = 1.8.dp.toPx()
        drawCircle(color, radius, center, style = Stroke(strokeWidth))
        val handleStart = center + Offset(radius * 0.71f, radius * 0.71f)
        drawLine(color, handleStart, Offset(size.width * 0.87f, size.height * 0.87f), strokeWidth, StrokeCap.Round)
        val half = radius * 0.48f
        drawLine(color, center - Offset(half, 0f), center + Offset(half, 0f), strokeWidth, StrokeCap.Round)
        drawLine(color, center - Offset(0f, half), center + Offset(0f, half), strokeWidth, StrokeCap.Round)
    }
}

@Composable
private fun ExpandCollapseIcon(
    isFullScreen: Boolean,
    modifier: Modifier = Modifier,
) {
    Icon(
        painter = painterResource(NectarIcons.forFullScreen(isFullScreen)),
        contentDescription = null,
        tint = Color.White,
        modifier = modifier.size(NectarIconSize.Md),
    )
}

/**
 * Full-screen Mouse mode pointer handler:
 * - One finger drags the pointer relatively (scaled by visible width and speed, 16 ms throttle)
 *   and pans a zoomed picture to keep the pointer inside its middle 80%.
 * - Tap left-clicks at the pointer; double tap double-clicks.
 * - Hold still for 400 ms then drag holds the left button (haptic tick on hold start).
 * - Two fingers together scroll at the pointer; pinch zooms the picture (never the PC);
 *   two-finger quick tap syncs the pointer and right-clicks.
 * - Three fingers sideways switch screens, just as in Touch mode.
 */
private suspend fun PointerInputScope.mouseGestures(
    pcId: String,
    core: Core,
    sensitivity: Float,
    aspect: () -> Float,
    getZoom: () -> PcZoom,
    setZoom: (PcZoom) -> Unit,
    getPointer: () -> PointerPos,
    setPointer: (PointerPos) -> Unit,
    onHoldingChange: (Boolean) -> Unit,
    onHoldHaptic: () -> Unit,
    onDismissHint: () -> Unit,
    onStatus: (Core.RemoteAccess) -> Unit,
    inputBlocked: () -> Boolean,
    swipe: ScreenSwipeState,
    pressRef: PressRef,
    pen: PenTracker,
    penTaken: () -> Boolean,
    penSession: () -> Boolean,
) {
    val tapSlop = viewConfiguration.touchSlop
    val scrollStepPx = 16.dp.toPx().coerceAtLeast(1f)
    val tapTimeoutMs = 280L

    awaitEachGesture {
        val cw = size.width.toFloat().coerceAtLeast(1f)
        val ch = size.height.toFloat().coerceAtLeast(1f)
        val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect())

        val first = awaitFirstDown(requireUnconsumed = false)
        if (pen.ownsTouch(first, penTaken(), SystemClock.uptimeMillis())) return@awaitEachGesture
        val downTime = SystemClock.uptimeMillis()
        var maxPointers = 1
        var penTookOver = false
        var totalMoved = 0f
        var movedPastSlop = false
        var holdDragging = false
        var twoFingerGesture = false
        var didTwoFingerScroll = false
        var didPinch = false
        var twoFingerKind = TwoFingerKind.Undecided
        val twoFingerStart = TwoFingerStart()
        var scrollAccumX = 0f
        var scrollAccumY = 0f
        var threeFinger: ThreeFingerKind? = null
        var thirdFingerLate = false
        var swipeMoved = Offset.Zero
        var swipeBegun = false
        val swipeVelocity = VelocityTracker()
        var lastMoveSentMs = 0L
        var pendingMove = false
        var lastFingerPos = first.position

        val press = PcPress(
            switching = inputBlocked,
            onDown = {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
            },
            onUp = {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
            },
        )
        pressRef.press = press

        fun flushMove(force: Boolean) {
            if (!pendingMove || !press.live()) return
            val now = SystemClock.uptimeMillis()
            if (force || MouseModeMath.shouldSendMove(now, lastMoveSentMs)) {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
                lastMoveSentMs = now
                pendingMove = false
            }
        }

        fun beginHoldDrag() {
            holdDragging = true
            onHoldingChange(true)
            onHoldHaptic()
            onDismissHint()
            press.press()
        }

        try {
            while (true) {
                val waitingForHold = !movedPastSlop && !holdDragging && !twoFingerGesture &&
                    threeFinger == null && press.live()
                if (waitingForHold) {
                    val waited = SystemClock.uptimeMillis() - downTime
                    if (MouseModeMath.isHoldDragReady(waited, totalMoved, tapSlop)) {
                        beginHoldDrag()
                        continue
                    }
                }
                val event = if (waitingForHold) {
                    val waited = SystemClock.uptimeMillis() - downTime
                    val remaining = (MouseModeMath.HOLD_DRAG_MS - waited).coerceAtLeast(1L)
                    withTimeoutOrNull(remaining) { awaitPointerEvent() }
                } else {
                    awaitPointerEvent()
                }
                if (event == null) {
                    val waited = SystemClock.uptimeMillis() - downTime
                    if (MouseModeMath.isHoldDragReady(waited, totalMoved, tapSlop)) {
                        beginHoldDrag()
                    }
                    continue
                }

                if (pen.blocksFingers(SystemClock.uptimeMillis())) {
                    // The pen came near: this touch was the palm under it.
                    penTookOver = true
                    break
                }
                val changes = event.changes
                var pressedCount = 0
                var primaryChange: PointerInputChange? = null
                for (i in 0 until changes.size) {
                    val c = changes[i]
                    if (c.pressed) {
                        if (primaryChange == null) primaryChange = c
                        pressedCount++
                    }
                }
                if (pressedCount > maxPointers) {
                    maxPointers = pressedCount
                }

                if (threeFinger == null && !thirdFingerLate && pressedCount >= 3) {
                    val sinceFirst = changes[0].uptimeMillis - first.uptimeMillis
                    val counts = ScreenSwipeMath.thirdFingerCounts(
                        elapsedMs = sinceFirst,
                        twoFingerUndecided = twoFingerKind == TwoFingerKind.Undecided,
                        dragStarted = movedPastSlop || holdDragging,
                    )
                    if (counts) {
                        threeFinger = ThreeFingerKind.Undecided
                        if (!twoFingerGesture) {
                            twoFingerGesture = true
                            if (holdDragging) {
                                holdDragging = false
                                onHoldingChange(false)
                            }
                            press.release()
                        }
                    } else {
                        thirdFingerLate = true
                    }
                }

                if (threeFinger != null) {
                    if (pressedCount == 0) {
                        if (swipeBegun) swipe.end(swipeVelocity.calculateVelocity().x)
                        break
                    }
                    val step = event.sharedMove()
                    swipeMoved += step
                    swipeVelocity.addPosition(changes[0].uptimeMillis, swipeMoved)
                    if (threeFinger == ThreeFingerKind.Undecided) {
                        threeFinger = ScreenSwipeMath.lock(swipeMoved.x, swipeMoved.y, tapSlop)
                        if (threeFinger == ThreeFingerKind.Sideways) {
                            swipeBegun = swipe.begin()
                            if (swipeBegun) swipe.drag(swipeMoved.x)
                        }
                    } else if (swipeBegun) {
                        swipe.drag(step.x)
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                    continue
                }

                if (pressedCount == 0 || primaryChange == null) {
                    if (pendingMove) flushMove(force = true)
                    if (holdDragging) {
                        press.release()
                    }
                    break
                }

                if (pressedCount >= 2) {
                    if (!twoFingerGesture) {
                        twoFingerGesture = true
                        if (pendingMove) flushMove(force = true)
                        if (holdDragging) {
                            holdDragging = false
                            onHoldingChange(false)
                        }
                        press.release()
                    }
                    if (twoFingerKind == TwoFingerKind.Undecided) {
                        val spread = event.calculateCentroidSize()
                        val centroid = event.calculateCentroid()
                        // Drawing zoomed in, two fingers move the view, not the canvas.
                        twoFingerKind = twoFingerStart.kind(
                            steadyFingers = event.steadyFingers(),
                            spread = spread,
                            centroidX = centroid.x,
                            centroidY = centroid.y,
                            slop = tapSlop,
                            viewOnly = getZoom().zoomed && penSession(),
                        )
                    }
                    when (twoFingerKind) {
                        TwoFingerKind.Zoom -> {
                            val centroid = event.calculateCentroid()
                            val pan = event.calculatePan()
                            if (centroid.isSpecified && !swipe.awaitingFrame) {
                                didPinch = true
                                val nextZoom = PcMirrorMath.pinch(
                                    zoom = getZoom(),
                                    viewport = viewport,
                                    focusX = centroid.x - pan.x,
                                    focusY = centroid.y - pan.y,
                                    factor = event.calculateZoom(),
                                    panX = pan.x,
                                    panY = pan.y,
                                )
                                setZoom(nextZoom)
                                val clamped = MouseModeMath.clampPointerToVisible(getPointer(), nextZoom)
                                if (clamped != getPointer()) {
                                    setPointer(clamped)
                                    pendingMove = true
                                    flushMove(force = false)
                                }
                            }
                        }
                        TwoFingerKind.Scroll -> {
                            val prev = primaryChange.previousPosition
                            val cur = primaryChange.position
                            val d = primaryChange.positionChange()
                            totalMoved += hypot(d.x, d.y)
                            scrollAccumY += (prev.y - cur.y) / scrollStepPx
                            scrollAccumX += (cur.x - prev.x) / scrollStepPx
                            if (abs(scrollAccumX) > 0.05f || abs(scrollAccumY) > 0.05f) {
                                didTwoFingerScroll = true
                                val sendDx = scrollAccumX.coerceIn(-10f, 10f)
                                val sendDy = scrollAccumY.coerceIn(-10f, 10f)
                                scrollAccumX = 0f
                                scrollAccumY = 0f
                                if (press.live()) {
                                    val p = getPointer()
                                    core.sendPcMirrorInput(
                                        pcId,
                                        MirrorInputEvent.Scroll(p.x, p.y, sendDx, sendDy),
                                    )
                                }
                            }
                        }
                        TwoFingerKind.Undecided -> Unit
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                } else if (!twoFingerGesture) {
                    val cur = primaryChange.position
                    val d = cur - lastFingerPos
                    lastFingerPos = cur
                    val dist = hypot(d.x, d.y)
                    totalMoved += dist

                    val justStartedMoving = !movedPastSlop && !holdDragging && totalMoved > tapSlop
                    if (justStartedMoving) {
                        movedPastSlop = true
                        onDismissHint()
                    } else if (!movedPastSlop && !holdDragging &&
                        MouseModeMath.isHoldDragReady(SystemClock.uptimeMillis() - downTime, totalMoved, tapSlop)
                    ) {
                        beginHoldDrag()
                    }

                    if ((movedPastSlop || holdDragging) && dist > 0f && press.live()) {
                        val moveDx = if (justStartedMoving) cur.x - first.position.x else d.x
                        val moveDy = if (justStartedMoving) cur.y - first.position.y else d.y
                        val curZoom = getZoom()
                        val nextPointer = MouseModeMath.movePointer(
                            pos = getPointer(),
                            dxPx = moveDx,
                            dyPx = moveDy,
                            viewportWidth = viewport.width,
                            viewportHeight = viewport.height,
                            zoomScale = curZoom.scale,
                            sensitivity = sensitivity,
                        )
                        setPointer(nextPointer)
                        val nextZoom = MouseModeMath.panToKeepPointer(curZoom, nextPointer)
                        if (nextZoom != curZoom) {
                            setZoom(nextZoom)
                        }
                        pendingMove = true
                        flushMove(force = false)
                    }
                    for (i in 0 until changes.size) {
                        changes[i].consume()
                    }
                }
            }
        } finally {
            if (holdDragging) {
                onHoldingChange(false)
            }
            press.release()
            if (swipeBegun) swipe.abandon()
            if (pressRef.press === press) pressRef.press = null
        }
        if (penTookOver) return@awaitEachGesture

        val elapsed = SystemClock.uptimeMillis() - downTime
        if (twoFingerGesture && maxPointers == 2 && !didTwoFingerScroll && !didPinch && elapsed <= tapTimeoutMs) {
            if (press.live()) {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
                core.remoteButton(pcId, "right", "click", onStatus)
            }
        } else if (maxPointers == 1 && !holdDragging && !movedPastSlop && elapsed <= tapTimeoutMs) {
            if (press.live()) {
                val p = getPointer()
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
                core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
            }
        }
    }
}

private fun createVideoDecoder(mime: String, preferSoftware: Boolean): MediaCodec {
    val defaultCodec = runCatching { MediaCodec.createDecoderByType(mime) }.getOrNull()
    val isGoldfish = defaultCodec?.name?.startsWith("c2.goldfish.", ignoreCase = true) == true
    if (!preferSoftware && defaultCodec != null && !isGoldfish) {
        return defaultCodec
    }
    runCatching { defaultCodec?.release() }
    val candidates = when (mime) {
        MediaFormat.MIMETYPE_VIDEO_AVC -> listOf("c2.android.avc.decoder", "OMX.google.h264.decoder")
        MediaFormat.MIMETYPE_VIDEO_HEVC -> listOf("c2.android.hevc.decoder", "OMX.google.hevc.decoder")
        "video/av01" -> listOf("c2.android.av1.decoder", "c2.android.av1-dav1d.decoder")
        else -> emptyList()
    }
    for (name in candidates) {
        val codec = runCatching { MediaCodec.createByCodecName(name) }.getOrNull()
        if (codec != null) {
            return codec
        }
    }
    return MediaCodec.createDecoderByType(mime)
}

/** What [PcMirrorView] reads of its PC. */
private data class PcViewInfo(
    val sendsSound: Boolean,
    val online: Boolean,
    val deckLayout: DeckLayout?,
    val deckState: DeckState?,
    val takesPen: Boolean,
    val takesGamepad: Boolean,
    /** The PC's system ("windows", "linux", "macos"), for the pen hint. */
    val os: String,
) {
    companion object {
        fun of(pc: Device?, showDeckControls: Boolean) = PcViewInfo(
            sendsSound = pc?.has(PcViewerSound.CAPABILITY) == true,
            online = pc?.online == true,
            deckLayout = if (showDeckControls) pc?.deckLayout else null,
            deckState = if (showDeckControls) pc?.deckState else null,
            takesPen = pc?.has(PenMath.FEATURE) == true,
            takesGamepad = pc?.has("input.gamepad") == true,
            os = pc?.os.orEmpty(),
        )
    }
}
