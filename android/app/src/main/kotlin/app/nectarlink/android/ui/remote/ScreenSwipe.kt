// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.content.Context
import android.view.TextureView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.ScreenSwipeMath as M
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The live picture of [index] as it last showed, drawn while it moves: the video can't. */
internal class PageSnapshot(val index: Int, val image: ImageBitmap, val aspect: Float, val zoom: PcZoom)

/**
 * After the switch that made generation [gen], to the PC's screen [display],
 * the decoder takes only packets from that screen, or where the PC doesn't
 * say, from a format numbered above [since] (see [ScreenSwipeMath.freshPacket]).
 */
internal data class StreamGate(val gen: Int = 0, val since: Long = -1L, val display: Int? = null)

/** The viewer's one video view, for a still of it. Cleared when the view goes. */
internal class TextureRef {
    var view: TextureView? = null
}

/** The touch on the picture now, so a switch can let go of its press. */
internal class PressRef {
    var press: PcPress? = null
}

/**
 * How far the fingers moved together since the last event: the mean move of
 * those down before and now, so a finger landing or lifting doesn't jump it.
 */
internal fun PointerEvent.sharedMove(): Offset {
    var x = 0f
    var y = 0f
    var n = 0
    for (i in 0 until changes.size) {
        val c = changes[i]
        if (c.pressed && c.previousPressed) {
            x += c.position.x - c.previousPosition.x
            y += c.position.y - c.previousPosition.y
            n++
        }
    }
    return if (n == 0) Offset.Zero else Offset(x / n, y / n)
}

/**
 * Swiping between the PC's screens in the viewer: the page the viewer shows
 * (its [anchor]), the one sliding in or out beside it, and the wait for a new
 * screen's first frame. The view feeds it the drag and draws what it says.
 * Everything here runs on the main thread.
 */
@Stable
internal class ScreenSwipeState(private val scope: CoroutineScope) {
    // Set by the view on each composition.
    /** How many screens the PC has; below 2 there's nothing to swipe to. */
    var count = 0
    /** The picture's width, for the commit distance and the shrink. */
    var widthPx = 1f
    var gapPx = 0f
    var density = 1f
    var reduced = false
    /** A page's width on the phone, at its own shape. */
    var pageWidth: (Int) -> Float = { widthPx }
    /** Takes a still of the live picture, which shows [anchor]. */
    var snapshotLive: () -> PageSnapshot? = { null }
    var onCommit: (target: Int) -> Unit = {}
    var onCrossed: () -> Unit = {}

    /** The screen the viewer shows, or is switching to. */
    var anchor by mutableIntStateOf(0)
        private set
    /** The screen beside it, sliding in during a drag or out after a switch. */
    var neighbour by mutableStateOf<Int?>(null)
        private set
    /** Which side [neighbour] is on (1 right, -1 left), or 0 to follow the offset. */
    private var side by mutableIntStateOf(0)

    /** Three fingers are moving the pages. */
    var dragging by mutableStateOf(false)
        private set
    private var pinned by mutableStateOf(false)
    private var dragOffset by mutableFloatStateOf(0f)
    private var raw = 0f
    private val settle = Animatable(0f)
    private var settleJob: Job? = null

    /** Letting go now would switch: the target lights up in the pill. */
    var crossed by mutableStateOf(false)
        private set
    /** Switched, and the new screen's first frame hasn't come: its card shows. */
    var awaitingFrame by mutableStateOf(false)
        private set
    /** The card's progress ring, after a while. */
    var ring by mutableStateOf(false)
        private set
    private var ringJob: Job? = null
    var snapshot by mutableStateOf<PageSnapshot?>(null)
        private set
    /** The live picture fading in over the card. */
    val fade = Animatable(1f)
    private var boundsAnimation = false

    var pill by mutableStateOf(false)
        private set
    var hint by mutableStateOf(false)
        private set
    /** Bumped each time the commit point is crossed, for the pill's nudge. */
    var crossings by mutableIntStateOf(0)
        private set
    private var pillJob: Job? = null

    /** Where the pages are: 0 at rest, negative while the next screen comes in. */
    val offset: Float get() = if (pinned) dragOffset else settle.value

    /** The offset as drawn: with animations off, nothing moves. */
    val shownOffset: Float get() = if (reduced) 0f else offset

    val busy: Boolean get() = dragging || awaitingFrame || settleJob?.isActive == true

    /** Whether the live video shows the anchor now, rather than a still or its card. */
    val liveShowing: Boolean get() = !awaitingFrame && snapshot?.index != anchor

    fun neighbourSide(): Int = when {
        side != 0 -> side
        offset < 0f -> 1
        else -> -1
    }

    /** How much the pages have shrunk, 1 at rest. */
    fun scale(): Float {
        if (reduced) return 1f
        val n = neighbour
        val d = M.restDistance(offset, pageWidth(anchor), n?.let(pageWidth), gapPx)
        return M.scale(M.progress(d, widthPx))
    }

    /** The corner radius in pixels, at least [base]. */
    fun cornerPx(base: Float): Float {
        if (reduced) return base
        val n = neighbour
        val d = M.restDistance(offset, pageWidth(anchor), n?.let(pageWidth), gapPx)
        return max(base, M.CORNER_DP * density * M.progress(d, widthPx))
    }

    /** How far the neighbour's centre is from the middle. */
    fun neighbourOffset(): Float {
        val n = neighbour ?: return 0f
        return shownOffset + neighbourSide() * M.spacing(pageWidth(anchor), pageWidth(n), scale(), gapPx)
    }

    /** The view keeps the anchor on the screen that streams, while nothing is under way. */
    fun follow(index: Int) {
        if (!busy && snapshot == null) anchor = index
    }

    /** Three fingers went sideways: the pages follow them from here. */
    fun begin(): Boolean {
        if (count < 2 || dragging) return false
        val from = offset
        settleJob?.cancel()
        settleJob = null
        if (!awaitingFrame && snapshot?.index != anchor) snapshotLive()?.let { snapshot = it }
        side = 0
        raw = from
        dragOffset = from
        pinned = true
        dragging = true
        crossed = false
        neighbour = M.target(anchor, M.direction(from), count)
        showPill(null)
        return true
    }

    fun drag(dx: Float) {
        if (!dragging) return
        raw += dx
        dragOffset = M.dragOffset(raw, widthPx, anchor, count)
        neighbour = M.target(anchor, M.direction(dragOffset), count)
        val now = M.crossed(dragOffset, widthPx, anchor, count)
        if (now && !crossed) {
            crossings++
            onCrossed()
        }
        crossed = now
    }

    /** The fingers lifted at [velocityPxPerS]: switch or spring back. */
    fun end(velocityPxPerS: Float) {
        if (!dragging) return
        dragging = false
        crossed = false
        val from = dragOffset
        val dir = M.commit(from, velocityPxPerS, widthPx, density, anchor, count)
        if (dir != 0) {
            switchTo(anchor + dir, dir, from, velocityPxPerS)
        } else {
            cancel(from, velocityPxPerS)
        }
    }

    /** The gesture stopped without the fingers lifting (the view went away or restarted). */
    fun abandon() {
        if (!dragging) return
        dragging = false
        crossed = false
        cancel(dragOffset, 0f)
    }

    /** The Screen button: the next screen, round to the first after the last. */
    fun cycle() {
        if (count < 2 || dragging) return
        switchTo((anchor + 1) % count, 1, offset, 0f)
    }

    /** A screen picked from the list: straight to it, sliding in from the side it lies on. */
    fun goTo(target: Int) {
        if (count < 2 || dragging || target == anchor || target !in 0 until count) return
        switchTo(target, if (target > anchor) 1 else -1, offset, 0f)
    }

    private fun switchTo(target: Int, dir: Int, from: Float, velocity: Float) {
        val old = anchor
        if (!awaitingFrame && snapshot?.index != old) snapshotLive()?.let { snapshot = it }
        val oldWidth = pageWidth(old)
        val newWidth = pageWidth(target)
        val n = neighbour
        val d = M.restDistance(from, oldWidth, n?.let(pageWidth), gapPx)
        val s = M.scale(M.progress(d, widthPx))
        val start = from + dir * M.spacing(oldWidth, newWidth, s, gapPx)
        anchor = target
        neighbour = old
        side = -dir
        // Hidden until the new screen's first frame, which then fades in from nothing.
        scope.launch(start = CoroutineStart.UNDISPATCHED) { fade.snapTo(0f) }
        awaitingFrame = true
        boundsAnimation = false
        ring = false
        ringJob?.cancel()
        ringJob = scope.launch {
            delay(M.RING_DELAY_MS)
            if (awaitingFrame) ring = true
        }
        showPill(null)
        onCommit(target)
        settleFrom(start, velocity) {
            neighbour = null
            side = 0
            if (snapshot?.index != anchor) snapshot = null
        }
    }

    private fun cancel(from: Float, velocity: Float) {
        side = neighbourSide()
        settleFrom(from, velocity) {
            neighbour = null
            side = 0
            // Back to the live picture, or to the card of a screen still on its way.
            snapshot = null
            if (!awaitingFrame) showPill(M.PILL_HOLD_MS)
        }
    }

    private fun settleFrom(start: Float, velocity: Float, done: () -> Unit) {
        settleJob?.cancel()
        // Pinned until the spring takes over, so no frame shows it elsewhere.
        dragOffset = start
        pinned = true
        settleJob = scope.launch {
            settle.snapTo(start)
            pinned = false
            if (!reduced) {
                settle.animateTo(
                    0f,
                    spring(dampingRatio = M.SPRING_DAMPING, stiffness = M.SPRING_STIFFNESS),
                    initialVelocity = velocity,
                )
            } else {
                settle.snapTo(0f)
            }
            done()
        }
    }

    /** The new screen's first frame is on the video: it fades in over the card. */
    fun frameArrived() {
        if (!awaitingFrame) return
        ringJob?.cancel()
        ring = false
        boundsAnimation = true
        awaitingFrame = false
        if (snapshot?.index == anchor) snapshot = null
        scope.launch {
            fade.animateTo(
                1f,
                tween(if (reduced) M.REDUCED_FADE_IN_MS else M.FADE_IN_MS, easing = FastOutSlowInEasing),
            )
        }
        // A tip on show keeps its own time.
        if (!dragging) showPill(if (hint) M.HINT_MS else M.PILL_HOLD_MS)
    }

    /** Whether the picture should grow to its real shape, once, after it arrived. */
    fun takeBoundsAnimation(): Boolean = boundsAnimation.also { boundsAnimation = false }

    /** The phone turned or the viewer changed size: drop a drag, finish a move. */
    fun sizeChanged() {
        if (dragging) {
            dragging = false
            crossed = false
        } else if (settleJob?.isActive != true) {
            return
        }
        settleJob?.cancel()
        dragOffset = 0f
        pinned = true
        settleJob = scope.launch {
            settle.snapTo(0f)
            pinned = false
        }
        neighbour = null
        side = 0
        snapshot = null
        if (!awaitingFrame) showPill(M.PILL_HOLD_MS)
    }

    /** A new viewing attempt starts with nothing under way. */
    fun reset(index: Int) {
        settleJob?.cancel()
        ringJob?.cancel()
        pillJob?.cancel()
        dragging = false
        crossed = false
        pinned = true
        dragOffset = 0f
        settleJob = scope.launch(start = CoroutineStart.UNDISPATCHED) {
            settle.snapTo(0f)
            fade.snapTo(1f)
            pinned = false
        }
        awaitingFrame = false
        ring = false
        snapshot = null
        neighbour = null
        side = 0
        anchor = index
        pill = false
        hint = false
    }

    /** The first-time tip: the pill with a line on how to swipe. */
    fun showHint() {
        hint = true
        showPill(M.HINT_MS)
    }

    private fun showPill(holdMs: Long?) {
        pillJob?.cancel()
        pill = true
        if (holdMs == null) return
        pillJob = scope.launch {
            delay(holdMs)
            if (!dragging && !awaitingFrame) {
                pill = false
                hint = false
            }
        }
    }
}

/**
 * Places a page of the swipe at [aspect], fitted and centred in the viewer
 * like the video, and moves it: the anchor page when [neighbourPage] is false.
 */
internal fun Modifier.swipePage(
    swipe: ScreenSwipeState,
    neighbourPage: Boolean,
    aspect: () -> Float,
    baseCorner: Dp,
    alpha: () -> Float = { 1f },
    // False lets a zoomed picture draw past its frame (full screen); the viewer clips it.
    clip: () -> Boolean = { true },
): Modifier = layout { measurable, constraints ->
    val cw = constraints.maxWidth.toFloat().coerceAtLeast(1f)
    val ch = constraints.maxHeight.toFloat().coerceAtLeast(1f)
    val vp = PcMirrorMath.computeVideoViewport(cw, ch, aspect())
    val w = vp.width.roundToInt().coerceIn(1, constraints.maxWidth.coerceAtLeast(1))
    val h = vp.height.roundToInt().coerceIn(1, constraints.maxHeight.coerceAtLeast(1))
    val placeable = measurable.measure(Constraints.fixed(w, h))
    val base = baseCorner.toPx()
    layout(constraints.maxWidth, constraints.maxHeight) {
        placeable.placeWithLayer(vp.left.roundToInt(), vp.top.roundToInt()) {
            val s = swipe.scale()
            translationX = if (neighbourPage) swipe.neighbourOffset() else swipe.shownOffset
            scaleX = s
            scaleY = s
            shape = RoundedCornerShape(swipe.cornerPx(base))
            this.clip = clip()
            this.alpha = alpha()
        }
    }
}

/** A still of the live picture, zoomed as it was. */
@Composable
internal fun SnapshotPage(snapshot: PageSnapshot, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier
            .background(Color.Black)
            .graphicsLayer {
                transformOrigin = TransformOrigin(0f, 0f)
                scaleX = snapshot.zoom.scale
                scaleY = snapshot.zoom.scale
                translationX = snapshot.zoom.x * size.width
                translationY = snapshot.zoom.y * size.height
            },
    ) {
        Image(
            bitmap = snapshot.image,
            contentDescription = null,
            contentScale = ContentScale.FillBounds,
            modifier = Modifier.fillMaxSize(),
        )
    }
}

/** A screen whose picture isn't here yet: its number and size, at its own shape. */
@Composable
internal fun ScreenCard(number: Int, width: Int, height: Int, ring: Boolean, modifier: Modifier = Modifier) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .background(Color.Black)
            .background(Color.White.copy(alpha = 0.06f)),
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                stringResource(R.string.pc_mirror_screen, number),
                style = MaterialTheme.typography.titleSmall,
                color = Color.White.copy(alpha = 0.86f),
                maxLines = 1,
            )
            if (width > 0 && height > 0) {
                Text(
                    stringResource(R.string.pc_mirror_resolution, width, height),
                    style = MaterialTheme.typography.labelSmall,
                    color = Color.White.copy(alpha = 0.5f),
                    maxLines = 1,
                )
            }
            // The ring's place is kept, so the label doesn't move when it shows.
            Box(Modifier.padding(top = 6.dp).size(20.dp)) {
                if (ring) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(20.dp),
                        strokeWidth = 2.dp,
                        color = Color.White.copy(alpha = 0.85f),
                        trackColor = Color.White.copy(alpha = 0.18f),
                    )
                }
            }
        }
    }
}

/** One screen in the pill: its shape, and whether it's shown or the swipe's target. */
internal class PillScreen(val widthDp: Float, val current: Boolean, val target: Boolean)

/**
 * Which screen shows, as a small shape for each, at the top of the picture.
 * TalkBack reads "Screen 2 of 3" when it changes.
 */
@Composable
internal fun ScreenPill(
    visible: Boolean,
    screens: List<PillScreen>,
    current: Int,
    hint: Boolean,
    crossings: Int,
    reduced: Boolean,
    modifier: Modifier = Modifier,
) {
    val description = stringResource(R.string.pc_mirror_screen_of, current + 1, screens.size)
    val hintText = stringResource(R.string.pc_mirror_swipe_screens_hint)
    val nudge = remember { Animatable(1f) }
    LaunchedEffect(crossings) {
        if (crossings == 0 || reduced) return@LaunchedEffect
        nudge.animateTo(1.08f, tween(90, easing = FastOutSlowInEasing))
        nudge.animateTo(1f, tween(90, easing = FastOutSlowInEasing))
    }
    AnimatedVisibility(
        visible = visible,
        enter = if (reduced) EnterTransition.None else fadeIn(tween(M.PILL_IN_MS)),
        exit = if (reduced) ExitTransition.None else fadeOut(tween(M.PILL_OUT_MS)),
        modifier = modifier,
    ) {
        Row(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .graphicsLayer {
                    scaleX = nudge.value
                    scaleY = nudge.value
                }
                .background(Color.Black.copy(alpha = 0.58f), RoundedCornerShape(percent = 50))
                .padding(horizontal = 11.dp, vertical = 7.dp)
                .semantics {
                    liveRegion = LiveRegionMode.Polite
                    contentDescription = if (hint) "$description. $hintText" else description
                },
        ) {
            screens.forEach { screen ->
                val color by animateColorAsState(
                    targetValue = when {
                        screen.current -> Color.White
                        screen.target -> Color.White.copy(alpha = 0.72f)
                        else -> Color.White.copy(alpha = 0.38f)
                    },
                    animationSpec = tween(if (reduced) 0 else 160),
                    label = "pill screen",
                )
                Box(
                    Modifier
                        .size(width = screen.widthDp.dp, height = M.SHAPE_HEIGHT_DP.dp)
                        .background(color, RoundedCornerShape(2.dp)),
                )
            }
            if (hint) {
                Text(
                    hintText,
                    style = MaterialTheme.typography.labelMedium,
                    color = Color.White,
                    maxLines = 2,
                    modifier = Modifier.padding(start = 4.dp),
                )
            }
        }
    }
}

/** The swipe tip shows once by itself, and once on the first tap of the Screen button. */
internal object ScreenSwipeTips {
    private const val PREFS = "pc_viewer"
    private const val SWIPE_HINT = "swipe_screens_hint_shown"
    private const val BUTTON_HINT = "screen_button_hint_shown"

    /** True the first time only. */
    fun takeSwipeHint(context: Context): Boolean = take(context, SWIPE_HINT)

    fun takeButtonHint(context: Context): Boolean = take(context, BUTTON_HINT)

    private fun take(context: Context, key: String): Boolean {
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (prefs.getBoolean(key, false)) return false
        prefs.edit { putBoolean(key, true) }
        return true
    }
}
