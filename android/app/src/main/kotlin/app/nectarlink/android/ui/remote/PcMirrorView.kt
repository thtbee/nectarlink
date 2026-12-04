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
import android.view.OrientationEventListener
import android.view.Surface
import android.view.TextureView
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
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
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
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
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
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
import androidx.compose.runtime.mutableIntStateOf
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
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
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.SCREEN_FRAME_RATES
import app.nectarlink.android.ui.SCREEN_RESOLUTIONS
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.nectarSwitchColors
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PcDisplay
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
private enum class TwoFingerKind { Undecided, Scroll, Zoom }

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
    label: String,
    height: Dp,
    selected: Boolean = false,
    description: String = label,
    icon: ImageVector? = null,
    iconOnly: Boolean = false,
    floating: Boolean = false,
    onClick: () -> Unit,
) {
    RailTile(height = height, selected = selected, description = description, onClick = onClick, floating = floating) {
        if (iconOnly && icon != null) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                modifier = Modifier.size(20.dp),
            )
        } else {
            // One word stays whole on one line and shrinks to fit; two words may
            // take two lines, broken between them.
            val words = label.trim().split(' ').count { it.isNotEmpty() }
            Text(
                label,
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

/** A key in the full-screen overlay row: white text, its own description for TalkBack. */
@Composable
private fun OverlayKey(label: String, description: String = label, onClick: () -> Unit) {
    TextButton(
        onClick = onClick,
        colors = ButtonDefaults.textButtonColors(contentColor = Color.White),
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
        modifier = Modifier
            .height(36.dp)
            .semantics { contentDescription = description },
    ) {
        Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
    }
}

/** A button label on one line that shrinks to fit, rather than cut a word off, on narrow phones or with large fonts. */
@Composable
private fun FitLabel(text: String) {
    val size = LocalTextStyle.current.fontSize.takeIf { it.isSpecified } ?: 14.sp
    Text(
        text,
        maxLines = 1,
        softWrap = false,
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
    content: @Composable () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RAIL_SHAPE,
        color = when {
            !selected && floating -> Color(0xCC14161B)
            !selected -> Color.White.copy(alpha = 0.08f)
            emphasizeSelection -> Color.White
            else -> MaterialTheme.colorScheme.secondaryContainer
        },
        contentColor = when {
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PcMirrorView(
    pcId: String,
    pcName: String,
    core: Core,
    modifier: Modifier = Modifier,
    isFullScreen: Boolean = false,
    onFullScreenChange: (Boolean) -> Unit = {},
    watch: String? = null,
    window: String? = null,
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
) {
    val context = LocalContext.current
    // Only what this view uses of the PC, so other state changes don't recompose it.
    val pcInfo by remember(core, pcId) {
        core.state.map { PcViewInfo.of(it.device(pcId)) }.distinctUntilChanged()
    }.collectAsStateWithLifecycle(remember(core, pcId) { PcViewInfo.of(core.state.value.device(pcId)) })
    val view = LocalView.current
    val configuration = LocalConfiguration.current
    val reducedMotion = LocalReducedMotion.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val keyboardFocusRequester = remember { FocusRequester() }

    val mirrorConfig by core.pcMirrorConfig.collectAsStateWithLifecycle()
    val failedPc by core.pcMirrorCaptureFailed.collectAsStateWithLifecycle()
    val captureFailed = failedPc == pcId
    val chooseAfterFailure = onChooseSource
    val activeConfig = mirrorConfig?.takeIf { it.pcId == pcId }
    val effectiveCodec = activeConfig?.codec ?: "h264"

    // Sound on phone: the PC's sound with its screen, from a PC that sends it.
    val pcSendsSound = pcInfo.sendsSound
    val soundOffered = PcViewerSound.offered(watching = watch != null || window != null, pcSends = pcSendsSound)
    var soundOn by remember { mutableStateOf(PcViewerSound.isOn(context)) }
    val withSound = PcViewerSound.asks(soundOn, watching = watch != null || window != null, pcSends = pcSendsSound)
    val controlsEnabled = watch == null && window == null
    val inlineWindow = window != null && !isFullScreen
    var showKeyboardBar by rememberSaveable { mutableStateOf(false) }
    // Full screen only: Touch (direct taps) or Mouse (pointer ring dragged like a touchpad).
    // Pauses back to Touch when leaving full screen for portrait.
    var controlMode by remember(pcId) { mutableStateOf(PcControlModePrefs.get(context, pcId)) }
    val mouseActive = isFullScreen && controlMode == PcControlMode.Mouse && controlsEnabled
    val mouseSensitivity = touchpadSensitivity ?: 1f
    var typed by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue("")) }
    LaunchedEffect(window, sourceSelectionTick) {
        showKeyboardBar = false
        typed = TextFieldValue("")
    }
    // Pinch zoom belongs to the selected source.
    var zoom by remember(pcId, window, sourceSelectionTick, inlineWindow) { mutableStateOf(PcZoom()) }
    var appZoomEnabled by remember(pcId, window, sourceSelectionTick, isFullScreen) { mutableStateOf(false) }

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
    var surface by remember { mutableStateOf<Surface?>(null) }
    var hasRenderedFrame by remember(attempt) { mutableStateOf(false) }
    var initialRequestFinished by remember(attempt) { mutableStateOf(false) }
    var reconnectTick by remember { mutableIntStateOf(0) }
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
        if (!controlsEnabled || !hasRenderedFrame || captureFailed || swipe.awaitingFrame) return
        val p = pointerPos
        core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.DOWN, p.x, p.y))
        core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.UP, p.x, p.y))
    }

    fun rightClick(status: ((Core.RemoteAccess) -> Unit)? = null) {
        if (!controlsEnabled || !hasRenderedFrame || captureFailed || swipe.awaitingFrame) return
        if (mouseActive) {
            val p = pointerPos
            core.sendPcMirrorInput(pcId, MirrorInputEvent.Touch(TouchPhase.MOVE, p.x, p.y))
        }
        core.remoteButton(pcId, "right", "click", status)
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
    LaunchedEffect(isFullScreen, window, autoRotateEnabled, suppressAutoEnterInLandscape, view) {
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
            activity.requestedOrientation = if (window == null && (!autoRotateEnabled || suppressAutoEnterInLandscape)) {
                ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            } else {
                initialRequestedOrientation
            }
        }
    }

    // On while the PC's screen is showing here. It used to set the window's flag and
    // never clear it, so the phone stopped sleeping anywhere in the app afterwards.
    app.nectarlink.android.ui.KeepScreenOn(hasRenderedFrame || swipe.awaitingFrame)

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
        else -> 1280
    }
    val baseBitrate = when (resolution) {
        480 -> 2_000_000
        1080 -> 8_000_000
        else -> 4_000_000
    }
    val bitrate = if (frameRate > 30) baseBitrate * 3 / 2 else baseBitrate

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
        val targetSurface = surface?.takeIf { it.isValid } ?: return@LaunchedEffect
        hasRenderedFrame = false
        val gen = streamGen
        // After a switch, only the new screen's packets, starting at a keyframe.
        val gate = streamGate.takeIf { it.gen == gen }
        val since = gate?.since ?: -1L
        val wantedDisplay = gate?.display
        val width = (activeConfig?.width ?: 1280).coerceAtLeast(64)
        val height = (activeConfig?.height ?: 720).coerceAtLeast(64)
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
                    android.util.Log.w("PcMirrorView", "decoder failed (software=$useSoftwareDecoder); retrying", e)
                    if (!useSoftwareDecoder) {
                        withContext(Dispatchers.Main) { useSoftwareDecoder = true }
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
    val useRails = isFullScreen && controlsEnabled && !captureFailed && controlsLayout != FullScreenControlsLayout.Overlay
    val compactRail = controlsLayout == FullScreenControlsLayout.IconRails
    val viewportDescription = stringResource(
        if (mouseActive) R.string.pc_mirror_viewport_desc_mouse else R.string.pc_mirror_viewport_desc,
        pcName,
    )
    val appFullScreen = window != null && watch == null && isFullScreen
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
    val canSendInput = controlsEnabled && canUseVideo && !swipe.awaitingFrame
    val currentCanSendInput by rememberUpdatedState(canSendInput)

    // Unified Box -> Row -> Column so AndroidView(TextureView) stays in the exact same
    // composition slot across portrait, overlay full-screen, and rail full-screen transitions,
    // while keeping full-screen side rails at full height beside the video and keys row.
    val railTiles = maxOf(if (mouseActive) 7 else 6, if (showScreens) 6 else 5)
    Box(
        modifier = modifier
            .then(if (inlineWindow) Modifier.fillMaxWidth() else Modifier.fillMaxSize())
            .then(if (isFullScreen) Modifier.background(Color.Black) else Modifier)
            .onSizeChanged { fullAreaSize = it }
            .then(if (isFullScreen) Modifier.imePadding() else Modifier),
    ) {
        Row(modifier = if (inlineWindow) Modifier.fillMaxWidth() else Modifier.fillMaxSize()) {
            if (useRails) {
                FullScreenRail(width = railWidth, tiles = railTiles) { h ->
                    RailButton(
                        label = modeLabel,
                        height = h,
                        selected = mouseActive,
                        description = modeDescription,
                        icon = if (mouseActive) MouseModeIcon else TouchModeIcon,
                        iconOnly = compactRail,
                    ) { toggleControlMode() }
                    if (mouseActive) {
                        RailButton(
                            label = leftClickLabel,
                            height = h,
                            icon = LeftClickIcon,
                            iconOnly = compactRail,
                        ) { leftClick() }
                    }
                    RailButton(
                        label = rightClickLabel,
                        height = h,
                        icon = RightClickIcon,
                        iconOnly = compactRail,
                    ) { rightClick(onStatus) }
                    RailButton(
                        label = keyboardLabel,
                        height = h,
                        selected = showKeyboardBar,
                        icon = KeyboardIcon,
                        iconOnly = compactRail,
                    ) { showKeyboardBar = !showKeyboardBar }
                    RailButton(
                        label = escLabel,
                        height = h,
                        description = escDescription,
                    ) { core.remoteKey(pcId, "escape", onStatus = onStatus) }
                    RailButton(
                        label = copyLabel,
                        height = h,
                        icon = CopyIcon,
                        iconOnly = compactRail,
                    ) { core.remoteKey(pcId, "copy", onStatus = onStatus) }
                    RailButton(
                        label = pasteLabel,
                        height = h,
                        icon = PasteIcon,
                        iconOnly = compactRail,
                    ) { core.remoteKey(pcId, "paste", onStatus = onStatus) }
                }
            }

            Column(
                modifier = Modifier
                    .weight(1f)
                    .then(if (inlineWindow) Modifier else Modifier.fillMaxHeight())
                    .then(if (appHasSideControls) Modifier.padding(horizontal = appVideoPadding) else Modifier),
                verticalArrangement = Arrangement.spacedBy(if (isFullScreen) 0.dp else 10.dp),
            ) {
                // Video viewport container: rounded card in portrait, edge-to-edge black canvas in full screen.
                val outerShape = if (isFullScreen) RoundedCornerShape(0.dp) else RoundedCornerShape(18.dp)

                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f)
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
                            .pointerInput(pcId, attempt, window, watch, mouseActive, mouseSensitivity, appZoomEnabled) {
                                if (window != null) {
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
                                    var spreadAtStart = 0f
                                    var centroidAtStart = Offset.Zero
                                    // Three fingers landing together: sideways switches the PC's
                                    // screen, anything else does nothing on the PC.
                                    var threeFinger: ThreeFingerKind? = null
                                    var thirdFingerLate = false
                                    var oneFingerDrag = false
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
                                                    spreadAtStart = event.calculateCentroidSize()
                                                    centroidAtStart = event.calculateCentroid()
                                                }
                                                if (twoFingerKind == TwoFingerKind.Undecided) {
                                                    val spread = event.calculateCentroidSize()
                                                    val centroid = event.calculateCentroid()
                                                    twoFingerKind = when {
                                                        abs(spread - spreadAtStart) > tapSlop -> TwoFingerKind.Zoom
                                                        (centroid - centroidAtStart).getDistance() > tapSlop -> TwoFingerKind.Scroll
                                                        else -> TwoFingerKind.Undecided
                                                    }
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

                                    val upTime = System.currentTimeMillis()
                                    val elapsed = upTime - downTime
                                    if (twoFingerGesture && maxPointers == 2 && !didTwoFingerScroll && !didPinch &&
                                        elapsed <= tapTimeoutMs && touchStartedInVideo
                                    ) {
                                        // A quick tap with two fingers, not three, right-clicks where it lands.
                                        if (press.live()) core.remoteButton(pcId, "right", "click")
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

                                    override fun onSurfaceTextureAvailable(
                                        st: SurfaceTexture,
                                        width: Int,
                                        height: Int,
                                    ) {
                                        if (activeSt === st && surface?.isValid == true) {
                                            return
                                        }
                                        activeSt = st
                                        surface?.release()
                                        surface = Surface(st)
                                    }

                                    override fun onSurfaceTextureSizeChanged(
                                        st: SurfaceTexture,
                                        width: Int,
                                        height: Int,
                                    ) = Unit

                                    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                                        if (activeSt === st) {
                                            activeSt = null
                                        }
                                        surface?.release()
                                        surface = null
                                        return true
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
                if ((!hasRenderedFrame && !swipe.awaitingFrame) || captureFailed) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                        modifier = Modifier
                            .align(Alignment.Center)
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

                        // Which screen shows, at the top of the picture.
                        val pillTopExtra = if (isFullScreen && watch == null && !useRails && overlayVisible) 58.dp else 10.dp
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

                    // Expand button in the corner of the portrait viewer
                    if (!isFullScreen && controlsEnabled && !captureFailed) {
                        IconButton(
                            onClick = { enterFullScreen(fromButton = true) },
                            colors = IconButtonDefaults.iconButtonColors(
                                containerColor = Color.Black.copy(alpha = 0.58f),
                                contentColor = Color.White,
                            ),
                            modifier = Modifier
                                .align(Alignment.BottomEnd)
                                .padding(10.dp)
                                .size(38.dp)
                                .semantics { contentDescription = fullScreenLabel },
                        ) {
                            ExpandCollapseIcon(isFullScreen = false)
                        }
                    }

                    // Slim overlay row in full screen when margins are too narrow for rails.
                    // Both the handle and the row live at the top edge so they never cover the PC taskbar.
                    if (isFullScreen && controlsEnabled && !captureFailed && !useRails) {
                        if (!overlayVisible && !touchExplorationEnabled) {
                            OverlayHandle(
                                description = showControlsLabel,
                                onClick = { bumpOverlay() },
                                modifier = Modifier.align(Alignment.TopCenter),
                            )
                        }
                        androidx.compose.animation.AnimatedVisibility(
                            visible = overlayVisible,
                            enter = if (reducedMotion) EnterTransition.None else fadeIn(tween(180)),
                            exit = if (reducedMotion) ExitTransition.None else fadeOut(tween(220)),
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .padding(horizontal = 16.dp, vertical = 10.dp),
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
                                    TextButton(
                                        onClick = {
                                            bumpOverlay()
                                            toggleControlMode()
                                        },
                                        colors = ButtonDefaults.textButtonColors(
                                            contentColor = if (mouseActive) {
                                                MaterialTheme.colorScheme.primary
                                            } else {
                                                Color.White
                                            },
                                        ),
                                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                                        modifier = Modifier
                                            .height(36.dp)
                                            .semantics {
                                                contentDescription = modeDescription
                                                selected = mouseActive
                                            },
                                    ) {
                                        Text(
                                            modeLabel,
                                            style = MaterialTheme.typography.labelLarge,
                                            maxLines = 1,
                                        )
                                    }
                                    if (mouseActive) {
                                        OverlayKey(leftClickLabel) {
                                            bumpOverlay()
                                            leftClick()
                                        }
                                    }
                                    OverlayKey(rightClickLabel) {
                                        bumpOverlay()
                                        rightClick(onStatus)
                                    }
                                    OverlayKey(taskViewLabel) {
                                        bumpOverlay()
                                        core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("recents"))
                                    }
                                    TextButton(
                                        onClick = {
                                            bumpOverlay()
                                            showKeyboardBar = !showKeyboardBar
                                        },
                                        colors = ButtonDefaults.textButtonColors(
                                            contentColor = if (showKeyboardBar) {
                                                MaterialTheme.colorScheme.primary
                                            } else {
                                                Color.White
                                            },
                                        ),
                                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                                        modifier = Modifier
                                            .height(36.dp)
                                            .semantics {
                                                contentDescription = keyboardLabel
                                                selected = showKeyboardBar
                                            },
                                    ) {
                                        Text(
                                            keyboardLabel,
                                            style = MaterialTheme.typography.labelLarge,
                                            maxLines = 1,
                                        )
                                    }
                                    // The same keys as the side rails in landscape (#306).
                                    OverlayKey(escLabel, escDescription) {
                                        bumpOverlay()
                                        core.remoteKey(pcId, "escape", onStatus = onStatus)
                                    }
                                    OverlayKey(copyLabel) {
                                        bumpOverlay()
                                        core.remoteKey(pcId, "copy", onStatus = onStatus)
                                    }
                                    OverlayKey(pasteLabel) {
                                        bumpOverlay()
                                        core.remoteKey(pcId, "paste", onStatus = onStatus)
                                    }
                                    OverlayKey(switchWindowLabel) {
                                        bumpOverlay()
                                        core.remoteKey(pcId, "tab", listOf("alt"), onStatus)
                                    }
                                    OverlayKey(undoLabel) {
                                        bumpOverlay()
                                        core.remoteKey(pcId, "undo", onStatus = onStatus)
                                    }
                                    if (showScreens) {
                                        OverlayKey(screenLabel, screenA11yLabel) {
                                            bumpOverlay()
                                            nextScreen()
                                        }
                                    }
                                    OverlayKey(qualityShortLabel, qualityA11yLabel) {
                                        bumpOverlay()
                                        onStreamQuality()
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
                                        imageVector = EnterKeyIcon,
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.onSecondaryContainer,
                                        modifier = Modifier.size(20.dp),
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
                                        imageVector = BackspaceKeyIcon,
                                        contentDescription = null,
                                        tint = Color.White,
                                        modifier = Modifier.size(20.dp),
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
                                Text("⌫")
                            }
                        }
                    }
                }

                if (inlineWindow && watch == null) {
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
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedButton(
                            onClick = { rightClick() },
                            modifier = Modifier
                                .weight(1f)
                                .semantics { contentDescription = rightClickLabel },
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 10.dp),
                        ) {
                            FitLabel(rightClickLabel)
                        }
                        OutlinedButton(
                            onClick = { core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("recents")) },
                            modifier = Modifier
                                .weight(1f)
                                .semantics { contentDescription = taskViewLabel },
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 10.dp),
                        ) {
                            FitLabel(taskViewLabel)
                        }
                        FilledTonalButton(
                            onClick = { showKeyboardBar = !showKeyboardBar },
                            modifier = Modifier
                                .weight(1f)
                                .semantics { contentDescription = keyboardLabel },
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 10.dp),
                        ) {
                            FitLabel(keyboardLabel)
                        }
                        if (showScreens) {
                            OutlinedButton(
                                onClick = nextScreen,
                                modifier = Modifier.semantics { contentDescription = screenA11yLabel },
                                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp),
                            ) {
                                FitLabel(screenLabel)
                            }
                        }
                        OutlinedButton(
                            onClick = {
                                onStreamQuality()
                            },
                            modifier = Modifier.semantics { contentDescription = qualityA11yLabel },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp),
                        ) {
                            FitLabel(qualityShortLabel)
                        }
                    }
                    if (soundOffered) {
                        SoundOnPhoneRow(
                            checked = soundOn,
                            onCheckedChange = { on ->
                                soundOn = on
                                PcViewerSound.setOn(context, on)
                                reconnectTick++
                            },
                        )
                    }
                }
            }

            if (useRails) {
                FullScreenRail(width = railWidth, tiles = railTiles) { h ->
                    RailButton(
                        label = taskViewLabel,
                        height = h,
                        icon = TaskViewIcon,
                        iconOnly = compactRail,
                    ) { core.sendPcMirrorInput(pcId, MirrorInputEvent.Key("recents")) }
                    RailButton(
                        label = switchWindowLabel,
                        height = h,
                        icon = SwitchWindowIcon,
                        iconOnly = compactRail,
                    ) { core.remoteKey(pcId, "tab", listOf("alt"), onStatus) }
                    RailButton(
                        label = undoLabel,
                        height = h,
                        icon = UndoIcon,
                        iconOnly = compactRail,
                    ) { core.remoteKey(pcId, "undo", onStatus = onStatus) }
                    RailButton(
                        label = qualityShortLabel,
                        height = h,
                        description = qualityA11yLabel,
                    ) {
                        onStreamQuality()
                    }
                    if (showScreens) {
                        RailButton(
                            label = screenLabel,
                            height = h,
                            description = screenA11yLabel,
                            icon = ScreenIcon,
                            iconOnly = compactRail,
                        ) { nextScreen() }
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
                    tiles = if (captureFailed) 1 else 3,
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
                        RailButton(qualityShortLabel, height, description = qualityA11yLabel, floating = floating) {
                            bumpOverlay()
                            onStreamQuality()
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

@Composable
private fun pcMirrorResolutionLabel(resolution: Int): String = stringResource(
    when (resolution) {
        480 -> R.string.pc_mirror_quality_480p
        1080 -> R.string.pc_mirror_quality_1080p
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
    var pendingFrameRate by rememberSaveable(frameRate) { mutableIntStateOf(frameRate) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.pc_mirror_quality_desc, pcMirrorQualityLabel(pendingResolution, pendingFrameRate))) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                PcMirrorResolutionChoices(pendingResolution) { pendingResolution = it }
                PcMirrorFrameRateChoices(pendingFrameRate) { pendingFrameRate = it }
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
        stringResource(R.string.pc_mirror_frame_rate), SCREEN_FRAME_RATES, selected, onSelect,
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
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        choices.forEachIndexed { index, value ->
            SegmentedButton(
                selected = value == selected,
                onClick = { onSelect(value) },
                shape = SegmentedButtonDefaults.itemShape(index, choices.size),
                modifier = Modifier.weight(1f),
                icon = {},
            ) { FitLabel(label(value)) }
        }
    }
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
    val path = remember { Path() }
    Canvas(modifier = modifier.size(18.dp)) {
        val w = size.width
        val h = size.height
        val stroke = Stroke(
            width = 1.9.dp.toPx(),
            cap = StrokeCap.Round,
            join = StrokeJoin.Round,
        )
        fun sx(v: Float) = (v / 24f) * w
        fun sy(v: Float) = (v / 24f) * h

        path.rewind()
        if (!isFullScreen) {
            // Four outward corner brackets (expand to full screen)
            path.moveTo(sx(4f), sy(9f))
            path.lineTo(sx(4f), sy(4f))
            path.lineTo(sx(9f), sy(4f))

            path.moveTo(sx(15f), sy(4f))
            path.lineTo(sx(20f), sy(4f))
            path.lineTo(sx(20f), sy(9f))

            path.moveTo(sx(20f), sy(15f))
            path.lineTo(sx(20f), sy(20f))
            path.lineTo(sx(15f), sy(20f))

            path.moveTo(sx(9f), sy(20f))
            path.lineTo(sx(4f), sy(20f))
            path.lineTo(sx(4f), sy(15f))
        } else {
            // Four inward corner brackets (collapse full screen)
            path.moveTo(sx(4f), sy(9f))
            path.lineTo(sx(9f), sy(9f))
            path.lineTo(sx(9f), sy(4f))

            path.moveTo(sx(15f), sy(4f))
            path.lineTo(sx(15f), sy(9f))
            path.lineTo(sx(20f), sy(9f))

            path.moveTo(sx(20f), sy(15f))
            path.lineTo(sx(15f), sy(15f))
            path.lineTo(sx(15f), sy(20f))

            path.moveTo(sx(9f), sy(20f))
            path.lineTo(sx(9f), sy(15f))
            path.lineTo(sx(4f), sy(15f))
        }
        drawPath(path = path, color = Color.White, style = stroke)
    }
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
) {
    val tapSlop = viewConfiguration.touchSlop
    val scrollStepPx = 16.dp.toPx().coerceAtLeast(1f)
    val tapTimeoutMs = 280L

    awaitEachGesture {
        val cw = size.width.toFloat().coerceAtLeast(1f)
        val ch = size.height.toFloat().coerceAtLeast(1f)
        val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect())

        val first = awaitFirstDown(requireUnconsumed = false)
        val downTime = SystemClock.uptimeMillis()
        var maxPointers = 1
        var totalMoved = 0f
        var movedPastSlop = false
        var holdDragging = false
        var twoFingerGesture = false
        var didTwoFingerScroll = false
        var didPinch = false
        var twoFingerKind = TwoFingerKind.Undecided
        var spreadAtStart = 0f
        var centroidAtStart = Offset.Zero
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
                        spreadAtStart = event.calculateCentroidSize()
                        centroidAtStart = event.calculateCentroid()
                    }
                    if (twoFingerKind == TwoFingerKind.Undecided) {
                        val spread = event.calculateCentroidSize()
                        val centroid = event.calculateCentroid()
                        twoFingerKind = when {
                            abs(spread - spreadAtStart) > tapSlop -> TwoFingerKind.Zoom
                            (centroid - centroidAtStart).getDistance() > tapSlop -> TwoFingerKind.Scroll
                            else -> TwoFingerKind.Undecided
                        }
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

private fun mirrorStrokeIcon(name: String, path: String): ImageVector =
    ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).addPath(
        pathData = PathParser().parsePathString(path).toNodes(),
        fill = null,
        stroke = SolidColor(Color.White),
        strokeLineWidth = 1.8f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build()

private fun mouseClickIcon(name: String, fillPath: String): ImageVector =
    ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).addPath(
        pathData = PathParser().parsePathString(fillPath).toNodes(),
        fill = SolidColor(Color.White),
    ).addPath(
        pathData = PathParser().parsePathString(
            "M7,9A5,5 0 0,1 17,9V15A5,5 0 0,1 7,15Z M12,4V10 M7,10H17",
        ).toNodes(),
        fill = null,
        stroke = SolidColor(Color.White),
        strokeLineWidth = 1.8f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build()

private val TouchModeIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorTouchMode", "M12,10V19 M9.5,14V18A2.5,2.5 0 0,0 14.5,18V14 M7.5,10A4.5,4.5 0 0,1 16.5,10")
}

private val MouseModeIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorMouseMode", "M6,4L6,18L10,14L13,20L15,19L12,13L18,13Z")
}

private val LeftClickIcon: ImageVector by lazy {
    mouseClickIcon("MirrorLeftClick", "M7,10V9A5,5 0 0,1 12,4V10Z")
}

private val RightClickIcon: ImageVector by lazy {
    mouseClickIcon("MirrorRightClick", "M12,4A5,5 0 0,1 17,9V10H12Z")
}

private val KeyboardIcon: ImageVector by lazy {
    mirrorStrokeIcon(
        "MirrorKeyboard",
        "M3,7A1.5,1.5 0 0,1 4.5,5.5H19.5A1.5,1.5 0 0,1 21,7V17A1.5,1.5 0 0,1 19.5,18.5H4.5A1.5,1.5 0 0,1 3,17Z M6.5,9.5H7.5 M10.5,9.5H11.5 M14.5,9.5H15.5 M17.5,9.5H17.6 M6.5,12.5H7.5 M10.5,12.5H11.5 M14.5,12.5H15.5 M8,15.5H16",
    )
}

private val CopyIcon: ImageVector by lazy {
    mirrorStrokeIcon(
        "MirrorCopy",
        "M9,9H18A1,1 0 0,1 19,10V18A1,1 0 0,1 18,19H10A1,1 0 0,1 9,18Z M5,15V6A1,1 0 0,1 6,5H15",
    )
}

private val PasteIcon: ImageVector by lazy {
    mirrorStrokeIcon(
        "MirrorPaste",
        "M9,4H15V7H9Z M9,5.5H6.5A1.5,1.5 0 0,0 5,7V18.5A1.5,1.5 0 0,0 6.5,20H17.5A1.5,1.5 0 0,0 19,18.5V7A1.5,1.5 0 0,0 17.5,5.5H15",
    )
}

private val TaskViewIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorTaskView", "M4,5H11V11H4Z M14,5H20V11H14Z M7,14H17V19H7Z")
}

private val SwitchWindowIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorSwitchWindow", "M4,7H15V15H4Z M9,15V18H20V10H15")
}

private val UndoIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorUndo", "M9,6L5,10L9,14 M5,10H14.5A4.5,4.5 0 0,1 14.5,19H11")
}

private val ScreenIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorScreen", "M3.5,5.5H20.5V15.5H3.5Z M12,15.5V19 M8.5,19H15.5")
}

private val EnterKeyIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorEnterKey", "M19,7V13H6 M10,9L6,13L10,17")
}

private val BackspaceKeyIcon: ImageVector by lazy {
    mirrorStrokeIcon("MirrorBackspaceKey", "M21,6H9L3,12L9,18H21V6Z M12,9.5L17,14.5 M17,9.5L12,14.5")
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
private data class PcViewInfo(val sendsSound: Boolean, val online: Boolean) {
    companion object {
        fun of(pc: app.nectarlink.android.core.Device?) =
            PcViewInfo(sendsSound = pc?.has(PcViewerSound.CAPABILITY) == true, online = pc?.online == true)
    }
}
