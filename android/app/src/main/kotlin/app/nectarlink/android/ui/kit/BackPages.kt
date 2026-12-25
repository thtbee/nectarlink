// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import androidx.activity.BackEventCompat
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.theme.Motion
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlin.math.min

/** Covered pages that stay made, the nearest ones: a step back lands on one that's there. */
private const val KEEP = 3

/** How long pages caught on their way take to where the finger has them. */
private const val CATCH_MS = 120

/** A finger that rested this long before it let go gives no push. */
private const val RESTED_MS = 80L

/** One page of [BackPages], and where an ordinary change has it. */
@Stable
internal class BackPage<T>(val key: Any, value: T) {
    var value by mutableStateOf(value)
    val x = Animatable(0f)
    val alpha = Animatable(1f)

    /** Faded out: only what's drawn can be touched or read out. */
    val faded by derivedStateOf { alpha.value == 0f }

    suspend fun rest() {
        x.snapTo(0f)
        alpha.snapTo(1f)
    }
}

/** A finger on its way back, from its first move until the pages are at rest again. */
@Stable
internal class BackSwipe(
    /** The page it leads to. */
    val to: Any,
    /** It comes from the right edge; null for a button held down, which has no edge. */
    val fromRight: Boolean?,
    private val startY: Float,
    /** The one it caught on its way back: the pages go on from there. */
    before: BackSwipe? = null,
) {
    private val shareBefore = before?.share ?: 0f
    private val dragYBefore = before?.dragY ?: 0f

    /** How much of that one is left, 1 to 0. */
    var carried by mutableFloatStateOf(if (before == null) 0f else 1f)
    private var ownShare by mutableFloatStateOf(0f)
    private var ownDragY by mutableFloatStateOf(0f)

    /** How far the pages are, 0 to 1, along [BackMotion.GESTURE]. */
    val share: Float get() = ownShare + (shareBefore - ownShare) * carried
    val dragY: Float get() = ownDragY + (dragYBefore - ownDragY) * carried
    var released by mutableStateOf(false)

    /** The way to the end once it's released, 0 to 1, and the push it got. */
    val end = Animatable(0f)
    val push = Animatable(1f)

    /** The page that leaves can't be seen any more. */
    val gone by derivedStateOf { end.value >= BackMotion.GONE_BY }

    private var progress = 0f
    private var at = 0L
    private var speed = 0f

    fun follow(progress: Float, touchY: Float, now: Long) {
        val clean = progress.coerceIn(0f, 1f)
        if (at != 0L && now > at) speed = (clean - this.progress) * 1000f / (now - at)
        this.progress = clean
        at = now
        ownShare = BackMotion.GESTURE.transform(clean)
        // A button has no finger to go up and down with.
        if (fromRight != null && touchY.isFinite() && startY.isFinite()) ownDragY = touchY - startY
    }

    /** Puts the pages at [share] and [dragY], whatever the finger did. */
    fun put(share: Float, dragY: Float) {
        carried = 0f
        ownShare = share
        ownDragY = dragY
    }

    /** The finger lets go at [now]: the push it gives, in sizes a second. */
    fun letGo(now: Long) {
        released = true
        if (now - at > RESTED_MS) speed = 0f
    }

    fun pushed(): Float = BackMotion.push(speed, progress)
}

/**
 * The pages of a [BackContent]: the one on show, one that's leaving, and those covered that stay
 * made. Only what's drawn reads where they are, so nothing is composed or measured while they move.
 */
@Stable
internal class BackPages<T : Any>(first: T, key: Any, private val scope: CoroutineScope) {
    /** What navigation says is on show. */
    var current by mutableStateOf(BackPage(key, first))
        private set
    private var leaving by mutableStateOf<BackPage<T>?>(null)
    private var covered by mutableStateOf<List<BackPage<T>>>(emptyList())
    private var swipe by mutableStateOf<BackSwipe?>(null)

    /** On show again after being covered, and not woken until it's in its place. */
    private var waking by mutableStateOf<Any?>(null)
    private var returning: Job? = null
    private var catching: Job? = null

    /** Counts what moves the pages, so the end of one never undoes the next. */
    private var turn = 0

    val still: Boolean get() = leaving == null && swipe == null
    val swiping: Boolean get() = swipe != null
    val isWaking: Boolean get() = waking != null

    /** Under a finger nothing on the pages answers, until the one that leaves is gone. */
    val untouchable: Boolean get() = swipe?.gone == false

    /** Every page that's made, each once. */
    fun made(): List<BackPage<T>> = (covered + listOfNotNull(leaving) + current).distinctBy { it.key }

    fun isMade(key: Any): Boolean = made().any { it.key == key }

    /**
     * Whether [key]'s page runs: not under another, nor before it's back in its place. One that
     * leaves stops at once, so Back is never its to answer.
     */
    fun isLive(key: Any): Boolean = key == current.key && waking != key

    fun isDrawn(key: Any): Boolean = when (key) {
        current.key, swipe?.to -> true
        leaving?.key -> !(swipe?.gone ?: (leaving?.faded == true))
        else -> false
    }

    /** Runs the page on show now, on its way or not. */
    fun wake() {
        waking = null
    }

    /** Under a finger the page that leaves is on top, else the one that comes. */
    fun isOnTop(key: Any): Boolean = key == if (swipe != null) (leaving ?: current).key else current.key

    fun isSettled(key: Any): Boolean = still && current.key == key

    /** Makes the page [below] ready, where it isn't. */
    fun prepare(below: T, key: Any) {
        if (!isMade(key)) covered = listOf(BackPage(key, below))
    }

    // ---- A finger ----

    fun hold(to: Any, event: BackEventCompat): BackSwipe {
        val fromRight = when (event.swipeEdge) {
            BackEventCompat.EDGE_LEFT -> false
            BackEventCompat.EDGE_RIGHT -> true
            else -> null
        }
        val next = BackSwipe(to, fromRight, event.touchY, swipe?.takeIf { !it.released && it.to == to })
        turn++
        returning?.cancel()
        catching?.cancel()
        // What was still on its way goes on to where it was going, under the finger.
        leaving = null
        waking = null
        val moving = made().filter { it.x.value != 0f || it.alpha.value != 1f }
        catching = scope.launch {
            for (page in moving) {
                launch { page.x.animateTo(0f, tween(CATCH_MS)) }
                launch { page.alpha.animateTo(1f, tween(CATCH_MS)) }
            }
            if (next.carried > 0f) Animatable(1f).animateTo(0f, tween(CATCH_MS)) { next.carried = value }
        }
        swipe = next
        return next
    }

    /** The finger changed its mind, or Back led nowhere: the page goes to its place again. */
    fun putBack(held: BackSwipe) {
        if (swipe !== held) return
        val mine = ++turn
        held.released = false
        val (share, dragY) = held.share to held.dragY
        if (share == 0f) {
            swipe = null
            return
        }
        catching?.cancel()
        returning = scope.launch {
            made().forEach { it.rest() }
            Animatable(1f).animateTo(0f, tween(BackMotion.CANCEL_MS, easing = BackMotion.COMMIT)) {
                held.put(share * value, dragY * value)
            }
            if (turn == mine) swipe = null
        }
    }

    /** The finger let go for Back. The page it came from is put back should Back not lead away from it. */
    fun release(held: BackSwipe, now: Long) {
        if (swipe !== held) return
        held.letGo(now)
        val from = current.key
        scope.launch {
            repeat(3) { withFrameNanos { } }
            if (swipe === held && current.key == from) putBack(held)
        }
    }

    // ---- Navigation ----

    /**
     * Navigation shows [value] now, over [below]. Returns once it's in its place. The page it
     * covers stays made if it [stays].
     */
    suspend fun show(value: T, key: Any, below: Any?, stays: Boolean, move: PageMove?, places: MovePlaces?) {
        if (key == current.key) {
            current.value = value
            return
        }
        val mine = ++turn
        returning?.cancel()
        val from = current
        val next = made().firstOrNull { it.key == key }
        val byFinger = swipe?.takeIf { it.released && it.to == key }
        if (byFinger == null) {
            catching?.cancel()
            swipe = null
        }
        // Turned around halfway, it goes on from where it is.
        val halfway = next != null && next === leaving
        val to = next ?: BackPage(key, value)
        waking = key.takeIf { next != null && !halfway }
        // It may have been told apart meanwhile (a PC renamed): what it shows is navigation's.
        to.value = value
        leaving = from
        current = to
        covered = keep(from, to, below, stays)
        when {
            byFinger != null -> finish(byFinger)
            move == null || places == null -> Unit
            else -> change(from, to, move, places, halfway)
        }
        if (turn != mine) return
        // Those of a change this one overtook as well.
        made().forEach { it.rest() }
        leaving = null
        swipe = null
        waking = null
    }

    private fun keep(from: BackPage<T>, to: BackPage<T>, below: Any?, stays: Boolean): List<BackPage<T>> {
        if (below == null) return emptyList()
        val under = covered.filter { it.key != to.key }
        if (from.key == below) return (under.filter { it.key != from.key } + listOfNotNull(from.takeIf { stays })).takeLast(KEEP)
        val at = under.indexOfFirst { it.key == below }
        return if (at < 0) emptyList() else under.take(at + 1)
    }

    private suspend fun finish(held: BackSwipe) = coroutineScope {
        launch { held.push.animateTo(1f, spring(0.75f, 200f, 0.002f), initialVelocity = -held.pushed()) }
        held.end.animateTo(1f, tween(BackMotion.COMMIT_MS, easing = LinearEasing))
        // A push still ringing out isn't worth waiting for.
        coroutineContext[Job]?.let { job -> job.children.forEach { it.cancel() } }
    }

    private suspend fun change(from: BackPage<T>, to: BackPage<T>, move: PageMove, places: MovePlaces, halfway: Boolean) = coroutineScope {
        if (!halfway) {
            to.x.snapTo(places.from)
            to.alpha.snapTo(0f)
        }
        launch { to.x.animateTo(0f, Motion.gentle(1f)) }
        launch { to.alpha.animateTo(1f, Motion.fade(move.arriveMs, if (halfway) 0 else move.arriveAfterMs)) }
        launch { from.x.animateTo(places.to, Motion.gentle(1f)) }
        launch { from.alpha.animateTo(0f, Motion.fade(move.leaveMs)) }
    }

    // ---- Where they are, for what draws them ----

    /** How dark it is under the page that leaves, 0 to 1. */
    fun shade(): Float = swipe?.let { 1f - it.end.value } ?: 0f

    fun shade(key: Any): Float = if (isOnTop(key)) 0f else shade()

    fun GraphicsLayerScope.place(page: BackPage<T>, corner: Float) {
        transformOrigin = TransformOrigin(0f, 0f)
        val held = swipe
        if (held == null) {
            translationX = page.x.value
            alpha = page.alpha.value
            return
        }
        val motion = BackMotion(size.width, size.height, 8.dp.toPx(), min(96.dp.toPx(), size.width / 4f))
        val top = isOnTop(page.key)
        val linear = held.end.value
        val eased = BackMotion.COMMIT.transform(linear)
        val at = if (top) motion.leaving(held.share, held.fromRight, held.dragY) else motion.below(held.share, held.dragY)
        val now = motion.shrunk(BackMotion.between(at, if (top) motion.gone(at) else BackMotion.FULL, eased), min(1f, held.push.value))
        translationX = now.left + page.x.value
        translationY = now.top
        scaleX = now.scale
        scaleY = now.scale
        alpha = page.alpha.value * if (top) BackMotion.leavingAlpha(linear) else 1f
        val round = corner * min(1f, held.share * 5f) * if (top) 1f else 1f - eased
        if (round > 0.5f) {
            shape = RoundedCornerShape(round)
            clip = true
        }
    }
}

/** A [PageMove]'s places in pixels. */
internal class MovePlaces(val from: Float, val to: Float)
