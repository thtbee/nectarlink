// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.kit

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentScope
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.animateDp
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** How long the whole way back is, which a finger moves along ([PREVIEW_SHARE] of it). */
private const val BACK_MS = 300

/** A finger takes the page this far; the rest, where it goes, plays once it's let go. */
private const val PREVIEW_SHARE = 0.6f

/** How small the page gets under a finger. */
private const val PREVIEW_SCALE = 0.92f

/**
 * Pages over pages, with one way back for all of them. A back swipe shows where it leads: the
 * page follows the finger, a little smaller and with round corners, and the one under it
 * brightens. Let go, it leaves; pulled back, it settles again. Every other move plays
 * [transitionSpec], and can be turned around halfway.
 *
 * A handler inside a page (closing full screen, a step back in a form) comes before this one.
 */
@Composable
fun <T : Any> BackContent(
    target: T,
    /** What Back shows, or null where there's nothing under this page for it. */
    below: T?,
    onBack: () -> Unit,
    contentKey: (T) -> Any,
    transitionSpec: AnimatedContentTransitionScope<T>.() -> ContentTransform,
    modifier: Modifier = Modifier,
    content: @Composable AnimatedContentScope.(T) -> Unit,
) {
    val reduced = LocalReducedMotion.current
    val scope = rememberCoroutineScope()
    val seek = remember { SeekableTransitionState(target) }
    var swiping by remember { mutableStateOf(false) }
    val under by rememberUpdatedState(below)
    val shown by rememberUpdatedState(target)
    val back by rememberUpdatedState(onBack)

    // Before the pages, so a handler of their own is asked first.
    PredictiveBackHandler(enabled = below != null) { events ->
        try {
            val to = under
            events.collect { event ->
                if (to == null || reduced) return@collect
                swiping = true
                seek.seekTo((event.progress * PREVIEW_SHARE).coerceIn(0f, 1f), to)
            }
            back()
        } catch (e: CancellationException) {
            if (swiping) {
                scope.launch {
                    Animatable(seek.fraction).animateTo(0f, Motion.snappy()) {
                        val fraction = value.coerceIn(0f, 1f)
                        scope.launch { if (swiping) seek.seekTo(fraction) }
                    }
                    swiping = false
                    seek.snapTo(shown)
                }
            }
            throw e
        }
    }
    LaunchedEffect(target) {
        if (seek.currentState != target || seek.targetState != target) seek.animateTo(target)
        swiping = false
    }

    val page = MaterialTheme.colorScheme.background.takeIf { it.alpha == 1f } ?: MaterialTheme.colorScheme.surface
    val edge = MaterialTheme.colorScheme.outline
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    rememberTransition(seek, label = "pages").AnimatedContent(
        modifier = modifier.fillMaxSize(),
        contentKey = contentKey,
        transitionSpec = { if (swiping) swipeAway(rtl) else transitionSpec() },
    ) { value ->
        val corner = transition.animateDp(label = "page_corner") { state ->
            if (swiping && state == EnterExitState.PostExit) 28.dp else 0.dp
        }
        val leaving = swiping && transition.targetState == EnterExitState.PostExit
        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer {
                    if (corner.value > 0.dp) {
                        shape = RoundedCornerShape(corner.value)
                        clip = true
                    }
                }
                // Pages lie on the window's own background; one that moves over another needs it with it.
                .then(if (leaving) Modifier.drawBehind { drawRect(page) } else Modifier)
                // Half of it lies outside the page and is cut off with its corners.
                .drawWithContent {
                    drawContent()
                    if (leaving && corner.value > 0.dp) {
                        drawRoundRect(edge, cornerRadius = CornerRadius(corner.value.toPx()), style = Stroke(2.dp.toPx()))
                    }
                },
        ) { content(value) }
    }
}

/** The page shrinks under the finger over [PREVIEW_SHARE] of the way, then slides off and fades. */
private fun swipeAway(rtl: Boolean): ContentTransform = ContentTransform(
    targetContentEnter = fadeIn(tween(BACK_MS, easing = LinearEasing), initialAlpha = 0.6f),
    initialContentExit = scaleOut(tween((BACK_MS * PREVIEW_SHARE).toInt(), easing = LinearEasing), targetScale = PREVIEW_SCALE) +
        slideOutHorizontally(tween(BACK_MS, easing = LinearEasing)) { width -> (if (rtl) -width else width) / 8 } +
        fadeOut(tween((BACK_MS * (1 - PREVIEW_SHARE)).toInt(), delayMillis = (BACK_MS * PREVIEW_SHARE).toInt(), easing = LinearEasing)),
    // The page that comes back is the one below.
    targetContentZIndex = -1f,
)
