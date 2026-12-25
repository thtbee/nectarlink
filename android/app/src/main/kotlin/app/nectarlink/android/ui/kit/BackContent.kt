// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.rememberLifecycleOwner
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long a page is on show before the one below it is made ready, where it isn't yet. */
private const val READY_AFTER_MS = 100L

/** How long nothing changed before a [Covered.FRESH] page catches up. */
private const val CALM_AFTER_MS = 300L

/** How a page comes and the one before it goes, when no finger moves them. */
internal class PageMove(
    /** Where the new page starts and the old one ends, beside their place, in pixels of a page this wide. */
    val from: Density.(width: Float) -> Float = { 0f },
    val to: Density.(width: Float) -> Float = { 0f },
    val arriveMs: Int = Motion.NORMAL,
    val arriveAfterMs: Int = 0,
    val leaveMs: Int = Motion.FAST,
)

/** What a page is while another covers it. */
internal enum class Covered {
    /** Not made: for one with the camera, the window's brightness or bars, or a stream in its hands. */
    GONE,

    /** Made, as it was last. */
    KEPT,

    /** Made, and caught up with what changed once that's calm: a page of settings. */
    FRESH,
}

/** What a page knows of its place in [BackContent]. */
@Stable
interface PageScope {
    /** It's the page on show, and nothing moves. */
    val settled: Boolean
}

/**
 * Whether this is on a page on show, not one kept under another. A dialog is a window of its own:
 * one that comes back with its page has to ask, or it opens over the page that covers it.
 */
internal val LocalOnShow = compositionLocalOf { true }

/**
 * Pages over pages, with one way back for all of them. A back swipe shows where it leads, the way
 * Android does between apps ([BackMotion]): the page follows the finger and the one below is
 * there from the first moment. Let go, it leaves; pulled back, it settles again. Every other
 * change plays [move], and can be turned around halfway.
 *
 * To be there from the first moment, the page [below] stays made while another covers it: not
 * drawn, not touched and not read out, with its lifecycle stopped and what it shows as it was.
 * Where one is [Covered.GONE], Back plays [move] too.
 *
 * A handler inside a page (closing full screen, a step back in a form) comes before this one.
 */
@Composable
internal fun <T : Any> BackContent(
    target: T,
    /** What Back shows, or null where there's nothing under this page for it. */
    below: T?,
    onBack: () -> Unit,
    contentKey: (T) -> Any,
    /** How the pages change without a finger, or null for at once. */
    move: (from: T, to: T) -> PageMove?,
    covered: (T) -> Covered,
    modifier: Modifier = Modifier,
    content: @Composable PageScope.(T) -> Unit,
) {
    val reduced = LocalReducedMotion.current
    val density = LocalDensity.current
    val view = LocalView.current
    val focus = LocalFocusManager.current
    val dispatcher = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
    val scope = rememberCoroutineScope()
    val key = contentKey(target)
    val pages = remember { BackPages(target, key, scope) }
    val belowKey = below?.let(contentKey)
    val way by rememberUpdatedState(Way(key, belowKey, onBack))

    // Before the pages, so a handler of their own is asked first.
    PredictiveBackHandler(enabled = below != null) { events ->
        val start = way
        var held: BackSwipe? = null
        try {
            events.collect { event ->
                if (reduced || start.below == null || !event.progress.isFinite()) return@collect
                // Something else opened, or closed what it leads to: it's not this finger's any more.
                if (!way.sameAs(start)) {
                    held?.let(pages::putBack)
                    return@collect
                }
                if (held == null) {
                    if (!pages.isMade(start.below) && !pages.prepareNow(below, start.below, covered)) return@collect
                    held = pages.hold(start.below, event)
                }
                val at = event.frameTimeMillis.takeIf { it > 0 } ?: SystemClock.uptimeMillis()
                held?.follow(event.progress, event.touchY, at)
            }
            if (way.sameAs(start)) {
                held?.let { pages.release(it, SystemClock.uptimeMillis()) }
                way.onBack()
            } else {
                held?.let(pages::putBack)
            }
        } catch (e: CancellationException) {
            held?.let(pages::putBack)
            throw e
        }
    }
    // Back again before the page it led to runs: that page's own handlers come first, and they
    // only answer once it does.
    BackHandler(enabled = below == null && pages.isWaking) {
        pages.wake()
        scope.launch {
            repeat(2) { withFrameNanos { } }
            dispatcher?.onBackPressed()
        }
    }

    var width by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(key) {
        val from = pages.current
        if (from.key != key) focus.clearFocus()
        val change = move(from.value, target)
        val places = change?.let { MovePlaces(it.from(density, width), it.to(density, width)) }
        // Without the focus, the app has a dialog, a sheet or a menu open over the page: windows of
        // their own, which would stay over the next one too.
        val stays = covered(from.value) != Covered.GONE && view.hasWindowFocus()
        pages.show(target, key, belowKey, stays, change, places)
    }
    // The page below, where it isn't there yet: the first one was opened by a link, or came back
    // from being closed by Android.
    LaunchedEffect(key, belowKey, pages.still) {
        if (below == null || belowKey == null || !pages.still || pages.isMade(belowKey)) return@LaunchedEffect
        delay(READY_AFTER_MS)
        pages.prepareNow(below, belowKey, covered)
    }
    var caughtUp by remember { mutableIntStateOf(0) }
    if (below != null && covered(below) == Covered.FRESH) {
        LaunchedEffect(content, pages.still) {
            delay(CALM_AFTER_MS)
            if (pages.still) caughtUp++
        }
    }

    val ground = MaterialTheme.colorScheme.background.takeIf { it.alpha == 1f } ?: MaterialTheme.colorScheme.surface
    val look = Look(screenCorner(), ground, BackMotion.dim(ground.luminance() < 0.5f))
    Box(
        modifier
            .fillMaxSize()
            .onSizeChanged { width = it.width.toFloat() }
            .untouchable { pages.untouchable }
            // Beside a list or a rail, a page that moves stays on its own side.
            .graphicsLayer { clip = pages.swiping }
            // Under both pages, as dark as the one below.
            .drawBehind {
                if (pages.swiping) {
                    drawRect(ground)
                    drawRect(Color.Black, alpha = pages.shade() * look.dim)
                }
            },
    ) {
        for (page in pages.made()) {
            key(page.key) {
                val fresh = page.key == belowKey && covered(page.value) == Covered.FRESH
                PageBox(page, if (page.key == key) target else page.value, pages, look, if (fresh) caughtUp else STAY, content)
            }
        }
    }
}

/** Where Back leads, as navigation has it now. */
private class Way(val from: Any, val below: Any?, val onBack: () -> Unit) {
    fun sameAs(other: Way) = from == other.from && below == other.below
}

private fun <T : Any> BackPages<T>.prepareNow(below: T?, key: Any, covered: (T) -> Covered): Boolean {
    if (below == null || covered(below) == Covered.GONE) return false
    prepare(below, key)
    return true
}

/** Takes every touch before what's inside while [taken]. */
private fun Modifier.untouchable(taken: () -> Boolean) = pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (taken()) event.changes.forEach { it.consume() }
        }
    }
}

private data class Look(val corner: Float, val ground: Color, val dim: Float)

/** For a page that doesn't catch up. */
private const val STAY = -1

/** What a covered page showed last. */
private class Kept<T>(var value: T, var caughtUp: Int, var content: @Composable PageScope.(T) -> Unit)

@Composable
private fun <T : Any> PageBox(
    page: BackPage<T>,
    value: T,
    pages: BackPages<T>,
    look: Look,
    caughtUp: Int,
    content: @Composable PageScope.(T) -> Unit,
) {
    val live by remember(pages, page) { derivedStateOf { pages.isLive(page.key) } }
    // Covered, it stays as it was: what goes on meanwhile isn't worth the work until it's back,
    // or until it's calm.
    val kept = remember { Kept(value, caughtUp, content) }
    if (live || (caughtUp != STAY && kept.caughtUp != caughtUp)) {
        kept.value = value
        kept.content = content
        kept.caughtUp = caughtUp
    }
    val own = remember(pages, page) {
        object : PageScope {
            override val settled: Boolean get() = pages.isSettled(page.key)
        }
    }
    val owner = rememberLifecycleOwner(maxLifecycle = if (live) Lifecycle.State.RESUMED else Lifecycle.State.CREATED)
    val lifted by remember(pages) { derivedStateOf { pages.swiping } }
    Box(
        Modifier
            .zIndex(if (pages.isOnTop(page.key)) 1f else 0f)
            .fillMaxSize()
            // Measured but not placed: ready to be drawn, and not drawn, touched or read out.
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                layout(placeable.width, placeable.height) { if (pages.isDrawn(page.key)) placeable.place(0, 0) }
            }
            .graphicsLayer { with(pages) { place(page, look.corner) } }
            // Pages lie on the window's own background; one that moves over another needs it with it.
            .drawBehind { if (lifted) drawRect(look.ground) }
            .drawWithContent {
                drawContent()
                if (lifted) drawRect(Color.Black, alpha = pages.shade(page.key) * look.dim)
            },
    ) {
        CompositionLocalProvider(
            LocalLifecycleOwner provides owner,
            LocalOnShow provides (LocalOnShow.current && live),
        ) { kept.content(own, kept.value) }
    }
}

/** The round corners of the screen, in pixels: what a page lifted off it has too. */
@Composable
private fun screenCorner(): Float {
    val view = LocalView.current
    val fallback = with(LocalDensity.current) { 28.dp.toPx() }
    return remember(view, view.rootWindowInsets) {
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) return@remember fallback
        val insets = view.rootWindowInsets ?: return@remember fallback
        insets.getRoundedCorner(android.view.RoundedCorner.POSITION_TOP_LEFT)?.radius?.toFloat() ?: 0f
    }
}
