// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.os.SystemClock
import android.util.Log
import java.util.concurrent.Callable
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import kotlin.math.hypot

/**
 * Whether a PC's wheel turns over a slider: a song's progress, a volume bar. Many of those
 * jump to a finger as soon as it touches them, so there the wheel stays a wheel, which moves
 * none of them, instead of becoming a finger (`WheelFinger`).
 *
 * Only Assist sees what's under the pointer. Without it, and for a bar that an app draws
 * itself and doesn't describe as one, nothing is found. While an app hasn't answered yet,
 * what was found there last counts, and with nothing found yet it gets the wheel as it is.
 *
 * [look] asks what's at a point of a display (null: the phone's screen). It runs on a thread
 * of its own, one at a time. Call [at] from one thread for each display.
 */
internal class WheelOverSlider(
    private val now: () -> Long = SystemClock::uptimeMillis,
    private val waitMs: Long = WAIT_MS,
    private val look: (display: Int?, x: Float, y: Float) -> Boolean,
) {
    /** [before] is what was known at this place when it was asked, if anything. */
    private class Look(val display: Int?, val x: Float, val y: Float, val at: Long, val before: Boolean?, val found: Future<Boolean>) {
        /** What's known here after at most [waitMs]. A look that failed found nothing, as without Assist. */
        fun known(waitMs: Long): Boolean? = try {
            found.get(waitMs, TimeUnit.MILLISECONDS)
        } catch (_: TimeoutException) {
            before
        } catch (_: ExecutionException) {
            false
        }
    }

    private val looker = Executors.newSingleThreadExecutor { r -> Thread(r, "wheel-slider").apply { isDaemon = true } }
    private var last: Look? = null
    private var turnedAt = 0L

    /** Whether the wheel at ([x], [y]) on [display], in pixels of [density], is over a slider, or may be. */
    @Synchronized
    fun at(display: Int?, x: Float, y: Float, density: Float): Boolean {
        val time = now()
        val turning = time - turnedAt < TURNING_MS
        turnedAt = time
        val here = last?.takeIf { it.display == display && hypot(it.x - x, it.y - y) <= NEAR * density }
        val known = here?.known(0L)
        if (here != null && (!here.found.isDone || (turning && time - here.at < KEPT_MS))) return known ?: true
        // An app that hangs is asked once, not for every notch.
        if (last?.found?.isDone == false) return true
        val asked = Look(display, x, y, time, known, looker.submit(Callable { look(display, x, y) }))
        last = asked
        // In the middle of a scroll nothing waits: the new answer counts from the notch after it.
        if (turning && known != null) return known
        return asked.known(waitMs) ?: true
    }

    companion object {
        private const val TAG = "WheelOverSlider"

        /** How long the first notch waits for the answer. */
        private const val WAIT_MS = 80L

        /** How far the pointer may be from where it was looked, in dp: a progress bar is thin. */
        private const val NEAR = 2f

        /** The wheel counts as still turning for this long after a notch. */
        private const val TURNING_MS = 300L

        /** After this long the place is looked at anew, however long the wheel turns. */
        private const val KEPT_MS = 2_000L

        /** The phone's own, which asks Assist. */
        private val phone = WheelOverSlider { display, x, y ->
            val roots = InputService.rootsAt(display, x.toInt(), y.toInt())
            SliderSearch.find(
                roots,
                children = { it.childCount },
                child = { node, i -> node.getChild(i) },
                contains = { InputService.contains(it, x.toInt(), y.toInt()) },
                slider = { InputService.isSlider(it) },
            ).also { if (it) Log.d(TAG, "the wheel is over a slider") }
        }

        /** See [at]; false without Assist. */
        fun atPointer(display: Int?, x: Float, y: Float, density: Float): Boolean =
            InputService.running && phone.at(display, x, y, density)
    }
}

/** Finds a slider among what lies under a point. */
internal object SliderSearch {
    /** Whether one of the nodes under [roots] that [contains] the point is a [slider]. */
    fun <N : Any> find(
        roots: List<N>,
        children: (N) -> Int,
        child: (N, Int) -> N?,
        contains: (N) -> Boolean,
        slider: (N) -> Boolean,
    ): Boolean {
        var left = MAX_NODES

        fun walk(node: N, depth: Int): Boolean {
            if (left-- <= 0 || !contains(node)) return false
            if (slider(node)) return true
            if (depth >= FieldSearch.MAX_DEPTH) return false
            // What's drawn last lies on top.
            for (i in children(node) - 1 downTo 0) {
                if (left <= 0) return false
                if (child(node, i)?.let { walk(it, depth + 1) } == true) return true
            }
            return false
        }

        return roots.any { walk(it, 0) }
    }

    /** Every node is a call into its app. A player's screen has far fewer. */
    const val MAX_NODES = 400
}
